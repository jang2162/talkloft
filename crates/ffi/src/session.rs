//! 받아쓰기 세션(D-72 「받아쓰기 세션」, 작업 C). Kotlin 이 `AudioRecord` 로 읽은 PCM 을 밀어 넣고(`feed`), 끝내면
//! (`finish`) 결과 하나를 받는다. 세션 안의 일은 데스크톱 녹음 세션과 같은 core 경로다:
//! `RecordingSession` → `StreamingTranscriber` → `SttChain`(원격뿐) → `Replacer` → `Cleaner` → `LlmChain`(칸마다 출력
//! 검사) → 기록. 다른 것은 오디오 출처(cpal 대신 [`FedAudio`])와 STT 칸(이 기기 칸 없음, D-73)뿐이다.
//!
//! 결과의 입력(`commitText`)은 Kotlin 이 한다. 기록에는 처리가 끝난 때 `insert_unconfirmed` 로 남기고, Kotlin 이
//! 입력 결과를 [`crate::TalkloftCore::report_insert`] 로 알린다(넣었으면 `inserted`, 넣지 못했으면 `insert_failed`, D-78).

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use talkloft_audio::{ChunkSegmenter, SpeechChunk, StreamResampler};
use talkloft_config::bundle::Bundle;
use talkloft_config::{Platform, Profile};
use talkloft_core::selection::{self, SelectionContext};
use talkloft_core::{
    AudioChunk, AudioError, AudioSource, CancelToken, ChainEntry, ChunkAck, IntegratedPipeline,
    LlmChain, Outcome, OutputMode, PipelineOutcome, PipelineProvider, PipelineSession,
    PipelineStart, ProfileChoice, ProfileMatcher, ProfileSource, ProviderError, RecordingSession,
    SttCapabilities, SttChain, SttProvider, SttRequest, SttResult, Trace, TraceContext,
    TranscriptStatus, UtteranceId, async_trait,
};
use talkloft_host::dictation::{profile_defaults, prompt_source};
use talkloft_host::relay::{IntegratedStart, UtteranceMeta, record_integrated_prompt};
use talkloft_host::{Assembly, Host};
use talkloft_store::{SelectionSource, UtteranceMode, UtteranceStatus};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::error::TalkloftError;
use crate::preview::PreviewDraft;
use crate::sensitive::SensitiveText;

/// 받아쓰기를 시작할 때 Kotlin 이 주는 것. 모두 선택 칸이다.
#[derive(uniffi::Record)]
pub struct DictationStart {
    /// 입력 대상 앱의 패키지 이름(`EditorInfo.packageName`). 데스크톱의 번들 ID 자리(`app_id`)에 들어간다. 프로필 앱
    /// 매칭(`match.android_package`)과 선택 텍스트 제외(`context.exclude_apps.android_package`)가 이것을 본다(D-75).
    #[uniffi(default = None)]
    pub app_package: Option<String>,
    /// 키보드의 프로필 칩으로 고른 프로필(D-75 「프로필 고르는 순서」의 첫째). 없거나 꺼진 프로필이면 앱 매칭 →
    /// `default` 로 넘어간다(데스크톱의 전용 단축키 자리).
    #[uniffi(default = None)]
    pub profile_id: Option<String>,
    /// 녹음을 시작할 때 읽은 선택 텍스트(`InputConnection.getSelectedText`). 맥락 방식(D-20)으로만 쓴다.
    #[uniffi(default = None)]
    pub selection: Option<Arc<SensitiveText>>,
    /// 거짓이면 기록 DB 에 남기지 않는다(시크릿 칸, D-75). 그 발화는 통계에도 없다.
    #[uniffi(default = true)]
    pub record_history: bool,
}

/// 세션 진행. 녹음 화면 표시(D-75)용이고 내용은 싣지 않는다.
///
/// 반환이 `Result` 인 까닭은 [`crate::LogSink`] 와 같다: 반환이 없는 콜백에서 Kotlin 예외가 나면 Rust 쪽이 패닉해
/// 그 발화의 처리가 죽는다. 실패는 버린다.
#[uniffi::export(callback_interface)]
pub trait SessionListener: Send + Sync {
    fn on_state(&self, state: SessionState) -> Result<(), SessionListenerError>;
    /// 조각 하나가 전사됐다. `transcribed` 는 이 세션에서 지금까지 전사된 조각 수다(내용 없음).
    fn on_chunk_transcribed(&self, transcribed: u32) -> Result<(), SessionListenerError>;
    /// `feed` 한 번의 음량(받은 PCM 의 RMS, 0.0~1.0). `feed` 를 부른 스레드에서 부른다.
    fn on_level(&self, level: f32) -> Result<(), SessionListenerError>;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum SessionListenerError {
    #[error("session listener failed")]
    Failed,
}

impl From<uniffi::UnexpectedUniFFICallbackError> for SessionListenerError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SessionState {
    /// 듣는 중(`start` 뒤).
    Listening,
    /// 전사 중(`finish` 뒤 남은 조각).
    Transcribing,
    /// 정리 중(LLM 체인).
    Cleaning,
    /// 체인 맨 앞 자체 서버의 모델을 올리는 중이라 정리가 기다린다(D-60, D-74 의 `warming`).
    Warming,
}

/// 발화 하나의 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DictationStatus {
    /// 넣을 글이 있다(`text`). 입력한 뒤 `report_insert` 로 결과를 알린다.
    Insert,
    /// 받아쓴 것이 없다(무음).
    Empty,
    /// STT 가 모두 실패했다(이 기기로 폴백하지 않는다, D-72). `stt_failure` 가 까닭이다.
    Failed,
    Cancelled,
}

/// 프로필의 `output.mode`(D-19, D-75 사용자 결정 3). 미리보기 띠를 열지는 Kotlin 이 이것을 보고 정한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum InsertMode {
    Auto,
    Preview,
}

impl From<talkloft_config::profiles::OutputMode> for InsertMode {
    fn from(mode: talkloft_config::profiles::OutputMode) -> Self {
        use talkloft_config::profiles::OutputMode as Mode;
        match mode {
            Mode::Auto => Self::Auto,
            Mode::Preview => Self::Preview,
        }
    }
}

/// `commitText` 의 결과(D-75 「입력」).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum InsertResult {
    Inserted,
    /// `commitText` 가 거짓이거나 그 사이 `InputConnection` 이 바뀌었다(키보드가 내려간 때 포함). 기록은
    /// `insert_failed` 가 된다(D-78).
    Failed,
}

/// `finish` 의 결과(D-72 `DictationOutcome`). 받아쓴 글은 `SensitiveText` 로만 건넌다.
#[derive(Debug, uniffi::Record)]
pub struct DictationOutcome {
    /// 발화 ID(ULID). `report_insert` 와 기록 화면이 이것으로 가리킨다.
    pub utterance_id: String,
    pub status: DictationStatus,
    /// 넣을 글. `status` 가 `Insert` 일 때만 있다.
    pub text: Option<Arc<SensitiveText>>,
    /// 고른 프로필. 없으면 기본 설정으로 받아썼다.
    pub profile_id: Option<String>,
    /// 그 프로필의 `output.mode`(프로필이 없으면 `Auto`). Android 는 출력 설정 가운데 이것과 `press_enter` 만 읽는다.
    pub insert_mode: InsertMode,
    /// 넣은 뒤 엔터 단추와 같은 동작을 한 번 보낸다(`output.press_enter`).
    pub press_enter: bool,
    /// 마지막으로 성공한 조각의 STT 제공자 ID.
    pub stt_provider: Option<String>,
    /// 정리한 LLM 제공자 ID. 정리하지 않았거나 `raw` 로 끝났으면 없다.
    pub llm_provider: Option<String>,
    /// LLM 을 건너뛰었거나 `raw` 로 끝난 까닭(`short_utterance`·`fallback_<분류>`·`disabled`, storage.md).
    pub llm_skipped_reason: Option<String>,
    /// STT 실패의 까닭(`fallback_timeout`·`fallback_unavailable`·`fallback_auth`·`fallback_no_provider` 등).
    pub stt_failure: Option<String>,
    /// 기록 DB 에 남겼다(`record_history` 가 거짓이거나 쓰지 못했으면 거짓).
    pub recorded: bool,
    /// 있으면 바로 넣지 않고 미리보기 띠를 연다(D-75 사용자 결정 3). `insert_mode` 가 `Preview` 일 때 있다
    /// (데스크톱과 같은 판정). 띠를 닫으면 `report_insert` 대신 `report_preview` 로 알린다.
    pub preview: Option<Arc<PreviewDraft>>,
    /// 통합 처리(D-74)로 시작한 발화면 그 결과(`stt_params_json.pipeline.outcome` 과 같은 값): `ok`(릴레이가 처리함),
    /// `fallback_<분류>`(릴레이에 닿지 않거나 실패해 기기 단계별로 다시 함), `cancelled`. 단계별 발화는 없다. `FAILED` 이고
    /// `fallback_*` 면 「릴레이에 닿지 않았다」를 보인다.
    pub relay_outcome: Option<String>,
    /// 릴레이 계정의 이번 달 한도에 닿았으면 그 한도(D-99). 글이 들어간 받아쓰기에는 한도가 풀릴 때까지 한 번만 있고, 받아쓰지
    /// 못한 것에는 늘 있다. 있으면 알림 줄에 보인다.
    pub relay_limit: Option<RelayLimitNotice>,
}

/// 넘은 릴레이 한도.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RelayLimitNotice {
    /// `audio`(음성 시간)나 `tokens`(정리 토큰).
    pub limit: String,
    /// 다시 쓸 수 있는 때(유닉스 밀리초). 서버가 알려 주지 않았으면 없다.
    pub resets_at_ms: Option<i64>,
}

/// 받아쓰기 한 번. `TalkloftCore.start_dictation` 이 만든다.
///
/// `feed` 는 녹음 스레드에서, `finish` 는 코루틴에서 부른다. `cancel` 은 언제든 된다: 녹음 중이면 녹음을 버리고,
/// `finish` 가 처리 중이면 그 처리를 멈춘다(그 `finish` 는 `Cancelled` 결과를 낸다). Kotlin 코루틴 취소는 Rust 의
/// 처리를 멈추지 않는다 — 처리는 코어의 런타임에서 끝까지 돌고 기록한다. 멈추려면 `cancel` 을 부른다.
#[derive(uniffi::Object)]
pub struct DictationSession {
    id: UtteranceId,
    cancel: CancelToken,
    audio: Arc<FedAudio>,
    listener: Arc<dyn SessionListener>,
    /// `finish` 나 `cancel` 이 가져간다.
    pending: Mutex<Option<Pending>>,
    cancelled: AtomicBool,
    /// 녹음·전사·끝 가운데 어디인가([`Phase`]). 준비 운전 표시가 꺼질 때 되돌릴 상태다.
    phase: Arc<AtomicU8>,
    runtime: tokio::runtime::Handle,
    host: Arc<Host>,
}

/// 세션이 어디까지 왔나. 통합 처리 녹음의 「모델을 올리는 중」(`warming`)이 꺼지면 이 상태로 되돌려 알린다.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Phase {
    Listening = 0,
    Transcribing = 1,
    /// 결과를 냈다. 그 뒤로는 상태를 알리지 않는다.
    Done = 2,
}

impl Phase {
    fn load(phase: &AtomicU8) -> Self {
        match phase.load(Ordering::SeqCst) {
            0 => Self::Listening,
            1 => Self::Transcribing,
            _ => Self::Done,
        }
    }
}

impl std::fmt::Debug for DictationSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DictationSession")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

struct Pending {
    session: RecordingSession,
    job: Job,
}

/// 녹음을 시작할 때 정한 것. 처리 끝까지 그대로 쓴다.
struct Job {
    assembly: Arc<Assembly>,
    choice: Option<ProfileChoice>,
    app_package: Option<String>,
    selection: Option<SelectionContext>,
    record_history: bool,
    listener: Arc<dyn SessionListener>,
    /// 처리가 끝나면 놓는다(한 번에 받아쓰기 하나, D-75 「시작할 때 막는 것」). 녹음 중에 취소하면 바로 놓는다 — 남은
    /// 일은 `cancelled` 기록뿐이라 다음 받아쓰기와 부딪히지 않고, 취소하고 곧 다시 누른 사람을 막지 않는다.
    busy: Option<BusyGuard>,
    /// 통합 처리로 시작했으면 그 발화의 설정 묶음. 기록할 기기 프롬프트([`device_cleaner`])를 이것으로 만든다.
    integrated: Option<Bundle>,
    phase: Arc<AtomicU8>,
}

impl Job {
    fn profile(&self) -> Option<&Profile> {
        self.choice
            .as_ref()
            .map(|c| &self.assembly.config().profiles.profiles[c.index])
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl DictationSession {
    pub fn utterance_id(&self) -> String {
        self.id.to_string()
    }

    /// PCM16 리틀 엔디언 모노(`AudioRecord` 의 `ENCODING_PCM_16BIT`)를 넣는다. `sample_rate` 는 첫 `feed` 의 값으로
    /// 고정되고 16 kHz 가 아니면 Rust 가 리샘플한다. 조각 나누기(VAD)를 이 호출 안에서 하므로 메인 스레드에서 부르지
    /// 않는다. `finish`·`cancel` 뒤에 온 PCM 은 버린다.
    ///
    /// 거절: 바이트 수가 홀수(`Internal { code: "pcm_odd_bytes" }`), 받을 수 없는 비율(`Internal { code:
    /// "sample_rate" }`, 8~192 kHz 밖), 세션 가운데 비율이 바뀜(`Internal { code: "sample_rate_changed" }`).
    pub fn feed(&self, pcm16le: Vec<u8>, sample_rate: u32) -> Result<(), TalkloftError> {
        if !pcm16le.len().is_multiple_of(2) {
            return Err(TalkloftError::internal("pcm_odd_bytes"));
        }
        let samples: Vec<f32> = pcm16le
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
            .collect();
        let fed = self.audio.feed(&samples, sample_rate)?;
        if fed && !samples.is_empty() {
            notify(&self.listener, |l| l.on_level(rms(&samples)));
        }
        Ok(())
    }

    /// 녹음을 끝내고 남은 조각 전사·정리·출력 검사·기록까지 한 결과. 두 번째 호출은 `Internal { code:
    /// "session_finished" }`, 녹음 중에 `cancel` 한 세션이면 `Cancelled` 다.
    pub async fn finish(&self) -> Result<DictationOutcome, TalkloftError> {
        let pending = self.take_pending()?;
        let released_at = Instant::now();
        self.phase
            .store(Phase::Transcribing as u8, Ordering::SeqCst);
        notify(&self.listener, |l| l.on_state(SessionState::Transcribing));
        let host = Arc::clone(&self.host);
        let cancel = self.cancel.clone();
        self.runtime
            .spawn(process(host, pending, released_at, cancel))
            .await
            .map_err(TalkloftError::from)
    }

    /// 취소. 녹음 중이면 녹음을 버리고(데스크톱처럼 `cancelled` 로 기록한다, `record_history` 가 참일 때),
    /// `finish` 가 처리 중이면 진행 중인 STT·LLM 요청을 끊고 그 `finish` 가 `Cancelled` 결과를 낸다. 이미 끝난 세션에는
    /// 아무것도 하지 않는다.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.cancel.cancel();
        let pending = self
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(mut pending) = pending {
            tracing::info!(utterance = %self.id, "dictation cancelled while recording");
            drop(pending.job.busy.take());
            // 남은 PCM 을 조각으로 내지 않고 버린다. 그 뒤의 `stop` 은 아무것도 하지 않는다.
            self.audio.abort();
            let _enter = self.runtime.enter();
            pending.session.cancel();
            let host = Arc::clone(&self.host);
            drop(
                self.runtime
                    .spawn(process(host, pending, Instant::now(), self.cancel.clone())),
            );
        }
    }
}

impl DictationSession {
    fn take_pending(&self) -> Result<Pending, TalkloftError> {
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .ok_or_else(|| {
                if self.cancelled.load(Ordering::SeqCst) {
                    TalkloftError::Cancelled
                } else {
                    TalkloftError::internal("session_finished")
                }
            })
    }
}

/// 세션을 여는 데 필요한 코어 쪽 것.
pub(crate) struct Opener<'a> {
    pub host: &'a Arc<Host>,
    pub runtime: &'a tokio::runtime::Handle,
    pub vad: talkloft_audio::VadResources,
    pub busy: &'a Arc<AtomicBool>,
}

/// 받아쓰기를 시작한다. 막는 것(녹음을 시작하지 않고 `NotReady { reason }`): 다른 받아쓰기가 아직 처리 중(`busy`),
/// STT 가 없음(`no_stt`), 이 발화의 방식이 `local`(`no_local_stt`), 조각 나누기(VAD)를 준비하지 못함(`vad_failed`,
/// Silero 모델 경로가 없거나 열지 못함).
pub(crate) async fn start(
    opener: Opener<'_>,
    request: DictationStart,
    listener: Box<dyn SessionListener>,
) -> Result<Arc<DictationSession>, TalkloftError> {
    let busy = BusyGuard::take(opener.busy)?;
    let assembly = opener.host.assembly();
    let choice = matcher(&assembly).choose(
        request.profile_id.as_deref(),
        request.app_package.as_deref(),
        None,
    );
    let profile = choice
        .as_ref()
        .map(|c| &assembly.config().profiles.profiles[c.index]);
    let selection = request.selection.as_deref().and_then(|text| {
        selection_context(&assembly, profile, request.app_package.as_deref(), text)
    });
    let integrated = integrated_start(
        &assembly,
        profile,
        selection.as_ref(),
        request.app_package.as_deref(),
    );
    // 통합 처리면 릴레이만 있어도 시작한다(D-74 작업 F, D-75 「원격·클라우드·릴레이 어느 것도 설정되지 않음」). 원격 STT 는
    // 릴레이가 실패했을 때의 폴백이고, 없으면 그 발화는 폴백할 곳이 없어 실패다(`fallback_no_provider`).
    let chain = match (assembly.remote_stt_chain(profile), &integrated) {
        (Ok(chain), _) => chain,
        (Err(refusal), Some(_)) => {
            tracing::info!(
                reason = refusal.code(),
                "integrated dictation without a device fallback chain"
            );
            SttChain::new(Vec::new())
        }
        (Err(refusal), None) => {
            tracing::info!(reason = refusal.code(), "dictation not started");
            return Err(TalkloftError::not_ready(refusal.code()));
        }
    };
    let vad_config = assembly.config().config.vad.clone();
    let vad = opener.vad;
    // Silero 는 모델 파일을 읽어 ONNX 세션을 만든다 — 블로킹이다.
    let segmenter = opener
        .runtime
        .spawn_blocking(move || ChunkSegmenter::from_config(&vad_config, &vad))
        .await?
        .map_err(|error| {
            tracing::warn!(%error, "vad not ready; dictation not started");
            TalkloftError::not_ready("vad_failed")
        })?;
    let listener: Arc<dyn SessionListener> = Arc::from(listener);
    let settings = assembly.stt_settings(profile);
    if let Some(context) = &selection {
        settings
            .context_terms
            .set(selection::context_terms(context.text.expose()));
    }
    let chain = notifying_chain(&chain, &listener);
    let audio = Arc::new(FedAudio::new(segmenter));
    let source = Arc::clone(&audio) as Arc<dyn AudioSource>;
    let (session, bundle) = {
        // core 의 녹음 세션은 지금 런타임에 작업을 띄운다. 이 퓨처는 UniFFI 의 런타임에서 돌므로 코어의 런타임에 들어간다.
        let _enter = opener.runtime.enter();
        match integrated {
            Some(IntegratedStart { pipeline, bundle }) => {
                // 준비 운전(D-54)은 릴레이가 세션을 열 때 한다. 기기는 깨우지 않는다.
                let pipeline = IntegratedPipeline {
                    provider: Arc::new(NotifyingPipeline {
                        inner: pipeline.provider,
                        listener: Arc::clone(&listener),
                    }),
                    ..pipeline
                };
                let session = RecordingSession::start_integrated(source, chain, settings, pipeline);
                (session, Some(bundle))
            }
            None => {
                let session = RecordingSession::start(source, chain, settings);
                // 녹음이 실제로 시작된 뒤에만 체인 맨 앞 자체 서버를 깨운다(D-54).
                drop(assembly.warm_llm(profile));
                (session, None)
            }
        }
    };
    let id = session.id();
    tracing::info!(
        utterance = %id,
        profile = choice.as_ref().map(|c| c.id.as_str()),
        app_id = request.app_package.as_deref(),
        selection_chars = selection.as_ref().map(SelectionContext::chars),
        record_history = request.record_history,
        integrated = bundle.is_some(),
        "dictation started"
    );
    let warming = session.warming();
    let phase = Arc::new(AtomicU8::new(Phase::Listening as u8));
    let cancel = session.cancel_token();
    let job = Job {
        assembly,
        choice,
        app_package: request.app_package,
        selection,
        record_history: request.record_history,
        listener: Arc::clone(&listener),
        busy: Some(busy),
        integrated: bundle,
        phase: Arc::clone(&phase),
    };
    notify(&listener, |l| l.on_state(SessionState::Listening));
    if let Some(warming) = warming {
        opener.runtime.spawn(forward_warming(
            warming,
            Arc::clone(&listener),
            Arc::clone(&phase),
        ));
    }
    Ok(Arc::new(DictationSession {
        id,
        cancel,
        audio,
        listener,
        pending: Mutex::new(Some(Pending { session, job })),
        cancelled: AtomicBool::new(false),
        phase,
        runtime: opener.runtime.clone(),
        host: Arc::clone(opener.host),
    }))
}

/// 이 발화를 통합 처리로 시작할 것(host `integrated_pipeline`). 통합 처리가 아니거나 릴레이 클라이언트를 만들지 못하면
/// `None` 이고 단계별로 시작한다 — 만들지 못한 까닭은 `warn` 한 줄로 남긴다.
fn integrated_start(
    assembly: &Assembly,
    profile: Option<&Profile>,
    selection: Option<&SelectionContext>,
    app_package: Option<&str>,
) -> Option<IntegratedStart> {
    let meta = UtteranceMeta {
        app_id: app_package.map(str::to_owned),
        started_at_ms: unix_millis(),
    };
    assembly
        .integrated_pipeline(profile, selection.map(|c| &c.text), meta)
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "relay not usable; dictating in steps");
            None
        })
}

fn unix_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, millis)
}

/// 통합 처리 녹음의 「모델을 올리는 중」(D-60, 릴레이 정리 체인 맨 앞의 준비 운전)을 `onState(WARMING)` 으로 옮기고, 꺼지면
/// 그때의 상태(`LISTENING`·`TRANSCRIBING`)로 되돌려 알린다. 결과를 낸 뒤에는 알리지 않는다.
pub(crate) async fn forward_warming(
    mut warming: tokio::sync::watch::Receiver<bool>,
    listener: Arc<dyn SessionListener>,
    phase: Arc<AtomicU8>,
) {
    let mut shown = false;
    loop {
        let now = *warming.borrow_and_update();
        if now != shown {
            shown = now;
            let state = match Phase::load(&phase) {
                Phase::Done => return,
                _ if now => SessionState::Warming,
                Phase::Listening => SessionState::Listening,
                Phase::Transcribing => SessionState::Transcribing,
            };
            notify(&listener, |l| l.on_state(state));
        }
        if warming.changed().await.is_err() {
            return;
        }
    }
}

fn matcher(assembly: &Assembly) -> ProfileMatcher {
    ProfileMatcher::new(&assembly.config().profiles, Platform::Android)
}

/// 프로필을 어떻게 골랐나(키보드 칩의 작은 표시).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ProfileChoiceSource {
    /// 키보드의 프로필 칩으로 골랐다.
    Chip,
    /// 입력 대상 패키지가 `match.android_package` 에 맞았다.
    AppMatch,
    /// `profiles` 의 `default`.
    Default,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProfileChoiceView {
    pub profile_id: String,
    pub source: ProfileChoiceSource,
}

/// [`crate::TalkloftCore::choose_profile`] 의 몸통. 받아쓰기 시작과 같은 매처다.
pub(crate) fn choose(
    assembly: &Assembly,
    profile_id: Option<&str>,
    app_package: Option<&str>,
) -> Option<ProfileChoiceView> {
    let choice = matcher(assembly).choose(profile_id, app_package, None)?;
    let source = match choice.source {
        ProfileSource::Hotkey => ProfileChoiceSource::Chip,
        ProfileSource::AppMatch => ProfileChoiceSource::AppMatch,
        ProfileSource::Default => ProfileChoiceSource::Default,
    };
    Some(ProfileChoiceView {
        profile_id: choice.id,
        source,
    })
}

/// 띄어쓰기 판정(D-75 「입력」): 커서 앞 글자(`getTextBeforeCursor(1)`, 읽지 못했으면 `None`)와 넣을 글로 앞에 공백
/// 하나를 붙일지. 규칙은 host 의 [`talkloft_host::dictation::needs_leading_space`] 다(iOS 셸도 같은 것을 쓴다).
#[uniffi::export]
pub fn needs_leading_space(before_cursor: Option<String>, text: Arc<SensitiveText>) -> bool {
    talkloft_host::dictation::needs_leading_space(before_cursor.as_deref(), text.expose_ref())
}

/// 선택 텍스트를 맥락으로 쓸지(데스크톱 `read_policy` 와 같은 규칙): 프로필(없으면 기본값)의 `context.selected_text`,
/// 제외 앱(전역과 프로필의 `exclude_apps.android_package`, 입력 대상 패키지로 본다), `context.max_chars`(넘으면 가운데를
/// 줄인다). 공백뿐이면 선택이 없는 것이다.
///
/// 읽은 곳은 IME 의 입력 칸(`InputConnection`)이라 편집 가능한 칸이고, 출처는 직접 읽은 것(`accessibility`)으로 적는다
/// — 복사 키로 읽은 것이 아니다.
fn selection_context(
    assembly: &Assembly,
    profile: Option<&Profile>,
    app_package: Option<&str>,
    text: &SensitiveText,
) -> Option<SelectionContext> {
    let defaults = talkloft_config::profiles::ProfileContext::default();
    let context = profile.map_or(&defaults, |p| &p.context);
    if !context.selected_text {
        return None;
    }
    let global = &assembly.config().config.context.exclude_apps;
    if selection::excluded(
        app_package,
        Platform::Android,
        global,
        &context.exclude_apps,
    ) {
        tracing::info!("selection not read: excluded app");
        return None;
    }
    SelectionContext::new(
        text.to_sensitive().expose(),
        SelectionSource::Accessibility,
        Some(true),
        usize::try_from(context.max_chars).unwrap_or(usize::MAX),
    )
}

/// 녹음이 끝난 뒤의 일: 남은 조각 전사 → 사전 치환 → 정리(출력 검사) → 기록. 데스크톱 `Dictation::process` 의 입력
/// 앞까지와 같은 순서다.
async fn process(
    host: Arc<Host>,
    pending: Pending,
    released_at: Instant,
    cancel: CancelToken,
) -> DictationOutcome {
    let Pending { session, job } = pending;
    let output = session.finish_at(released_at).await;
    let relay_outcome = output.pipeline.as_ref().map(|run| run.outcome_name());
    let profile = job.profile();
    let (insert_mode, press_enter) = profile.map_or((InsertMode::Auto, false), |p| {
        (InsertMode::from(p.output.mode), p.output.press_enter)
    });
    let mode = if job.selection.is_some() {
        UtteranceMode::DictateWithContext
    } else {
        UtteranceMode::Dictate
    };
    let assembly = &job.assembly;
    let mut trace = Trace::from_session(
        output,
        &assembly.replacer(profile),
        TraceContext {
            app_id: job.app_package.clone(),
            profile_id: job.choice.as_ref().map(|c| c.id.clone()),
            mode: Some(mode),
        },
    );
    trace.selection = job
        .selection
        .as_ref()
        .map(|c| c.record(assembly.config().config.history.store_context));
    if let Some(bundle) = &job.integrated {
        // 통합 처리 발화의 기록 프롬프트는 기기가 같은 묶음으로 조립한 것이다(relay.md 「트레이스」). 릴레이의 판 ID 와
        // 다르면 core 가 `warn` 한 줄을 남긴다.
        record_integrated_prompt(&mut trace, bundle, profile, &assembly.config().prompts);
    }
    // 릴레이가 처리한 발화는 이미 정리됐다(기기에서 다시 정리하지 않는다).
    if matches!(trace.outcome(), Outcome::Insert(_)) && trace.integrated().is_none() {
        notify(&job.listener, |l| l.on_state(SessionState::Cleaning));
        clean(&mut trace, &job, profile, &cancel).await;
    }
    let (status, recorded_status, text) = match trace.outcome() {
        Outcome::Insert(text) => (
            DictationStatus::Insert,
            UtteranceStatus::InsertUnconfirmed,
            Some(SensitiveText::wrap(text.clone())),
        ),
        Outcome::Empty => (DictationStatus::Empty, UtteranceStatus::Empty, None),
        Outcome::Failed => (DictationStatus::Failed, UtteranceStatus::Failed, None),
        Outcome::Cancelled => (DictationStatus::Cancelled, UtteranceStatus::Cancelled, None),
    };
    let mut preview = None;
    if let Some(text) = &text {
        // 바로 넣으면 Kotlin 이 결과를 받자마자 넣고, 미리보기면 띠가 뜬다. 어느 쪽이든 결과를 낸 지금을 입력(또는 띠가
        // 뜬) 시각으로 본다 — 데스크톱 미리보기의 `latency_ms` 도 패널이 뜰 때까지다(storage.md). 띠를 연 뒤의 시간은
        // `report_preview` 의 `preview_ms` 다.
        let mode = talkloft_core::preview::output_mode(
            profile.map(|p| p.output.mode).unwrap_or_default(),
            false,
        );
        trace.output_mode = Some(mode);
        trace.latency_ms = Some(millis(released_at.elapsed()));
        if mode == OutputMode::Preview {
            let input = trace
                .replaced
                .as_ref()
                .map_or_else(|| text.expose_ref().to_owned(), |r| r.text.expose().clone());
            preview = Some(Arc::new(PreviewDraft::build(text.expose_ref(), &input)));
        }
    }
    let relay_limit = trace.limit_hit().filter(|hit| match status {
        DictationStatus::Insert => talkloft_host::limit_notice::take(
            host.data_dir(),
            *hit,
            talkloft_store::UnixMillis::now(),
        ),
        DictationStatus::Failed => true,
        _ => false,
    });
    let relay_limit = relay_limit.map(|hit| RelayLimitNotice {
        limit: hit.limit.as_str().to_owned(),
        resets_at_ms: hit.resets_at_ms,
    });
    let id = trace.id();
    let row = trace.to_new_utterance(host.device_id(), recorded_status);
    let stt_failure = match &trace.session.transcript.status {
        TranscriptStatus::Failed(reason) => Some(reason.as_skipped_reason().to_owned()),
        TranscriptStatus::Complete if !trace.session.has_transcript() => {
            Some("audio_failed".to_owned())
        }
        _ => None,
    };
    let recorded = if job.record_history {
        match host
            .trace_recorder()
            .record(&trace, recorded_status)
            .wait()
            .await
        {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(utterance = %id, %error, "trace not recorded");
                false
            }
        }
    } else {
        tracing::info!(utterance = %id, "not recorded: record_history is off");
        false
    };
    job.phase.store(Phase::Done as u8, Ordering::SeqCst);
    tracing::info!(
        utterance = %id,
        status = recorded_status.as_str(),
        latency_ms = trace.latency_ms,
        recorded,
        relay_outcome = relay_outcome.as_deref(),
        "dictation finished"
    );
    DictationOutcome {
        utterance_id: id.to_string(),
        status,
        text,
        profile_id: row.fields.profile_id,
        insert_mode,
        press_enter,
        stt_provider: row.fields.stt_provider,
        llm_provider: row.fields.llm_provider,
        llm_skipped_reason: row.fields.llm_skipped_reason,
        stt_failure,
        recorded,
        preview,
        relay_outcome,
        relay_limit,
    }
}

/// 정리(D-12 출력 검사 포함). 데스크톱 `Dictation::clean` 의 받아쓰기 쪽과 같다: 프로필 체인(없으면 `llm.chain`),
/// 체인을 만들지 못하면 빈 체인(끝의 `raw`), 맨 앞 자체 서버의 준비 운전이 돌고 있으면 끝나기를 기다린다(D-60).
async fn clean(trace: &mut Trace, job: &Job, profile: Option<&Profile>, cancel: &CancelToken) {
    let assembly = &job.assembly;
    let chain = assembly.profile_llm_chain(profile).unwrap_or_else(|error| {
        tracing::warn!(utterance = %trace.id(), %error, "llm chain not built");
        LlmChain::new(
            Vec::new(),
            Duration::from_millis(u64::from(assembly.config().config.llm.budget_ms)),
        )
    });
    let defaults;
    let profile = match profile {
        Some(profile) => profile,
        None => {
            defaults = profile_defaults();
            &defaults
        }
    };
    let prompts = &assembly.config().prompts;
    // 언어 층과 합친 사전으로 조립한다(D-76, 데스크톱 받아쓰기와 같다).
    let cleaner = assembly
        .cleaner(profile, prompt_source(profile, prompts))
        .with_selected_text(job.selection.as_ref().map(|c| c.text.clone()));
    let warming = chain.entries().first().and_then(|entry| {
        let provider = entry.provider.id();
        assembly
            .warm_up_running(provider)
            .map(|running| (provider.to_owned(), running))
    });
    let id = trace.id();
    let ready = async {
        if let Some((provider, running)) = &warming
            && !running.is_finished()
        {
            tracing::info!(utterance = %id, provider, "llm waits for warm-up");
            notify(&job.listener, |l| l.on_state(SessionState::Warming));
            running.finished().await;
            notify(&job.listener, |l| l.on_state(SessionState::Cleaning));
            true
        } else {
            false
        }
    };
    trace
        .run_llm_when_ready(&chain, &cleaner, cancel, ready)
        .await;
    if let Some((provider, running)) = warming
        && cancel.is_cancelled()
        && !running.is_finished()
    {
        tracing::info!(utterance = %id, provider, "llm warm-up aborted by cancel");
        running.abort();
    }
}

/// 체인의 칸마다 [`Notifying`] 을 씌운다. 시간 제한은 그대로다.
fn notifying_chain(chain: &SttChain, listener: &Arc<dyn SessionListener>) -> Arc<SttChain> {
    let transcribed = Arc::new(AtomicU32::new(0));
    Arc::new(SttChain::new(
        chain
            .entries()
            .iter()
            .map(|entry| {
                let provider: Arc<dyn SttProvider> = Arc::new(Notifying {
                    inner: Arc::clone(&entry.provider),
                    listener: Arc::clone(listener),
                    transcribed: Arc::clone(&transcribed),
                });
                ChainEntry::new(provider, entry.timeout)
            })
            .collect(),
    ))
}

/// STT 제공자를 감싸 조각 하나가 전사될 때마다 수를 알린다(데스크톱 `TeeStt` 의 자리, 내용 없음).
struct Notifying {
    inner: Arc<dyn SttProvider>,
    listener: Arc<dyn SessionListener>,
    transcribed: Arc<AtomicU32>,
}

#[async_trait]
impl SttProvider for Notifying {
    fn id(&self) -> &str {
        self.inner.id()
    }

    fn capabilities(&self) -> SttCapabilities {
        self.inner.capabilities()
    }

    fn vocabulary_sent(&self, req: &SttRequest) -> Option<usize> {
        self.inner.vocabulary_sent(req)
    }

    async fn transcribe(
        &self,
        req: SttRequest,
        cancel: CancelToken,
    ) -> Result<SttResult, ProviderError> {
        let result = self.inner.transcribe(req, cancel).await;
        if result.is_ok() {
            let n = self.transcribed.fetch_add(1, Ordering::SeqCst) + 1;
            notify(&self.listener, |l| l.on_chunk_transcribed(n));
        }
        result
    }
}

/// 릴레이 클라이언트를 감싸 조각 답(`ChunkAck.transcribed`)이 늘 때마다 전사된 조각 수를 알린다(단계별의 [`Notifying`]
/// 자리, 내용 없음). 릴레이는 전사를 기다리지 않고 답하므로 수는 실제 전사보다 늦게 따라오고, 끝의 수는 `finish` 결과의
/// 조각 수로 알린다.
struct NotifyingPipeline {
    inner: Arc<dyn PipelineProvider>,
    listener: Arc<dyn SessionListener>,
}

#[async_trait]
impl PipelineProvider for NotifyingPipeline {
    fn id(&self) -> &str {
        self.inner.id()
    }

    async fn open(
        &self,
        start: PipelineStart,
        cancel: CancelToken,
    ) -> Result<Box<dyn PipelineSession>, ProviderError> {
        let inner = self.inner.open(start, cancel).await?;
        Ok(Box::new(NotifyingSession {
            inner,
            listener: Arc::clone(&self.listener),
            transcribed: 0,
        }))
    }
}

struct NotifyingSession {
    inner: Box<dyn PipelineSession>,
    listener: Arc<dyn SessionListener>,
    transcribed: u32,
}

#[async_trait]
impl PipelineSession for NotifyingSession {
    async fn chunk(
        &mut self,
        chunk: &AudioChunk,
        cancel: CancelToken,
    ) -> Result<ChunkAck, ProviderError> {
        let ack = self.inner.chunk(chunk, cancel).await?;
        if ack.transcribed > self.transcribed {
            self.transcribed = ack.transcribed;
            notify(&self.listener, |l| l.on_chunk_transcribed(ack.transcribed));
        }
        Ok(ack)
    }

    async fn finish(
        &mut self,
        released_at: Instant,
        cancel: CancelToken,
    ) -> Result<PipelineOutcome, ProviderError> {
        let outcome = self.inner.finish(released_at, cancel).await?;
        // 조각 답은 전사를 기다리지 않으므로 마지막 조각들의 전사는 결과에서야 안다.
        let transcribed = u32::try_from(outcome.trace.chunks.len()).unwrap_or(u32::MAX);
        if transcribed > self.transcribed {
            self.transcribed = transcribed;
            notify(&self.listener, |l| l.on_chunk_transcribed(transcribed));
        }
        Ok(outcome)
    }

    fn cancel(&mut self) {
        self.inner.cancel();
    }

    fn warming(&self) -> bool {
        self.inner.warming()
    }
}

/// Kotlin 이 밀어 넣는 PCM 을 조각으로 내는 오디오 출처. `feed` 가 리샘플링(16 kHz) → VAD 조각 나누기를 하고, 조각은
/// 채널로 녹음 세션의 펌프에 간다. 오디오는 메모리에만 있고 디스크에 쓰지 않는다(규칙 4).
pub(crate) struct FedAudio {
    state: Mutex<FedState>,
    chunks: tokio::sync::Mutex<mpsc::UnboundedReceiver<AudioChunk>>,
}

struct FedState {
    resampler: Option<StreamResampler>,
    segmenter: ChunkSegmenter,
    /// 닫히면(`stop`·`abort`) `None`. 그 뒤의 `feed` 는 버린다.
    tx: Option<mpsc::UnboundedSender<AudioChunk>>,
}

impl FedAudio {
    pub(crate) fn new(segmenter: ChunkSegmenter) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            state: Mutex::new(FedState {
                resampler: None,
                segmenter,
                tx: Some(tx),
            }),
            chunks: tokio::sync::Mutex::new(rx),
        }
    }

    /// 넣었으면 `true`, 닫혀서 버렸으면 `false`.
    fn feed(&self, samples: &[f32], sample_rate: u32) -> Result<bool, TalkloftError> {
        let mut state = self.lock();
        let FedState {
            resampler,
            segmenter,
            tx,
        } = &mut *state;
        let Some(tx) = tx.as_ref() else {
            return Ok(false);
        };
        let resampler = match resampler {
            Some(r) if r.input_rate() == sample_rate => r,
            Some(r) => {
                tracing::warn!(
                    from = r.input_rate(),
                    to = sample_rate,
                    "sample rate changed mid-session"
                );
                return Err(TalkloftError::internal("sample_rate_changed"));
            }
            None => resampler.insert(StreamResampler::new(sample_rate).map_err(|error| {
                tracing::warn!(%error, "pcm not accepted");
                TalkloftError::internal("sample_rate")
            })?),
        };
        let mut emit = |chunk: SpeechChunk| send(tx, chunk);
        resampler.push(samples, |pcm| segmenter.push(pcm, &mut emit));
        Ok(true)
    }

    /// 남은 PCM 을 조각으로 내지 않고 닫는다(취소).
    fn abort(&self) {
        let mut state = self.lock();
        state.tx = None;
        if let Some(r) = state.resampler.as_mut() {
            r.reset();
        }
        state.segmenter.reset();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, FedState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn send(tx: &mpsc::UnboundedSender<AudioChunk>, chunk: SpeechChunk) {
    tracing::debug!(chunk = ?chunk, "chunk segmented");
    // 받는 쪽(펌프)이 끝났으면(취소) 버린다.
    let _ = tx.send(AudioChunk::from(chunk));
}

#[async_trait]
impl AudioSource for FedAudio {
    fn input_device(&self) -> Option<String> {
        // 장치는 Kotlin 의 `AudioRecord` 가 고른다(D-72). 이름을 받지 않는다.
        None
    }

    async fn next_chunk(&self) -> Result<Option<AudioChunk>, AudioError> {
        Ok(self.chunks.lock().await.recv().await)
    }

    /// 녹음 끝: 리샘플러 지연선과 조각 나누기에 남은 것을 내보내고 닫는다. 두 번째부터는 아무것도 하지 않는다.
    fn stop(&self) {
        let mut state = self.lock();
        let FedState {
            resampler,
            segmenter,
            tx,
        } = &mut *state;
        let Some(tx) = tx.take() else {
            return;
        };
        let mut emit = |chunk: SpeechChunk| send(&tx, chunk);
        if let Some(r) = resampler.as_mut() {
            r.finish(|pcm| segmenter.push(pcm, &mut emit));
        }
        segmenter.finish(&mut emit);
    }
}

/// 한 번에 받아쓰기 하나. 잡은 동안 `start` 는 `NotReady { reason: "busy" }` 다.
pub(crate) struct BusyGuard(Arc<AtomicBool>);

impl BusyGuard {
    fn take(flag: &Arc<AtomicBool>) -> Result<Self, TalkloftError> {
        if flag
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            tracing::info!("dictation not started: another dictation is in progress");
            return Err(TalkloftError::not_ready("busy"));
        }
        Ok(Self(Arc::clone(flag)))
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// 콜백 실패는 버린다(받아쓰기를 멈추지 않는다).
fn notify(
    listener: &Arc<dyn SessionListener>,
    call: impl FnOnce(&dyn SessionListener) -> Result<(), SessionListenerError>,
) {
    if call(listener.as_ref()).is_err() {
        tracing::debug!("session listener failed");
    }
}

fn rms(samples: &[f32]) -> f32 {
    let sum: f32 = samples.iter().map(|s| s * s).sum();
    (sum / samples.len() as f32).sqrt().min(1.0)
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// `report_insert` 의 몸통: 입력 결과로 기록의 `status` 를 고친다(D-78). 바꾼 행이 있었으면 `true`.
pub(crate) fn report_insert(
    host: &Host,
    id: &UtteranceId,
    result: InsertResult,
) -> Result<bool, TalkloftError> {
    use UtteranceStatus::{InsertFailed, InsertUnconfirmed, Inserted};
    // 넣었으면 처리 끝의 `insert_unconfirmed` 에서도, 넣지 못한 뒤 「넣기」로 넣은 `insert_failed` 에서도 `inserted`.
    // 넣지 못했으면 `insert_failed` — `failed` 는 「입력할 글이 없음」(`final_text` NULL)이라 쓰지 않는다.
    let (from, to): (&[UtteranceStatus], UtteranceStatus) = match result {
        InsertResult::Inserted => (&[InsertUnconfirmed, InsertFailed], Inserted),
        InsertResult::Failed => (&[InsertUnconfirmed], InsertFailed),
    };
    let store = host.store().lock().unwrap_or_else(PoisonError::into_inner);
    let mut changed = false;
    for &pending in from {
        changed = store
            .update_utterance_status(id, pending, to)
            .map_err(|error| {
                tracing::warn!(utterance = %id, %error, "insert result not recorded");
                TalkloftError::Storage {
                    code: "history_db".to_owned(),
                }
            })?;
        if changed {
            break;
        }
    }
    tracing::info!(utterance = %id, result = ?result, changed, "insert reported");
    Ok(changed)
}
