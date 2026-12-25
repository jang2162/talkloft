//! 가짜 단축키 이벤트·STT·붙여넣기로 받아쓰기 흐름 전체를 돌린다. 마이크·키보드·클립보드는 건드리지 않는다.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use talkloft_config::config_file::MediaDuringRecording;
use talkloft_config::profiles::FocusChange;
use talkloft_config::{
    FileKind, HotkeyAction, HotkeyMode, HotkeyOrigin, KeyPath, Platform, RegisteredHotkey,
};
use talkloft_core::{
    AudioChunk, AudioError, AudioSource, CancelToken, ChainEntry, ProviderError, Sensitive,
    SttCapabilities, SttChain, SttProvider, SttRequest, SttResult, TraceRecorder, async_trait,
};
use talkloft_platform::hotkey::{HeldHotkey, HotkeyRouter, KeyEdge, KeyRegistrar};
use talkloft_platform::insert::{InsertPlan, plan_with_options};
use talkloft_platform::{
    ClipboardOnlyReason, CommandKind, FocusError, FocusedApp, HotkeyCommand, InsertOptions,
    KeepSelection, ReceiptStatus, WindowTitle,
};
use talkloft_runtime::Assembly;
use talkloft_runtime::Secrets;
use talkloft_runtime::secrets::MemorySecretStore;
use talkloft_store::{PromptVersionSource, Store, UtteranceStatus};
use tokio::sync::Notify;

use super::*;
use crate::events::{
    EditSource, NotReadyReason, Notice, PillKeys, PillLlm, PillOutput, PillSelection, PillStage,
    PillState, PillTranscriptChanged, ProfilePick, RecordStyle,
};
use crate::history;
use crate::media::RecordingMedia;
use crate::media::tests::{FakeOs, media as fake_media, settle as settle_media};

// --- 가짜 마이크 ---------------------------------------------------------------------------

/// 조각을 차례로 내고, `stop` 뒤에는 `None` 으로 끝난다. `stop` 전에 조각이 떨어지면 기다린다.
struct FakeSource {
    chunks: Mutex<VecDeque<AudioChunk>>,
    stopped: AtomicBool,
    wake: Notify,
    device: Option<String>,
    /// `stop_and_take` 가 돌려줄 녹음 전체.
    pcm: Arc<[f32]>,
    /// 조각을 다 낸 뒤 키를 떼기 전에 입력이 끊긴다(장치를 뽑은 것처럼).
    cut: AtomicBool,
}

impl FakeSource {
    fn with(n: usize, device: Option<String>, pcm: Arc<[f32]>) -> Arc<Self> {
        let chunks = (0..n as u64)
            .map(|i| AudioChunk {
                pcm: Arc::from(vec![0.0_f32; 1600]),
                start_ms: i * 100,
                end_ms: i * 100 + 100,
                weak: None,
            })
            .collect();
        Arc::new(Self {
            chunks: Mutex::new(chunks),
            stopped: AtomicBool::new(false),
            wake: Notify::new(),
            device,
            pcm,
            cut: AtomicBool::new(false),
        })
    }
}

/// 녹음마다 다른 값으로 채운 녹음 전체. 다시 처리할 때 어느 녹음이 넘어갔는지 값으로 가린다.
fn recorded_pcm(value: f32) -> Arc<[f32]> {
    Arc::from(vec![value; 3200])
}

#[async_trait]
impl AudioSource for FakeSource {
    fn input_device(&self) -> Option<String> {
        self.device.clone()
    }

    async fn next_chunk(&self) -> Result<Option<AudioChunk>, AudioError> {
        loop {
            if let Some(chunk) = self.chunks.lock().unwrap().pop_front() {
                return Ok(Some(chunk));
            }
            // 키를 먼저 떼도 끊긴 것으로 끝난다. 그래야 시험이 키를 떼는 시각에 따라 갈리지 않는다.
            if self.cut.load(Ordering::SeqCst) {
                return Err(AudioError::Stream("device unplugged".into()));
            }
            if self.stopped.load(Ordering::SeqCst) {
                return Ok(None);
            }
            let notified = self.wake.notified();
            if self.stopped.load(Ordering::SeqCst) {
                return Ok(None);
            }
            notified.await;
        }
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.wake.notify_waiters();
    }
}

/// audio `RecordingSource` 처럼 이미 멈춘 녹음에서는 녹음 전체를 받지 못한다.
impl Recording for FakeSource {
    fn stop_and_take(&self) -> Option<Arc<[f32]>> {
        let was_stopped = self.stopped.swap(true, Ordering::SeqCst);
        self.wake.notify_waiters();
        (!was_stopped).then(|| Arc::clone(&self.pcm))
    }
}

/// `replay` 가 받은 것.
#[derive(Debug, Clone, PartialEq)]
struct Replayed {
    pcm: Vec<f32>,
    input_device: Option<String>,
    pause_ms: u32,
}

#[derive(Default)]
struct FakeRecorder {
    sources: Mutex<Vec<Arc<FakeSource>>>,
    fail: AtomicBool,
    /// 새 녹음은 조각 둘을 낸 뒤 끊긴다.
    cut: AtomicBool,
    /// 마이크를 여는 동안 한 번 돈다(부른 스레드를 막는다).
    while_opening: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    replays: Mutex<Vec<Replayed>>,
    fail_replay: AtomicBool,
    /// 녹음 중 미디어 처리(D-89). 있으면 실제 녹음기처럼 [`crate::media::record`] 로 연다.
    media: Mutex<Option<(Arc<RecordingMedia>, MediaDuringRecording)>>,
}

impl Recorder for FakeRecorder {
    fn start(&self, _levels: LevelCallback) -> Result<Arc<dyn Recording>, NotStarted> {
        match &*self.media.lock().unwrap() {
            Some((media, mode)) => crate::media::record(media, *mode, || self.open()),
            None => self.open(),
        }
    }

    fn replay(
        &self,
        pcm: &[f32],
        input_device: Option<String>,
        vad: &VadConfig,
    ) -> Result<Arc<dyn AudioSource>, NotStarted> {
        if self.fail_replay.load(Ordering::SeqCst) {
            return Err(NotStarted {
                reason: NotReadyReason::VadFailed,
                detail: "vad model missing".into(),
            });
        }
        self.replays.lock().unwrap().push(Replayed {
            pcm: pcm.to_vec(),
            input_device: input_device.clone(),
            pause_ms: vad.pause_ms,
        });
        // 다시 자른 조각은 모두 이미 있다. 녹음이 아니라 멈출 것도 없다.
        let source = FakeSource::with(2, input_device, Arc::from(pcm));
        source.stop();
        Ok(source)
    }
}

impl FakeRecorder {
    fn open(&self) -> Result<Arc<dyn Recording>, NotStarted> {
        if let Some(opening) = self.while_opening.lock().unwrap().take() {
            opening();
        }
        if self.fail.load(Ordering::SeqCst) {
            return Err(NotStarted {
                reason: NotReadyReason::NoMicrophone,
                detail: "no input device found".into(),
            });
        }
        let n = self.sources.lock().unwrap().len();
        let source = FakeSource::with(2, Some("Fake Mic".into()), recorded_pcm(n as f32 + 0.25));
        source
            .cut
            .store(self.cut.load(Ordering::SeqCst), Ordering::SeqCst);
        self.sources.lock().unwrap().push(Arc::clone(&source));
        Ok(source)
    }

    fn last(&self) -> Arc<FakeSource> {
        Arc::clone(self.sources.lock().unwrap().last().expect("a recording"))
    }
}

// --- 가짜 STT -----------------------------------------------------------------------------

/// 조각마다 `words` 를 차례로 돌려준다. `delay` 만큼 걸린다.
struct FakeStt {
    words: Mutex<VecDeque<String>>,
    delay: Duration,
    /// 이 번째(0부터) 조각에서 실패한다.
    fail_at: Option<usize>,
    /// 끝나지 않는다(멈춘 엔진). 취소 신호도 보지 않는다.
    hang: bool,
    calls: AtomicUsize,
}

#[async_trait]
impl SttProvider for FakeStt {
    fn id(&self) -> &str {
        "local"
    }

    fn capabilities(&self) -> SttCapabilities {
        SttCapabilities::default()
    }

    async fn transcribe(
        &self,
        _req: SttRequest,
        cancel: CancelToken,
    ) -> Result<SttResult, ProviderError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if self.hang {
            std::future::pending::<()>().await;
        }
        tokio::select! {
            _ = cancel.cancelled() => return Err(ProviderError::Cancelled),
            _ = tokio::time::sleep(self.delay) => {}
        }
        if self.fail_at == Some(call) {
            return Err(ProviderError::unavailable("gpu and cpu failed"));
        }
        let text = self.words.lock().unwrap().pop_front().unwrap_or_default();
        Ok(SttResult {
            text: Sensitive::new(text),
            language: Some("ko".into()),
            elapsed: self.delay,
            model: "fake-model".into(),
            revision: None,
            quant: None,
            sha256_prefix: None,
            device: None,
            vocabulary_echo_removed: false,
        })
    }
}

struct FakeSttSource {
    /// 체인을 줄 때마다 이 단어들로 새 STT 를 만든다. 시험 중에 바꾸면 다음 체인부터 쓴다.
    words: Mutex<Vec<&'static str>>,
    delay: Duration,
    /// 있으면 다음부터 시작하는 녹음의 전사가 `delay` 대신 이만큼 걸린다.
    later_delay: Mutex<Option<Duration>>,
    ready: AtomicBool,
    asked: Mutex<Vec<String>>,
    /// 다음 체인부터 이 번째 조각에서 실패한다.
    fail_at: Mutex<Option<usize>>,
    hang: bool,
}

impl FakeSttSource {
    fn new(words: &[&'static str]) -> Self {
        Self {
            words: Mutex::new(words.to_vec()),
            delay: Duration::from_millis(5),
            later_delay: Mutex::new(None),
            ready: AtomicBool::new(true),
            asked: Mutex::new(Vec::new()),
            fail_at: Mutex::new(None),
            hang: false,
        }
    }
}

impl SttSource for FakeSttSource {
    fn chain(&self, provider: &str) -> Result<Arc<SttChain>, NotStarted> {
        self.asked.lock().unwrap().push(provider.to_owned());
        if !self.ready.load(Ordering::SeqCst) {
            return Err(NotStarted {
                reason: NotReadyReason::ModelMissing {
                    model: "whisper-small".into(),
                },
                detail: "model whisper-small not downloaded".into(),
            });
        }
        let stt = Arc::new(FakeStt {
            words: Mutex::new(
                self.words
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|w| (*w).to_owned())
                    .collect(),
            ),
            delay: self.later_delay.lock().unwrap().unwrap_or(self.delay),
            fail_at: *self.fail_at.lock().unwrap(),
            hang: self.hang,
            calls: AtomicUsize::new(0),
        });
        // 흐름이 설정의 시간 제한으로 바꿔 끼우는지 보려고 여기서는 시간 제한을 두지 않는다.
        Ok(Arc::new(SttChain::new(vec![ChainEntry::new(
            stt as Arc<dyn SttProvider>,
            None,
        )])))
    }
}

// --- 가짜 LLM -----------------------------------------------------------------------------

/// 한 번의 호출: `delay` 만큼 걸려 응답 텍스트나 오류를 낸다. 기다리는 동안 취소되면 `Cancelled`.
#[derive(Clone)]
struct LlmStep {
    delay: Duration,
    result: Result<&'static str, ProviderError>,
}

fn llm_ok(text: &'static str) -> LlmStep {
    LlmStep {
        delay: Duration::from_millis(5),
        result: Ok(text),
    }
}

fn llm_err(error: ProviderError) -> LlmStep {
    LlmStep {
        delay: Duration::from_millis(5),
        result: Err(error),
    }
}

/// 각본을 차례로 쓰고 마지막 각본은 되풀이한다. core 의 `fakes::FakeLlm` 은 core 시험 전용이라 앱 시험은 따로 둔다.
struct FakeLlm {
    id: String,
    steps: Mutex<VecDeque<LlmStep>>,
    /// `false` 면 키가 없는 제공자처럼 요청을 만들지 않는다(`request_params` 가 `None`).
    sends_request: bool,
    calls: AtomicUsize,
    /// 받은 마지막 user 메시지.
    last_user: Mutex<Option<String>>,
    /// 받은 마지막 취소 토큰. 체인이 칸을 끝내면 이 토큰을 켠다.
    token: Mutex<Option<CancelToken>>,
    /// 요청 내용이 기기 밖으로 나가는 제공자(API)인 척한다.
    leaves_device: AtomicBool,
}

impl FakeLlm {
    fn new(id: &str, steps: Vec<LlmStep>) -> Arc<Self> {
        Self::build(id, steps, true)
    }

    /// 키가 없는 제공자: 요청을 보내지 않고 바로 `Auth`(providers.md 오류 분류 표 「키 없음」).
    fn keyless(id: &str) -> Arc<Self> {
        Self::build(
            id,
            vec![LlmStep {
                delay: Duration::ZERO,
                result: Err(ProviderError::auth("no api key")),
            }],
            false,
        )
    }

    fn build(id: &str, steps: Vec<LlmStep>, sends_request: bool) -> Arc<Self> {
        assert!(!steps.is_empty());
        Arc::new(Self {
            id: id.to_owned(),
            steps: Mutex::new(steps.into()),
            sends_request,
            calls: AtomicUsize::new(0),
            last_user: Mutex::new(None),
            token: Mutex::new(None),
            leaves_device: AtomicBool::new(false),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl LlmProvider for FakeLlm {
    fn id(&self) -> &str {
        &self.id
    }

    fn capabilities(&self) -> LlmCapabilities {
        LlmCapabilities {
            text_leaves_device: self.leaves_device.load(Ordering::SeqCst),
        }
    }

    fn request_params(&self, req: &LlmRequest) -> Option<serde_json::Value> {
        self.sends_request
            .then(|| serde_json::json!({ "max_tokens": req.max_output_tokens }))
    }

    async fn complete(
        &self,
        req: LlmRequest,
        cancel: CancelToken,
    ) -> Result<LlmResult, ProviderError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        *self.last_user.lock().unwrap() = req.messages.last().map(|m| m.content.expose().clone());
        *self.token.lock().unwrap() = Some(cancel.clone());
        let step = {
            let mut steps = self.steps.lock().unwrap();
            if steps.len() > 1 {
                steps.pop_front().unwrap()
            } else {
                steps.front().cloned().unwrap()
            }
        };
        tokio::select! {
            _ = cancel.cancelled() => return Err(ProviderError::Cancelled),
            _ = tokio::time::sleep(step.delay) => {}
        }
        Ok(LlmResult {
            text: Sensitive::new(step.result?.to_owned()),
            model: format!("{}-model", self.id),
            input_tokens: Some(10),
            output_tokens: Some(5),
            elapsed: step.delay,
        })
    }
}

/// 설정의 체인(칸·시간 제한·예산)을 그대로 만들고 제공자만 가짜로 바꾼다. 가짜를 정하지 않은 칸은 키 없는 제공자다 —
/// 시험이 실제 서버(기본 설정의 `localhost:11434`)에 닿지 않게 한다. `real` 이면 설정의 실제 제공자를 쓴다.
#[derive(Default)]
struct FakeLlmSource {
    providers: Mutex<HashMap<String, Arc<FakeLlm>>>,
    real: AtomicBool,
    /// 체인을 만들 때마다 받은 프로필 ID.
    asked: Mutex<Vec<Option<String>>>,
    /// 준비 운전(D-54)을 부를 때마다 받은 프로필 ID. 실제 준비 운전은 하지 않는다.
    warmed: Mutex<Vec<Option<String>>>,
    /// 제공자 ID → 돌고 있는 것으로 보일 준비 운전(D-60). 시험이 끝남(`done`)과 끊김(`abort`)을 쥔다.
    warm_ups: Mutex<HashMap<String, WarmUpRunning>>,
    /// 명령 방식(D-20)의 체인을 만들 때마다 받은 프로필 ID.
    asked_command: Mutex<Vec<Option<String>>>,
    /// 패널의 글을 지시로 고치는(D-92) 체인을 만들 때마다 받은 프로필 ID.
    asked_edit: Mutex<Vec<Option<String>>>,
    /// 명령 방식의 준비 운전을 부를 때마다 받은 프로필 ID.
    warmed_command: Mutex<Vec<Option<String>>>,
    /// 있으면 받아쓰기마다 이 가짜 릴레이로 통합 처리한다(D-74). 없으면 설정대로(시험 설정에는 릴레이가 없어 단계별).
    relay: Mutex<Option<Arc<FakeRelay>>>,
    /// 켜면 통합 처리 고르기가 릴레이를 만들지 못한다(흐름은 `warn` 뒤 단계별로 연다).
    relay_fails: AtomicBool,
}

impl FakeLlmSource {
    fn set(&self, llm: Arc<FakeLlm>) {
        self.providers.lock().unwrap().insert(llm.id.clone(), llm);
    }
}

impl LlmSource for FakeLlmSource {
    fn warming(&self, _assembly: &Assembly, provider: &str) -> Option<WarmUpRunning> {
        self.warm_ups.lock().unwrap().get(provider).cloned()
    }

    fn warm(&self, _assembly: &Assembly, profile: Option<&talkloft_config::Profile>) {
        self.warmed
            .lock()
            .unwrap()
            .push(profile.map(|p| p.id.clone()));
    }

    fn chain(
        &self,
        assembly: &Assembly,
        profile: Option<&talkloft_config::Profile>,
    ) -> Result<LlmChain, AssemblyError> {
        self.asked
            .lock()
            .unwrap()
            .push(profile.map(|p| p.id.clone()));
        self.faked(assembly.profile_llm_chain(profile)?)
    }

    fn command_chain(
        &self,
        assembly: &Assembly,
        profile: Option<&talkloft_config::Profile>,
    ) -> Result<LlmChain, AssemblyError> {
        self.asked_command
            .lock()
            .unwrap()
            .push(profile.map(|p| p.id.clone()));
        self.faked(assembly.profile_command_chain(profile)?)
    }

    fn edit_chain(
        &self,
        assembly: &Assembly,
        profile: Option<&talkloft_config::Profile>,
    ) -> Result<LlmChain, AssemblyError> {
        self.asked_edit
            .lock()
            .unwrap()
            .push(profile.map(|p| p.id.clone()));
        self.faked(assembly.profile_edit_chain(profile)?)
    }

    fn warm_command(&self, _assembly: &Assembly, profile: Option<&talkloft_config::Profile>) {
        self.warmed_command
            .lock()
            .unwrap()
            .push(profile.map(|p| p.id.clone()));
    }

    fn integrated(
        &self,
        assembly: &Assembly,
        profile: Option<&talkloft_config::Profile>,
        meta: UtteranceMeta,
    ) -> Result<Option<IntegratedStart>, RelayError> {
        if self.relay_fails.load(Ordering::SeqCst) {
            return Err(RelayError::UnknownRelay("home".to_owned()));
        }
        let Some(relay) = self.relay.lock().unwrap().clone() else {
            return assembly.integrated_pipeline(profile, None, meta);
        };
        let bundle = host_relay::bundle(assembly.config(), profile, None);
        Ok(Some(IntegratedStart {
            pipeline: IntegratedPipeline {
                provider: Arc::new(FakeRelayProvider(relay)),
                start: PipelineStart {
                    bundle: host_relay::pipeline_bundle(&bundle),
                    profile_id: profile.map(|p| p.id.clone()),
                    app_id: meta.app_id,
                    language: None,
                    started_at_ms: meta.started_at_ms,
                },
                timeouts: talkloft_core::PipelineTimeouts {
                    request: Duration::from_secs(2),
                    finish: Duration::from_secs(3),
                },
            },
            bundle,
        }))
    }
}

impl FakeLlmSource {
    /// 설정이 만든 체인의 칸·시간 제한·예산을 그대로 두고 제공자만 가짜로 바꾼다.
    fn faked(&self, chain: LlmChain) -> Result<LlmChain, AssemblyError> {
        if self.real.load(Ordering::SeqCst) {
            return Ok(chain);
        }
        let providers = self.providers.lock().unwrap();
        let entries = chain
            .entries()
            .iter()
            .map(|entry| {
                let id = entry.provider.id();
                let fake = providers
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| FakeLlm::keyless(id));
                ChainEntry::new(fake as Arc<dyn LlmProvider>, entry.timeout)
            })
            .collect();
        Ok(LlmChain::new(entries, chain.budget()))
    }
}

// --- 가짜 포커스·붙여넣기 ------------------------------------------------------------------

/// 붙여넣을지는 platform 의 판단(`plan_with_options`)을 그대로 쓴다. 실제 클립보드·키 입력만 기록으로 바꾼다.
struct FakeOutput {
    /// `focused_app` 이 차례로 돌려줄 값. 마지막 값은 계속 쓴다.
    focus: Mutex<VecDeque<Result<FocusedApp, FocusError>>>,
    receipt: Mutex<ReceiptStatus>,
    pasted: Mutex<Vec<(String, InsertOptions)>>,
    clipboard: Mutex<Vec<String>>,
    /// 입력을 시작한 뒤(실제로는 앞 붙여넣기 거래를 기다리는 동안) 한 번 돈다.
    while_waiting: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// 다음 붙여넣기가 `receipt` 대신 돌려줄 영수증(한 번).
    next_receipt: Mutex<Option<Box<dyn PendingReceipt>>>,
    /// 포커스 앱을 읽는 동안 한 번 돈다.
    while_focusing: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// `activate` 로 앞으로 가져온 앱. 가져오면 그 앱이 앞에 있는 것으로 바꾼다.
    activated: Mutex<Vec<FocusedApp>>,
    /// 녹음을 시작할 때 접근성 API 로 읽힐 선택 텍스트(D-20).
    selection: Mutex<SelectionRead>,
    /// `read_selection` 을 부른 수.
    selection_reads: AtomicUsize,
    /// 복사 키 대체가 돌려줄 텍스트와 걸릴 시간.
    copied: Mutex<Option<&'static str>>,
    copy_delay: Mutex<Duration>,
    copies: AtomicUsize,
    /// 입력 흐름의 차례(D-63). 패널 쪽(`FakeUi`)과 나눠 쓴다: `hide`·`on_screen`·`off_screen`(패널), `activate`·`insert`
    /// (여기).
    order: Arc<Mutex<Vec<&'static str>>>,
}

impl FakeOutput {
    fn new(focus: Vec<FocusedApp>) -> Self {
        Self {
            focus: Mutex::new(focus.into_iter().map(Ok).collect()),
            receipt: Mutex::new(ReceiptStatus::Received),
            pasted: Mutex::new(Vec::new()),
            clipboard: Mutex::new(Vec::new()),
            while_waiting: Mutex::new(None),
            next_receipt: Mutex::new(None),
            while_focusing: Mutex::new(None),
            activated: Mutex::new(Vec::new()),
            selection: Mutex::new(SelectionRead::Nothing),
            selection_reads: AtomicUsize::new(0),
            copied: Mutex::new(None),
            copy_delay: Mutex::new(Duration::ZERO),
            copies: AtomicUsize::new(0),
            order: Arc::default(),
        }
    }

    /// 접근성 API 로 `text` 가 읽힌다. `editable` 은 선택이 있던 칸이 편집 가능한지.
    fn selecting(self, text: &str, editable: bool) -> Self {
        *self.selection.lock().unwrap() = SelectionRead::Read {
            text: text.to_owned(),
            editable: Some(editable),
        };
        self
    }

    /// 접근성으로는 못 읽고 복사 키로 `text` 가 `delay` 뒤에 읽힌다.
    fn copying(self, text: &'static str, delay: Duration) -> Self {
        *self.selection.lock().unwrap() = SelectionRead::Unsupported;
        *self.copied.lock().unwrap() = Some(text);
        *self.copy_delay.lock().unwrap() = delay;
        self
    }

    fn pasted_options(&self) -> Vec<InsertOptions> {
        self.pasted
            .lock()
            .unwrap()
            .iter()
            .map(|(_, o)| *o)
            .collect()
    }

    fn pasted_texts(&self) -> Vec<String> {
        self.pasted
            .lock()
            .unwrap()
            .iter()
            .map(|(t, _)| t.clone())
            .collect()
    }
}

struct FixedReceipt(ReceiptStatus);

impl PendingReceipt for FixedReceipt {
    fn wait(self: Box<Self>) -> ReceiptStatus {
        self.0
    }
}

impl Output for FakeOutput {
    fn focused_app(&self) -> Result<FocusedApp, FocusError> {
        let focusing = self.while_focusing.lock().unwrap().take();
        if let Some(focusing) = focusing {
            focusing();
        }
        let mut focus = self.focus.lock().unwrap();
        if focus.len() > 1 {
            focus.pop_front().unwrap()
        } else {
            focus
                .front()
                .cloned()
                .unwrap_or(Err(FocusError::NoForegroundApp))
        }
    }

    /// platform `TextInserter` 처럼 기다린 뒤 클립보드를 건드리기 전에 취소를 다시 본다.
    fn insert(
        &self,
        text: &str,
        started_in: &FocusedApp,
        options: &InsertOptions,
        cancel: CancelToken,
    ) -> Delivery {
        if let Some(waiting) = self.while_waiting.lock().unwrap().take() {
            waiting();
        }
        if cancel.is_cancelled() {
            return Delivery::Cancelled;
        }
        self.order.lock().unwrap().push("insert");
        let now = self.focused_app();
        match plan_with_options(options, started_in, now.as_ref(), true) {
            InsertPlan::Paste => {
                self.pasted
                    .lock()
                    .unwrap()
                    .push((text.to_owned(), *options));
                let next = self.next_receipt.lock().unwrap().take();
                Delivery::Pasted(
                    next.unwrap_or_else(|| Box::new(FixedReceipt(*self.receipt.lock().unwrap()))),
                )
            }
            InsertPlan::ClipboardOnly(reason) => {
                self.clipboard.lock().unwrap().push(text.to_owned());
                Delivery::ClipboardOnly(reason)
            }
        }
    }

    fn activate(&self, target: &FocusedApp) -> bool {
        self.order.lock().unwrap().push("activate");
        self.activated.lock().unwrap().push(target.clone());
        *self.focus.lock().unwrap() = VecDeque::from([Ok(target.clone())]);
        true
    }

    fn copy_to_clipboard(&self, text: &str) -> Result<(), String> {
        self.clipboard.lock().unwrap().push(text.to_owned());
        Ok(())
    }

    fn read_selection(&self) -> SelectionRead {
        self.selection_reads.fetch_add(1, Ordering::SeqCst);
        self.selection.lock().unwrap().clone()
    }

    fn copy_selection(&self) -> Option<Sensitive<String>> {
        self.copies.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(*self.copy_delay.lock().unwrap());
        self.copied.lock().unwrap().map(Sensitive::from)
    }
}

#[derive(Default)]
struct FakeHotkeys {
    busy: Mutex<Vec<HotkeyBusy>>,
    ended: AtomicUsize,
    /// 다음 [`HotkeyControl::chord`] 의 답.
    chord: Mutex<Option<std::time::Instant>>,
}

impl HotkeyControl for FakeHotkeys {
    fn set_busy(&self, busy: HotkeyBusy) {
        self.busy.lock().unwrap().push(busy);
    }

    fn recording_ended(&self) {
        self.ended.fetch_add(1, Ordering::SeqCst);
    }

    fn chord(&self, _held: Vec<HeldHotkey>) -> Option<std::time::Instant> {
        self.chord.lock().unwrap().take()
    }
}

#[derive(Default)]
struct FakeUi {
    /// 켜면 다음 `finished` 가 패닉한다(처리 작업이 `settle` 앞에서 패닉하는 경우).
    panic_on_finished: AtomicBool,
    pills: Mutex<Vec<PillState>>,
    finished: Mutex<Vec<DictationFinished>>,
    editors: Mutex<Vec<(UtteranceId, EditSource)>>,
    transcripts: Mutex<Vec<PillTranscriptChanged>>,
    sequences: Mutex<Vec<Vec<PillState>>>,
    /// 미리보기 패널을 띄우고(`Some`) 닫은(`None`) 차례.
    previews: Mutex<Vec<Option<UtteranceId>>>,
    /// 패널 내용이 바뀌었다고 알린 발화(D-61).
    changed: Mutex<Vec<UtteranceId>>,
    /// 패널이 화면에서 내려갔는지 물을 때 「아직 있다」로 답할 남은 횟수(D-63). `usize::MAX` 면 끝까지 내려가지 않는다.
    on_screen_for: AtomicUsize,
    /// [`FakeOutput`] 의 `order` 와 같은 것(`rig_with` 가 잇는다).
    order: Arc<Mutex<Vec<&'static str>>>,
}

impl UiEvents for FakeUi {
    fn pill(&self, state: PillState) {
        self.pills.lock().unwrap().push(state);
    }

    /// 차례로 보일 알림은 그 순서대로 `pills` 에 넣는다(마지막 것이 끝에 남는다). 묶음은 `sequences` 에도 남긴다.
    fn pill_sequence(&self, states: Vec<PillState>) {
        self.sequences.lock().unwrap().push(states.clone());
        self.pills.lock().unwrap().extend(states);
    }

    fn levels(&self, _levels: Vec<f32>) {}

    fn finished(&self, finished: DictationFinished) {
        if self.panic_on_finished.swap(false, Ordering::SeqCst) {
            panic!("injected panic before settling");
        }
        self.finished.lock().unwrap().push(finished);
    }

    fn open_editor(&self, id: UtteranceId, source: EditSource) {
        self.editors.lock().unwrap().push((id, source));
    }

    fn transcript_changed(&self, changed: PillTranscriptChanged) {
        self.transcripts.lock().unwrap().push(changed);
    }

    fn preview(&self, open: Option<UtteranceId>) {
        if open.is_none() {
            self.order.lock().unwrap().push("hide");
        }
        self.previews.lock().unwrap().push(open);
    }

    fn preview_off_screen(&self) -> bool {
        let left = self.on_screen_for.load(Ordering::SeqCst);
        if left == 0 {
            self.order.lock().unwrap().push("off_screen");
            return true;
        }
        if left != usize::MAX {
            self.on_screen_for.store(left - 1, Ordering::SeqCst);
        }
        self.order.lock().unwrap().push("on_screen");
        false
    }

    fn preview_changed(&self, id: UtteranceId) {
        self.changed.lock().unwrap().push(id);
    }
}

// --- 조립 ---------------------------------------------------------------------------------

fn slack() -> FocusedApp {
    app("com.tinyspeck.slackmacgap", 101)
}

fn mail() -> FocusedApp {
    app("com.apple.mail", 202)
}

fn app(id: &str, pid: u32) -> FocusedApp {
    FocusedApp {
        app_id: Some(id.into()),
        window_title: Some(WindowTitle::new("general")),
        pid: Some(pid),
        window: None,
        input_blocked: false,
    }
}

struct Rig {
    dictation: Arc<Dictation>,
    recorder: Arc<FakeRecorder>,
    stt: Arc<FakeSttSource>,
    llm: Arc<FakeLlmSource>,
    output: Arc<FakeOutput>,
    hotkeys: Arc<FakeHotkeys>,
    ui: Arc<FakeUi>,
    store: Arc<Mutex<Store>>,
    /// 흐름이 「지금 구성」으로 받는 것. [`Rig::reload`] 가 바꾼다.
    assembly: Arc<Mutex<Arc<Assembly>>>,
    dir: tempfile::TempDir,
}

const DICTIONARY: &str = "version: 1\nreplacements:\n  - { match: 깃헙, to: GitHub }\n";

fn rig(stt: FakeSttSource, output: FakeOutput) -> Rig {
    rig_with(stt, output, |_| {})
}

/// AI 코딩 도구 프로필을 바로 입력으로 바꾼다. 기본값은 미리보기라 패널의 결정을 기다린다 — 입력 방식을 보는 시험이
/// 아니면 이것으로 발화를 끝낸다.
fn coding_auto(dir: &std::path::Path) {
    let path = dir.join("profiles.yaml");
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("      mode: preview "));
    fs::write(
        path,
        text.replace("      mode: preview ", "      mode: auto "),
    )
    .unwrap();
}

/// 기본 YAML(설계 예시 프로필 세 개)에 사전 하나를 더한 몫 파일 폴더로 조립한다. `edit` 로 파일을 더 고친다. 폴더는
/// 설정 DB 대신 쓰는 시험 입력이다 — 가져오기와 같은 읽기·검증으로 그 OS 처음 값 위에 얹는다(`assemble`).
fn rig_with(stt: FakeSttSource, output: FakeOutput, edit: impl FnOnce(&std::path::Path)) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    for kind in talkloft_config::defaults::DEFAULT_FILES {
        let text = talkloft_config::defaults::default_text(kind, Platform::MacOs).unwrap();
        fs::write(dir.path().join(kind.file_name()), text.as_ref()).unwrap();
    }
    fs::write(dir.path().join("dictionary.yaml"), DICTIONARY).unwrap();
    edit(dir.path());
    let assembly = Arc::new(Mutex::new(assemble(dir.path())));
    let store = Store::open_in_memory().unwrap();
    let device = store.register_device("test").unwrap();
    let store = Arc::new(Mutex::new(store));
    let recorder = Arc::new(FakeRecorder::default());
    let stt = Arc::new(stt);
    let llm = Arc::new(FakeLlmSource::default());
    let output = Arc::new(output);
    let hotkeys = Arc::new(FakeHotkeys::default());
    let ui = Arc::new(FakeUi {
        order: Arc::clone(&output.order),
        ..FakeUi::default()
    });
    let dictation = Dictation::new(
        Context {
            platform: Platform::MacOs,
            assembly: {
                let assembly = Arc::clone(&assembly);
                Arc::new(move || Arc::clone(&assembly.lock().unwrap()))
            },
            store: Arc::clone(&store),
            device_id: device.id,
            traces: TraceRecorder::new(Arc::clone(&store), device.id),
            content: None,
            recent_audio: RecentAudio::in_data_dir(&dir.path().join("data")),
            data_dir: dir.path().to_owned(),
        },
        Ports {
            recorder: recorder.clone(),
            stt: stt.clone(),
            llm: llm.clone(),
            output: output.clone(),
            hotkeys: hotkeys.clone(),
            ui: ui.clone(),
        },
    );
    Rig {
        dictation,
        recorder,
        stt,
        llm,
        output,
        hotkeys,
        ui,
        store,
        assembly,
        dir,
    }
}

fn assemble(dir: &std::path::Path) -> Arc<Assembly> {
    use talkloft_config::settings::{
        ImportMode, ImportOptions, import, initial_settings, read_import_files,
    };
    let files = read_import_files(&[dir.to_path_buf()]).unwrap();
    let options = ImportOptions::new(ImportMode::Replace, Platform::MacOs);
    let imported = import(&files, &initial_settings(Platform::MacOs), &options).unwrap();
    let config = Arc::new(
        imported
            .settings
            .to_config_set(Platform::MacOs)
            .unwrap()
            .value,
    );
    let secrets = Secrets::new(Arc::new(MemorySecretStore::new()), |_| None);
    Arc::new(Assembly::build(config, &secrets).unwrap())
}

fn command(action: HotkeyAction, kind: CommandKind) -> HotkeyCommand {
    HotkeyCommand {
        action,
        kind,
        at: std::time::Instant::now(),
        held: false,
    }
}

fn record(kind: CommandKind) -> HotkeyCommand {
    command(HotkeyAction::Record, kind)
}

impl Rig {
    /// 녹음 단축키를 누르고 떼서 발화 하나를 끝까지 처리한다.
    async fn dictate(&self) -> Processed {
        assert!(self.dictation.handle(&record(CommandKind::Start)).is_none());
        assert!(
            self.dictation.is_recording(),
            "recording should have started"
        );
        self.dictation
            .handle(&record(CommandKind::Stop))
            .expect("stop starts processing")
            .await
            .unwrap()
    }

    /// 몫 파일을 고치고 다시 조립한다(설정이 바뀐 뒤 앱이 실행 중 구성을 바꿔 넣는 것과 같다).
    fn reload(&self, edit: impl FnOnce(&std::path::Path)) {
        edit(self.dir.path());
        *self.assembly.lock().unwrap() = assemble(self.dir.path());
    }

    fn retry(&self) -> Option<JoinHandle<Processed>> {
        self.dictation
            .handle(&command(HotkeyAction::RetryLast, CommandKind::Trigger))
    }

    fn row(&self, id: &UtteranceId) -> talkloft_store::Utterance {
        self.store
            .lock()
            .unwrap()
            .get_utterance(id)
            .unwrap()
            .unwrap()
    }
}

fn final_text(row: &talkloft_store::Utterance) -> Option<String> {
    row.fields
        .final_text
        .as_ref()
        .map(|t| t.expose().to_owned())
}

// --- 시험 ---------------------------------------------------------------------------------

#[tokio::test]
async fn recording_is_transcribed_replaced_and_pasted_into_the_starting_app() {
    let rig = rig(
        FakeSttSource::new(&["깃헙에", "올렸어"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let done = rig.dictate().await;

    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec!["GitHub에 올렸어"]);
    assert!(rig.output.clipboard.lock().unwrap().is_empty());

    let row = rig.row(&done.id);
    assert_eq!(row.fields.status, UtteranceStatus::Inserted);
    assert_eq!(final_text(&row).as_deref(), Some("GitHub에 올렸어"));
    assert_eq!(
        row.fields.raw_text.as_ref().map(|t| t.expose()),
        Some("깃헙에 올렸어")
    );
    assert_eq!(
        row.fields.app_id.as_deref(),
        Some("com.tinyspeck.slackmacgap")
    );
    // Slack 은 설계 예시의 `messenger` 프로필 match 에 든다.
    assert_eq!(row.fields.profile_id.as_deref(), Some("messenger"));
    assert_eq!(row.fields.input_device.as_deref(), Some("Fake Mic"));
    assert!(row.fields.latency_ms.is_some());
    // 1단계는 LLM 을 부르지 않는다.
    assert_eq!(row.fields.llm_provider, None);

    assert_eq!(
        *rig.hotkeys.busy.lock().unwrap(),
        vec![
            HotkeyBusy::Recording,
            HotkeyBusy::CancelOnly,
            HotkeyBusy::Idle
        ]
    );
    let pills = rig.ui.pills.lock().unwrap().clone();
    assert!(
        matches!(&pills[..], [PillState::Recording { profile: Some(p), .. }, PillState::Processing { stage: PillStage::Transcribing, .. }, PillState::Processing { stage: PillStage::Cleaning { llm: None, .. }, .. }, PillState::Hidden] if p.id == "messenger" && p.source == ProfilePick::AppMatch),
        "{pills:?}"
    );
    let finished = rig.ui.finished.lock().unwrap().clone();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].utterance_id, done.id.to_string());
    assert_eq!(finished[0].status, "inserted");
}

#[tokio::test]
async fn focus_change_leaves_the_text_on_the_clipboard_only() {
    // 녹음 시작 때 Slack, 붙여넣기 직전에 메일이 앞에 있다.
    let rig = rig(
        FakeSttSource::new(&["보낼게"]),
        FakeOutput::new(vec![slack(), mail()]),
    );
    let done = rig.dictate().await;

    assert_eq!(done.status, UtteranceStatus::ClipboardOnly);
    assert!(rig.output.pasted_texts().is_empty());
    assert_eq!(*rig.output.clipboard.lock().unwrap(), vec!["보낼게"]);
    let row = rig.row(&done.id);
    assert_eq!(row.fields.status, UtteranceStatus::ClipboardOnly);
    // 클립보드에 남겼으면 결과는 기록에 있다(paste_last 로 다시 쓸 수 있게).
    assert_eq!(final_text(&row).as_deref(), Some("보낼게"));
    // 프로필은 녹음을 시작할 때의 앱으로 정한다.
    assert_eq!(row.fields.profile_id.as_deref(), Some("messenger"));
    let pills = rig.ui.pills.lock().unwrap().clone();
    assert_eq!(
        pills.last(),
        Some(&PillState::Notice {
            notice: Notice::ClipboardOnly {
                reason: ClipboardReason::FocusChanged
            },
            earlier: false,
        })
    );
}

#[tokio::test]
async fn profile_with_on_focus_change_paste_pastes_into_the_new_app() {
    let rig = rig_with(
        FakeSttSource::new(&["보낼게"]),
        FakeOutput::new(vec![slack(), mail()]),
        |dir| {
            let path = dir.join("profiles.yaml");
            let text = fs::read_to_string(&path).unwrap().replace(
                "    llm: { style: casual }",
                "    llm: { style: casual }\n    output: { on_focus_change: paste }",
            );
            fs::write(&path, text).unwrap();
        },
    );
    let done = rig.dictate().await;
    assert_eq!(done.status, UtteranceStatus::Inserted);
    let pasted = rig.output.pasted.lock().unwrap().clone();
    assert_eq!(pasted.len(), 1);
    assert_eq!(pasted[0].1.on_focus_change, FocusChange::Paste);
}

#[tokio::test]
async fn paste_without_receipt_is_recorded_as_unconfirmed() {
    let output = FakeOutput::new(vec![slack(), slack()]);
    *output.receipt.lock().unwrap() = ReceiptStatus::NotReceived;
    let rig = rig(FakeSttSource::new(&["안녕"]), output);
    let done = rig.dictate().await;
    assert_eq!(done.status, UtteranceStatus::InsertUnconfirmed);
    assert_eq!(
        rig.row(&done.id).fields.status,
        UtteranceStatus::InsertUnconfirmed
    );
}

/// 2026-10-18: 메인 스레드가 정산을 끝내지 못해 영수증 대기가 끝나지 않았다. 실제 영수증(`shell::ports::Receipt`)은 제한
/// 시간이 지나면 「정산 안 됨」으로 돌아오고, 발화는 확인 안 된 입력으로 끝난다.
#[tokio::test]
async fn a_paste_that_never_settles_still_finishes_the_utterance_unconfirmed() {
    let output = FakeOutput::new(vec![slack(), slack()]);
    let (never_sent, settled) = std::sync::mpsc::channel();
    *output.next_receipt.lock().unwrap() = Some(Box::new(crate::shell::ports::Receipt(
        talkloft_platform::PasteInFlight::with_limit(settled, Duration::from_millis(50)),
    )));
    let rig = rig(FakeSttSource::new(&["안녕"]), output);
    let done = tokio::time::timeout(Duration::from_secs(5), rig.dictate())
        .await
        .expect("정산이 오지 않아도 발화는 끝난다");
    assert_eq!(done.status, UtteranceStatus::InsertUnconfirmed);
    assert_eq!(
        rig.row(&done.id).fields.status,
        UtteranceStatus::InsertUnconfirmed
    );
    drop(never_sent);
}

#[tokio::test]
async fn releasing_the_key_stops_the_microphone_before_processing() {
    let rig = rig(
        FakeSttSource::new(&["안녕"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    rig.dictation.handle(&record(CommandKind::Start));
    let source = rig.recorder.last();
    let processing = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
    // 처리 작업이 돌기 전에 이미 멈췄다 — 키를 뗀 뒤의 소리는 녹음에 들어가지 않는다.
    assert!(source.stopped.load(Ordering::SeqCst));
    assert!(!rig.dictation.is_recording());
    processing.await.unwrap();
}

#[tokio::test]
async fn cancel_while_recording_inputs_nothing() {
    let rig = rig(
        FakeSttSource::new(&["안녕"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    rig.dictation.handle(&record(CommandKind::Start));
    let processing = rig
        .dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    assert!(processing.is_none());
    assert!(!rig.dictation.is_recording());
    // 라우터는 녹음 단축키가 아직 눌린 상태라고 알고 있으니 되돌린다.
    assert_eq!(rig.hotkeys.ended.load(Ordering::SeqCst), 1);

    // 취소한 발화도 기록에 남는다(storage.md 「utterance」).
    let finished = wait_finished(&rig, 1).await;
    assert_eq!(finished[0].status, "cancelled");
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.output.clipboard.lock().unwrap().is_empty());
    let id = finished[0].utterance_id.parse().unwrap();
    let row = rig.row(&id);
    assert_eq!(row.fields.status, UtteranceStatus::Cancelled);
    assert_eq!(final_text(&row), None);
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Hidden)
    );
    assert_eq!(
        rig.hotkeys.busy.lock().unwrap().last(),
        Some(&HotkeyBusy::Idle)
    );
}

#[tokio::test]
async fn cancel_while_processing_inputs_nothing() {
    let mut stt = FakeSttSource::new(&["안녕", "하세요"]);
    stt.delay = Duration::from_millis(300);
    let rig = rig(stt, FakeOutput::new(vec![slack(), slack()]));
    rig.dictation.handle(&record(CommandKind::Start));
    let processing = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    let done = processing.await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Cancelled);
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.output.clipboard.lock().unwrap().is_empty());
}

/// 전사가 끝나 입력하러 갔는데 앞 발화의 붙여넣기 거래가 아직 끝나지 않아 기다리는 중에 취소했다.
/// 흐름은 세션 취소 신호를 입력 쪽에 넘겨, 기다림이 끝난 뒤에도 입력하지 않게 한다.
#[tokio::test]
async fn cancel_while_waiting_to_insert_inputs_nothing() {
    let rig = rig(
        FakeSttSource::new(&["안녕"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let dictation = Arc::clone(&rig.dictation);
    *rig.output.while_waiting.lock().unwrap() = Some(Box::new(move || {
        dictation.handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    }));
    let done = rig.dictate().await;
    assert_eq!(done.status, UtteranceStatus::Cancelled);
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.output.clipboard.lock().unwrap().is_empty());
    let row = rig.row(&done.id);
    assert_eq!(row.fields.status, UtteranceStatus::Cancelled);
    assert_eq!(final_text(&row), None);
    assert_eq!(row.fields.latency_ms, None);
}

/// 처리 작업이 늦게 돌아도 키를 뗀 시각은 단축키 스레드가 받은 순간이다(LLM 예산과 `latency_ms` 의 기준).
#[tokio::test]
async fn latency_is_measured_from_the_moment_the_key_was_released() {
    let rig = rig(
        FakeSttSource::new(&["안녕"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    rig.dictation.handle(&record(CommandKind::Start));
    let mut stop = record(CommandKind::Stop);
    stop.at -= Duration::from_secs(3);
    let done = rig.dictation.handle(&stop).unwrap().await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Inserted);
    let latency = rig.row(&done.id).fields.latency_ms.unwrap();
    assert!(latency >= 3000, "latency_ms {latency}");
    let tail = rig.row(&done.id).fields.stt_tail_ms.unwrap();
    assert!(tail >= 3000, "stt_tail_ms {tail}");
}

#[tokio::test]
async fn missing_model_does_not_start_recording() {
    let stt = FakeSttSource::new(&[]);
    stt.ready.store(false, Ordering::SeqCst);
    let rig = rig(stt, FakeOutput::new(vec![slack()]));
    rig.dictation.handle(&record(CommandKind::Start));
    assert!(!rig.dictation.is_recording());
    assert!(
        rig.recorder.sources.lock().unwrap().is_empty(),
        "mic must stay closed"
    );
    assert_eq!(rig.hotkeys.ended.load(Ordering::SeqCst), 1);
    assert!(rig.hotkeys.busy.lock().unwrap().is_empty());
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Notice {
            notice: Notice::NotReady {
                reason: NotReadyReason::ModelMissing {
                    model: "whisper-small".into()
                }
            },
            earlier: false,
        })
    );
}

#[tokio::test]
async fn microphone_failure_does_not_leave_the_shortcut_stuck() {
    let rig = rig(FakeSttSource::new(&["x"]), FakeOutput::new(vec![slack()]));
    rig.recorder.fail.store(true, Ordering::SeqCst);
    rig.dictation.handle(&record(CommandKind::Start));
    assert!(!rig.dictation.is_recording());
    assert_eq!(rig.hotkeys.ended.load(Ordering::SeqCst), 1);
    // 알약에는 까닭만 간다. 오류 문장(`detail`)은 화면에 싣지 않는다.
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Notice {
            notice: Notice::NotReady {
                reason: NotReadyReason::NoMicrophone
            },
            earlier: false,
        })
    );
}

fn warmed(rig: &Rig) -> Vec<Option<String>> {
    rig.llm.warmed.lock().unwrap().clone()
}

/// 녹음이 시작되면 이번 프로필로 LLM 준비 운전을 한 번 부른다(D-54). 키를 뗄 때는 다시 부르지 않는다.
#[tokio::test]
async fn the_llm_is_warmed_once_with_the_profile_when_recording_starts() {
    let rig = rig(
        FakeSttSource::new(&["보낼게"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    rig.dictation.handle(&record(CommandKind::Start));
    assert!(rig.dictation.is_recording());
    assert_eq!(warmed(&rig), vec![Some("messenger".to_owned())]);
    let done = rig
        .dictation
        .handle(&record(CommandKind::Stop))
        .expect("stop starts processing")
        .await
        .unwrap();
    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(warmed(&rig), vec![Some("messenger".to_owned())]);
}

/// 녹음을 시작하지 못하면(마이크 실패·STT 모델 없음) 준비 운전을 부르지 않는다.
#[tokio::test]
async fn the_llm_is_not_warmed_when_recording_does_not_start() {
    let rig = rig(FakeSttSource::new(&["x"]), FakeOutput::new(vec![slack()]));
    rig.recorder.fail.store(true, Ordering::SeqCst);
    rig.dictation.handle(&record(CommandKind::Start));
    assert!(!rig.dictation.is_recording());
    assert!(warmed(&rig).is_empty());

    let stt = FakeSttSource::new(&[]);
    stt.ready.store(false, Ordering::SeqCst);
    let rig = self::rig(stt, FakeOutput::new(vec![slack()]));
    rig.dictation.handle(&record(CommandKind::Start));
    assert!(!rig.dictation.is_recording());
    assert!(warmed(&rig).is_empty());
}

/// 전용 단축키로 고른 프로필이면 앱이 고르는 프로필이 아니라 그 프로필로 준비 운전한다.
#[tokio::test]
async fn a_dedicated_profile_hotkey_warms_the_llm_with_that_profile() {
    let rig = rig_with(
        FakeSttSource::new(&["커밋해"]),
        FakeOutput::new(vec![slack(), slack()]),
        coding_auto,
    );
    rig.dictation.handle(&command(
        HotkeyAction::Profile("ai_coding".into()),
        CommandKind::Start,
    ));
    assert!(rig.dictation.is_recording());
    assert_eq!(warmed(&rig), vec![Some("ai_coding".to_owned())]);
    rig.dictation
        .handle(&command(
            HotkeyAction::Profile("ai_coding".into()),
            CommandKind::Stop,
        ))
        .unwrap()
        .await
        .unwrap();
}

#[tokio::test]
async fn dedicated_profile_hotkey_overrides_the_app_match() {
    let rig = rig_with(
        FakeSttSource::new(&["커밋해"]),
        FakeOutput::new(vec![slack(), slack()]),
        coding_auto,
    );
    rig.dictation.handle(&command(
        HotkeyAction::Profile("ai_coding".into()),
        CommandKind::Start,
    ));
    let done = rig
        .dictation
        .handle(&command(
            HotkeyAction::Profile("ai_coding".into()),
            CommandKind::Stop,
        ))
        .unwrap()
        .await
        .unwrap();
    assert_eq!(
        rig.row(&done.id).fields.profile_id.as_deref(),
        Some("ai_coding")
    );
    // 프로필의 `stt.provider`(설계 예시: local)로 체인을 받는다.
    assert_eq!(*rig.stt.asked.lock().unwrap(), vec!["local"]);
    let pills = rig.ui.pills.lock().unwrap().clone();
    assert!(
        matches!(&pills[0], PillState::Recording { profile: Some(p), .. } if p.source == ProfilePick::Hotkey && p.name == "AI 코딩 도구" && p.name_is_default),
        "{pills:?}"
    );
}

#[tokio::test]
async fn second_press_while_recording_is_ignored() {
    let rig = rig(
        FakeSttSource::new(&["a"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    rig.dictation.handle(&record(CommandKind::Start));
    rig.dictation.handle(&record(CommandKind::Start));
    assert_eq!(rig.recorder.sources.lock().unwrap().len(), 1);
    rig.dictation
        .handle(&record(CommandKind::Stop))
        .unwrap()
        .await
        .unwrap();
}

#[tokio::test]
async fn fix_last_opens_the_latest_result_and_the_edit_is_saved() {
    let rig = rig(
        FakeSttSource::new(&["첫번째", "두번째"]),
        FakeOutput::new(vec![slack()]),
    );
    let first = rig.dictate().await;
    let second = rig.dictate().await;
    // 그 뒤 취소한 발화는 「마지막 결과」가 아니다.
    rig.dictation.handle(&record(CommandKind::Start));
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    wait_finished(&rig, 3).await;

    rig.dictation
        .handle(&command(HotkeyAction::FixLast, CommandKind::Trigger));
    assert_eq!(
        *rig.ui.editors.lock().unwrap(),
        vec![(second.id, EditSource::FixLast)]
    );
    assert_ne!(first.id, second.id);

    let (store, device) = (Arc::clone(&rig.store), rig.dictation.ctx.device_id);
    history::with_store(&store, |s| {
        history::save_correction(
            s,
            device,
            &second.id.to_string(),
            "두 번째",
            EditSource::FixLast,
        )
    })
    .unwrap();
    let correction = rig
        .store
        .lock()
        .unwrap()
        .latest_correction(&second.id)
        .unwrap()
        .unwrap();
    assert_eq!(correction.corrected_text.expose(), "두 번째");
    assert_eq!(correction.source, talkloft_store::CorrectionSource::FixLast);

    // paste_last 는 고친 결과를 지금 앞에 있는 앱에 붙여넣는다.
    let pasted = rig
        .dictation
        .handle(&command(HotkeyAction::PasteLast, CommandKind::Trigger))
        .unwrap()
        .await
        .unwrap();
    assert_eq!(pasted.id, second.id);
    assert_eq!(
        rig.output.pasted_texts().last().map(String::as_str),
        Some("두 번째")
    );
}

#[tokio::test]
async fn fix_last_without_history_tells_the_user() {
    let rig = rig(FakeSttSource::new(&[]), FakeOutput::new(vec![slack()]));
    assert_eq!(rig.dictation.fix_last(), None);
    assert!(rig.ui.editors.lock().unwrap().is_empty());
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Notice {
            notice: Notice::NoHistory,
            earlier: false,
        })
    );
}

#[tokio::test]
async fn silence_inputs_nothing() {
    let rig = rig(
        FakeSttSource::new(&["", " "]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let done = rig.dictate().await;
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.output.clipboard.lock().unwrap().is_empty());
    // 결정 6: 무음은 실패가 아니라 `empty` 로 남는다.
    assert_eq!(done.status, UtteranceStatus::Empty);
    assert_eq!(rig.row(&done.id).fields.status, UtteranceStatus::Empty);
    assert_eq!(
        rig.ui.finished.lock().unwrap().last().unwrap().status,
        "empty"
    );
    assert_eq!(final_text(&rig.row(&done.id)), None);
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Notice {
            notice: Notice::NothingHeard,
            earlier: false,
        })
    );
}

#[tokio::test]
async fn unknown_focus_at_start_is_never_pasted() {
    // 시작할 때 포커스 앱을 읽지 못했으면 어디에 붙여넣을지 모른다 — 클립보드에만(D-11).
    let output = FakeOutput {
        focus: Mutex::new(VecDeque::from([
            Err(FocusError::NoForegroundApp),
            Ok(slack()),
        ])),
        ..FakeOutput::new(vec![])
    };
    let rig = rig(FakeSttSource::new(&["안녕"]), output);
    let done = rig.dictate().await;
    assert_eq!(done.status, UtteranceStatus::ClipboardOnly);
    assert!(rig.output.pasted_texts().is_empty());
}

#[tokio::test]
async fn window_title_never_reaches_the_record() {
    let rig = rig(
        FakeSttSource::new(&["안녕"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let done = rig.dictate().await;
    let row = rig.row(&done.id);
    let debug = format!("{row:?}");
    assert!(!debug.contains("general"), "{debug}");
}

// --- retry_last ---------------------------------------------------------------------------

fn no_retry_audio_notice() -> PillState {
    PillState::Notice {
        notice: Notice::NoRetryAudio,
        earlier: false,
    }
}

/// 마지막 녹음을 지금 설정(사전·STT)으로 다시 처리해 새 발화로 기록하고 입력한다.
#[tokio::test]
async fn retry_last_reprocesses_the_last_recording_with_current_settings() {
    let rig = rig(
        FakeSttSource::new(&["깃헙에", "올렸어"]),
        FakeOutput::new(vec![slack()]),
    );
    let first = rig.dictate().await;
    assert_eq!(rig.output.pasted_texts(), vec!["GitHub에 올렸어"]);

    // 사전과 STT 결과가 바뀐 뒤 다시 처리한다.
    rig.reload(|dir| {
        fs::write(
            dir.join("dictionary.yaml"),
            "version: 1\nreplacements:\n  - { match: 깃헙, to: 깃허브 }\n",
        )
        .unwrap();
    });
    *rig.stt.words.lock().unwrap() = vec!["깃헙에", "다시 올렸어"];
    let retried = rig.retry().expect("retry starts processing").await.unwrap();

    assert_eq!(retried.status, UtteranceStatus::Inserted);
    assert_ne!(retried.id, first.id, "a retry is a new utterance");
    assert_eq!(
        rig.output.pasted_texts(),
        vec!["GitHub에 올렸어", "깃허브에 다시 올렸어"]
    );
    // 원래 녹음 전체가 지금 VAD 설정으로 다시 잘렸다.
    let replays = rig.recorder.replays.lock().unwrap().clone();
    assert_eq!(
        replays,
        vec![Replayed {
            pcm: recorded_pcm(0.25).to_vec(),
            input_device: Some("Fake Mic".into()),
            pause_ms: rig.assembly.lock().unwrap().config().config.vad.pause_ms,
        }]
    );
    // 새 발화는 보통 받아쓰기처럼 기록되고, 원래 발화는 그대로다.
    let row = rig.row(&retried.id);
    assert_eq!(row.fields.status, UtteranceStatus::Inserted);
    assert_eq!(final_text(&row).as_deref(), Some("깃허브에 다시 올렸어"));
    assert_eq!(row.fields.input_device.as_deref(), Some("Fake Mic"));
    assert_eq!(row.fields.profile_id.as_deref(), Some("messenger"));
    assert_eq!(row.fields.mode, Some(UtteranceMode::Dictate));
    assert!(row.fields.latency_ms.is_some());
    assert_eq!(
        final_text(&rig.row(&first.id)).as_deref(),
        Some("GitHub에 올렸어")
    );
    // paste_last·fix_last 의 「마지막 결과」는 다시 처리한 결과다.
    let last = history::with_store(&rig.store, history::last_result)
        .unwrap()
        .unwrap();
    assert_eq!(last.0, retried.id);

    assert_eq!(
        *rig.hotkeys.busy.lock().unwrap(),
        vec![
            HotkeyBusy::Recording,
            HotkeyBusy::CancelOnly,
            HotkeyBusy::Idle,
            // 다시 처리는 녹음이 없다.
            HotkeyBusy::CancelOnly,
            HotkeyBusy::Idle
        ]
    );
    let pills = rig.ui.pills.lock().unwrap().clone();
    assert!(
        matches!(&pills[4..], [PillState::Processing { profile: Some(p), stage: PillStage::Transcribing, .. }, PillState::Processing { stage: PillStage::Cleaning { .. }, .. }, PillState::Hidden] if p.id == "messenger"),
        "{pills:?}"
    );

    // 오디오는 다음 녹음이 시작될 때까지 남아 있어 한 번 더 다시 처리할 수 있다.
    rig.retry().expect("second retry").await.unwrap();
    assert_eq!(rig.recorder.replays.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn retry_last_without_a_recording_tells_the_user() {
    let rig = rig(FakeSttSource::new(&["a"]), FakeOutput::new(vec![slack()]));
    assert!(rig.retry().is_none());
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&no_retry_audio_notice())
    );
    assert!(rig.stt.asked.lock().unwrap().is_empty());
    assert!(rig.recorder.replays.lock().unwrap().is_empty());
    assert!(rig.hotkeys.busy.lock().unwrap().is_empty());
}

/// 다음 녹음이 시작되면 앞 발화의 오디오는 버린다(hotkeys-profiles.md 「전역 단축키 목록」).
#[tokio::test]
async fn starting_the_next_recording_discards_the_audio() {
    let rig = rig(FakeSttSource::new(&["a"]), FakeOutput::new(vec![slack()]));
    rig.dictate().await;
    rig.dictation.handle(&record(CommandKind::Start));

    // 녹음 중에 누르면 아무것도 하지 않는다(알약은 녹음 중 표시를 지킨다).
    assert!(rig.retry().is_none());
    assert!(rig.recorder.replays.lock().unwrap().is_empty());

    // 그 녹음을 취소했다. 취소한 녹음은 남지 않고, 앞 발화의 오디오는 이미 버렸다.
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    wait_finished(&rig, 2).await;
    assert!(rig.retry().is_none());
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&no_retry_audio_notice())
    );
    assert!(rig.recorder.replays.lock().unwrap().is_empty());
}

/// 처리 중에 취소한 발화의 오디오는 남아 다시 처리할 수 있다(녹음 중 취소와 다르다).
#[tokio::test]
async fn audio_cancelled_while_processing_can_be_retried() {
    let mut stt = FakeSttSource::new(&["안녕", "하세요"]);
    stt.delay = Duration::from_millis(300);
    let rig = rig(stt, FakeOutput::new(vec![slack()]));
    rig.dictation.handle(&record(CommandKind::Start));
    let processing = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    assert_eq!(processing.await.unwrap().status, UtteranceStatus::Cancelled);

    let retried = rig.retry().expect("audio is still there").await.unwrap();

    assert_eq!(retried.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec!["안녕 하세요"]);
    let replays = rig.recorder.replays.lock().unwrap().clone();
    assert_eq!(replays.len(), 1);
    assert_eq!(replays[0].pcm, recorded_pcm(0.25).to_vec());
}

#[tokio::test]
async fn retry_reprocesses_the_latest_recording_only() {
    let rig = rig(FakeSttSource::new(&["a"]), FakeOutput::new(vec![slack()]));
    rig.dictate().await;
    rig.dictate().await;
    rig.retry().unwrap().await.unwrap();
    let replays = rig.recorder.replays.lock().unwrap().clone();
    assert_eq!(replays.len(), 1);
    assert_eq!(replays[0].pcm, recorded_pcm(1.25).to_vec());
}

/// 처리 중인 `retry_last` 를 다시 누르면 무시한다(결정 25). 두 번째 누름은 오디오 복사도 처리도 만들지 않는다.
/// 처리가 끝나면 다시 누를 수 있다.
#[tokio::test]
async fn retry_pressed_again_while_processing_is_ignored() {
    let rig = rig(FakeSttSource::new(&["a"]), FakeOutput::new(vec![slack()]));
    rig.dictate().await;
    let first = rig.retry().expect("first retry starts processing");
    assert!(rig.retry().is_none(), "a second press is ignored");
    assert_eq!(rig.recorder.replays.lock().unwrap().len(), 1);
    first.await.unwrap();

    rig.retry()
        .expect("retry after the first finished")
        .await
        .unwrap();
    assert_eq!(rig.recorder.replays.lock().unwrap().len(), 2);
}

/// 처리 작업이 패닉해도 그 재시도를 처리 중으로 남기지 않는다: 다음 `retry_last` 가 무시되지 않고, 단축키 바쁨이 풀린다.
#[tokio::test]
async fn a_retry_that_panics_does_not_block_the_next_one() {
    let rig = rig(FakeSttSource::new(&["a"]), FakeOutput::new(vec![slack()]));
    rig.dictate().await;
    rig.ui.panic_on_finished.store(true, Ordering::SeqCst);
    let panicked = rig.retry().expect("retry starts processing").await;
    assert!(panicked.unwrap_err().is_panic());
    assert_eq!(
        rig.hotkeys.busy.lock().unwrap().last(),
        Some(&HotkeyBusy::Idle)
    );

    rig.retry()
        .expect("the next retry is not ignored")
        .await
        .unwrap();
}

/// 원래 프로필(Slack 의 앱 매칭으로 고른 `messenger`)을 지킨다. 붙여넣을 앱은 누른 순간 앞에 있던 앱(메일)이고,
/// 규칙 7 은 그 앱과 붙여넣기 직전의 앱을 비교한다.
#[tokio::test]
async fn retry_keeps_the_original_profile_and_pastes_into_the_app_in_front() {
    let rig = rig(
        FakeSttSource::new(&["보낼게"]),
        // 녹음 시작·붙여넣기 때 Slack, 다시 처리를 누를 때·붙여넣기 때 메일.
        FakeOutput::new(vec![slack(), slack(), mail()]),
    );
    rig.dictate().await;
    let retried = rig.retry().unwrap().await.unwrap();

    assert_eq!(retried.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec!["보낼게", "보낼게"]);
    let row = rig.row(&retried.id);
    // 메일 앞에서 처음부터 다시 고르면 `document` 다.
    assert_eq!(row.fields.profile_id.as_deref(), Some("messenger"));
    assert_eq!(row.fields.app_id.as_deref(), Some("com.apple.mail"));
    let pills = rig.ui.pills.lock().unwrap().clone();
    assert!(
        matches!(pills.iter().rev().nth(1), Some(PillState::Processing { profile: Some(p), .. }) if p.id == "messenger" && p.source == ProfilePick::AppMatch),
        "{pills:?}"
    );
}

#[tokio::test]
async fn retry_follows_rule_7_when_the_focus_moves_before_pasting() {
    let rig = rig(
        FakeSttSource::new(&["보낼게"]),
        // 다시 처리를 누를 때 메일, 붙여넣기 직전에 Slack.
        FakeOutput::new(vec![slack(), slack(), mail(), slack()]),
    );
    rig.dictate().await;
    let retried = rig.retry().unwrap().await.unwrap();

    assert_eq!(retried.status, UtteranceStatus::ClipboardOnly);
    assert_eq!(rig.output.pasted_texts(), vec!["보낼게"]);
    assert_eq!(*rig.output.clipboard.lock().unwrap(), vec!["보낼게"]);
}

/// 원래 프로필이 지금 설정에 없으면 누른 순간의 앞 앱으로 다시 고른다.
#[tokio::test]
async fn retry_picks_a_profile_again_when_the_original_is_gone() {
    let rig = rig_with(
        FakeSttSource::new(&["커밋해"]),
        FakeOutput::new(vec![slack(), slack(), mail()]),
        coding_auto,
    );
    rig.dictation.handle(&command(
        HotkeyAction::Profile("ai_coding".into()),
        CommandKind::Start,
    ));
    rig.dictation
        .handle(&command(
            HotkeyAction::Profile("ai_coding".into()),
            CommandKind::Stop,
        ))
        .unwrap()
        .await
        .unwrap();
    rig.reload(|dir| {
        let path = dir.join("profiles.yaml");
        let text = fs::read_to_string(&path)
            .unwrap()
            .replace("    enabled: true\n", "    enabled: false\n");
        fs::write(path, text).unwrap();
    });

    let retried = rig.retry().unwrap().await.unwrap();

    assert_eq!(
        rig.row(&retried.id).fields.profile_id.as_deref(),
        Some("document")
    );
}

#[tokio::test]
async fn cancel_while_retrying_inputs_nothing() {
    let mut stt = FakeSttSource::new(&["안녕", "하세요"]);
    stt.delay = Duration::from_millis(300);
    let rig = rig(stt, FakeOutput::new(vec![slack()]));
    rig.dictate().await;
    let retrying = rig.retry().unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));

    let done = retrying.await.unwrap();

    assert_eq!(done.status, UtteranceStatus::Cancelled);
    assert_eq!(
        rig.output.pasted_texts().len(),
        1,
        "only the first dictation"
    );
    assert_eq!(
        rig.hotkeys.busy.lock().unwrap().last(),
        Some(&HotkeyBusy::Idle)
    );
}

#[tokio::test]
async fn retry_that_cannot_start_tells_why_and_stays_idle() {
    let rig = rig(FakeSttSource::new(&["a"]), FakeOutput::new(vec![slack()]));
    rig.dictate().await;
    rig.recorder.fail_replay.store(true, Ordering::SeqCst);

    assert!(rig.retry().is_none());

    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Notice {
            notice: Notice::NotReady {
                reason: NotReadyReason::VadFailed
            },
            earlier: false,
        })
    );
    assert_eq!(
        *rig.hotkeys.busy.lock().unwrap(),
        vec![
            HotkeyBusy::Recording,
            HotkeyBusy::CancelOnly,
            HotkeyBusy::Idle
        ]
    );
}

// --- 알약의 조각 텍스트 -----------------------------------------------------------------

async fn wait_transcripts(rig: &Rig, n: usize) {
    for _ in 0..500 {
        if rig.ui.transcripts.lock().unwrap().len() >= n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("chunk transcripts did not arrive");
}

/// 녹음 중에 전사된 조각 텍스트를 알약이 읽는다(floating-ui.md 「상태와 화면」). 이벤트에는 텍스트가 없다.
#[tokio::test]
async fn chunk_text_so_far_is_readable_while_recording() {
    let rig = rig(
        FakeSttSource::new(&["깃헙에", " 올렸어 "]),
        FakeOutput::new(vec![slack()]),
    );
    assert_eq!(rig.dictation.partial_transcript(), None);
    rig.dictation.handle(&record(CommandKind::Start));
    wait_transcripts(&rig, 2).await;

    // 사전 치환 전 STT 원문을 core 의 `raw_text` 처럼 공백 하나로 잇는다.
    assert_eq!(
        rig.dictation
            .partial_transcript()
            .map(|t| t.expose().clone()),
        Some("깃헙에 올렸어".to_owned())
    );
    assert_eq!(
        *rig.ui.transcripts.lock().unwrap(),
        vec![
            PillTranscriptChanged { chunks: 1 },
            PillTranscriptChanged { chunks: 2 }
        ]
    );

    let processing = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
    // 키를 떼면 녹음 중 발화가 없으니 읽을 것도 없다.
    assert_eq!(rig.dictation.partial_transcript(), None);
    processing.await.unwrap();
}

/// 키를 뗀 뒤 전사된 꼬리 조각은 알약에 알리지 않는다(처리 중 알약은 조각 텍스트를 보이지 않는다).
#[tokio::test]
async fn tail_chunks_after_release_are_not_announced() {
    let mut stt = FakeSttSource::new(&["안녕", "하세요"]);
    stt.delay = Duration::from_millis(60);
    let rig = rig(stt, FakeOutput::new(vec![slack()]));
    rig.dictation.handle(&record(CommandKind::Start));
    wait_transcripts(&rig, 1).await;
    let done = rig
        .dictation
        .handle(&record(CommandKind::Stop))
        .unwrap()
        .await
        .unwrap();

    assert_eq!(done.status, UtteranceStatus::Inserted);
    // 두 조각 모두 전사돼 입력됐지만, 알린 것은 녹음 중의 첫 조각뿐이다.
    assert_eq!(rig.output.pasted_texts(), vec!["안녕 하세요"]);
    assert_eq!(
        *rig.ui.transcripts.lock().unwrap(),
        vec![PillTranscriptChanged { chunks: 1 }]
    );
}

// --- 녹음 중에 끝난 앞 발화의 알림 ----------------------------------------------------------

/// 앞 발화를 처리하는 동안 다음 녹음을 시작한다. 앞 발화는 `insert_focus` 앱이 앞에 있을 때 입력하고, 그 사이 다음
/// 녹음은 계속된다. 돌려주는 것은 앞 발화의 결과다.
async fn finish_previous_while_recording(rig: &Rig) -> DictationFinished {
    rig.dictation.handle(&record(CommandKind::Start));
    let previous = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
    rig.dictation.handle(&record(CommandKind::Start));
    previous.await.unwrap();
    assert!(rig.dictation.is_recording());
    wait_finished(rig, 1).await[0].clone()
}

/// text-insertion.md 「붙여넣을 수 없는 경우」의 알림을 다음 녹음이 덮어 버리지 않는다. 녹음 중에는 녹음 표시를
/// 지키고, 그 녹음의 처리가 끝나면 앞 발화 알림이라는 표시와 함께 보인다.
#[tokio::test]
async fn clipboard_notice_of_the_previous_utterance_shows_after_the_next_recording() {
    let rig = rig(
        FakeSttSource::new(&["보낼게"]),
        // 앞 녹음 시작·다음 녹음 시작 때 Slack, 앞 발화 입력 때 메일(클립보드에만), 다음 발화 입력 때 Slack.
        FakeOutput::new(vec![slack(), slack(), mail(), slack()]),
    );
    let previous = finish_previous_while_recording(&rig).await;
    assert_eq!(previous.status, "clipboard_only");
    // 녹음 중에는 알림을 띄우지 않는다.
    assert!(matches!(
        rig.ui.pills.lock().unwrap().last(),
        Some(PillState::Recording { .. })
    ));

    let next = rig
        .dictation
        .handle(&record(CommandKind::Stop))
        .unwrap()
        .await
        .unwrap();
    assert_eq!(next.status, UtteranceStatus::Inserted);
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Notice {
            notice: Notice::ClipboardOnly {
                reason: ClipboardReason::FocusChanged
            },
            earlier: true,
        })
    );
    // 앞 발화를 처리하는 중에 다음 녹음이 시작돼 녹음 단계로 돌아가고, 둘 다 끝난 뒤 한 번 내린다.
    assert_eq!(
        *rig.hotkeys.busy.lock().unwrap(),
        vec![
            HotkeyBusy::Recording,
            HotkeyBusy::CancelOnly,
            HotkeyBusy::Recording,
            HotkeyBusy::CancelOnly,
            HotkeyBusy::Idle
        ]
    );
}

/// 다음 녹음을 취소해도 맡아 둔 알림은 보인다.
#[tokio::test]
async fn cancelling_the_next_recording_still_shows_the_carried_notice() {
    let rig = rig(
        FakeSttSource::new(&["보낼게"]),
        FakeOutput::new(vec![slack(), slack(), mail()]),
    );
    finish_previous_while_recording(&rig).await;
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    wait_finished(&rig, 2).await;
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Notice {
            notice: Notice::ClipboardOnly {
                reason: ClipboardReason::FocusChanged
            },
            earlier: true,
        })
    );
}

/// 다음 발화도 클립보드에 남겼으면 앞 발화의 「클립보드에만」 알림은 버린다. 앞 발화 텍스트는 이미 클립보드에 없다 —
/// 앞 발화는 기록 화면에 「클립보드에만」으로 남는다.
#[tokio::test]
async fn a_later_clipboard_notice_replaces_the_carried_clipboard_notice() {
    let rig = rig(
        FakeSttSource::new(&["보낼게"]),
        FakeOutput::new(vec![slack(), slack(), mail()]),
    );
    finish_previous_while_recording(&rig).await;
    let next = rig
        .dictation
        .handle(&record(CommandKind::Stop))
        .unwrap()
        .await
        .unwrap();
    assert_eq!(next.status, UtteranceStatus::ClipboardOnly);
    let pills = rig.ui.pills.lock().unwrap().clone();
    assert_eq!(
        pills.last(),
        Some(&PillState::Notice {
            notice: Notice::ClipboardOnly {
                reason: ClipboardReason::FocusChanged
            },
            earlier: false,
        })
    );
    assert!(
        !pills
            .iter()
            .any(|p| matches!(p, PillState::Notice { earlier: true, .. })),
        "{pills:?}"
    );

    // 그 뒤 발화는 맡아 둔 알림 없이 끝난다.
    rig.dictate().await;
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Hidden)
    );
}

/// 다음 발화가 무음으로 끝나도 맡아 둔 「클립보드에만」 알림을 버리지 않는다 — 다음 발화는 클립보드를 건드리지 않아
/// 앞 발화 텍스트가 아직 클립보드에 있다. 다음 발화 알림을 먼저, 앞 발화 알림을 이어서 차례로 보인다.
#[tokio::test]
async fn silence_after_a_carried_clipboard_notice_shows_both_in_order() {
    let rig = rig(
        FakeSttSource::new(&["보낼게"]),
        // 앞 녹음 시작·다음 녹음 시작 때 Slack, 앞 발화 입력 때 메일(클립보드에만). 다음 발화는 입력할 것이 없다.
        FakeOutput::new(vec![slack(), slack(), mail()]),
    );
    rig.dictation.handle(&record(CommandKind::Start));
    let previous = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
    // 다음 녹음의 STT 는 아무것도 듣지 못한다.
    rig.stt.words.lock().unwrap().clear();
    rig.dictation.handle(&record(CommandKind::Start));
    assert_eq!(
        previous.await.unwrap().status,
        UtteranceStatus::ClipboardOnly
    );
    assert!(rig.dictation.is_recording());

    let next = rig
        .dictation
        .handle(&record(CommandKind::Stop))
        .unwrap()
        .await
        .unwrap();
    assert_eq!(next.status, UtteranceStatus::Empty);
    assert_eq!(
        rig.ui.sequences.lock().unwrap().last(),
        Some(&vec![
            PillState::Notice {
                notice: Notice::NothingHeard,
                earlier: false,
            },
            PillState::Notice {
                notice: Notice::ClipboardOnly {
                    reason: ClipboardReason::FocusChanged
                },
                earlier: true,
            },
        ])
    );
}

#[test]
fn a_later_clipboard_notice_drops_only_earlier_clipboard_notices() {
    let clipboard = || Notice::ClipboardOnly {
        reason: ClipboardReason::FocusChanged,
    };
    let mut carried = Vec::new();
    carry(&mut carried, clipboard());
    carry(&mut carried, Notice::NothingHeard);
    // 실패·무음은 클립보드를 건드리지 않아 앞 클립보드 알림을 남긴다.
    assert_eq!(carried, vec![clipboard(), Notice::NothingHeard]);
    carry(
        &mut carried,
        Notice::ClipboardOnly {
            reason: ClipboardReason::PasteFailed,
        },
    );
    assert_eq!(
        carried,
        vec![
            Notice::NothingHeard,
            Notice::ClipboardOnly {
                reason: ClipboardReason::PasteFailed
            }
        ]
    );
    // 최근 두 개만 둔다.
    carry(&mut carried, Notice::InsertFailed);
    assert_eq!(
        carried,
        vec![
            Notice::ClipboardOnly {
                reason: ClipboardReason::PasteFailed
            },
            Notice::InsertFailed
        ]
    );
}

/// 취소처럼 작업을 돌려주지 않는 명령의 처리가 끝나기를 기다린다.
async fn wait_finished(rig: &Rig, n: usize) -> Vec<DictationFinished> {
    for _ in 0..500 {
        let finished = rig.ui.finished.lock().unwrap().clone();
        if finished.len() >= n {
            return finished;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("dictation did not finish");
}

#[test]
fn clipboard_reasons_map_one_to_one() {
    assert_eq!(
        clipboard_reason(&ClipboardOnlyReason::FocusChanged),
        ClipboardReason::FocusChanged
    );
    assert_eq!(
        clipboard_reason(&ClipboardOnlyReason::AccessibilityDenied),
        ClipboardReason::AccessibilityDenied
    );
    assert_eq!(
        clipboard_reason(&ClipboardOnlyReason::InputBlocked),
        ClipboardReason::InputBlocked
    );
    assert_eq!(
        clipboard_reason(&ClipboardOnlyReason::FocusUnknown(FocusError::Unsupported)),
        ClipboardReason::FocusUnknown
    );
    // D-63: 키를 붙잡은 것은 붙여넣지 못한 것과 같은 문구다.
    assert_eq!(
        clipboard_reason(&ClipboardOnlyReason::KeysHeld),
        ClipboardReason::PasteFailed
    );
}

/// 단축키 연습이 과제를 가리도록 `dictation-finished` 가 녹음을 끝낸 방식을 싣는다. 다시 처리한 발화에는 없다.
#[tokio::test]
async fn dictation_finished_says_how_the_recording_was_ended() {
    let rig = rig(
        FakeSttSource::new(&["깃헙에", "올렸어", "깃헙에", "올렸어", "깃헙에", "올렸어"]),
        FakeOutput::new(vec![slack(), slack(), slack(), slack(), slack(), slack()]),
    );
    let styles = || {
        rig.ui
            .finished
            .lock()
            .unwrap()
            .iter()
            .map(|f| f.record_style)
            .collect::<Vec<_>>()
    };

    assert!(rig.dictation.handle(&record(CommandKind::Start)).is_none());
    let held = HotkeyCommand {
        held: true,
        ..record(CommandKind::Stop)
    };
    rig.dictation.handle(&held).unwrap().await.unwrap();
    rig.dictate().await;
    rig.retry().unwrap().await.unwrap();
    assert_eq!(
        styles(),
        [Some(RecordStyle::Held), Some(RecordStyle::Tapped), None]
    );
}

// --- 끊긴 녹음·STT 시간 제한·기본 프로필 (결정 6·7) ---------------------------------------------

fn stt_params(row: &talkloft_store::Utterance) -> serde_json::Value {
    serde_json::from_str(row.fields.stt_params_json.as_ref().unwrap()).unwrap()
}

/// 결정 6: 녹음 중 오디오가 끊겨도 성공한 조각이 있으면 그 텍스트로 치환·입력까지 간다.
#[tokio::test]
async fn audio_cut_mid_recording_inserts_the_chunks_already_transcribed() {
    let rig = rig(
        FakeSttSource::new(&["깃헙에", "올렸어"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    rig.recorder.cut.store(true, Ordering::SeqCst);
    let done = rig.dictate().await;

    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec!["GitHub에 올렸어"]);
    let row = rig.row(&done.id);
    assert_eq!(final_text(&row).as_deref(), Some("GitHub에 올렸어"));
    assert_eq!(row.fields.chunk_count, Some(2));
    assert_eq!(stt_params(&row)["audio_error"]["kind"], "stream");
}

/// 결정 6: 끊긴 녹음의 받은 조각이 모두 무음이면 무음과 같다 — `empty` 로 남기고 아무것도 입력하지 않는다.
#[tokio::test]
async fn audio_cut_with_only_silent_chunks_is_empty() {
    let rig = rig(
        FakeSttSource::new(&["", " "]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    rig.recorder.cut.store(true, Ordering::SeqCst);
    let done = rig.dictate().await;

    assert_eq!(done.status, UtteranceStatus::Empty);
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.output.clipboard.lock().unwrap().is_empty());
    let row = rig.row(&done.id);
    assert_eq!(row.fields.status, UtteranceStatus::Empty);
    assert_eq!(final_text(&row), None);
    assert_eq!(row.fields.chunk_count, Some(2));
    assert_eq!(stt_params(&row)["audio_error"]["kind"], "stream");
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Notice {
            notice: Notice::NothingHeard,
            earlier: false,
        })
    );
}

/// 결정 6: 끊긴 녹음이어도 한 조각이라도 STT 가 실패하면 발화 전체를 입력하지 않는다.
#[tokio::test]
async fn audio_cut_with_a_failed_chunk_inserts_nothing() {
    let mut stt = FakeSttSource::new(&["깃헙에", "올렸어"]);
    stt.fail_at = Mutex::new(Some(1));
    let rig = rig(stt, FakeOutput::new(vec![slack(), slack()]));
    rig.recorder.cut.store(true, Ordering::SeqCst);
    let done = rig.dictate().await;

    assert_eq!(done.status, UtteranceStatus::Failed);
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.output.clipboard.lock().unwrap().is_empty());
    assert_eq!(final_text(&rig.row(&done.id)), None);
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Notice {
            notice: Notice::TranscriptionFailed,
            earlier: false,
        })
    );
}

/// 결정 7: 멈춘 STT 는 `stt.providers.<id>.timeout_ms` 뒤에 끊긴다. 제공자가 하나뿐이라 다음 칸이 없어 실패로 끝난다.
#[tokio::test]
async fn stuck_stt_gives_up_after_the_configured_timeout() {
    let mut stt = FakeSttSource::new(&["안녕"]);
    stt.hang = true;
    let rig = rig_with(stt, FakeOutput::new(vec![slack(), slack()]), |dir| {
        let path = dir.join("config.yaml");
        let text = fs::read_to_string(&path).unwrap().replacen(
            "      device: auto                    # auto | gpu | cpu\n",
            "      device: auto                    # auto | gpu | cpu\n      timeout_ms: 50\n",
            1,
        );
        assert!(text.contains("timeout_ms: 50"));
        fs::write(&path, text).unwrap();
    });
    let done = tokio::time::timeout(Duration::from_secs(10), rig.dictate())
        .await
        .expect("the configured STT timeout ends the utterance");

    assert_eq!(done.status, UtteranceStatus::Failed);
    assert!(rig.output.pasted_texts().is_empty());
    let attempts = &stt_params(&rig.row(&done.id))["failed_attempts"];
    assert_eq!(attempts[0]["provider"], "local");
    assert_eq!(attempts[0]["outcome"], "timeout");
}

/// 결정 7: `default` 가 없으면 맞는 앱이 없는 발화는 프로필 없이 `config.yaml` 기본값으로 입력한다. 목록의 첫 프로필
/// (`ai_coding`)의 출력 설정이 다른 앱에 쓰이지 않는다.
#[tokio::test]
async fn without_a_default_profile_other_apps_do_not_get_the_first_profile() {
    for edit in [
        // `default` 를 지웠다.
        (
            "default: messenger         # 전용 단축키도 아니고 앱 매칭도 안 될 때\n",
            "",
        ),
        // `default` 가 꺼진 프로필을 가리킨다.
        (
            "    llm: { style: casual }",
            "    llm: { style: casual }\n    enabled: false",
        ),
    ] {
        let rig = rig_with(
            FakeSttSource::new(&["보낼게"]),
            FakeOutput::new(vec![app("com.example.Unknown", 303)]),
            |dir| {
                let path = dir.join("profiles.yaml");
                let original = fs::read_to_string(&path).unwrap();
                // 첫 프로필의 출력 설정이 새면 Enter 가 눌린다.
                let text = original.replacen(edit.0, edit.1, 1).replacen(
                    "      press_enter: false",
                    "      press_enter: true",
                    1,
                );
                assert_ne!(text, original);
                assert!(text.contains("press_enter: true"));
                fs::write(&path, text).unwrap();
            },
        );
        let done = rig.dictate().await;

        assert_eq!(done.status, UtteranceStatus::Inserted, "{edit:?}");
        let pasted = rig.output.pasted.lock().unwrap().clone();
        assert_eq!(pasted.len(), 1);
        assert!(!pasted[0].1.paste.press_enter, "{edit:?}");
        assert_eq!(rig.row(&done.id).fields.profile_id, None, "{edit:?}");
    }
}

// --- LLM 정리 -----------------------------------------------------------------------------

/// 사전 치환 뒤 다섯 단어: 프로필 기본 `skip_llm_max_words`(4)를 넘어 LLM 을 부른다.
const LONG_WORDS: [&str; 2] = ["깃헙에 코드를", "올렸어 확인해 줄래"];
const LONG_REPLACED: &str = "GitHub에 코드를 올렸어 확인해 줄래";
const CLEANED: &str = "GitHub에 코드를 올렸어. 확인해 줄래?";

/// 처리 중 알약의 단계를 보낸 차례대로: `transcribing`, `cleaning`(LLM 없음), `cleaning:<제공자>`,
/// `loading:<제공자>`(준비 운전을 기다림). 단계 수가 늘 [`crate::events::PROCESSING_STAGES`] 인지도 본다.
fn processing_stages(rig: &Rig) -> Vec<String> {
    rig.ui
        .pills
        .lock()
        .unwrap()
        .iter()
        .filter_map(|p| match p {
            PillState::Processing { stage, stages, .. } => {
                assert_eq!(*stages, crate::events::PROCESSING_STAGES);
                Some(stage_label(stage))
            }
            _ => None,
        })
        .collect()
}

fn stage_label(stage: &PillStage) -> String {
    match stage {
        PillStage::Transcribing => "transcribing".into(),
        PillStage::Relay { loading_model } => {
            if *loading_model {
                "relay:loading".into()
            } else {
                "relay".into()
            }
        }
        PillStage::Cleaning { llm: None, .. } => "cleaning".into(),
        PillStage::Cleaning {
            llm: Some(llm),
            loading_model,
        } => format!(
            "{}:{}",
            if *loading_model {
                "loading"
            } else {
                "cleaning"
            },
            llm.provider
        ),
    }
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// 기록의 `llm_attempts_json` 을 `제공자:결과` 목록으로.
fn attempts(row: &talkloft_store::Utterance) -> Vec<String> {
    let json = row
        .fields
        .llm_attempts_json
        .as_ref()
        .expect("llm_attempts_json");
    let value: serde_json::Value = serde_json::from_str(json.expose()).unwrap();
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            format!(
                "{}:{}",
                a["provider"].as_str().unwrap(),
                a["outcome"].as_str().unwrap()
            )
        })
        .collect()
}

#[tokio::test]
async fn cleaned_text_is_inserted_and_traced() {
    let rig = rig(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let llm = FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED)]);
    rig.llm.set(Arc::clone(&llm));

    let done = rig.dictate().await;

    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    // 정리기는 사전 치환 결과를 태그로 감싸 보낸다(cleanup-prompt.md 「요청 구성」).
    assert_eq!(
        llm.last_user.lock().unwrap().as_deref(),
        Some(format!("<TRANSCRIPT>{LONG_REPLACED}</TRANSCRIPT>").as_str())
    );
    // 체인은 녹음을 시작할 때 고른 프로필로 만든다.
    assert_eq!(
        *rig.llm.asked.lock().unwrap(),
        vec![Some("messenger".to_owned())]
    );

    let row = rig.row(&done.id);
    assert_eq!(final_text(&row).as_deref(), Some(CLEANED));
    assert_eq!(
        row.fields.replaced_text.as_ref().map(|t| t.expose()),
        Some(LONG_REPLACED)
    );
    assert_eq!(row.fields.llm_provider.as_deref(), Some("anthropic-fast"));
    assert_eq!(
        row.fields.llm_model.as_deref(),
        Some("anthropic-fast-model")
    );
    assert_eq!(row.fields.llm_skipped_reason, None);
    assert!(row.fields.llm_ms.is_some());
    assert_eq!(
        row.fields.llm_raw_output.as_ref().map(|t| t.expose()),
        Some(CLEANED)
    );
    assert!(row.fields.guard_json.is_some());
    // 프롬프트 버전은 발화보다 먼저 저장되고, 사용자 층이 없으면 앱 내장 층의 버전이다.
    let version_id = row
        .fields
        .prompt_version_id
        .clone()
        .expect("prompt version");
    let version = rig
        .store
        .lock()
        .unwrap()
        .get_prompt_version(&version_id)
        .unwrap()
        .expect("prompt_version row");
    assert_eq!(version.source, PromptVersionSource::AppUpdate);
    assert_eq!(version.base_version, talkloft_core::BASE_PROMPT_VERSION);
    assert!(
        version
            .system_text
            .expose()
            .contains("<SYSTEM_INSTRUCTIONS>")
    );

    // 알약: 키를 떼면 「받아쓰는 중」, 받아쓰기가 끝나면 「정리 중」, LLM 을 부르면 그 제공자를 보이고 끝나면 닫는다.
    assert_eq!(
        processing_stages(&rig),
        strings(&["transcribing", "cleaning", "cleaning:anthropic-fast"])
    );
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Hidden)
    );
}

/// 정리 단계의 LLM 칸에는 그 제공자 설정의 `model` 이 실린다(알약의 「정리 중 · <모델 표시 이름>」). 체인이 다음 칸으로
/// 넘어가면 그 칸의 모델이다.
#[tokio::test]
async fn the_cleaning_stage_carries_the_model_of_the_provider_it_calls() {
    let rig = rig(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack(), slack()]),
    );
    rig.llm.set(FakeLlm::new(
        "anthropic-fast",
        vec![llm_err(ProviderError::unavailable("http 503"))],
    ));
    rig.llm.set(FakeLlm::new("local", vec![llm_ok(CLEANED)]));

    rig.dictate().await;

    let shown: Vec<PillLlm> = rig
        .ui
        .pills
        .lock()
        .unwrap()
        .iter()
        .filter_map(|p| match p {
            PillState::Processing {
                stage: PillStage::Cleaning { llm: Some(llm), .. },
                ..
            } => Some(llm.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        shown,
        vec![
            PillLlm {
                provider: "anthropic-fast".into(),
                model: Some("claude-haiku-5-5".into()),
            },
            PillLlm {
                provider: "local".into(),
                model: Some("gemma4:e4b".into()),
            },
        ]
    );
}

/// 받아쓴 것이 없거나 받아쓰지 못한 발화는 정리 단계로 넘어가지 않고 알림으로 바뀐다.
#[tokio::test]
async fn an_utterance_with_nothing_to_insert_never_reaches_the_cleaning_stage() {
    let rig = rig(
        FakeSttSource::new(&["", " "]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    rig.dictate().await;
    assert_eq!(processing_stages(&rig), strings(&["transcribing"]));
}

#[tokio::test]
async fn a_failed_provider_falls_back_to_the_next_and_the_pill_follows() {
    let rig = rig(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let first = FakeLlm::new(
        "anthropic-fast",
        vec![llm_err(ProviderError::unavailable("http 503"))],
    );
    let second = FakeLlm::new("local", vec![llm_ok(CLEANED)]);
    rig.llm.set(Arc::clone(&first));
    rig.llm.set(Arc::clone(&second));

    let done = rig.dictate().await;

    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    assert_eq!((first.calls(), second.calls()), (1, 1));
    let row = rig.row(&done.id);
    assert_eq!(row.fields.llm_provider.as_deref(), Some("local"));
    let tried = attempts(&row);
    assert_eq!(tried, vec!["anthropic-fast:unavailable", "local:ok"]);
    assert_eq!(
        processing_stages(&rig),
        strings(&[
            "transcribing",
            "cleaning",
            "cleaning:anthropic-fast",
            "cleaning:local"
        ])
    );
}

/// 출력 검사에 걸린 응답(답변을 덧붙여 길이 비율 2.0 을 넘음)은 입력하지 않고, 체인이 모두 실패하면 사전 치환 결과를
/// 입력한다.
#[tokio::test]
async fn when_every_provider_fails_the_replaced_text_is_inserted() {
    let rig = rig(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let answer = "GitHub에 코드를 올렸어 확인해 줄래? 네, 확인해 보니 코드에는 문제가 없고 테스트도 모두 통과합니다. 바로 병합해도 됩니다.";
    rig.llm
        .set(FakeLlm::new("anthropic-fast", vec![llm_ok(answer)]));
    rig.llm.set(FakeLlm::new(
        "local",
        vec![llm_err(ProviderError::unavailable("connection refused"))],
    ));

    let done = rig.dictate().await;

    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![LONG_REPLACED]);
    let row = rig.row(&done.id);
    assert_eq!(final_text(&row).as_deref(), Some(LONG_REPLACED));
    assert_eq!(row.fields.llm_provider, None);
    assert_eq!(
        row.fields.llm_skipped_reason.as_deref(),
        Some("fallback_unavailable")
    );
    // 걸린 응답은 기록의 원본 응답 칸에만 남는다.
    assert_eq!(
        row.fields.llm_raw_output.as_ref().map(|t| t.expose()),
        Some(answer)
    );
    let tried = attempts(&row);
    assert_eq!(
        tried,
        vec!["anthropic-fast:invalid_output", "local:unavailable"]
    );
}

#[tokio::test]
async fn a_short_utterance_skips_the_llm() {
    let rig = rig(
        FakeSttSource::new(&["깃헙에", "올렸어"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let llm = FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED)]);
    rig.llm.set(Arc::clone(&llm));

    let done = rig.dictate().await;

    assert_eq!(rig.output.pasted_texts(), vec!["GitHub에 올렸어"]);
    assert_eq!(llm.calls(), 0);
    let row = rig.row(&done.id);
    assert_eq!(
        row.fields.llm_skipped_reason.as_deref(),
        Some("short_utterance")
    );
    assert_eq!(row.fields.prompt_version_id, None);
    // LLM 을 부르지 않아도 정리 단계(사전 치환·입력)를 지나 진행선을 끝까지 채운다.
    assert_eq!(
        processing_stages(&rig),
        strings(&["transcribing", "cleaning"])
    );
}

#[tokio::test]
async fn a_profile_with_llm_disabled_never_calls_the_llm() {
    let rig = rig_with(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack(), slack()]),
        |dir| {
            let path = dir.join("profiles.yaml");
            let original = fs::read_to_string(&path).unwrap();
            let text = original.replacen(
                "    llm: { style: casual }",
                "    llm: { style: casual, enabled: false }",
                1,
            );
            assert_ne!(text, original);
            fs::write(&path, text).unwrap();
        },
    );
    let llm = FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED)]);
    rig.llm.set(Arc::clone(&llm));

    let done = rig.dictate().await;

    assert_eq!(rig.output.pasted_texts(), vec![LONG_REPLACED]);
    assert_eq!(llm.calls(), 0);
    assert_eq!(
        rig.row(&done.id).fields.llm_skipped_reason.as_deref(),
        Some("disabled")
    );
    assert_eq!(
        processing_stages(&rig),
        strings(&["transcribing", "cleaning"])
    );
}

#[tokio::test]
async fn cancel_during_cleanup_inputs_nothing() {
    let rig = rig(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let llm = FakeLlm::new(
        "anthropic-fast",
        vec![LlmStep {
            delay: Duration::from_secs(30),
            result: Ok(CLEANED),
        }],
    );
    rig.llm.set(Arc::clone(&llm));
    rig.dictation.handle(&record(CommandKind::Start));
    let processing = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while llm.calls() == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the llm is called after the tail transcription");
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));

    // 제공자 시간 제한(기본 2초)보다 짧게 기다린다. 취소가 LLM 단계에 닿지 않으면 시간 제한으로 끝나 여기서 걸린다.
    let done = tokio::time::timeout(Duration::from_millis(500), processing)
        .await
        .expect("cancel stops the llm call before the provider timeout")
        .unwrap();

    assert_eq!(done.status, UtteranceStatus::Cancelled);
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.output.clipboard.lock().unwrap().is_empty());
    // 체인은 그 칸에서 취소로 멈췄다. 다음 칸으로 넘어가거나 시간 제한으로 끝나지 않았다.
    assert_eq!(
        attempts(&rig.row(&done.id)),
        vec!["anthropic-fast:cancelled"]
    );
    // 제공자에게 넘긴 토큰도 켜졌다(HTTP 요청을 버린다).
    assert!(
        llm.token
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(CancelToken::is_cancelled)
    );
    let row = rig.row(&done.id);
    assert_eq!(row.fields.status, UtteranceStatus::Cancelled);
    assert_eq!(final_text(&row), None);
    assert_eq!(
        rig.hotkeys.busy.lock().unwrap().last(),
        Some(&HotkeyBusy::Idle)
    );
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Hidden)
    );
}

#[tokio::test]
async fn retry_last_cleans_the_reprocessed_text() {
    let rig = rig(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack()]),
    );
    let llm = FakeLlm::new(
        "anthropic-fast",
        vec![
            llm_ok(CLEANED),
            llm_ok("GitHub에 코드를 올렸어. 확인해 줄래!"),
        ],
    );
    rig.llm.set(Arc::clone(&llm));
    rig.dictate().await;

    let retried = rig.retry().expect("retry starts processing").await.unwrap();

    assert_eq!(
        rig.output.pasted_texts(),
        vec![CLEANED, "GitHub에 코드를 올렸어. 확인해 줄래!"]
    );
    assert_eq!(llm.calls(), 2);
    let row = rig.row(&retried.id);
    assert_eq!(row.fields.llm_provider.as_deref(), Some("anthropic-fast"));
    assert!(row.fields.prompt_version_id.is_some());
    assert_eq!(
        processing_stages(&rig),
        strings(&[
            "transcribing",
            "cleaning",
            "cleaning:anthropic-fast",
            "transcribing",
            "cleaning",
            "cleaning:anthropic-fast"
        ])
    );
}

/// 다음 녹음이 시작된 뒤에 앞 발화의 LLM 칸이 시작돼도 알약은 녹음을 보인다.
#[tokio::test]
async fn the_provider_is_not_shown_over_the_next_recording() {
    let mut stt = FakeSttSource::new(&LONG_WORDS);
    stt.delay = Duration::from_millis(200);
    let rig = rig(stt, FakeOutput::new(vec![slack()]));
    let llm = FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED)]);
    rig.llm.set(Arc::clone(&llm));
    rig.dictation.handle(&record(CommandKind::Start));
    let first = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
    // 앞 발화의 꼬리 전사가 끝나기 전에 다음 녹음을 시작한다.
    rig.dictation.handle(&record(CommandKind::Start));
    assert!(rig.dictation.is_recording());

    first.await.unwrap();

    assert_eq!(llm.calls(), 1);
    assert!(
        matches!(
            rig.ui.pills.lock().unwrap().last(),
            Some(PillState::Recording { .. })
        ),
        "{:?}",
        rig.ui.pills.lock().unwrap()
    );
    // 앞 발화의 정리 단계는 녹음 표시를 덮지 않는다.
    assert_eq!(processing_stages(&rig), strings(&["transcribing"]));
}

/// 프로필 없이 녹음해도(hotkeys-profiles.md 「어떤 프로필을 쓰나」) `llm.chain` 과 기본 스타일로 정리한다.
#[tokio::test]
async fn without_a_profile_the_default_chain_cleans() {
    let rig = rig_with(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![app("com.example.Unknown", 303)]),
        |dir| {
            let path = dir.join("profiles.yaml");
            let original = fs::read_to_string(&path).unwrap();
            let text = original.replacen(
                "default: messenger         # 전용 단축키도 아니고 앱 매칭도 안 될 때\n",
                "",
                1,
            );
            assert_ne!(text, original);
            fs::write(&path, text).unwrap();
        },
    );
    let llm = FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED)]);
    rig.llm.set(Arc::clone(&llm));

    let done = rig.dictate().await;

    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    assert_eq!(*rig.llm.asked.lock().unwrap(), vec![None]);
    let row = rig.row(&done.id);
    assert_eq!(row.fields.profile_id, None);
    assert_eq!(row.fields.llm_provider.as_deref(), Some("anthropic-fast"));
}

/// 사용자 층(공통 지침)이 있으면 프롬프트 버전은 사용자가 고친 것으로 남는다.
#[tokio::test]
async fn a_user_prompt_layer_is_recorded_as_a_user_edit() {
    let rig = rig_with(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack(), slack()]),
        |dir| {
            fs::create_dir_all(dir.join("prompts")).unwrap();
            fs::write(dir.join("prompts/rules.md"), "Keep emoji as spoken.\n").unwrap();
        },
    );
    rig.llm
        .set(FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED)]));

    let done = rig.dictate().await;

    let version_id = rig.row(&done.id).fields.prompt_version_id.unwrap();
    let version = rig
        .store
        .lock()
        .unwrap()
        .get_prompt_version(&version_id)
        .unwrap()
        .unwrap();
    assert_eq!(version.source, PromptVersionSource::UserEdit);
    assert!(
        version
            .system_text
            .expose()
            .contains("Keep emoji as spoken.")
    );
}

/// 설정의 실제 제공자로: 키가 없는 Anthropic 은 요청 없이 넘어가고, 꺼진 로컬 서버는 연결이 거부돼 넘어가 사전 치환
/// 결과가 발화 예산 안에 입력된다.
#[tokio::test]
async fn unusable_real_providers_fall_back_to_the_replaced_text_within_the_budget() {
    // 비어 있는 루프백 포트. 묶었다가 놓으면 그 포트로의 연결은 거부된다.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let rig = rig_with(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack(), slack()]),
        |dir| {
            let path = dir.join("config.yaml");
            let original = fs::read_to_string(&path).unwrap();
            let text = original.replacen(
                "http://localhost:11434/v1",
                &format!("http://127.0.0.1:{port}/v1"),
                1,
            );
            assert_ne!(text, original);
            fs::write(&path, text).unwrap();
        },
    );
    rig.llm.real.store(true, Ordering::SeqCst);
    let budget_ms = u64::from(rig.assembly.lock().unwrap().config().config.llm.budget_ms);

    let done = rig.dictate().await;

    assert_eq!(rig.output.pasted_texts(), vec![LONG_REPLACED]);
    let row = rig.row(&done.id);
    let outcomes = attempts(&row);
    assert_eq!(outcomes, vec!["anthropic-fast:auth", "local:unavailable"]);
    assert_eq!(
        row.fields.llm_skipped_reason.as_deref(),
        Some("fallback_unavailable")
    );
    // 키 없는 제공자는 요청을 만들지 않아 보낸 매개변수가 없다.
    let params: serde_json::Value =
        serde_json::from_str(row.fields.llm_params_json.as_deref().unwrap()).unwrap();
    let sent: Vec<&str> = params
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["provider"].as_str().unwrap())
        .collect();
    assert_eq!(sent, vec!["local"]);
    let llm_ms = u64::try_from(row.fields.llm_ms.unwrap()).unwrap();
    assert!(llm_ms <= budget_ms, "llm_ms {llm_ms} > budget {budget_ms}");
}

/// 제공자가 답하지 않아도 발화 예산(`llm.budget_ms`)이 끝나면 사전 치환 결과를 입력한다.
#[tokio::test]
async fn a_hanging_chain_gives_up_at_the_utterance_budget() {
    let rig = rig_with(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack(), slack()]),
        |dir| {
            let path = dir.join("config.yaml");
            let original = fs::read_to_string(&path).unwrap();
            let text = original.replacen("budget_ms: 3500", "budget_ms: 300", 1);
            assert_ne!(text, original);
            fs::write(&path, text).unwrap();
        },
    );
    for id in ["anthropic-fast", "local"] {
        rig.llm.set(FakeLlm::new(
            id,
            vec![LlmStep {
                delay: Duration::from_secs(30),
                result: Ok(CLEANED),
            }],
        ));
    }

    let done = tokio::time::timeout(Duration::from_secs(5), rig.dictate())
        .await
        .expect("the budget ends the chain");

    assert_eq!(rig.output.pasted_texts(), vec![LONG_REPLACED]);
    let row = rig.row(&done.id);
    assert_eq!(
        row.fields.llm_skipped_reason.as_deref(),
        Some("fallback_budget")
    );
    let outcomes = attempts(&row);
    assert_eq!(
        outcomes,
        vec!["anthropic-fast:timeout", "local:skipped_budget"]
    );
    let latency = row.fields.latency_ms.unwrap();
    assert!(latency < 2000, "latency_ms {latency}");
}

// --- 준비 운전을 기다림 (D-60) -------------------------------------------------------------

/// 발화 예산을 300ms 로 줄인 리그. 체인 맨 앞(`anthropic-fast`)의 준비 운전이 도는 것으로 둔다. 돌려주는 토큰은
/// (끝남, 끊김)이다.
fn warming_rig() -> (Rig, Arc<FakeLlm>, CancelToken, CancelToken) {
    let rig = rig_with(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack(), slack()]),
        |dir| {
            let path = dir.join("config.yaml");
            let original = fs::read_to_string(&path).unwrap();
            let text = original.replacen("budget_ms: 3500", "budget_ms: 300", 1);
            assert_ne!(text, original);
            fs::write(&path, text).unwrap();
        },
    );
    let llm = FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED)]);
    rig.llm.set(Arc::clone(&llm));
    let (done, abort) = (CancelToken::new(), CancelToken::new());
    rig.llm.warm_ups.lock().unwrap().insert(
        "anthropic-fast".into(),
        WarmUpRunning::new(done.clone(), abort.clone()),
    );
    (rig, llm, done, abort)
}

async fn until(what: &str, check: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !check() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what}"));
}

/// 체인 맨 앞의 준비 운전이 돌고 있으면 정리는 그것이 끝날 때까지 보내지 않고, 알약은 「모델을 올리는 중」이다.
/// 기다린 시간(예산 300ms 보다 긴 600ms)은 예산에 들어가지 않아 끝난 뒤 정리된 텍스트가 들어간다.
#[tokio::test]
async fn cleanup_waits_for_the_warm_up_outside_the_budget() {
    let (rig, llm, done, abort) = warming_rig();
    rig.dictation.handle(&record(CommandKind::Start));
    let processing = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
    until("the pill shows the model loading", || {
        processing_stages(&rig).contains(&"loading:anthropic-fast".to_owned())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(llm.calls(), 0, "준비 운전이 끝나기 전에는 보내지 않는다");
    assert!(!processing.is_finished());

    done.cancel();
    let finished = tokio::time::timeout(Duration::from_secs(5), processing)
        .await
        .expect("준비 운전이 끝나면 정리한다")
        .unwrap();

    assert_eq!(finished.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    let row = rig.row(&finished.id);
    assert_eq!(attempts(&row), vec!["anthropic-fast:ok"]);
    assert_eq!(row.fields.llm_provider.as_deref(), Some("anthropic-fast"));
    assert_eq!(
        processing_stages(&rig),
        strings(&[
            "transcribing",
            "cleaning",
            "loading:anthropic-fast",
            "cleaning:anthropic-fast"
        ])
    );
    assert!(!abort.is_cancelled(), "끝까지 기다렸으면 끊지 않는다");
}

/// 기다리는 동안 전역 `cancel` 은 그 발화를 취소하고(입력 없음), 정리 요청을 보내지 않으며 준비 운전도 끊는다.
#[tokio::test]
async fn cancel_while_waiting_for_the_warm_up_cancels_the_utterance() {
    let (rig, llm, _done, abort) = warming_rig();
    rig.dictation.handle(&record(CommandKind::Start));
    let processing = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
    until("the pill shows the model loading", || {
        processing_stages(&rig)
            .iter()
            .any(|s| s.starts_with("loading:"))
    })
    .await;

    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    let finished = tokio::time::timeout(Duration::from_secs(5), processing)
        .await
        .expect("취소하면 기다림을 멈춘다")
        .unwrap();

    assert_eq!(finished.status, UtteranceStatus::Cancelled);
    assert_eq!(llm.calls(), 0);
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.output.clipboard.lock().unwrap().is_empty());
    assert!(abort.is_cancelled(), "기다리던 준비 운전을 끊는다");
}

/// 준비 운전이 이미 끝났으면(실패로 끝난 경우도 같다) 기다리지 않고 알약도 평소와 같다.
#[tokio::test]
async fn a_finished_warm_up_is_not_waited_for() {
    let (rig, llm, done, _abort) = warming_rig();
    done.cancel();
    let finished = tokio::time::timeout(Duration::from_secs(5), rig.dictate())
        .await
        .unwrap();
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    assert_eq!(llm.calls(), 1);
    assert_eq!(finished.status, UtteranceStatus::Inserted);
    assert_eq!(
        processing_stages(&rig),
        strings(&["transcribing", "cleaning", "cleaning:anthropic-fast"])
    );
}

/// 발화 예산을 300ms 로 줄이고 STT 조각 하나에 200ms 가 걸리게 한 리그. 조각 둘을 전사하는 데 예산보다 오래 걸린다.
fn slow_stt_rig() -> Rig {
    let mut stt = FakeSttSource::new(&LONG_WORDS);
    stt.delay = Duration::from_millis(200);
    let rig = rig_with(stt, FakeOutput::new(vec![slack()]), |dir| {
        let path = dir.join("config.yaml");
        let original = fs::read_to_string(&path).unwrap();
        let text = original.replacen("budget_ms: 3500", "budget_ms: 300", 1);
        assert_ne!(text, original);
        fs::write(&path, text).unwrap();
    });
    rig.llm
        .set(FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED)]));
    rig
}

/// 키를 뗀 발화의 LLM 예산은 키를 뗀 시각부터다(providers.md 「체인과 폴백」). 꼬리 전사가 예산을 다 쓰면 정리 없이
/// 사전 치환 결과를 입력한다.
#[tokio::test]
async fn a_dictation_budget_still_starts_at_key_release() {
    let rig = slow_stt_rig();

    let done = rig.dictate().await;

    assert_eq!(rig.output.pasted_texts(), vec![LONG_REPLACED]);
    let row = rig.row(&done.id);
    assert_eq!(
        row.fields.llm_skipped_reason.as_deref(),
        Some("fallback_budget")
    );
    assert_eq!(
        attempts(&row),
        vec!["anthropic-fast:skipped_budget", "local:skipped_budget"]
    );
}

/// `retry_last` 는 녹음 전체를 다시 전사하므로 LLM 예산을 다시 전사가 끝난 때부터 잰다. 예산보다 오래 걸린 다시 전사
/// 뒤에도 정리한다. 지연(`latency_ms`)은 그대로 누른 때부터다.
#[tokio::test]
async fn a_long_retranscription_still_gets_cleaned() {
    let rig = slow_stt_rig();
    rig.dictate().await;

    let retried = rig.retry().expect("retry starts processing").await.unwrap();

    assert_eq!(rig.output.pasted_texts(), vec![LONG_REPLACED, CLEANED]);
    let row = rig.row(&retried.id);
    assert_eq!(row.fields.llm_provider.as_deref(), Some("anthropic-fast"));
    assert_eq!(row.fields.llm_skipped_reason, None);
    let stt_ms = row.fields.stt_tail_ms.unwrap();
    let latency = row.fields.latency_ms.unwrap();
    assert!(stt_ms >= 300, "stt_tail_ms {stt_ms}");
    assert!(
        latency >= stt_ms,
        "latency_ms {latency} < stt_tail_ms {stt_ms}"
    );
}

/// 녹음 중에 설정이 바뀌어도(체인에서 첫 제공자를 빼고 프로필의 정리를 끔) 이 발화는 녹음을 시작할 때의 체인·프로필로
/// 정리한다(providers.md 「동시성과 취소」). 다음 발화부터 새 설정을 쓴다.
#[tokio::test]
async fn a_reload_during_recording_does_not_change_the_cleanup() {
    let rig = rig(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack()]),
    );
    let first = FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED)]);
    let second = FakeLlm::new("local", vec![llm_ok("로컬이 정리한 문장 하나 둘 셋.")]);
    rig.llm.set(Arc::clone(&first));
    rig.llm.set(Arc::clone(&second));

    rig.dictation.handle(&record(CommandKind::Start));
    rig.reload(|dir| {
        let edit = |file: &str, from: &str, to: &str| {
            let path = dir.join(file);
            let original = fs::read_to_string(&path).unwrap();
            let text = original.replacen(from, to, 1);
            assert_ne!(text, original, "{file}");
            fs::write(&path, text).unwrap();
        };
        edit(
            "config.yaml",
            "  chain: [anthropic-fast, local]",
            "  chain: [local]",
        );
        edit(
            "profiles.yaml",
            "    llm: { style: casual }",
            "    llm: { style: casual, enabled: false }",
        );
    });
    let done = rig
        .dictation
        .handle(&record(CommandKind::Stop))
        .unwrap()
        .await
        .unwrap();

    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    assert_eq!((first.calls(), second.calls()), (1, 0));
    let row = rig.row(&done.id);
    assert_eq!(row.fields.llm_provider.as_deref(), Some("anthropic-fast"));
    assert_eq!(row.fields.llm_skipped_reason, None);

    // 다음 발화는 바뀐 설정(정리 끔)을 쓴다.
    let next = rig.dictate().await;
    assert_eq!(
        rig.row(&next.id).fields.llm_skipped_reason.as_deref(),
        Some("disabled")
    );
    assert_eq!(first.calls(), 1);
}

// --- 미리보기 (floating-ui.md 「입력 방식」·「미리보기 패널」, D-51·D-52) -----------------------

/// 메신저 프로필(Slack)의 입력 방식을 바꾼다.
fn messenger_mode(mode: &str) -> impl FnOnce(&std::path::Path) {
    let mode = mode.to_owned();
    move |dir| {
        let path = dir.join("profiles.yaml");
        let text = fs::read_to_string(&path).unwrap().replace(
            "    llm: { style: casual }",
            &format!("    llm: {{ style: casual }}\n    output: {{ mode: {mode} }}"),
        );
        fs::write(&path, text).unwrap();
    }
}

fn preview_rig(mode: &str, focus: Vec<FocusedApp>) -> Rig {
    let rig = rig_with(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(focus),
        messenger_mode(mode),
    );
    rig.llm
        .set(FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED)]));
    rig
}

impl Rig {
    /// 녹음 단축키를 누르고 떼서 처리를 시작한다. 처리 작업을 돌려준다(미리보기면 결정을 기다린다).
    fn speak(&self) -> JoinHandle<Processed> {
        assert!(self.dictation.handle(&record(CommandKind::Start)).is_none());
        self.dictation
            .handle(&record(CommandKind::Stop))
            .expect("stop starts processing")
    }

    /// 미리보기 패널이 뜰 때까지 기다린다.
    async fn wait_preview(&self) -> PreviewView {
        for _ in 0..400 {
            if let Ok(view) = self.dictation.preview_view() {
                return view;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("preview did not open");
    }

    /// 에디터가 지금 보낼 글. 받은 결과를 모두 적용했고 손대지 않은 상태다.
    fn copy(&self) -> PreviewSync {
        let state = self.dictation.lock();
        let open = state.preview.as_ref().expect("the panel is open");
        PreviewSync {
            utterance_id: open.id.to_string(),
            revision: open.draft.revision + 1,
            text: open.draft.text.expose().clone(),
            from: open.draft.selection.from,
            to: open.draft.selection.to,
            head: open.draft.head,
            result: u32::try_from(open.draft.result).unwrap(),
            ops: open.draft.ops.clone(),
            locked: false,
            seq: open.outcome.as_ref().map_or(0, |outcome| outcome.seq),
        }
    }

    /// 글을 통째로 고쳐 친다. 커서는 글 끝에 있다.
    fn type_text(&self, text: &str) {
        let end = u32::try_from(text.encode_utf16().count()).unwrap();
        let mut sync = self.copy();
        if sync.ops.last() != Some(&EditOpKind::Edit) {
            sync.ops.push(EditOpKind::Edit);
        }
        self.dictation
            .preview_sync(PreviewSync {
                text: text.into(),
                from: end,
                to: end,
                head: end,
                ..sync
            })
            .unwrap();
    }

    /// 글에서 `part` 를 고른다. 빈 글이면 선택을 풀고 커서를 글 앞에 둔다.
    fn select(&self, part: &str) {
        let sync = self.copy();
        let units = |text: &str| u32::try_from(text.encode_utf16().count()).unwrap();
        let from = units(&sync.text[..sync.text.find(part).expect("the part is in the text")]);
        let to = from + units(part);
        self.dictation
            .preview_sync(PreviewSync {
                from,
                to,
                head: to,
                ..sync
            })
            .unwrap();
    }

    /// 화면이 에디터를 잠그고 마지막 글을 보낸다.
    fn lock_editor(&self) {
        let locked = PreviewSync {
            locked: true,
            ..self.copy()
        };
        self.dictation.preview_sync(locked).unwrap();
    }

    fn submit(
        &self,
        enter: bool,
        target: Option<PreviewTarget>,
    ) -> Result<PreviewSubmit, PreviewError> {
        self.dictation.preview_submit(self.copy(), enter, target)
    }

    /// 녹음 단축키로 `words` 를 말해 글을 고치고 끝나기를 기다린다.
    async fn say(&self, words: &'static str) -> PreviewView {
        *self.stt.words.lock().unwrap() = vec![words];
        self.start_recording();
        self.lock_editor();
        self.dictation.handle(&record(CommandKind::Stop));
        self.wait_idle().await
    }

    fn corrections(&self, id: &UtteranceId) -> Vec<talkloft_store::Correction> {
        let store = self.store.lock().unwrap();
        store.latest_correction(id).unwrap().into_iter().collect()
    }
}

#[tokio::test]
async fn preview_profile_shows_the_text_and_inserts_the_edited_text() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    let view = rig.wait_preview().await;

    // 패널을 띄우는 동안 붙여넣지 않는다. 알약은 닫고, 패널이 키 입력을 받는 동안 `Tab` 단축키는 내리고 `cancel` 만
    // 둔다(D-59).
    assert!(rig.output.pasted_texts().is_empty());
    assert_eq!(
        *rig.ui.previews.lock().unwrap(),
        vec![Some(view.utterance_id.parse().unwrap())]
    );
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Hidden)
    );
    assert_eq!(
        *rig.hotkeys.busy.lock().unwrap(),
        vec![HotkeyBusy::Recording, HotkeyBusy::CancelOnly]
    );
    assert_eq!((view.text.as_str(), view.result), (CLEANED, 0));
    assert!(view.outcome.is_none() && view.busy.is_none());
    assert_eq!(view.header.llm_provider.as_deref(), Some("anthropic-fast"));
    assert_eq!(
        view.header.app_id.as_deref(),
        Some("com.tinyspeck.slackmacgap")
    );
    assert_eq!(
        view.header.profile.as_ref().map(|p| p.id.as_str()),
        Some("messenger")
    );
    assert_eq!(view.waiting, 0);
    assert_eq!(view.summary.stt_model.as_deref(), Some("fake-model"));
    assert_eq!(view.summary.replacements.len(), 1);
    assert_eq!(view.summary.replacements[0].to, "GitHub");
    assert!(view.summary.prompt_version.is_some());

    rig.type_text("GitHub에 코드를 올렸어. 봐 줘.");
    // 고치는 시간은 지연(`latency_ms`)에 넣지 않고 `preview_ms` 로 따로 남는다(floating-ui.md 「지연 기준」).
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(rig.submit(false, None), Ok(PreviewSubmit::Inserting));
    let done = processing.await.unwrap();

    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(
        rig.output.pasted_texts(),
        vec!["GitHub에 코드를 올렸어. 봐 줘."]
    );
    assert_eq!(*rig.ui.previews.lock().unwrap().last().unwrap(), None);
    assert!(rig.dictation.preview_view().is_err());
    let row = rig.row(&done.id);
    assert_eq!(row.fields.output_mode, Some(OutputMode::Preview));
    assert_eq!(row.fields.preview_edit_count, Some(1));
    assert!(
        row.fields.preview_ms.unwrap() >= 300,
        "{:?}",
        row.fields.preview_ms
    );
    assert!(
        row.fields.latency_ms.unwrap() < 300,
        "{:?}",
        row.fields.latency_ms
    );
    // `final_text` 는 패널에 띄운 정리 결과, 고친 것은 수정 로그(D-52 질문 3).
    assert_eq!(final_text(&row).as_deref(), Some(CLEANED));
    let corrections = rig.corrections(&done.id);
    assert_eq!(corrections.len(), 1);
    assert_eq!(
        corrections[0].source,
        talkloft_store::CorrectionSource::PreviewEdit
    );
    assert_eq!(
        corrections[0].corrected_text.expose(),
        "GitHub에 코드를 올렸어. 봐 줘."
    );
    assert_eq!(
        corrections[0].edit_ops_json.as_ref().map(|j| j.expose()),
        Some(r#"[{"op":"edit"}]"#)
    );
}

#[tokio::test]
async fn auto_profile_inserts_at_once_and_records_the_mode() {
    let rig = preview_rig("auto", vec![slack()]);
    let done = rig.dictate().await;
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    assert!(rig.ui.previews.lock().unwrap().is_empty());
    assert_eq!(rig.row(&done.id).fields.output_mode, Some(OutputMode::Auto));
    assert_eq!(rig.row(&done.id).fields.preview_ms, None);
}

#[tokio::test]
async fn tab_while_recording_previews_only_this_utterance() {
    let rig = preview_rig("auto", vec![slack()]);
    rig.dictation.handle(&record(CommandKind::Start));
    rig.dictation
        .handle(&command(HotkeyAction::Preview, CommandKind::Trigger));
    let processing = rig
        .dictation
        .handle(&record(CommandKind::Stop))
        .expect("processing");
    rig.wait_preview().await;
    rig.submit(false, None).unwrap();
    let first = processing.await.unwrap();
    assert_eq!(
        rig.row(&first.id).fields.output_mode,
        Some(OutputMode::Preview)
    );
    // 다음 발화는 다시 프로필대로 바로 입력한다.
    let second = rig.dictate().await;
    assert_eq!(
        rig.row(&second.id).fields.output_mode,
        Some(OutputMode::Auto)
    );
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED, CLEANED]);
}

/// 설계는 「녹음 중 `Tab`」이다. 처리 중(녹음 없음)에 누른 `Tab` 은 어느 발화에도 붙지 않는다.
#[tokio::test]
async fn tab_while_only_processing_is_ignored() {
    let rig = preview_rig("auto", vec![slack()]);
    // 정리가 끝나기 전에 Tab 을 누른다.
    rig.llm.set(FakeLlm::new(
        "anthropic-fast",
        vec![LlmStep {
            delay: Duration::from_millis(200),
            result: Ok(CLEANED),
        }],
    ));
    let processing = rig.speak();
    rig.dictation
        .handle(&command(HotkeyAction::Preview, CommandKind::Trigger));
    // 패널이 뜨면 결정을 기다려 끝나지 않는다.
    let done = tokio::time::timeout(Duration::from_secs(5), processing)
        .await
        .expect("inserted without a preview panel")
        .unwrap();
    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert!(rig.ui.previews.lock().unwrap().is_empty());
    assert_eq!(rig.row(&done.id).fields.output_mode, Some(OutputMode::Auto));
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
}

/// 정리가 원문으로 폴백해도 입력 방식은 프로필대로다: `auto` 는 바로 입력하고 `preview` 는 패널을 연다.
#[tokio::test]
async fn a_fallback_does_not_change_the_output_mode() {
    // 제공자가 모두 실패해 원문으로 폴백한다.
    let fallback_rig = |mode| {
        rig_with(
            FakeSttSource::new(&LONG_WORDS),
            FakeOutput::new(vec![slack()]),
            messenger_mode(mode),
        )
    };
    let rig = fallback_rig("auto");
    let done = tokio::time::timeout(Duration::from_secs(5), rig.dictate())
        .await
        .expect("inserted without a preview panel");
    let row = rig.row(&done.id);
    assert!(
        row.fields
            .llm_skipped_reason
            .as_deref()
            .unwrap()
            .starts_with("fallback_")
    );
    assert_eq!(row.fields.output_mode, Some(OutputMode::Auto));
    assert!(rig.ui.previews.lock().unwrap().is_empty());
    assert_eq!(rig.output.pasted_texts(), vec![LONG_REPLACED]);

    let rig = fallback_rig("preview");
    let processing = rig.speak();
    let view = rig.wait_preview().await;
    assert_eq!(view.header.llm_provider, None);
    assert!(
        view.header
            .llm_note
            .as_deref()
            .unwrap()
            .starts_with("fallback_")
    );
    rig.submit(false, None).unwrap();
    let done = processing.await.unwrap();
    assert_eq!(
        rig.row(&done.id).fields.output_mode,
        Some(OutputMode::Preview)
    );
    assert_eq!(rig.output.pasted_texts(), vec![LONG_REPLACED]);
}

/// D-52: `Esc` 로 취소한 발화는 결과를 남기고 `paste_last` 가 그것을 붙인다.
#[tokio::test]
async fn escape_keeps_the_result_for_paste_last() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let edited = "GitHub에 코드를 올렸어 확인해 줄래?";
    rig.type_text(edited);
    rig.dictation.preview_cancel().unwrap();
    let done = processing.await.unwrap();

    assert_eq!(done.status, UtteranceStatus::Cancelled);
    assert!(rig.output.pasted_texts().is_empty());
    let row = rig.row(&done.id);
    assert_eq!(row.fields.status, UtteranceStatus::Cancelled);
    assert_eq!(final_text(&row).as_deref(), Some(CLEANED));
    assert_eq!(row.fields.preview_edit_count, Some(1));
    // 패널이 떴으면 취소여도 패널이 뜰 때까지의 지연을 남긴다(storage.md `latency_ms`).
    assert!(row.fields.latency_ms.is_some());
    assert_eq!(rig.corrections(&done.id)[0].corrected_text.expose(), edited);

    let pasted = rig
        .dictation
        .handle(&command(HotkeyAction::PasteLast, CommandKind::Trigger))
        .unwrap()
        .await
        .unwrap();
    assert_eq!(pasted.id, done.id);
    assert_eq!(rig.output.pasted_texts(), vec![edited]);
}

#[tokio::test]
async fn cancel_before_the_panel_opens_keeps_nothing() {
    let rig = preview_rig("preview", vec![slack()]);
    rig.llm.set(FakeLlm::new(
        "anthropic-fast",
        vec![LlmStep {
            delay: Duration::from_millis(200),
            result: Ok(CLEANED),
        }],
    ));
    let processing = rig.speak();
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    let done = processing.await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Cancelled);
    assert!(rig.ui.previews.lock().unwrap().is_empty());
    assert_eq!(final_text(&rig.row(&done.id)), None);
}

#[tokio::test]
async fn command_shift_enter_presses_enter_this_time() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.submit(true, None).unwrap();
    processing.await.unwrap();
    let pasted = rig.output.pasted.lock().unwrap().clone();
    assert!(pasted[0].1.paste.press_enter);
}

#[tokio::test]
async fn moving_to_another_app_asks_where_to_insert() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    *rig.output.focus.lock().unwrap() = VecDeque::from([Ok(mail())]);

    assert_eq!(
        rig.submit(false, None),
        Ok(PreviewSubmit::AskTarget {
            original_app: Some("com.tinyspeck.slackmacgap".into()),
            current_app: Some("com.apple.mail".into()),
        })
    );
    // 묻는 동안 패널은 열려 있다.
    assert!(rig.dictation.preview_view().is_ok());
    rig.submit(false, Some(PreviewTarget::Original)).unwrap();
    let done = processing.await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(*rig.output.activated.lock().unwrap(), vec![slack()]);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
}

#[tokio::test]
async fn choosing_the_current_app_inserts_there() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    *rig.output.focus.lock().unwrap() = VecDeque::from([Ok(mail())]);
    rig.submit(false, Some(PreviewTarget::Current)).unwrap();
    let done = processing.await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert!(rig.output.activated.lock().unwrap().is_empty());
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
}

// --- 패널이 화면에서 내려간 뒤에 키 (D-63) -----------------------------------------------

/// 입력하면 패널을 닫고, 패널이 윈도 서버의 화면에서 내려간 것을 본 뒤에야 키를 보낸다. 닫기(`orderOut`)를 부른 것만으로는
/// 키 포커스가 대상 앱에 돌아갔다고 볼 수 없다.
#[tokio::test]
async fn the_keys_wait_until_the_panel_is_off_screen() {
    let rig = preview_rig("preview", vec![slack()]);
    rig.ui.on_screen_for.store(3, Ordering::SeqCst);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.submit(false, None).unwrap();
    let done = within(processing).await.unwrap();

    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(
        *rig.output.order.lock().unwrap(),
        vec![
            "hide",
            "on_screen",
            "on_screen",
            "on_screen",
            "off_screen",
            "insert"
        ]
    );
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    assert!(!rig.output.pasted_options()[0].hold_keys);
}

/// 「원래 앱에 넣기」도 패널이 내려간 뒤에 원래 앱을 앞으로 가져오고 그다음 키를 보낸다.
#[tokio::test]
async fn the_original_app_comes_back_after_the_panel_is_off_screen() {
    let rig = preview_rig("preview", vec![slack()]);
    rig.ui.on_screen_for.store(1, Ordering::SeqCst);
    let processing = rig.speak();
    rig.wait_preview().await;
    *rig.output.focus.lock().unwrap() = VecDeque::from([Ok(mail())]);
    rig.submit(false, Some(PreviewTarget::Original)).unwrap();
    let done = within(processing).await.unwrap();

    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(
        *rig.output.order.lock().unwrap(),
        vec!["hide", "on_screen", "off_screen", "activate", "insert"]
    );
}

/// 패널이 상한 안에 내려가지 않으면 키를 보내지 않고(원래 앱도 가져오지 않고) 클립보드에만 남기며, 「붙여넣지 못함」으로
/// 알린다. 「입력함」으로 기록하지 않는다.
#[tokio::test]
async fn a_panel_that_stays_on_screen_holds_the_keys() {
    let rig = preview_rig("preview", vec![slack()]);
    rig.ui.on_screen_for.store(usize::MAX, Ordering::SeqCst);
    let processing = rig.speak();
    rig.wait_preview().await;
    *rig.output.focus.lock().unwrap() = VecDeque::from([Ok(mail())]);
    let submitted = std::time::Instant::now();
    rig.submit(false, Some(PreviewTarget::Original)).unwrap();
    let done = within(processing).await.unwrap();

    assert!(submitted.elapsed() >= PANEL_OFF_SCREEN_LIMIT);
    assert_eq!(done.status, UtteranceStatus::ClipboardOnly);
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.output.activated.lock().unwrap().is_empty());
    assert_eq!(*rig.output.clipboard.lock().unwrap(), vec![CLEANED]);
    let order = rig.output.order.lock().unwrap().clone();
    assert_eq!(order.first(), Some(&"hide"));
    assert_eq!(order.last(), Some(&"insert"));
    assert!(!order.contains(&"off_screen"));
    assert_eq!(
        rig.row(&done.id).fields.status,
        UtteranceStatus::ClipboardOnly
    );
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Notice {
            notice: Notice::ClipboardOnly {
                reason: ClipboardReason::PasteFailed
            },
            earlier: false,
        })
    );
}

// --- 음성 수정·다시 정리 (D-61·D-92) ----------------------------------------------------------

const POLISHED: &str = "GitHub에 코드를 올렸습니다. 확인해 주시겠어요?";

impl Rig {
    /// 패널 안의 작업(다시 정리·음성 수정)이 끝날 때까지 기다린다.
    async fn wait_idle(&self) -> PreviewView {
        for _ in 0..400 {
            let view = self.dictation.preview_view().expect("panel stays open");
            if view.busy.is_none() {
                return view;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("panel task did not finish");
    }

    fn utterance_count(&self) -> usize {
        self.store
            .lock()
            .unwrap()
            .recent_utterances(50)
            .unwrap()
            .len()
    }
}

/// 마지막 작업이 글에 한 일: 종류, 바꾼 범위, 넣은 글, 정리가 실패했는지.
fn outcome(view: &PreviewView) -> Option<(EditKind, u32, u32, &str, bool)> {
    let o = view.outcome.as_ref()?;
    Some((o.kind, o.from, o.to, o.insert.as_str(), o.raw))
}

/// 다섯 단어라 짧은 발화로 건너뛰지 않고 정리까지 간다.
const HEARD: &str = "내일 오후 세 시에 봐요";

/// 패널이 열린 동안의 녹음 단축키는 선택이 있으면 다시 녹음이다. 원래 프로필로 받아써 고른 자리만 바꾸고, 새 발화 행은
/// 생기지 않는다.
#[tokio::test]
async fn respeak_returns_the_selected_range() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    *rig.stt.words.lock().unwrap() = vec!["확인 부탁해"];
    // 이모지는 UTF-16 으로 두 자리다. 화면의 자리를 글자 수로 세면 뒤가 깨진다.
    rig.type_text("🙂 코드를 올렸어. 확인해 줄래? 고마워");
    rig.select("확인해 줄래?");

    assert!(rig.dictation.handle(&record(CommandKind::Start)).is_none());
    assert!(rig.dictation.is_recording());
    let view = rig.dictation.preview_view().unwrap();
    let Some(PreviewBusy::Voice {
        purpose: EditPurpose::Respeak,
        stage: VoiceStage::Recording { finish_key, .. },
    }) = &view.busy
    else {
        panic!("{:?}", view.busy);
    };
    assert_eq!(finish_key.as_deref(), Some("enter"));
    // 음성 수정도 녹음이라 `cancel`·`Tab` 이 모두 등록된다. 패널 뒤에 기다리는 받아쓰기로 세지 않는다.
    assert_eq!(
        rig.hotkeys.busy.lock().unwrap().last(),
        Some(&HotkeyBusy::Recording)
    );
    assert_eq!(view.waiting, 0);
    // 그동안 다른 조작을 받지 않는다.
    assert_eq!(rig.submit(false, None), Err(PreviewError::Busy));
    assert_eq!(
        rig.dictation.preview_reclean(2).map(|_| ()),
        Err(PreviewError::Busy)
    );

    rig.lock_editor();
    rig.dictation.handle(&record(CommandKind::Stop));
    let view = rig.wait_idle().await;
    assert_eq!(
        outcome(&view),
        Some((EditKind::Respeak, 12, 19, "확인 부탁해", false))
    );
    assert_eq!(view.text, "🙂 코드를 올렸어. 확인 부탁해 고마워");
    assert_eq!(view.ops, vec![EditOpKind::Edit, EditOpKind::Respeak]);
    assert!(!rig.ui.changed.lock().unwrap().is_empty());
    assert_eq!(warmed(&rig).len(), 2, "the original profile is warmed");
    assert_eq!(warmed(&rig)[1].as_deref(), Some("messenger"));

    rig.submit(false, None).unwrap();
    let done = processing.await.unwrap();
    assert_eq!(
        rig.output.pasted_texts(),
        vec!["🙂 코드를 올렸어. 확인 부탁해 고마워"]
    );
    assert_eq!(rig.utterance_count(), 1);
    assert_eq!(rig.row(&done.id).fields.preview_edit_count, Some(2));
}

/// 선택이 없으면 커서 자리에 끼우고, 앞뒤 글자와 띄운다.
#[tokio::test]
async fn record_key_without_a_selection_appends_at_the_cursor() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.type_text("오늘 봐요.");
    let view = rig.say("내일도요").await;
    assert_eq!(
        outcome(&view),
        Some((EditKind::Append, 6, 6, " 내일도요", false))
    );
    assert_eq!(view.text, "오늘 봐요. 내일도요");
    // 커서는 넣은 글 뒤로 간다. 이어 말하면 그 뒤에 붙는다.
    let view = rig.say("모레도요").await;
    assert_eq!(view.text, "오늘 봐요. 내일도요 모레도요");
    assert_eq!(view.outcome.unwrap().seq, 2);
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}

/// 녹음이 끝난 뒤에도 조합이 끝나야 에디터가 잠긴다. 글과 목적은 잠긴 뒤의 글로 정한다.
#[tokio::test]
async fn the_voice_edit_uses_the_text_the_editor_locked_with() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.type_text("오늘 보");
    *rig.stt.words.lock().unwrap() = vec!["내일도요"];
    rig.start_recording();
    rig.type_text("오늘 봐");
    rig.dictation.handle(&record(CommandKind::Stop));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(rig.dictation.preview_view().unwrap().busy.is_some());
    rig.type_text("오늘 봐요");
    rig.lock_editor();
    // 정한 뒤에 온 글은 버린다.
    rig.type_text("버릴 글");
    let view = rig.wait_idle().await;
    assert_eq!(view.text, "오늘 봐요 내일도요");

    // 단축키를 누른 순간에는 선택이 없었지만 잠긴 글에는 있다.
    rig.start_recording();
    rig.select("오늘");
    rig.lock_editor();
    assert!(matches!(
        rig.dictation.preview_view().unwrap().busy,
        Some(PreviewBusy::Voice {
            purpose: EditPurpose::Respeak,
            ..
        })
    ));
    rig.dictation.handle(&record(CommandKind::Stop));
    assert_eq!(rig.wait_idle().await.text, "내일도요 봐요 내일도요");
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}

/// 화면이 잠긴 글을 끝내 보내지 않아도 음성 수정과 패널이 멈추지 않는다. 마지막으로 받은 글로 한다.
#[tokio::test]
async fn an_editor_that_never_locks_does_not_hold_the_panel() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    *rig.stt.words.lock().unwrap() = vec!["내일도요"];
    rig.start_recording();
    rig.type_text("오늘 봐요");
    let revision = rig.copy().revision - 1;
    rig.dictation.handle(&record(CommandKind::Stop));
    let view = within(rig.wait_idle()).await;
    assert_eq!(view.text, "오늘 봐요 내일도요");
    // 에디터는 이 번호로 그 뒤에 글이 바뀌었는지 안다.
    assert_eq!(view.outcome.unwrap().revision, revision);
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}

/// 프로필 전용 단축키도 같고, 그 프로필이 아니라 원래 발화의 프로필로 받아쓴다.
#[tokio::test]
async fn a_profile_hotkey_while_a_preview_is_open_keeps_the_original_profile() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let asked = rig.stt.asked.lock().unwrap().len();
    let hotkey = |kind| command(HotkeyAction::Profile("ai_coding".into()), kind);
    rig.dictation.handle(&hotkey(CommandKind::Start));
    assert!(rig.dictation.is_recording());
    rig.lock_editor();
    rig.dictation.handle(&hotkey(CommandKind::Stop));
    rig.wait_idle().await;
    let asked = rig.stt.asked.lock().unwrap()[asked..].to_vec();
    assert_eq!(asked, vec!["local".to_owned()]);
    assert_eq!(
        warmed(&rig).last().cloned().flatten().as_deref(),
        Some("messenger")
    );
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}

/// 녹음·처리 중의 `cancel`(전역이든 패널의 `Esc` 든)은 그것만 멈추고 패널과 글을 남긴다(D-59 의 예외).
#[tokio::test]
async fn global_cancel_stops_only_the_voice_edit() {
    let rig = preview_rig("preview", vec![slack()]);
    let slow = LlmStep {
        delay: Duration::from_secs(30),
        result: Ok(POLISHED),
    };
    rig.llm
        .set(FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED), slow]));
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.type_text("고친 글");
    *rig.stt.words.lock().unwrap() = vec![HEARD];

    let ended = rig.ended();
    rig.start_recording();
    rig.press(HotkeyAction::Cancel);
    assert!(!rig.dictation.is_recording());
    assert_eq!(rig.ended(), ended + 1);
    let view = rig.dictation.preview_view().unwrap();
    assert!(view.busy.is_none() && view.outcome.is_none());
    assert_eq!(view.text, "고친 글");

    // 정리 중(녹음이 끝난 뒤)의 패널 `Esc` 도 그것만 멈춘다.
    rig.dictation
        .preview_voice_start(EditPurpose::Append)
        .unwrap();
    rig.lock_editor();
    rig.dictation.preview_voice_stop();
    until("the voice edit is being cleaned", || {
        matches!(
            rig.dictation.preview_view().unwrap().busy,
            Some(PreviewBusy::Voice {
                stage: VoiceStage::Cleaning { .. },
                ..
            })
        )
    })
    .await;
    rig.dictation.preview_cancel().unwrap();
    let view = rig.dictation.preview_view().unwrap();
    assert!(view.busy.is_none() && view.outcome.is_none() && view.note.is_none());
    assert_eq!(view.text, "고친 글");
    // 잠금이 풀려 다시 고칠 수 있다.
    rig.type_text("다시 고친 글");

    // 그 뒤의 `cancel` 이 패널을 닫는다(D-52 대로 지금 글이 남는다).
    rig.press(HotkeyAction::Cancel);
    let done = within(processing).await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Cancelled);
    assert!(rig.output.pasted_texts().is_empty());
    assert_eq!(
        rig.corrections(&done.id)[0].corrected_text.expose(),
        "다시 고친 글"
    );
}

/// 처리 중에 앱을 끝내면 시작 전 글이 남고, 늦게 온 결과는 버린다.
#[tokio::test]
async fn closing_the_panel_drops_a_late_outcome() {
    let rig = preview_rig("preview", vec![slack()]);
    let slow = LlmStep {
        delay: Duration::from_millis(200),
        result: Ok(POLISHED),
    };
    rig.llm
        .set(FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED), slow]));
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.type_text("고친 글");
    *rig.stt.words.lock().unwrap() = vec![HEARD];
    rig.start_recording();
    rig.lock_editor();
    rig.dictation.handle(&record(CommandKind::Stop));
    rig.dictation
        .close_preview_on_exit(Duration::from_secs(5))
        .await;
    let done = within(processing).await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Cancelled);
    let changed = rig.ui.changed.lock().unwrap().len();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(rig.ui.changed.lock().unwrap().len(), changed);
    let corrections = rig.corrections(&done.id);
    assert_eq!(corrections[0].corrected_text.expose(), "고친 글");
    assert_eq!(
        corrections[0].edit_ops_json.as_ref().unwrap().expose(),
        r#"[{"op":"edit"}]"#
    );
}

/// 음성 수정을 녹음하는 중에 앱을 끝내면 그 녹음도 끝난다.
#[tokio::test]
async fn closing_the_panel_stops_the_voice_recording() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.type_text("고친 글");
    rig.start_recording();
    let ended = rig.ended();
    rig.dictation
        .close_preview_on_exit(Duration::from_secs(5))
        .await;
    assert!(!rig.dictation.is_recording());
    assert_eq!(rig.ended(), ended + 1);
    let done = within(processing).await.unwrap();
    assert_eq!(
        rig.corrections(&done.id)[0].corrected_text.expose(),
        "고친 글"
    );
}

/// 에디터는 `\r\n` 을 글자 하나로 센다. 패널의 글과 바꿀 자리도 그렇게 센다.
#[tokio::test]
async fn windows_line_breaks_count_as_one_character() {
    let rig = preview_rig("preview", vec![slack()]);
    let broken = LlmStep {
        delay: Duration::from_millis(5),
        result: Ok("GitHub에 코드를 올렸어.\r\n확인해 줄래?"),
    };
    rig.llm
        .set(FakeLlm::new("anthropic-fast", vec![broken.clone(), broken]));
    let text = "GitHub에 코드를 올렸어.\n확인해 줄래?";
    let processing = rig.speak();
    assert_eq!(rig.wait_preview().await.text, text);
    rig.dictation.preview_reclean(3).unwrap();
    let view = rig.wait_idle().await;
    assert_eq!(view.text, text);
    let outcome = view.outcome.unwrap();
    assert_eq!((outcome.from, outcome.to), (0, 24));
    assert_eq!(outcome.insert, text);
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}

/// 받아쓴 것이 없으면 글은 그대로이고 알림을 남긴다. 다음에 글을 고치면 알림이 사라진다.
#[tokio::test]
async fn a_voice_edit_that_hears_nothing_keeps_the_text() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let view = rig.say("").await;
    assert_eq!(view.text, CLEANED);
    assert!(view.outcome.is_none());
    assert_eq!(view.note, Some(PreviewNote::NothingHeard));
    let changed = rig.ui.changed.lock().unwrap().len();
    rig.type_text("고친 글");
    assert_eq!(rig.dictation.preview_view().unwrap().note, None);
    assert_eq!(rig.ui.changed.lock().unwrap().len(), changed + 1);
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}

#[tokio::test]
async fn failed_stt_returns_no_outcome() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    *rig.stt.fail_at.lock().unwrap() = Some(0);
    let view = rig.say(HEARD).await;
    assert_eq!(view.text, CLEANED);
    assert!(view.outcome.is_none());
    let Some(PreviewNote::VoiceFailed {
        reason: VoiceFailure::NotTranscribed,
        heard,
        purposes,
        ..
    }) = view.note
    else {
        panic!("{:?}", view.note);
    };
    // 들은 말이 없어 다시 실행할 것도 없다.
    assert!(heard.is_empty() && purposes.is_empty());
    assert_eq!(
        rig.dictation.preview_voice_retry(EditPurpose::Append),
        Err(PreviewError::NoWords)
    );
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}

/// 정리만 실패하면 사전 치환까지 한 말을 넣는다. 사용자가 한 말이라 잃지 않는다(규칙 10).
#[tokio::test]
async fn failed_cleanup_returns_the_heard_text_as_raw() {
    let rig = preview_rig("preview", vec![slack()]);
    rig.llm.set(FakeLlm::new(
        "anthropic-fast",
        vec![
            llm_ok(CLEANED),
            llm_err(ProviderError::unavailable("http 503")),
        ],
    ));
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.type_text("");
    let view = rig.say("깃헙에 올린 코드를 한번 확인해 주세요").await;
    let heard = "GitHub에 올린 코드를 한번 확인해 주세요";
    assert_eq!(outcome(&view), Some((EditKind::Append, 0, 0, heard, true)));
    assert_eq!(view.note, None);
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}

/// 마이크를 열지 못하면 패널에 까닭을 보이고 단축키를 놓는다. 글은 계속 고칠 수 있다.
#[tokio::test]
async fn a_voice_edit_that_cannot_start_tells_why_in_the_panel() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.recorder.fail.store(true, Ordering::SeqCst);
    let (pills, ended) = (rig.ui.pills.lock().unwrap().len(), rig.ended());
    rig.dictation.handle(&record(CommandKind::Start));
    let view = rig.dictation.preview_view().unwrap();
    assert_eq!(
        view.note,
        Some(PreviewNote::Notice {
            notice: Notice::NotReady {
                reason: NotReadyReason::NoMicrophone
            }
        })
    );
    assert!(view.busy.is_none());
    assert_eq!(rig.ended(), ended + 1);
    assert_eq!(rig.ui.pills.lock().unwrap().len(), pills);
    rig.type_text("고친 글");
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}

/// 지금 할 수 없는 목적은 녹음하지 않고 패널에 까닭을 보인다. 선택하면 그 알림은 사라진다.
#[tokio::test]
async fn a_purpose_that_cannot_run_does_not_record() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let note = || rig.dictation.preview_view().unwrap().note;
    for purpose in [EditPurpose::Selection, EditPurpose::Respeak] {
        rig.dictation.preview_voice_start(purpose).unwrap();
        assert_eq!(note(), Some(PreviewNote::NeedsSelection));
        rig.select("확인해");
        assert_eq!(note(), None);
        rig.select("");
    }
    rig.type_text(" ");
    rig.dictation.preview_voice_start(EditPurpose::All).unwrap();
    assert_eq!(note(), Some(PreviewNote::NothingToEdit));
    assert_eq!(rig.recorder.sources.lock().unwrap().len(), 1);

    rig.type_text("확인해 줄래?");
    rig.select("확인해");
    rig.dictation
        .preview_voice_start(EditPurpose::Respeak)
        .unwrap();
    assert_eq!(
        rig.dictation.preview_voice_start(EditPurpose::Respeak),
        Err(PreviewError::Busy)
    );
    rig.dictation.preview_cancel().unwrap();
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}

// --- 말로 시켜서 고치기 (D-92) ---------------------------------------------------------------

/// 말한 지시. 글 어디에도 들어가면 안 된다.
const ASKED: &str = "영어로 바꿔 줘";

impl Rig {
    /// 패널의 `purpose` 로 `words` 를 말하고 끝나기를 기다린다.
    async fn ask(&self, purpose: EditPurpose, words: &'static str) -> PreviewView {
        self.begin_ask(purpose, words);
        within(self.wait_idle()).await
    }

    fn begin_ask(&self, purpose: EditPurpose, words: &'static str) {
        *self.stt.words.lock().unwrap() = vec![words];
        self.dictation.preview_voice_start(purpose).unwrap();
        assert!(self.dictation.is_recording());
        self.lock_editor();
        self.dictation.preview_voice_stop();
    }

    /// 앞 정리 뒤로 LLM 이 차례로 낼 답을 정한다.
    fn answers(&self, steps: Vec<LlmStep>) -> Arc<FakeLlm> {
        let llm = FakeLlm::new("anthropic-fast", steps);
        self.llm.set(Arc::clone(&llm));
        llm
    }

    /// 실패한 음성 수정의 까닭, 알아들은 말, 지금 다시 할 수 있는 목적.
    fn voice_failure(&self) -> Option<(VoiceFailure, String, Vec<EditPurpose>)> {
        match self.dictation.preview_view().unwrap().note? {
            PreviewNote::VoiceFailed {
                reason,
                heard,
                purposes,
                ..
            } => Some((reason, heard, purposes)),
            _ => None,
        }
    }

    async fn close(&self, processing: JoinHandle<Processed>) -> Processed {
        self.dictation.preview_cancel().unwrap();
        within(processing).await.unwrap()
    }
}

/// 모델이 전체 글을 돌려줘도 고른 자리만 바꾼다. 모델에는 전체 글과 고른 자리, 지시가 간다.
#[tokio::test]
async fn a_selection_edit_changes_only_the_selection() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    const ALL: &str = "🙂 Task 코드.\n전부 바꾼 글.";
    for (answer, changed) in [
        ("Task", "🙂 앞 글.\nTask 뒤 글."),
        (ALL, "🙂 앞 글.\n🙂 Task 코드.\n전부 바꾼 글. 뒤 글."),
    ] {
        let llm = rig.answers(vec![llm_ok(answer)]);
        rig.type_text("🙂 앞 글.\n할 일 뒤 글.");
        rig.select("할 일");
        let view = rig.ask(EditPurpose::Selection, ASKED).await;
        assert_eq!(view.text, changed);
        assert_eq!(
            outcome(&view),
            Some((EditKind::EditSelection, 8, 11, answer, false))
        );
        let user = llm.last_user.lock().unwrap().clone().unwrap();
        for part in ["앞 글.", "할 일", "뒤 글.", ASKED] {
            assert!(user.contains(part), "{user}");
        }
    }
    assert_eq!(
        rig.dictation.preview_view().unwrap().ops.last(),
        Some(&EditOpKind::EditSelection)
    );
    rig.close(processing).await;
}

/// 글 전체를 고친다. 기록에는 조작의 종류만 남고 정리 예시로 쓰지 않으며 발화 행은 늘지 않는다.
#[tokio::test]
async fn an_edit_of_the_whole_text_replaces_it() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.answers(vec![llm_ok("- 코드 올림\r\n- 확인 부탁")]);
    // 짧은 지시도 건너뛰지 않고 모델에 보낸다.
    let view = rig.ask(EditPurpose::All, "목록으로").await;
    assert_eq!(view.text, "- 코드 올림\n- 확인 부탁");
    assert_eq!(view.outcome.as_ref().unwrap().kind, EditKind::EditAll);
    rig.submit(false, None).unwrap();
    let done = within(processing).await.unwrap();
    assert_eq!(rig.output.pasted_texts(), vec!["- 코드 올림\n- 확인 부탁"]);
    assert_eq!(rig.utterance_count(), 1);
    let corrections = rig.corrections(&done.id);
    assert!(!corrections[0].use_as_example);
    assert_eq!(
        corrections[0].edit_ops_json.as_ref().unwrap().expose(),
        r#"[{"op":"edit_all"}]"#
    );
    assert_eq!(final_text(&rig.row(&done.id)).as_deref(), Some(CLEANED));
}

/// 어떤 실패에서도 글은 한 글자도 바뀌지 않고, 알아들은 말은 알림에만 있다.
#[tokio::test]
async fn a_failed_instruction_never_enters_the_text() {
    let slow = LlmStep {
        delay: Duration::from_secs(30),
        result: Ok(POLISHED),
    };
    let cases = [
        (Some(slow), VoiceFailure::Timeout),
        (Some(llm_ok("")), VoiceFailure::BadAnswer),
        (Some(llm_ok(" \n ")), VoiceFailure::BadAnswer),
        (
            Some(llm_ok("다음은 수정된 텍스트입니다:\nDone")),
            VoiceFailure::BadAnswer,
        ),
        (
            Some(llm_err(ProviderError::invalid_output("truncated"))),
            VoiceFailure::BadAnswer,
        ),
        (
            Some(llm_err(ProviderError::unavailable("http 503"))),
            VoiceFailure::Unavailable,
        ),
        (None, VoiceFailure::NoKey),
    ];
    let rig = rig_with(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack()]),
        |dir| {
            messenger_mode("preview")(dir);
            edit_limits(dir, 100, 250);
            only_cloud(dir);
        },
    );
    rig.answers(vec![llm_ok(CLEANED)]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.type_text("고친 글 둘");
    for (step, reason) in cases {
        match step {
            Some(step) => drop(rig.answers(vec![step])),
            None => rig.llm.set(FakeLlm::keyless("anthropic-fast")),
        }
        for purpose in [EditPurpose::All, EditPurpose::Selection] {
            rig.select("고친");
            let seq = rig.copy().seq;
            let view = rig.ask(purpose, ASKED).await;
            assert_eq!(view.text, "고친 글 둘", "{reason:?}");
            assert_eq!(view.ops, vec![EditOpKind::Edit]);
            assert_eq!(view.outcome.map_or(0, |o| o.seq), seq);
            assert_eq!(
                rig.voice_failure(),
                Some((
                    reason,
                    ASKED.to_owned(),
                    vec![
                        EditPurpose::All,
                        EditPurpose::Selection,
                        EditPurpose::Respeak
                    ]
                ))
            );
        }
    }
    let done = rig.close(processing).await;
    assert_eq!(
        rig.corrections(&done.id)[0].corrected_text.expose(),
        "고친 글 둘"
    );
}

/// 설정의 음성 수정 시간 제한을 바꾼다.
fn edit_limits(dir: &std::path::Path, timeout_ms: u32, budget_ms: u32) {
    let path = dir.join("config.yaml");
    let text = fs::read_to_string(&path).unwrap();
    let changed = text
        .replace(
            "edit_timeout_ms: 15000",
            &format!("edit_timeout_ms: {timeout_ms}"),
        )
        .replace(
            "edit_budget_ms: 30000",
            &format!("edit_budget_ms: {budget_ms}"),
        );
    assert_ne!(text, changed);
    fs::write(&path, changed).unwrap();
}

/// 체인을 `anthropic-fast` 하나로 줄인다.
fn only_cloud(dir: &std::path::Path) {
    let path = dir.join("config.yaml");
    let text = fs::read_to_string(&path).unwrap();
    let changed = text.replace("chain: [anthropic-fast, local]", "chain: [anthropic-fast]");
    assert_ne!(text, changed);
    fs::write(&path, changed).unwrap();
}

/// 받아쓰기의 제공자별 제한과 예산보다 오래 걸려도 기다린다. 받아쓰기가 늦은 만큼 예산이 줄지도 않는다.
#[tokio::test]
async fn edits_use_the_long_timeout_not_the_dictation_budget() {
    let rig = rig_with(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack()]),
        |dir| {
            messenger_mode("preview")(dir);
            let path = dir.join("config.yaml");
            let text = fs::read_to_string(&path)
                .unwrap()
                .replace("timeout_ms: 2000", "timeout_ms: 150")
                .replace("budget_ms: 3500", "budget_ms: 200");
            fs::write(&path, text).unwrap();
            edit_limits(dir, 2000, 500);
        },
    );
    let llm = assembly_limits(&rig);
    assert_eq!(llm, (150, 200, 2000, 500));
    rig.answers(vec![llm_ok(CLEANED)]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.answers(vec![LlmStep {
        delay: Duration::from_millis(350),
        result: Ok(POLISHED),
    }]);
    *rig.stt.later_delay.lock().unwrap() = Some(Duration::from_millis(400));
    let view = rig.ask(EditPurpose::All, ASKED).await;
    assert_eq!(view.text, POLISHED, "{:?}", view.note);
    rig.close(processing).await;
}

/// `llm` 의 제공자 제한, 예산, 음성 수정 제한, 음성 수정 예산.
fn assembly_limits(rig: &Rig) -> (u32, u32, u32, u32) {
    let assembly = rig.assembly.lock().unwrap();
    let llm = &assembly.config().config.llm;
    (
        llm.timeout_ms,
        llm.budget_ms,
        llm.edit_timeout_ms,
        llm.edit_budget_ms,
    )
}

/// 지시의 체인은 지금 글이 나온 정리 결과의 프로필을 따른다. 다시 정리를 되돌리면 앞 프로필이다.
#[tokio::test]
async fn the_edit_chain_follows_the_current_result_profile() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let first = rig.copy();
    rig.ask(EditPurpose::All, ASKED).await;
    rig.dictation.preview_reclean(3).unwrap();
    rig.wait_idle().await;
    rig.ask(EditPurpose::All, ASKED).await;
    rig.dictation
        .preview_sync(PreviewSync {
            text: first.text,
            result: 0,
            ops: first.ops,
            ..rig.copy()
        })
        .unwrap();
    rig.ask(EditPurpose::All, ASKED).await;
    let profiles = [Some("messenger"), Some("document"), Some("messenger")];
    let of = |asked: &Mutex<Vec<Option<String>>>| asked.lock().unwrap().clone();
    let expected: Vec<_> = profiles.iter().map(|p| p.map(str::to_owned)).collect();
    assert_eq!(of(&rig.llm.asked_edit), expected);
    assert_eq!(of(&rig.llm.warmed_command), expected);
    rig.close(processing).await;
}

/// 프로필이 LLM 을 껐으면 녹음도 요청도 하지 않는다. 새 내용은 정리 없이 넣을 수 있다.
#[tokio::test]
async fn llm_off_sends_nothing() {
    let rig = rig_with(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack()]),
        |dir| {
            messenger_mode("preview")(dir);
            let path = dir.join("profiles.yaml");
            let text = fs::read_to_string(&path).unwrap().replace(
                "    llm: { style: casual }",
                "    llm: { style: casual, enabled: false }",
            );
            fs::write(&path, text).unwrap();
        },
    );
    let llm = rig.answers(vec![llm_ok(POLISHED)]);
    let processing = rig.speak();
    assert!(rig.wait_preview().await.llm_off);
    rig.select("확인해");
    for purpose in [EditPurpose::All, EditPurpose::Selection] {
        rig.dictation.preview_voice_start(purpose).unwrap();
        assert!(!rig.dictation.is_recording());
        let view = rig.dictation.preview_view().unwrap();
        assert_eq!(view.note, Some(PreviewNote::LlmOff));
    }
    let view = rig.ask(EditPurpose::Respeak, "봐").await;
    assert_eq!(view.text, "GitHub에 코드를 올렸어 봐 줄래");
    assert_eq!(llm.calls(), 0);
    assert!(rig.llm.asked_edit.lock().unwrap().is_empty());
    assert!(rig.llm.warmed_command.lock().unwrap().is_empty());
    rig.close(processing).await;
}

/// 녹음하는 사이 설정에서 그 프로필의 LLM 을 꺼도 보내지 않는다.
#[tokio::test]
async fn llm_turned_off_while_recording_sends_nothing() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let llm = rig.answers(vec![llm_ok(POLISHED)]);
    *rig.stt.words.lock().unwrap() = vec![ASKED];
    rig.dictation.preview_voice_start(EditPurpose::All).unwrap();
    let path = rig.dir.path().join("profiles.yaml");
    let text = fs::read_to_string(&path)
        .unwrap()
        .replace("style: casual }", "style: casual, enabled: false }");
    fs::write(&path, text).unwrap();
    *rig.assembly.lock().unwrap() = assemble(rig.dir.path());
    rig.lock_editor();
    rig.dictation.preview_voice_stop();
    let view = within(rig.wait_idle()).await;
    assert_eq!(view.text, CLEANED);
    assert_eq!(llm.calls(), 0);
    // 새 내용으로 넣는 것은 할 수 있다.
    assert_eq!(
        rig.voice_failure(),
        Some((
            VoiceFailure::LlmOff,
            ASKED.to_owned(),
            vec![EditPurpose::Append]
        ))
    );
    rig.close(processing).await;
}

/// 알아들은 말로 다시 실행한다. 녹음하지 않고, 다른 목적을 골라도 된다.
#[tokio::test]
async fn retry_uses_the_same_words_without_recording() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let down = || llm_err(ProviderError::unavailable("http 503"));
    let llm = rig.answers(vec![down(), down(), llm_ok(POLISHED)]);
    rig.ask(EditPurpose::All, ASKED).await;
    let recordings = rig.recorder.sources.lock().unwrap().len();

    // 다시 실패해도 말은 남는다.
    rig.dictation.preview_voice_retry(EditPurpose::All).unwrap();
    assert_eq!(
        rig.dictation.preview_voice_retry(EditPurpose::All),
        Err(PreviewError::Busy)
    );
    assert_eq!(rig.submit(false, None), Err(PreviewError::Busy));
    rig.lock_editor();
    rig.wait_idle().await;
    assert_eq!(rig.voice_failure().unwrap().1, ASKED);
    // 할 수 없는 목적이면 말을 두고 까닭을 보인다.
    rig.dictation
        .preview_voice_retry(EditPurpose::Selection)
        .unwrap();
    let note = rig.dictation.preview_view().unwrap().note;
    assert_eq!(note, Some(PreviewNote::NeedsSelection));

    rig.select("확인해");
    assert!(
        rig.voice_failure()
            .unwrap()
            .2
            .contains(&EditPurpose::Selection)
    );
    rig.dictation
        .preview_voice_retry(EditPurpose::Selection)
        .unwrap();
    rig.lock_editor();
    let view = within(rig.wait_idle()).await;
    assert_eq!(
        view.text,
        format!("GitHub에 코드를 올렸어. {POLISHED} 줄래?")
    );
    assert!(
        llm.last_user
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .contains(ASKED)
    );
    assert_eq!(rig.recorder.sources.lock().unwrap().len(), recordings);
    // 성공하면 말을 버린다.
    assert_eq!(
        rig.dictation.preview_voice_retry(EditPurpose::Selection),
        Err(PreviewError::NoWords)
    );
    rig.close(processing).await;
}

/// 알아들은 말은 글을 고치거나 다른 작업을 하거나 패널을 닫으면 버린다.
#[tokio::test]
async fn heard_words_are_dropped_when_the_panel_closes() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.answers(vec![llm_err(ProviderError::unavailable("http 503"))]);
    rig.ask(EditPurpose::All, ASKED).await;
    assert!(rig.voice_failure().is_some());
    rig.type_text("고친 글");
    assert_eq!(rig.voice_failure(), None);
    assert_eq!(
        rig.dictation.preview_voice_retry(EditPurpose::All),
        Err(PreviewError::NoWords)
    );
    rig.ask(EditPurpose::All, ASKED).await;
    assert!(rig.voice_failure().is_some());
    rig.close(processing).await;
    assert!(rig.dictation.lock().preview.is_none());

    rig.answers(vec![llm_ok(CLEANED)]);
    let processing = rig.speak();
    assert_eq!(rig.wait_preview().await.note, None);
    assert_eq!(
        rig.dictation.preview_voice_retry(EditPurpose::All),
        Err(PreviewError::NoWords)
    );
    rig.close(processing).await;
}

/// 모델을 기다리는 동안의 `Esc` 와 전역 취소는 그 수정만 멈춘다. 늦은 답은 버리고 요청도 끊는다.
#[tokio::test]
async fn escape_during_the_llm_call_keeps_the_text() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.type_text("고친 글");
    let llm = rig.answers(vec![LlmStep {
        delay: Duration::from_millis(300),
        result: Ok(POLISHED),
    }]);
    for (round, global) in [(1, false), (2, true)] {
        rig.begin_ask(EditPurpose::All, ASKED);
        until("the model is asked", || llm.calls() == round).await;
        if global {
            rig.press(HotkeyAction::Cancel);
        } else {
            rig.dictation.preview_cancel().unwrap();
        }
        let view = rig.dictation.preview_view().unwrap();
        assert!(view.busy.is_none() && view.note.is_none() && view.outcome.is_none());
        let token = llm.token.lock().unwrap().clone().unwrap();
        until("the request is cancelled", || token.is_cancelled()).await;
    }
    tokio::time::sleep(Duration::from_millis(400)).await;
    let view = rig.dictation.preview_view().unwrap();
    assert!(view.outcome.is_none());
    assert_eq!(view.text, "고친 글");
    rig.close(processing).await;
}

/// 멈춘 수정 뒤에 바로 다시 정리해도 늦은 답이 새 작업과 글을 건드리지 않는다.
#[tokio::test]
async fn a_stopped_edit_does_not_touch_the_next_task() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let step = |ms, text| LlmStep {
        delay: Duration::from_millis(ms),
        result: Ok(text),
    };
    let llm = rig.answers(vec![step(200, "늦은 답"), step(400, POLISHED)]);
    rig.begin_ask(EditPurpose::All, ASKED);
    until("the model is asked", || llm.calls() == 1).await;
    rig.dictation.preview_cancel().unwrap();
    rig.dictation.preview_reclean(3).unwrap();
    rig.lock_editor();
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(matches!(
        rig.dictation.preview_view().unwrap().busy,
        Some(PreviewBusy::Recleaning { .. })
    ));
    let view = within(rig.wait_idle()).await;
    assert_eq!(
        (view.text.as_str(), view.outcome.unwrap().seq),
        (POLISHED, 1)
    );
    rig.close(processing).await;
}

/// 패널이 열린 동안 전역 `edit_selection` 은 패널의 선택영역 수정이다. 앞의 앱에서 선택을 읽지 않는다.
#[tokio::test]
async fn edit_selection_key_edits_inside_the_panel() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let reads = rig.output.selection_reads.load(Ordering::SeqCst);
    rig.answers(vec![llm_ok("Please check")]);

    let ended = rig.ended();
    rig.dictation.handle(&edit_selection(CommandKind::Start));
    assert!(!rig.dictation.is_recording());
    assert_eq!(rig.ended(), ended + 1);
    let note = rig.dictation.preview_view().unwrap().note;
    assert_eq!(note, Some(PreviewNote::NeedsSelection));

    rig.select("확인해 줄래");
    *rig.stt.words.lock().unwrap() = vec![ASKED];
    rig.dictation.handle(&edit_selection(CommandKind::Start));
    rig.lock_editor();
    assert!(matches!(
        rig.dictation.preview_view().unwrap().busy,
        Some(PreviewBusy::Voice {
            purpose: EditPurpose::Selection,
            ..
        })
    ));
    rig.dictation.handle(&edit_selection(CommandKind::Stop));
    let view = within(rig.wait_idle()).await;
    assert_eq!(view.text, "GitHub에 코드를 올렸어. Please check?");
    assert_eq!(rig.output.selection_reads.load(Ordering::SeqCst), reads);
    rig.close(processing).await;
}

/// 정리가 실패해 원문을 보이는 패널에서도 지시로 고친다.
#[tokio::test]
async fn the_raw_text_can_be_edited_by_instruction() {
    let rig = preview_rig("preview", vec![slack()]);
    rig.answers(vec![llm_err(ProviderError::unavailable("http 503"))]);
    let processing = rig.speak();
    let view = rig.wait_preview().await;
    assert_eq!(view.text, LONG_REPLACED);
    rig.answers(vec![llm_ok(POLISHED)]);
    let view = rig.ask(EditPurpose::All, "정중하게").await;
    assert_eq!(view.text, POLISHED);
    rig.close(processing).await;
}

/// 패널이 듣는 키는 지금 설정의 것이고, 다른 단축키에 진 키는 없다.
#[tokio::test]
async fn the_panel_shows_only_the_keys_it_listens_to() {
    let rig = rig_with(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack()]),
        |dir| {
            messenger_mode("preview")(dir);
            let path = dir.join("config.yaml");
            let text = fs::read_to_string(&path)
                .unwrap()
                .replace("paste_last: null", "paste_last: cmd+k")
                .replace(
                    "panel_edit_selection: cmd+j",
                    "panel_edit_selection: Shift+Right_Option+E",
                )
                .replace("panel_respeak: cmd+r ", "panel_respeak: null ");
            fs::write(&path, text).unwrap();
        },
    );
    let processing = rig.speak();
    let keys = rig.wait_preview().await.keys;
    assert_eq!(
        keys,
        PreviewKeys {
            edit_all: None,
            // 화면은 정규형만 읽는다.
            edit_selection: Some("right_alt+shift+e".into()),
            respeak: None,
            record: vec!["right_alt".into(), "right_cmd".into()],
        }
    );
    rig.close(processing).await;
}

/// 낡은 번호로 온 글은 버린다. 다른 패널의 글과 없는 정리 결과의 글은 오류다.
#[tokio::test]
async fn an_old_revision_is_ignored() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let stale = PreviewSync {
        text: "앞 글".into(),
        ..rig.copy()
    };
    rig.type_text("마지막 글");
    rig.dictation.preview_sync(stale.clone()).unwrap();
    assert_eq!(rig.dictation.preview_view().unwrap().text, "마지막 글");
    let next = rig.copy();
    assert_eq!(
        rig.dictation.preview_sync(PreviewSync {
            utterance_id: UtteranceId::new().to_string(),
            ..next.clone()
        }),
        Err(PreviewError::NotOpen)
    );
    assert_eq!(
        rig.dictation.preview_sync(PreviewSync {
            result: 1,
            ..next.clone()
        }),
        Err(PreviewError::NoResult)
    );
    // 제출이 앞질러 온 뒤에 도착한 앞 글이 넣을 글을 바꾸지 않는다.
    rig.dictation
        .preview_submit(
            PreviewSync {
                text: "넣을 글".into(),
                ..next
            },
            false,
            None,
        )
        .unwrap();
    assert!(rig.dictation.preview_sync(stale).is_err());
    processing.await.unwrap();
    assert_eq!(rig.output.pasted_texts(), vec!["넣을 글"]);
}

/// 에디터가 보지 못한 결과가 있으면 그 전의 글을 받지 않고, 넣지도 않는다. 결과는 사본에 이미 있다.
#[tokio::test]
async fn a_text_from_before_the_outcome_is_not_taken() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let mut before = rig.copy();
    let view = rig.say("내일도요").await;
    before.revision += 10;
    rig.dictation.preview_sync(before.clone()).unwrap();
    assert_eq!(rig.dictation.preview_view().unwrap().text, view.text);
    assert_eq!(
        rig.dictation.preview_submit(before, false, None),
        Err(PreviewError::Busy)
    );
    // 에디터가 결과를 적용하기 전에 앱이 끝나도 말한 것을 잃지 않는다.
    rig.dictation
        .close_preview_on_exit(Duration::from_secs(5))
        .await;
    let done = within(processing).await.unwrap();
    assert_eq!(
        rig.corrections(&done.id)[0].corrected_text.expose(),
        &view.text
    );
}

/// 기록하는 조작은 일어난 순서이고 글이 들어 있지 않다. 직접 고친 것은 몇 번이든 하나로 센다.
#[tokio::test]
async fn ops_are_in_order_and_hold_no_text() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.type_text("오늘 봐요.");
    rig.say("내일도요").await;
    rig.select("오늘");
    rig.say("어제").await;
    rig.type_text("어제 봐요. 내일도요!");
    rig.submit(false, None).unwrap();
    let done = processing.await.unwrap();
    assert_eq!(
        rig.corrections(&done.id)[0]
            .edit_ops_json
            .as_ref()
            .unwrap()
            .expose(),
        r#"[{"op":"edit"},{"op":"append"},{"op":"respeak"},{"op":"edit"}]"#
    );
    assert_eq!(rig.row(&done.id).fields.preview_edit_count, Some(3));
}

/// 고쳤다가 정리 결과와 같은 글로 돌아왔으면 고치지 않은 것이다.
#[tokio::test]
async fn editing_back_to_the_result_is_not_a_correction() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.type_text("고친 글");
    rig.type_text(CLEANED);
    rig.submit(false, None).unwrap();
    let done = processing.await.unwrap();
    assert!(rig.corrections(&done.id).is_empty());
    assert_eq!(rig.row(&done.id).fields.preview_edit_count, Some(0));
}

/// 정리가 실패해 원문으로 연 패널도 고치고 넣을 수 있다.
#[tokio::test]
async fn a_panel_with_the_raw_text_can_be_edited() {
    let rig = preview_rig("preview", vec![slack()]);
    rig.llm.set(FakeLlm::new(
        "anthropic-fast",
        vec![llm_err(ProviderError::unavailable("http 503"))],
    ));
    let processing = rig.speak();
    let view = rig.wait_preview().await;
    assert_eq!(view.text, LONG_REPLACED);
    assert!(view.header.llm_note.unwrap().starts_with("fallback_"));
    rig.type_text("고친 글");
    rig.submit(false, None).unwrap();
    let done = processing.await.unwrap();
    assert_eq!(rig.output.pasted_texts(), vec!["고친 글"]);
    assert_eq!(
        rig.corrections(&done.id)[0].corrected_text.expose(),
        "고친 글"
    );
}

/// 음성 수정의 녹음은 `retry_last` 의 녹음이 아니다 — 패널을 닫은 뒤 `retry_last` 는 원래 발화를 다시 처리한다.
#[tokio::test]
async fn retry_last_still_has_the_first_recording() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.say("확인 부탁해").await;
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();

    *rig.stt.words.lock().unwrap() = LONG_WORDS.to_vec();
    // 다시 처리한 발화도 미리보기 프로필이라 패널을 띄운다.
    let retried = rig.retry().expect("retry starts");
    rig.wait_preview().await;
    rig.dictation.preview_cancel().unwrap();
    retried.await.unwrap();
    let replays = rig.recorder.replays.lock().unwrap();
    assert_eq!(replays.len(), 1);
    // 첫 녹음(원래 발화)의 값이다. 음성 수정의 녹음은 둘째 녹음이다.
    assert_eq!(replays[0].pcm.as_slice(), &recorded_pcm(0.25)[..]);
    assert_eq!(rig.recorder.sources.lock().unwrap().len(), 2);
}

/// 음성 수정도 같은 전사기를 지나므로, 짧은 조각이 앞 문맥을 되풀이하면 지운다(D-61, 결함 2).
#[tokio::test]
async fn a_voice_edit_chunk_repeating_its_context_is_dropped() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.type_text("");
    // 가짜 녹음의 조각은 100ms 씩이다. 둘째 조각이 첫째 문장을 되풀이한다.
    *rig.stt.words.lock().unwrap() = vec!["확인 부탁해", "확인 부탁해"];
    rig.start_recording();
    rig.lock_editor();
    rig.dictation.handle(&record(CommandKind::Stop));
    assert_eq!(rig.wait_idle().await.text, "확인 부탁해");
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}

/// 글을 모두 고르고 말하면 글 전체가 바뀐다.
#[tokio::test]
async fn a_respeak_of_the_whole_text_replaces_it() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.type_text("전부 고친 글\n둘째 줄");
    rig.select("전부 고친 글\n둘째 줄");
    let view = rig.say("확인 부탁해").await;
    assert_eq!(view.note, None);
    assert_eq!(view.text, "확인 부탁해");
    rig.submit(false, None).unwrap();
    processing.await.unwrap();
    assert_eq!(rig.output.pasted_texts(), vec!["확인 부탁해"]);
}

/// 패널이 열린 동안에는 같은 자리의 알약을 띄우지 않는다 — 음성 수정의 녹음과 처리, 뒤 발화의 처리, 거절한 단축키의 알림
/// 모두. 패널이 닫히면 아직 처리 중인 뒤 발화의 알약이 돌아온다.
#[tokio::test]
async fn no_pill_while_the_panel_is_open() {
    let rig = preview_rig("auto", vec![slack()]);
    rig.llm.set(slow_llm(&[5, 600, 5]));
    let first = rig.speak_with_tab();
    *rig.stt.later_delay.lock().unwrap() = Some(Duration::from_millis(100));
    let second = rig.speak();
    *rig.stt.later_delay.lock().unwrap() = None;
    rig.wait_preview().await;
    until("the pill is hidden", || {
        rig.last_pill() == Some(PillState::Hidden)
    })
    .await;
    let pills = rig.ui.pills.lock().unwrap().len();
    let cleaning = || {
        let state = rig.dictation.lock();
        let cleaning = state.processing_pills.values().filter(|pill| {
            matches!(
                pill,
                PillState::Processing {
                    stage: PillStage::Cleaning { llm: Some(_), .. },
                    ..
                }
            )
        });
        cleaning.count() == 2
    };
    until("the later one is being cleaned too", cleaning).await;
    rig.say("확인 부탁해").await;
    assert!(rig.retry().is_none());
    rig.press(HotkeyAction::EditSelection);
    assert_eq!(rig.ui.pills.lock().unwrap().len(), pills);

    rig.dictation.preview_cancel().unwrap();
    finished(first).await;
    let shown = rig.ui.pills.lock().unwrap()[pills..].to_vec();
    assert!(
        matches!(
            shown.first(),
            Some(PillState::Processing {
                profile: Some(p),
                stage: PillStage::Cleaning { .. },
                ..
            }) if p.id == "messenger"
        ),
        "{shown:?}"
    );
    assert_eq!(finished(second).await.status, UtteranceStatus::Inserted);
}

/// 음성 수정을 녹음하는 동안 뒤 발화의 글이 패널을 기다리기 시작해도 녹음 알약이 패널을 덮지 않는다.
#[tokio::test]
async fn a_text_waiting_behind_a_voice_edit_shows_no_pill() {
    let rig = preview_rig("preview", vec![slack()]);
    rig.llm.set(slow_llm(&[5, 200, 5]));
    let first = rig.speak();
    let second = rig.speak();
    rig.wait_preview().await;
    until("the pill is hidden", || {
        rig.last_pill() == Some(PillState::Hidden)
    })
    .await;
    let pills = rig.ui.pills.lock().unwrap().len();
    rig.start_recording();
    assert_eq!(rig.waiting(Waiting::Panel), 0);
    rig.wait_panels_waiting(1).await;
    assert!(rig.dictation.is_recording());
    assert_eq!(rig.ui.pills.lock().unwrap().len(), pills);
    rig.dictation.preview_cancel().unwrap();
    rig.submit_next(first).await;
    rig.submit_next(second).await;
}

/// 패널이 열린 동안 끝난 다른 발화의 실패는 패널 안에 보이고, 기다리는 수도 다시 읽게 한다.
#[tokio::test]
async fn a_failure_behind_the_panel_shows_inside_it() {
    let rig = preview_rig("auto", vec![slack()]);
    let first = rig.speak_with_tab();
    // 녹음이 끝나는 순간 앞 발화의 패널이 열리므로 이 발화는 패널이 열린 동안 끝난다.
    rig.stt.words.lock().unwrap().clear();
    rig.start_recording();
    rig.wait_panels_waiting(1).await;
    let second = rig.press(HotkeyAction::Finish).expect("processing");
    rig.wait_preview().await;
    assert_eq!(finished(second).await.status, UtteranceStatus::Empty);
    let view = rig.dictation.preview_view().unwrap();
    assert_eq!(view.behind, vec![Notice::NothingHeard]);
    assert_eq!(view.waiting, 0);
    assert!(!rig.ui.changed.lock().unwrap().is_empty());
    let pills = rig.ui.pills.lock().unwrap().clone();
    assert!(
        !pills.iter().any(|p| matches!(p, PillState::Notice { .. })),
        "{pills:?}"
    );
    rig.dictation.preview_cancel().unwrap();
    finished(first).await;
}

/// `1`~`9` 는 지금 설정의 켜진 프로필 앞 9개이고 지금 결과를 낸 프로필을 표시한다.
#[tokio::test]
async fn reclean_numbers_are_the_enabled_profiles_in_order() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    let view = rig.wait_preview().await;
    let numbers: Vec<_> = view
        .profiles
        .iter()
        .map(|p| (p.number, p.id.as_str(), p.current))
        .collect();
    assert_eq!(
        numbers,
        vec![
            (1, "ai_coding", false),
            (2, "messenger", true),
            (3, "document", false)
        ]
    );
    for missing in [0, 4, 10] {
        assert_eq!(
            rig.dictation.preview_reclean(missing).map(|_| ()),
            Err(PreviewError::NoProfile)
        );
    }
    // 꺼진 프로필은 번호에서 빠지고 뒤가 당겨진다.
    rig.reload(|dir| {
        let path = dir.join("profiles.yaml");
        let text = fs::read_to_string(&path).unwrap().replacen(
            "    enabled: true\n",
            "    enabled: false\n",
            1,
        );
        fs::write(&path, text).unwrap();
    });
    let view = rig.dictation.preview_view().unwrap();
    let ids: Vec<_> = view.profiles.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["messenger", "document"]);
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}

/// 번호 칩·다시 정리 표시는 기본 프로필 이름 그대로인지(`name_is_default`)를 싣는다 — 화면은 그때만 화면 언어의 이름을
/// 보인다(D-70 「기본 프로필 이름」). 이름을 고친 프로필은 저장된 이름 그대로 보인다.
#[tokio::test]
async fn preview_profiles_carry_whether_the_name_is_the_default() {
    let rig = preview_rig("preview", vec![slack()]);
    rig.llm.set(FakeLlm::new(
        "anthropic-fast",
        vec![llm_ok(CLEANED), llm_ok(POLISHED), llm_ok(CLEANED)],
    ));
    let processing = rig.speak();
    let view = rig.wait_preview().await;
    assert!(
        view.profiles.iter().all(|p| p.name_is_default),
        "{:?}",
        view.profiles
    );
    rig.reload(|dir| {
        let path = dir.join("profiles.yaml");
        let text = fs::read_to_string(&path)
            .unwrap()
            .replace("    name: 문서\n", "    name: 내 문서\n");
        fs::write(&path, text).unwrap();
    });
    let view = rig.dictation.preview_view().unwrap();
    let flags: Vec<_> = view
        .profiles
        .iter()
        .map(|p| (p.id.as_str(), p.name.as_str(), p.name_is_default))
        .collect();
    assert_eq!(
        flags,
        vec![
            ("ai_coding", "AI 코딩 도구", true),
            ("messenger", "메신저", true),
            ("document", "내 문서", false)
        ]
    );
    let view = rig.dictation.preview_reclean(1).unwrap();
    assert!(
        matches!(
            &view.busy,
            Some(PreviewBusy::Recleaning { profile_id, profile, name_is_default: true, .. })
                if profile_id == "ai_coding" && profile == "AI 코딩 도구"
        ),
        "{:?}",
        view.busy
    );
    rig.wait_idle().await;
    let view = rig.dictation.preview_reclean(3).unwrap();
    assert!(
        matches!(
            &view.busy,
            Some(PreviewBusy::Recleaning { profile_id, name_is_default: false, .. }) if profile_id == "document"
        ),
        "{:?}",
        view.busy
    );
    rig.wait_idle().await;
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}

/// 다른 프로필로 다시 정리하면 앞 편집은 버리고(알림) 새 결과로 다시 채운다. 입력하면 발화의 LLM 기록·`final_text` 는
/// 마지막 정리의 것이고 `profile_id` 는 녹음한 프로필이다. 다시 정리만 하고 고치지 않았으면 수정 행이 없다.
#[tokio::test]
async fn reclean_with_another_profile_replaces_the_result() {
    let rig = preview_rig("preview", vec![slack()]);
    let llm = FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED), llm_ok(POLISHED)]);
    rig.llm.set(Arc::clone(&llm));
    let processing = rig.speak();
    let first = rig.wait_preview().await;
    rig.type_text("고친 문장.");
    let changed = rig.ui.changed.lock().unwrap().len();

    let view = rig.dictation.preview_reclean(3).unwrap();
    assert!(matches!(view.busy, Some(PreviewBusy::Recleaning { .. })));
    let view = rig.wait_idle().await;
    assert_eq!(
        outcome(&view),
        Some((EditKind::Reclean, 0, 6, POLISHED, false))
    );
    assert_eq!((view.text.as_str(), view.result), (POLISHED, 1));
    assert!(view.ops.is_empty());
    assert_eq!(view.note, Some(PreviewNote::DiscardedEdits { count: 1 }));
    assert_eq!(
        view.header.profile.as_ref().map(|p| p.id.as_str()),
        Some("document")
    );
    assert_eq!(view.header.llm_provider.as_deref(), Some("anthropic-fast"));
    assert_ne!(view.summary.prompt_version, first.summary.prompt_version);
    assert!(
        view.profiles
            .iter()
            .any(|p| p.id == "document" && p.current)
    );
    assert!(rig.ui.changed.lock().unwrap().len() > changed);
    // 정리 입력은 패널을 연 때와 같은 LLM 입력이다.
    assert_eq!(
        llm.last_user
            .lock()
            .unwrap()
            .as_deref()
            .map(|u| u.contains(LONG_REPLACED)),
        Some(true)
    );

    rig.submit(false, None).unwrap();
    let done = processing.await.unwrap();
    assert_eq!(rig.output.pasted_texts(), vec![POLISHED]);
    let row = rig.row(&done.id);
    assert_eq!(final_text(&row).as_deref(), Some(POLISHED));
    assert_eq!(row.fields.profile_id.as_deref(), Some("messenger"));
    assert_eq!(row.fields.llm_provider.as_deref(), Some("anthropic-fast"));
    assert_eq!(
        row.fields.prompt_version_id.map(|v| v.to_string()),
        view.summary.prompt_version
    );
    assert_eq!(row.fields.preview_edit_count, Some(0));
    assert!(rig.corrections(&done.id).is_empty());
}

/// 다시 정리를 되돌리면 글과 함께 프로필 표시와 기록에 남을 정리도 앞의 것이 된다. 다시 하면 뒤의 것이고, 또 정리하면
/// 새 번호다.
#[tokio::test]
async fn undoing_a_reclean_submits_the_earlier_result_and_profile() {
    let rig = preview_rig("preview", vec![slack()]);
    const THIRD: &str = "GitHub에 코드 올렸어. 확인 좀.";
    rig.llm.set(FakeLlm::new(
        "anthropic-fast",
        vec![llm_ok(CLEANED), llm_ok(POLISHED), llm_ok(THIRD)],
    ));
    let current = |view: &PreviewView| {
        let shown = view.header.profile.as_ref().map(|p| p.id.clone());
        let numbered = view.profiles.iter().find(|p| p.current);
        assert_eq!(numbered.map(|p| p.id.clone()), shown);
        shown.unwrap()
    };
    // 에디터의 되돌리기는 글·결과 번호·조작을 함께 되돌린다.
    let go_to = |text: &str, result: u32, ops: Vec<EditOpKind>| {
        let sync = PreviewSync {
            text: text.into(),
            from: 0,
            to: 0,
            head: 0,
            result,
            ops,
            ..rig.copy()
        };
        rig.dictation.preview_sync(sync).unwrap();
        rig.dictation.preview_view().unwrap()
    };
    let processing = rig.speak();
    let first = rig.wait_preview().await;
    rig.type_text("고친 글");
    rig.dictation.preview_reclean(3).unwrap();
    let second = rig.wait_idle().await;
    assert_eq!(current(&second), "document");

    let changed = rig.ui.changed.lock().unwrap().len();
    let undone = go_to("고친 글", 0, vec![EditOpKind::Edit]);
    assert_eq!(current(&undone), "messenger");
    assert_eq!(undone.summary.prompt_version, first.summary.prompt_version);
    assert_eq!(undone.note, None);
    assert_eq!(rig.ui.changed.lock().unwrap().len(), changed + 1);
    let redone = go_to(POLISHED, 1, vec![]);
    assert_eq!(current(&redone), "document");
    go_to("고친 글", 0, vec![EditOpKind::Edit]);

    rig.dictation.preview_reclean(3).unwrap();
    let third = rig.wait_idle().await;
    assert_eq!((third.text.as_str(), third.result), (THIRD, 2));
    let undone = go_to("고친 글", 0, vec![EditOpKind::Edit]);
    assert_eq!(current(&undone), "messenger");

    rig.submit(false, None).unwrap();
    let done = processing.await.unwrap();
    assert_eq!(rig.output.pasted_texts(), vec!["고친 글"]);
    let row = rig.row(&done.id);
    assert_eq!(final_text(&row).as_deref(), Some(CLEANED));
    assert_eq!(
        row.fields.prompt_version_id.map(|v| v.to_string()),
        first.summary.prompt_version
    );
    assert_eq!(row.fields.preview_edit_count, Some(1));
    assert_eq!(
        rig.corrections(&done.id)[0].corrected_text.expose(),
        "고친 글"
    );
}

/// 고른 프로필의 체인이 모두 실패하면 앞 결과를 그대로 두고 알린다. 지금 프로필 번호는 같은 프로필로 다시 정리한다.
#[tokio::test]
async fn a_failed_reclean_keeps_the_previous_result() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    let first = rig.wait_preview().await;
    // `ai_coding` 의 체인은 `local` 뿐이고 그 칸은 키 없는 가짜다.
    rig.dictation.preview_reclean(1).unwrap();
    let view = rig.wait_idle().await;
    assert_eq!(view.text, first.text);
    assert!(view.outcome.is_none());
    assert_eq!(view.note, Some(PreviewNote::RecleanFailed));
    assert_eq!(view.header, first.header);

    rig.llm.set(FakeLlm::new(
        "anthropic-fast",
        vec![llm_ok("GitHub에 코드 올렸어. 확인해 줄래?")],
    ));
    rig.dictation.preview_reclean(2).unwrap();
    let view = rig.wait_idle().await;
    assert_eq!(view.text, "GitHub에 코드 올렸어. 확인해 줄래?");
    assert_eq!(view.note, None);
    rig.submit(false, None).unwrap();
    let done = processing.await.unwrap();
    assert_eq!(
        final_text(&rig.row(&done.id)).as_deref(),
        Some("GitHub에 코드 올렸어. 확인해 줄래?")
    );
}

/// 정리가 꺼진 프로필로 다시 정리하면 사전 치환 뒤 원문이 결과다. 기록은 `disabled` 로 남는다.
#[tokio::test]
async fn reclean_with_a_profile_without_cleanup_shows_the_replaced_text() {
    let rig = rig_with(
        FakeSttSource::new(&LONG_WORDS),
        FakeOutput::new(vec![slack()]),
        |dir| {
            messenger_mode("preview")(dir);
            let path = dir.join("profiles.yaml");
            let text = fs::read_to_string(&path).unwrap().replace(
                "    llm: { style: polished }",
                "    llm: { style: polished, enabled: false }",
            );
            fs::write(&path, text).unwrap();
        },
    );
    rig.llm
        .set(FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED)]));
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.dictation.preview_reclean(3).unwrap();
    let view = rig.wait_idle().await;
    assert_eq!(view.text, LONG_REPLACED);
    assert_eq!(view.header.llm_note.as_deref(), Some("disabled"));
    rig.submit(false, None).unwrap();
    let done = processing.await.unwrap();
    let row = rig.row(&done.id);
    assert_eq!(final_text(&row).as_deref(), Some(LONG_REPLACED));
    assert_eq!(row.fields.llm_skipped_reason.as_deref(), Some("disabled"));
    assert_eq!(row.fields.llm_provider, None);
}

/// 다시 정리하는 동안 다른 작업을 받지 않고, 그동안의 `Esc` 는 다시 정리만 멈춰 앞 결과를 둔다.
#[tokio::test]
async fn cancel_during_reclean_keeps_the_previous_result() {
    let rig = preview_rig("preview", vec![slack()]);
    let slow = LlmStep {
        delay: Duration::from_secs(30),
        result: Ok(POLISHED),
    };
    rig.llm
        .set(FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED), slow]));
    let processing = rig.speak();
    let first = rig.wait_preview().await;
    rig.dictation.preview_reclean(3).unwrap();
    assert_eq!(
        rig.dictation.preview_voice_start(EditPurpose::Append),
        Err(PreviewError::Busy)
    );
    // 정리 요청이 나갈 때까지 기다린 뒤 멈춘다.
    tokio::time::sleep(Duration::from_millis(50)).await;
    rig.dictation.preview_cancel().unwrap();
    let view = tokio::time::timeout(Duration::from_secs(5), rig.wait_idle())
        .await
        .unwrap();
    assert_eq!(view.text, first.text);
    assert!(view.outcome.is_none());
    rig.submit(false, None).unwrap();
    processing.await.unwrap();
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
}

/// 멈춘 다시 정리가 늦게 끝나도 그 뒤에 바로 시작한 작업을 끝내지 않는다.
#[tokio::test]
async fn a_stopped_reclean_does_not_end_the_next_one() {
    let rig = preview_rig("preview", vec![slack()]);
    let step = |ms, text| LlmStep {
        delay: Duration::from_millis(ms),
        result: Ok(text),
    };
    rig.llm.set(FakeLlm::new(
        "anthropic-fast",
        vec![step(5, CLEANED), step(30_000, CLEANED), step(300, POLISHED)],
    ));
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.dictation.preview_reclean(3).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    rig.dictation.preview_cancel().unwrap();
    rig.dictation.preview_reclean(3).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(rig.dictation.preview_view().unwrap().busy.is_some());
    assert_eq!(rig.wait_idle().await.text, POLISHED);
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}

/// 다시 정리가 체인 맨 앞의 준비 운전을 기다리는 동안 패널에 「모델을 올리는 중」을 보인다(D-60).
#[tokio::test]
async fn reclean_waiting_for_the_warm_up_shows_loading_in_the_panel() {
    let rig = preview_rig("preview", vec![slack()]);
    let llm = FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED), llm_ok(POLISHED)]);
    rig.llm.set(Arc::clone(&llm));
    let processing = rig.speak();
    rig.wait_preview().await;
    let (done, abort) = (CancelToken::new(), CancelToken::new());
    rig.llm.warm_ups.lock().unwrap().insert(
        "anthropic-fast".into(),
        WarmUpRunning::new(done.clone(), abort),
    );
    let pills = rig.ui.pills.lock().unwrap().len();
    rig.dictation.preview_reclean(3).unwrap();
    for _ in 0..200 {
        if matches!(
            rig.dictation.preview_view().unwrap().busy,
            Some(PreviewBusy::Recleaning {
                loading_model: true,
                ..
            })
        ) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(matches!(
        rig.dictation.preview_view().unwrap().busy,
        Some(PreviewBusy::Recleaning {
            loading_model: true,
            ..
        })
    ));
    assert_eq!(llm.calls(), 1, "waits before sending");
    done.cancel();
    let view = rig.wait_idle().await;
    assert_eq!(view.text, POLISHED);
    // 알약은 건드리지 않는다(패널이 보인다).
    assert_eq!(rig.ui.pills.lock().unwrap().len(), pills);
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}

#[tokio::test]
async fn deleting_everything_and_entering_inserts_nothing() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.type_text(" \n ");
    rig.submit(false, None).unwrap();
    let done = processing.await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Cancelled);
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.corrections(&done.id).is_empty());
}

/// 앞 발화의 패널을 기다리는 뒤 발화가 있어도 전역 취소는 열린 패널만 취소한다(D-52 로 결과가 남는다). 뒤 발화는
/// 끊기지 않고 앞 패널이 닫힌 뒤 제 패널을 띄운다.
#[tokio::test]
async fn the_global_cancel_closes_the_panel_and_the_waiting_panel_opens_next() {
    let rig = preview_rig("preview", vec![slack()]);
    rig.llm.set(FakeLlm::new(
        "anthropic-fast",
        vec![LlmStep {
            delay: Duration::from_millis(100),
            result: Ok(CLEANED),
        }],
    ));
    let first = rig.speak();
    let second = rig.speak();
    let view = rig.wait_preview().await;
    // 뒤 발화도 정리를 마치고 패널 차례를 기다린다.
    tokio::time::sleep(Duration::from_millis(300)).await;
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    let first = finished(first).await;
    assert_eq!(first.id.to_string(), view.utterance_id);
    assert_eq!(first.status, UtteranceStatus::Cancelled);
    assert_eq!(final_text(&rig.row(&first.id)).as_deref(), Some(CLEANED));
    let next = rig.wait_preview().await;
    assert_ne!(next.utterance_id, view.utterance_id);
    rig.submit(false, None).unwrap();
    let second = finished(second).await;
    assert_eq!(second.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
}

/// D-59: 다른 발화 없이 패널만 열려 있어도 전역 `cancel` 이 등록돼 있고(`Tab` 은 아님), 누르면 패널 `Esc` 와 같게
/// 닫는다 — 결과는 기록에 「취소」로 남고(D-52) `paste_last` 로 붙는다. 패널이 닫히면 `cancel` 도 내린다.
#[tokio::test]
async fn the_global_cancel_closes_a_lone_panel_and_keeps_its_result() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    assert_eq!(
        *rig.hotkeys.busy.lock().unwrap(),
        vec![HotkeyBusy::Recording, HotkeyBusy::CancelOnly]
    );

    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    let done = finished(processing).await;

    assert_eq!(done.status, UtteranceStatus::Cancelled);
    assert!(rig.output.pasted_texts().is_empty());
    assert_eq!(final_text(&rig.row(&done.id)).as_deref(), Some(CLEANED));
    assert_eq!(rig.ui.previews.lock().unwrap().last(), Some(&None));
    assert_eq!(
        rig.hotkeys.busy.lock().unwrap().last(),
        Some(&HotkeyBusy::Idle)
    );
    let pasted = rig
        .dictation
        .handle(&command(HotkeyAction::PasteLast, CommandKind::Trigger))
        .unwrap()
        .await
        .unwrap();
    assert_eq!(pasted.id, done.id);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
}

/// D-59: 패널이 키를 가진 동안은 전역 `cancel` 을 내려(`Idle`) 패널의 `Esc` 가 모드대로 동작하게 하고, 키를 잃으면
/// 다시 등록하고(`CancelOnly`), 다시 얻으면 내린다. 닫힌 뒤 늦게 온 키 알림은 아무것도 바꾸지 않는다.
#[tokio::test]
async fn the_global_cancel_is_registered_only_while_the_panel_lacks_key() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let busy = || rig.hotkeys.busy.lock().unwrap().clone();
    assert_eq!(busy(), vec![HotkeyBusy::Recording, HotkeyBusy::CancelOnly]);

    rig.dictation.preview_key_changed(true);
    assert_eq!(busy().last(), Some(&HotkeyBusy::Idle));
    rig.dictation.preview_key_changed(false);
    assert_eq!(busy().last(), Some(&HotkeyBusy::CancelOnly));
    rig.dictation.preview_key_changed(true);
    assert_eq!(
        busy(),
        vec![
            HotkeyBusy::Recording,
            HotkeyBusy::CancelOnly,
            HotkeyBusy::Idle,
            HotkeyBusy::CancelOnly,
            HotkeyBusy::Idle,
        ]
    );

    rig.dictation.preview_cancel().unwrap();
    let done = finished(processing).await;
    assert_eq!(done.status, UtteranceStatus::Cancelled);
    let before = busy();
    assert_eq!(before.last(), Some(&HotkeyBusy::Idle));
    rig.dictation.preview_key_changed(false);
    assert_eq!(busy(), before);
}

/// D-59: 같은 키가 전역 `cancel` 과 패널 `Esc` 로 함께 오거나 빠르게 두 번 눌려도 패널은 한 번만 닫히고, 패널 뒤에서
/// 기다리던 다음 발화는 취소되지 않는다.
#[tokio::test]
async fn cancel_twice_closes_the_panel_once_and_spares_the_next_utterance() {
    let rig = preview_rig("preview", vec![slack()]);
    rig.llm.set(FakeLlm::new(
        "anthropic-fast",
        vec![LlmStep {
            delay: Duration::from_millis(100),
            result: Ok(CLEANED),
        }],
    ));
    let first = rig.speak();
    let second = rig.speak();
    let view = rig.wait_preview().await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    let _ = rig.dictation.preview_cancel();
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));

    let first = finished(first).await;
    assert_eq!(first.id.to_string(), view.utterance_id);
    assert_eq!(first.status, UtteranceStatus::Cancelled);
    let next = rig.wait_preview().await;
    assert_ne!(next.utterance_id, view.utterance_id);
    rig.submit(false, None).unwrap();
    let second = finished(second).await;
    assert_eq!(second.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    let previews = rig.ui.previews.lock().unwrap().clone();
    assert_eq!(
        previews.iter().filter(|p| p.is_none()).count(),
        2,
        "{previews:?}"
    );
}

impl Rig {
    /// 녹음 중에 `Tab` 을 눌러(이번만 미리보기) 처리를 시작한다.
    fn speak_with_tab(&self) -> JoinHandle<Processed> {
        assert!(self.dictation.handle(&record(CommandKind::Start)).is_none());
        self.dictation
            .handle(&command(HotkeyAction::Preview, CommandKind::Trigger));
        self.dictation
            .handle(&record(CommandKind::Stop))
            .expect("stop starts processing")
    }
}

// --- 녹음 끝내고 제출(`Enter`)·이번만 미리보기 켜고 끄기 ------------------------------------------

impl Rig {
    fn press(&self, action: HotkeyAction) -> Option<JoinHandle<Processed>> {
        self.dictation
            .handle(&command(action, CommandKind::Trigger))
    }

    fn start_recording(&self) {
        assert!(self.dictation.handle(&record(CommandKind::Start)).is_none());
        assert!(self.dictation.is_recording());
    }

    /// 단축키 쪽에 녹음이 밖에서 끝났다고 알린 횟수.
    fn ended(&self) -> usize {
        self.hotkeys.ended.load(Ordering::SeqCst)
    }

    fn record_styles(&self) -> Vec<Option<RecordStyle>> {
        let finished = self.ui.finished.lock().unwrap();
        finished.iter().map(|f| f.record_style).collect()
    }
}

#[tokio::test]
async fn enter_finishes_and_inserts() {
    let rig = preview_rig("auto", vec![slack()]);
    rig.start_recording();
    let processing = rig.press(HotkeyAction::Finish).expect("processing");
    assert!(!rig.dictation.is_recording());
    // 녹음이 끝나는 즉시 `Enter` 를 쓰지 않는 단계로 내린다.
    assert_eq!(
        rig.hotkeys.busy.lock().unwrap().last(),
        Some(&HotkeyBusy::CancelOnly)
    );
    assert_eq!(rig.ended(), 1);
    let done = within(processing).await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    assert!(
        !rig.output.pasted_options()[0].paste.press_enter,
        "입력 뒤 Enter 는 프로필이 정한다"
    );
    assert_eq!(rig.record_styles(), [Some(RecordStyle::Tapped)]);
}

#[tokio::test]
async fn enter_opens_the_preview_when_previewing() {
    let rig = preview_rig("auto", vec![slack()]);
    rig.start_recording();
    rig.press(HotkeyAction::Preview);
    let processing = rig.press(HotkeyAction::Finish).expect("processing");
    rig.wait_preview().await;
    assert!(rig.output.pasted_texts().is_empty());
    rig.dictation.preview_cancel().unwrap();
    within(processing).await.unwrap();
    assert!(rig.output.pasted_texts().is_empty());
}

/// 녹음 키를 누른 채 `Enter` 나 알약의 「완료」로 끝냈다. 뒤이어 온 녹음 키의 종료와 두 번째 `Enter` 는 아무 일도
/// 하지 않는다.
#[tokio::test]
async fn finishing_while_the_record_key_is_held_ends_once() {
    let rig = preview_rig("auto", vec![slack()]);
    rig.start_recording();
    let processing = rig
        .dictation
        .finish_recording(Instant::now(), None)
        .expect("processing");
    assert!(rig.dictation.handle(&record(CommandKind::Stop)).is_none());
    assert!(rig.press(HotkeyAction::Finish).is_none());
    assert!(!rig.dictation.is_recording());
    assert_eq!(rig.ended(), 1);
    within(processing).await.unwrap();
    assert_eq!(rig.utterance_count(), 1);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
}

/// 알약 단추는 단축키와 다른 스레드에서 온다. 동시에 와도 끝내는 것은 하나다.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn simultaneous_finishes_end_the_recording_once() {
    for _ in 0..20 {
        let rig = preview_rig("auto", vec![slack()]);
        rig.start_recording();
        let barrier = std::sync::Barrier::new(3);
        let started: Vec<_> = std::thread::scope(|scope| {
            let finishers = [
                scope.spawn(|| {
                    barrier.wait();
                    rig.dictation.finish_recording(Instant::now(), None)
                }),
                scope.spawn(|| {
                    barrier.wait();
                    rig.press(HotkeyAction::Finish)
                }),
                scope.spawn(|| {
                    barrier.wait();
                    rig.dictation.handle(&record(CommandKind::Stop))
                }),
            ];
            finishers
                .into_iter()
                .filter_map(|finisher| finisher.join().unwrap())
                .collect()
        });
        assert_eq!(started.len(), 1);
        for processing in started {
            within(processing).await.unwrap();
        }
        assert_eq!(rig.utterance_count(), 1);
        assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    }
}

/// 취소와 `Enter` 가 어느 차례로 와도 취소한 것은 입력되지 않는다.
#[tokio::test]
async fn cancel_wins_over_enter_in_either_order() {
    let rig = preview_rig("auto", vec![slack()]);
    rig.start_recording();
    rig.press(HotkeyAction::Cancel);
    assert!(rig.press(HotkeyAction::Finish).is_none());
    until("the cancelled recording settles", || {
        !rig.dictation.is_busy()
    })
    .await;
    assert!(rig.output.pasted_texts().is_empty());

    rig.start_recording();
    let processing = rig.press(HotkeyAction::Finish).expect("processing");
    rig.press(HotkeyAction::Cancel);
    let done = within(processing).await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Cancelled);
    assert!(rig.output.pasted_texts().is_empty());
}

#[tokio::test]
async fn finish_without_a_recording_does_nothing() {
    let rig = preview_rig("auto", vec![slack()]);
    assert!(
        rig.dictation
            .finish_recording(Instant::now(), None)
            .is_none()
    );
    assert!(rig.press(HotkeyAction::Finish).is_none());
    assert_eq!(rig.ended(), 0);
    assert!(rig.ui.pills.lock().unwrap().is_empty());
    assert_eq!(rig.utterance_count(), 0);
}

#[tokio::test]
async fn preview_key_toggles() {
    let rig = preview_rig("auto", vec![slack()]);
    rig.start_recording();
    rig.press(HotkeyAction::Preview);
    rig.press(HotkeyAction::Preview);
    within(rig.press(HotkeyAction::Finish).unwrap())
        .await
        .unwrap();
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    assert!(rig.ui.previews.lock().unwrap().is_empty());

    // 세 번 누르면 다시 켜진다.
    rig.start_recording();
    for _ in 0..3 {
        rig.dictation.toggle_preview_this_time(None);
    }
    let processing = rig.press(HotkeyAction::Finish).unwrap();
    rig.wait_preview().await;
    rig.dictation.preview_cancel().unwrap();
    within(processing).await.unwrap();
}

/// 늘 미리보기인 녹음(프로필이 `preview`, 명령 방식)과 다시 말하기에서는 눌러도 바뀌지 않는다.
#[tokio::test]
async fn the_preview_key_changes_nothing_when_the_mode_is_already_decided() {
    let this_time = |rig: &Rig| {
        let state = rig.dictation.lock();
        let active = state.recording.as_ref().expect("recording");
        active.job.this_time.load(Ordering::SeqCst)
    };
    let rig = preview_rig("preview", vec![slack()]);
    rig.start_recording();
    rig.press(HotkeyAction::Preview);
    assert!(!this_time(&rig), "프로필이 preview");
    let processing = rig.press(HotkeyAction::Finish).unwrap();
    rig.wait_preview().await;

    rig.start_recording();
    rig.press(HotkeyAction::Preview);
    assert!(!this_time(&rig), "다시 말하기");
    rig.press(HotkeyAction::Cancel);
    rig.wait_idle().await;
    rig.dictation.preview_cancel().unwrap();
    within(processing).await.unwrap();

    let rig = command_rig(FakeOutput::new(vec![slack()]).selecting(SELECTED, true));
    assert!(
        rig.dictation
            .handle(&edit_selection(CommandKind::Start))
            .is_none()
    );
    rig.press(HotkeyAction::Preview);
    assert!(!this_time(&rig), "명령 방식");
    let processing = rig.press(HotkeyAction::Finish).expect("processing");
    rig.wait_preview().await;
    rig.dictation.preview_cancel().unwrap();
    within(processing).await.unwrap();
}

/// 패널의 음성 수정 녹음도 `Enter` 로 끝난다. 패널은 열린 채이고 새 발화는 없다.
#[tokio::test]
async fn enter_finishes_a_voice_edit() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    *rig.stt.words.lock().unwrap() = vec!["확인 부탁해"];
    rig.select("확인해 줄래?");
    rig.start_recording();
    rig.lock_editor();
    let ended = rig.ended();
    assert!(rig.press(HotkeyAction::Finish).is_some());
    assert!(!rig.dictation.is_recording());
    assert_eq!(rig.ended(), ended + 1);
    // 이어서 온 녹음 키의 뗌은 아무 일도 하지 않는다.
    assert!(rig.dictation.handle(&record(CommandKind::Stop)).is_none());
    let view = rig.wait_idle().await;
    assert_eq!(view.text, "GitHub에 코드를 올렸어. 확인 부탁해");
    // 패널의 「완료」도 단축키가 시작한 녹음을 끝내고 단축키 상태를 되돌린다.
    rig.start_recording();
    rig.lock_editor();
    rig.dictation.preview_voice_stop();
    assert_eq!(rig.ended(), ended + 2);
    rig.wait_idle().await;
    rig.submit(false, None).unwrap();
    within(processing).await.unwrap();
    assert_eq!(rig.utterance_count(), 1);
}

// --- 녹음 단축키로 패널의 녹음 끝내기 ------------------------------------------------------------

/// 등록만 받아 주는 등록기.
struct AnyKeys(u32);

impl KeyRegistrar for AnyKeys {
    type Id = u32;

    fn register(&mut self, _hotkey: handy_keys::Hotkey) -> Result<u32, String> {
        self.0 += 1;
        Ok(self.0)
    }

    fn unregister(&mut self, _id: u32) {}
}

/// 실제 단축키 상태 기계를 거쳐 녹음 단축키를 누른다. 앱처럼 명령을 넘긴 뒤에 「녹음이 끝났다」를 상태 기계에 알린다.
struct Keyboard<'a> {
    rig: &'a Rig,
    router: HotkeyRouter<AnyKeys>,
    mode: HotkeyMode,
    now: std::time::Instant,
    /// 라우터가 찍은 시각 → 넘긴 명령의 시각. 조합은 이것으로 앞 명령을 가리킨다.
    sent: Vec<(std::time::Instant, std::time::Instant)>,
}

impl<'a> Keyboard<'a> {
    fn new(rig: &'a Rig, mode: HotkeyMode) -> Self {
        let now = std::time::Instant::now();
        let mut router = HotkeyRouter::new(AnyKeys(0), Platform::MacOs);
        let bindings = record_actions()
            .into_iter()
            .map(|action| RegisteredHotkey {
                keys: keys_of(&action).into(),
                action,
                mode,
                origin: HotkeyOrigin {
                    file: FileKind::Config,
                    path: KeyPath::root(),
                },
            })
            .collect();
        let reports = router.set_bindings(bindings, now);
        assert!(reports.iter().all(|r| r.result.is_ok()), "{reports:?}");
        Self {
            rig,
            router,
            mode,
            now,
            sent: Vec::new(),
        }
    }

    fn edge(&mut self, action: &HotkeyAction, edge: KeyEdge, after_ms: u64) {
        self.now += Duration::from_millis(after_ms);
        let command = self.router.on_action(action, edge, self.now);
        self.send(command);
    }

    /// 화면이 `action` 을 누른 채 온 다른 키를 받았다고 알린다. 그 누름은 앱이 가로챘다.
    fn other_key(&mut self, action: &HotkeyAction, after_ms: u64) {
        self.other_key_with(&[(action, true)], after_ms);
    }

    /// 화면이 보기에 누르고 있던 녹음 단축키와, 그 누름을 앱이 가로챘는지.
    fn other_key_with(&mut self, held: &[(&HotkeyAction, bool)], after_ms: u64) {
        let held: Vec<_> = held
            .iter()
            .map(|(action, intercepted)| HeldHotkey {
                keys: keys_of(action).into(),
                intercepted: *intercepted,
            })
            .collect();
        self.now += Duration::from_millis(after_ms);
        let command = self.router.chord(&held, self.now);
        self.send(command);
    }

    fn send(&mut self, command: Option<HotkeyCommand>) {
        let ended = self.rig.ended();
        if let Some(mut command) = command {
            let sent = self.sent.iter().find(|(at, _)| *at == command.at);
            let real = sent.map_or_else(std::time::Instant::now, |(_, real)| *real);
            self.sent.push((command.at, real));
            command.at = real;
            drop(self.rig.dictation.handle(&command));
        }
        if self.rig.ended() != ended {
            self.router.recording_ended();
        }
    }

    /// 그 단축키로 녹음을 시작하거나 끝내는 짧은 누름 한 번(`double_tap` 은 두 번 탭).
    fn tap(&mut self, action: &HotkeyAction) {
        self.edge(action, KeyEdge::Pressed, 1000);
        self.edge(action, KeyEdge::Released, 80);
        if self.mode == HotkeyMode::DoubleTap {
            self.edge(action, KeyEdge::Pressed, 80);
            self.edge(action, KeyEdge::Released, 80);
        }
    }

    /// 누르고 말하는 방식이면 누른 채 두고, 아니면 [`Self::tap`] 으로 시작한다.
    fn begin(&mut self, action: &HotkeyAction) {
        if self.mode == HotkeyMode::PushToTalk {
            self.edge(action, KeyEdge::Pressed, 1000);
        } else {
            self.tap(action);
        }
    }
}

fn record_actions() -> [HotkeyAction; 3] {
    [
        HotkeyAction::Record,
        HotkeyAction::Profile("ai_coding".into()),
        HotkeyAction::EditSelection,
    ]
}

/// [`Keyboard`] 가 그 동작에 등록한 키. 화면이 받는 정규 표기다.
fn keys_of(action: &HotkeyAction) -> &'static str {
    match action {
        HotkeyAction::Record => "right_alt",
        HotkeyAction::Profile(_) => "right_cmd",
        _ => "ctrl+alt+e",
    }
}

const HOTKEY_MODES: [HotkeyMode; 4] = [
    HotkeyMode::Hybrid,
    HotkeyMode::PushToTalk,
    HotkeyMode::Toggle,
    HotkeyMode::DoubleTap,
];

impl Rig {
    fn recordings(&self) -> usize {
        self.recorder.sources.lock().unwrap().len()
    }

    /// 녹음이 끝났고 새로 시작되지 않았다. 패널의 작업이 끝날 때까지 기다린다.
    async fn ended_once(&self, recordings: usize, what: &str) {
        assert!(!self.dictation.is_recording(), "{what}: 끝나야 한다");
        assert_eq!(self.recordings(), recordings, "{what}: 새 녹음");
        within(self.wait_idle()).await;
    }
}

/// `⌘K`·`⌘J`·`⌘R`·단추로 시작한 녹음도 어느 녹음 단축키든 한 번 누르면 끝난다. 길게 눌러도 뗌은 아무 일도 하지 않고,
/// 다음 누름 한 번이 새 녹음을 시작한다.
#[tokio::test]
async fn one_press_of_any_record_key_ends_a_voice_edit_started_in_the_panel() {
    for mode in HOTKEY_MODES {
        for action in record_actions() {
            let what = format!("{mode:?} {action:?}");
            let rig = preview_rig("preview", vec![slack()]);
            let processing = rig.speak();
            rig.wait_preview().await;
            let mut keys = Keyboard::new(&rig, mode);
            for held_ms in [80, 2000] {
                rig.type_text("고칠 글 둘");
                rig.select("글");
                rig.dictation.preview_voice_start(EditPurpose::All).unwrap();
                rig.lock_editor();
                let recordings = rig.recordings();
                if mode == HotkeyMode::DoubleTap {
                    keys.tap(&action);
                } else {
                    keys.edge(&action, KeyEdge::Pressed, 1000);
                    assert!(!rig.dictation.is_recording(), "{what}: 누르는 순간 끝난다");
                    keys.edge(&action, KeyEdge::Released, held_ms);
                }
                rig.ended_once(recordings, &what).await;

                rig.type_text("고칠 글 둘");
                rig.select("글");
                keys.begin(&action);
                assert!(rig.dictation.is_recording(), "{what}: 다음 누름 한 번");
                rig.lock_editor();
                match mode {
                    HotkeyMode::PushToTalk => keys.edge(&action, KeyEdge::Released, 900),
                    _ => keys.tap(&action),
                }
                rig.ended_once(recordings + 1, &what).await;
            }
            rig.close(processing).await;
        }
    }
}

/// 한 녹음 단축키로 시작한 음성 수정을 다른 녹음 단축키로도 끝낸다. 시작한 키를 누른 채여도 같고, 그 키를 떼도 아무 일이
/// 없다.
#[tokio::test]
async fn another_record_key_ends_a_voice_edit_started_by_a_record_key() {
    for mode in HOTKEY_MODES {
        for starter in record_actions() {
            for ender in record_actions().into_iter().filter(|a| *a != starter) {
                let what = format!("{mode:?} {starter:?} → {ender:?}");
                let rig = preview_rig("preview", vec![slack()]);
                let processing = rig.speak();
                rig.wait_preview().await;
                let mut keys = Keyboard::new(&rig, mode);
                rig.select("확인해");
                keys.begin(&starter);
                assert!(rig.dictation.is_recording(), "{what}");
                rig.lock_editor();
                let recordings = rig.recordings();
                keys.tap(&ender);
                if mode == HotkeyMode::PushToTalk {
                    keys.edge(&starter, KeyEdge::Released, 500);
                }
                rig.ended_once(recordings, &what).await;

                rig.type_text("고칠 글");
                rig.select("글");
                keys.begin(&starter);
                assert!(rig.dictation.is_recording(), "{what}: 다음 누름 한 번");
                rig.dictation.preview_cancel().unwrap();
                rig.close(processing).await;
            }
        }
    }
}

/// 수정 키만 쓴 두 녹음 단축키. `ctrl+alt+e` 는 조합이 되지 않는다.
fn modifier_actions() -> [HotkeyAction; 2] {
    let [record, profile, _] = record_actions();
    [record, profile]
}

/// 누른 채 다른 키가 오면 조합이다. 방금 시작한 녹음은 흔적 없이 사라지고 그 키의 조작이 한 번 된다. 떼어도 아무 일이 없고
/// 다음 누름 한 번이 새 녹음을 시작한다. 알림이 뗌보다 늦게 와도 같다.
#[tokio::test]
async fn a_chord_drops_the_recording_its_press_started() {
    for mode in HOTKEY_MODES {
        for action in modifier_actions() {
            for late in [false, true] {
                let what = format!("{mode:?} {action:?} late={late}");
                let rig = preview_rig("preview", vec![slack()]);
                let processing = rig.speak();
                rig.wait_preview().await;
                let mut keys = Keyboard::new(&rig, mode);
                rig.type_text("고칠 글 둘");
                rig.select("글");
                // 앞 수정이 실패해 같은 말로 다시 할 수 있는 채다.
                rig.answers(vec![llm_err(ProviderError::unavailable("http 503"))]);
                let before = rig.ask(EditPurpose::All, ASKED).await;
                assert!(matches!(before.note, Some(PreviewNote::VoiceFailed { .. })));
                let recordings = rig.recordings();
                let finished = rig.ui.finished.lock().unwrap().len();

                keys.edge(&action, KeyEdge::Pressed, 1000);
                let starts = mode != HotkeyMode::DoubleTap;
                assert_eq!(rig.dictation.is_recording(), starts, "{what}");
                if starts {
                    // 화면이 잠근 글을 이미 보냈다.
                    rig.lock_editor();
                    assert!(held(&rig), "{what}");
                }
                if late {
                    keys.edge(&action, KeyEdge::Released, 40);
                    keys.other_key(&action, 40);
                } else {
                    keys.other_key(&action, 40);
                    assert!(!rig.dictation.is_recording(), "{what}");
                    keys.edge(&action, KeyEdge::Released, 40);
                }
                assert!(!rig.dictation.is_recording(), "{what}");
                let mut after = rig.dictation.preview_view().unwrap();
                after.revision = before.revision;
                assert!(after == before, "{what}: 글·목적·알림이 그대로다");
                assert_eq!(rig.recordings(), recordings + usize::from(starts), "{what}");

                // 조작이 된다: 이어서 시작한 음성 수정이 그 누름의 뗌에 끝나지 않는다.
                rig.type_text("고칠 글 둘");
                rig.answers(vec![llm_ok("새 글")]);
                rig.dictation.preview_voice_start(EditPurpose::All).unwrap();
                rig.lock_editor();
                assert!(rig.dictation.is_recording(), "{what}");
                rig.dictation.preview_voice_stop();
                assert_eq!(within(rig.wait_idle()).await.text, "새 글", "{what}");

                let recordings = rig.recordings();
                keys.now -= Duration::from_millis(900);
                keys.begin(&action);
                assert_eq!(rig.recordings(), recordings + 1, "{what}: 다음 누름 한 번");
                assert!(rig.dictation.is_recording(), "{what}");
                rig.dictation.preview_cancel().unwrap();
                assert_eq!(rig.ui.finished.lock().unwrap().len(), finished, "{what}");
                assert_eq!(
                    rig.dictation.preview_view().unwrap().ops,
                    [EditOpKind::Edit, EditOpKind::EditAll]
                );
                rig.submit(false, None).unwrap();
                within(processing).await.unwrap();
                assert_eq!(rig.output.pasted_texts(), vec!["새 글"], "{what}");
                assert_eq!(rig.utterance_count(), 1, "{what}");
            }
        }
    }
}

/// 패널의 녹음이 녹음 키를 누른 채인 것으로 보인다.
fn held(rig: &Rig) -> bool {
    matches!(
        rig.dictation.preview_view().unwrap().busy,
        Some(PreviewBusy::Voice {
            stage: VoiceStage::Recording { held: true, .. },
            ..
        })
    )
}

/// 다른 키 없이 떼면 조합이 아니다. 짧게 누르면 이어 녹음하고 길게 누르면 뗄 때 끝난다.
#[tokio::test]
async fn a_record_key_alone_still_records() {
    for mode in HOTKEY_MODES {
        for action in modifier_actions() {
            let what = format!("{mode:?} {action:?}");
            let rig = preview_rig("preview", vec![slack()]);
            let processing = rig.speak();
            rig.wait_preview().await;
            let mut keys = Keyboard::new(&rig, mode);
            keys.begin(&action);
            rig.lock_editor();
            assert!(rig.dictation.is_recording(), "{what}");
            assert_eq!(held(&rig), mode == HotkeyMode::PushToTalk, "{what}");
            // 뗀 지 오래된 뒤의 키는 그 누름의 것이 아니다.
            if mode != HotkeyMode::PushToTalk {
                keys.other_key(&action, 600);
                assert!(rig.dictation.is_recording(), "{what}");
            }
            let recordings = rig.recordings();
            match mode {
                HotkeyMode::PushToTalk => keys.edge(&action, KeyEdge::Released, 900),
                _ => keys.tap(&action),
            }
            rig.ended_once(recordings, &what).await;
            assert!(
                rig.dictation.preview_view().unwrap().outcome.is_some(),
                "{what}"
            );
            rig.close(processing).await;
        }
    }
}

/// 오른쪽 `⌘`+`K` 로 시작한 녹음을 다시 오른쪽 `⌘`+`K` 로 끝낸다. 수정 키를 누르는 순간 끝나고, 이어 온 `K` 는 새 녹음이
/// 아니라 같은 누름의 일부라고 답한다.
#[tokio::test]
async fn a_chord_whose_press_ended_a_recording_is_told_so() {
    for mode in HOTKEY_MODES
        .into_iter()
        .filter(|m| *m != HotkeyMode::DoubleTap)
    {
        for action in modifier_actions() {
            let what = format!("{mode:?} {action:?}");
            let rig = preview_rig("preview", vec![slack()]);
            let processing = rig.speak();
            rig.wait_preview().await;
            rig.answers(vec![llm_ok("새 글")]);
            let mut keys = Keyboard::new(&rig, mode);
            keys.edge(&action, KeyEdge::Pressed, 1000);
            keys.other_key(&action, 40);
            rig.dictation.preview_voice_start(EditPurpose::All).unwrap();
            rig.lock_editor();
            keys.edge(&action, KeyEdge::Released, 40);
            assert!(rig.dictation.is_recording(), "{what}");
            let recordings = rig.recordings();

            keys.edge(&action, KeyEdge::Pressed, 100);
            assert!(!rig.dictation.is_recording(), "{what}");
            keys.other_key(&action, 40);
            let answer = rig.dictation.lock().chorded.map(|(_, chord)| chord);
            assert_eq!(answer, Some(PreviewChord::Ended), "{what}");
            keys.edge(&action, KeyEdge::Released, 40);
            rig.ended_once(recordings, &what).await;
            assert_eq!(
                rig.dictation.preview_view().unwrap().text,
                "새 글",
                "{what}"
            );

            keys.begin(&action);
            assert!(rig.dictation.is_recording(), "{what}: 다음 누름 한 번");
            rig.dictation.preview_cancel().unwrap();
            rig.close(processing).await;
        }
    }
}

/// 말하고 막 뗀 뒤의 `⇧⌘Enter` 다. Shift 가 먼저면 등록기가 `⌘` 의 누름을 내지 않아 마지막 누름은 말한 그 누름이다. 그 말은
/// 버리지 않고, 고치기 전 글은 입력하지 않는다.
#[tokio::test]
async fn a_combination_right_after_speaking_keeps_the_words() {
    for mode in HOTKEY_MODES
        .into_iter()
        .filter(|m| *m != HotkeyMode::DoubleTap)
    {
        let [record, profile] = modifier_actions();
        // 다른 녹음 단축키의 수정 키이거나, 같은 키를 다시 누른 것이다. 화면은 그 누름을 봤거나 좌우를 모른다.
        for held in [(&profile, true), (&profile, false), (&record, false)] {
            let what = format!("{mode:?} {held:?}");
            let rig = preview_rig("preview", vec![slack()]);
            let processing = rig.speak();
            rig.wait_preview().await;
            rig.type_text("고칠 글");
            rig.select("고칠 글");
            let mut keys = Keyboard::new(&rig, mode);
            keys.edge(&record, KeyEdge::Pressed, 1000);
            rig.lock_editor();
            keys.edge(&record, KeyEdge::Released, 900);
            if mode == HotkeyMode::Toggle {
                keys.edge(&record, KeyEdge::Pressed, 1000);
                keys.edge(&record, KeyEdge::Released, 80);
            }
            assert!(!rig.dictation.is_recording(), "{what}");

            keys.other_key_with(&[held], 200);
            let busy = rig.dictation.preview_view().unwrap().busy;
            assert!(busy.is_some(), "{what}: 말을 버렸다");
            let refused = rig.submit(true, None);
            assert!(matches!(refused, Err(PreviewError::Busy)), "{what}");
            let text = within(rig.wait_idle()).await.text;
            assert_ne!(text, "고칠 글", "{what}");
            rig.submit(false, None).unwrap();
            within(processing).await.unwrap();
            assert_eq!(rig.output.pasted_texts(), vec![text], "{what}");
        }
    }
}

/// 첫 조합의 녹음이 버려지기 전에 둘째 조합을 눌렀다. 상태 기계는 둘째 누름이 녹음을 끝냈다고 보지만 끝낼 녹음이 없었다. 그
/// 조작이 된다고 답한다.
#[tokio::test]
async fn a_press_that_ended_nothing_does_not_swallow_its_combination() {
    for mode in [HotkeyMode::Hybrid, HotkeyMode::Toggle] {
        for action in modifier_actions() {
            let what = format!("{mode:?} {action:?}");
            let rig = preview_rig("preview", vec![slack()]);
            let processing = rig.speak();
            rig.wait_preview().await;
            let mut keys = Keyboard::new(&rig, mode);
            let held = [HeldHotkey {
                keys: keys_of(&action).into(),
                intercepted: true,
            }];
            // 마이크가 열리는 동안 명령이 줄에 쌓인다.
            let t0 = keys.now + Duration::from_secs(1);
            let ms = |n| t0 + Duration::from_millis(n);
            let router = &mut keys.router;
            let waiting = [
                router.on_action(&action, KeyEdge::Pressed, ms(0)),
                router.chord(&held, ms(40)),
                router.on_action(&action, KeyEdge::Released, ms(80)),
                router.on_action(&action, KeyEdge::Pressed, ms(200)),
                router.chord(&held, ms(240)),
            ];
            let kinds = waiting.each_ref().map(|c| c.as_ref().map(|c| c.kind));
            let expected = [
                CommandKind::Start,
                CommandKind::Chord,
                CommandKind::Settled,
                CommandKind::Stop,
                CommandKind::Chord,
            ];
            assert_eq!(kinds, expected.map(Some), "{what}");
            for command in waiting {
                keys.send(command);
            }
            assert!(!rig.dictation.is_recording(), "{what}");
            let answer = rig.dictation.lock().chorded.map(|(_, chord)| chord);
            assert_eq!(answer, Some(PreviewChord::None), "{what}");
            rig.submit(false, None).unwrap();
            within(processing).await.unwrap();
            assert_eq!(rig.utterance_count(), 1, "{what}");
        }
    }
}

/// 녹음 단축키를 누르고 다른 키를 누르기 전에 앞 작업이 실패했다. 그 알림과 알아들은 말은 누름이 만든 것이 아니라 남는다.
#[tokio::test]
async fn a_chord_keeps_the_failure_that_came_while_its_key_was_down() {
    let failing = |ms| LlmStep {
        delay: Duration::from_millis(ms),
        result: Err(ProviderError::unavailable("http 503")),
    };
    for mode in HOTKEY_MODES
        .into_iter()
        .filter(|m| *m != HotkeyMode::DoubleTap)
    {
        for action in modifier_actions() {
            let what = format!("{mode:?} {action:?}");
            let rig = preview_rig("preview", vec![slack()]);
            let processing = rig.speak();
            rig.wait_preview().await;
            rig.answers(vec![failing(60), llm_ok("새 글")]);
            rig.begin_ask(EditPurpose::All, ASKED);
            let mut keys = Keyboard::new(&rig, mode);
            keys.edge(&action, KeyEdge::Pressed, 1000);
            assert!(rig.dictation.preview_view().unwrap().busy.is_some());
            let failed = within(rig.wait_idle()).await.note;
            assert!(
                matches!(&failed, Some(PreviewNote::VoiceFailed { heard, .. }) if heard == ASKED),
                "{what}: {failed:?}"
            );
            keys.other_key(&action, 40);
            assert_eq!(rig.dictation.preview_view().unwrap().note, failed, "{what}");
            keys.edge(&action, KeyEdge::Released, 40);

            // 들은 말이 남아 다시 할 수 있다.
            rig.dictation.preview_voice_retry(EditPurpose::All).unwrap();
            rig.lock_editor();
            assert_eq!(within(rig.wait_idle()).await.text, "새 글", "{what}");
            rig.close(processing).await;
        }
    }
}

/// 누르고 있는 사이 패널의 단추로 시작한 작업도 그 누름의 것이 아니다. 끝났든 도는 중이든 누르기 전의 알림으로 덮지 않는다.
#[tokio::test]
async fn a_chord_does_not_bring_back_a_note_over_a_later_task() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let note = || rig.dictation.preview_view().unwrap().note;
    let start = || HotkeyCommand {
        held: true,
        ..edit_selection(CommandKind::Start)
    };
    let chord = |start: HotkeyCommand| HotkeyCommand {
        kind: CommandKind::Chord,
        held: false,
        ..start
    };
    let unavailable = || llm_err(ProviderError::unavailable("http 503"));
    rig.answers(vec![unavailable(), unavailable(), llm_ok("새 글")]);
    let first = rig.ask(EditPurpose::All, ASKED).await.note;

    let press = start();
    rig.dictation.handle(&press);
    rig.dictation.preview_voice_retry(EditPurpose::All).unwrap();
    rig.lock_editor();
    let second = within(rig.wait_idle()).await.note;
    assert!(matches!(second, Some(PreviewNote::VoiceFailed { .. })));
    assert_ne!(first, second, "다른 차례의 실패다");
    rig.dictation.handle(&chord(press));
    assert_eq!(note(), second);

    let press = start();
    rig.dictation.handle(&press);
    rig.dictation.preview_voice_retry(EditPurpose::All).unwrap();
    rig.dictation.handle(&chord(press));
    assert_eq!(note(), None);
    rig.lock_editor();
    let view = within(rig.wait_idle()).await;
    assert_eq!((view.text.as_str(), view.note), ("새 글", None));
    rig.close(processing).await;
}

/// 시작하지 못하고 까닭만 알린 누름도 조합이면 그 알림을 남기지 않는다. 그 사이 글을 고쳤으면 옛 알림을 되살리지 않는다.
#[tokio::test]
async fn a_chord_takes_back_the_note_of_its_press() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let note = || rig.dictation.preview_view().unwrap().note;
    let press = || {
        let start = HotkeyCommand {
            held: true,
            ..edit_selection(CommandKind::Start)
        };
        rig.dictation.handle(&start);
        HotkeyCommand {
            kind: CommandKind::Chord,
            held: false,
            ..start
        }
    };
    let chord = press();
    assert_eq!(note(), Some(PreviewNote::NeedsSelection));
    rig.dictation.handle(&chord);
    assert_eq!(note(), None);

    rig.answers(vec![llm_err(ProviderError::unavailable("http 503"))]);
    let failed = rig.ask(EditPurpose::All, ASKED).await.note;
    assert!(failed.is_some());
    let chord = press();
    assert_eq!(note(), Some(PreviewNote::NeedsSelection));
    rig.type_text("그 사이 고친 글");
    rig.dictation.handle(&chord);
    assert_eq!(note(), None);
    rig.close(processing).await;
}

/// 화면은 앞선 명령이 처리되고 조합까지 처리된 뒤에 답을 받는다. 마이크를 여는 중에 조합이 와도 녹음이 남지 않는다.
#[tokio::test]
async fn the_panel_hears_back_after_the_press_is_undone() {
    let rig = preview_rig("preview", vec![slack()]);
    assert_eq!(
        rig.dictation.preview_chord(Vec::new()).await,
        PreviewChord::None
    );
    let processing = rig.speak();
    rig.wait_preview().await;
    assert_eq!(
        rig.dictation.preview_chord(Vec::new()).await,
        PreviewChord::None
    );

    let start = HotkeyCommand {
        held: true,
        ..record(CommandKind::Start)
    };
    *rig.hotkeys.chord.lock().unwrap() = Some(start.at);
    let asked = rig.dictation.preview_chord(Vec::new());
    tokio::pin!(asked);
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut asked)
            .await
            .is_err(),
        "아직 처리하지 않았다"
    );
    rig.dictation.handle(&start);
    rig.dictation.handle(&HotkeyCommand {
        kind: CommandKind::Chord,
        ..start
    });
    assert_eq!(within(asked).await, PreviewChord::Discarded);
    assert!(!rig.dictation.is_recording());
    rig.submit(false, None).unwrap();
    within(processing).await.unwrap();
}

/// 다른 키를 눌렀을 때 그 누름의 것이 아닌 작업이 돌고 있었으면 그렇게 답한다. 답하기 전에 그 작업이 끝나도 같다. 화면이 작업이
/// 없는 줄 알고 고치기 전 글이나 아직 보지 못한 글을 넣지 않게 한다.
#[tokio::test]
async fn the_panel_is_told_that_another_task_was_running() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let failing = || LlmStep {
        delay: Duration::from_millis(40),
        result: Err(ProviderError::unavailable("http 503")),
    };
    rig.answers(vec![failing(), failing()]);
    rig.begin_ask(EditPurpose::All, ASKED);
    // 단축키 서비스에는 이 키에 앞선 누름이 없다(말한 직후의 `⇧⌘Enter`).
    assert_eq!(
        rig.dictation.preview_chord(Vec::new()).await,
        PreviewChord::Busy
    );
    within(rig.wait_idle()).await;

    // 작업 중의 누름은 시작이 거절됐다. 그 누름이 조합이었다는 답이 작업이 끝난 뒤에 온다.
    rig.begin_ask(EditPurpose::All, ASKED);
    let start = HotkeyCommand {
        held: true,
        ..record(CommandKind::Start)
    };
    rig.dictation.handle(&start);
    *rig.hotkeys.chord.lock().unwrap() = Some(start.at);
    let chorded = async {
        let failed = rig.wait_idle().await.note;
        rig.dictation.handle(&HotkeyCommand {
            kind: CommandKind::Chord,
            ..start.clone()
        });
        failed
    };
    let (answer, failed) =
        within(async { tokio::join!(rig.dictation.preview_chord(Vec::new()), chorded) }).await;
    assert_eq!(answer, PreviewChord::Busy);
    assert!(matches!(failed, Some(PreviewNote::VoiceFailed { .. })));
    assert_eq!(rig.dictation.preview_view().unwrap().note, failed);

    assert_eq!(
        rig.dictation.preview_chord(Vec::new()).await,
        PreviewChord::None
    );
    rig.close(processing).await;
}

/// 패널이 없는 받아쓰기는 시작한 단축키로만 끝난다. 다른 녹음 단축키를 눌러도 이어지고, 시작한 키는 한 번에 끝낸다.
#[tokio::test]
async fn another_record_key_does_not_end_a_dictation() {
    for mode in HOTKEY_MODES {
        let [record, profile, edit] = record_actions();
        let rig = preview_rig("auto", vec![slack()]);
        let mut keys = Keyboard::new(&rig, mode);
        keys.begin(&record);
        for other in [&profile, &edit] {
            keys.tap(other);
            assert!(rig.dictation.is_recording(), "{mode:?} {other:?}");
        }
        assert_eq!((rig.recordings(), rig.ended()), (1, 0), "{mode:?}");
        match mode {
            HotkeyMode::PushToTalk => keys.edge(&record, KeyEdge::Released, 100),
            _ => keys.tap(&record),
        }
        assert!(!rig.dictation.is_recording(), "{mode:?}");
        wait_finished(&rig, 1).await;
        assert_eq!(rig.output.pasted_texts(), vec![CLEANED], "{mode:?}");
    }
}

/// 멈추려던 작업이 화면이 모르는 사이 끝났으면 「멈추기」는 아무것도 하지 않는다. 패널과 결과가 남는다.
#[tokio::test]
async fn stopping_a_task_that_already_ended_keeps_the_panel() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.answers(vec![llm_ok(POLISHED)]);
    rig.dictation.preview_reclean(3).unwrap();
    assert_eq!(rig.wait_idle().await.text, POLISHED);
    rig.dictation.preview_stop();
    rig.submit(false, None).unwrap();
    within(processing).await.unwrap();
    assert_eq!(rig.output.pasted_texts(), vec![POLISHED]);
    // 패널이 닫힌 뒤에 늦게 와도 아무 일이 없다.
    rig.dictation.preview_stop();
}

/// 도는 작업은 「멈추기」로 멈추고 글은 그대로다. 녹음이면 마이크도 멈춘다.
#[tokio::test]
async fn stopping_a_running_task_keeps_the_text() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let text = rig.copy().text;
    let idle = || {
        let view = rig.dictation.preview_view().unwrap();
        assert!(view.busy.is_none() && view.outcome.is_none());
        assert_eq!(view.text, text);
    };
    rig.answers(vec![LlmStep {
        delay: Duration::from_secs(30),
        result: Ok(POLISHED),
    }]);
    rig.dictation.preview_reclean(3).unwrap();
    rig.dictation.preview_stop();
    idle();

    let ended = rig.ended();
    rig.start_recording();
    rig.dictation.preview_stop();
    assert!(!rig.dictation.is_recording());
    assert!(rig.recorder.last().stopped.load(Ordering::SeqCst));
    assert_eq!(rig.ended(), ended + 1);
    idle();
    rig.close(processing).await;
}

/// `⌘Enter` 가 포커스 앱을 읽는 사이 녹음 단축키가 음성 수정을 시작했으면 넣지 않는다. 넣으면 말하던 수정이 버려진다.
#[tokio::test]
async fn a_voice_edit_started_while_submitting_stops_the_submission() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    *rig.stt.words.lock().unwrap() = vec!["내일도요"];
    let dictation = Arc::clone(&rig.dictation);
    *rig.output.while_focusing.lock().unwrap() = Some(Box::new(move || {
        dictation.handle(&record(CommandKind::Start));
    }));
    assert_eq!(rig.submit(false, None), Err(PreviewError::Busy));
    assert!(rig.dictation.is_recording());
    rig.lock_editor();
    rig.dictation.handle(&record(CommandKind::Stop));
    let text = within(rig.wait_idle()).await.text;
    assert!(text.ends_with("내일도요"), "{text}");
    rig.submit(false, None).unwrap();
    within(processing).await.unwrap();
    assert_eq!(rig.output.pasted_texts(), vec![text]);
}

// --- 녹음 알약의 단추(「미리보기」·「완료」) -------------------------------------------------------

impl Rig {
    /// 녹음 알약이 온 차례대로의 입력 방식.
    fn pill_outputs(&self) -> Vec<Option<PillOutput>> {
        let pills = self.ui.pills.lock().unwrap();
        pills
            .iter()
            .filter_map(|pill| match pill {
                PillState::Recording { output, .. } => Some(*output),
                _ => None,
            })
            .collect()
    }

    /// 마지막 녹음 알약의 발화 ID. 알약의 단추가 명령에 싣는 값이다.
    fn pill_utterance(&self) -> String {
        let pills = self.ui.pills.lock().unwrap();
        pills
            .iter()
            .rev()
            .find_map(|pill| match pill {
                PillState::Recording { utterance_id, .. } => Some(utterance_id.clone()),
                _ => None,
            })
            .expect("a recording pill")
    }

    fn pill_keys(&self) -> PillKeys {
        let pills = self.ui.pills.lock().unwrap();
        pills
            .iter()
            .rev()
            .find_map(|pill| match pill {
                PillState::Recording { keys, .. } => Some(keys.clone()),
                _ => None,
            })
            .expect("a recording pill")
    }
}

#[tokio::test]
async fn the_pill_shows_whether_this_utterance_opens_the_preview() {
    let rig = preview_rig("auto", vec![slack()]);
    rig.start_recording();
    let id = rig.pill_utterance();
    rig.dictation.toggle_preview_this_time(Some(&id));
    assert_eq!(
        rig.pill_outputs(),
        [Some(PillOutput::Auto), Some(PillOutput::ThisTime)]
    );
    // 단축키도 같은 알약을 다시 보낸다.
    rig.press(HotkeyAction::Preview);
    assert_eq!(rig.pill_outputs().last(), Some(&Some(PillOutput::Auto)));
    assert_eq!(rig.pill_utterance(), id);

    rig.dictation.toggle_preview_this_time(Some(&id));
    let processing = rig
        .dictation
        .finish_recording(Instant::now(), Some(&id))
        .expect("processing");
    rig.wait_preview().await;
    rig.dictation.preview_cancel().unwrap();
    within(processing).await.unwrap();
}

/// 이미 입력 방식이 정해진 녹음은 눌러도 알약이 다시 오지 않는다.
#[tokio::test]
async fn the_pill_shows_when_the_output_mode_is_already_decided() {
    let rig = preview_rig("preview", vec![slack()]);
    rig.start_recording();
    rig.dictation
        .toggle_preview_this_time(Some(&rig.pill_utterance()));
    assert_eq!(
        rig.pill_outputs(),
        [Some(PillOutput::Always)],
        "프로필이 preview"
    );
    let processing = rig.press(HotkeyAction::Finish).unwrap();
    rig.wait_preview().await;

    rig.start_recording();
    rig.press(HotkeyAction::Preview);
    assert_eq!(
        rig.pill_outputs(),
        [Some(PillOutput::Always)],
        "패널의 음성 수정은 알약에 보이지 않는다"
    );
    assert!(rig.dictation.is_recording());
    rig.press(HotkeyAction::Cancel);
    rig.wait_idle().await;
    rig.dictation.preview_cancel().unwrap();
    within(processing).await.unwrap();

    let rig = command_rig(FakeOutput::new(vec![slack()]).selecting(SELECTED, true));
    assert!(
        rig.dictation
            .handle(&edit_selection(CommandKind::Start))
            .is_none()
    );
    assert_eq!(rig.pill_outputs(), [Some(PillOutput::Always)], "명령 방식");
    rig.press(HotkeyAction::Cancel);
    until("the cancelled command settles", || !rig.dictation.is_busy()).await;
}

/// 복사 키로 읽은 선택은 편집할 수 있는지 몰라 미리보기가 강제된다. 늦게 붙으면 알약도 그때 바뀌고, `Backspace` 로 빼면
/// 원래 표시로 돌아온다. 켜 둔 「이번만」은 그대로 남는다.
#[tokio::test]
async fn a_late_selection_changes_the_pill_output_until_it_is_dropped() {
    let rig = selection_rig(
        "auto",
        FakeOutput::new(vec![slack()]).copying(SELECTED, Duration::from_millis(100)),
    );
    rig.start_recording();
    rig.dictation
        .toggle_preview_this_time(Some(&rig.pill_utterance()));
    until("the copied selection reaches the pill", || {
        recording_selections(&rig).last().unwrap().is_some()
    })
    .await;
    assert_eq!(
        rig.pill_outputs(),
        [
            Some(PillOutput::Auto),
            Some(PillOutput::ThisTime),
            Some(PillOutput::Always)
        ]
    );
    // 정해진 동안에는 눌러도 켜 둔 것이 꺼지지 않는다.
    rig.press(HotkeyAction::Preview);
    rig.press(HotkeyAction::DropSelection);
    assert_eq!(recording_selections(&rig).last(), Some(&None));
    assert_eq!(rig.pill_outputs().last(), Some(&Some(PillOutput::ThisTime)));
    assert_eq!(rig.pill_keys().preview.as_deref(), Some("tab"));
    let processing = rig.press(HotkeyAction::Finish).expect("processing");
    rig.wait_preview().await;
    rig.dictation.preview_cancel().unwrap();
    within(processing).await.unwrap();

    // 켜지 않았으면 꺼진 단추로 돌아오고 바로 입력한다.
    let rig = selection_rig(
        "auto",
        FakeOutput::new(vec![slack()]).copying(SELECTED, Duration::ZERO),
    );
    rig.start_recording();
    until("the copied selection reaches the pill", || {
        recording_selections(&rig).last().unwrap().is_some()
    })
    .await;
    rig.press(HotkeyAction::DropSelection);
    assert_eq!(
        rig.pill_outputs(),
        [
            Some(PillOutput::Auto),
            Some(PillOutput::Always),
            Some(PillOutput::Auto)
        ]
    );
    within(rig.press(HotkeyAction::Finish).unwrap())
        .await
        .unwrap();
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    assert!(rig.ui.previews.lock().unwrap().is_empty());
}

/// 「바로 입력」 프로필에서 선택 텍스트를 넣은 녹음: 알약이 보인 대로 된다. 고칠 수 없거나 모르는 선택은 「미리보기로
/// 열려요」이고 패널이 열리며, 단추를 눌러도 같다. 고칠 수 있는 선택은 단추가 듣는다.
#[tokio::test]
async fn the_pill_agrees_with_what_a_selection_does_to_the_output() {
    let output = || FakeOutput::new(vec![slack()]);
    for (name, output, presses, shown) in [
        (
            "고칠 수 없음",
            output().selecting(SELECTED, false),
            0,
            PillOutput::Always,
        ),
        (
            "고칠 수 없음, 누름",
            output().selecting(SELECTED, false),
            1,
            PillOutput::Always,
        ),
        (
            "모름(복사 키)",
            output().copying(SELECTED, Duration::ZERO),
            0,
            PillOutput::Always,
        ),
        (
            "모름(복사 키), 누름",
            output().copying(SELECTED, Duration::ZERO),
            1,
            PillOutput::Always,
        ),
        (
            "고칠 수 있음",
            output().selecting(SELECTED, true),
            0,
            PillOutput::Auto,
        ),
        (
            "고칠 수 있음, 누름",
            output().selecting(SELECTED, true),
            1,
            PillOutput::ThisTime,
        ),
    ] {
        let rig = selection_rig("auto", output);
        rig.start_recording();
        until("the selection reaches the pill", || {
            recording_selections(&rig).last().unwrap().is_some()
        })
        .await;
        for _ in 0..presses {
            rig.dictation
                .toggle_preview_this_time(Some(&rig.pill_utterance()));
        }
        assert_eq!(rig.pill_outputs().last(), Some(&Some(shown)), "{name}");
        let processing = rig.press(HotkeyAction::Finish).expect("processing");
        if shown == PillOutput::Auto {
            within(processing).await.unwrap();
            assert!(rig.ui.previews.lock().unwrap().is_empty(), "{name}");
            assert_eq!(rig.output.pasted_texts(), vec![CLEANED], "{name}");
        } else {
            rig.wait_preview().await;
            assert!(rig.output.pasted_texts().is_empty(), "{name}");
            rig.dictation.preview_cancel().unwrap();
            within(processing).await.unwrap();
        }
    }
}

#[tokio::test]
async fn relay_warming_keeps_the_pill_output() {
    let relay = FakeRelay::default();
    relay.warming.store(true, Ordering::SeqCst);
    let (rig, relay) = relay_rig(
        relay,
        // 고칠 수 있는 선택이라 「이번만」을 켤 수 있다.
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
    );
    let opened = relay.opened.notified();
    rig.start_recording();
    rig.dictation
        .toggle_preview_this_time(Some(&rig.pill_utterance()));
    within(opened).await;
    let warming_output = || {
        let pills = rig.ui.pills.lock().unwrap();
        pills.iter().find_map(|pill| match pill {
            PillState::Recording {
                warming: true,
                output,
                ..
            } => Some(*output),
            _ => None,
        })
    };
    until("the warming pill", || warming_output().is_some()).await;
    assert_eq!(warming_output(), Some(Some(PillOutput::ThisTime)));
    rig.press(HotkeyAction::Cancel);
    until("the cancelled recording settles", || {
        !rig.dictation.is_busy()
    })
    .await;
}

/// 녹음이 끝난 뒤에 온 알약 명령은 아무것도 하지 않는다. 다음 녹음이 이미 시작됐어도 그 녹음에 닿지 않는다.
#[tokio::test]
async fn a_late_pill_click_changes_nothing() {
    let rig = preview_rig("auto", vec![slack()]);
    rig.start_recording();
    let earlier = rig.pill_utterance();
    within(rig.press(HotkeyAction::Finish).unwrap())
        .await
        .unwrap();
    let ended = rig.ended();
    let pills = rig.ui.pills.lock().unwrap().len();
    rig.dictation.toggle_preview_this_time(Some(&earlier));
    assert!(
        rig.dictation
            .finish_recording(Instant::now(), Some(&earlier))
            .is_none()
    );
    assert_eq!(rig.ui.pills.lock().unwrap().len(), pills);

    rig.start_recording();
    assert_ne!(rig.pill_utterance(), earlier);
    rig.dictation.toggle_preview_this_time(Some(&earlier));
    assert!(
        rig.dictation
            .finish_recording(Instant::now(), Some(&earlier))
            .is_none()
    );
    assert!(rig.dictation.is_recording());
    assert_eq!(rig.ended(), ended, "녹음 단축키 상태도 그대로다");
    assert_eq!(rig.pill_outputs().last(), Some(&Some(PillOutput::Auto)));
    within(rig.press(HotkeyAction::Finish).unwrap())
        .await
        .unwrap();
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED, CLEANED]);
}

/// 알약의 「완료」는 단축키와 다른 스레드에서 돈다. 앞 녹음을 끝내는 사이 다음 녹음이 시작됐으면 앞 발화의 처리
/// 알약이 녹음 알약을 덮지 않는다.
#[tokio::test]
async fn finishing_does_not_cover_the_next_recording_pill() {
    let rig = preview_rig("auto", vec![slack()]);
    rig.start_recording();
    let earlier = rig.dictation.lock().recording.take().expect("recording");
    rig.start_recording();
    let processing = rig.dictation.finish(earlier, Instant::now());
    assert!(
        matches!(rig.last_pill(), Some(PillState::Recording { .. })),
        "{:?}",
        rig.last_pill()
    );
    within(processing).await.unwrap();
    within(rig.press(HotkeyAction::Finish).unwrap())
        .await
        .unwrap();
}

/// 알약에는 실제로 등록하는 키만 보인다: 없앤 키와 다른 단축키에 진 키는 없다.
#[tokio::test]
async fn the_pill_shows_only_the_keys_that_are_registered() {
    let keys_with = |from: &'static str, to: &'static str| {
        let rig = rig_with(
            FakeSttSource::new(&LONG_WORDS),
            FakeOutput::new(vec![slack()]),
            move |dir| {
                let path = dir.join("config.yaml");
                let text = fs::read_to_string(&path).unwrap();
                assert!(text.contains(from), "{from}");
                fs::write(path, text.replace(from, to)).unwrap();
            },
        );
        rig.start_recording();
        rig.pill_keys()
    };
    let keys = |preview: Option<&str>, finish: Option<&str>| PillKeys {
        preview: preview.map(str::to_owned),
        finish: finish.map(str::to_owned),
    };
    assert_eq!(
        keys_with("cancel: escape", "cancel: escape"),
        keys(Some("tab"), Some("enter"))
    );
    assert_eq!(
        keys_with("preview_once: tab", "preview_once: null"),
        keys(None, Some("enter")),
        "없앤 키"
    );
    assert_eq!(
        keys_with("cancel: escape", "cancel: enter"),
        keys(Some("tab"), None),
        "취소에 진 키"
    );
}

/// 패널의 음성 수정은 원래 발화의 구성으로 받아쓰지만, 「완료」 옆의 키는 지금 등록된 것이다.
#[tokio::test]
async fn a_voice_edit_shows_the_keys_of_the_current_settings() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.reload(|dir| {
        let path = dir.join("config.yaml");
        let text = fs::read_to_string(&path).unwrap();
        let changed = text.replace("finish_recording: enter", "finish_recording: f5");
        assert_ne!(changed, text);
        fs::write(path, changed).unwrap();
    });
    rig.start_recording();
    let busy = rig.dictation.preview_view().unwrap().busy;
    assert!(
        matches!(
            &busy,
            Some(PreviewBusy::Voice {
                stage: VoiceStage::Recording { finish_key: Some(key), .. },
                ..
            }) if key == "f5"
        ),
        "{busy:?}"
    );
    rig.press(HotkeyAction::Cancel);
    rig.wait_idle().await;
    rig.dictation.preview_cancel().unwrap();
    within(processing).await.unwrap();
}

/// 앞 발화는 빨리, 뒤 발화는 300 ms 걸려 정리한다 — 뒤 발화가 앞 패널이 뜬 뒤에 끝난다.
fn first_fast_then_slow() -> Arc<FakeLlm> {
    FakeLlm::new(
        "anthropic-fast",
        vec![
            llm_ok(CLEANED),
            LlmStep {
                delay: Duration::from_millis(300),
                result: Ok(CLEANED),
            },
        ],
    )
}

/// 패널은 비활성 키 패널이라 대상 앱이 앞에 남는다. 다른 발화의 입력이 그때 붙여넣으면 키 윈도인 패널로 간다 —
/// 패널이 닫힐 때까지 기다리고, 기다린 시간은 그 발화의 지연에 넣지 않는다.
#[tokio::test]
async fn another_utterance_waits_for_the_open_panel_before_inserting() {
    let rig = preview_rig("auto", vec![slack()]);
    rig.llm.set(first_fast_then_slow());
    let first = rig.speak_with_tab();
    let second = rig.speak();
    rig.wait_preview().await;
    // 뒤 발화는 정리를 마치고도 패널이 닫힐 때까지 넣지 않는다.
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(rig.output.pasted_texts().is_empty());
    assert!(!second.is_finished());
    rig.type_text("GitHub에 코드를 올렸어. 봐 줘.");
    rig.submit(false, None).unwrap();
    let (first, second) = (first.await.unwrap(), second.await.unwrap());
    assert_eq!(first.status, UtteranceStatus::Inserted);
    assert_eq!(second.status, UtteranceStatus::Inserted);
    // 패널의 발화가 먼저, 기다린 발화가 뒤에 들어간다.
    assert_eq!(
        rig.output.pasted_texts(),
        vec!["GitHub에 코드를 올렸어. 봐 줘.", CLEANED]
    );
    let latency = rig.row(&second.id).fields.latency_ms.unwrap();
    assert!(latency < 700, "{latency}");
}

/// 처리 작업이 끝나기를 5초까지 기다린다(넘기면 실패 — 패널이 닫히지 않아 멈추는 대신).
async fn finished(processing: JoinHandle<Processed>) -> Processed {
    tokio::time::timeout(Duration::from_secs(5), processing)
        .await
        .expect("processing finishes")
        .unwrap()
}

/// 패널이 열린 동안 `paste_last` 는 기다리지 않고 거절하고 알린다 — 패널을 오래 두면 누른 것이 보이지 않게 기다린다.
#[tokio::test]
async fn paste_last_is_refused_while_a_preview_is_open() {
    let rig = preview_rig("auto", vec![slack()]);
    rig.dictate().await;
    let first = rig.speak_with_tab();
    rig.wait_preview().await;
    assert!(
        rig.dictation
            .handle(&command(HotkeyAction::PasteLast, CommandKind::Trigger))
            .is_none()
    );
    assert_eq!(rig.panel_note(), Some(Notice::PreviewOpen));
    rig.dictation.preview_cancel().unwrap();
    assert_eq!(first.await.unwrap().status, UtteranceStatus::Cancelled);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
}

/// `retry_last` 도 패널이 열린 동안 거절하고 알린다. 다시 처리할 녹음은 그대로 남아 패널을 닫은 뒤 쓸 수 있다.
#[tokio::test]
async fn retry_last_is_refused_while_a_preview_is_open() {
    let rig = preview_rig("auto", vec![slack()]);
    let first = rig.speak_with_tab();
    rig.wait_preview().await;
    assert!(rig.retry().is_none());
    assert_eq!(rig.panel_note(), Some(Notice::PreviewOpen));
    rig.dictation.preview_cancel().unwrap();
    assert_eq!(first.await.unwrap().status, UtteranceStatus::Cancelled);
    assert!(rig.output.pasted_texts().is_empty());
    let retry = rig.retry().expect("retry starts after the panel closes");
    assert_eq!(retry.await.unwrap().status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
}

/// 패널이 열린 동안의 전역 취소(패널의 `Esc` 를 바쁨이 켜진 전역 `cancel` 이 먼저 받는다)는 패널만 취소한다(D-52 로
/// 결과가 남는다). 패널이 뜨기 전에 녹음한 뒤 발화는 끊지 않고 패널이 닫힌 뒤 입력한다 — `auto` 취소는 결과가 남지 않아
/// 되찾을 수 없다. 뒤 발화가 아직 정리 중일 때(`wait` 0)와 정리를 마치고 패널을 기다릴 때 모두.
async fn global_cancel_with_another_utterance(wait: Duration) {
    let rig = preview_rig("auto", vec![slack()]);
    rig.llm.set(first_fast_then_slow());
    let first = rig.speak_with_tab();
    let second = rig.speak();
    let view = rig.wait_preview().await;
    // 패널은 뒤에 기다리는 받아쓰기 수를 보인다.
    assert_eq!(view.waiting, 1);
    tokio::time::sleep(wait).await;
    assert!(rig.output.pasted_texts().is_empty());
    // 뒤 발화가 처리 중이라 패널이 키를 가져도 `cancel` 은 남는다.
    rig.dictation.preview_key_changed(true);
    assert_eq!(
        rig.hotkeys.busy.lock().unwrap().last(),
        Some(&HotkeyBusy::CancelOnly)
    );
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    let first = finished(first).await;
    assert_eq!(first.status, UtteranceStatus::Cancelled);
    assert_eq!(final_text(&rig.row(&first.id)).as_deref(), Some(CLEANED));
    let second = finished(second).await;
    assert_eq!(second.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    assert_eq!(*rig.ui.previews.lock().unwrap().last().unwrap(), None);
    assert_eq!(
        rig.hotkeys.busy.lock().unwrap().last(),
        Some(&HotkeyBusy::Idle)
    );
}

#[tokio::test]
async fn the_global_cancel_cancels_only_the_panel_while_another_utterance_is_cleaned() {
    global_cancel_with_another_utterance(Duration::ZERO).await;
}

#[tokio::test]
async fn the_global_cancel_cancels_only_the_panel_while_another_utterance_waits() {
    global_cancel_with_another_utterance(Duration::from_millis(800)).await;
}

/// 앞 패널을 미루게 한 녹음은 끝나자마자 패널 뒤에 기다리는 받아쓰기로 센다. 화면은 패널이 뜰 때 수를 읽는다.
#[tokio::test]
async fn a_recording_in_progress_counts_as_waiting_behind_the_panel() {
    let rig = preview_rig("auto", vec![slack()]);
    let first = rig.speak_with_tab();
    rig.start_recording();
    rig.wait_panels_waiting(1).await;
    // 녹음 자리가 빈 순간 이미 처리 중이다. 그 뒤로 미루면 그 틈에 열린 패널이 이 발화를 세지 못한다.
    let ended = rig.dictation.end_recording(|_| true).expect("recording");
    let ended_id = ended.job.id;
    assert!(rig.dictation.lock().processing.contains_key(&ended_id));
    let second = rig.dictation.finish(ended, Instant::now());
    let view = rig.wait_preview().await;
    assert_eq!(view.waiting, 1);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(rig.output.pasted_texts().is_empty());
    assert!(!second.is_finished());
    rig.submit(false, None).unwrap();
    let (first, second) = (finished(first).await, finished(second).await);
    assert_eq!(first.status, UtteranceStatus::Inserted);
    assert_eq!(second.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED, CLEANED]);
}

/// 앞 패널을 기다린 시간(앞 발화의 편집 시간)은 뒤 발화의 지연(`latency_ms`)에 넣지 않는다.
#[tokio::test]
async fn waiting_for_the_previous_panel_is_not_preview_latency() {
    let rig = preview_rig("preview", vec![slack()]);
    let first = rig.speak();
    let second = rig.speak();
    rig.wait_preview().await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    rig.submit(false, None).unwrap();
    let first = first.await.unwrap();
    let view = rig.wait_preview().await;
    assert_ne!(view.utterance_id, first.id.to_string());
    rig.submit(false, None).unwrap();
    let second = second.await.unwrap();
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED, CLEANED]);
    let latency = rig.row(&second.id).fields.latency_ms.unwrap();
    assert!(latency < 300, "{latency}");
}

/// 패널을 연 채 앱을 끝내면 `Esc` 처럼 남긴다(D-52): `cancelled`, 패널에 띄운 결과, 마지막으로 받은 글은 수정 행. 기록을
/// 마치면 바로 돌아온다.
#[tokio::test]
async fn exit_records_the_last_synced_text() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    let view = rig.wait_preview().await;
    rig.type_text("고친");
    rig.type_text("고친 글");
    let started = std::time::Instant::now();
    rig.dictation
        .close_preview_on_exit(Duration::from_secs(5))
        .await;
    assert!(started.elapsed() < Duration::from_secs(2));
    // 처리 작업을 기다리지 않아도 기록이 이미 있다.
    let id: UtteranceId = view.utterance_id.parse().unwrap();
    let row = rig.row(&id);
    assert_eq!(row.fields.status, UtteranceStatus::Cancelled);
    assert_eq!(final_text(&row).as_deref(), Some(CLEANED));
    assert_eq!(rig.corrections(&id)[0].corrected_text.expose(), "고친 글");
    assert!(rig.output.pasted_texts().is_empty());
    assert_eq!(processing.await.unwrap().id, id);
    // 패널이 없으면 바로 돌아온다.
    rig.dictation
        .close_preview_on_exit(Duration::from_secs(5))
        .await;
}

// --- 녹음이 끝날 때까지 미루는 패널 -------------------------------------------------------------

impl Rig {
    /// 열린 패널에 보이는 알림.
    fn panel_note(&self) -> Option<Notice> {
        match self.dictation.preview_view().unwrap().note {
            Some(PreviewNote::Notice { notice }) => Some(notice),
            _ => None,
        }
    }

    /// `waiting` 을 기다리는 처리 중 발화 수.
    fn waiting(&self, waiting: Waiting) -> usize {
        let state = self.dictation.lock();
        let all = state.processing.values();
        all.filter(|p| p.waiting == Some(waiting)).count()
    }

    async fn wait_panels_waiting(&self, count: usize) {
        until("the results wait for their panels", || {
            self.waiting(Waiting::Panel) == count
        })
        .await;
    }

    /// 지금까지 연 패널의 발화(차례대로).
    fn opened(&self) -> Vec<UtteranceId> {
        let previews = self.ui.previews.lock().unwrap();
        previews.iter().filter_map(|open| *open).collect()
    }

    /// 녹음 알약이 온 차례대로의 「앞 글이 확인을 기다려요」.
    fn pill_waiting(&self) -> Vec<bool> {
        let pills = self.ui.pills.lock().unwrap();
        pills
            .iter()
            .filter_map(|pill| match pill {
                PillState::Recording {
                    preview_waiting, ..
                } => Some(*preview_waiting),
                _ => None,
            })
            .collect()
    }

    /// 뜬 패널을 입력하고 그 발화가 끝나기를 기다린다.
    async fn submit_next(&self, processing: JoinHandle<Processed>) -> UtteranceId {
        let view = self.wait_preview().await;
        self.submit(false, None).unwrap();
        let done = finished(processing).await;
        assert_eq!(done.id.to_string(), view.utterance_id);
        assert_eq!(done.status, UtteranceStatus::Inserted);
        done.id
    }
}

fn slow_llm(steps: &[u64]) -> Arc<FakeLlm> {
    let step = |ms: &u64| LlmStep {
        delay: Duration::from_millis(*ms),
        result: Ok(CLEANED),
    };
    FakeLlm::new("anthropic-fast", steps.iter().map(step).collect())
}

#[tokio::test]
async fn panel_waits_for_the_running_recording() {
    let rig = preview_rig("preview", vec![slack()]);
    let first = rig.speak();
    rig.start_recording();
    rig.wait_panels_waiting(1).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(rig.opened().is_empty(), "the recording still runs");
    assert!(rig.dictation.is_recording());

    let second = rig.press(HotkeyAction::Finish).expect("processing");
    let first = rig.submit_next(first).await;
    let second = rig.submit_next(second).await;
    assert_eq!(rig.opened(), [first, second]);
}

/// 기다리는 동안 녹음을 거듭해도 앞 글이 모두 발화 순서대로 열린다. 첫 발화는 정리가 늦어 둘째보다 뒤에 온다.
#[tokio::test]
async fn waiting_panels_open_in_order() {
    let rig = preview_rig("preview", vec![slack()]);
    rig.llm.set(slow_llm(&[250, 5]));
    let first = rig.speak();
    let second = rig.speak();
    rig.start_recording();
    rig.wait_panels_waiting(1).await;
    assert!(!first.is_finished());
    rig.wait_panels_waiting(2).await;
    // 끝내자마자 다시 녹음한다. 그 사이에는 패널이 열릴 틈이 없다.
    let third = rig.press(HotkeyAction::Finish).expect("processing");
    rig.start_recording();
    rig.wait_panels_waiting(3).await;
    assert!(rig.opened().is_empty());
    let fourth = rig.press(HotkeyAction::Finish).expect("processing");

    let mut ids = Vec::new();
    for processing in [first, second, third, fourth] {
        ids.push(rig.submit_next(processing).await);
    }
    assert_eq!(rig.opened(), ids);
    assert_eq!(rig.output.pasted_texts().len(), 4);
}

/// 녹음 중 `Esc` 는 그 녹음만 버린다. 결과가 나와 기다리는 글은 둘 이상이어도 모두 차례로 열린다.
#[tokio::test]
async fn cancelled_recording_releases_the_waiting_panel() {
    let rig = preview_rig("preview", vec![slack()]);
    let first = rig.speak();
    let second = rig.speak();
    rig.start_recording();
    rig.wait_panels_waiting(2).await;
    rig.press(HotkeyAction::Cancel);
    assert!(!rig.dictation.is_recording());

    let first = rig.submit_next(first).await;
    let second = rig.submit_next(second).await;
    assert_eq!(rig.opened(), [first, second]);
    until("the cancelled recording settles", || {
        !rig.dictation.is_busy()
    })
    .await;
    assert_eq!(rig.output.pasted_texts().len(), 2);
}

/// 같은 때에 아직 정리 중인 발화는 녹음과 함께 취소하고, 앞 패널을 기다리는 바로 입력 발화는 살린다 — 취소하면 되찾을 수
/// 없다.
#[tokio::test]
async fn cancel_while_recording_spares_only_the_results_that_wait() {
    let rig = preview_rig("auto", vec![slack()]);
    rig.llm.set(slow_llm(&[5, 5, 2000]));
    let panel = rig.speak_with_tab();
    let input = rig.speak();
    let cleaning = rig.speak();
    rig.start_recording();
    rig.wait_panels_waiting(1).await;
    until("the second result waits behind the panel", || {
        rig.waiting(Waiting::Input) == 1
    })
    .await;
    rig.press(HotkeyAction::Cancel);

    let cleaning = finished(cleaning).await;
    assert_eq!(cleaning.status, UtteranceStatus::Cancelled);
    assert_eq!(final_text(&rig.row(&cleaning.id)), None);
    rig.submit_next(panel).await;
    assert_eq!(finished(input).await.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED, CLEANED]);
}

/// 녹음이 없을 때의 취소는 기다리는 글도 취소하지만 결과는 남아 `paste_last` 로 붙는다. `Esc` 를 잇달아 누르면 첫 번째가
/// 녹음을 버리고, 패널이 열리기 전에 온 두 번째가 기다리던 글을 취소한다.
#[tokio::test]
async fn cancel_while_waiting_keeps_the_result_in_history() {
    let rig = preview_rig("preview", vec![slack()]);
    let first = rig.speak();
    rig.start_recording();
    rig.wait_panels_waiting(1).await;
    rig.press(HotkeyAction::Cancel);
    rig.press(HotkeyAction::Cancel);

    let first = finished(first).await;
    assert_eq!(first.status, UtteranceStatus::Cancelled);
    assert!(rig.opened().is_empty());
    let row = rig.row(&first.id);
    assert_eq!(row.fields.status, UtteranceStatus::Cancelled);
    assert_eq!(final_text(&row).as_deref(), Some(CLEANED));
    assert_eq!(row.fields.preview_ms, None, "the panel never opened");

    until("everything settles", || !rig.dictation.is_busy()).await;
    let pasted = rig.press(HotkeyAction::PasteLast).expect("paste");
    assert_eq!(finished(pasted).await.id, first.id);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
}

/// 마이크를 여는 동안 결과가 나온 앞 발화도 기다리고, 녹음을 시작하지 못하면 바로 열린다.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_recording_that_fails_to_start_releases_the_waiting_panel() {
    let rig = Arc::new(preview_rig("preview", vec![slack()]));
    rig.llm.set(slow_llm(&[50]));
    let first = rig.speak();
    let opened_early = Arc::new(AtomicBool::new(false));
    {
        let (rig_in, early) = (Arc::downgrade(&rig), Arc::clone(&opened_early));
        *rig.recorder.while_opening.lock().unwrap() = Some(Box::new(move || {
            let rig = rig_in.upgrade().expect("the rig outlives the recording");
            let started = std::time::Instant::now();
            while rig.waiting(Waiting::Panel) == 0 && started.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(2));
            }
            std::thread::sleep(Duration::from_millis(50));
            early.store(!rig.opened().is_empty(), Ordering::SeqCst);
        }));
    }
    rig.recorder.fail.store(true, Ordering::SeqCst);
    {
        let rig = Arc::clone(&rig);
        tokio::task::spawn_blocking(move || {
            assert!(rig.dictation.handle(&record(CommandKind::Start)).is_none());
        })
        .await
        .unwrap();
    }
    assert!(!rig.dictation.is_recording());
    assert!(
        !opened_early.load(Ordering::SeqCst),
        "the panel opened while the microphone was opening"
    );
    rig.submit_next(first).await;
}

#[tokio::test]
async fn waiting_time_is_not_in_latency() {
    let rig = preview_rig("preview", vec![slack()]);
    let first = rig.speak();
    rig.start_recording();
    rig.wait_panels_waiting(1).await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    rig.press(HotkeyAction::Cancel);
    let id = rig.submit_next(first).await;
    let latency = rig.row(&id).fields.latency_ms.unwrap();
    assert!(latency < 500, "{latency}");
}

#[tokio::test]
async fn pill_says_a_text_is_waiting() {
    let rig = preview_rig("preview", vec![slack()]);
    let first = rig.speak();
    rig.start_recording();
    rig.wait_panels_waiting(1).await;
    // 첫 값은 첫 발화 자신의 녹음이다.
    assert_eq!(rig.pill_waiting(), [false, false, true]);
    // 기다리는 동안 시작한 녹음은 처음부터 보인다.
    let second = rig.press(HotkeyAction::Finish).expect("processing");
    rig.start_recording();
    assert_eq!(rig.pill_waiting(), [false, false, true, true]);
    rig.wait_panels_waiting(2).await;
    assert_eq!(rig.pill_waiting().len(), 4, "nothing changed on the pill");
    rig.press(HotkeyAction::Cancel);

    // 패널의 음성 수정 녹음은 알약에 보이지 않는다.
    rig.wait_preview().await;
    rig.wait_panels_waiting(1).await;
    let shown = rig.pill_waiting().len();
    rig.start_recording();
    rig.press(HotkeyAction::Cancel);
    rig.wait_idle().await;
    assert_eq!(rig.pill_waiting().len(), shown);
    rig.submit_next(first).await;
    rig.submit_next(second).await;
}

/// 기다리는 글이 있으면 `paste_last` 는 패널이 열렸을 때처럼 거절한다. 쌓아 두면 그 사이 바뀐 자리에 늦게 붙는다.
#[tokio::test]
async fn paste_last_is_refused_while_a_text_waits_for_its_panel() {
    let rig = preview_rig("auto", vec![slack()]);
    rig.dictate().await;
    let waiting = rig.speak_with_tab();
    rig.start_recording();
    rig.wait_panels_waiting(1).await;
    assert!(rig.press(HotkeyAction::PasteLast).is_none());
    rig.press(HotkeyAction::Cancel);
    rig.wait_preview().await;
    rig.dictation.preview_cancel().unwrap();
    finished(waiting).await;
    until("everything settles", || !rig.dictation.is_busy()).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED], "only the first");
}

/// 앱이 끝날 때 녹음 뒤에서 기다리던 글도 기록에 남는다. 패널을 기다리는 글과 그 뒤에서 입력을 기다리는 글 모두.
#[tokio::test]
async fn quitting_keeps_the_texts_that_wait() {
    let rig = preview_rig("auto", vec![slack()]);
    let panel = rig.speak_with_tab();
    let input = rig.speak();
    rig.start_recording();
    rig.wait_panels_waiting(1).await;
    until("the second result waits behind the panel", || {
        rig.waiting(Waiting::Input) == 1
    })
    .await;
    let ids: Vec<UtteranceId> = rig.dictation.lock().processing.keys().copied().collect();
    let started = std::time::Instant::now();
    rig.dictation
        .close_preview_on_exit(Duration::from_secs(5))
        .await;
    assert!(started.elapsed() < Duration::from_secs(2));
    // 처리 작업을 기다리지 않아도 기록이 이미 있다.
    assert_eq!(ids.len(), 2);
    for id in &ids {
        let row = rig.row(id);
        assert_eq!(row.fields.status, UtteranceStatus::Cancelled);
        assert_eq!(final_text(&row).as_deref(), Some(CLEANED));
    }
    assert!(rig.opened().is_empty());
    assert!(rig.output.pasted_texts().is_empty());
    for processing in [panel, input] {
        assert_eq!(
            finished(processing).await.status,
            UtteranceStatus::Cancelled
        );
    }
}

/// 열린 패널과 그 뒤에서 기다리는 패널이 함께 있을 때 끝내도 둘 다 남는다.
#[tokio::test]
async fn quitting_with_a_panel_open_keeps_the_one_behind_it() {
    let rig = preview_rig("preview", vec![slack()]);
    let first = rig.speak();
    let second = rig.speak();
    rig.wait_preview().await;
    rig.wait_panels_waiting(1).await;
    rig.dictation
        .close_preview_on_exit(Duration::from_secs(5))
        .await;
    assert!(!rig.dictation.is_busy(), "both are recorded");
    assert_eq!(rig.opened().len(), 1);
    for processing in [first, second] {
        let done = finished(processing).await;
        assert_eq!(done.status, UtteranceStatus::Cancelled);
        assert_eq!(final_text(&rig.row(&done.id)).as_deref(), Some(CLEANED));
    }
}

// --- 런타임 밖 스레드의 진입점 (판단 기록 「앱 확인 결함 1」) ---------------------------------

/// 동기 Tauri 명령은 메인 스레드에서 돈다 — Tokio 런타임 문맥이 없다. 시험 몸은 `#[tokio::test]` 가 아닌 평범한 스레드라
/// 같은 처지에서 진입점을 부른다. 런타임은 따로 만들어 리그를 세우고 기다리는 데만 쓴다.
fn outside_runtime() -> (tokio::runtime::Runtime, Rig, JoinHandle<Processed>) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (rig, processing) = {
        let _entered = runtime.enter();
        let rig = preview_rig("preview", vec![slack()]);
        let processing = rig.speak();
        (rig, processing)
    };
    runtime.block_on(rig.wait_preview());
    assert!(
        tokio::runtime::Handle::try_current().is_err(),
        "the test thread must stay outside the runtime"
    );
    (runtime, rig, processing)
}

/// 다시 정리(`⌘1`~`⌘9`)를 런타임 밖에서 불러도 패닉하지 않고 정리가 끝난다.
#[test]
fn reclean_from_a_thread_outside_the_runtime() {
    let (runtime, rig, processing) = outside_runtime();
    // 처음 정리는 이미 끝났다. 다시 정리가 받을 응답만 둔다.
    rig.llm
        .set(FakeLlm::new("anthropic-fast", vec![llm_ok(POLISHED)]));
    rig.dictation.preview_reclean(3).unwrap();
    let view = runtime.block_on(rig.wait_idle());
    assert_eq!(view.text, POLISHED);
    rig.dictation.preview_cancel().unwrap();
    runtime.block_on(processing).unwrap();
}

/// 음성 수정의 시작·끝을 런타임 밖에서 불러도 패닉하지 않고 글이 바뀐다.
#[test]
fn voice_edit_from_a_thread_outside_the_runtime() {
    let (runtime, rig, processing) = outside_runtime();
    *rig.stt.words.lock().unwrap() = vec!["확인 부탁해"];
    rig.select("확인해 줄래?");
    rig.dictation
        .preview_voice_start(EditPurpose::Respeak)
        .unwrap();
    rig.lock_editor();
    assert!(rig.dictation.is_recording());
    rig.dictation.preview_voice_stop();
    let view = runtime.block_on(rig.wait_idle());
    assert_eq!(view.text, "GitHub에 코드를 올렸어. 확인 부탁해");
    rig.dictation.preview_cancel().unwrap();
    runtime.block_on(processing).unwrap();
}

/// 음성 수정 중의 패널 `Esc` 를 런타임 밖에서 불러도 패닉하지 않고 그 작업만 멈춘다.
#[test]
fn cancel_during_voice_edit_from_a_thread_outside_the_runtime() {
    let (runtime, rig, processing) = outside_runtime();
    rig.dictation
        .preview_voice_start(EditPurpose::Append)
        .unwrap();
    rig.dictation.preview_cancel().unwrap();
    assert!(!rig.dictation.is_recording());
    runtime.block_on(rig.wait_idle());
    rig.dictation.preview_cancel().unwrap();
    let done = runtime.block_on(processing).unwrap();
    assert_eq!(done.status, UtteranceStatus::Cancelled);
}

/// 음성 수정의 끝만 런타임 밖에서 부른다. 시작은 런타임 안에서 해서 `preview_voice_stop` 의 `entered()`
/// 하나만 잡는다(위 시험은 시작의 `entered()` 가 먼저 패닉해 끝의 것을 따로 보지 못한다).
#[test]
fn voice_stop_alone_from_a_thread_outside_the_runtime() {
    let (runtime, rig, processing) = outside_runtime();
    *rig.stt.words.lock().unwrap() = vec!["확인 부탁해"];
    {
        let _entered = runtime.enter();
        rig.select("확인해 줄래?");
        rig.dictation
            .preview_voice_start(EditPurpose::Respeak)
            .unwrap();
        rig.lock_editor();
    }
    assert!(rig.dictation.is_recording());
    assert!(tokio::runtime::Handle::try_current().is_err());
    rig.dictation.preview_voice_stop();
    let view = runtime.block_on(rig.wait_idle());
    assert_eq!(view.text, "GitHub에 코드를 올렸어. 확인 부탁해");
    {
        let _entered = runtime.enter();
        rig.dictation.preview_cancel().unwrap();
    }
    runtime.block_on(processing).unwrap();
}

/// 음성 수정 중의 패널 `Esc` 만 런타임 밖에서 부른다. 시작과 패널 닫기는 런타임 안에서 해서 `preview_cancel` 의
/// `entered()` 하나만 잡는다.
#[test]
fn cancel_alone_during_voice_edit_from_a_thread_outside_the_runtime() {
    let (runtime, rig, processing) = outside_runtime();
    {
        let _entered = runtime.enter();
        rig.dictation
            .preview_voice_start(EditPurpose::Append)
            .unwrap();
    }
    assert!(tokio::runtime::Handle::try_current().is_err());
    rig.dictation.preview_cancel().unwrap();
    assert!(!rig.dictation.is_recording());
    runtime.block_on(rig.wait_idle());
    {
        let _entered = runtime.enter();
        rig.dictation.preview_cancel().unwrap();
    }
    let done = runtime.block_on(processing).unwrap();
    assert_eq!(done.status, UtteranceStatus::Cancelled);
}

// --- 선택 텍스트 맥락 (D-20) ----------------------------------------------------------------

const SELECTED: &str = "Kim님 PR 리뷰 부탁드려요";

/// 처리가 미리보기에 멈춰 시험이 끝나지 않는 대신 실패하게 한다(구분력을 볼 때 프로덕션 코드를 되돌리면 생긴다).
async fn within<F: std::future::Future>(fut: F) -> F::Output {
    tokio::time::timeout(Duration::from_secs(5), fut)
        .await
        .expect("processing did not finish (stuck in a preview?)")
}

/// 메신저 프로필(`output.mode` 는 `mode`)과 정리 제공자 하나, 선택 텍스트를 주는 가짜 출력.
fn selection_rig(mode: &str, output: FakeOutput) -> Rig {
    selection_rig_with(mode, output, |_| {})
}

fn selection_rig_with(mode: &str, output: FakeOutput, edit: impl FnOnce(&std::path::Path)) -> Rig {
    let set_mode = messenger_mode(mode);
    let rig = rig_with(FakeSttSource::new(&LONG_WORDS), output, |dir| {
        set_mode(dir);
        edit(dir);
    });
    rig.llm
        .set(FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED)]));
    rig
}

fn recording_selections(rig: &Rig) -> Vec<Option<PillSelection>> {
    rig.ui
        .pills
        .lock()
        .unwrap()
        .iter()
        .filter_map(|p| match p {
            PillState::Recording { selection, .. } => Some(selection.clone()),
            _ => None,
        })
        .collect()
}

fn last_user(rig: &Rig) -> String {
    let providers = rig.llm.providers.lock().unwrap();
    providers["anthropic-fast"]
        .last_user
        .lock()
        .unwrap()
        .clone()
        .unwrap_or_default()
}

#[tokio::test]
async fn a_selection_in_an_editable_field_is_context_and_is_not_overwritten() {
    let rig = selection_rig(
        "auto",
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
    );
    let done = within(rig.dictate()).await;

    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    // 편집 가능한 칸: 미리보기 없이, 붙여넣기 직전에 선택을 끝으로 접는다(규칙 8). 선택(「…부탁드려요」)과 결과
    // (「GitHub…」)가 붙지 않게 공백 하나를 둔다(D-62, 넣는 것은 platform).
    assert_eq!(
        rig.output.pasted_options()[0].paste.keep_selection,
        KeepSelection::Collapse
    );
    assert!(rig.output.pasted_options()[0].paste.space_before);
    assert!(rig.ui.previews.lock().unwrap().is_empty());
    assert!(
        last_user(&rig).starts_with(&format!("<SELECTED_TEXT>\n{SELECTED}\n</SELECTED_TEXT>")),
        "{}",
        last_user(&rig)
    );
    assert_eq!(
        recording_selections(&rig),
        vec![Some(PillSelection {
            chars: 16,
            shared_with: None,
            command: false,
            relay: false
        })]
    );
    // 녹음 중에만 `Backspace` 를 등록하고, 키를 떼면 처리가 끝나기 전에 바로 내린다(`CancelOnly`).
    assert_eq!(
        *rig.hotkeys.busy.lock().unwrap(),
        vec![
            HotkeyBusy::Selection,
            HotkeyBusy::CancelOnly,
            HotkeyBusy::Idle
        ]
    );

    let row = rig.row(&done.id);
    assert_eq!(row.fields.mode, Some(UtteranceMode::DictateWithContext));
    assert_eq!(
        row.fields.selected_text.as_ref().map(|t| t.expose()),
        Some(SELECTED)
    );
    assert_eq!(row.fields.selected_text_len, Some(16));
    assert_eq!(
        row.fields.selected_text_hash.as_deref(),
        Some(talkloft_core::selection::text_hash(SELECTED).as_str())
    );
    assert_eq!(
        row.fields.selection_source,
        Some(SelectionSource::Accessibility)
    );
    assert_eq!(row.fields.selection_editable, Some(true));
    assert_eq!(row.fields.output_mode, Some(OutputMode::Auto));
    // STT 용어 앞에 「Kim」「PR」.
    assert_eq!(stt_params(&row)["context_terms"], 2);
}

#[tokio::test]
async fn a_selection_where_nothing_can_be_typed_forces_the_preview() {
    let rig = selection_rig(
        "auto",
        FakeOutput::new(vec![slack()]).selecting(SELECTED, false),
    );
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.submit(false, None).unwrap();
    let done = within(processing).await.unwrap();

    assert_eq!(done.status, UtteranceStatus::Inserted);
    // 편집할 수 없는 곳이라고 읽었으면 같은 창에 넣어도 접지 않는다(화살표 키가 사용자가 고른 칸의 커서를 밀지 않게).
    assert_eq!(
        rig.output.pasted_options()[0].paste.keep_selection,
        KeepSelection::Off
    );
    assert!(!rig.output.pasted_options()[0].paste.space_before);
    let row = rig.row(&done.id);
    assert_eq!(row.fields.output_mode, Some(OutputMode::Preview));
    assert_eq!(row.fields.selection_editable, Some(false));
}

/// 프로필이 늘 미리보기이고 선택이 편집 가능한 칸에 있었으면, 그 칸에 넣을 때 선택을 접는다.
#[tokio::test]
async fn preview_into_the_editable_field_collapses_the_selection() {
    let rig = selection_rig(
        "preview",
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
    );
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.submit(false, None).unwrap();
    within(processing).await.unwrap();
    assert_eq!(
        rig.output.pasted_options()[0].paste.keep_selection,
        KeepSelection::Collapse
    );
}

#[tokio::test]
async fn preview_into_another_app_does_not_collapse_its_selection() {
    let rig = selection_rig(
        "preview",
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
    );
    let processing = rig.speak();
    rig.wait_preview().await;
    *rig.output.focus.lock().unwrap() = VecDeque::from([Ok(mail())]);
    rig.submit(false, Some(PreviewTarget::Current)).unwrap();
    within(processing).await.unwrap();
    assert_eq!(
        rig.output.pasted_options()[0].paste.keep_selection,
        KeepSelection::Off
    );
}

#[tokio::test]
async fn no_selection_keeps_plain_dictation() {
    let rig = selection_rig("auto", FakeOutput::new(vec![slack()]));
    let done = within(rig.dictate()).await;

    assert_eq!(rig.output.selection_reads.load(Ordering::SeqCst), 1);
    assert_eq!(
        rig.output.pasted_options()[0].paste.keep_selection,
        KeepSelection::Off
    );
    assert!(rig.ui.previews.lock().unwrap().is_empty());
    assert!(!last_user(&rig).contains("SELECTED_TEXT"));
    assert_eq!(recording_selections(&rig), vec![None]);
    assert_eq!(
        *rig.hotkeys.busy.lock().unwrap(),
        vec![
            HotkeyBusy::Recording,
            HotkeyBusy::CancelOnly,
            HotkeyBusy::Idle
        ]
    );
    let row = rig.row(&done.id);
    assert_eq!(row.fields.mode, Some(UtteranceMode::Dictate));
    assert!(row.fields.selected_text_len.is_none() && row.fields.selection_source.is_none());
}

#[tokio::test]
async fn an_excluded_app_or_a_profile_that_turned_it_off_is_not_read() {
    // 전역 제외 목록에 Slack.
    let rig = selection_rig_with(
        "auto",
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
        |dir| {
            let path = dir.join("config.yaml");
            let text = fs::read_to_string(&path).unwrap().replace(
                "    macos_bundle: [com.1password.1password, com.apple.keychainaccess]",
                "    macos_bundle: [com.1password.1password, com.tinyspeck.slackmacgap]",
            );
            fs::write(&path, text).unwrap();
        },
    );
    let done = within(rig.dictate()).await;
    assert_eq!(rig.output.selection_reads.load(Ordering::SeqCst), 0);
    assert_eq!(rig.row(&done.id).fields.mode, Some(UtteranceMode::Dictate));

    // 프로필이 `context.selected_text: false`.
    let rig = selection_rig_with(
        "auto",
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
        |dir| {
            let path = dir.join("profiles.yaml");
            let text = fs::read_to_string(&path).unwrap().replace(
                "    llm: { style: casual }",
                "    llm: { style: casual }\n    context: { selected_text: false }",
            );
            fs::write(&path, text).unwrap();
        },
    );
    let done = within(rig.dictate()).await;
    assert_eq!(rig.output.selection_reads.load(Ordering::SeqCst), 0);
    assert_eq!(
        rig.output.pasted_options()[0].paste.keep_selection,
        KeepSelection::Off
    );
    assert_eq!(rig.row(&done.id).fields.mode, Some(UtteranceMode::Dictate));
}

#[tokio::test]
async fn a_long_selection_is_cut_in_the_middle_to_max_chars() {
    let long: &'static str =
        Box::leak(format!("{}{}", "가".repeat(30), "나".repeat(30)).into_boxed_str());
    let rig = selection_rig_with(
        "auto",
        FakeOutput::new(vec![slack()]).selecting(long, true),
        |dir| {
            let path = dir.join("profiles.yaml");
            let text = fs::read_to_string(&path).unwrap().replace(
                "    llm: { style: casual }",
                "    llm: { style: casual }\n    context: { max_chars: 13 }",
            );
            fs::write(&path, text).unwrap();
        },
    );
    let done = within(rig.dictate()).await;
    let row = rig.row(&done.id);
    assert_eq!(
        row.fields.selected_text.as_ref().map(|t| t.expose()),
        Some("가가가가가\n…\n나나나나나")
    );
    assert_eq!(row.fields.selected_text_len, Some(13));
}

#[tokio::test]
async fn the_copy_fallback_reads_after_the_recording_starts_and_previews() {
    let rig = selection_rig(
        "auto",
        FakeOutput::new(vec![slack()]).copying(SELECTED, Duration::from_millis(30)),
    );
    assert!(rig.dictation.handle(&record(CommandKind::Start)).is_none());
    // 녹음은 복사를 기다리지 않고 바로 시작한다. 처음 알약에는 아직 선택이 없다.
    assert!(rig.dictation.is_recording());
    assert_eq!(recording_selections(&rig), vec![None]);
    tokio::time::sleep(Duration::from_millis(200)).await;
    // 복사 결과가 오면 같은 녹음 알약에 「선택 텍스트 N자 포함」이 붙고 `Backspace` 가 등록된다.
    assert_eq!(
        recording_selections(&rig)
            .last()
            .unwrap()
            .as_ref()
            .map(|s| s.chars),
        Some(16)
    );
    assert_eq!(
        rig.hotkeys.busy.lock().unwrap().last(),
        Some(&HotkeyBusy::Selection)
    );
    let processing = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
    rig.wait_preview().await;
    rig.submit(false, None).unwrap();
    let done = within(processing).await.unwrap();

    assert_eq!(rig.output.copies.load(Ordering::SeqCst), 1);
    let row = rig.row(&done.id);
    assert_eq!(row.fields.mode, Some(UtteranceMode::DictateWithContext));
    assert_eq!(
        row.fields.selection_source,
        Some(SelectionSource::CopyFallback)
    );
    // 복사 키로 읽었으면 편집 가능 여부는 「판단할 수 없음」이라 미리보기로 간다. 녹음을 시작한 창에 넣으면 붙여넣기
    // 직전에 오른쪽 화살표 하나로 선택을 접는다(D-62, 미리보기에서 바로 `Enter` 를 눌러도 선택을 바꾸지 않게). 같은 창의
    // 다른 입력 칸일 수도 있어 공백은 두지 않는다.
    assert_eq!(row.fields.selection_editable, None);
    assert_eq!(row.fields.output_mode, Some(OutputMode::Preview));
    assert_eq!(
        rig.output.pasted_options()[0].paste.keep_selection,
        KeepSelection::ArrowKey
    );
    assert!(!rig.output.pasted_options()[0].paste.space_before);
}

/// D-62: 복사 키로 읽은 선택도 다른 앱·창에 넣을 때는 접지 않는다.
#[tokio::test]
async fn the_copy_fallback_selection_is_not_collapsed_in_another_app() {
    let rig = selection_rig(
        "auto",
        FakeOutput::new(vec![slack()]).copying(SELECTED, Duration::ZERO),
    );
    let processing = rig.speak();
    rig.wait_preview().await;
    *rig.output.focus.lock().unwrap() = VecDeque::from([Ok(mail())]);
    rig.submit(false, Some(PreviewTarget::Current)).unwrap();
    within(processing).await.unwrap();
    assert_eq!(
        rig.output.pasted_options()[0].paste.keep_selection,
        KeepSelection::Off
    );
    assert!(!rig.output.pasted_options()[0].paste.space_before);
}

/// D-62: 편집 가능한 칸이어도 선택이 줄바꿈으로 끝나면(줄 단위 선택 등) 공백을 넣지 않는다.
#[tokio::test]
async fn no_space_after_a_selection_that_ends_with_a_newline() {
    let rig = selection_rig(
        "auto",
        FakeOutput::new(vec![slack()]).selecting("Kim님 PR 리뷰 부탁드려요\n", true),
    );
    within(rig.dictate()).await;
    assert_eq!(
        rig.output.pasted_options()[0].paste.keep_selection,
        KeepSelection::Collapse
    );
    assert!(!rig.output.pasted_options()[0].paste.space_before);
}

#[tokio::test]
async fn a_copy_fallback_that_lands_after_release_is_still_used() {
    let rig = selection_rig(
        "preview",
        FakeOutput::new(vec![slack()]).copying(SELECTED, Duration::from_millis(150)),
    );
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.submit(false, None).unwrap();
    let done = within(processing).await.unwrap();
    assert!(last_user(&rig).contains(SELECTED));
    assert_eq!(
        rig.row(&done.id).fields.mode,
        Some(UtteranceMode::DictateWithContext)
    );
}

#[tokio::test]
async fn the_copy_fallback_is_off_when_the_profile_turns_it_off() {
    let rig = selection_rig_with(
        "auto",
        FakeOutput::new(vec![slack()]).copying(SELECTED, Duration::ZERO),
        |dir| {
            let path = dir.join("profiles.yaml");
            let text = fs::read_to_string(&path).unwrap().replace(
                "    llm: { style: casual }",
                "    llm: { style: casual }\n    context: { selection_fallback_copy: false }",
            );
            fs::write(&path, text).unwrap();
        },
    );
    let done = within(rig.dictate()).await;
    assert_eq!(rig.output.copies.load(Ordering::SeqCst), 0);
    assert_eq!(rig.row(&done.id).fields.mode, Some(UtteranceMode::Dictate));
}

#[tokio::test]
async fn backspace_while_recording_drops_the_selection() {
    let rig = selection_rig(
        "auto",
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
    );
    assert!(rig.dictation.handle(&record(CommandKind::Start)).is_none());
    rig.dictation
        .handle(&command(HotkeyAction::DropSelection, CommandKind::Trigger));
    let done = within(rig.dictation.handle(&record(CommandKind::Stop)).unwrap())
        .await
        .unwrap();

    // 알약은 「포함」을 지우고, `Backspace` 는 녹음이 끝나기 전에 내린다.
    assert_eq!(
        recording_selections(&rig),
        vec![
            Some(PillSelection {
                chars: 16,
                shared_with: None,
                command: false,
                relay: false
            }),
            None
        ]
    );
    assert_eq!(
        *rig.hotkeys.busy.lock().unwrap(),
        vec![
            HotkeyBusy::Selection,
            HotkeyBusy::Recording,
            HotkeyBusy::CancelOnly,
            HotkeyBusy::Idle
        ]
    );
    // 맥락 없이 처리한다: 프롬프트·STT 용어·기록·입력 위치 모두.
    assert!(!last_user(&rig).contains("SELECTED_TEXT"));
    assert_eq!(
        rig.output.pasted_options()[0].paste.keep_selection,
        KeepSelection::Off
    );
    let row = rig.row(&done.id);
    assert_eq!(row.fields.mode, Some(UtteranceMode::Dictate));
    assert!(row.fields.selected_text.is_none() && row.fields.selected_text_len.is_none());
    assert_eq!(stt_params(&row)["context_terms"], 0);
}

#[tokio::test]
async fn backspace_before_the_copy_lands_drops_the_late_selection() {
    let rig = selection_rig(
        "auto",
        FakeOutput::new(vec![slack()]).copying(SELECTED, Duration::from_millis(100)),
    );
    assert!(rig.dictation.handle(&record(CommandKind::Start)).is_none());
    rig.dictation
        .handle(&command(HotkeyAction::DropSelection, CommandKind::Trigger));
    tokio::time::sleep(Duration::from_millis(300)).await;
    let done = within(rig.dictation.handle(&record(CommandKind::Stop)).unwrap())
        .await
        .unwrap();
    assert_eq!(rig.output.copies.load(Ordering::SeqCst), 1);
    // 늦게 온 복사 결과는 알약에도 붙지 않는다.
    assert!(recording_selections(&rig).iter().all(Option::is_none));
    assert_eq!(rig.row(&done.id).fields.mode, Some(UtteranceMode::Dictate));
    assert!(rig.ui.previews.lock().unwrap().is_empty());
}

#[tokio::test]
async fn store_context_false_keeps_only_length_and_hash() {
    let rig = selection_rig_with(
        "auto",
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
        |dir| {
            let path = dir.join("config.yaml");
            let text = fs::read_to_string(&path)
                .unwrap()
                .replace("  store_context: true ", "  store_context: false ");
            fs::write(&path, text).unwrap();
        },
    );
    let done = within(rig.dictate()).await;
    let row = rig.row(&done.id);
    assert_eq!(row.fields.mode, Some(UtteranceMode::DictateWithContext));
    assert!(row.fields.selected_text.is_none());
    assert_eq!(row.fields.selected_text_len, Some(16));
    assert!(row.fields.selected_text_hash.is_some());
    // 기록에 남기지 않아도 정리에는 쓴다.
    assert!(last_user(&rig).contains(SELECTED));
}

#[tokio::test]
async fn a_short_utterance_skips_the_llm_without_the_selection_but_keeps_it() {
    let rig = rig_with(
        FakeSttSource::new(&["좋아요"]),
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
        messenger_mode("auto"),
    );
    let llm = FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED)]);
    rig.llm.set(Arc::clone(&llm));
    let done = within(rig.dictate()).await;
    assert_eq!(llm.calls(), 0);
    assert_eq!(rig.output.pasted_texts(), vec!["좋아요"]);
    // LLM 을 건너뛰어도 선택은 맥락이었고 덮어쓰지 않는다.
    assert_eq!(
        rig.output.pasted_options()[0].paste.keep_selection,
        KeepSelection::Collapse
    );
    let row = rig.row(&done.id);
    assert_eq!(
        row.fields.llm_skipped_reason.as_deref(),
        Some("short_utterance")
    );
    assert_eq!(row.fields.mode, Some(UtteranceMode::DictateWithContext));
}

#[tokio::test]
async fn the_first_selection_sent_to_an_api_provider_is_announced_once() {
    let rig = selection_rig(
        "auto",
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
    );
    rig.llm.providers.lock().unwrap()["anthropic-fast"]
        .leaves_device
        .store(true, Ordering::SeqCst);
    within(rig.dictate()).await;
    within(rig.dictate()).await;
    assert_eq!(
        recording_selections(&rig),
        vec![
            Some(PillSelection {
                chars: 16,
                shared_with: Some("anthropic-fast".into()),
                command: false,
                relay: false
            }),
            Some(PillSelection {
                chars: 16,
                shared_with: None,
                command: false,
                relay: false
            })
        ]
    );
}

#[tokio::test]
async fn reclean_from_the_preview_keeps_the_selection_context() {
    let rig = selection_rig(
        "preview",
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
    );
    let processing = rig.speak();
    rig.wait_preview().await;
    rig.llm.providers.lock().unwrap().clear();
    rig.llm.set(FakeLlm::new(
        "anthropic-fast",
        vec![llm_ok("다시 정리했어요 확인해 주세요")],
    ));
    // 2 = 메신저(켜진 프로필 차례: ai_coding, messenger, document).
    rig.dictation.preview_reclean(2).unwrap();
    // 다시 정리가 끝나야 `Esc` 가 패널을 닫는다(돌고 있으면 그 작업만 멈춘다, D-61).
    rig.wait_idle().await;
    assert!(last_user(&rig).contains(SELECTED), "{}", last_user(&rig));
    rig.dictation.preview_cancel().unwrap();
    within(processing).await.unwrap();
}

/// 단축키 단계는 녹음과 처리를 나눈다: 녹음 중은 `Recording`(선택 텍스트를 넣었으면 `Selection`), 키를 떼고 처리하는 동안은
/// `CancelOnly` 다. 앞 발화를 처리하는 중에 새로 녹음하면 녹음 쪽을 따른다.
#[tokio::test]
async fn the_busy_level_separates_recording_from_processing() {
    for (selected, recording) in [
        (false, HotkeyBusy::Recording),
        (true, HotkeyBusy::Selection),
    ] {
        let output = FakeOutput::new(vec![slack()]);
        let rig = selection_rig(
            "auto",
            if selected {
                output.selecting(SELECTED, true)
            } else {
                output
            },
        );
        rig.llm.set(FakeLlm::new(
            "anthropic-fast",
            vec![LlmStep {
                delay: Duration::from_millis(200),
                result: Ok(CLEANED),
            }],
        ));
        let level = || *rig.hotkeys.busy.lock().unwrap().last().unwrap();

        assert!(rig.dictation.handle(&record(CommandKind::Start)).is_none());
        assert_eq!(level(), recording);
        let first = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
        assert_eq!(level(), HotkeyBusy::CancelOnly);

        assert!(rig.dictation.handle(&record(CommandKind::Start)).is_none());
        assert_eq!(level(), recording);
        let second = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
        assert_eq!(level(), HotkeyBusy::CancelOnly);

        within(first).await.unwrap();
        within(second).await.unwrap();
        assert_eq!(level(), HotkeyBusy::Idle);
    }
}

/// 선택을 넣은 녹음을 취소해도 `Backspace` 는 녹음과 함께 바로 내린다.
#[tokio::test]
async fn cancelling_a_recording_with_a_selection_drops_backspace_at_once() {
    let rig = selection_rig(
        "auto",
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
    );
    assert!(rig.dictation.handle(&record(CommandKind::Start)).is_none());
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    assert!(!rig.dictation.is_recording());
    assert_eq!(
        rig.hotkeys.busy.lock().unwrap()[..2],
        [HotkeyBusy::Selection, HotkeyBusy::CancelOnly]
    );
    for _ in 0..200 {
        if rig.hotkeys.busy.lock().unwrap().last() == Some(&HotkeyBusy::Idle) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(
        *rig.hotkeys.busy.lock().unwrap(),
        vec![
            HotkeyBusy::Selection,
            HotkeyBusy::CancelOnly,
            HotkeyBusy::Idle
        ]
    );
    assert!(rig.output.pasted_texts().is_empty());
}

// --- 선택 텍스트 명령 방식 (D-20 「명령 방식」, D-66) ---------------------------------------------

const REWRITTEN: &str = "Could you review Kim's PR, please?";

fn edit_selection(kind: CommandKind) -> HotkeyCommand {
    command(HotkeyAction::EditSelection, kind)
}

/// 메신저 프로필(바로 입력)에 정리 제공자 하나. 명령 방식은 입력 방식과 상관없이 늘 미리보기다.
fn command_rig(output: FakeOutput) -> Rig {
    command_rig_with(output, &LONG_WORDS, |_| {})
}

fn command_rig_with(
    output: FakeOutput,
    words: &[&'static str],
    edit: impl FnOnce(&std::path::Path),
) -> Rig {
    let rig = rig_with(FakeSttSource::new(words), output, edit);
    rig.llm
        .set(FakeLlm::new("anthropic-fast", vec![llm_ok(REWRITTEN)]));
    rig
}

impl Rig {
    /// `edit_selection` 을 누르고 뗀다. 처리가 시작되면 그 작업.
    fn speak_command(&self) -> Option<JoinHandle<Processed>> {
        assert!(
            self.dictation
                .handle(&edit_selection(CommandKind::Start))
                .is_none()
        );
        self.dictation.handle(&edit_selection(CommandKind::Stop))
    }

    fn last_pill(&self) -> Option<PillState> {
        self.ui.pills.lock().unwrap().last().cloned()
    }
}

fn command_notice(reason: CommandReason) -> PillState {
    PillState::Notice {
        notice: Notice::Command { reason },
        earlier: false,
    }
}

#[tokio::test]
async fn a_command_rewrites_the_selection_and_replaces_it_after_the_preview() {
    let rig = command_rig(FakeOutput::new(vec![slack()]).selecting(SELECTED, true));
    let processing = rig.speak_command().expect("processing starts");
    let view = rig.wait_preview().await;

    // 늘 미리보기다(메신저는 `auto`). 원래 선택과 새 텍스트를 나란히 보이고 `⌘1`~`⌘9` 는 없다.
    assert_eq!(
        view.command.as_ref().map(|c| c.selected_text.as_str()),
        Some(SELECTED)
    );
    assert_eq!(view.text, REWRITTEN);
    assert!(view.profiles.is_empty());
    assert!(rig.output.pasted_texts().is_empty());
    // 명령 프롬프트: 지시(사전 치환 뒤)와 다시 쓸 선택 텍스트.
    assert_eq!(
        last_user(&rig),
        format!(
            "<INSTRUCTION>{LONG_REPLACED}</INSTRUCTION>\n<SELECTED_TEXT>\n{SELECTED}\n</SELECTED_TEXT>"
        )
    );
    assert_eq!(
        recording_selections(&rig),
        vec![Some(PillSelection {
            chars: 16,
            shared_with: None,
            command: true,
            relay: false
        })]
    );

    rig.submit(false, None).unwrap();
    let done = within(processing).await.unwrap();

    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![REWRITTEN]);
    // 대체다: 선택을 접지 않고 띄어쓰기도 없다. 프로필의 Enter·「다른 앱에 붙임」은 쓰지 않는다.
    let options = rig.output.pasted_options()[0];
    assert_eq!(options.paste.keep_selection, KeepSelection::Off);
    assert!(!options.paste.space_before);
    assert!(!options.paste.press_enter);
    assert_eq!(options.on_focus_change, FocusChange::Clipboard);
    // 시작할 때 한 번, 넣기 직전에 한 번 읽었다.
    assert_eq!(rig.output.selection_reads.load(Ordering::SeqCst), 2);
    // 명령 녹음에는 `Backspace`(맥락 빼기)를 등록하지 않는다.
    assert!(
        !rig.hotkeys
            .busy
            .lock()
            .unwrap()
            .contains(&HotkeyBusy::Selection)
    );

    let row = rig.row(&done.id);
    assert_eq!(row.fields.mode, Some(UtteranceMode::Command));
    assert_eq!(
        row.fields.selected_text.as_ref().map(|t| t.expose()),
        Some(SELECTED)
    );
    assert_eq!(
        row.fields.selection_source,
        Some(SelectionSource::Accessibility)
    );
    assert_eq!(row.fields.output_mode, Some(OutputMode::Preview));
    assert_eq!(row.fields.llm_provider.as_deref(), Some("anthropic-fast"));
    assert_eq!(final_text(&row).as_deref(), Some(REWRITTEN));
    assert_eq!(row.fields.tone_shift, None);
    let version = rig
        .store
        .lock()
        .unwrap()
        .get_prompt_version(row.fields.prompt_version_id.as_ref().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(version.base_version, talkloft_core::COMMAND_PROMPT_VERSION);
    assert!(!version.system_text.expose().contains(SELECTED));
}

#[tokio::test]
async fn a_short_instruction_still_calls_the_llm() {
    let rig = command_rig_with(
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
        &["영어로"],
        |_| {},
    );
    let processing = rig.speak_command().unwrap();
    rig.wait_preview().await;
    rig.submit(false, None).unwrap();
    let done = within(processing).await.unwrap();
    assert_eq!(rig.output.pasted_texts(), vec![REWRITTEN]);
    let row = rig.row(&done.id);
    assert_eq!(row.fields.llm_skipped_reason, None);
    assert_eq!(row.fields.llm_provider.as_deref(), Some("anthropic-fast"));
}

/// 명령 체인: 프로필 `command_chain` → 프로필 `chain` → `llm.chain`.
#[tokio::test]
async fn a_command_uses_the_profile_command_chain() {
    let rig = command_rig_with(
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
        &LONG_WORDS,
        |dir| {
            let path = dir.join("profiles.yaml");
            let text = fs::read_to_string(&path).unwrap().replace(
                "    llm: { style: casual }",
                "    llm: { style: casual, command_chain: [local] }",
            );
            fs::write(&path, text).unwrap();
        },
    );
    rig.llm
        .set(FakeLlm::new("local", vec![llm_ok("로컬이 다시 씀")]));
    let processing = rig.speak_command().unwrap();
    rig.wait_preview().await;
    rig.submit(false, None).unwrap();
    let done = within(processing).await.unwrap();
    assert_eq!(rig.output.pasted_texts(), vec!["로컬이 다시 씀"]);
    assert_eq!(
        rig.row(&done.id).fields.llm_provider.as_deref(),
        Some("local")
    );
    // 첫 공유 알림(D-20 「표시와 제어」)과 정리가 명령 체인을 묻는다. 정리 체인은 묻지 않는다.
    let asked = rig.llm.asked_command.lock().unwrap().clone();
    assert!(!asked.is_empty());
    assert!(asked.iter().all(|p| p.as_deref() == Some("messenger")));
    assert!(rig.llm.asked.lock().unwrap().is_empty());
    assert_eq!(
        *rig.llm.warmed_command.lock().unwrap(),
        vec![Some("messenger".to_owned())]
    );
    assert!(rig.llm.warmed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_changed_selection_is_not_replaced() {
    let rig = command_rig(FakeOutput::new(vec![slack()]).selecting(SELECTED, true));
    let processing = rig.speak_command().unwrap();
    rig.wait_preview().await;
    // 미리보기 중에 사용자가 다른 글자를 골랐다.
    *rig.output.selection.lock().unwrap() = SelectionRead::Read {
        text: "다른 문장".into(),
        editable: Some(true),
    };
    rig.submit(false, None).unwrap();
    let done = within(processing).await.unwrap();

    assert_eq!(done.status, UtteranceStatus::ClipboardOnly);
    assert!(rig.output.pasted_texts().is_empty());
    assert_eq!(*rig.output.clipboard.lock().unwrap(), vec![REWRITTEN]);
    assert_eq!(
        rig.last_pill(),
        Some(PillState::Notice {
            notice: Notice::ClipboardOnly {
                reason: ClipboardReason::SelectionChanged
            },
            earlier: false
        })
    );
    assert_eq!(final_text(&rig.row(&done.id)).as_deref(), Some(REWRITTEN));
}

#[tokio::test]
async fn a_selection_that_went_away_is_not_replaced() {
    let rig = command_rig(FakeOutput::new(vec![slack()]).selecting(SELECTED, true));
    let processing = rig.speak_command().unwrap();
    rig.wait_preview().await;
    *rig.output.selection.lock().unwrap() = SelectionRead::Nothing;
    rig.submit(false, None).unwrap();
    let done = within(processing).await.unwrap();
    assert_eq!(done.status, UtteranceStatus::ClipboardOnly);
    assert!(rig.output.pasted_texts().is_empty());
}

#[tokio::test]
async fn a_copied_selection_is_checked_by_copying_again() {
    let rig =
        command_rig(FakeOutput::new(vec![slack()]).copying(SELECTED, Duration::from_millis(10)));
    let processing = rig.speak_command().unwrap();
    rig.wait_preview().await;
    rig.submit(false, None).unwrap();
    let done = within(processing).await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![REWRITTEN]);
    assert_eq!(
        rig.output.pasted_options()[0].paste.keep_selection,
        KeepSelection::Off
    );
    assert_eq!(rig.output.copies.load(Ordering::SeqCst), 2);
    assert_eq!(
        rig.row(&done.id).fields.selection_source,
        Some(SelectionSource::CopyFallback)
    );

    // 다시 복사한 것이 다르면 대체하지 않는다.
    let rig =
        command_rig(FakeOutput::new(vec![slack()]).copying(SELECTED, Duration::from_millis(10)));
    let processing = rig.speak_command().unwrap();
    rig.wait_preview().await;
    *rig.output.copied.lock().unwrap() = Some("지금 줄 전체");
    rig.submit(false, None).unwrap();
    let done = within(processing).await.unwrap();
    assert_eq!(done.status, UtteranceStatus::ClipboardOnly);
    assert!(rig.output.pasted_texts().is_empty());
}

/// 다른 앱으로 갔어도 묻지 않고 녹음을 시작한 앱으로 돌아가 그 선택을 확인한 뒤 넣는다. 다른 앱에는 복사 키를 보내지
/// 않는다.
#[tokio::test]
async fn a_command_goes_back_to_the_starting_app_without_asking() {
    let rig = command_rig(FakeOutput::new(vec![slack(), mail()]).selecting(SELECTED, true));
    let processing = rig.speak_command().unwrap();
    rig.wait_preview().await;
    assert_eq!(rig.submit(false, None), Ok(PreviewSubmit::Inserting));
    let done = within(processing).await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(*rig.output.activated.lock().unwrap(), vec![slack()]);
    assert_eq!(rig.output.pasted_texts(), vec![REWRITTEN]);
}

#[tokio::test]
async fn a_selection_that_cannot_start_a_command_is_dropped_without_a_record() {
    for (output, reason) in [
        (FakeOutput::new(vec![slack()]), CommandReason::NoSelection),
        (
            FakeOutput::new(vec![slack()]).selecting(&"가".repeat(4001), true),
            CommandReason::TooLong {
                chars: 4001,
                max: 4000,
            },
        ),
        (
            {
                let output = FakeOutput::new(vec![slack()]);
                *output.selection.lock().unwrap() =
                    SelectionRead::Refused(talkloft_platform::RefusedReason::SecureField);
                output
            },
            CommandReason::Refused,
        ),
        (
            FakeOutput::new(vec![app("com.1password.1password", 7)]).selecting(SELECTED, true),
            CommandReason::Excluded,
        ),
    ] {
        let rig = command_rig(output);
        assert!(
            rig.dictation
                .handle(&edit_selection(CommandKind::Start))
                .is_none()
        );
        assert!(!rig.dictation.is_recording(), "{reason:?}");
        assert!(
            rig.dictation
                .handle(&edit_selection(CommandKind::Stop))
                .is_none()
        );
        assert_eq!(rig.last_pill(), Some(command_notice(reason.clone())));
        assert_eq!(rig.hotkeys.ended.load(Ordering::SeqCst), 1, "{reason:?}");
        assert!(rig.llm.warmed_command.lock().unwrap().is_empty());
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(rig.utterance_count(), 0, "{reason:?}");
        assert!(rig.ui.finished.lock().unwrap().is_empty());
    }
}

/// 맥락 방식을 끈 프로필(`context.selected_text: false`)도 명령 방식은 선택 텍스트를 읽는다.
#[tokio::test]
async fn context_off_does_not_turn_off_the_command() {
    let rig = command_rig_with(
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
        &LONG_WORDS,
        |dir| {
            let path = dir.join("profiles.yaml");
            let text = fs::read_to_string(&path).unwrap().replace(
                "    llm: { style: casual }",
                "    llm: { style: casual }\n    context: { selected_text: false }",
            );
            fs::write(&path, text).unwrap();
        },
    );
    let processing = rig.speak_command().unwrap();
    rig.wait_preview().await;
    rig.submit(false, None).unwrap();
    assert_eq!(
        within(processing).await.unwrap().status,
        UtteranceStatus::Inserted
    );
}

#[tokio::test]
async fn nothing_copied_drops_the_command_while_recording() {
    let output = FakeOutput::new(vec![slack()]);
    *output.selection.lock().unwrap() = SelectionRead::Unsupported;
    let rig = command_rig(output);
    assert!(
        rig.dictation
            .handle(&edit_selection(CommandKind::Start))
            .is_none()
    );
    until("the command is dropped", || !rig.dictation.is_recording()).await;
    assert_eq!(
        rig.last_pill(),
        Some(command_notice(CommandReason::NoSelection))
    );
    assert!(
        rig.dictation
            .handle(&edit_selection(CommandKind::Stop))
            .is_none()
    );
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(rig.utterance_count(), 0);
}

#[tokio::test]
async fn a_late_copy_that_cannot_start_the_command_is_dropped_after_release() {
    let output = FakeOutput::new(vec![slack()]);
    *output.selection.lock().unwrap() = SelectionRead::Unsupported;
    *output.copy_delay.lock().unwrap() = Duration::from_millis(200);
    let rig = command_rig(output);
    let processing = rig
        .speak_command()
        .expect("released before the copy finished");
    let done = within(processing).await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Cancelled);
    assert_eq!(
        rig.last_pill(),
        Some(command_notice(CommandReason::NoSelection))
    );
    assert_eq!(rig.utterance_count(), 0);
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.ui.previews.lock().unwrap().is_empty());
}

/// D-66: 체인이 모두 실패하면 받아쓴 지시를 넣지 않는다. 패널도 띄우지 않고 선택·클립보드는 그대로다.
#[tokio::test]
async fn a_failed_rewrite_leaves_the_selection_alone() {
    let rig = command_rig(FakeOutput::new(vec![slack()]).selecting(SELECTED, true));
    rig.llm.set(FakeLlm::new(
        "anthropic-fast",
        vec![llm_err(ProviderError::unavailable("http 503"))],
    ));
    let done = within(rig.speak_command().unwrap()).await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Failed);
    assert!(rig.ui.previews.lock().unwrap().is_empty());
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.output.clipboard.lock().unwrap().is_empty());
    assert_eq!(
        rig.last_pill(),
        Some(command_notice(CommandReason::RewriteFailed))
    );
    let row = rig.row(&done.id);
    assert_eq!(row.fields.mode, Some(UtteranceMode::Command));
    assert!(
        row.fields
            .llm_skipped_reason
            .as_deref()
            .unwrap()
            .starts_with("fallback_")
    );
    assert_eq!(final_text(&row), None);
}

/// 설명문을 앞에 붙인 응답은 다음 제공자로 넘어간다(명령 방식 출력 검사).
#[tokio::test]
async fn an_explanation_falls_back_to_the_next_provider() {
    let rig = command_rig(FakeOutput::new(vec![slack()]).selecting(SELECTED, true));
    rig.llm.set(FakeLlm::new(
        "anthropic-fast",
        vec![llm_ok("다음은 수정된 텍스트입니다:\nCould you review it?")],
    ));
    rig.llm.set(FakeLlm::new("local", vec![llm_ok(REWRITTEN)]));
    let processing = rig.speak_command().unwrap();
    let view = rig.wait_preview().await;
    assert_eq!(view.text, REWRITTEN);
    assert_eq!(view.header.llm_provider.as_deref(), Some("local"));
    rig.dictation.preview_cancel().unwrap();
    within(processing).await.unwrap();
}

/// 명령 방식의 패널은 다시 정리를 받지 않는다. 직접 고치기와 음성 수정(지시로 고치기도)은 되고, 고친 글은 수정 로그에 남아
/// `paste_last` 가 그것을 붙인다. 정리 예시 후보로는 쓰지 않는다.
#[tokio::test]
async fn command_panel_records_the_corrected_text() {
    let rig = command_rig(FakeOutput::new(vec![slack()]).selecting(SELECTED, true));
    let processing = rig.speak_command().unwrap();
    rig.wait_preview().await;
    assert_eq!(
        rig.dictation.preview_reclean(1).map(|_| ()),
        Err(PreviewError::NotInCommand)
    );
    rig.answers(vec![llm_ok("원글")]);
    rig.select("Could");
    let view = rig.ask(EditPurpose::Selection, ASKED).await;
    assert_eq!(view.text, REWRITTEN.replace("Could", "원글"));
    let view = rig.ask(EditPurpose::All, ASKED).await;
    assert_eq!(view.text, "원글");
    rig.type_text("고친 글");
    let view = rig.say("내일도요").await;
    assert_eq!(view.text, "고친 글 내일도요");
    rig.submit(false, None).unwrap();
    let done = within(processing).await.unwrap();
    assert_eq!(rig.output.pasted_texts(), vec!["고친 글 내일도요"]);
    let corrections = rig.corrections(&done.id);
    assert_eq!(corrections[0].corrected_text.expose(), "고친 글 내일도요");
    assert!(!corrections[0].use_as_example);
    assert_eq!(rig.row(&done.id).fields.preview_edit_count, Some(4));

    rig.press(HotkeyAction::PasteLast).unwrap().await.unwrap();
    assert_eq!(
        rig.output.pasted_texts().last().unwrap(),
        "고친 글 내일도요"
    );
}

#[tokio::test]
async fn backspace_does_not_drop_the_command_selection() {
    let rig = command_rig(FakeOutput::new(vec![slack()]).selecting(SELECTED, true));
    assert!(
        rig.dictation
            .handle(&edit_selection(CommandKind::Start))
            .is_none()
    );
    rig.dictation
        .handle(&command(HotkeyAction::DropSelection, CommandKind::Trigger));
    let processing = rig
        .dictation
        .handle(&edit_selection(CommandKind::Stop))
        .unwrap();
    let view = rig.wait_preview().await;
    assert_eq!(
        view.command.as_ref().map(|c| c.selected_text.as_str()),
        Some(SELECTED)
    );
    rig.dictation.preview_cancel().unwrap();
    let done = within(processing).await.unwrap();
    assert_eq!(rig.row(&done.id).fields.mode, Some(UtteranceMode::Command));
    assert_eq!(
        rig.hotkeys.busy.lock().unwrap().first(),
        Some(&HotkeyBusy::Recording)
    );
}

/// 명령 녹음은 `retry_last` 로 다시 처리하지 않는다(다시 처리는 받아쓰기라 지시를 글로 넣게 된다).
#[tokio::test]
async fn a_command_recording_is_not_kept_for_retry() {
    let rig = command_rig(FakeOutput::new(vec![slack()]).selecting(SELECTED, true));
    let processing = rig.speak_command().unwrap();
    rig.wait_preview().await;
    rig.dictation.preview_cancel().unwrap();
    within(processing).await.unwrap();
    assert!(rig.retry().is_none());
    assert_eq!(rig.last_pill(), Some(no_retry_audio_notice()));
}

/// D-66: LLM 을 끈 프로필(`llm.enabled: false`)에서는 선택 텍스트를 LLM 에 보내지 않는다 — 명령을 시작하지 않는다.
#[tokio::test]
async fn a_profile_with_llm_off_does_not_start_a_command() {
    let rig = command_rig_with(
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
        &LONG_WORDS,
        |dir| {
            let path = dir.join("profiles.yaml");
            let text = fs::read_to_string(&path).unwrap().replace(
                "    llm: { style: casual }",
                "    llm: { style: casual, enabled: false }",
            );
            fs::write(&path, text).unwrap();
        },
    );
    assert!(
        rig.dictation
            .handle(&edit_selection(CommandKind::Start))
            .is_none()
    );
    assert!(!rig.dictation.is_recording());
    assert_eq!(
        rig.last_pill(),
        Some(command_notice(CommandReason::LlmDisabled))
    );
    // 선택 텍스트를 읽지도 않는다.
    assert_eq!(rig.output.selection_reads.load(Ordering::SeqCst), 0);
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(rig.utterance_count(), 0);
}

/// D-66: 접근성이 편집할 수 없는 곳(웹 본문·대화 기록)이라고 읽은 선택도 명령은 시작하고 미리보기를 띄운다. 그 사실을
/// 미리 보이고, `Enter` 는 바꾸지 않고 결과를 클립보드에만 남긴다. 다시 읽지 않는다.
#[tokio::test]
async fn a_selection_that_cannot_be_edited_is_rewritten_to_the_clipboard() {
    let rig = command_rig(FakeOutput::new(vec![slack()]).selecting(SELECTED, false));
    let processing = rig.speak_command().unwrap();
    let view = rig.wait_preview().await;
    assert_eq!(view.command.as_ref().map(|c| c.replaceable), Some(false));
    rig.submit(true, None).unwrap();
    let done = within(processing).await.unwrap();

    assert_eq!(done.status, UtteranceStatus::ClipboardOnly);
    assert!(rig.output.pasted_texts().is_empty());
    assert_eq!(*rig.output.clipboard.lock().unwrap(), vec![REWRITTEN]);
    assert_eq!(rig.output.selection_reads.load(Ordering::SeqCst), 1);
    assert_eq!(
        rig.last_pill(),
        Some(PillState::Notice {
            notice: Notice::ClipboardOnly {
                reason: ClipboardReason::NotEditable
            },
            earlier: false
        })
    );
    let row = rig.row(&done.id);
    assert_eq!(row.fields.mode, Some(UtteranceMode::Command));
    assert_eq!(row.fields.selection_editable, Some(false));
    assert_eq!(final_text(&row).as_deref(), Some(REWRITTEN));

    // 편집 가능 여부를 모르는 복사 키 경로와 편집 가능한 칸은 바꿀 수 있다고 본다.
    let rig =
        command_rig(FakeOutput::new(vec![slack()]).copying(SELECTED, Duration::from_millis(10)));
    let processing = rig.speak_command().unwrap();
    assert_eq!(
        rig.wait_preview().await.command.map(|c| c.replaceable),
        Some(true)
    );
    rig.dictation.preview_cancel().unwrap();
    within(processing).await.unwrap();
}

/// 패널이 화면에서 내려가지 않으면(D-63) 키를 붙잡으므로 선택을 다시 읽지 않는다 — 복사 키라면 그 키가 패널로 간다. 알림은
/// 「붙여넣지 못함」 그대로다(선택이 바뀐 것도, 편집할 수 없는 것도 아니다).
#[tokio::test]
async fn a_panel_that_stays_on_screen_is_not_reread_for_a_command() {
    for editable in [true, false] {
        let rig = command_rig(FakeOutput::new(vec![slack()]).selecting(SELECTED, editable));
        rig.ui.on_screen_for.store(usize::MAX, Ordering::SeqCst);
        let processing = rig.speak_command().unwrap();
        rig.wait_preview().await;
        rig.submit(false, None).unwrap();
        let done = within(processing).await.unwrap();
        assert_eq!(done.status, UtteranceStatus::ClipboardOnly, "{editable}");
        assert_eq!(
            rig.output.selection_reads.load(Ordering::SeqCst),
            1,
            "{editable}"
        );
        assert_eq!(
            rig.last_pill(),
            Some(PillState::Notice {
                notice: Notice::ClipboardOnly {
                    reason: ClipboardReason::PasteFailed
                },
                earlier: false
            }),
            "{editable}"
        );
    }
}

// --- 최근 오디오 보관 (D-17, playground.md 「최근 오디오 보관 (선택)」) ---------------------------------

/// `config.yaml` 의 `history.keep_recent_audio.enabled` 를 바꾼다.
fn keep_recent_audio(dir: &std::path::Path, enabled: bool) {
    let path = dir.join("config.yaml");
    let text = fs::read_to_string(&path).unwrap();
    let (from, to) = if enabled {
        (
            "    enabled: false\n    count: 20",
            "    enabled: true\n    count: 20",
        )
    } else {
        (
            "    enabled: true\n    count: 20",
            "    enabled: false\n    count: 20",
        )
    };
    assert!(
        text.contains(from),
        "기본 config.yaml 의 keep_recent_audio 자리"
    );
    fs::write(&path, text.replace(from, to)).unwrap();
}

impl Rig {
    fn data_dir(&self) -> std::path::PathBuf {
        self.dir.path().join("data")
    }

    fn kept_audio(&self, row: &talkloft_store::Utterance) -> Option<Vec<f32>> {
        let path = row.fields.audio_path.as_deref()?;
        RecentAudio::in_data_dir(&self.data_dir())
            .read(path)
            .unwrap()
    }
}

#[tokio::test]
async fn recent_audio_is_not_written_when_off() {
    let rig = rig(
        FakeSttSource::new(&["깃헙에", "올렸어"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let done = rig.dictate().await;
    let retried = rig.retry().unwrap().await.unwrap();
    rig.dictation.prune_recent_audio();

    for id in [done.id, retried.id] {
        assert_eq!(rig.row(&id).fields.audio_path, None);
    }
    // 오디오는 어디에도 쓰지 않는다(구현 안내 규칙 4): 데이터 폴더조차 생기지 않는다.
    assert!(!rig.data_dir().exists());
}

#[tokio::test]
async fn recent_audio_is_kept_with_its_trace_when_on() {
    let rig = rig_with(
        FakeSttSource::new(&["깃헙에", "올렸어"]),
        FakeOutput::new(vec![slack(), slack()]),
        |dir| keep_recent_audio(dir, true),
    );
    let done = rig.dictate().await;
    let row = rig.row(&done.id);
    assert_eq!(
        row.fields.audio_path,
        Some(format!("audio/recent/{}.wav", done.id))
    );
    // VAD 를 거치지 않은 녹음 전체가 그대로 남는다.
    assert_eq!(rig.kept_audio(&row), Some(recorded_pcm(0.25).to_vec()));

    // `retry_last` 의 새 행은 같은 녹음을 제 ID 로 남긴다.
    let retried = rig.retry().unwrap().await.unwrap();
    let retried_row = rig.row(&retried.id);
    assert_eq!(
        retried_row.fields.audio_path,
        Some(format!("audio/recent/{}.wav", retried.id))
    );
    assert_eq!(
        rig.kept_audio(&retried_row),
        Some(recorded_pcm(0.25).to_vec())
    );

    // 끄면 남은 것을 모두 지운다.
    rig.reload(|dir| keep_recent_audio(dir, false));
    assert_eq!(rig.dictation.prune_recent_audio(), 2);
    assert_eq!(rig.kept_audio(&row), None);
}

#[tokio::test]
async fn a_command_recording_is_kept_but_not_for_retry() {
    let rig = command_rig_with(
        FakeOutput::new(vec![slack()]).selecting(SELECTED, true),
        &LONG_WORDS,
        |dir| keep_recent_audio(dir, true),
    );
    let processing = rig.speak_command().unwrap();
    rig.wait_preview().await;
    rig.submit(false, None).unwrap();
    let done = within(processing).await.unwrap();

    let row = rig.row(&done.id);
    assert_eq!(row.fields.mode, Some(UtteranceMode::Command));
    assert_eq!(rig.kept_audio(&row), Some(recorded_pcm(0.25).to_vec()));
    assert!(rig.retry().is_none());
}

#[tokio::test]
async fn a_recording_cancelled_while_recording_is_not_kept() {
    let rig = rig_with(
        FakeSttSource::new(&["안녕"]),
        FakeOutput::new(vec![slack()]),
        |dir| keep_recent_audio(dir, true),
    );
    rig.dictation.handle(&record(CommandKind::Start));
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    let finished = wait_finished(&rig, 1).await;
    let id = finished[0].utterance_id.parse().unwrap();

    assert_eq!(rig.row(&id).fields.audio_path, None);
    assert!(!rig.data_dir().exists());
}

/// 녹음 중에 보관을 끄면 녹음을 시작할 때 켜져 있었어도 쓰지 않는다(규칙 4). 미리보기 패널이 열린 동안 끈 것도 같다.
#[tokio::test]
async fn turning_recent_audio_off_while_recording_writes_nothing() {
    let rig = rig_with(
        FakeSttSource::new(&["깃헙에", "올렸어"]),
        FakeOutput::new(vec![slack()]),
        |dir| keep_recent_audio(dir, true),
    );
    assert!(rig.dictation.handle(&record(CommandKind::Start)).is_none());
    rig.reload(|dir| keep_recent_audio(dir, false));
    let done = rig
        .dictation
        .handle(&record(CommandKind::Stop))
        .unwrap()
        .await
        .unwrap();

    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(rig.row(&done.id).fields.audio_path, None);
    assert!(!rig.data_dir().exists());
}

#[tokio::test]
async fn history_copy_goes_to_the_clipboard_without_pasting() {
    let rig = rig(FakeSttSource::new(&[]), FakeOutput::new(vec![slack()]));
    rig.dictation.copy_to_clipboard("복사할 결과").unwrap();
    assert_eq!(*rig.output.clipboard.lock().unwrap(), vec!["복사할 결과"]);
    assert!(rig.output.pasted_texts().is_empty(), "붙여넣지 않는다");
}

// --- 통합 처리(D-74) ------------------------------------------------------------------------

const RELAY_TEXT: &str = "릴레이가 정리한 글이에요.";

/// 가짜 릴레이. 세션 열기에서 받은 묶음을 남기고, 조각마다 `"<n>번"` 을 전사한 것으로 답하고, `finish` 에서
/// [`RELAY_TEXT`] 를 낸다. `open_error`·`finish_error` 로 실패를 만든다. `warming` 은 열기와 조각 답의 값이다.
#[derive(Default)]
struct FakeRelay {
    open_error: Option<ProviderError>,
    finish_error: Option<ProviderError>,
    warming: AtomicBool,
    /// 열 때 받은 묶음(JSON 값).
    bundles: Mutex<Vec<serde_json::Value>>,
    chunks: AtomicUsize,
    finished: AtomicUsize,
    cancelled: AtomicUsize,
    /// 열렸다(시험이 열기를 기다린다).
    opened: Notify,
}

impl FakeRelay {
    fn opens(&self) -> usize {
        self.bundles.lock().unwrap().len()
    }
}

/// 흐름에 넘기는 제공자. 세션이 같은 가짜를 쥐게 `Arc` 로 감싼다.
struct FakeRelayProvider(Arc<FakeRelay>);

#[async_trait]
impl PipelineProvider for FakeRelayProvider {
    fn id(&self) -> &str {
        "home"
    }

    async fn open(
        &self,
        start: PipelineStart,
        _cancel: CancelToken,
    ) -> Result<Box<dyn PipelineSession>, ProviderError> {
        self.0
            .bundles
            .lock()
            .unwrap()
            .push(start.bundle.value.expose().clone());
        self.0.opened.notify_waiters();
        if let Some(error) = &self.0.open_error {
            return Err(error.clone());
        }
        Ok(Box::new(FakeRelaySession(Arc::clone(&self.0), 0)))
    }
}

/// 가짜와 이 세션이 받은 조각 수.
struct FakeRelaySession(Arc<FakeRelay>, usize);

#[async_trait]
impl PipelineSession for FakeRelaySession {
    async fn chunk(
        &mut self,
        _chunk: &AudioChunk,
        _cancel: CancelToken,
    ) -> Result<talkloft_core::ChunkAck, ProviderError> {
        self.0.chunks.fetch_add(1, Ordering::SeqCst);
        self.1 += 1;
        let n = self.1;
        Ok(talkloft_core::ChunkAck {
            transcribed: u32::try_from(n).unwrap(),
            warming: self.0.warming.load(Ordering::SeqCst),
        })
    }

    async fn finish(
        &mut self,
        _released_at: tokio::time::Instant,
        _cancel: CancelToken,
    ) -> Result<talkloft_core::PipelineOutcome, ProviderError> {
        self.0.finished.fetch_add(1, Ordering::SeqCst);
        if let Some(error) = &self.0.finish_error {
            return Err(error.clone());
        }
        let chunks = (0..self.1)
            .map(|i| talkloft_core::PipelineChunk {
                upstream: "gpu".to_owned(),
                model: "relay-stt".to_owned(),
                stt_ms: 40,
                vocabulary_sent: 0,
                text: Sensitive::new(format!("{i}번")),
            })
            .collect();
        Ok(talkloft_core::PipelineOutcome {
            raw_text: Sensitive::new("0번 1번".to_owned()),
            replaced_text: Sensitive::new("0번 1번".to_owned()),
            final_text: Sensitive::new(RELAY_TEXT.to_owned()),
            status: talkloft_core::PipelineStatus::Ok,
            trace: talkloft_core::PipelineTrace {
                chunks,
                llm_provider: Some("gpu-llm".to_owned()),
                llm_model: Some("relay-llm".to_owned()),
                llm_ms: Some(300),
                prompt_version_id: Some("pv-relay".to_owned()),
                ..talkloft_core::PipelineTrace::default()
            },
        })
    }

    fn cancel(&mut self) {
        self.0.cancelled.fetch_add(1, Ordering::SeqCst);
    }

    fn warming(&self) -> bool {
        self.0.warming.load(Ordering::SeqCst)
    }
}

/// 받아쓰기 제공자를 가짜로 둔 기본 설정 위에 가짜 릴레이를 잇는다.
fn relay_rig(relay: FakeRelay, output: FakeOutput) -> (Rig, Arc<FakeRelay>) {
    let rig = rig(FakeSttSource::new(&LONG_WORDS), output);
    rig.llm
        .set(FakeLlm::new("anthropic-fast", vec![llm_ok(CLEANED)]));
    let relay = Arc::new(relay);
    *rig.llm.relay.lock().unwrap() = Some(Arc::clone(&relay));
    (rig, relay)
}

fn relay_notices(rig: &Rig) -> Vec<Notice> {
    rig.ui
        .pills
        .lock()
        .unwrap()
        .iter()
        .filter_map(|p| match p {
            PillState::Notice { notice, .. } => Some(notice.clone()),
            _ => None,
        })
        .collect()
}

fn llm_calls(rig: &Rig) -> usize {
    rig.llm
        .providers
        .lock()
        .unwrap()
        .values()
        .map(|llm| llm.calls.load(Ordering::SeqCst))
        .sum()
}

#[tokio::test]
async fn an_integrated_dictation_inserts_the_relay_text_once_and_records_the_relay() {
    let (rig, relay) = relay_rig(
        FakeRelay::default(),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let done = within(rig.dictate()).await;

    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![RELAY_TEXT]);
    assert_eq!(relay.opens(), 1);
    assert_eq!(relay.finished.load(Ordering::SeqCst), 1);
    // 기기는 받아쓰지도 정리하지도 않고, 준비 운전도 하지 않는다(릴레이가 한다).
    assert_eq!(llm_calls(&rig), 0);
    assert!(rig.llm.warmed.lock().unwrap().is_empty());
    assert_eq!(processing_stages(&rig), strings(&["relay"]));
    assert!(relay_notices(&rig).is_empty());

    let row = rig.row(&done.id);
    assert_eq!(final_text(&row).as_deref(), Some(RELAY_TEXT));
    let params = stt_params(&row);
    assert_eq!(params["pipeline"]["relay"], "home");
    assert_eq!(params["pipeline"]["outcome"], "ok");
    assert_eq!(params["pipeline"]["prompt_version_id"], "pv-relay");
    // 기록의 프롬프트는 기기가 같은 묶음으로 조립한 것이다.
    assert!(row.fields.prompt_version_id.is_some());
    assert_eq!(row.fields.llm_provider.as_deref(), Some("gpu-llm"));
}

#[tokio::test]
async fn an_unreachable_relay_falls_back_to_steps_and_inserts_once_with_a_notice() {
    let relay = FakeRelay {
        open_error: Some(ProviderError::unavailable("no_upstream")),
        ..FakeRelay::default()
    };
    let (rig, relay) = relay_rig(relay, FakeOutput::new(vec![slack(), slack()]));
    let done = within(rig.dictate()).await;

    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    assert_eq!(relay.finished.load(Ordering::SeqCst), 0);
    assert_eq!(llm_calls(&rig), 1);
    assert_eq!(
        relay_notices(&rig),
        vec![Notice::RelayFallback {
            reason: RelayFallbackReason::Unavailable,
            inserted: true,
        }]
    );
    let params = stt_params(&rig.row(&done.id));
    assert_eq!(params["pipeline"]["outcome"], "fallback_unavailable");
}

/// `finish` 에서 실패해도 그 발화를 처음부터 단계별로 하고 글은 한 번만 들어간다.
#[tokio::test]
async fn a_failed_finish_falls_back_and_the_text_goes_in_once() {
    let relay = FakeRelay {
        finish_error: Some(ProviderError::auth("token refused")),
        ..FakeRelay::default()
    };
    let (rig, relay) = relay_rig(relay, FakeOutput::new(vec![slack(), slack()]));
    let done = within(rig.dictate()).await;

    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    assert_eq!(relay.finished.load(Ordering::SeqCst), 1);
    assert_eq!(relay.cancelled.load(Ordering::SeqCst), 1);
    assert_eq!(
        processing_stages(&rig),
        strings(&["relay", "cleaning", "cleaning:anthropic-fast"])
    );
    assert_eq!(
        relay_notices(&rig),
        vec![Notice::RelayFallback {
            reason: RelayFallbackReason::Auth,
            inserted: true,
        }]
    );
    assert_eq!(
        stt_params(&rig.row(&done.id))["pipeline"]["outcome"],
        "fallback_auth"
    );
}

/// 폴백할 기기 STT 가 없으면(모델 없음) 녹음은 하되 실패하고, 그 실패를 릴레이 사유와 함께 알린다.
#[tokio::test]
async fn without_a_device_stt_an_integrated_dictation_still_records_and_fails_with_the_relay_reason()
 {
    let relay = FakeRelay {
        open_error: Some(ProviderError::Timeout),
        ..FakeRelay::default()
    };
    let (rig, _relay) = relay_rig(relay, FakeOutput::new(vec![slack(), slack()]));
    rig.stt.ready.store(false, Ordering::SeqCst);
    let done = within(rig.dictate()).await;

    assert_eq!(done.status, UtteranceStatus::Failed);
    assert!(rig.output.pasted_texts().is_empty());
    assert_eq!(
        relay_notices(&rig),
        vec![Notice::RelayFallback {
            reason: RelayFallbackReason::Timeout,
            inserted: false,
        }]
    );
}

fn limited_relay() -> FakeRelay {
    FakeRelay {
        open_error: Some(ProviderError::LimitExceeded(talkloft_core::LimitHit {
            limit: talkloft_core::RelayLimit::Audio,
            resets_at_ms: Some(UnixMillis::now().0 + 60_000),
        })),
        ..FakeRelay::default()
    }
}

fn limit_outcomes(rig: &Rig) -> Vec<(LimitName, LimitOutcome, bool)> {
    let notices = relay_notices(rig).into_iter().map(|notice| match notice {
        Notice::LimitExceeded {
            limit,
            outcome,
            resets_at,
        } => (limit, outcome, resets_at.is_some()),
        other => panic!("unexpected notice: {other:?}"),
    });
    notices.collect()
}

/// 한도를 넘은 받아쓰기는 기기에서 처리하고, 까닭은 풀릴 때까지 한 번만 말한다. 기록은 다른 폴백과 같다.
#[tokio::test]
async fn a_used_up_relay_limit_is_told_once_while_dictation_goes_on() {
    let slacks = (0..4).map(|_| slack()).collect();
    let (rig, relay) = relay_rig(limited_relay(), FakeOutput::new(slacks));
    for _ in 0..2 {
        let done = within(rig.dictate()).await;
        assert_eq!(done.status, UtteranceStatus::Inserted);
        let params = stt_params(&rig.row(&done.id));
        assert_eq!(params["pipeline"]["outcome"], "fallback_unavailable");
    }
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED, CLEANED]);
    assert_eq!(relay.opens(), 2);
    assert_eq!(
        limit_outcomes(&rig),
        vec![(LimitName::Audio, LimitOutcome::Inserted, true)]
    );
}

/// 받아쓰지 못했으면 이미 말했어도 까닭을 말한다.
#[tokio::test]
async fn a_dictation_lost_to_the_limit_always_says_why() {
    let slacks = (0..4).map(|_| slack()).collect();
    let (rig, _relay) = relay_rig(limited_relay(), FakeOutput::new(slacks));
    rig.stt.ready.store(false, Ordering::SeqCst);
    for _ in 0..2 {
        let done = within(rig.dictate()).await;
        assert_eq!(done.status, UtteranceStatus::Failed);
    }
    assert_eq!(
        limit_outcomes(&rig),
        vec![(LimitName::Audio, LimitOutcome::NotTranscribed, true); 2]
    );
}

#[tokio::test]
async fn warming_shows_on_the_recording_pill_and_the_relay_stage() {
    let relay = FakeRelay::default();
    relay.warming.store(true, Ordering::SeqCst);
    let (rig, relay) = relay_rig(relay, FakeOutput::new(vec![slack(), slack()]));
    let opened = relay.opened.notified();
    assert!(rig.dictation.handle(&record(CommandKind::Start)).is_none());
    within(opened).await;
    let warming_pill = || {
        rig.ui
            .pills
            .lock()
            .unwrap()
            .iter()
            .any(|p| matches!(p, PillState::Recording { warming: true, .. }))
    };
    within(async {
        while !warming_pill() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    within(rig.dictation.handle(&record(CommandKind::Stop)).unwrap())
        .await
        .unwrap();
    // 키를 뗀 뒤 첫 표시가 이미 「모델을 올리는 중」이다. 결과가 오면 꺼진다.
    assert_eq!(processing_stages(&rig)[0], "relay:loading");
}

/// 선택 텍스트 맥락(D-20)은 세션을 열 때 묶음에 실린다 — 열기는 녹음 시작의 읽기가 끝날 때까지 기다린다.
#[tokio::test]
async fn the_selection_context_rides_in_the_bundle_of_the_deferred_open() {
    let (rig, relay) = relay_rig(
        FakeRelay::default(),
        FakeOutput::new(vec![slack(), slack()]).selecting(SELECTED, true),
    );
    let done = within(rig.dictate()).await;

    assert_eq!(rig.output.pasted_texts(), vec![RELAY_TEXT]);
    let bundles = relay.bundles.lock().unwrap().clone();
    assert_eq!(bundles.len(), 1);
    assert_eq!(bundles[0]["selected_text"], SELECTED);
    // 알약의 선택 칩은 통합 처리라고 알린다(첫 공유 안내가 「정리할 때」가 아니라 「받아쓰는 동안 릴레이에」).
    let shown = recording_selections(&rig);
    assert!(
        shown.iter().flatten().all(|s| s.relay) && !shown.is_empty(),
        "{shown:?}"
    );
    let row = rig.row(&done.id);
    assert_eq!(row.fields.mode, Some(UtteranceMode::DictateWithContext));
    assert_eq!(stt_params(&row)["pipeline"]["outcome"], "ok");
}

/// 열린 뒤 `Backspace` 로 맥락을 빼면 릴레이 세션을 버리고 단계별로 처음부터 해 결과에 맥락이 없다. 글은 한 번만,
/// 알림 없이 들어가고 기록의 까닭은 `fallback_context_removed` 다.
#[tokio::test]
async fn backspace_after_the_open_drops_the_relay_and_dictates_without_the_context() {
    let (rig, relay) = relay_rig(
        FakeRelay::default(),
        FakeOutput::new(vec![slack(), slack()]).selecting(SELECTED, true),
    );
    let opened = relay.opened.notified();
    assert!(rig.dictation.handle(&record(CommandKind::Start)).is_none());
    within(opened).await;
    rig.dictation
        .handle(&command(HotkeyAction::DropSelection, CommandKind::Trigger));
    let done = within(rig.dictation.handle(&record(CommandKind::Stop)).unwrap())
        .await
        .unwrap();

    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec![CLEANED]);
    assert_eq!(relay.bundles.lock().unwrap()[0]["selected_text"], SELECTED);
    assert_eq!(relay.cancelled.load(Ordering::SeqCst), 1);
    assert_eq!(relay.finished.load(Ordering::SeqCst), 0);
    assert!(!last_user(&rig).contains("SELECTED_TEXT"));
    assert!(relay_notices(&rig).is_empty());
    let row = rig.row(&done.id);
    assert_eq!(row.fields.mode, Some(UtteranceMode::Dictate));
    assert_eq!(
        stt_params(&row)["pipeline"]["outcome"],
        "fallback_context_removed"
    );
}

#[tokio::test]
async fn cancel_while_recording_does_not_fall_back() {
    let (rig, relay) = relay_rig(
        FakeRelay::default(),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let opened = relay.opened.notified();
    assert!(rig.dictation.handle(&record(CommandKind::Start)).is_none());
    within(opened).await;
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    within(async {
        while rig.ui.finished.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    assert!(rig.output.pasted_texts().is_empty());
    assert_eq!(relay.finished.load(Ordering::SeqCst), 0);
    assert_eq!(llm_calls(&rig), 0);
    assert!(relay_notices(&rig).is_empty());
}

/// 선택 텍스트 명령 방식은 통합 처리 프로필이어도 단계별이다(D-74 사용자 결정 6).
#[tokio::test]
async fn a_selection_command_never_goes_to_the_relay() {
    let rig = command_rig(FakeOutput::new(vec![slack()]).selecting(SELECTED, true));
    let relay = Arc::new(FakeRelay::default());
    *rig.llm.relay.lock().unwrap() = Some(Arc::clone(&relay));
    let processing = rig.speak_command().expect("processing starts");
    let view = rig.wait_preview().await;
    assert_eq!(view.text, REWRITTEN);
    rig.submit(false, None).unwrap();
    within(processing).await.unwrap();
    assert_eq!(relay.opens(), 0);
    assert_eq!(llm_calls(&rig), 1);
}

/// `retry_last` 도 통합 처리 프로필이면 남은 녹음으로 새 릴레이 세션을 연다.
#[tokio::test]
async fn retry_last_opens_a_new_relay_session() {
    let (rig, relay) = relay_rig(
        FakeRelay::default(),
        FakeOutput::new(vec![slack(), slack(), slack(), slack()]),
    );
    within(rig.dictate()).await;
    within(rig.retry().unwrap()).await.unwrap();
    assert_eq!(relay.opens(), 2);
    assert_eq!(rig.output.pasted_texts(), vec![RELAY_TEXT, RELAY_TEXT]);
}

/// 열기(`for_relay`)와 `Backspace` 가 같은 잠금으로 「무엇을 보냈나」에 합의한다: 열기 전에 빼면 싣지 않고 버릴 것도
/// 없으며, 실은 뒤에 빼면 버려야 한다고 알린다. 열기는 녹음 시작의 읽기(`mark_read`)를 기다린다.
#[tokio::test]
async fn the_relay_open_and_backspace_agree_on_what_was_sent() {
    let context =
        || SelectionContext::new(SELECTED, SelectionSource::Accessibility, Some(true), 4000);

    let slot = Arc::new(SelectionSlot::default());
    let waiting = tokio::spawn({
        let slot = Arc::clone(&slot);
        async move { slot.for_relay(SELECTION_WAIT).await }
    });
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(!waiting.is_finished(), "the open waits for the start read");
    slot.set(context(), None);
    slot.mark_read();
    assert!(within(waiting).await.unwrap().is_some());
    let dropped = slot.drop_selection();
    assert!(dropped.had && dropped.sent_to_relay);

    let slot = SelectionSlot::default();
    slot.set(context(), None);
    slot.mark_read();
    let dropped = slot.drop_selection();
    assert!(dropped.had && !dropped.sent_to_relay);
    assert!(slot.for_relay(SELECTION_WAIT).await.is_none());
}

/// 복사 키 대체(D-20)로 읽는 선택이 `SELECTION_WAIT`(1초) 안에 오면 미룬 세션 열기가 기다려 묶음에 싣는다.
#[tokio::test]
async fn a_copied_selection_within_the_wait_rides_in_the_bundle() {
    let (rig, relay) = relay_rig(
        FakeRelay::default(),
        FakeOutput::new(vec![slack(), slack()]).copying(SELECTED, Duration::from_millis(200)),
    );
    assert!(rig.dictation.handle(&record(CommandKind::Start)).is_none());
    let processing = rig
        .dictation
        .handle(&record(CommandKind::Stop))
        .expect("stop starts processing");
    // 복사로 읽은 선택은 편집 가능한 칸인지 몰라 미리보기로 간다(규칙 8). 넣기를 고른다.
    rig.wait_preview().await;
    rig.submit(false, None).unwrap();
    let done = within(processing).await.unwrap();

    assert_eq!(rig.output.copies.load(Ordering::SeqCst), 1);
    let bundles = relay.bundles.lock().unwrap().clone();
    assert_eq!(bundles.len(), 1);
    assert_eq!(bundles[0]["selected_text"], SELECTED);
    assert_eq!(rig.output.pasted_texts(), vec![RELAY_TEXT]);
    let row = rig.row(&done.id);
    assert_eq!(row.fields.mode, Some(UtteranceMode::DictateWithContext));
}

/// 복사 키 결과가 1초를 넘기면 맥락 없이 열고, 녹음 중에 늦게 온 결과는 버린다(알약·기록·입력 어디에도 맥락이 없다 —
/// 실은 묶음과 결과가 어긋나지 않게).
#[tokio::test]
async fn a_copied_selection_after_the_wait_is_dropped_and_the_session_opens_without_it() {
    let (rig, relay) = relay_rig(
        FakeRelay::default(),
        FakeOutput::new(vec![slack(), slack()]).copying(SELECTED, Duration::from_millis(1500)),
    );
    let opened = relay.opened.notified();
    assert!(rig.dictation.handle(&record(CommandKind::Start)).is_none());
    within(opened).await;
    // 복사 결과는 아직 녹음 중일 때 온다.
    within(async {
        while rig.output.copies.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(rig.dictation.is_recording());
    let done = within(rig.dictation.handle(&record(CommandKind::Stop)).unwrap())
        .await
        .unwrap();

    let bundles = relay.bundles.lock().unwrap().clone();
    assert_eq!(bundles.len(), 1);
    assert!(
        bundles[0]["selected_text"].is_null(),
        "{:?}",
        bundles[0]["selected_text"]
    );
    assert_eq!(rig.output.pasted_texts(), vec![RELAY_TEXT]);
    assert!(recording_selections(&rig).iter().all(Option::is_none));
    let row = rig.row(&done.id);
    assert_eq!(row.fields.mode, Some(UtteranceMode::Dictate));
    assert!(row.fields.selected_text_len.is_none());
}

/// 설정은 통합 처리인데 릴레이를 만들지 못해 단계별로 열었으면, 첫 공유 안내의 보낼 곳은 릴레이가 아니라 정리 체인이다.
#[tokio::test]
async fn a_relay_that_cannot_be_built_does_not_name_the_relay_in_the_first_share_notice() {
    let rig = selection_rig_with(
        "auto",
        FakeOutput::new(vec![slack(), slack()]).selecting(SELECTED, true),
        |dir| {
            let path = dir.join("config.yaml");
            let mut text = fs::read_to_string(&path).unwrap();
            text.push_str(
                "\npipeline:\n  mode: integrated\n  relay: home\n  relays:\n    home:\n      base_url: http://127.0.0.1:9\n      token: keychain:relay-home\n",
            );
            fs::write(&path, text).unwrap();
        },
    );
    assert_eq!(
        rig.assembly.lock().unwrap().integrated_relay(None),
        Some("home"),
        "the settings pick the relay"
    );
    rig.llm.providers.lock().unwrap()["anthropic-fast"]
        .leaves_device
        .store(true, Ordering::SeqCst);
    rig.llm.relay_fails.store(true, Ordering::SeqCst);
    let done = within(rig.dictate()).await;

    assert_eq!(
        recording_selections(&rig),
        vec![Some(PillSelection {
            chars: 16,
            shared_with: Some("anthropic-fast".into()),
            command: false,
            relay: false
        })]
    );
    assert!(stt_params(&rig.row(&done.id))["pipeline"].is_null());
}

/// 업데이트 재시작을 묻지 않는 동안(distribution.md 「자동 업데이트」): 녹음 중, 미리보기 패널이 열린 동안은 바쁘고,
/// 발화가 끝나면 한가하다.
#[tokio::test]
async fn busy_while_recording_or_previewing_and_idle_after() {
    let rig = preview_rig("preview", vec![slack()]);
    assert!(!rig.dictation.is_busy());

    rig.dictation.handle(&record(CommandKind::Start));
    assert!(rig.dictation.is_busy(), "recording");
    let processing = rig
        .dictation
        .handle(&record(CommandKind::Stop))
        .expect("stop starts processing");
    assert!(rig.dictation.is_busy(), "processing");

    rig.wait_preview().await;
    assert!(rig.dictation.is_busy(), "preview panel open");

    rig.submit(false, None).unwrap();
    processing.await.unwrap();
    assert!(!rig.dictation.is_busy());
}

// --- 녹음 중 미디어 (D-89) ------------------------------------------------------------------------

/// `rig` 의 녹음이 미디어를 일시 정지하게 한다. 돌려준 것으로 OS 가 받은 명령을 본다.
fn pausing(rig: &Rig) -> (FakeOs, Arc<RecordingMedia>) {
    let os = FakeOs::default();
    let media = fake_media(&os, rig.dir.path());
    *rig.recorder.media.lock().unwrap() = Some((Arc::clone(&media), MediaDuringRecording::Pause));
    (os, media)
}

/// 녹음을 시작하면 멈추고, 키를 떼면 처리를 기다리지 않고 되돌린다. 입력이 끊긴 녹음도 같다.
#[tokio::test]
async fn media_is_restored_at_the_stop_without_waiting_for_processing() {
    for cut in [false, true] {
        let mut stt = FakeSttSource::new(&["안녕"]);
        stt.delay = Duration::from_secs(3600);
        let rig = rig(stt, FakeOutput::new(vec![slack()]));
        rig.recorder.cut.store(cut, Ordering::SeqCst);
        let (os, media) = pausing(&rig);
        rig.dictation.handle(&record(CommandKind::Start));
        settle_media(&media);
        assert_eq!(os.acts(), ["pause"]);
        let processing = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
        settle_media(&media);
        assert_eq!(os.acts(), ["pause", "play"], "cut={cut}");
        assert!(!processing.is_finished(), "아직 처리 중이다");
        processing.abort();
    }
}

/// 취소도 녹음의 끝이다. 정지가 블로킹 풀에서 돌아 두 번 불려도 되돌리기는 한 번이다.
#[tokio::test]
async fn media_is_restored_once_when_the_recording_is_cancelled() {
    let rig = rig(
        FakeSttSource::new(&["안녕"]),
        FakeOutput::new(vec![slack()]),
    );
    let (os, media) = pausing(&rig);
    rig.dictation.handle(&record(CommandKind::Start));
    settle_media(&media);
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    wait_finished(&rig, 1).await;
    settle_media(&media);
    assert_eq!(os.acts(), ["pause", "play"]);
}

/// 마이크를 열지 못한 녹음과 마이크를 열지 않는 `retry_last` 는 OS 를 부르지 않는다.
#[tokio::test]
async fn media_is_untouched_when_the_microphone_does_not_open() {
    let rig = rig(
        FakeSttSource::new(&["안녕"]),
        FakeOutput::new(vec![slack()]),
    );
    rig.speak().await.unwrap();
    let (os, media) = pausing(&rig);
    rig.dictation
        .handle(&command(HotkeyAction::RetryLast, CommandKind::Trigger))
        .expect("다시 처리한다")
        .await
        .unwrap();
    rig.recorder.fail.store(true, Ordering::SeqCst);
    rig.dictation.handle(&record(CommandKind::Start));
    assert!(!rig.dictation.is_recording());
    settle_media(&media);
    assert_eq!(os.lock().calls, 0);
}

/// 시작할 수 없는 명령(선택 없음)은 마이크를 열었다가 바로 버린다. 멈췄으면 되돌리고, 멈추기 전이면 건너뛴다.
#[tokio::test]
async fn media_is_restored_when_a_command_is_refused() {
    let rig = command_rig(FakeOutput::new(vec![slack()]));
    let (os, media) = pausing(&rig);
    rig.dictation.handle(&edit_selection(CommandKind::Start));
    assert!(!rig.dictation.is_recording(), "시작하지 않았습니다");
    // 버린 녹음의 정지는 블로킹 풀에서 돈다.
    let source = rig.recorder.last();
    while !source.stopped.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    while Arc::strong_count(&source) > 2 {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    settle_media(&media);
    assert!(os.lock().playing, "{:?}", os.acts());
    assert!(matches!(os.acts().len(), 0 | 2), "{:?}", os.acts());
}

/// 음성 수정(D-61)도 녹음이라 시작할 때 멈추고 끝날 때 되돌린다.
#[tokio::test]
async fn media_is_paused_only_while_recording_a_voice_edit() {
    let rig = preview_rig("preview", vec![slack()]);
    let processing = rig.speak();
    rig.wait_preview().await;
    let (os, media) = pausing(&rig);
    rig.dictation
        .preview_voice_start(EditPurpose::Append)
        .unwrap();
    settle_media(&media);
    assert_eq!(os.acts(), ["pause"]);
    rig.dictation.preview_voice_stop();
    settle_media(&media);
    assert_eq!(os.acts(), ["pause", "play"]);
    rig.wait_idle().await;
    rig.dictation.preview_cancel().unwrap();
    processing.await.unwrap();
}
