//! 받아쓰기 흐름(text-insertion.md 「흐름」): 녹음 단축키 → 포커스 앱 기록 → 녹음·조각 전사 → 사전 치환 →
//! 시작한 앱이 아직 앞이면 붙여넣기, 아니면 클립보드에만(규칙 7) → 트레이스 기록.
//!
//! 사전 치환 뒤에는 core 의 `Trace::run_llm` 으로 LLM 정리를 한다(cleanup-prompt.md, 규칙 9). 정리가 결과를 내면 그것을,
//! 체인이 모두 실패하면 사전 치환 결과(`raw`)를 입력한다.
//!
//! OS·Tauri 를 만지는 일은 [`Ports`] 의 trait 뒤에 있다. 시험은 가짜 단축키 이벤트·STT·LLM·붙여넣기로 돈다.

mod command;
mod preview;
mod selection;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use talkloft_audio::LevelCallback;
use talkloft_config::bundle::Bundle;
use talkloft_config::config_file::VadConfig;
use talkloft_config::profiles::Output as ProfileOutput;
use talkloft_config::{HotkeyAction, Platform, Profile};
use talkloft_core::selection::SelectionContext;
use talkloft_core::{
    AudioChunk, AudioError, AudioSource, CancelToken, ChainEntry, Cleaner, ErrorKind,
    IntegratedPipeline, LimitHit, LlmCapabilities, LlmChain, LlmProvider, LlmRequest, LlmResult,
    Outcome, OutputMode, PipelineProvider, PipelineResult, PipelineSession, PipelineStart,
    PreviewRecord, ProfileChoice, ProfileMatcher, ProfileSource, ProviderError, RecordingSession,
    RelayLimit, Sensitive, SessionOutput, SttCapabilities, SttChain, SttProvider, SttRequest,
    SttResult, Trace, TraceContext, TraceRecorder, async_trait,
};
use talkloft_platform::{
    ClipboardOnlyReason, CommandKind, FocusError, FocusedApp, HeldHotkey, HotkeyBusy,
    HotkeyCommand, InsertOptions, KeepSelection, PasteOptions, ReceiptStatus, SelectionRead,
};
use talkloft_runtime::dictation::{profile_defaults, prompt_source};
use talkloft_runtime::logging::ContentLog;
use talkloft_runtime::recent_audio::RecentAudio;
use talkloft_runtime::relay::{self as host_relay, IntegratedStart, RelayError, UtteranceMeta};
use talkloft_runtime::{Assembly, AssemblyError, WarmUpRunning};
use talkloft_store::{
    SelectionSource, Store, UnixMillis, UtteranceId, UtteranceMode, UtteranceStatus,
};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::events::{
    ClipboardReason, CommandReason, DictationFinished, EditSource, LimitName, LimitOutcome,
    NotReadyReason, Notice, PROCESSING_STAGES, PillKeys, PillLlm, PillOutput, PillProfile,
    PillSelection, PillStage, PillState, PillTranscriptChanged, ProfilePick, RecordStyle,
    RelayFallbackReason,
};
use crate::history;
use preview::{
    Decision, Draft, EditedText, OpenPreview, Origin, PanelResult, PanelTaskKind, Synced, Target,
    newlines,
};
pub use preview::{
    EditKind, EditOpKind, EditPurpose, HeldRecordKey, PreviewBusy, PreviewChord, PreviewCommand,
    PreviewError, PreviewHeader, PreviewKeys, PreviewNote, PreviewOutcome, PreviewProfile,
    PreviewSubmit, PreviewSync, PreviewTarget, PreviewView, ReplacementHit, TraceSummary,
    VoiceFailure, VoiceStage,
};
use selection::{ReadPolicy, SELECTION_WAIT, SelectionSlot};

/// 녹음·다시 처리를 시작하지 못했다. 화면에는 `reason` 만 가고(알약의 「녹음할 수 없어요」), `detail`(Rust 오류
/// 문장)은 로그에만 남긴다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotStarted {
    pub reason: NotReadyReason,
    pub detail: String,
}

/// 마이크를 열고 녹음 하나를 시작한다. 실제 구현은 runtime 의 `open_capture` + audio 의 `RecordingSource`.
pub trait Recorder: Send + Sync {
    fn start(&self, levels: LevelCallback) -> Result<Arc<dyn Recording>, NotStarted>;
    /// 메모리에 둔 녹음(16 kHz 모노)을 `vad` 설정으로 다시 잘라 조각으로 낸다(`retry_last`). 마이크는 열지 않는다.
    /// 블로킹이다(녹음 전체에 VAD 를 돈다). `input_device` 는 원래 녹음의 장치 이름이다.
    fn replay(
        &self,
        pcm: &[f32],
        input_device: Option<String>,
        vad: &VadConfig,
    ) -> Result<Arc<dyn AudioSource>, NotStarted>;
}

/// 녹음 하나. 조각을 내는 것에 더해, 멈추면서 녹음 전체를 돌려받을 수 있다(audio `RecordingSource::stop_and_take`).
pub trait Recording: AudioSource {
    /// 녹음을 멈추고 녹음 전체(VAD 를 거치지 않은 16 kHz 모노)를 돌려받는다. 메모리에만 둔다(구현 안내 규칙 4).
    /// 이미 멈췄거나 정지가 실패했으면 `None` 이다. 조각 스트림은 [`AudioSource::stop`] 과 똑같이 끝난다.
    fn stop_and_take(&self) -> Option<Arc<[f32]>>;
}

/// 녹음이 마이크를 쥔 동안 `guard` 를 든다. 멈추면(`stop`·`stop_and_take`) 놓고, 멈추지 않고 버려져도 놓는다. 그 뒤의
/// 처리(STT·LLM)는 마이크를 쓰지 않으므로 기다리지 않는다.
pub fn hold_while_recording(
    inner: Arc<dyn Recording>,
    guard: impl Send + 'static,
) -> Arc<dyn Recording> {
    Arc::new(HeldRecording {
        inner,
        guard: Mutex::new(Some(guard)),
    })
}

struct HeldRecording<G> {
    inner: Arc<dyn Recording>,
    guard: Mutex<Option<G>>,
}

impl<G> HeldRecording<G> {
    fn release(&self) {
        let guard = self
            .guard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        drop(guard);
    }
}

#[async_trait]
impl<G: Send> AudioSource for HeldRecording<G> {
    fn input_device(&self) -> Option<String> {
        self.inner.input_device()
    }

    async fn next_chunk(&self) -> Result<Option<AudioChunk>, AudioError> {
        self.inner.next_chunk().await
    }

    fn stop(&self) {
        self.inner.stop();
        self.release();
    }
}

impl<G: Send> Recording for HeldRecording<G> {
    fn stop_and_take(&self) -> Option<Arc<[f32]>> {
        let pcm = self.inner.stop_and_take();
        self.release();
        pcm
    }
}

/// 설정의 STT 제공자 이름으로 체인을 준다. 모델이 없어 녹음해도 전사할 수 없으면 `Err`(사유).
pub trait SttSource: Send + Sync {
    fn chain(&self, provider: &str) -> Result<Arc<SttChain>, NotStarted>;
}

/// 녹음을 시작할 때의 구성과 프로필로 LLM 정리 체인을 만든다. 실제 구현은 [`ConfiguredLlm`](설정의 제공자).
/// 시험은 같은 칸·시간 제한·예산에 가짜 제공자를 넣는다.
pub trait LlmSource: Send + Sync {
    fn chain(
        &self,
        assembly: &Assembly,
        profile: Option<&Profile>,
    ) -> Result<LlmChain, AssemblyError>;

    /// 녹음이 시작된 때 이번 발화의 정리 체인 맨 앞 제공자를 준비 운전한다(D-54, [`Assembly::warm_llm`]). 결과를
    /// 기다리지 않는다. 기본은 아무것도 하지 않는다.
    fn warm(&self, _assembly: &Assembly, _profile: Option<&Profile>) {}

    /// `provider` 의 준비 운전이 지금 돌고 있으면 그것(D-60, [`Assembly::warm_up_running`]). 정리는 이것이 끝나기를
    /// 기다린 뒤 보낸다. 기본은 없음이다.
    fn warming(&self, _assembly: &Assembly, _provider: &str) -> Option<WarmUpRunning> {
        None
    }

    /// 선택 텍스트 명령 방식(D-20)의 체인: 프로필 `llm.command_chain` → 프로필 `llm.chain` → `llm.chain`
    /// ([`Assembly::profile_command_chain`]).
    fn command_chain(
        &self,
        assembly: &Assembly,
        profile: Option<&Profile>,
    ) -> Result<LlmChain, AssemblyError> {
        assembly.profile_command_chain(profile)
    }

    /// 미리보기 패널의 글을 지시로 고치는(D-92) 체인: `command_chain` 과 같은 제공자에 긴 시간 제한
    /// ([`Assembly::profile_edit_chain`]).
    fn edit_chain(
        &self,
        assembly: &Assembly,
        profile: Option<&Profile>,
    ) -> Result<LlmChain, AssemblyError> {
        assembly.profile_edit_chain(profile)
    }

    /// 명령 방식의 녹음이 시작된 때 그 체인 맨 앞 제공자를 준비 운전한다([`Assembly::warm_command_llm`]). 기본은 아무것도
    /// 하지 않는다.
    fn warm_command(&self, _assembly: &Assembly, _profile: Option<&Profile>) {}

    /// 이 받아쓰기를 통합 처리(D-74)로 할 것: 프로필 `pipeline.mode`(없으면 기기 값)가 `integrated` 이고 쓰는 릴레이가
    /// 있으면 그 릴레이와 묶음(선택 텍스트 없이 — 맥락은 세션을 열 때 [`RelayOpen`] 이 싣는다), 아니면 `None`(단계별). 기본은
    /// host 의 [`Assembly::integrated_pipeline`] 이다(ffi 와 같은 고르기). 시험은 가짜 릴레이를 넣는다.
    fn integrated(
        &self,
        assembly: &Assembly,
        profile: Option<&Profile>,
        meta: UtteranceMeta,
    ) -> Result<Option<IntegratedStart>, RelayError> {
        assembly.integrated_pipeline(profile, None, meta)
    }
}

/// 설정의 체인(프로필 `llm.chain`, 없으면 `llm.chain`)과 제공자를 그대로 쓴다([`Assembly::profile_llm_chain`]).
pub struct ConfiguredLlm;

impl LlmSource for ConfiguredLlm {
    fn chain(
        &self,
        assembly: &Assembly,
        profile: Option<&Profile>,
    ) -> Result<LlmChain, AssemblyError> {
        assembly.profile_llm_chain(profile)
    }

    fn warm(&self, assembly: &Assembly, profile: Option<&Profile>) {
        // 작업 핸들은 버린다 — 준비 운전은 녹음·처리와 상관없이 제 시간 제한까지 돈다.
        drop(assembly.warm_llm(profile));
    }

    fn warm_command(&self, assembly: &Assembly, profile: Option<&Profile>) {
        drop(assembly.warm_command_llm(profile));
    }

    fn warming(&self, assembly: &Assembly, provider: &str) -> Option<WarmUpRunning> {
        assembly.warm_up_running(provider)
    }
}

/// 포커스 앱 읽기와 입력. 블로킹이다(붙여넣기는 메인 스레드 작업과 앞 붙여넣기의 정산을 기다린다) — 흐름은
/// `spawn_blocking` 으로 부른다.
pub trait Output: Send + Sync {
    fn focused_app(&self) -> Result<FocusedApp, FocusError>;
    /// 앞 붙여넣기 거래가 끝나기를 기다린 뒤 입력한다. `cancel` 은 그 기다림 뒤 클립보드를 건드리기 전에 다시
    /// 본다 — 취소됐으면 아무것도 하지 않고 [`Delivery::Cancelled`].
    fn insert(
        &self,
        text: &str,
        started_in: &FocusedApp,
        options: &InsertOptions,
        cancel: CancelToken,
    ) -> Delivery;
    /// `target` 을 앞으로 가져온다(미리보기에서 「원래 앱에 넣기」). 요청을 보냈으면 `true`. 블로킹이다.
    fn activate(&self, target: &FocusedApp) -> bool;
    /// 지금 앞에 있는 앱의 선택 텍스트를 접근성 API 로 읽는다(D-20, platform `read_selection`). 블로킹이지만 짧다
    /// (요청마다 0.1초 상한). 기본은 선택 없음(시험용 구현).
    fn read_selection(&self) -> SelectionRead {
        SelectionRead::Nothing
    }
    /// 복사 키로 선택 텍스트를 읽고 클립보드를 되돌린다(platform `Paster::copy_selection`). 블로킹이다(수백 ms).
    /// 복사된 것이 없으면 `None`. 기본은 `None`.
    fn copy_selection(&self) -> Option<Sensitive<String>> {
        None
    }
    /// `text` 를 클립보드 기록 제외 표시와 함께 클립보드에 올린다(text-insertion.md 「클립보드 기록 제외」, platform
    /// `Paster::copy_to_clipboard`). 앞 붙여넣기 거래가 끝나기를 기다린다 — 그 되돌리기가 올린 것을 덮지 않게.
    /// 블로킹이다. 오류 문장에 내용은 없다. 기본은 지원하지 않음(시험용 구현).
    fn copy_to_clipboard(&self, text: &str) -> Result<(), String> {
        let _ = text;
        Err("clipboard not supported".into())
    }
}

/// 입력 결과.
pub enum Delivery {
    /// 붙여넣기 키를 보냈다. 영수증은 [`PendingReceipt::wait`] 로 받는다(최대 platform `SETTLE_WAIT_LIMIT`, 약 10초).
    Pasted(Box<dyn PendingReceipt>),
    /// 텍스트를 클립보드에 남겼다.
    ClipboardOnly(ClipboardOnlyReason),
    /// 붙여넣지도 클립보드에 남기지도 못했다. 사유에 내용은 없다.
    Lost(String),
    /// 입력하기 전에 취소됐다. 클립보드도 건드리지 않았다.
    Cancelled,
}

pub trait PendingReceipt: Send {
    fn wait(self: Box<Self>) -> ReceiptStatus;
}

/// 단축키 서비스에 녹음·처리 중인지 알린다(`cancel` 은 그동안만 가로챈다). 미리보기 패널만 열려 있고
/// 키를 잃었으면 [`HotkeyBusy::CancelOnly`] 다(D-59, [`State::busy_level`]).
pub trait HotkeyControl: Send + Sync {
    fn set_busy(&self, busy: HotkeyBusy);
    /// 녹음이 단축키 밖에서 끝났다(취소, 시작 실패). 녹음 단축키 상태를 처음으로 되돌린다.
    fn recording_ended(&self);
    /// 화면이 다른 키를 받았다. 수정 키만 쓴 녹음 단축키의 누름에 이어 왔고 그 누름이 명령을 냈으면, 앞선 명령 뒤에
    /// [`CommandKind::Chord`] 가 오고 그 `at` 을 돌려준다. `held` 는 platform `HotkeyRouter::chord` 를 본다.
    fn chord(&self, held: Vec<HeldHotkey>) -> Option<std::time::Instant>;
}

/// 화면으로 보내는 것. 실제 구현은 Tauri 이벤트와 녹음 알약 창.
pub trait UiEvents: Send + Sync {
    fn pill(&self, state: PillState);
    /// 알림 여러 개를 차례로 보인다. 앞 알림이 닫힐 때 다음을 띄우고, 그 사이 다른 상태가 오면 남은 것은 버린다.
    fn pill_sequence(&self, states: Vec<PillState>);
    fn levels(&self, levels: Vec<f32>);
    fn finished(&self, finished: DictationFinished);
    fn open_editor(&self, id: UtteranceId, source: EditSource);
    /// 녹음 중인 발화에 조각 텍스트가 붙었다. 텍스트는 넘기지 않는다 — 화면이 [`Dictation::partial_transcript`] 로 읽는다.
    fn transcript_changed(&self, changed: PillTranscriptChanged);
    /// 미리보기 패널을 띄운다(`Some`, 그 발화) 또는 닫는다(`None`). 글은 넘기지 않는다 — 패널이
    /// [`Dictation::preview_view`] 로 읽는다.
    fn preview(&self, open: Option<UtteranceId>);
    /// 열린 패널의 상태(작업·결과·알림·기다리는 수)가 바뀌었다(D-61). 화면은 다시 읽는다. 내용은 싣지 않는다. 기본은 아무것도 하지 않는다(패널이 없는 시험용 구현).
    fn preview_changed(&self, _id: UtteranceId) {}
    /// 닫은 미리보기 패널이 윈도 서버의 화면에서 내려갔는지 한 번 본다(D-63). 내려가기 전에 보낸 키는 패널(우리
    /// 프로세스)로 갈 수 있다. 블로킹이지만 짧다. 기본은 내려갔다(패널이 없는 시험용 구현).
    fn preview_off_screen(&self) -> bool {
        true
    }
}

pub struct Ports {
    pub recorder: Arc<dyn Recorder>,
    pub stt: Arc<dyn SttSource>,
    pub llm: Arc<dyn LlmSource>,
    pub output: Arc<dyn Output>,
    pub hotkeys: Arc<dyn HotkeyControl>,
    pub ui: Arc<dyn UiEvents>,
}

/// 흐름이 쓰는 runtime 쪽 값.
pub struct Context {
    pub platform: Platform,
    /// 지금 구성. 발화 하나는 녹음을 시작할 때 받은 것을 끝까지 쓴다(providers.md 「동시성과 취소」).
    pub assembly: Arc<dyn Fn() -> Arc<Assembly> + Send + Sync>,
    pub store: Arc<Mutex<Store>>,
    pub device_id: talkloft_store::DeviceId,
    pub traces: TraceRecorder,
    /// 내용 디버그 모드(logging.md). 켜져 있을 때만 받아쓴 내용을 `content-*.log` 에 따로 쓴다. 일반 로그에는 쓰지 않는다.
    pub content: Option<ContentLog>,
    /// 최근 오디오 보관(D-17). `history.keep_recent_audio` 가 켜져 있을 때만 녹음을 쓴다(구현 안내 규칙 4).
    pub recent_audio: RecentAudio,
    /// 데이터 폴더. 한도 알림을 언제 보였는지 여기에 둔다(host `limit_notice`).
    pub data_dir: PathBuf,
}

/// 발화 하나를 끝낸 결과(시험과 로그용).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Processed {
    pub id: UtteranceId,
    pub status: UtteranceStatus,
}

pub struct Dictation {
    ctx: Context,
    ports: Ports,
    state: Mutex<State>,
    /// 미리보기 패널의 차례. 패널은 쓰기로 쥐어 한 번에 하나이고(두 발화가 함께 미리보기로 가면 뒤 것은 앞 패널이 닫힐
    /// 때까지 기다린다), 다른 입력(다른 발화·`retry_last`·`paste_last`)은 읽기로 쥐어 패널이 열린 동안 기다린다 — 패널은
    /// 비활성 키 패널이라 대상 앱이 앞에 남아 같은 앱 확인을 지나고, 붙여넣기 키는 키 윈도인 패널로 간다. 패널의
    /// 발화는 자기 입력을 마칠 때까지 쥔다. 공정 잠금이라 기다린 차례대로 간다.
    panel_gate: Arc<tokio::sync::RwLock<()>>,
    /// 녹음 자리가 비었다([`State::end_recording`], 시작 실패). 녹음 뒤로 미룬 패널이 기다린다([`Dictation::open_in_turn`]).
    recording_ended: tokio::sync::Notify,
    /// 음성 수정이 쓸 글이 정해졌다([`Dictation::wait_for_text`]).
    text_locked: tokio::sync::Notify,
    /// 조합 하나를 처리했다([`State::chorded`]).
    chorded: tokio::sync::Notify,
    /// 발화 하나가 기록까지 마쳤다(앱 종료가 기다린다, [`Dictation::close_preview_on_exit`]).
    settled: tokio::sync::Notify,
    /// 단축키 서비스에 마지막으로 넘긴 단계. 잠금이 넘기기를 한 번에 하나로 묶는다([`Dictation::sync_busy`]).
    busy: Mutex<Option<HotkeyBusy>>,
    /// 처리 작업을 띄우는 런타임. 공개 진입점은 이것에 들어간 뒤 일한다([`Dictation::entered`]) — 동기 Tauri 명령은
    /// 메인 스레드에서 돌아 Tokio 문맥이 없다(판단 기록 「앱 확인 결함 1」).
    runtime: tokio::runtime::Handle,
}

#[derive(Default)]
struct State {
    recording: Option<Active>,
    /// 보통 녹음을 여는 중이다(마이크를 여는 동안, [`Starting`]). 그 사이 패널이 열리면 녹음과 겹치므로 패널은 이것도
    /// 녹음 중으로 본다.
    starting: bool,
    /// 처리 중인 발화.
    processing: HashMap<UtteranceId, Processing>,
    /// 다음에 처리로 넘어갈 발화의 차례([`Processing::order`]).
    next_order: u64,
    /// 처리 중인 발화가 마지막으로 알약에 보인(녹음 중이거나 패널이 열려 못 보였으면 보일) 처리 상태. 패널이 닫히면
    /// 이것으로 되돌린다([`State::pill_after_panel`]). [`Dictation::settle`] 이 지운다.
    processing_pills: HashMap<UtteranceId, PillState>,
    /// `retry_last` 가 다시 처리할 마지막 녹음 하나.
    last_audio: Option<LastAudio>,
    /// 처리 중인 `retry_last` 의 발화. 이 동안 다시 누른 `retry_last` 는 무시한다(결정 25).
    retry_in_flight: Option<UtteranceId>,
    /// 녹음 중에 끝난 앞 발화의 알림(오래된 것부터). 그 녹음의 처리가 끝나면 보인다([`Dictation::settle`]).
    carried: Vec<Notice>,
    /// 열려 있는 미리보기 패널. 그 발화는 `processing` 에 남지만 바쁨(`cancel` 등록)에 넣지 않는다 — 패널만 열려
    /// 있고 패널이 키를 잃었으면 `cancel` 만 등록하고(D-59) 전역 `cancel` 은 패널을 `Esc` 와 같게 닫는다.
    preview: Option<OpenPreview>,
    /// 마지막 녹음 단축키 명령이 패널에 한 일. 그 누름이 조합이었다고 알려 오면([`CommandKind::Chord`]) 본다.
    press: Option<(std::time::Instant, PressEffect)>,
    /// 마지막으로 처리한 조합과 그 답([`Dictation::preview_chord`] 가 기다린다).
    chorded: Option<(std::time::Instant, PreviewChord)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PressEffect {
    /// 음성 수정을 시작했거나, 시작하려다 까닭을 알렸다.
    Started,
    /// 도는 음성 수정의 녹음을 끝냈다.
    Ended,
}

/// 처리 중인 발화 하나.
struct Processing {
    /// 취소 단축키가 켠다.
    cancel: CancelToken,
    /// 발화 순서. 기다리는 패널은 이 순서로 연다.
    order: u64,
    /// 결과가 나왔고 차례를 기다린다.
    waiting: Option<Waiting>,
}

/// 결과가 나온 발화가 기다리는 것.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waiting {
    /// 제 패널을 열 차례(앞 패널, 진행 중인 녹음).
    Panel,
    /// 앞 발화의 패널이 닫히고 입력할 차례.
    Input,
}

impl State {
    fn begin_processing(&mut self, id: UtteranceId, cancel: CancelToken) {
        let order = self.next_order;
        self.next_order += 1;
        self.processing.insert(
            id,
            Processing {
                cancel,
                order,
                waiting: None,
            },
        );
    }

    /// 녹음 자리를 비운다(`only` 가 참인 녹음일 때만). 보통 녹음이면 같은 잠금 안에서 처리 중으로 옮긴다 — 자리가 빈 것을 보고
    /// 열리는 앞 발화의 패널이 이 발화를 「기다리는 받아쓰기」에서 빠뜨리지 않는다.
    ///
    /// 자리를 비우는 길은 이것과 [`Dictation::abort_command`] 뿐이다. 부른 쪽은 [`Dictation::recording_ended`] 를 알린다
    /// ([`Dictation::end_recording`]). 빠뜨리면 미룬 패널이 다음 녹음이 끝날 때까지 열리지 않는다.
    fn end_recording(&mut self, only: impl FnOnce(&Active) -> bool) -> Option<Active> {
        let active = self.recording.take_if(|active| only(active))?;
        if !active.job.voice {
            self.begin_processing(active.job.id, active.job.cancel.clone());
        }
        Some(active)
    }

    /// 패널 안의 작업을 멈춘다. 작업이 실제로 멈추기를 기다리지 않고 바로 비운다 — 늦게 온 결과는 작업이 없어 버려진다.
    /// 음성 수정을 녹음하던 중이면 그 녹음도 꺼낸다. 부른 쪽은 [`Dictation::panel_task_stopped`] 를 부른다.
    fn stop_panel_task(&mut self) -> Option<(UtteranceId, Option<Active>)> {
        let open = self.preview.as_mut()?;
        let panel = open.id;
        open.end_task()?.cancel.cancel();
        Some((panel, self.end_recording(|active| active.job.voice)))
    }

    /// 패널이 열리기를 기다리는 발화가 있다(알약의 「앞 글이 확인을 기다려요」, `paste_last` 거절).
    fn panel_waiting(&self) -> bool {
        self.processing
            .values()
            .any(|p| p.waiting == Some(Waiting::Panel))
    }

    /// 발화 `id` 보다 앞선 발화가 패널을 기다린다.
    fn earlier_panel_waiting(&self, id: UtteranceId) -> bool {
        let Some(own) = self.processing.get(&id) else {
            return false;
        };
        self.processing
            .values()
            .any(|p| p.waiting == Some(Waiting::Panel) && p.order < own.order)
    }

    /// 지금의 녹음 알약. 녹음 중이 아니거나 패널의 음성 수정이면(패널 안에 보인다) `None`.
    fn recording_pill(&self) -> Option<PillState> {
        let waiting = self.panel_waiting();
        self.recording
            .as_ref()
            .filter(|active| !active.job.voice)
            .map(|active| active.pill(waiting))
    }

    /// 처리 알약을 띄울 자리가 없다: 녹음 중이거나, 같은 자리에 패널이 열려 있다.
    fn processing_pill_hidden(&self) -> bool {
        self.recording.is_some() || self.preview.is_some()
    }

    /// 사용자의 결정을 아직 기다리는 패널. 결정한 뒤 창이 닫히기까지의 패널은 조작도 알림도 받지 않는다.
    fn live_preview(&mut self) -> Option<&mut OpenPreview> {
        self.preview.as_mut().filter(|open| open.decision.is_some())
    }

    /// 패널의 작업 `generation` 이 아직 돌면 그 패널.
    fn panel_task(&mut self, id: UtteranceId, generation: u64) -> Option<&mut OpenPreview> {
        self.live_preview()
            .filter(|open| open.id == id && open.runs(generation))
    }

    /// 열린 미리보기 패널의 발화 말고 처리 중인 발화가 있다(바쁨, `cancel` 등록).
    fn processing_besides_panel(&self) -> bool {
        self.processing_count_besides_panel() > 0
    }

    /// 단축키를 어디까지 등록할지(D-59): 녹음 중이면 녹음 중에만 쓰는 키까지, 패널 말고 처리 중인 발화가 있거나 패널만
    /// 열려 있고 키를 잃었으면 `cancel` 만, 아니면 내린다. 패널만 열려 있고 키를 가진 동안은 등록하지 않는다 — 막기
    /// 모드라 등록하면 패널의 `Esc`(겹쳐 뜬 것 닫기, 한글 조합 끝내기)까지 전역 `cancel` 이 삼킨다.
    fn busy_level(&self) -> HotkeyBusy {
        if self
            .recording
            .as_ref()
            .is_some_and(|a| a.job.selection.included() && !a.job.command)
        {
            // 선택 텍스트를 맥락으로 넣은 녹음 중에만 `Backspace`(빼기)를 등록한다(D-20). 명령 방식은 선택 텍스트가 고칠
            // 대상이라 뺄 뜻이 없어 등록하지 않는다 — 대상 앱의 `Backspace` 를 가로채지 않는다.
            HotkeyBusy::Selection
        } else if self.recording.is_some() {
            HotkeyBusy::Recording
        } else if self.processing_besides_panel()
            || self.preview.as_ref().is_some_and(|open| !open.has_key)
        {
            HotkeyBusy::CancelOnly
        } else {
            HotkeyBusy::Idle
        }
    }

    /// 패널 `closed` 가 닫힌 뒤의 알약: 아직 처리 중인 다른 발화 중 가장 앞선 것의 처리 상태. 결과가 나와 차례를 기다리는
    /// 발화는 곧 입력하거나 패널을 열므로 보지 않는다.
    fn pill_after_panel(&self, closed: UtteranceId) -> Option<PillState> {
        if self.processing_pill_hidden() {
            return None;
        }
        self.processing
            .iter()
            .filter(|(id, p)| **id != closed && p.waiting.is_none())
            .min_by_key(|(_, p)| p.order)
            .and_then(|(id, _)| self.processing_pills.get(id))
            .cloned()
    }

    fn processing_count_besides_panel(&self) -> usize {
        let panel = self.preview.as_ref().map(|p| p.id);
        self.processing
            .keys()
            .filter(|id| Some(**id) != panel)
            .count()
    }

    /// 패널 뒤에 기다리는 받아쓰기 수: 열린 패널의 발화 말고 처리 중인 발화. 패널은 녹음이 끝난 뒤에만 열리고
    /// ([`Dictation::open_in_turn`]) 열린 동안의 녹음은 음성 수정(D-61)뿐이라 녹음은 세지 않는다.
    fn waiting_behind_panel(&self) -> u32 {
        u32::try_from(self.processing_count_besides_panel()).unwrap_or(u32::MAX)
    }

    /// 열린 패널의 지금 상태. `⌘1`~`⌘9` 는 지금 구성의 프로필이다(D-61).
    fn preview_view(&self, assembly: &Arc<Assembly>) -> Option<PreviewView> {
        let waiting = self.waiting_behind_panel();
        self.preview.as_ref().map(|open| {
            let current = open.results[open.draft.result].profile_id.as_deref();
            // 명령 방식의 패널은 다시 정리를 받지 않는다.
            let profiles = preview::reclean_profiles(assembly)
                .into_iter()
                .filter(|_| open.command.is_none())
                .zip(1u32..)
                .map(|((_, p), number)| PreviewProfile {
                    number,
                    id: p.id.clone(),
                    name: p.display_name().to_owned(),
                    name_is_default: crate::default_profile_name::is_default_name(
                        &p.id,
                        p.name.as_deref(),
                    ),
                    color: p.display.color.clone(),
                    current: current == Some(p.id.as_str()),
                })
                .collect();
            open.view(waiting, profiles, assembly)
        })
    }
}

/// 녹음 중인 발화.
struct Active {
    session: RecordingSession,
    /// 세션과 같은 녹음. 키를 뗀 순간 처리 작업을 기다리지 않고 마이크를 멈추고 녹음 전체를 받으려고 따로 쥔다.
    source: Arc<dyn Recording>,
    job: Job,
    /// 지금까지 전사된 조각 텍스트(알약 표시용).
    partial: Arc<Partial>,
    /// 알약의 경과 시간 기준(UTC 밀리초). 선택 텍스트 표시가 바뀌어 녹음 상태를 다시 보낼 때 그대로 쓴다.
    started_at_ms: f64,
    /// 통합 처리 녹음에서 릴레이가 정리 모델을 올리는 중이다(알약의 `warming`).
    warming: bool,
    /// 알약의 단추 옆에 보일 단축키.
    keys: PillKeys,
}

impl Active {
    /// 지금의 녹음 알약. `panel_waiting` 은 [`State::panel_waiting`] 이다.
    fn pill(&self, panel_waiting: bool) -> PillState {
        PillState::Recording {
            utterance_id: self.job.id.to_string(),
            profile: self.job.pill.clone(),
            started_at_ms: self.started_at_ms,
            selection: pill_selection(
                &self.job.selection,
                self.job.command,
                self.job.integrated.is_some(),
            ),
            warming: self.warming,
            output: self.job.output(),
            preview_waiting: panel_waiting,
            keys: self.keys.clone(),
        }
    }

    /// `only` 가 있으면 그 발화의 녹음인가. 알약의 단추는 자기가 보던 발화를 싣고, 단축키는 싣지 않는다.
    fn is(&self, only: Option<&str>) -> bool {
        only.is_none_or(|id| self.job.id.to_string() == id)
    }
}

/// 녹음 중인 발화의 조각 텍스트(floating-ui.md 「상태와 화면」의 녹음 줄). 받아쓴 내용이라 로그에 남기지 않고(규칙 3),
/// 화면이 명령으로 읽어 간다. 키를 떼면 닫아 꼬리 조각은 더 모으지 않는다 — 처리 중 알약은 조각 텍스트를 보이지 않는다.
struct Partial {
    /// `None` 이면 닫혔다.
    text: Mutex<Option<Sensitive<String>>>,
    chunks: std::sync::atomic::AtomicU32,
}

impl Partial {
    fn open() -> Self {
        Self {
            text: Mutex::new(Some(Sensitive::default())),
            chunks: std::sync::atomic::AtomicU32::new(0),
        }
    }

    /// 조각 텍스트를 하나 붙인다. core 의 `raw_text` 처럼 앞뒤 공백을 걷고 공백 하나로 잇는다. 붙였으면 조각 수.
    fn push(&self, chunk: &str) -> Option<u32> {
        let chunk = chunk.trim();
        if chunk.is_empty() {
            return None;
        }
        let mut text = self.text.lock().unwrap_or_else(PoisonError::into_inner);
        let text = text.as_mut()?;
        let mut joined = text.expose().clone();
        if !joined.is_empty() {
            joined.push(' ');
        }
        joined.push_str(chunk);
        *text = Sensitive::new(joined);
        Some(
            self.chunks
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                + 1,
        )
    }

    fn close(&self) {
        *self.text.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn get(&self) -> Option<Sensitive<String>> {
        self.text
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// STT 제공자를 감싸 성공한 조각 텍스트를 [`Partial`] 에 붙인다. 체인·시간 제한·취소는 그대로다.
struct TeeStt {
    inner: Arc<dyn SttProvider>,
    partial: Arc<Partial>,
    ui: Arc<dyn UiEvents>,
}

#[async_trait]
impl SttProvider for TeeStt {
    fn id(&self) -> &str {
        self.inner.id()
    }

    fn capabilities(&self) -> SttCapabilities {
        self.inner.capabilities()
    }

    async fn transcribe(
        &self,
        req: SttRequest,
        cancel: CancelToken,
    ) -> Result<SttResult, ProviderError> {
        let result = self.inner.transcribe(req, cancel).await;
        if let Ok(ok) = &result
            && let Some(chunks) = self.partial.push(ok.text.expose())
        {
            self.ui.transcript_changed(PillTranscriptChanged { chunks });
        }
        result
    }
}

/// 체인의 칸마다 [`TeeStt`] 를 씌운다. 시간 제한은 [`timed_chain`].
fn tee_chain(
    chain: &SttChain,
    assembly: &Assembly,
    partial: &Arc<Partial>,
    ui: &Arc<dyn UiEvents>,
) -> Arc<SttChain> {
    timed_chain(chain, assembly, |inner| {
        Arc::new(TeeStt {
            inner,
            partial: Arc::clone(partial),
            ui: Arc::clone(ui),
        })
    })
}

/// 칸마다 녹음을 시작할 때의 구성이 정한 STT 시간 제한을 둔다([`Assembly::stt_chain`], 결정 7). [`SttSource`] 가 준
/// 체인의 시간 제한은 버린다 — 제공자를 올리는 쪽은 설정을 모르고, 설정을 다시 읽어도 진행 중인 발화는 시작할 때의
/// 값을 끝까지 쓴다.
fn timed_chain(
    chain: &SttChain,
    assembly: &Assembly,
    wrap: impl Fn(Arc<dyn SttProvider>) -> Arc<dyn SttProvider>,
) -> Arc<SttChain> {
    Arc::new(
        assembly.stt_chain(
            chain
                .entries()
                .iter()
                .map(|entry| wrap(Arc::clone(&entry.provider))),
        ),
    )
}

/// 패널의 작업이 LLM 에 보낼 것([`Dictation::ask_for_panel`]).
struct PanelRequest {
    assembly: Arc<Assembly>,
    chain: LlmChain,
    cleaner: Cleaner,
    /// 체인의 예산을 재기 시작하는 때.
    budget_from: Instant,
}

/// 체인을 만들지 못하면(설정 검증이 막지 못한 제공자 이름) 빈 체인이다. 부르면 `fallback_no_provider` 로 끝난다.
fn built_chain(id: UtteranceId, chain: Result<LlmChain, AssemblyError>) -> LlmChain {
    chain.unwrap_or_else(|error| {
        tracing::warn!(utterance = %id, %error, "llm chain not built");
        LlmChain::new(Vec::new(), Duration::ZERO)
    })
}

/// LLM 제공자를 감싸 요청을 보내기 직전에 그 제공자를 알약에 보인다. 체인이 폴백하면 다음 칸이 다시 보이므로 알약은
/// 지금 부르는 제공자를 따라간다. 요청·응답·시간 제한·취소는 그대로다.
struct ShownLlm {
    inner: Arc<dyn LlmProvider>,
    /// 알약에 보일 체인 칸(제공자 이름과 설정의 모델).
    shown: PillLlm,
    dictation: Arc<Dictation>,
    id: UtteranceId,
    pill: Option<PillProfile>,
    cancel: CancelToken,
}

#[async_trait]
impl LlmProvider for ShownLlm {
    fn id(&self) -> &str {
        self.inner.id()
    }

    fn capabilities(&self) -> LlmCapabilities {
        self.inner.capabilities()
    }

    fn request_params(&self, req: &LlmRequest) -> Option<serde_json::Value> {
        self.inner.request_params(req)
    }

    async fn complete(
        &self,
        req: LlmRequest,
        cancel: CancelToken,
    ) -> Result<LlmResult, ProviderError> {
        self.dictation.show_stage(
            self.id,
            self.pill.clone(),
            &self.cancel,
            PillStage::Cleaning {
                llm: Some(self.shown.clone()),
                loading_model: false,
            },
        );
        self.inner.complete(req, cancel).await
    }
}

/// 알약에 보일 체인 칸. 모델은 제공자 설정의 `model` 이고 표시 이름은 화면이 만든다(events.rs [`PillLlm`]).
fn shown_llm(assembly: &Assembly, provider: &str) -> PillLlm {
    PillLlm {
        provider: provider.to_owned(),
        model: assembly
            .config()
            .config
            .llm
            .providers
            .get(provider)
            .map(|p| p.model.clone()),
    }
}

/// 통합 처리(D-74) 세션 열기를 그 발화의 선택 텍스트가 정해질 때까지 미루고 그때의 맥락을 묶음에 싣는다(D-20 맥락 방식).
/// 접근성으로 읽은 선택은 녹음 시작에서 바로 정해지고, 복사 키 대체는 [`SELECTION_WAIT`] 까지 기다린다. 미루는 동안 조각은
/// core 의 녹음 세션이 메모리에 쌓아 둔다(열린 뒤 순서대로 올린다). 실은 묶음은 기록의 프롬프트([`host_relay::
/// record_integrated_prompt`])에 쓰려고 [`RelayOpen::sent`] 에 남긴다.
///
/// 열린 뒤 `Backspace` 로 맥락을 빼면 [`Dictation::drop_selection`] 이 그 발화의 릴레이 세션을 버린다
/// ([`RecordingSession::abandon_integrated`]).
struct RelayOpen {
    inner: Arc<dyn PipelineProvider>,
    slot: Arc<SelectionSlot>,
    assembly: Arc<Assembly>,
    /// 그 발화의 프로필(설정의 `profiles` 번호).
    profile: Option<usize>,
    /// 선택 텍스트 없이 만든 묶음.
    bundle: Bundle,
    /// 실제로 실은 묶음. 세션을 열기 전이면 `None`.
    sent: Arc<Mutex<Option<Bundle>>>,
}

#[async_trait]
impl PipelineProvider for RelayOpen {
    fn id(&self) -> &str {
        self.inner.id()
    }

    async fn open(
        &self,
        mut start: PipelineStart,
        cancel: CancelToken,
    ) -> Result<Box<dyn PipelineSession>, ProviderError> {
        let context = self.slot.for_relay(SELECTION_WAIT).await;
        let bundle = match &context {
            Some(context) => {
                let profile = self
                    .profile
                    .map(|i| &self.assembly.config().profiles.profiles[i]);
                host_relay::bundle(self.assembly.config(), profile, Some(&context.text))
            }
            None => self.bundle.clone(),
        };
        // 글자 수만(규칙 3).
        tracing::info!(
            relay = self.inner.id(),
            selection_chars = context.as_ref().map(SelectionContext::chars),
            "integrated session opens"
        );
        start.bundle = host_relay::pipeline_bundle(&bundle);
        *self.sent.lock().unwrap_or_else(PoisonError::into_inner) = Some(bundle);
        self.inner.open(start, cancel).await
    }
}

/// 마지막 발화의 오디오(hotkeys-profiles.md 「전역 단축키 목록」). 메모리에만 두고, 다음 녹음이 시작되거나 앱이 끝나면
/// 버린다. 녹음 중에 취소한 녹음은 남기지 않는다 — 취소는 녹음을 버리는 것이다.
#[derive(Clone)]
struct LastAudio {
    pcm: Arc<[f32]>,
    input_device: Option<String>,
    /// 원래 발화의 프로필과 고른 방식. 다시 처리할 때 지금 `profiles.yaml` 에서 다시 찾는다.
    profile: Option<(String, ProfileSource)>,
}

/// 녹음을 시작할 때 정한 것. 처리 끝까지 그대로 쓴다.
struct Job {
    id: UtteranceId,
    cancel: CancelToken,
    focus: FocusedApp,
    choice: Option<ProfileChoice>,
    assembly: Arc<Assembly>,
    pill: Option<PillProfile>,
    /// 녹음 단축키로 끝냈으면 그 방식(`DictationFinished::record_style`). 끝낼 때 넣는다.
    record_style: Option<RecordStyle>,
    /// `retry_last` 의 다시 처리다. LLM 발화 예산을 누른 때가 아니라 다시 전사가 끝난 때부터 잰다([`Dictation::process`]).
    retry: bool,
    /// 이번 발화만 미리보기로 바꿨다([`Dictation::toggle_preview_this_time`], floating-ui.md 「입력 방식」).
    this_time: Arc<AtomicBool>,
    /// 열린 패널의 음성 수정 녹음이다(D-61). 발화가 아니라 패널의 작업이라 따로 처리한다.
    voice: bool,
    /// 이번 발화의 선택 텍스트(D-20 맥락 방식). `retry_last`·음성 수정은 비어 있다.
    selection: Arc<SelectionSlot>,
    /// 선택 텍스트 명령 방식(`edit_selection`, D-20)의 녹음이다. 말은 지시이고 `selection` 을 다시 써서 대체한다.
    command: bool,
    /// 녹음 전체(VAD 를 거치지 않은 16 kHz 모노). 최근 오디오 보관(D-17)을 켰으면 기록과 함께 남긴다. 녹음 중에 취소했으면
    /// 없다 — 취소는 녹음을 버리는 것이다.
    audio: Option<Arc<[f32]>>,
    /// 통합 처리(D-74)로 시작했다. 릴레이에 실은 묶음([`RelayOpen::sent`]) — 기록의 프롬프트를 이것으로 만든다.
    integrated: Option<Arc<Mutex<Option<Bundle>>>>,
}

impl Job {
    fn profile(&self) -> Option<&Profile> {
        self.choice
            .as_ref()
            .map(|c| &self.assembly.config().profiles.profiles[c.index])
    }

    /// 선택 텍스트가 `context` 이고 「이번만 미리보기」가 `this_time` 일 때의 입력 방식. 처리([`Dictation::process`])와 알약
    /// ([`Self::output`])이 같이 써서, 알약이 보인 것과 실제 동작이 어긋나지 않게 한다.
    ///
    /// 맥락으로 쓴 선택이 편집할 수 없는 곳에 있거나 판단할 수 없으면 프로필과 상관없이 미리보기다(selection-context.md
    /// 「맥락 방식의 입력 위치」).
    fn output_mode(&self, context: Option<&SelectionContext>, this_time: bool) -> OutputMode {
        if self.command || context.is_some_and(|c| c.editable != Some(true)) {
            return OutputMode::Preview;
        }
        talkloft_core::preview::output_mode(
            self.profile().map(|p| p.output.mode).unwrap_or_default(),
            this_time,
        )
    }

    /// 지금 이 녹음을 끝내면 될 입력 방식(알약의 「미리보기」). 패널의 음성 수정은 입력할 글이 아니라 `None`.
    fn output(&self) -> Option<PillOutput> {
        if self.voice {
            return None;
        }
        let context = self.selection.context();
        let always = self.output_mode(context.as_ref(), false) == OutputMode::Preview;
        Some(if always {
            PillOutput::Always
        } else if self.this_time.load(Ordering::SeqCst) {
            PillOutput::ThisTime
        } else {
            PillOutput::Auto
        })
    }
}

impl Dictation {
    /// 런타임은 만드는 스레드의 것이고, 문맥이 없으면 앱의 런타임(`tauri::async_runtime`, async 명령이 도는 곳)이다.
    pub fn new(ctx: Context, ports: Ports) -> Arc<Self> {
        let runtime = tokio::runtime::Handle::try_current()
            .unwrap_or_else(|_| tauri::async_runtime::handle().inner().clone());
        Arc::new(Self {
            ctx,
            ports,
            state: Mutex::new(State::default()),
            panel_gate: Arc::new(tokio::sync::RwLock::new(())),
            recording_ended: tokio::sync::Notify::new(),
            text_locked: tokio::sync::Notify::new(),
            chorded: tokio::sync::Notify::new(),
            settled: tokio::sync::Notify::new(),
            busy: Mutex::new(None),
            runtime,
        })
    }

    /// 단축키 명령 하나. 처리가 시작되면 그 작업을 돌려준다(끝까지 기다릴 필요는 없다).
    ///
    /// 명령은 받은 순서대로 하나씩 부른다 — 시작이 끝나기 전에 종료가 오면 종료가 녹음을 찾지 못한다.
    pub fn handle(self: &Arc<Self>, command: &HotkeyCommand) -> Option<JoinHandle<Processed>> {
        let _entered = self.entered();
        // 패널의 음성 수정을 녹음하는 중이면 어느 녹음 단축키의 누름이든 그 녹음을 끝낸다. 무엇으로 시작했는지는 보지 않는다.
        if matches!(command.kind, CommandKind::Start | CommandKind::StartBlocked)
            && let Some(processing) = self.end_voice_recording(Instant::from_std(command.at))
        {
            self.lock().press = Some((command.at, PressEffect::Ended));
            return Some(processing);
        }
        match (&command.action, command.kind) {
            (HotkeyAction::Record, CommandKind::Start) => self.start(None, command),
            (HotkeyAction::Profile(id), CommandKind::Start) => self.start(Some(id), command),
            (HotkeyAction::EditSelection, CommandKind::Start) => self.start(None, command),
            (_, CommandKind::Stop) => {
                let ended = self.stop(
                    Instant::from_std(command.at),
                    RecordStyle::of_stop(command.held),
                );
                // 떼서 끝났으면(`held`) 녹음을 시작한 그 누름이다. 끝낼 녹음이 없었으면 한 일이 없는 누름이다 — 앞 조합이 버린
                // 녹음을 단축키 서비스가 아직 도는 것으로 알 때 그렇다.
                if !command.held && ended.is_some() {
                    self.lock().press = Some((command.at, PressEffect::Ended));
                }
                ended
            }
            (_, CommandKind::Settled) => {
                self.settle_press(command.at);
                None
            }
            (_, CommandKind::Chord) => {
                self.undo_press(command.at);
                None
            }
            (HotkeyAction::Cancel, _) => {
                self.cancel();
                None
            }
            (HotkeyAction::PasteLast, _) => self.paste_last(),
            (HotkeyAction::FixLast, _) => {
                self.fix_last();
                None
            }
            (HotkeyAction::RetryLast, _) => self.retry_last(Instant::from_std(command.at)),
            (HotkeyAction::Preview, _) => {
                self.toggle_preview_this_time(None);
                None
            }
            (HotkeyAction::Finish, _) => self.finish_recording(Instant::from_std(command.at), None),
            (HotkeyAction::DropSelection, _) => {
                self.drop_selection();
                None
            }
            _ => None,
        }
    }

    /// 기록 화면 「복사」: 받아쓰기와 같은 붙여넣기 백엔드로 올린다(붙여넣기 거래와 줄 세움). 블로킹이다.
    pub fn copy_to_clipboard(&self, text: &str) -> Result<(), String> {
        self.ports.output.copy_to_clipboard(text)
    }

    pub fn is_recording(&self) -> bool {
        self.lock().recording.is_some()
    }

    /// 녹음·처리 중이거나 미리보기 패널이 열려 있다. 업데이트를 받아 두었어도 이 동안은 재시작을 묻지 않는다
    /// (distribution.md 「자동 업데이트」).
    pub fn is_busy(&self) -> bool {
        let state = self.lock();
        state.recording.is_some() || !state.processing.is_empty() || state.preview.is_some()
    }

    /// 녹음 중인 발화의 지금까지 전사된 조각 텍스트(알약이 읽는다). 녹음 중이 아니면 `None`.
    pub fn partial_transcript(&self) -> Option<Sensitive<String>> {
        self.lock().recording.as_ref().and_then(|a| a.partial.get())
    }

    /// 녹음 단축키를 다른 키 없이 뗐다. 그 누름이 시작한 음성 수정은 이제 조합이 될 수 없다.
    fn settle_press(&self, at: std::time::Instant) {
        let panel = {
            let mut state = self.lock();
            let Some(open) = state.live_preview() else {
                return;
            };
            let Some(PanelTaskKind::Voice {
                stage: VoiceStage::Recording { held, .. },
                ..
            }) = open
                .task
                .as_mut()
                .filter(|task| task.press == Some(at))
                .map(|task| &mut task.kind)
            else {
                return;
            };
            *held = false;
            open.id
        };
        self.ports.ui.preview_changed(panel);
    }

    /// 명령 `at` 을 낸 누름이 조합이었다. 그 누름이 시작한 음성 수정을 버리고 알림을 누르기 전으로 되돌린다. 이미 떼서
    /// 받아쓰는 중이어도 같다. 끝낸 녹음은 되살리지 않는다 — 말이 끝난 뒤의 누름이다.
    ///
    /// 단축키 명령과 같은 줄에서 온다. 마이크를 여는 중에 조합이 와도 여는 것이 끝난 뒤에 버린다.
    fn undo_press(self: &Arc<Self>, at: std::time::Instant) {
        let (chord, panel, stopped) = {
            let mut state = self.lock();
            match state.press.take_if(|(pressed, _)| *pressed == at) {
                None => (PreviewChord::None, None, None),
                Some((_, PressEffect::Ended)) => (PreviewChord::Ended, None, None),
                Some((_, PressEffect::Started)) => {
                    let task = state.live_preview().and_then(|open| open.task.as_ref());
                    let stopped = task
                        .is_some_and(|task| task.press == Some(at))
                        .then(|| state.stop_panel_task())
                        .flatten();
                    let panel = state.live_preview().map(|open| {
                        open.forget_press();
                        open.id
                    });
                    let chord = match stopped {
                        Some(_) => PreviewChord::Discarded,
                        None => PreviewChord::None,
                    };
                    (chord, panel, stopped)
                }
            }
        };
        tracing::info!(?chord, "a record key press was part of a key combination");
        if let Some(stopped) = stopped {
            self.panel_task_stopped(stopped);
        } else if let Some(panel) = panel {
            self.ports.ui.preview_changed(panel);
        }
        self.lock().chorded = Some((at, chord));
        self.chorded.notify_waiters();
    }

    /// 패널이 녹음 단축키 `held` 를 누른 채 온 다른 키를 받았다(D-92). 그 누름이 한 일을 되돌린 뒤에 답한다. 화면은 답을 받고
    /// 그 키의 조작을 한다.
    pub async fn preview_chord(self: &Arc<Self>, held: Vec<HeldRecordKey>) -> PreviewChord {
        let running = match self.lock().live_preview() {
            Some(open) => open.task.is_some(),
            // 패널이 닫히는 중이면 그 뒤의 누름은 보통 받아쓰기다. 건드리지 않는다.
            None => return PreviewChord::None,
        };
        // 버리지 않았는데 돌고 있었으면 다른 작업이다. 그사이 끝났으면 화면은 작업이 없는 줄 알고, 고치기 전 글이나 아직 보지 못한
        // 글을 넣는다.
        match self.undo_chord(held).await {
            PreviewChord::None if running => PreviewChord::Busy,
            chord => chord,
        }
    }

    /// 단축키 서비스에 조합을 알리고 [`Self::undo_press`] 가 처리하기를 기다린다.
    async fn undo_chord(self: &Arc<Self>, held: Vec<HeldRecordKey>) -> PreviewChord {
        let this = Arc::clone(self);
        let held = held.into_iter().map(HeldHotkey::from).collect();
        let asked = self
            .runtime
            .spawn_blocking(move || this.ports.hotkeys.chord(held));
        let Ok(Some(at)) = asked.await else {
            return PreviewChord::None;
        };
        let handled = async {
            loop {
                let next = self.chorded.notified();
                tokio::pin!(next);
                next.as_mut().enable();
                if let Some((_, chord)) = self.lock().chorded.filter(|(done, _)| *done == at) {
                    return chord;
                }
                next.await;
            }
        };
        tokio::time::timeout(CHORD_LIMIT, handled)
            .await
            .unwrap_or_else(|_| {
                tracing::warn!("the key combination was not handled in time");
                PreviewChord::None
            })
    }

    /// 녹음을 시작한다. `edit_selection` 이면 선택 텍스트 명령 방식(D-20)이다 — 선택 텍스트를 읽지 못하거나
    /// 시작할 수 없는 선택이면(선택 없음·제외 앱·비밀번호 칸·길이 초과) 녹음을 기록 없이 버리고 알린다(D-66).
    fn start(
        self: &Arc<Self>,
        forced: Option<&str>,
        pressed: &HotkeyCommand,
    ) -> Option<JoinHandle<Processed>> {
        let command = pressed.action == HotkeyAction::EditSelection;
        // 미리보기 패널이 열려 있으면 녹음 단축키(전용 단축키도)는 패널의 글을 말로 고친다(D-61). 패널이 키를 잃었어도
        // 같다. 프로필은 원래 발화의 것이다. 명령 단축키는 패널의 선택영역 수정이다(D-92).
        let panel = {
            let mut state = self.lock();
            if state.recording.is_some() {
                return None;
            }
            let panel = state.preview.is_some();
            state.press = panel.then_some((pressed.at, PressEffect::Started));
            if let Some(open) = state.preview.as_mut() {
                open.remember_before_press(pressed.at);
            }
            // 패널이 없는 것을 본 잠금 안에서 자리를 잡는다. 마이크를 여는 동안 앞 발화의 패널이 열리지 않는다.
            state.starting = !panel;
            panel
        };
        if panel {
            let purpose = command.then_some(EditPurpose::Selection);
            if let Err(error) = self.start_voice(purpose, Some(pressed)) {
                tracing::info!(%error, "voice edit not started");
                self.ports.hotkeys.recording_ended();
            }
            return None;
        }
        let _starting = Starting(Arc::clone(self));
        let assembly = (self.ctx.assembly)();
        // 시작할 때 한 번 읽는다. 못 읽으면 대상을 모르는 것으로 둔다 — 나중에 붙여넣지 않고 클립보드에만 남긴다.
        let focus = self.ports.output.focused_app().unwrap_or_else(|error| {
            tracing::warn!(%error, "focused app unknown at recording start");
            FocusedApp::default()
        });
        let matcher = ProfileMatcher::new(&assembly.config().profiles, self.ctx.platform);
        let choice = matcher.choose(
            forced,
            focus.app_id.as_deref(),
            focus.window_title.as_ref().map(|t| t.expose()),
        );
        let profile = choice
            .as_ref()
            .map(|c| &assembly.config().profiles.profiles[c.index]);
        let provider = assembly.stt_provider_name(profile).to_owned();
        // 통합 처리는 받아쓰기 방식만이다(D-74 사용자 결정 6). 명령 방식은 단계별 체인을 쓴다.
        let integrated = (!command)
            .then(|| self.integrated_start(&assembly, profile, focus.app_id.as_deref()))
            .flatten();
        // 통합 처리면 이 기기 STT 를 쓸 수 없어도 녹음한다 — 기기 STT 는 릴레이가 실패했을 때의 폴백이고, 없으면 그 발화는
        // 폴백할 곳이 없어 실패다(ffi 와 같다).
        let chain = match (self.ports.stt.chain(&provider), &integrated) {
            (Ok(chain), _) => Ok(chain),
            (Err(NotStarted { detail, .. }), Some(_)) => {
                tracing::info!(provider, %detail, "integrated dictation without a device fallback chain");
                Ok(Arc::new(SttChain::new(Vec::new())))
            }
            (Err(not_started), None) => Err(not_started),
        };
        let started = chain.and_then(|chain| {
            let ui = Arc::clone(&self.ports.ui);
            let levels: LevelCallback = Arc::new(move |levels| ui.levels(levels));
            self.ports
                .recorder
                .start(levels)
                .map(|source| (chain, source))
        });
        let (chain, source) = match started {
            Ok(started) => started,
            Err(NotStarted { reason, detail }) => {
                tracing::warn!(provider, %detail, "recording not started");
                self.ports.hotkeys.recording_ended();
                self.notice(Notice::NotReady { reason });
                return None;
            }
        };
        let partial = Arc::new(Partial::open());
        let settings = assembly.stt_settings(profile);
        let slot = Arc::new(SelectionSlot::new(settings.context_terms.clone()));
        let chain = tee_chain(&chain, &assembly, &partial, &self.ports.ui);
        let source_for_session = Arc::clone(&source) as Arc<dyn AudioSource>;
        // 첫 공유 안내(D-20)의 보낼 곳: 실제로 통합 처리로 연 릴레이. 만들지 못해 단계별로 열었으면 정리 체인이다.
        let relay_id = integrated
            .as_ref()
            .map(|start| start.pipeline.provider.id().to_owned());
        let (session, sent) = match integrated {
            Some(IntegratedStart { pipeline, bundle }) => {
                let sent = Arc::new(Mutex::new(None));
                let pipeline = IntegratedPipeline {
                    provider: Arc::new(RelayOpen {
                        inner: pipeline.provider,
                        slot: Arc::clone(&slot),
                        assembly: Arc::clone(&assembly),
                        profile: choice.as_ref().map(|c| c.index),
                        bundle,
                        sent: Arc::clone(&sent),
                    }),
                    ..pipeline
                };
                let session = RecordingSession::start_integrated(
                    source_for_session,
                    chain,
                    settings,
                    pipeline,
                );
                (session, Some(sent))
            }
            None => (
                RecordingSession::start(source_for_session, chain, settings),
                None,
            ),
        };
        tracing::info!(
            utterance = %session.id(),
            profile = choice.as_ref().map(|c| c.id.as_str()),
            app_id = focus.app_id.as_deref(),
            provider,
            integrated = sent.is_some(),
            "dictation started"
        );
        // 선택 텍스트는 마이크가 열린 뒤 읽는다 — 접근성 요청이 늦어도 말의 앞부분을 잃지 않는다. 용어는 세션과 같은
        // 목록이라 첫 조각 전에 들어가면 첫 조각부터 쓰인다.
        let copy = if command {
            match self.read_command_selection(
                session.id(),
                &assembly,
                profile,
                &focus,
                choice.as_ref(),
                &slot,
            ) {
                Ok(copy) => copy,
                Err(reason) => {
                    // 시작하지 않는다: 녹음을 버리고 기록하지 않는다(D-66). 알약은 녹음을 띄우기 전이다.
                    tracing::info!(utterance = %session.id(), reason = ?reason, "command not started");
                    session.cancel();
                    drop(session);
                    self.ports.hotkeys.recording_ended();
                    self.notice(Notice::Command { reason });
                    return None;
                }
            }
        } else {
            let policy = selection::read_policy(&assembly, profile, &focus, self.ctx.platform);
            policy.and_then(|policy| {
                self.read_selection(
                    session.id(),
                    &assembly,
                    choice.as_ref(),
                    policy,
                    &slot,
                    relay_id.as_deref(),
                )
            })
        };
        // 통합 처리 세션 열기가 이것을 기다린다(복사 키 대체는 그 뒤로 [`SELECTION_WAIT`] 까지).
        slot.mark_read();
        // 녹음이 실제로 시작된 뒤에만 부른다 — 시작하지 못했거나 패널 중이라 거절한 녹음은 모델을 올리지 않는다. 통합
        // 처리면 준비 운전은 릴레이가 세션을 열 때 한다(D-74) — 기기는 깨우지 않는다.
        if command {
            self.ports.llm.warm_command(&assembly, profile);
        } else if sent.is_none() {
            self.ports.llm.warm(&assembly, profile);
        }
        let warming = session.warming();
        let pill = profile
            .zip(choice.as_ref())
            .map(|(p, c)| pill_profile(p, c.source));
        let job = Job {
            id: session.id(),
            cancel: session.cancel_token(),
            focus,
            choice,
            assembly,
            pill,
            record_style: None,
            retry: false,
            audio: None,
            this_time: Arc::default(),
            voice: false,
            selection: Arc::clone(&slot),
            command,
            integrated: sent,
        };
        let id = job.id;
        let keys = pill_keys(&job.assembly);
        let active = Active {
            session,
            source,
            job,
            partial,
            started_at_ms: UnixMillis::now().0 as f64,
            warming: false,
            keys,
        };
        {
            let mut state = self.lock();
            state.recording = Some(active);
            // 다음 녹음이 시작되면 앞 발화의 오디오는 버린다.
            state.last_audio = None;
        }
        self.sync_busy();
        self.refresh_recording_pill(id);
        if let Some(warming) = warming {
            self.spawn_relay_warming(id, warming);
        }
        if let Some((max_chars, profile_index)) = copy {
            self.spawn_copy_selection(id, slot, max_chars, profile_index, command, relay_id);
        }
        None
    }

    /// 이 받아쓰기를 통합 처리로 시작할 것([`LlmSource::integrated`]). 통합 처리가 아니거나 릴레이 클라이언트를 만들지
    /// 못하면 `None` 이고 단계별로 시작한다 — 만들지 못한 까닭은 `warn` 한 줄로 남긴다(ffi `integrated_start` 와 같다).
    fn integrated_start(
        &self,
        assembly: &Assembly,
        profile: Option<&Profile>,
        app_id: Option<&str>,
    ) -> Option<IntegratedStart> {
        let meta = UtteranceMeta {
            app_id: app_id.map(str::to_owned),
            started_at_ms: u64::try_from(UnixMillis::now().0).unwrap_or_default(),
        };
        self.ports
            .llm
            .integrated(assembly, profile, meta)
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "relay not usable; dictating in steps");
                None
            })
    }

    /// 통합 처리 녹음의 「모델을 올리는 중」(D-74 `warming`)을 알약으로 옮긴다. 녹음 중이면 녹음 알약, 키를 뗀 뒤면 릴레이
    /// 처리 단계다. 그 발화가 끝나면(보내는 쪽이 닫히면) 멈춘다.
    fn spawn_relay_warming(
        self: &Arc<Self>,
        id: UtteranceId,
        mut warming: tokio::sync::watch::Receiver<bool>,
    ) {
        let this = Arc::clone(self);
        tokio::spawn(async move {
            loop {
                let now = *warming.borrow_and_update();
                this.relay_warming(id, now);
                if warming.changed().await.is_err() {
                    return;
                }
            }
        });
    }

    fn relay_warming(&self, id: UtteranceId, warming: bool) {
        let mut state = self.lock();
        if let Some(active) = state.recording.as_mut().filter(|a| a.job.id == id) {
            if active.warming == warming {
                return;
            }
            active.warming = warming;
            if let Some(pill) = state.recording_pill() {
                self.ports.ui.pill(pill);
            }
            return;
        }
        // 키를 뗀 뒤: 릴레이 단계일 때만 바꾼다(폴백해 기기 정리로 넘어갔으면 그 표시를 덮지 않는다).
        let Some(PillState::Processing {
            profile,
            stage: PillStage::Relay { loading_model },
            stages,
        }) = state.processing_pills.get(&id).cloned()
        else {
            return;
        };
        if loading_model == warming {
            return;
        }
        let pill = PillState::Processing {
            profile,
            stage: PillStage::Relay {
                loading_model: warming,
            },
            stages,
        };
        state.processing_pills.insert(id, pill.clone());
        if state.processing_pill_hidden() {
            return;
        }
        self.ports.ui.pill(pill);
    }

    /// 명령 방식의 녹음을 시작할 때 선택 텍스트를 읽어 `slot` 에 넣는다. 접근성으로 판단할 수 없고 프로필이 복사 키
    /// 대체를 켰으면 `Ok(Some((한도, 프로필 번호)))` — 녹음이 시작된 뒤 [`Self::spawn_copy_selection`] 이 읽는다. 시작할 수
    /// 없으면 그 까닭.
    fn read_command_selection(
        &self,
        id: UtteranceId,
        assembly: &Assembly,
        profile: Option<&Profile>,
        focus: &FocusedApp,
        choice: Option<&ProfileChoice>,
        slot: &SelectionSlot,
    ) -> Result<Option<(usize, Option<usize>)>, CommandReason> {
        if !command::llm_allowed(profile) {
            return Err(CommandReason::LlmDisabled);
        }
        let policy = command::policy(assembly, profile, focus, self.ctx.platform)?;
        let read = self.ports.output.read_selection();
        // 내용은 남기지 않는다(규칙 3). 결과 종류와 글자 수만.
        tracing::info!(utterance = %id, read = ?read, "selection read for a command");
        match command::judge_read(read, policy)? {
            Some(context) => {
                let shared = self.first_share(assembly, profile, true, None);
                slot.set(Some(context), shared);
                Ok(None)
            }
            None => {
                slot.start_pending();
                Ok(Some((policy.max_chars, choice.map(|c| c.index))))
            }
        }
    }

    /// 녹음을 시작할 때 접근성 API 로 선택 텍스트를 읽어 `slot` 에 넣는다. 접근성으로 판단할 수 없고 프로필이 복사 키
    /// 대체를 켰으면 `Some((한도, 프로필 번호))` — 녹음이 시작된 뒤 [`Self::spawn_copy_selection`] 이 읽는다.
    fn read_selection(
        &self,
        id: UtteranceId,
        assembly: &Assembly,
        choice: Option<&ProfileChoice>,
        policy: ReadPolicy,
        slot: &SelectionSlot,
        relay: Option<&str>,
    ) -> Option<(usize, Option<usize>)> {
        let profile = choice.map(|c| &assembly.config().profiles.profiles[c.index]);
        let read = self.ports.output.read_selection();
        // 내용은 남기지 않는다(규칙 3). 결과 종류와 글자 수만.
        tracing::info!(utterance = %id, read = ?read, "selection read at recording start");
        match read {
            SelectionRead::Read { text, editable } => {
                let context = SelectionContext::new(
                    &text,
                    SelectionSource::Accessibility,
                    editable,
                    policy.max_chars,
                );
                let shared = context
                    .as_ref()
                    .and_then(|_| self.first_share(assembly, profile, false, relay));
                slot.set(context, shared);
                None
            }
            SelectionRead::Unsupported if policy.fallback_copy => {
                slot.start_pending();
                Some((policy.max_chars, choice.map(|c| c.index)))
            }
            SelectionRead::Unsupported | SelectionRead::Nothing | SelectionRead::Refused(_) => None,
        }
    }

    /// 복사 키 대체(「선택 텍스트 읽기」). 녹음과 함께 따로 돌고, 끝나면 그 녹음이 아직 진행 중일 때 알약과 단축키
    /// 단계를 고친다. 처리는 [`SelectionSlot::settled`] 로 이것을 기다린다.
    ///
    /// 명령 방식(`command`)이면 복사한 것으로 시작할지도 여기서 정한다. 시작할 수 없으면 그 녹음이 아직 진행 중일 때 기록
    /// 없이 버리고 알린다([`Self::abort_command`]). 녹음이 이미 끝났으면 처리가 까닭을 보고 알린다.
    fn spawn_copy_selection(
        self: &Arc<Self>,
        id: UtteranceId,
        slot: Arc<SelectionSlot>,
        max_chars: usize,
        profile_index: Option<usize>,
        command: bool,
        relay: Option<String>,
    ) {
        let this = Arc::clone(self);
        let output = Arc::clone(&self.ports.output);
        tokio::spawn(async move {
            let copied = tokio::task::spawn_blocking(move || output.copy_selection())
                .await
                .ok()
                .flatten();
            let context = if command {
                let judged = copied.ok_or(CommandReason::NoSelection).and_then(|text| {
                    command::judge(
                        text.expose(),
                        SelectionSource::CopyFallback,
                        None,
                        max_chars,
                    )
                });
                match judged {
                    Ok(context) => Some(context),
                    Err(reason) => {
                        tracing::info!(utterance = %id, reason = ?reason, "selection read by the copy fallback cannot start the command");
                        slot.refuse(reason.clone());
                        this.abort_command(id, reason);
                        return;
                    }
                }
            } else {
                copied.and_then(|text| {
                    SelectionContext::new(
                        text.expose(),
                        SelectionSource::CopyFallback,
                        None,
                        max_chars,
                    )
                })
            };
            let assembly = this
                .lock()
                .recording
                .as_ref()
                .filter(|a| a.job.id == id)
                .map(|a| Arc::clone(&a.job.assembly));
            let shared = match (&context, &assembly) {
                (Some(_), Some(assembly)) => {
                    let profile = profile_index.map(|i| &assembly.config().profiles.profiles[i]);
                    this.first_share(assembly, profile, command, relay.as_deref())
                }
                _ => None,
            };
            let chars = context.as_ref().map(SelectionContext::chars);
            let applied = slot.set(context, shared);
            tracing::info!(utterance = %id, chars, applied, "selection read by the copy fallback");
            if applied {
                this.refresh_recording_pill(id);
                this.sync_busy();
            }
        });
    }

    /// 명령 방식의 녹음 `id` 가 아직 진행 중이면 기록 없이 버리고 `reason` 을 알린다(D-66). 이미 끝났으면(키를 뗀 뒤 복사
    /// 결과가 옴) 건드리지 않는다 — 처리가 [`SelectionSlot::refusal`] 을 보고 알린다.
    fn abort_command(&self, id: UtteranceId, reason: CommandReason) {
        let active = self
            .lock()
            .recording
            .take_if(|a| a.job.id == id && a.job.command);
        let Some(active) = active else {
            return;
        };
        self.recording_ended.notify_waiters();
        tracing::info!(utterance = %id, reason = ?reason, "command not started");
        active.session.cancel();
        drop(active);
        self.ports.hotkeys.recording_ended();
        self.sync_busy();
        self.notice(Notice::Command { reason });
    }

    /// 이번 발화의 선택 텍스트를 처음으로 기기 밖 LLM 제공자에게 보내게 되면 그 제공자(알약이 한 번 알린다, D-20
    /// 「표시와 제어」). 「처음」은 기록에 이 프로필로 선택 텍스트를 LLM 에 보낸 발화(맥락·명령 방식)가 없다는 뜻이다. 정리가
    /// 꺼진 프로필(맥락 방식), 이 기기 안의 제공자만 쓰는 체인, 기록을 읽지 못함은 `None`. 명령 방식은 명령 체인을 본다.
    /// `relay` 는 이 녹음을 실제로 통합 처리로 연 릴레이 ID 다(D-74) — 설정이 통합 처리여도 릴레이를 만들지 못해 단계별로
    /// 열었으면 `None` 이고 정리 체인을 본다.
    fn first_share(
        &self,
        assembly: &Assembly,
        profile: Option<&Profile>,
        command: bool,
        relay: Option<&str>,
    ) -> Option<String> {
        if !command && profile.is_some_and(|p| !p.llm.enabled) {
            return None;
        }
        // 통합 처리(D-74)면 맥락은 묶음에 실려 릴레이로 간다.
        let relay = relay.filter(|_| !command);
        let provider = match relay {
            Some(relay) => relay.to_owned(),
            None => {
                let chain = if command {
                    self.ports.llm.command_chain(assembly, profile).ok()?
                } else {
                    self.ports.llm.chain(assembly, profile).ok()?
                };
                chain
                    .entries()
                    .iter()
                    .find(|entry| entry.provider.capabilities().text_leaves_device)?
                    .provider
                    .id()
                    .to_owned()
            }
        };
        let profile_id = profile.map(|p| p.id.as_str());
        let before = history::with_store(&self.ctx.store, |s| s.has_context_utterance(profile_id))
            .map_err(|error| tracing::warn!(%error, "history read failed"))
            .ok()?;
        (!before).then_some(provider)
    }

    /// 녹음 중 `Backspace`: 이번 발화에서 선택 텍스트를 빼고 맥락 없이 처리한다(「표시와 제어」). 녹음 중이 아니거나
    /// 뺄 것이 없으면 아무것도 하지 않는다.
    ///
    /// 통합 처리 녹음이 이미 그 맥락을 릴레이로 보냈으면 그 발화의 릴레이 세션을 버리고 단계별로 처음부터 한다 — 실린
    /// 맥락은 되돌릴 수 없어 결과에서 빠지게 하는 길은 릴레이 결과를 쓰지 않는 것뿐이다(트레이스 `fallback_context_removed`).
    fn drop_selection(&self) {
        let dropped = {
            let state = self.lock();
            state.recording.as_ref().and_then(|a| {
                // 명령 방식은 선택 텍스트가 고칠 대상이라 뺄 수 없다(`Backspace` 를 등록하지도 않는다).
                if a.job.voice || a.job.command {
                    return None;
                }
                let dropped = a.job.selection.drop_selection();
                if dropped.sent_to_relay {
                    a.session.abandon_integrated();
                }
                dropped.had.then_some(a.job.id)
            })
        };
        match dropped {
            Some(id) => {
                tracing::info!(utterance = %id, "selection dropped from this utterance");
                self.refresh_recording_pill(id);
                self.sync_busy();
            }
            None => tracing::info!("drop selection ignored: no selection in this recording"),
        }
    }

    /// 녹음 중인 발화 `id` 의 녹음 알약을 지금 상태로 보낸다. 그 녹음이 끝났으면 건드리지 않는다 —
    /// 상태를 잠근 채 보내 키를 뗀 뒤의 처리 알약을 덮지 않는다(`show_stage` 와 같다).
    fn refresh_recording_pill(&self, id: UtteranceId) {
        let state = self.lock();
        if state.recording.as_ref().is_some_and(|a| a.job.id == id)
            && let Some(pill) = state.recording_pill()
        {
            self.ports.ui.pill(pill);
        }
        drop(state);
    }

    /// [`State::end_recording`] 을 하고 미룬 패널을 깨운다.
    fn end_recording(&self, only: impl FnOnce(&Active) -> bool) -> Option<Active> {
        let active = self.lock().end_recording(only)?;
        self.recording_ended.notify_waiters();
        Some(active)
    }

    /// 키를 `released_at` 에 뗐다(단축키 스레드가 받은 순간). 마이크는 여기서 바로 멈추고, 꼬리 전사와 입력은
    /// 따로 돈다.
    fn stop(
        self: &Arc<Self>,
        released_at: Instant,
        style: RecordStyle,
    ) -> Option<JoinHandle<Processed>> {
        let mut active = self.end_recording(|_| true)?;
        active.job.record_style = Some(style);
        Some(self.finish(active, released_at))
    }

    /// 녹음 중이면 `at` 에 끝내고 제출한다(단축키 `finish_recording`, 알약의 「완료」). 이번 발화의 입력 방식대로 입력하거나
    /// 미리보기를 연다. 패널의 음성 수정도 끝낸다. 녹음 중이 아니면 아무것도 하지 않는다.
    ///
    /// `only` 가 있으면 그 발화의 녹음일 때만 끝낸다. 늦게 온 알약의 클릭이 다음 녹음을 끝내지 않게 한다.
    pub fn finish_recording(
        self: &Arc<Self>,
        at: Instant,
        only: Option<&str>,
    ) -> Option<JoinHandle<Processed>> {
        let _entered = self.entered();
        let active = self.end_recording(|active| active.is(only));
        let Some(mut active) = active else {
            tracing::info!("finish ignored: that recording is not running");
            return None;
        };
        active.job.record_style = Some(RecordStyle::Tapped);
        // 녹음 단축키가 시작한 녹음을 다른 길로 끝냈다. 되돌리지 않으면 녹음 키의 다음 누름이 새 녹음 대신 종료가 된다.
        // 마이크를 멈추기 전에 알린다. 뒤로 미루면 그 사이 누른 녹음 키가 시작한 다음 녹음의 상태를 되돌린다.
        self.ports.hotkeys.recording_ended();
        Some(self.finish(active, at))
    }

    /// [`Dictation::end_recording`] 으로 꺼낸 녹음을 끝낸다.
    fn finish(self: &Arc<Self>, active: Active, released_at: Instant) -> JoinHandle<Processed> {
        let Active {
            session,
            source,
            mut job,
            partial,
            ..
        } = active;
        partial.close();
        if job.voice {
            return self.finish_voice(session, source, job, released_at);
        }
        // `AudioSource::stop` 은 여러 번 불러도 된다. `finish_at` 이 한 번 더 부른다. 명령 방식의 녹음(지시)은
        // `retry_last` 로 남기지 않는다 — 다시 처리는 받아쓰기라 지시를 글로 넣게 된다. 최근 오디오 보관(D-17)에는
        // 남긴다(`replay --from stt` 가 명령 트레이스도 다시 돈다).
        if job.cancel.is_cancelled() {
            source.stop();
        } else if let Some(pcm) = source.stop_and_take() {
            if !job.command {
                self.lock().last_audio = Some(LastAudio {
                    pcm: Arc::clone(&pcm),
                    input_device: source.input_device(),
                    profile: job.choice.as_ref().map(|c| (c.id.clone(), c.source)),
                });
            }
            job.audio = Some(pcm);
        }
        // 녹음이 끝났으니 단계를 바로 고친다 — 녹음 중에만 둘 `Tab`·`Enter`·`Backspace` 를 처리 내내 쥐고 있지 않게(키를 뗀
        // 뒤·취소 뒤 모두). 처리가 남아 있으므로 `cancel` 만 둔다.
        self.sync_busy();
        self.spawn_processing(session, job, released_at)
    }

    /// 키를 뗀(또는 `retry_last` 를 누른) 뒤의 처리 작업을 띄운다. 발화는 이미 `processing` 에 있어야 한다.
    fn spawn_processing(
        self: &Arc<Self>,
        session: RecordingSession,
        job: Job,
        released_at: Instant,
    ) -> JoinHandle<Processed> {
        // 키를 뗀 시각은 LLM 발화 예산과 `latency_ms` 의 기준이다. 처리 작업이 언제 돌든 받은 순간의 시각을 쓴다.
        // 통합 처리면 키를 뗀 뒤 릴레이가 꼬리 전사와 정리를 한 번에 한다(그동안 「릴레이에서 처리 중」).
        let relay_warming = session.warming().map(|warming| *warming.borrow());
        let finishing = session.finish_at(released_at);
        if !job.cancel.is_cancelled() {
            let stage = match relay_warming {
                Some(loading_model) => PillStage::Relay { loading_model },
                None => PillStage::Transcribing,
            };
            let pill = PillState::Processing {
                profile: job.pill.clone(),
                stage,
                stages: PROCESSING_STAGES,
            };
            // 알약의 「완료」는 단축키와 다른 스레드에서 온다. 그 사이 시작한 다음 녹음의 알약을 덮지 않게 잠근 채
            // 보낸다(`show_stage` 와 같다).
            let mut state = self.lock();
            state.processing_pills.insert(job.id, pill.clone());
            if !state.processing_pill_hidden() {
                self.ports.ui.pill(pill);
            }
        }
        let this = Arc::clone(self);
        let unsettled = SettleIfUnfinished {
            dictation: Arc::clone(self),
            id: Some(job.id),
        };
        tokio::spawn(async move {
            let output = finishing.await;
            let processed = this.process(job, output).await;
            unsettled.finished();
            processed
        })
    }

    /// 마지막 발화의 오디오를 지금 설정으로 다시 처리한다(hotkeys-profiles.md 「전역 단축키 목록」). 결과는 새 발화로
    /// 기록하고, 입력은 보통 받아쓰기와 같은 길(규칙 7, 붙여넣기 직렬화)로 한다. 붙여넣을 「시작한 앱」은 누른 순간
    /// 앞에 있던 앱이다. 프로필은 원래 발화의 것을 지금 설정에서 다시 찾고, 없거나 꺼졌으면 그 앱으로 다시 고른다.
    ///
    /// 처리 중인 재시도가 있으면 알림 없이 무시한다(결정 25).
    /// 다시 처리할 오디오가 없으면(앱을 다시 켰거나 녹음 중에 취소했으면) 알린다. 녹음 중에 누르면 알약의 녹음 표시를
    /// 지키려고 알림 없이 무시한다(`notice`).
    ///
    /// 미리보기 패널이 열려 있으면 거절하고 알린다(녹음 단축키와 같다) — 기다리게 하면 패널을 오래 두는 동안 누른 것이
    /// 보이지 않게 쌓인다. 다시 처리할 녹음은 그대로 남는다.
    fn retry_last(self: &Arc<Self>, pressed_at: Instant) -> Option<JoinHandle<Processed>> {
        if self.refused_while_preview("retry_last") {
            return None;
        }
        let audio = {
            let state = self.lock();
            if state.retry_in_flight.is_some() {
                return None;
            }
            state
                .recording
                .is_none()
                .then(|| state.last_audio.clone())
                .flatten()
        };
        let Some(audio) = audio else {
            self.notice(Notice::NoRetryAudio);
            return None;
        };
        let assembly = (self.ctx.assembly)();
        let focus = self.ports.output.focused_app().unwrap_or_else(|error| {
            tracing::warn!(%error, "focused app unknown at retry");
            FocusedApp::default()
        });
        let matcher = ProfileMatcher::new(&assembly.config().profiles, self.ctx.platform);
        let original = audio.profile.as_ref();
        let mut choice = matcher.choose(
            original.map(|(id, _)| id.as_str()),
            focus.app_id.as_deref(),
            focus.window_title.as_ref().map(|t| t.expose()),
        );
        // 원래 프로필을 다시 찾았으면 알약에는 원래 고른 방식(앱 매칭 등)을 보인다.
        if let (Some(choice), Some((id, source))) = (choice.as_mut(), original)
            && choice.source == ProfileSource::Hotkey
            && &choice.id == id
        {
            choice.source = *source;
        }
        let profile = choice
            .as_ref()
            .map(|c| &assembly.config().profiles.profiles[c.index]);
        let provider = assembly.stt_provider_name(profile).to_owned();
        // 다시 처리도 통합 처리 프로필이면 남은 녹음으로 새 릴레이 세션을 연다(D-74 「와이어 프로토콜」). 맥락은 없다.
        let integrated = self.integrated_start(&assembly, profile, focus.app_id.as_deref());
        let chain = match (self.ports.stt.chain(&provider), &integrated) {
            (Ok(chain), _) => Ok(chain),
            (Err(NotStarted { detail, .. }), Some(_)) => {
                tracing::info!(provider, %detail, "integrated retry without a device fallback chain");
                Ok(Arc::new(SttChain::new(Vec::new())))
            }
            (Err(not_started), None) => Err(not_started),
        };
        let started = chain.and_then(|chain| {
            self.ports
                .recorder
                .replay(
                    &audio.pcm,
                    audio.input_device.clone(),
                    &assembly.config().config.vad,
                )
                .map(|source| (chain, source))
        });
        let (chain, source) = match started {
            Ok(started) => started,
            Err(NotStarted { reason, detail }) => {
                tracing::warn!(provider, %detail, "retry not started");
                self.notice(Notice::NotReady { reason });
                return None;
            }
        };
        // `retry_last` 는 맥락 없이 다시 처리한다(storage.md: `mode=dictate`). 읽을 것이 없으니 읽기는 끝났다.
        let slot = Arc::new(SelectionSlot::default());
        slot.mark_read();
        let chain = timed_chain(&chain, &assembly, |stt| stt);
        let settings = assembly.stt_settings(profile);
        let (session, sent) = match integrated {
            Some(IntegratedStart { pipeline, bundle }) => {
                let sent = Arc::new(Mutex::new(None));
                let pipeline = IntegratedPipeline {
                    provider: Arc::new(RelayOpen {
                        inner: pipeline.provider,
                        slot: Arc::clone(&slot),
                        assembly: Arc::clone(&assembly),
                        profile: choice.as_ref().map(|c| c.index),
                        bundle,
                        sent: Arc::clone(&sent),
                    }),
                    ..pipeline
                };
                (
                    RecordingSession::start_integrated(source, chain, settings, pipeline),
                    Some(sent),
                )
            }
            None => (RecordingSession::start(source, chain, settings), None),
        };
        tracing::info!(
            utterance = %session.id(),
            profile = choice.as_ref().map(|c| c.id.as_str()),
            app_id = focus.app_id.as_deref(),
            provider,
            integrated = sent.is_some(),
            "retry_last started"
        );
        let pill = profile
            .zip(choice.as_ref())
            .map(|(p, c)| pill_profile(p, c.source));
        let job = Job {
            id: session.id(),
            cancel: session.cancel_token(),
            focus,
            choice,
            assembly,
            pill,
            record_style: None,
            retry: true,
            // 다시 처리한 새 행도 같은 녹음을 제 ID 로 남긴다(보관을 켰으면).
            audio: Some(Arc::clone(&audio.pcm)),
            this_time: Arc::default(),
            voice: false,
            selection: slot,
            command: false,
            integrated: sent,
        };
        // 명령은 차례로 오므로 위에서 본 뒤 녹음이 시작됐을 수 없다(`handle` 의 순서 계약).
        {
            let mut state = self.lock();
            state.begin_processing(job.id, job.cancel.clone());
            state.retry_in_flight = Some(job.id);
        }
        self.sync_busy();
        if let Some(warming) = session.warming() {
            self.spawn_relay_warming(job.id, warming);
        }
        Some(self.spawn_processing(session, job, pressed_at))
    }

    /// 취소 단축키: 녹음 중이면 녹음을 버리고, 처리 중인 발화는 입력하지 않는다. 기록에는 `cancelled` 로 남는다.
    ///
    /// 녹음 중이면 결과가 이미 나와 차례를 기다리는 발화([`Waiting`])는 끊지 않는다. 알약은 그 글이 확인을 기다린다고
    /// 알리고 있고, 누른 사람이 버린 것은 지금 녹음이다. 녹음이 없으면 기다리는 발화도 취소하고 결과를 기록에 남긴다
    /// (`Trace::kept_when_cancelled`).
    ///
    /// 미리보기 패널이 열려 있으면 패널만 취소하고(패널의 `Esc` 와 같다, D-52 로 결과가 남는다) 다른 녹음·처리는 끊지
    /// 않는다. 패널이 키를 잃은 동안은 패널만 열려 있어도 이 단축키가 등록돼 있고(D-59), 다른 발화가 처리 중이면 패널이
    /// 키를 가져도 등록돼 있어 같은 키의 패널 `Esc` 를 이것이 먼저 받는다 — 그때 뒤 발화를 끊으면 `auto` 발화는 결과가
    /// 남지 않아 되찾을 수 없다. 패널의 결정은 한 번만 보낸다(두 번째 누름은 패널이 닫히기 전이면 아무것도 하지 않는다).
    fn cancel(self: &Arc<Self>) {
        let (active, processing) = {
            let mut state = self.lock();
            // 패널 안의 다시 정리·음성 수정이 돌면 그것만 멈추고 패널은 남긴다(D-61, D-59 의 예외).
            if let Some(stopped) = state.stop_panel_task() {
                drop(state);
                return self.panel_task_stopped(stopped);
            }
            if let Some(open) = state.preview.as_mut() {
                if let Some(decide) = open.decision.take() {
                    let _ = decide.send(Decision::Cancel);
                }
                tracing::info!(utterance = %open.id, "global cancel closes the preview");
                return;
            }
            let recording = state.recording.is_some();
            let processing: Vec<CancelToken> = state
                .processing
                .values()
                .filter(|p| !recording || p.waiting.is_none())
                .map(|p| p.cancel.clone())
                .collect();
            (state.end_recording(|_| true), processing)
        };
        for token in processing {
            token.cancel();
        }
        if let Some(active) = active {
            tracing::info!(utterance = %active.job.id, "dictation cancelled while recording");
            active.session.cancel();
            self.recording_ended.notify_waiters();
            self.ports.hotkeys.recording_ended();
            drop(self.finish(active, Instant::now()));
        }
    }

    /// [`State::stop_panel_task`] 으로 멈춘 작업의 뒤처리.
    fn panel_task_stopped(self: &Arc<Self>, (panel, voice): (UtteranceId, Option<Active>)) {
        tracing::info!(utterance = %panel, "panel task stopped");
        if let Some(active) = voice {
            self.drop_voice(active);
        }
        self.sync_busy();
        self.ports.ui.preview_changed(panel);
    }

    /// 음성 수정의 녹음을 버린다([`State::end_recording`] 으로 꺼낸 것).
    fn drop_voice(self: &Arc<Self>, active: Active) {
        self.recording_ended.notify_waiters();
        active.session.cancel();
        self.ports.hotkeys.recording_ended();
        drop(self.finish(active, Instant::now()));
    }

    /// 최근 오디오 보관(D-17): 녹음을 시작할 때의 구성과 지금 구성이 둘 다 켰으면 이 발화의 녹음을 남기고 `audio_path`
    /// 를 돌려준다. 어느 한쪽이라도 꺼져 있으면 아무것도 쓰지 않는다 — 녹음 중이나 미리보기 패널이 열린 동안 끈 발화를
    /// 썼다가 정리가 지우면, 끈 뒤에 오디오가 디스크에 닿는다(규칙 4). 쓰지 못하면 로그에 발화 ID 와 오류만 남기고
    /// `None` 이다(기록은 그대로 한다).
    async fn keep_recent_audio(&self, job: &Job, pcm: Arc<[f32]>) -> Option<String> {
        let settings = job
            .assembly
            .config()
            .config
            .history
            .keep_recent_audio
            .clone();
        let still_on = (self.ctx.assembly)()
            .config()
            .config
            .history
            .keep_recent_audio
            .enabled;
        if !settings.enabled || !still_on {
            return None;
        }
        let recent = self.ctx.recent_audio.clone();
        let id = job.id;
        match tokio::task::spawn_blocking(move || recent.keep(&settings, id, &pcm)).await {
            Ok(Ok(path)) => path,
            Ok(Err(error)) => {
                tracing::warn!(utterance = %id, %error, "recent audio not kept");
                None
            }
            Err(error) => {
                tracing::warn!(utterance = %id, %error, "recent audio task failed");
                None
            }
        }
    }

    /// 지금 구성의 `history.keep_recent_audio` 로 보관 오디오를 정리한다(꺼져 있으면 모두 지운다). 블로킹이다. 앱이
    /// 시작할 때와 1분마다, 보관한 뒤에 부른다. 기록을 지운 발화는 기록 DB 로 가린다 — 읽지 못하면 그 갈래만 건너뛴다.
    pub fn prune_recent_audio(&self) -> usize {
        let settings = (self.ctx.assembly)()
            .config()
            .config
            .history
            .keep_recent_audio
            .clone();
        self.ctx.recent_audio.prune(
            &settings,
            UnixMillis::now(),
            |ids| match history::with_store(&self.ctx.store, |store| store.gone_utterances(ids)) {
                Ok(gone) => gone,
                Err(error) => {
                    tracing::warn!(%error, "recent audio: history not readable");
                    talkloft_store::GoneUtterances::default()
                }
            },
        )
    }

    async fn process(self: Arc<Self>, job: Job, mut output: SessionOutput) -> Processed {
        let profile = job.profile();
        // `latency_ms` 는 키를 뗀(`retry_last` 는 누른) 때부터 잰다(storage.md). LLM 발화 예산은 core 가 세션의
        // `released_at` 부터 잰다. `retry_last` 는 녹음 전체를 다시 전사하므로 그 시간이 예산을 다 써 정리 없이 입력되지
        // 않게, 다시 전사가 끝난 지금을 예산의 기준으로 넘긴다. 키를 뗀 발화는 키를 뗀 시각 그대로다(providers.md).
        let latency_from = output.released_at;
        if job.retry {
            output.released_at = Instant::now();
        }
        // 녹음이 복사 키 결과보다 먼저 끝났으면 잠깐 기다린다. 이 뒤로 맥락은 바뀌지 않는다.
        job.selection.settled(SELECTION_WAIT).await;
        let context = job.selection.context();
        // 명령 방식인데 다시 쓸 선택이 없다(복사 키 결과가 키를 뗀 뒤에 와 시작할 수 없었거나, 오지 않았다): 시작하지 않은
        // 것과 같이 기록 없이 버리고 알린다(D-66). 취소한 녹음은 알리지 않는다.
        if job.command && context.is_none() {
            let reason = job
                .selection
                .refusal()
                .unwrap_or(CommandReason::NoSelection);
            tracing::info!(utterance = %job.id, reason = ?reason, "command not started");
            let notice = (!job.cancel.is_cancelled()).then_some(Notice::Command { reason });
            self.settle(job.id, notice);
            return Processed {
                id: job.id,
                status: UtteranceStatus::Cancelled,
            };
        }
        let mode = if job.command {
            UtteranceMode::Command
        } else if context.is_some() {
            UtteranceMode::DictateWithContext
        } else {
            UtteranceMode::Dictate
        };
        let relay_fallback = output.pipeline.as_ref().and_then(|run| match run.result {
            PipelineResult::Fallback(kind) => Some(relay_fallback_reason(kind)),
            _ => None,
        });
        let mut trace = Trace::from_session(
            output,
            &job.assembly.replacer(job.profile()),
            TraceContext {
                app_id: job.focus.app_id.clone(),
                profile_id: job.choice.as_ref().map(|c| c.id.clone()),
                mode: Some(mode),
            },
        );
        trace.selection = context
            .as_ref()
            .map(|c| c.record(job.assembly.config().config.history.store_context));
        if let Some(sent) = &job.integrated
            && let Some(bundle) = sent.lock().unwrap_or_else(PoisonError::into_inner).as_ref()
        {
            // 통합 처리 발화의 기록 프롬프트는 기기가 같은 묶음으로 조립한 것이다(relay.md 「트레이스」, ffi 와 같은 함수).
            // 릴레이가 처리하지 않았으면(폴백) core 가 무시한다.
            host_relay::record_integrated_prompt(
                &mut trace,
                bundle,
                profile,
                &job.assembly.config().prompts,
            );
        }
        // 릴레이가 처리한 발화는 이미 정리됐다(기기에서 다시 정리하지 않는다).
        if matches!(trace.outcome(), Outcome::Insert(_)) && trace.integrated().is_none() {
            // 받아쓰기 꼬리가 끝났다. LLM 을 부르면 그 칸이 곧 이 표시를 덮고, 부르지 않는 발화(짧은 발화, 정리 끔)는
            // 모델 이름 없는 「정리 중」으로 입력까지 간다(`PillState::Processing::stages`).
            self.show_stage(
                job.id,
                job.pill.clone(),
                &job.cancel,
                PillStage::Cleaning {
                    llm: None,
                    loading_model: false,
                },
            );
            self.clean(&mut trace, &job, profile, context.as_ref())
                .await;
        }
        // `outcome` 은 녹음이 끝난 뒤 온 취소도 본다. 입력 중(앞 붙여넣기를 기다리는 동안)에 온 취소는 `deliver`
        // 가 넘긴 세션 취소 신호를 platform 이 다시 본다.
        let mut edited: Option<EditedText> = None;
        // 명령 방식에서 체인이 모두 실패하면 `raw` 는 받아쓴 지시라 넣지 않는다(D-66).
        let rewrite_failed = (job.command && matches!(trace.outcome(), Outcome::Insert(_)))
            .then(|| command::on_chain_failure(trace.llm.as_ref().map(|l| &l.output)))
            .flatten();
        let (status, notice) = match trace.outcome() {
            _ if rewrite_failed.is_some() => {
                tracing::info!(utterance = %job.id, "command rewrite failed; the selection is left as it was");
                rewrite_failed.expect("checked above")
            }
            Outcome::Insert(text) if job.command => {
                let text = text.expose().clone();
                let context = context
                    .as_ref()
                    .expect("a command always has its selection");
                // 고친 글은 수정 로그에 남긴다 — `paste_last` 가 사용자가 만든 글을 붙인다.
                let (status, notice, kept) = self
                    .deliver_command(&job, &mut trace, &text, latency_from, context, profile)
                    .await;
                edited = kept;
                (status, notice)
            }
            Outcome::Cancelled => (UtteranceStatus::Cancelled, None),
            Outcome::Failed => (UtteranceStatus::Failed, Some(Notice::TranscriptionFailed)),
            Outcome::Empty => (UtteranceStatus::Empty, Some(Notice::NothingHeard)),
            Outcome::Insert(text) => {
                let text = text.expose().clone();
                let output = profile.map(|p| &p.output);
                let mut options = insert_options(output, self.ctx.platform);
                let this_time = job.this_time.load(Ordering::SeqCst);
                let mode = job.output_mode(context.as_ref(), this_time);
                if mode != job.output_mode(None, this_time) {
                    tracing::info!(utterance = %job.id, "preview forced: the selection is not in an editable field");
                }
                // 맥락으로 쓴 선택 텍스트는 덮어쓰지 않는다(규칙 8, 「맥락 방식의 입력 위치」): 편집 가능한 칸이면 붙여넣기
                // 직전에 선택을 끝으로 접는다. 아니면 미리보기다([`Job::output_mode`]).
                if context.as_ref().is_some_and(|c| c.editable == Some(true)) {
                    options.paste.keep_selection = KeepSelection::Collapse;
                }
                trace.output_mode = Some(mode);
                let target = if mode == OutputMode::Preview {
                    match self
                        .run_preview(
                            &job,
                            &mut trace,
                            &text,
                            latency_from,
                            options.on_focus_change,
                            None,
                        )
                        .await
                    {
                        Previewed::Insert {
                            edited: kept,
                            enter,
                            started_in,
                            hold_keys,
                            turn,
                        } => {
                            options.hold_keys = hold_keys;
                            options.paste.press_enter |= enter;
                            options.paste.keep_selection = keep_in_preview(
                                context.as_ref(),
                                started_in.is_same_target(&job.focus),
                            );
                            let inserted = kept.text.expose().clone();
                            edited = Some(kept);
                            Some((inserted, started_in, Turn::Panel(turn), Duration::ZERO))
                        }
                        Previewed::Cancelled { edited: kept } => {
                            edited = kept;
                            None
                        }
                    }
                } else {
                    let turn = self.input_turn(Some(job.id), &job.cancel).await;
                    // 앞 패널을 기다리다 취소됐다. 나온 결과를 기록에 남긴다.
                    trace.kept_when_cancelled = turn.is_none();
                    turn.map(|(turn, waited)| (text, job.focus.clone(), turn, waited))
                };
                match target {
                    None => (UtteranceStatus::Cancelled, None),
                    Some((text, started_in, turn, waited)) => {
                        // 선택 뒤에 붙일 때 서로 붙지 않게 공백 하나(D-62). 접근성으로 편집 가능하다고 읽은 칸을 접을
                        // 때만이다 — 복사 키로 읽은 선택은 같은 창의 다른 입력 칸에 넣을 수도 있어 붙일 곳이 선택 바로
                        // 뒤인지 모른다. 실제로 접을 때만 platform 이 넣는다.
                        options.paste.space_before = options.paste.keep_selection
                            == KeepSelection::Collapse
                            && context.as_ref().is_some_and(|c| {
                                talkloft_core::selection::space_after_selection(
                                    c.text.expose(),
                                    &text,
                                )
                            });
                        let delivery = self
                            .deliver(text, started_in, options, job.cancel.clone(), turn)
                            .await;
                        // storage.md `latency_ms`: 키를 뗀 뒤 입력(붙여넣기 키, 또는 클립보드에 남김)까지. 열린 미리보기
                        // 패널이 닫히기를 기다린 시간(남의 편집 시간)은 뺀다. 미리보기면 패널이 뜰 때까지라
                        // `run_preview` 가 이미 채웠다.
                        if mode == OutputMode::Auto
                            && matches!(delivery, Delivery::Pasted(_) | Delivery::ClipboardOnly(_))
                        {
                            trace.latency_ms =
                                Some(millis(latency_from.elapsed().saturating_sub(waited)));
                        }
                        delivered_status(delivery).await
                    }
                }
            }
        };
        let limited_relay =
            (trace.session.pipeline.as_ref()).is_some_and(|run| run.limit.is_some());
        let notice = match trace.limit_hit() {
            Some(hit) => self.limit_notice(notice, status, hit, |notice| {
                // 통합 처리를 한도가 막은 것이 아니면 릴레이가 실패한 까닭은 따로 있다.
                if limited_relay {
                    notice
                } else {
                    relay_fallback_notice(notice, status, relay_fallback)
                }
            }),
            None => relay_fallback_notice(notice, status, relay_fallback),
        };
        let id = trace.id();
        if let Some(content) = &self.ctx.content {
            record_content(content, &trace, status);
        }
        if let Some(pcm) = &job.audio {
            trace.audio_path = self.keep_recent_audio(&job, Arc::clone(pcm)).await;
        }
        match self.ctx.traces.record(&trace, status).wait().await {
            Ok(()) => {
                if let Some(edited) = edited {
                    self.save_preview_correction(id, edited).await;
                }
            }
            Err(error) => tracing::warn!(utterance = %id, %error, "trace not recorded"),
        }
        if trace.audio_path.is_some() {
            let this = Arc::clone(&self);
            drop(tokio::task::spawn_blocking(move || {
                this.prune_recent_audio()
            }));
        }
        tracing::info!(utterance = %id, status = status.as_str(), latency_ms = trace.latency_ms, "dictation finished");
        self.ports.ui.finished(DictationFinished {
            utterance_id: id.to_string(),
            status: status.as_str().to_owned(),
            latency_ms: trace
                .latency_ms
                .map(|l| u32::try_from(l).unwrap_or(u32::MAX)),
            record_style: job.record_style,
        });
        self.settle(id, notice);
        Processed { id, status }
    }

    /// 릴레이 계정의 한도에 닿은 받아쓰기의 알림(D-99). 하지 못했으면 늘 그 까닭을 말하고, 글이 들어갔으면 한도가 풀릴 때까지
    /// 한 번만 말한다. 그 밖(이미 말했음, 클립보드에만 남김 등)은 `otherwise` 다.
    fn limit_notice(
        &self,
        notice: Option<Notice>,
        status: UtteranceStatus,
        hit: LimitHit,
        otherwise: impl FnOnce(Option<Notice>) -> Option<Notice>,
    ) -> Option<Notice> {
        let outcome = match &notice {
            Some(Notice::TranscriptionFailed) => LimitOutcome::NotTranscribed,
            Some(Notice::Command {
                reason: CommandReason::RewriteFailed,
            }) => LimitOutcome::NotRewritten,
            None if matches!(
                status,
                UtteranceStatus::Inserted | UtteranceStatus::InsertUnconfirmed
            ) && talkloft_runtime::limit_notice::take(
                &self.ctx.data_dir,
                hit,
                UnixMillis::now(),
            ) =>
            {
                LimitOutcome::Inserted
            }
            _ => return otherwise(notice),
        };
        Some(Notice::LimitExceeded {
            limit: match hit.limit {
                RelayLimit::Audio => LimitName::Audio,
                RelayLimit::Tokens => LimitName::Tokens,
            },
            outcome,
            resets_at: (hit.resets_at_ms).and_then(|at| u32::try_from(at / 1000).ok()),
        })
    }

    /// 미리보기 패널을 띄우고 사용자의 결정을 기다린다(floating-ui.md 「미리보기 패널」). 지연(`latency_ms`)은 키를 뗀 뒤
    /// 패널이 뜰 때까지(앞 패널이 닫히기와 진행 중인 녹음이 끝나기를 기다린 시간은 뺀다), 편집 시간은 `preview_ms` 로 따로 남긴다(「지연 기준」).
    /// 패널이 떴으면 취소·입력 실패여도 `latency_ms` 를 남긴다(storage.md).
    ///
    /// `cancel` 은 패널이 키를 잃은 동안에만 둔다(D-59, 다른 처리가 남았으면 그대로 둔다) — 패널이 키를 잃어도 전역
    /// `cancel` 로 닫을 수 있게, 패널이 키를 가진 동안은 패널의 `Esc` 가 모드대로 동작하게. 띄운 직후는 키를 얻었다는 알림
    /// ([`Dictation::preview_key_changed`])이 오기 전이라 키가 없는 것으로 보고 `cancel` 을 둔다.
    ///
    /// 입력으로 끝나면 패널의 차례(`turn`)를 쥔 채 돌려준다 — 그 입력을 마칠 때까지 다른 패널·입력이 끼어들지 않게.
    async fn run_preview(
        self: &Arc<Self>,
        job: &Job,
        trace: &mut Trace,
        text: &str,
        latency_from: Instant,
        on_focus_change: talkloft_config::profiles::FocusChange,
        command: Option<&SelectionContext>,
    ) -> Previewed {
        let input = trace
            .replaced
            .as_ref()
            .map_or_else(|| text.to_owned(), |r| r.text.expose().clone());
        let (header, summary) =
            preview::header_and_summary(trace, job.pill.clone(), job.focus.app_id.clone());
        let (decide, decision) = tokio::sync::oneshot::channel();
        let open = OpenPreview {
            id: job.id,
            draft: Draft::new(text),
            results: vec![PanelResult {
                assembly: Arc::clone(&job.assembly),
                text: Sensitive::new(newlines(text)),
                header,
                summary,
                profile_id: job.choice.as_ref().map(|c| c.id.clone()),
                cleaned: None,
            }],
            input: Sensitive::new(input),
            focus: job.focus.clone(),
            // 명령 방식은 다른 앱에 넣지 않는다 — 대체할 선택은 녹음을 시작한 앱에 있다.
            follow_focus: command.is_none()
                && on_focus_change == talkloft_config::profiles::FocusChange::Paste,
            command: command.map(|c| c.text.clone()),
            replaceable: command.is_none_or(command::replaceable),
            decision: Some(decide),
            has_key: false,
            origin: Origin {
                assembly: Arc::clone(&job.assembly),
                choice: job.choice.clone(),
                pill: job.pill.clone(),
                // 명령 방식의 선택은 맥락이 아니라 다시 쓸 글이다.
                selection: job
                    .selection
                    .context()
                    .filter(|_| command.is_none())
                    .map(|c| c.text),
            },
            task: None,
            outcome: None,
            note: None,
            failed: None,
            before_press: None,
            behind: Vec::new(),
            generation: 0,
        };
        let Some((turn, waited)) = self.open_in_turn(job, open).await else {
            trace.kept_when_cancelled = true;
            return Previewed::Cancelled { edited: None };
        };
        // 패널만 남아도 키를 얻기 전까지 `cancel` 은 둔다(D-59).
        self.sync_busy();
        self.ports.ui.pill(PillState::Hidden);
        trace.latency_ms = Some(millis(latency_from.elapsed().saturating_sub(waited)));
        self.ports.ui.preview(Some(job.id));
        tracing::info!(utterance = %job.id, latency_ms = trace.latency_ms, "preview opened");
        let opened_at = Instant::now();
        let decision = tokio::select! {
            decision = decision => decision.unwrap_or(Decision::Cancel),
            () = job.cancel.cancelled() => Decision::Cancel,
        };
        let (open, voice) = {
            let mut state = self.lock();
            let open = state.preview.take();
            // 패널과 함께 패널 안의 작업도 끝낸다(앱 종료·발화 취소로 닫힐 때). 입력은 작업 중에 받지 않는다.
            let voice = state.end_recording(|active| active.job.voice);
            (open, voice)
        };
        if let Some(task) = open.as_ref().and_then(|o| o.task.as_ref()) {
            task.cancel.cancel();
        }
        if let Some(active) = voice {
            self.drop_voice(active);
        }
        // 붙여넣기보다 먼저 닫는다 — 패널이 키 윈도로 남으면 붙여넣기 키가 패널로 간다.
        self.ports.ui.preview(None);
        {
            let state = self.lock();
            if let Some(pill) = state.pill_after_panel(job.id) {
                self.ports.ui.pill(pill);
            }
            drop(state);
        }
        let Some(mut open) = open else {
            return Previewed::Cancelled { edited: None };
        };
        // 다시 정리했으면 발화의 LLM 기록·`final_text` 는 지금 글이 나온 정리의 것이다(D-61 「기록」). 다시 정리를 되돌렸으면
        // 앞 정리의 것이다.
        if let Some(cleaned) = open.take_cleaned() {
            trace.llm = cleaned.llm;
            trace.tone = cleaned.tone;
            trace.llm_skipped_reason = cleaned.skipped_reason;
        }
        let edited = open.edited();
        let empty = edited.is_blank();
        let cancelled = empty || matches!(decision, Decision::Cancel);
        trace.preview = Some(PreviewRecord {
            preview_ms: u64::try_from(opened_at.elapsed().as_millis()).unwrap_or(u64::MAX),
            edit_count: edited.edit_count(),
            cancelled,
        });
        tracing::info!(
            utterance = %job.id,
            cancelled,
            edits = edited.edit_count(),
            "preview closed"
        );
        match decision {
            Decision::Insert { enter, target } if !empty => {
                // 패널이 화면에서 내려가기 전에 키를 보내면 키가 패널(우리 프로세스)로 갈 수 있다(D-63). 원래 앱을
                // 앞으로 가져오는 것도 그 뒤에 한다. 내려가지 않으면 키를 붙잡는다.
                let hold_keys = !self.panel_off_screen(job.id).await;
                let started_in = match target {
                    Target::Original { reactivate } => {
                        if reactivate && !hold_keys {
                            self.reactivate(&job.focus).await;
                        }
                        job.focus.clone()
                    }
                    Target::Current(now) => now,
                };
                Previewed::Insert {
                    edited,
                    enter,
                    started_in,
                    hold_keys,
                    turn,
                }
            }
            _ => Previewed::Cancelled {
                edited: Some(edited),
            },
        }
    }

    /// 패널의 차례가 오고 진행 중인 녹음이 끝나면 `open` 을 연다. 쥔 차례와 기다린 시간을 돌려준다. 기다리는 동안 취소되면
    /// `None`.
    ///
    /// 녹음 중에 열지 않는 것은 패널이 알약과 같은 자리에 뜨고, 녹음 표시와 「완료」·`Esc` 의 뜻이 바뀌기 때문이다. 녹음이
    /// 없는 것을 본 잠금 안에서 열어 그 사이 새 녹음이 시작되지 않는다. 차례는 쥔 채 기다린다 — 뒤 발화의 입력이 이 글보다
    /// 먼저 들어가지 않는다. 앞선 발화가 늦게 왔으면 차례를 그 발화에 넘긴다. 아직 정리 중인 앞 발화는 기다리지 않는다 —
    /// 그 정리가 멈추면 이 글까지 열리지 않는다.
    async fn open_in_turn(&self, job: &Job, open: OpenPreview) -> Option<(PanelTurn, Duration)> {
        let since = Instant::now();
        self.set_waiting(job.id, Some(Waiting::Panel));
        loop {
            let turn = tokio::select! {
                turn = Arc::clone(&self.panel_gate).write_owned() => turn,
                () = job.cancel.cancelled() => break,
            };
            loop {
                let ended = self.recording_ended.notified();
                tokio::pin!(ended);
                // 상태를 보기 전에 걸어 둔다 — 본 뒤에 끝난 녹음의 알림을 놓치지 않는다.
                ended.as_mut().enable();
                {
                    let mut state = self.lock();
                    if job.cancel.is_cancelled() || state.earlier_panel_waiting(job.id) {
                        break;
                    }
                    if state.recording.is_none() && !state.starting {
                        if let Some(own) = state.processing.get_mut(&job.id) {
                            own.waiting = None;
                        }
                        state.preview = Some(open);
                        return Some((turn, since.elapsed()));
                    }
                }
                tokio::select! {
                    () = ended => {}
                    () = job.cancel.cancelled() => break,
                }
            }
            if job.cancel.is_cancelled() {
                break;
            }
        }
        self.set_waiting(job.id, None);
        tracing::info!(utterance = %job.id, "cancelled while waiting to open the preview");
        None
    }

    /// 열린(또는 열릴) 패널이 있으면 닫힐 때까지 기다려 입력할 차례를 얻는다([`Dictation::panel_gate`]). 차례와 기다린 시간을
    /// 돌려준다. 기다리는 동안 취소되면 `None`.
    async fn input_turn(
        &self,
        id: Option<UtteranceId>,
        cancel: &CancelToken,
    ) -> Option<(Turn, Duration)> {
        if let Ok(turn) = Arc::clone(&self.panel_gate).try_read_owned() {
            return Some((Turn::Input(turn), Duration::ZERO));
        }
        tracing::info!("input waits for the preview panel to close");
        let since = Instant::now();
        if let Some(id) = id {
            self.set_waiting(id, Some(Waiting::Input));
        }
        let turn = tokio::select! {
            turn = Arc::clone(&self.panel_gate).read_owned() => Some(turn),
            () = cancel.cancelled() => None,
        };
        if let Some(id) = id {
            self.set_waiting(id, None);
        }
        // 차례와 취소가 함께 왔으면 취소다(앱 종료가 앞 패널을 닫으며 이 발화도 취소한다).
        turn.filter(|_| !cancel.is_cancelled())
            .map(|turn| (Turn::Input(turn), since.elapsed()))
    }

    /// 발화 `id` 가 기다리는 것을 적고, 녹음 중이고 「앞 글이 확인을 기다려요」가 바뀌면 알약을 다시 보낸다.
    fn set_waiting(&self, id: UtteranceId, waiting: Option<Waiting>) {
        let mut state = self.lock();
        let before = state.panel_waiting();
        if let Some(own) = state.processing.get_mut(&id) {
            own.waiting = waiting;
        }
        if state.panel_waiting() != before
            && let Some(pill) = state.recording_pill()
        {
            self.ports.ui.pill(pill);
        }
        drop(state);
    }

    /// 명령 방식(selection-context.md 「명령 방식」)의 결과를 넣는다: 늘 미리보기로 원래 선택과 새 텍스트를 나란히
    /// 보이고, 넣으면 선택 영역이 아직 같은지(같은 앱, 같은 글자) 확인한 뒤 붙여넣어 대체한다. 바뀌었으면 클립보드에만
    /// 남기고 알린다. 대체라 선택을 접지 않고 띄어쓰기도 두지 않는다. 프로필 `press_enter`·`on_focus_change: paste` 는
    /// 쓰지 않는다 — Enter 는 `⌘⇧Enter` 로 이번만 누른다. 기록 상태·알림과 패널의 편집 결과를 돌려준다.
    async fn deliver_command(
        self: &Arc<Self>,
        job: &Job,
        trace: &mut Trace,
        text: &str,
        latency_from: Instant,
        context: &SelectionContext,
        profile: Option<&Profile>,
    ) -> (UtteranceStatus, Option<Notice>, Option<EditedText>) {
        let mut options = insert_options(profile.map(|p| &p.output), self.ctx.platform);
        options.paste.press_enter = false;
        options.paste.keep_selection = KeepSelection::Off;
        options.paste.space_before = false;
        options.on_focus_change = talkloft_config::profiles::FocusChange::Clipboard;
        trace.output_mode = Some(OutputMode::Preview);
        let previewed = self
            .run_preview(
                job,
                trace,
                text,
                latency_from,
                options.on_focus_change,
                Some(context),
            )
            .await;
        let (edited, enter, hold_keys, turn) = match previewed {
            Previewed::Insert {
                edited,
                enter,
                hold_keys,
                turn,
                ..
            } => (edited, enter, hold_keys, turn),
            Previewed::Cancelled { edited } => return (UtteranceStatus::Cancelled, None, edited),
        };
        options.paste.press_enter = enter;
        options.hold_keys = hold_keys;
        // 접근성이 편집할 수 없는 곳이라고 읽은 선택은 바꿀 수 없다(D-66): 붙여넣기 키가 그 요소로 가도 아무 일이 없고
        // 결과를 잃는다. 다시 읽지 않고 클립보드에만 남긴다. 패널이 화면에서 내려가지 않았으면(D-63) 어차피 키를 보내지
        // 않으므로 다시 읽지 않는다 — 복사 키를 보내면 그 키가 패널로 간다.
        let not_editable = !hold_keys && !command::replaceable(context);
        let changed = !hold_keys && !not_editable && !self.still_selected(job, context).await;
        if not_editable || changed {
            options.hold_keys = true;
        }
        let inserted = edited.text.expose().clone();
        let delivery = self
            .deliver(
                inserted,
                job.focus.clone(),
                options,
                job.cancel.clone(),
                Turn::Panel(turn),
            )
            .await;
        let (status, mut notice) = delivered_status(delivery).await;
        if let Some(Notice::ClipboardOnly { reason }) = notice.as_mut() {
            if not_editable {
                *reason = ClipboardReason::NotEditable;
            } else if changed {
                *reason = ClipboardReason::SelectionChanged;
            }
        }
        (status, notice, Some(edited))
    }

    /// 넣기 직전에 녹음을 시작한 앱에 같은 선택이 아직 있는지 본다(「명령 방식」). 접근성으로 읽었으면 접근성으로, 복사
    /// 키로 읽었으면 복사 키로 다시 읽는다(클립보드는 복사 키 대체가 되돌린다, D-11). 앞 앱이 다르면 다시 읽지 않는다 —
    /// 다른 앱에 복사 키를 보내지 않는다. 블로킹 스레드에서 읽는다.
    async fn still_selected(&self, job: &Job, original: &SelectionContext) -> bool {
        let output = Arc::clone(&self.ports.output);
        let started_in = job.focus.clone();
        let source = original.source;
        let read = tokio::task::spawn_blocking(move || {
            let now = output.focused_app().ok();
            if !now
                .as_ref()
                .is_some_and(|now| started_in.is_same_target(now))
            {
                return (now, None);
            }
            let reread = match source {
                SelectionSource::Accessibility => match output.read_selection() {
                    SelectionRead::Read { text, .. } => Some(Sensitive::new(text)),
                    _ => None,
                },
                SelectionSource::CopyFallback => output.copy_selection(),
            };
            (now, reread)
        })
        .await;
        let (now, reread) = read.unwrap_or((None, None));
        let same = command::still_selected(
            original,
            &job.focus,
            now.as_ref(),
            reread.as_ref().map(|t| t.expose().as_str()),
        );
        // 내용은 남기지 않는다(규칙 3). 판정과 경로만.
        tracing::info!(
            utterance = %job.id,
            source = source.as_str(),
            same_app = now.as_ref().is_some_and(|now| job.focus.is_same_target(now)),
            same,
            "selection checked before replacing"
        );
        same
    }

    /// 닫은 미리보기 패널이 윈도 서버의 화면에서 내려갈 때까지 [`PANEL_OFF_SCREEN_POLL`] 마다 본다(D-63). 내려갔으면
    /// `true`. [`PANEL_OFF_SCREEN_LIMIT`] 을 넘기면 `false` — 키를 보내지 않는다.
    ///
    /// `orderOut` 과 붙여넣기 거래는 같은 메인 스레드 작업 줄로 차례대로 돌지만, tao 는 그 줄을 한 번에 비워 둘 사이에
    /// 런 루프가 돌지 않을 수 있다. 그동안 윈도 서버는 패널을 화면에 둔 채 키 포커스를 넘기지 않는다. 그래서 같은
    /// 프로세스의 창 상태가 아니라 윈도 서버의 화면 목록을 본다. 보는 동안 메인 스레드를 쥐지 않는다.
    async fn panel_off_screen(&self, id: UtteranceId) -> bool {
        let ui = Arc::clone(&self.ports.ui);
        let started = Instant::now();
        let off = tokio::task::spawn_blocking(move || {
            loop {
                if ui.preview_off_screen() {
                    return true;
                }
                if started.elapsed() >= PANEL_OFF_SCREEN_LIMIT {
                    return false;
                }
                std::thread::sleep(PANEL_OFF_SCREEN_POLL);
            }
        })
        .await
        .unwrap_or(false);
        let waited_ms = millis(started.elapsed());
        if off {
            tracing::info!(utterance = %id, waited_ms, "preview panel off screen before the keys");
        } else {
            tracing::warn!(
                utterance = %id,
                waited_ms,
                reason = "panel_still_on_screen",
                "keys held: the preview panel did not leave the screen in time"
            );
        }
        off
    }

    /// 녹음을 시작한 앱을 앞으로 가져오고, 앞에 올 때까지 잠깐 기다린다. 오지 않으면 그대로 간다 — 붙여넣기 직전의 같은
    /// 앱 확인(D-11)이 클립보드에만 남긴다(규칙 7).
    async fn reactivate(&self, target: &FocusedApp) {
        let output = Arc::clone(&self.ports.output);
        let target = target.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if !output.activate(&target) {
                return;
            }
            for _ in 0..REACTIVATE_POLLS {
                if output
                    .focused_app()
                    .is_ok_and(|now| target.is_same_target(&now))
                {
                    return;
                }
                std::thread::sleep(REACTIVATE_POLL);
            }
        })
        .await;
    }

    /// 미리보기에서 고친 결과를 수정 로그에 남긴다(`source = preview_edit`, 조작 목록). 발화 행을 쓴 뒤에 부른다(외래 키).
    async fn save_preview_correction(&self, id: UtteranceId, edited: EditedText) {
        if !edited.is_correction() {
            return;
        }
        let store = Arc::clone(&self.ctx.store);
        let device = self.ctx.device_id;
        let saved = tokio::task::spawn_blocking(move || {
            history::with_store(&store, |s| {
                history::save_preview_correction(s, device, id, &edited.text, &edited.ops_json())
            })
        })
        .await;
        match saved {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::warn!(utterance = %id, %error, "preview correction not saved")
            }
            Err(_) => tracing::warn!(utterance = %id, "preview correction task failed"),
        }
    }

    /// 녹음 중인 발화의 「이번만 미리보기」를 켜고 끄고 알약에 보인다(단축키 `preview_once`, 알약의 「미리보기」). 이미 입력
    /// 방식이 정해진 녹음(프로필이 `preview`, 명령 방식, 고칠 수 없거나 모르는 선택, 패널의 음성 수정)은 바꾸지 않는다.
    /// 녹음 중이 아니면(녹음이 끝나는 순간에 누름) 무시한다 — 처리 중인 발화가 여럿이면 어느 것인지 정할 수 없다.
    ///
    /// `only` 가 있으면 그 발화의 녹음일 때만 바꾼다. 늦게 온 알약의 클릭이 다음 녹음을 바꾸지 않게 한다.
    pub fn toggle_preview_this_time(&self, only: Option<&str>) {
        let state = self.lock();
        let Some(active) = state.recording.as_ref().filter(|active| active.is(only)) else {
            tracing::info!("preview toggle ignored: that recording is not running");
            return;
        };
        let job = &active.job;
        if !matches!(job.output(), Some(PillOutput::Auto | PillOutput::ThisTime)) {
            tracing::info!(utterance = %job.id, "preview toggle ignored: the output mode is already decided");
            return;
        }
        let on = !job.this_time.fetch_xor(true, Ordering::SeqCst);
        tracing::info!(utterance = %job.id, on, "preview toggled for this utterance");
        // 잠근 채 보내 녹음이 끝난 뒤의 처리 알약을 덮지 않는다.
        if let Some(pill) = state.recording_pill() {
            self.ports.ui.pill(pill);
        }
        drop(state);
    }

    /// 앱이 끝난다. 열린 미리보기 패널이 있으면 `Esc` 와 같이 취소하고(D-52: `cancelled` + 패널에 띄운 결과, 고쳤으면
    /// 수정 행), 결과가 나와 차례를 기다리는 발화([`Waiting`])도 취소해 결과를 남긴다. 그 기록들을 `limit` 까지 기다린다.
    /// 넘기면 기다리지 않고 끝낸다 — 종료를 막지 않는다.
    pub async fn close_preview_on_exit(&self, limit: Duration) {
        let (waiting, mut unrecorded) = {
            let mut state = self.lock();
            let (ids, waiting): (Vec<UtteranceId>, Vec<CancelToken>) = state
                .processing
                .iter()
                .filter(|(_, p)| p.waiting.is_some())
                .map(|(id, p)| (*id, p.cancel.clone()))
                .unzip();
            let mut unrecorded = ids;
            if let Some(open) = state.preview.as_mut() {
                if let Some(decide) = open.decision.take() {
                    let _ = decide.send(Decision::Cancel);
                }
                unrecorded.push(open.id);
            }
            (waiting, unrecorded)
        };
        if unrecorded.is_empty() {
            return;
        }
        tracing::info!(utterances = ?unrecorded, "previews cancelled at exit");
        for token in waiting {
            token.cancel();
        }
        let recorded = async {
            loop {
                let settled = self.settled.notified();
                tokio::pin!(settled);
                // 상태를 보기 전에 걸어 둔다 — 본 뒤에 끝난 기록의 알림을 놓치지 않는다.
                settled.as_mut().enable();
                {
                    let state = self.lock();
                    unrecorded.retain(|id| state.processing.contains_key(id));
                }
                if unrecorded.is_empty() {
                    return;
                }
                settled.await;
            }
        };
        if tokio::time::timeout(limit, recorded).await.is_err() {
            tracing::warn!(utterances = ?unrecorded, "previews not recorded before exit");
        }
    }

    /// 열린 미리보기의 지금 상태(패널이 읽는다). 받아쓴 내용이라 로그에 남기지 않는다.
    pub fn preview_view(&self) -> Result<PreviewView, PreviewError> {
        let assembly = (self.ctx.assembly)();
        self.lock()
            .preview_view(&assembly)
            .ok_or(PreviewError::NotOpen)
    }

    /// 에디터의 글을 받아 둔다. 전역 `cancel` 과 앱 종료는 이 사본을 기록한다(D-92). 낡은 것과 작업이 글을 정한 뒤의 것은
    /// 조용히 버린다.
    pub fn preview_sync(&self, sync: PreviewSync) -> Result<(), PreviewError> {
        let (id, synced) = {
            let mut state = self.lock();
            let open = state.live_preview().ok_or(PreviewError::NotOpen)?;
            (open.id, open.sync(sync)?)
        };
        self.text_locked.notify_waiters();
        if synced == (Synced::Taken { view_changed: true }) {
            self.ports.ui.preview_changed(id);
        }
        Ok(())
    }

    /// `⌘Enter`(`enter` 면 `⌘⇧Enter`). `sync` 의 글을 넣는다 — 아직 보내는 중인 [`Self::preview_sync`] 를 기다리지 않아도
    /// 마지막 글이다. 녹음을 시작한 앱이 더 이상 앞에 없으면 넣지 않고 어디에 넣을지 묻는다 — 화면이 `target` 을 골라 다시
    /// 부른다(floating-ui.md 「포커스 처리」 끝 문단). 프로필이 `on_focus_change: paste` 면 묻지 않고 지금 앱에 넣는다.
    /// 블로킹이다(포커스 앱을 읽는다).
    pub fn preview_submit(
        &self,
        sync: PreviewSync,
        enter: bool,
        target: Option<PreviewTarget>,
    ) -> Result<PreviewSubmit, PreviewError> {
        let (focus, follow, command) = {
            let mut state = self.lock();
            let open = state.live_preview().ok_or(PreviewError::NotOpen)?;
            // 아직 보지 못한 결과가 사본에 들어 있다. 사용자가 본 적 없는 글을 넣지 않는다.
            if open.task.is_some() || open.unseen(&sync) {
                return Err(PreviewError::Busy);
            }
            open.sync(sync)?;
            (
                open.focus.clone(),
                open.follow_focus,
                open.command.is_some(),
            )
        };
        let now = self.ports.output.focused_app();
        let moved = matches!(&now, Ok(now) if focus.pid.is_some() && !focus.is_same_target(now));
        // 명령 방식은 녹음을 시작한 앱의 선택을 대체한다. 다른 앱으로 갔어도 묻지 않고 그 앱으로 돌아가 넣는다 — 지금
        // 앱에 넣는 것은 대체가 아니다. 넣기 직전에 선택이 그대로인지 다시 본다.
        let target = if command {
            Some(PreviewTarget::Original)
        } else {
            target
        };
        let target = match (target, now) {
            (Some(PreviewTarget::Current), Ok(now)) => Target::Current(now),
            (Some(PreviewTarget::Original), _) => Target::Original { reactivate: moved },
            (None, Ok(now)) if moved && follow => Target::Current(now),
            (None, Ok(now)) if moved => {
                return Ok(PreviewSubmit::AskTarget {
                    original_app: focus.app_id,
                    current_app: now.app_id,
                });
            }
            _ => Target::Original { reactivate: false },
        };
        // 포커스 앱을 읽는 사이 녹음 단축키가 음성 수정을 시작했을 수 있다.
        self.decide_preview(Decision::Insert { enter, target })?;
        Ok(PreviewSubmit::Inserting)
    }

    /// 패널을 취소한다(`Esc`). 결과는 기록에 남고 `paste_last` 로 붙일 수 있다(D-52). 화면이 아직 모르는 다시 정리·음성
    /// 수정이 막 시작됐으면 그 작업만 멈추고 패널은 남긴다(D-61) — 전역 `cancel` 과 같다.
    pub fn preview_cancel(self: &Arc<Self>) -> Result<(), PreviewError> {
        if self.stop_panel_task() {
            return Ok(());
        }
        self.decide_preview(Decision::Cancel)
    }

    /// 패널 안에서 도는 작업만 멈춘다(작업 중의 `Esc`). 작업이 이미 끝났으면 아무것도 하지 않는다 —
    /// [`Self::preview_cancel`] 로 보내면 화면이 끝난 것을 받기 전에 누른 `Esc` 가 패널을 닫는다.
    pub fn preview_stop(self: &Arc<Self>) {
        self.stop_panel_task();
    }

    fn stop_panel_task(self: &Arc<Self>) -> bool {
        let _entered = self.entered();
        let Some(stopped) = self.lock().stop_panel_task() else {
            return false;
        };
        self.panel_task_stopped(stopped);
        true
    }

    /// `⌘1`~`⌘9`: 전체를 그 번호의 프로필로 다시 정리한다(D-61). 번호는 지금 구성의 켜진 프로필 앞 9개다. 정리는 따로
    /// 돌고, 끝나면 패널을 다시 채우고 [`UiEvents::preview_changed`] 로 알린다. 돌려주는 것은 「정리 중」 상태다.
    pub fn preview_reclean(self: &Arc<Self>, number: u32) -> Result<PreviewView, PreviewError> {
        let _entered = self.entered();
        self.refuse_in_command_panel()?;
        let assembly = (self.ctx.assembly)();
        let index = preview::reclean_profiles(&assembly)
            .into_iter()
            .nth(usize::try_from(number).unwrap_or(0).wrapping_sub(1))
            .map(|(index, _)| index)
            .ok_or(PreviewError::NoProfile)?;
        let profile = &assembly.config().profiles.profiles[index];
        let cancel = CancelToken::new();
        let (id, input, generation) = {
            let mut state = self.lock();
            let open = state.live_preview().ok_or(PreviewError::NotOpen)?;
            if open.task.is_some() {
                return Err(PreviewError::Busy);
            }
            let generation = open.begin(
                PanelTaskKind::Reclean {
                    profile_id: profile.id.clone(),
                    profile: profile.display_name().to_owned(),
                    name_is_default: crate::default_profile_name::is_default_name(
                        &profile.id,
                        profile.name.as_deref(),
                    ),
                    loading_model: false,
                },
                cancel.clone(),
            );
            (open.id, open.input.clone(), generation)
        };
        tracing::info!(utterance = %id, profile = profile.id, "preview reclean started");
        let this = Arc::clone(self);
        let task_assembly = Arc::clone(&assembly);
        tokio::spawn(async move {
            this.run_reclean(id, generation, task_assembly, index, input, cancel)
                .await;
        });
        self.preview_view()
    }

    async fn run_reclean(
        self: Arc<Self>,
        id: UtteranceId,
        generation: u64,
        assembly: Arc<Assembly>,
        index: usize,
        input: Sensitive<String>,
        cancel: CancelToken,
    ) {
        let profile = &assembly.config().profiles.profiles[index];
        let request = self.content_request(id, &assembly, Some(profile), Instant::now());
        let cleaned = self
            .ask_for_panel(id, generation, request, &input, &cancel)
            .await;
        let mut state = self.lock();
        let Some(open) = state.panel_task(id, generation) else {
            return;
        };
        open.end_task();
        let outcome = if cancel.is_cancelled() {
            "cancelled"
        } else {
            match (&cleaned.llm, cleaned.text(&input)) {
                // 체인이 모두 실패해 원문으로 끝났다 — 앞 결과를 그대로 둔다.
                (Some(llm), _) if matches!(llm.output, talkloft_core::LlmOutput::Raw { .. }) => {
                    open.note = Some(PreviewNote::RecleanFailed);
                    "failed"
                }
                (_, Some(text)) => {
                    let text = text.expose().clone();
                    let skipped = cleaned.skipped_reason.clone();
                    open.reclean(cleaned, &text, &assembly, profile, skipped);
                    "applied"
                }
                _ => "cancelled",
            }
        };
        drop(state);
        tracing::info!(utterance = %id, profile = profile.id, outcome, "preview recleaned");
        self.ports.ui.preview_changed(id);
    }

    /// 말한 내용을 받아쓰기처럼 정리하는 요청(다시 정리, 다시 녹음, 커서에 추가).
    fn content_request(
        &self,
        id: UtteranceId,
        assembly: &Arc<Assembly>,
        profile: Option<&Profile>,
        budget_from: Instant,
    ) -> PanelRequest {
        let chain = built_chain(id, self.ports.llm.chain(assembly, profile));
        let no_profile;
        let profile = match profile {
            Some(profile) => profile,
            None => {
                no_profile = profile_defaults();
                &no_profile
            }
        };
        let prompts = &assembly.config().prompts;
        // 다시 정리·음성 수정도 원래 발화의 선택 텍스트를 맥락으로 쓴다(D-20).
        let selected = self
            .lock()
            .preview
            .as_ref()
            .filter(|open| open.id == id)
            .and_then(|open| open.origin.selection.clone());
        let cleaner = assembly
            .cleaner(profile, prompt_source(profile, prompts))
            .with_selected_text(selected);
        PanelRequest {
            assembly: Arc::clone(assembly),
            chain,
            cleaner,
            budget_from,
        }
    }

    /// 패널의 다시 정리·음성 수정이 LLM 을 한 번 부른다(D-61). 알약이 아니라 패널에 「모델을 올리는 중」을 보인다(D-60).
    async fn ask_for_panel(
        &self,
        id: UtteranceId,
        generation: u64,
        request: PanelRequest,
        input: &Sensitive<String>,
        cancel: &CancelToken,
    ) -> talkloft_core::preview::CleanedInput {
        let PanelRequest {
            assembly,
            chain,
            cleaner,
            budget_from,
        } = request;
        let warming = chain.entries().first().and_then(|entry| {
            let provider = entry.provider.id();
            self.ports
                .llm
                .warming(&assembly, provider)
                .map(|running| (provider.to_owned(), running))
        });
        let ready = async {
            if let Some((provider, running)) = &warming
                && !running.is_finished()
            {
                tracing::info!(utterance = %id, provider, "llm waits for warm-up");
                self.set_task_loading(id, generation);
                running.finished().await;
                true
            } else {
                false
            }
        };
        talkloft_core::preview::clean_when_ready(
            &chain,
            &cleaner,
            input,
            budget_from,
            cancel,
            &id.to_string(),
            ready,
        )
        .await
    }

    /// 패널 작업이 준비 운전을 기다린다(「모델을 올리는 중」).
    fn set_task_loading(&self, id: UtteranceId, generation: u64) {
        {
            let mut state = self.lock();
            let Some(task) = state
                .panel_task(id, generation)
                .and_then(|open| open.task.as_mut())
            else {
                return;
            };
            match &mut task.kind {
                PanelTaskKind::Reclean { loading_model, .. } => *loading_model = true,
                PanelTaskKind::Voice { stage, .. } => {
                    *stage = VoiceStage::Cleaning {
                        loading_model: true,
                    };
                }
            }
        }
        self.ports.ui.preview_changed(id);
    }

    /// 패널의 단추·단축키로 음성 수정을 시작한다(D-92). 지금 할 수 없는 목적이면 녹음하지 않고 패널에 까닭을 보인다.
    pub fn preview_voice_start(self: &Arc<Self>, purpose: EditPurpose) -> Result<(), PreviewError> {
        let _entered = self.entered();
        self.start_voice(Some(purpose), None)
    }

    /// 실패한 음성 수정이 알아들은 말로 `purpose` 를 다시 한다. 다시 녹음하지 않는다. 글과 선택은 지금 것이다.
    pub fn preview_voice_retry(self: &Arc<Self>, purpose: EditPurpose) -> Result<(), PreviewError> {
        let _entered = self.entered();
        let assembly = (self.ctx.assembly)();
        let cancel = CancelToken::new();
        let (panel, started) = {
            let mut state = self.lock();
            let open = state.live_preview().ok_or(PreviewError::NotOpen)?;
            if open.task.is_some() {
                return Err(PreviewError::Busy);
            }
            let words = open
                .failed
                .as_ref()
                .map(|failed| failed.heard.clone())
                .filter(|words| !words.expose().is_empty())
                .ok_or(PreviewError::NoWords)?;
            let refusal = open.refusal(purpose, &assembly);
            let started = refusal.is_none().then(|| {
                let task = PanelTaskKind::Voice {
                    purpose,
                    by_key: false,
                    stage: VoiceStage::Cleaning {
                        loading_model: false,
                    },
                };
                (open.begin(task, cancel.clone()), words)
            });
            open.note = refusal;
            (open.id, started)
        };
        self.ports.ui.preview_changed(panel);
        if let Some((generation, words)) = started {
            tracing::info!(utterance = %panel, purpose = purpose.core().as_str(), "voice edit retried");
            let this = Arc::clone(self);
            tokio::spawn(async move {
                this.wait_for_text(panel, generation).await;
                let now = Instant::now();
                this.run_voice(panel, generation, words, now, &cancel).await;
            });
        }
        Ok(())
    }

    /// 음성 수정의 녹음을 끝낸다(패널의 「완료」). 그런 녹음이 없으면 아무것도 하지 않는다.
    pub fn preview_voice_stop(self: &Arc<Self>) {
        let _entered = self.entered();
        drop(self.end_voice_recording(Instant::now()));
    }

    /// 음성 수정을 녹음하는 중이면 `at` 에 끝내고 처리한다.
    fn end_voice_recording(self: &Arc<Self>, at: Instant) -> Option<JoinHandle<Processed>> {
        let mut active = self.end_recording(|active| active.job.voice)?;
        active.job.record_style = Some(RecordStyle::Tapped);
        // 시작한 단축키와 방금 누른 단축키의 상태를 되돌린다. 안 그러면 다음 누름이 새 녹음 대신 종료가 된다
        // ([`Self::finish_recording`] 과 같다).
        self.ports.hotkeys.recording_ended();
        Some(self.finish(active, at))
    }

    /// 음성 수정의 녹음을 시작한다(D-61). 원래 발화의 구성·프로필로 받아쓴다. `purpose` 가 없으면(녹음 단축키) 선택이 있는지로
    /// 정한다. `pressed` 는 시작한 녹음 단축키다. 지금 할 수 없는 목적이거나 마이크·모델 때문에 시작하지 못하면 패널에 까닭을
    /// 알린다.
    fn start_voice(
        self: &Arc<Self>,
        purpose: Option<EditPurpose>,
        pressed: Option<&HotkeyCommand>,
    ) -> Result<(), PreviewError> {
        let now = (self.ctx.assembly)();
        let (origin, id, edit) = {
            let mut state = self.lock();
            let recording = state.recording.is_some();
            let open = state.live_preview().ok_or(PreviewError::NotOpen)?;
            if open.task.is_some() || recording {
                return Err(PreviewError::Busy);
            }
            if let Some(refusal) = purpose.and_then(|purpose| open.refusal(purpose, &now)) {
                tracing::info!(utterance = %open.id, reason = ?refusal, "voice edit refused");
                open.note = Some(refusal);
                let id = open.id;
                drop(state);
                self.ports.hotkeys.recording_ended();
                self.ports.ui.preview_changed(id);
                return Ok(());
            }
            let edit = purpose
                .is_some_and(|purpose| purpose.core().is_instruction())
                .then(|| open.edit_profile(&now));
            (open.origin.clone(), open.id, edit)
        };
        let assembly = origin.assembly;
        let profile = origin
            .choice
            .as_ref()
            .map(|c| &assembly.config().profiles.profiles[c.index]);
        let provider = assembly.stt_provider_name(profile).to_owned();
        let started = self.ports.stt.chain(&provider).and_then(|chain| {
            let ui = Arc::clone(&self.ports.ui);
            let levels: LevelCallback = Arc::new(move |levels| ui.levels(levels));
            self.ports
                .recorder
                .start(levels)
                .map(|source| (chain, source))
        });
        let (chain, source) = match started {
            Ok(started) => started,
            Err(NotStarted { reason, detail }) => {
                tracing::warn!(provider, %detail, "voice edit not started");
                self.ports.hotkeys.recording_ended();
                self.notice(Notice::NotReady { reason });
                return Ok(());
            }
        };
        let session = RecordingSession::start(
            Arc::clone(&source) as Arc<dyn AudioSource>,
            timed_chain(&chain, &assembly, |stt| stt),
            assembly.stt_settings(profile),
        );
        match &edit {
            Some((assembly, index)) => {
                let profile = index.map(|i| &assembly.config().profiles.profiles[i]);
                self.ports.llm.warm_command(assembly, profile);
            }
            None => self.ports.llm.warm(&assembly, profile),
        }
        let job = Job {
            id: session.id(),
            cancel: session.cancel_token(),
            focus: FocusedApp::default(),
            choice: origin.choice.clone(),
            assembly: Arc::clone(&assembly),
            pill: origin.pill.clone(),
            record_style: None,
            retry: false,
            audio: None,
            this_time: Arc::default(),
            voice: true,
            selection: Arc::default(),
            command: false,
            // 패널의 글 일부를 바꾸는 작업이라 단계별이다(통합 처리는 발화 하나를 처리한다).
            integrated: None,
        };
        // 받아쓰는 구성은 원래 발화의 것이지만 등록된 키는 지금 구성의 것이다.
        let keys = pill_keys(&now);
        let active = Active {
            session,
            source,
            job,
            partial: Arc::new(Partial::open()),
            started_at_ms: UnixMillis::now().0 as f64,
            warming: false,
            keys,
        };
        {
            let mut state = self.lock();
            let free = state.recording.is_none();
            let Some(open) = state
                .live_preview()
                .filter(|open| free && open.id == id && open.task.is_none())
            else {
                drop(state);
                active.session.cancel();
                active.source.stop();
                return Err(PreviewError::Busy);
            };
            let purpose_now = purpose.unwrap_or_else(|| open.purpose_by_key());
            open.begin(
                PanelTaskKind::Voice {
                    purpose: purpose_now,
                    by_key: purpose.is_none(),
                    stage: VoiceStage::Recording {
                        started_at_ms: active.started_at_ms,
                        finish_key: active.keys.finish.clone(),
                        held: pressed.is_some_and(|p| p.held),
                    },
                },
                active.job.cancel.clone(),
            );
            if let Some(task) = &mut open.task {
                task.press = pressed.map(|p| p.at);
            }
            // `retry_last` 의 녹음은 원래 발화의 것으로 둔다 — 보통 녹음과 달리 지우지 않는다.
            state.recording = Some(active);
        }
        tracing::info!(utterance = %id, provider, "voice edit started");
        self.sync_busy();
        self.ports.ui.preview_changed(id);
        Ok(())
    }

    /// 음성 수정의 녹음을 끝냈다. 받아쓴 말로 글을 고친다([`Self::run_voice`]). 발화 행은 만들지 않는다.
    fn finish_voice(
        self: &Arc<Self>,
        session: RecordingSession,
        source: Arc<dyn Recording>,
        job: Job,
        released_at: Instant,
    ) -> JoinHandle<Processed> {
        // 이 녹음은 `retry_last` 의 녹음으로 남기지 않는다.
        source.stop();
        let finishing = session.finish_at(released_at);
        let job_id = job.id;
        // 취소했으면 작업은 이미 비었다.
        let running = {
            let mut state = self.lock();
            state.live_preview().and_then(|open| {
                let id = open.id;
                let task = open.task.as_mut()?;
                let PanelTaskKind::Voice { stage, .. } = &mut task.kind else {
                    return None;
                };
                if task.cancel.is_cancelled() {
                    return None;
                }
                *stage = VoiceStage::Transcribing;
                Some((id, task.generation))
            })
        };
        self.sync_busy();
        if let Some((panel, _)) = running {
            self.ports.ui.preview_changed(panel);
        }
        let this = Arc::clone(self);
        tokio::spawn(async move {
            if let Some((panel, generation)) = running {
                let (output, ()) = tokio::join!(finishing, this.wait_for_text(panel, generation));
                this.process_voice(panel, generation, job, output).await;
            } else {
                finishing.await;
            }
            // 발화가 아니라 패널의 작업이라 기록하지 않는다. 돌려주는 값은 시험과 로그용이다.
            Processed {
                id: job_id,
                status: UtteranceStatus::Cancelled,
            }
        })
    }

    /// 에디터가 잠긴 글을 보낼 때까지 기다린다. 잠그라고 해도 한글 조합이 끝나야 잠기기 때문이다. 조합이 끝나지 않거나
    /// 화면이 답하지 않으면 [`TEXT_LOCK_LIMIT`] 뒤에 마지막 사본으로 정한다 — 그 뒤에 바뀐 글에는 에디터가 결과를 넣지
    /// 않는다([`PreviewOutcome::revision`]).
    async fn wait_for_text(&self, panel: UtteranceId, generation: u64) {
        let limit = tokio::time::sleep(TEXT_LOCK_LIMIT);
        tokio::pin!(limit);
        loop {
            let locked = self.text_locked.notified();
            tokio::pin!(locked);
            // 상태를 보기 전에 걸어 둔다 — 본 뒤에 온 글의 알림을 놓치지 않는다.
            locked.as_mut().enable();
            {
                let mut state = self.lock();
                let task = state
                    .panel_task(panel, generation)
                    .and_then(|open| open.task.as_ref());
                if task.is_none_or(|task| task.frozen) {
                    return;
                }
            }
            tokio::select! {
                () = locked => {}
                () = &mut limit => break,
            }
        }
        let view_changed = self
            .lock()
            .panel_task(panel, generation)
            .is_some_and(OpenPreview::freeze);
        tracing::info!(utterance = %panel, "the editor did not lock in time");
        if view_changed {
            self.ports.ui.preview_changed(panel);
        }
    }

    /// 말한 것을 받아쓰고(사전 치환) 그 말로 글을 고친다. 받아쓴 것이 없거나 실패하면 글은 그대로 두고 알림을 남긴다.
    async fn process_voice(
        self: &Arc<Self>,
        panel: UtteranceId,
        generation: u64,
        job: Job,
        output: SessionOutput,
    ) {
        let released_at = output.released_at;
        let trace = Trace::from_session(
            output,
            &job.assembly.replacer(job.profile()),
            TraceContext {
                app_id: None,
                profile_id: job.choice.as_ref().map(|c| c.id.clone()),
                mode: Some(UtteranceMode::Dictate),
            },
        );
        let failed = match trace.outcome() {
            Outcome::Insert(words) => {
                let words = words.clone();
                return self
                    .run_voice(panel, generation, words, released_at, &job.cancel)
                    .await;
            }
            Outcome::Cancelled => return self.end_voice(panel, generation),
            Outcome::Failed => Some(VoiceFailure::NotTranscribed),
            Outcome::Empty => None,
        };
        {
            let mut state = self.lock();
            let Some(open) = state.panel_task(panel, generation) else {
                return;
            };
            match failed {
                Some(reason) => open.fail_voice(reason, Sensitive::default()),
                None => {
                    open.end_task();
                    open.note = Some(PreviewNote::NothingHeard);
                }
            }
        }
        tracing::info!(
            utterance = %panel,
            outcome = if failed.is_some() { "stt_failed" } else { "empty" },
            "preview voice edit finished"
        );
        self.ports.ui.preview_changed(panel);
    }

    /// 알아들은 말 `words` 로 글을 고친다(D-92). 지시면 지금 글의 프로필로 LLM 에 고치게 하고, 모두 실패하면 글을 그대로
    /// 두고 말만 남긴다 — 지시는 글에 들어가지 않는다. 새 내용이면 원래 프로필로 정리해 넣고, 정리만 실패하면 사전
    /// 치환까지 한 말을 넣는다(규칙 10). 그 사이 패널이 닫혔거나 작업을 취소했으면 버린다.
    async fn run_voice(
        self: &Arc<Self>,
        panel: UtteranceId,
        generation: u64,
        words: Sensitive<String>,
        released_at: Instant,
        cancel: &CancelToken,
    ) {
        let started = Instant::now();
        let now = (self.ctx.assembly)();
        // 글은 이미 정해져([`PanelTask::frozen`]) 작업이 끝날 때까지 바뀌지 않는다.
        let (purpose, target, origin, edit, llm_off) = {
            let mut state = self.lock();
            let Some(open) = state.panel_task(panel, generation) else {
                return;
            };
            let Some(PanelTaskKind::Voice { purpose, .. }) = open.task.as_ref().map(|t| &t.kind)
            else {
                return;
            };
            (
                *purpose,
                open.draft.target(),
                open.origin.clone(),
                open.edit_profile(&now),
                open.llm_off(&now),
            )
        };
        let core = purpose.core();
        let place = target.and_then(|target| Some((target.range(core)?, target)));
        let mut llm_provider = None;
        // 넣을 자리와 글, 정리가 실패한 말인지. `None` 이면 취소했다.
        let result = match place {
            None => Some(Err(VoiceFailure::NoPlace)),
            // 녹음하는 사이 프로필이 LLM 을 껐다. 아무것도 보내지 않는다.
            Some(_) if core.is_instruction() && llm_off => Some(Err(VoiceFailure::LlmOff)),
            Some((range, target)) => {
                self.set_voice_cleaning(panel, generation);
                let request = if core.is_instruction() {
                    let (assembly, index) = edit;
                    let profile = index.map(|i| &assembly.config().profiles.profiles[i]);
                    let chain = built_chain(panel, self.ports.llm.edit_chain(&assembly, profile));
                    PanelRequest {
                        chain,
                        cleaner: Cleaner::edit(target.clone(), core),
                        // 예산은 받아쓰기가 끝난 때부터 잰다 — 말이 길어 받아쓰기가 늦어도 고칠 시간이 준다면 안 된다.
                        budget_from: started,
                        assembly,
                    }
                } else {
                    let assembly = &origin.assembly;
                    let profile = origin
                        .choice
                        .as_ref()
                        .map(|c| &assembly.config().profiles.profiles[c.index]);
                    self.content_request(panel, assembly, profile, released_at)
                };
                let cleaned = self
                    .ask_for_panel(panel, generation, request, &words, cancel)
                    .await;
                let output = cleaned.llm.as_ref().map(|l| &l.output);
                if let Some(talkloft_core::LlmOutput::Provider { provider, .. }) = output {
                    llm_provider = Some(provider.clone());
                }
                let raw = match output {
                    Some(talkloft_core::LlmOutput::Raw { reason, .. }) => Some(reason),
                    _ => None,
                };
                match (raw, cleaned.text(&words)) {
                    _ if cancel.is_cancelled() => None,
                    (_, None) => None,
                    (Some(reason), _) if core.is_instruction() => {
                        Some(Err(VoiceFailure::of_chain(reason)))
                    }
                    (_, Some(text)) if core.is_instruction() => {
                        Some(Ok((range, newlines(text.expose()), false)))
                    }
                    (raw, Some(text)) => {
                        let insert = target.spaced(core, &newlines(text.expose()));
                        Some(Ok((range, insert.expose().clone(), raw.is_some())))
                    }
                }
            }
        };
        let Some(result) = result else {
            return self.end_voice(panel, generation);
        };
        let outcome = {
            let mut state = self.lock();
            let Some(open) = state.panel_task(panel, generation) else {
                return;
            };
            match result {
                Ok((range, insert, raw)) => {
                    let result = open.draft.result;
                    if open.publish(purpose.kind(), range, insert, result, raw) {
                        open.end_task();
                        if raw { "raw" } else { "applied" }
                    } else {
                        open.fail_voice(VoiceFailure::NoPlace, words);
                        "failed"
                    }
                }
                Err(reason) => {
                    open.fail_voice(reason, words);
                    "failed"
                }
            }
        };
        // 말과 글은 남기지 않는다(규칙 3).
        tracing::info!(
            utterance = %panel,
            purpose = core.as_str(),
            llm_provider = llm_provider.as_deref(),
            elapsed_ms = millis(started.elapsed()),
            outcome,
            "preview voice edit finished"
        );
        self.ports.ui.preview_changed(panel);
    }

    /// 음성 수정이 받아쓰기를 마치고 정리를 시작한다.
    fn set_voice_cleaning(&self, panel: UtteranceId, generation: u64) {
        {
            let mut state = self.lock();
            let Some(PanelTaskKind::Voice { stage, .. }) = state
                .panel_task(panel, generation)
                .and_then(|open| open.task.as_mut())
                .map(|task| &mut task.kind)
            else {
                return;
            };
            *stage = VoiceStage::Cleaning {
                loading_model: false,
            };
        }
        self.ports.ui.preview_changed(panel);
    }

    /// 결과 없이 끝난 음성 수정의 자리를 비운다.
    fn end_voice(&self, panel: UtteranceId, generation: u64) {
        let ended = self
            .lock()
            .panel_task(panel, generation)
            .and_then(OpenPreview::end_task)
            .is_some();
        if ended {
            self.ports.ui.preview_changed(panel);
        }
    }

    /// 명령 방식의 패널이면 다시 정리를 받지 않는다(LLM 입력이 지시라 다시 정리할 받아쓰기가 없다).
    fn refuse_in_command_panel(&self) -> Result<(), PreviewError> {
        let state = self.lock();
        let open = state.preview.as_ref().ok_or(PreviewError::NotOpen)?;
        if open.command.is_some() {
            return Err(PreviewError::NotInCommand);
        }
        Ok(())
    }

    fn decide_preview(&self, decision: Decision) -> Result<(), PreviewError> {
        let mut state = self.lock();
        let open = state.live_preview().ok_or(PreviewError::NotOpen)?;
        if open.task.is_some() {
            return Err(PreviewError::Busy);
        }
        if let Some(decide) = open.decision.take() {
            let _ = decide.send(decision);
        }
        Ok(())
    }

    /// LLM 정리(cleanup-prompt.md). 체인과 정리기는 녹음을 시작할 때의 구성·프로필(`job`)로 만든다 — 그 사이 설정을
    /// 다시 읽어도 이 발화는 시작할 때의 제공자를 끝까지 쓴다(providers.md 「동시성과 취소」). 발화 예산은 키를 뗀
    /// 시각부터 core 가 잰다. 체인을 만들지 못하면(설정 검증이 막지 못한 제공자 이름) 빈 체인으로 돌려
    /// `fallback_no_provider` 로 남긴다.
    async fn clean(
        self: &Arc<Self>,
        trace: &mut Trace,
        job: &Job,
        profile: Option<&Profile>,
        context: Option<&SelectionContext>,
    ) {
        let assembly = &job.assembly;
        // 명령 방식(D-20)은 명령 체인(프로필 `command_chain` → `chain` → `llm.chain`)을 쓴다.
        let chain = if job.command {
            self.ports.llm.command_chain(assembly, profile)
        } else {
            self.ports.llm.chain(assembly, profile)
        };
        let chain = chain.unwrap_or_else(|error| {
            tracing::warn!(utterance = %job.id, %error, "llm chain not built");
            LlmChain::new(
                Vec::new(),
                Duration::from_millis(u64::from(assembly.config().config.llm.budget_ms)),
            )
        });
        let chain = self.shown_chain(&chain, job);
        let no_profile;
        let profile = match profile {
            Some(profile) => profile,
            None => {
                no_profile = profile_defaults();
                &no_profile
            }
        };
        let prompts = &assembly.config().prompts;
        let cleaner = match context {
            // 명령 방식: 받아쓴 지시대로 선택 텍스트를 다시 쓴다. 지시가 짧아도 건너뛰지 않는다.
            Some(context) if job.command => Cleaner::command(context.text.clone()),
            _ => assembly
                .cleaner(profile, prompt_source(profile, prompts))
                .with_selected_text(context.map(|c| c.text.clone())),
        };
        // D-60: 체인 맨 앞 제공자의 준비 운전이 돌고 있으면 끝나기를 기다린 뒤 보낸다. 기다리는 동안 알약은 「모델을
        // 올리는 중」이다. 기다림은 정리를 실제로 부를 때만 시작한다(core 가 짧은 발화 등을 거른 뒤 `ready` 를 기다린다).
        let warming = chain.entries().first().and_then(|entry| {
            let provider = entry.provider.id();
            self.ports
                .llm
                .warming(assembly, provider)
                .map(|running| (provider.to_owned(), running))
        });
        // 실제로 기다렸으면 `true` — core 가 그때만 기다린 시간을 예산 기준에 더하고 `llm waited for warm-up` 을 남긴다.
        let ready = async {
            if let Some((provider, running)) = &warming
                && !running.is_finished()
            {
                tracing::info!(utterance = %job.id, provider, "llm waits for warm-up");
                self.show_stage(
                    job.id,
                    job.pill.clone(),
                    &job.cancel,
                    PillStage::Cleaning {
                        llm: Some(shown_llm(assembly, provider)),
                        loading_model: true,
                    },
                );
                running.finished().await;
                true
            } else {
                false
            }
        };
        trace
            .run_llm_when_ready(&chain, &cleaner, &job.cancel, ready)
            .await;
        // 기다리던 발화를 취소했으면 준비 운전도 끊는다 — 끝없이 걸린 서버를 놓아 다음 발화가 다시 기다리지 않게.
        if let Some((provider, running)) = warming
            && job.cancel.is_cancelled()
            && !running.is_finished()
        {
            tracing::info!(utterance = %job.id, provider, "llm warm-up aborted by cancel");
            running.abort();
        }
    }

    /// 칸마다 [`ShownLlm`] 을 씌운다. 시간 제한과 예산은 그대로다.
    fn shown_chain(self: &Arc<Self>, chain: &LlmChain, job: &Job) -> LlmChain {
        let entries = chain
            .entries()
            .iter()
            .map(|entry| {
                let shown = ShownLlm {
                    shown: shown_llm(&job.assembly, entry.provider.id()),
                    inner: Arc::clone(&entry.provider),
                    dictation: Arc::clone(self),
                    id: job.id,
                    pill: job.pill.clone(),
                    cancel: job.cancel.clone(),
                };
                ChainEntry::new(Arc::new(shown) as Arc<dyn LlmProvider>, entry.timeout)
            })
            .collect();
        LlmChain::new(entries, chain.budget())
    }

    /// 처리 중 알약의 단계를 바꾼다(floating-ui.md 「상태와 화면」의 처리): 받아쓰기가 끝나면 정리, 정리 중에는 지금
    /// 부르는 LLM 칸. 다음 녹음이 시작됐으면 알약은 그 녹음을 보이고 있으므로, 패널이 열려 있으면 패널을 덮으므로, 취소됐으면 알약이 곧 닫히므로 보내지
    /// 않는다. 녹음 시작과 엇갈리지 않게 상태를 잠근 채 보낸다 — 녹음이 먼저 잡았으면 여기서 보지 않고, 여기가 먼저면
    /// 녹음 알약이 뒤에 덮는다. 보내지 않아도 이 발화의 마지막 단계로 적어 둔다(패널이 닫힌 뒤 알약을 돌려줄 때 쓴다,
    /// [`State::pill_after_panel`]).
    fn show_stage(
        &self,
        id: UtteranceId,
        pill: Option<PillProfile>,
        cancel: &CancelToken,
        stage: PillStage,
    ) {
        let mut state = self.lock();
        if cancel.is_cancelled() {
            return;
        }
        let pill = PillState::Processing {
            profile: pill,
            stage,
            stages: PROCESSING_STAGES,
        };
        state.processing_pills.insert(id, pill.clone());
        if state.processing_pill_hidden() {
            return;
        }
        self.ports.ui.pill(pill);
        drop(state);
    }

    /// 입력한다. 붙여넣기는 메인 스레드 작업과 앞 붙여넣기의 정산을 기다리므로 블로킹 스레드에서.
    ///
    /// 패널이나 다른 입력과 겹치지 않게 차례(`turn`)를 쥔 채 한다. 같은 앱 확인(규칙 7)은 차례를 기다린 뒤 입력할 때 한다.
    async fn deliver(
        &self,
        text: String,
        started_in: FocusedApp,
        options: InsertOptions,
        cancel: CancelToken,
        turn: Turn,
    ) -> Delivery {
        let output = Arc::clone(&self.ports.output);
        let delivery = tokio::task::spawn_blocking(move || {
            output.insert(&text, &started_in, &options, cancel)
        })
        .await
        .unwrap_or_else(|_| Delivery::Lost("insert task failed".into()));
        drop(turn);
        delivery
    }

    /// 처리 하나가 끝났다. 녹음도 다른 처리도 없으면 `cancel` 을 내리고(미리보기 패널만 남았으면 `cancel` 만 둔다, D-59)
    /// 알약을 닫거나 알림을 띄운다.
    ///
    /// 미리보기 패널이 키를 얻었다(`true`)·잃었다(`false`)(패널 창의 `becomeKeyWindow`·`resignKeyWindow`, D-59). 열린
    /// 패널이 없으면(닫히며 키를 잃음) 아무것도 하지 않는다. 단축키 단계를 바로 고친다 — 키를 가지면 `cancel` 을 내려
    /// 패널의 `Esc` 가 모드대로 동작하게, 잃으면 `cancel` 을 등록해 다른 앱에서도 패널을 닫을 수 있게.
    pub fn preview_key_changed(&self, has_key: bool) {
        if self.note_preview_key(has_key) {
            self.sync_busy();
        }
    }

    /// [`Self::preview_key_changed`] 의 상태 쪽. 바뀌었으면 `true`. 메인 스레드에서 차례대로 부르고 단계는 따로
    /// [`Self::sync_busy`] 로 넘긴다(단축키 서비스는 응답을 기다리므로 메인 스레드에서 넘기지 않는다).
    pub fn note_preview_key(&self, has_key: bool) -> bool {
        let mut state = self.lock();
        match state.preview.as_mut() {
            Some(open) if open.has_key != has_key => {
                open.has_key = has_key;
                true
            }
            _ => false,
        }
    }

    /// 지금 상태의 단계([`State::busy_level`])를 단축키 서비스에 넘긴다. 같은 단계는 다시 넘기지 않는다. 넘기기를 잠금
    /// 하나로 묶고 그 안에서 상태를 읽으므로, 패널 키 알림과 처리 흐름이 엇갈려도 마지막에 넘긴 것이 지금 상태다.
    pub fn sync_busy(&self) {
        let mut applied = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        let level = self.lock().busy_level();
        if *applied != Some(level) {
            self.ports.hotkeys.set_busy(level);
            *applied = Some(level);
        }
    }

    /// 녹음 중에 끝난 발화의 알림은 버리지 않고 맡아 두었다가(`carried`), 녹음이 끝나고 처리까지 마쳐 한가해지면 보인다
    /// (text-insertion.md 「붙여넣을 수 없는 경우」의 알림). 이 발화에도 알림이 있으면 그것을 먼저 보이고 맡은 것을
    /// 차례로 이어 보인다. 다만 뒤 발화가 클립보드에 남았으면 앞 발화의 「클립보드에만」 알림은 버린다 — 앞 발화 텍스트는
    /// 이미 클립보드에 없어 틀린 말이 된다([`carry`]). 버린 알림의 발화는 기록 화면이 「클립보드에만」으로 따로 표시한다.
    fn settle(&self, id: UtteranceId, notice: Option<Notice>) {
        let mut show = {
            let mut state = self.lock();
            state.processing.remove(&id);
            self.settled.notify_waiters();
            state.processing_pills.remove(&id);
            if state.retry_in_flight == Some(id) {
                state.retry_in_flight = None;
            }
            if let Some(panel) = state.live_preview().map(|open| open.id) {
                // 알약은 패널을 덮는다. 알림을 패널 안에 보이고, 알림이 없어도 기다리는 받아쓰기 수를 다시 읽게 한다.
                let notices: Vec<Notice> = state.carried.drain(..).chain(notice).collect();
                if let Some(open) = state.live_preview() {
                    for notice in notices {
                        carry(&mut open.behind, notice);
                    }
                }
                drop(state);
                self.sync_busy();
                self.ports.ui.preview_changed(panel);
                return;
            }
            // 패널이 닫히는 중이면 패널의 발화가 끝날 때 보인다.
            if state.recording.is_some() || state.preview.is_some() {
                if let Some(notice) = notice {
                    carry(&mut state.carried, notice);
                }
                Vec::new()
            } else {
                // 열린 미리보기 패널의 발화는 바쁨에 넣지 않는다 — 패널만 남으면 키를 잃었을 때만 `cancel` 을 둔다(D-59).
                let idle = !state.processing_besides_panel();
                let own = notice.map(|notice| {
                    if is_clipboard(&notice) {
                        state.carried.retain(|n| !is_clipboard(n));
                    }
                    PillState::Notice {
                        notice,
                        earlier: false,
                    }
                });
                // 다른 처리가 아직 남았으면 맡은 알림은 그것이 끝날 때까지 둔다.
                let carried: Vec<PillState> = if idle {
                    state
                        .carried
                        .drain(..)
                        .map(|notice| PillState::Notice {
                            notice,
                            earlier: true,
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                let mut show: Vec<PillState> = own.into_iter().chain(carried).collect();
                if show.is_empty() && idle {
                    show.push(PillState::Hidden);
                }
                show
            }
        };
        self.sync_busy();
        match show.len() {
            0 => {}
            1 => self.ports.ui.pill(show.remove(0)),
            _ => self.ports.ui.pill_sequence(show),
        }
    }

    /// 마지막 결과(가장 최근 수정, 없으면 입력한 텍스트)를 지금 앞에 있는 앱에 다시 붙여넣는다. 미리보기 패널이 열려
    /// 있으면 거절하고 알린다(`retry_last` 와 같다).
    fn paste_last(self: &Arc<Self>) -> Option<JoinHandle<Processed>> {
        if self.refused_while_preview("paste_last") {
            return None;
        }
        let this = Arc::clone(self);
        Some(tokio::spawn(async move {
            let store = Arc::clone(&this.ctx.store);
            let last = tokio::task::spawn_blocking(move || {
                history::with_store(&store, history::last_result)
            })
            .await
            .ok()
            .and_then(|r| {
                r.map_err(|e| tracing::warn!(error = %e, "history read failed"))
                    .ok()
            })
            .flatten();
            let Some((id, text)) = last else {
                this.notice(Notice::NoHistory);
                return Processed {
                    id: UtteranceId::new(),
                    status: UtteranceStatus::Failed,
                };
            };
            let output = Arc::clone(&this.ports.output);
            let focus = tokio::task::spawn_blocking(move || output.focused_app())
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default();
            let options = insert_options(None, this.ctx.platform);
            // 녹음이 아니라 취소 단축키가 걸리지 않는다(녹음·처리 중에만 가로챈다). 누른 뒤 기록을 읽는 사이 미리보기
            // 패널이 열렸으면 닫힐 때까지 기다리고, 그 뒤에도 누른 때의 앱이 앞에 있을 때만 붙여넣는다.
            let cancel = CancelToken::new();
            let delivery = match this.input_turn(None, &cancel).await {
                Some((turn, _)) => {
                    this.deliver(text.into_inner(), focus, options, cancel, turn)
                        .await
                }
                None => Delivery::Cancelled,
            };
            let (status, notice) = delivered_status(delivery).await;
            tracing::info!(utterance = %id, status = status.as_str(), "paste_last");
            if let Some(notice) = notice {
                this.notice(notice);
            }
            Processed { id, status }
        }))
    }

    /// 마지막 결과를 편집 창으로 연다. 고를 기록이 없으면 알린다.
    pub fn fix_last(self: &Arc<Self>) -> Option<UtteranceId> {
        let last = history::with_store(&self.ctx.store, history::last_result)
            .map_err(|e| tracing::warn!(error = %e, "history read failed"))
            .ok()
            .flatten();
        match last {
            Some((id, _)) => {
                self.ports.ui.open_editor(id, EditSource::FixLast);
                Some(id)
            }
            None => {
                self.notice(Notice::NoHistory);
                None
            }
        }
    }

    /// 미리보기 패널이 열려 있거나 열리기를 기다리면 `action` 을 하지 않고 알린다(floating-ui.md 「포커스 처리」). 거절했으면
    /// `true`. 녹음 중이면 알림은 보이지 않는다([`Dictation::notice`]).
    fn refused_while_preview(&self, action: &'static str) -> bool {
        {
            let state = self.lock();
            if state.preview.is_none() && !state.panel_waiting() {
                return false;
            }
        }
        tracing::info!(action, "refused while a preview is open");
        self.notice(Notice::PreviewOpen);
        true
    }

    /// 알림 하나를 알약에 보인다. 패널이 열려 있으면 알약이 패널을 덮으므로 패널 안에 보인다. 녹음 중이면 보이지 않는다.
    fn notice(&self, notice: Notice) {
        let mut state = self.lock();
        if let Some(open) = state.live_preview() {
            open.note = Some(PreviewNote::Notice { notice });
            let panel = open.id;
            drop(state);
            self.ports.ui.preview_changed(panel);
            return;
        }
        if state.recording.is_none() {
            self.ports.ui.pill(PillState::Notice {
                notice,
                earlier: false,
            });
        }
        drop(state);
    }

    /// 공개 진입점이 먼저 부른다. 녹음 시작(core 의 `RecordingSession::start`)·처리 작업(`tokio::spawn`)·준비
    /// 운전(`Handle::try_current`)이 부른 스레드의 Tokio 문맥을 쓰기 때문이다. 문맥이 이미 있으면(단축키의 블로킹 스레드,
    /// async 명령) 같은 런타임에 한 번 더 들어갈 뿐이다.
    fn entered(&self) -> tokio::runtime::EnterGuard<'_> {
        self.runtime.enter()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// 패널의 차례([`Dictation::panel_gate`] 를 쓰기로 쥠).
type PanelTurn = tokio::sync::OwnedRwLockWriteGuard<()>;

/// 입력할 차례. 입력을 마칠 때까지 쥔다.
enum Turn {
    Panel(#[expect(dead_code, reason = "held until the input ends")] PanelTurn),
    Input(
        #[expect(dead_code, reason = "held until the input ends")]
        tokio::sync::OwnedRwLockReadGuard<()>,
    ),
}

/// 보통 녹음을 여는 동안 쥔다([`State::starting`]). 시작했든 실패했든 놓으면 미룬 패널을 깨운다.
struct Starting(Arc<Dictation>);

impl Drop for Starting {
    fn drop(&mut self) {
        self.0.lock().starting = false;
        self.0.recording_ended.notify_waiters();
    }
}

/// 미리보기를 닫은 결과.
enum Previewed {
    Insert {
        edited: EditedText,
        /// `⌘⇧Enter`.
        enter: bool,
        started_in: FocusedApp,
        /// 패널이 상한 안에 화면에서 내려가지 않았다(D-63). 키를 보내지 않고 클립보드에만 남긴다.
        hold_keys: bool,
        /// 패널의 차례. 입력을 마칠 때까지 쥔다.
        turn: PanelTurn,
    },
    /// `Esc`, 다 지우고 입력, 앱 종료. 패널을 띄우기 전에 취소됐으면 `edited` 가 없다.
    Cancelled { edited: Option<EditedText> },
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// 원래 앱을 앞으로 가져온 뒤 앞에 왔는지 볼 횟수와 간격(최대 0.5초).
const REACTIVATE_POLLS: u32 = 10;
/// 미리보기 패널을 닫은 뒤 패널이 화면에서 내려가기를 기다리는 상한과 다시 보는 간격(D-63). 넘기면 키를 보내지 않고
/// 클립보드에만 남긴다.
const PANEL_OFF_SCREEN_LIMIT: Duration = Duration::from_millis(500);
const PANEL_OFF_SCREEN_POLL: Duration = Duration::from_millis(5);
const REACTIVATE_POLL: Duration = Duration::from_millis(50);
/// 음성 수정의 녹음이 끝난 뒤 에디터가 잠긴 글을 보내기를 기다리는 상한([`Dictation::wait_for_text`]). 화면은 조합이
/// 끝나지 않으면 그 전에 스스로 끝낸다(`TextEditor` 의 잠금).
const TEXT_LOCK_LIMIT: Duration = Duration::from_secs(1);
/// 조합이 처리되기를 화면이 기다리는 상한([`Dictation::preview_chord`]). 앞선 명령이 마이크를 여는 시간이 든다.
const CHORD_LIMIT: Duration = Duration::from_secs(3);

/// 처리 작업이 `settle` 에 닿지 못하고 끝나면(패닉) 그 발화를 정리한다. 안 그러면 처리 중으로 남아 `retry_last` 가
/// 앱을 다시 켤 때까지 무시되고 단축키가 바쁨으로 남는다. 알림은 띄우지 않는다(무엇이 잘못됐는지 모른다).
struct SettleIfUnfinished {
    dictation: Arc<Dictation>,
    id: Option<UtteranceId>,
}

impl SettleIfUnfinished {
    /// 처리가 끝까지 갔다(`process` 가 이미 `settle` 했다).
    fn finished(mut self) {
        self.id = None;
    }
}

impl Drop for SettleIfUnfinished {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            tracing::warn!(utterance = %id, "dictation processing ended without settling");
            self.dictation.settle(id, None);
        }
    }
}

/// 녹음 중에 끝난 발화의 알림을 맡는다. 뒤 발화가 클립보드에 남았으면 앞 발화의 「클립보드에만」 알림은 틀린 말이 되어
/// 뺀다. 녹음 하나 동안 여러 처리가 끝나도 알약이 너무 오래 알림을 이어 보이지 않게 최근 [`CARRIED_MAX`] 개만 둔다.
fn carry(carried: &mut Vec<Notice>, notice: Notice) {
    if is_clipboard(&notice) {
        carried.retain(|n| !is_clipboard(n));
    }
    carried.push(notice);
    if carried.len() > CARRIED_MAX {
        carried.drain(..carried.len() - CARRIED_MAX);
    }
}

const CARRIED_MAX: usize = 2;

fn is_clipboard(notice: &Notice) -> bool {
    matches!(notice, Notice::ClipboardOnly { .. })
}

/// 단계별 내용을 내용 디버그 로그에 남긴다. 꺼져 있으면 `ContentLog` 가 버린다.
fn record_content(content: &ContentLog, trace: &Trace, status: UtteranceStatus) {
    let id = trace.id();
    content.record(id, "stt", &trace.session.transcript.text);
    if let Some(replaced) = &trace.replaced {
        content.record(id, "replaced", &replaced.text);
    }
    // 출력 검사 전 LLM 응답 원문(cleanup-prompt.md 「출력 검사」: `llm_raw_output` 과 내용 디버그 모드 로그에만).
    if let Some(raw) = trace.llm.as_ref().and_then(|l| l.raw_output.as_ref()) {
        content.record(id, "llm_raw", raw);
    }
    let keeps_text = matches!(
        status,
        UtteranceStatus::Inserted
            | UtteranceStatus::InsertUnconfirmed
            | UtteranceStatus::ClipboardOnly
    );
    if keeps_text && let Outcome::Insert(text) = trace.outcome_ignoring_cancel() {
        content.record(id, "final", text);
    }
}

/// 입력 결과를 기록 `status` 와 알림으로. 붙여넣었으면 영수증을 기다린다(최대 약 10초, 블로킹 스레드에서).
/// 트레이스 `fallback_<분류>` → 알림의 까닭. `Cancelled` 는 폴백하지 않으므로 오지 않는다.
fn relay_fallback_reason(kind: ErrorKind) -> RelayFallbackReason {
    match kind {
        ErrorKind::Timeout => RelayFallbackReason::Timeout,
        ErrorKind::Auth => RelayFallbackReason::Auth,
        ErrorKind::InvalidOutput => RelayFallbackReason::InvalidOutput,
        ErrorKind::Unavailable | ErrorKind::Cancelled => RelayFallbackReason::Unavailable,
    }
}

/// 릴레이가 실패해 이 기기에서 처리한 발화의 알림(D-74 「폴백」). 들어갔고 다른 알림이 없으면 「이 기기에서 처리했어요」,
/// 받아쓰지 못했으면 그 실패를 릴레이 사유와 함께 알린다. 다른 알림(클립보드에만·입력 실패·무음)은 그대로 둔다 — 글이 어디에
/// 있는지가 먼저다. 맥락을 빼서 넘어간 것(`fallback_context_removed`)은 사람이 한 일이라 `reason` 이 없다.
fn relay_fallback_notice(
    notice: Option<Notice>,
    status: UtteranceStatus,
    reason: Option<RelayFallbackReason>,
) -> Option<Notice> {
    let Some(reason) = reason else {
        return notice;
    };
    match notice {
        None if matches!(
            status,
            UtteranceStatus::Inserted | UtteranceStatus::InsertUnconfirmed
        ) =>
        {
            Some(Notice::RelayFallback {
                reason,
                inserted: true,
            })
        }
        Some(Notice::TranscriptionFailed) => Some(Notice::RelayFallback {
            reason,
            inserted: false,
        }),
        other => other,
    }
}

async fn delivered_status(delivery: Delivery) -> (UtteranceStatus, Option<Notice>) {
    match delivery {
        Delivery::Pasted(pending) => {
            let receipt = tokio::task::spawn_blocking(move || pending.wait())
                .await
                .unwrap_or(ReceiptStatus::NotReceived);
            let status = match receipt {
                // `fixed_delay` 는 영수증을 보지 않는다. 붙여넣기 키를 보낸 것을 입력으로 친다.
                ReceiptStatus::Received | ReceiptStatus::NotTracked => UtteranceStatus::Inserted,
                ReceiptStatus::NotReceived => UtteranceStatus::InsertUnconfirmed,
            };
            (status, None)
        }
        Delivery::ClipboardOnly(reason) => (
            UtteranceStatus::ClipboardOnly,
            Some(Notice::ClipboardOnly {
                reason: clipboard_reason(&reason),
            }),
        ),
        Delivery::Lost(detail) => {
            tracing::warn!(%detail, "text was neither pasted nor left on the clipboard");
            (UtteranceStatus::Failed, Some(Notice::InsertFailed))
        }
        Delivery::Cancelled => (UtteranceStatus::Cancelled, None),
    }
}

/// 프로필 `output` 의 붙여넣기 설정. 프로필이 없으면 기본값(바로 입력, Enter 안 누름, 포커스가 바뀌면 클립보드).
/// 미리보기에서 넣을 때 선택을 어떻게 접나(「맥락 방식의 입력 위치」, D-62). `same_target` 은 넣을 곳이 녹음을 시작한
/// 창과 같은가. 다른 앱·창에 넣으면 그곳의 선택은 맥락이 아니라 접지 않는다.
///
/// - 접근성으로 편집 가능한 칸이라고 읽었으면 접근성으로(실패하면 화살표) 접는다.
/// - 복사 키로 읽었으면 접근성은 그 선택을 모르므로 오른쪽 화살표 하나로 접는다. 접지 않으면 미리보기에서 바로 `Enter`
///   를 눌렀을 때 붙여넣기가 선택을 바꾼다(규칙 8). 대가: 편집할 수 없는 곳에 포커스가 남아 있으면 화살표는 그리로 간다.
/// - 접근성으로 편집할 수 없는 곳이라고 읽었으면 접지 않는다 — 화살표가 사용자가 클릭한 칸의 커서를 밀거나 대화 기록으로
///   간다.
fn keep_in_preview(context: Option<&SelectionContext>, same_target: bool) -> KeepSelection {
    match context {
        Some(c) if same_target && c.editable == Some(true) => KeepSelection::Collapse,
        Some(c) if same_target && c.source == SelectionSource::CopyFallback => {
            KeepSelection::ArrowKey
        }
        _ => KeepSelection::Off,
    }
}

fn insert_options(output: Option<&ProfileOutput>, platform: Platform) -> InsertOptions {
    let default = ProfileOutput::default();
    let output = output.unwrap_or(&default);
    let paste = PasteOptions::from_output(output, platform).unwrap_or_else(|error| {
        // 설정 검증이 막지 못한 붙여넣기 키. OS 기본 키로 붙여넣는다.
        tracing::warn!(%error, "paste_keys not usable; using the OS paste keys");
        PasteOptions {
            press_enter: output.press_enter,
            restore: output.restore,
            ..PasteOptions::default()
        }
    });
    InsertOptions {
        paste,
        on_focus_change: output.on_focus_change,
        hold_keys: false,
    }
}

/// 녹음 알약의 「선택 텍스트 N자 포함」(명령 방식이면 「다시 쓸 선택 N자」). 선택이 없으면 `None`.
fn pill_selection(slot: &SelectionSlot, command: bool, relay: bool) -> Option<PillSelection> {
    slot.context().map(|c| PillSelection {
        chars: u32::try_from(c.chars()).unwrap_or(u32::MAX),
        shared_with: slot.shared_with(),
        command,
        relay,
    })
}

/// `assembly` 로 등록하는 녹음 중 단축키.
fn pill_keys(assembly: &Assembly) -> PillKeys {
    let hotkeys = assembly.config().hotkeys();
    let keys = |action: HotkeyAction| {
        hotkeys
            .iter()
            .find(|hotkey| hotkey.action == action)
            .map(|hotkey| hotkey.keys.clone())
    };
    PillKeys {
        preview: keys(HotkeyAction::Preview),
        finish: keys(HotkeyAction::Finish),
    }
}

fn pill_profile(profile: &Profile, source: ProfileSource) -> PillProfile {
    PillProfile {
        id: profile.id.clone(),
        name: profile.display_name().to_owned(),
        name_is_default: crate::default_profile_name::is_default_name(
            &profile.id,
            profile.name.as_deref(),
        ),
        color: profile.display.color.clone(),
        icon: profile.display.icon.clone(),
        source: match source {
            ProfileSource::Hotkey => ProfilePick::Hotkey,
            ProfileSource::AppMatch => ProfilePick::AppMatch,
            ProfileSource::Default => ProfilePick::Default,
        },
    }
}

fn clipboard_reason(reason: &ClipboardOnlyReason) -> ClipboardReason {
    match reason {
        ClipboardOnlyReason::FocusChanged => ClipboardReason::FocusChanged,
        ClipboardOnlyReason::FocusUnknown(_) => ClipboardReason::FocusUnknown,
        ClipboardOnlyReason::AccessibilityDenied => ClipboardReason::AccessibilityDenied,
        ClipboardOnlyReason::InputBlocked => ClipboardReason::InputBlocked,
        // D-63: 키를 붙잡은 것도 사용자에게는 붙여넣지 못한 것이다. 로그는 따로 남긴다(`panel_off_screen`).
        ClipboardOnlyReason::PasteFailed(_) | ClipboardOnlyReason::KeysHeld => {
            ClipboardReason::PasteFailed
        }
    }
}

#[cfg(test)]
mod tests;
