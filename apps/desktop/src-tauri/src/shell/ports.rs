//! [`crate::dictation::Ports`] 의 실제 구현: runtime(마이크·STT), platform(포커스·붙여넣기·단축키), Tauri(화면).

use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use talkloft_audio::{AudioError, ChunkSegmenter, LevelCallback, RecordingSource, ReplaySource};
use talkloft_config::config_file::{
    MediaDuringRecording, SttDevice, SttMode, SttProviderConfig, VadConfig,
};
use talkloft_core::{
    AudioSource, CancelToken, ChainEntry, ProviderError, SttCapabilities, SttChain, SttProvider,
    SttRequest, SttResult, async_trait,
};
use talkloft_engine::TranscribeCppStt;
use talkloft_platform::paste::Paster;
use talkloft_platform::{
    FocusError, FocusProbe, FocusedApp, InsertOptions, InsertOutcome, MainThread, MainThreadError,
    PasteInFlight, ReceiptStatus, SystemFocus, TextInserter,
};
use talkloft_runtime::{Runtime, SttSlots};
use talkloft_store::UtteranceId;
use tauri::AppHandle;
use tauri_specta::Event;
use tokio::sync::OnceCell;

use crate::dictation::{
    Delivery, NotStarted, Output, PendingReceipt, Recorder, Recording, SttSource, UiEvents,
};
use crate::events::{
    AudioLevels, DictationFinished, EditSource, NotReadyReason, PillState, PillTranscriptChanged,
    PreviewPanelChanged, route,
};
use crate::media::{self, RecordingMedia};
use crate::model_setup::ModelProblem;
use crate::readiness::ModelState;
use crate::shell::idle::{IdleRevert, Lease};
use crate::shell::pill::{self, Pill};
use crate::shell::playground_slot::{DictationHold, PlaygroundSlot, PlaygroundTurn};
use crate::shell::preview_panel::PreviewPanel;
use crate::shell::windows;

// --- 마이크 -----------------------------------------------------------------------------------

/// 녹음마다 마이크 스트림을 열고 녹음이 끝나면 닫는다(Handy 기본값과 같다). 계속 열어 두면 첫 소리 지연은 줄지만
/// macOS 메뉴 막대의 마이크 표시가 늘 켜진다.
pub struct SystemRecorder {
    pub runtime: Arc<Runtime>,
    /// 열려 있는 음량 확인(`Services::preview`). 녹음을 열기 전에 닫는다 — 같은 마이크를 둘이 열지 않고, 음량 확인의
    /// `audio-levels` 가 알약 파형에 섞이지 않게(D-68 「녹음을 시작하면 닫는다」). 화면은 녹음이 끝난 뒤 다시 연다.
    pub level_preview: Arc<Mutex<Option<super::preview::LevelPreview>>>,
    /// 플레이그라운드 녹음(D-69). 받아쓰기 녹음이 마이크를 열기 전에 버리고, 이 녹음이 마이크를 쥔 동안 새로 시작하지
    /// 못하게 한다(받아쓰기가 이긴다).
    pub playground_mic: Arc<super::playground_mic::PlaygroundMic>,
    /// 녹음 중 미디어 처리(D-89).
    pub media: Arc<RecordingMedia>,
}

impl Recorder for SystemRecorder {
    fn start(&self, levels: LevelCallback) -> Result<Arc<dyn Recording>, NotStarted> {
        super::preview::close(&self.level_preview);
        super::playground_mic::begin_dictation(&self.playground_mic, || {
            media::record(&self.media, media_mode(&self.runtime), || {
                let capture = self
                    .runtime
                    .open_capture(Some(levels))
                    .map_err(audio_not_started)?;
                // `RecordingSource` 가 녹음 끝까지 스트림을 쥐고, 멈추면 놓는다. 여기서 쥔 것은 바로 버린다.
                let (source, _first_audio) =
                    RecordingSource::start(&capture).map_err(audio_not_started)?;
                Ok(Arc::new(source) as Arc<dyn Recording>)
            })
        })
    }

    fn replay(
        &self,
        pcm: &[f32],
        input_device: Option<String>,
        vad: &VadConfig,
    ) -> Result<Arc<dyn AudioSource>, NotStarted> {
        let segmenter = ChunkSegmenter::from_config(vad, self.runtime.vad_resources())
            .map_err(audio_not_started)?;
        Ok(Arc::new(ReplaySource::new(pcm, segmenter, input_device)))
    }
}

/// 지금 설정의 녹음 중 미디어 처리. 녹음을 시작할 때 읽는다. 동작하지 않는 OS 에서는 설정과 상관없이 그대로 둔다.
pub(crate) fn media_mode(runtime: &Runtime) -> MediaDuringRecording {
    if talkloft_platform::media::SUPPORTED {
        runtime
            .assembly()
            .config()
            .config
            .audio
            .media_during_recording
    } else {
        MediaDuringRecording::Keep
    }
}

/// audio 오류를 화면 문구의 까닭으로 나눈다. 오류 문장(영어)은 로그에만 간다.
pub(crate) fn audio_not_started(error: AudioError) -> NotStarted {
    let reason = match &error {
        AudioError::NoInputDevice => NotReadyReason::NoMicrophone,
        AudioError::PermissionDenied(_) => NotReadyReason::MicrophoneDenied,
        AudioError::MissingSileroModel | AudioError::InvalidVadSetting(_) | AudioError::Vad(_) => {
            NotReadyReason::VadFailed
        }
        AudioError::Device(_) | AudioError::NotRecording | AudioError::AlreadyRecording => {
            NotReadyReason::MicrophoneFailed
        }
    };
    NotStarted {
        reason,
        detail: error.to_string(),
    }
}

/// STT 모델 상태를 화면 문구의 까닭으로 나눈다.
pub(crate) fn model_not_started(state: ModelState) -> NotStarted {
    let (reason, detail) = match state {
        ModelState::Missing { model } => {
            let detail = format!("model {model} not downloaded");
            (NotReadyReason::ModelMissing { model }, detail)
        }
        ModelState::Downloading { percent } => (
            NotReadyReason::ModelDownloading,
            format!("model downloading ({percent}%)"),
        ),
        ModelState::Loading | ModelState::Ready | ModelState::OnDemand => {
            (NotReadyReason::ModelLoading, "model loading".to_owned())
        }
        ModelState::Failed { detail, .. } => (NotReadyReason::ModelFailed, detail),
    };
    NotStarted { reason, detail }
}

impl Recording for RecordingSource {
    fn stop_and_take(&self) -> Option<Arc<[f32]>> {
        match RecordingSource::stop_and_take(self) {
            Ok(finished) => Some(finished.pcm),
            Err(talkloft_audio::AudioError::NotRecording) => None,
            Err(error) => {
                // 오류는 조각 스트림에도 들어가 세션이 `audio_error` 로 남기고, 그때까지 받은 조각으로 처리를 이어 간다
                // (결정 6). 녹음 전체는 받지 못했으니 이 녹음은 다시 처리할 수 없다.
                tracing::warn!(%error, "recording stop failed");
                None
            }
        }
    }
}

// --- STT ------------------------------------------------------------------------------------

/// 올린 STT 제공자. 엔진은 한 번에 모델 하나만 올린다(engine `supervisor`) — 다른 제공자를 쓰는 프로필로 녹음하면
/// 첫 조각을 전사할 때 그 모델로 바꿔 올린다(hotkeys-profiles.md 「프로필마다 다른 STT 모델을 쓸 때」). 그동안 조각은
/// 전사 큐에 쌓여 잃지 않는다.
///
/// 올리기는 모두 [`EngineStt::ensure_loaded`] 하나를 거쳐 차례로 한다. 시작 직후의 배경 올리기와 첫 녹음이 같은 엔진에
/// 모델을 동시에 두 번 올리지 않게 하기 위해서다.
///
/// 올린 엔진은 제공자 이름만이 아니라 그 제공자의 모델 설정([`LoadKey`])으로 기억한다. 같은 제공자(`local`)의 `model`
/// 만 바꾸는 변경(카드 「쓰기」, 받은 뒤 쓰기, 가져오기·CLI·동기화)도 다음 올리기·녹음에서 새 모델로 다시 올린다
/// (models.md 「올리기와 준비 운전」: 설정이 바뀌어 기본 모델이 달라지면 같은 규칙으로 올린다). 옛 엔진은 전사마다 자기
/// 모델 명세를 엔진에 넘기므로, 이름만 보면 앱을 다시 켤 때까지 옛 모델로 받아쓴다.
///
/// 다른 모델을 쓴 녹음이 모두 끝나고 `stt.idle_unload_s` 동안 다시 쓰지 않으면 기본 모델로 되돌린다([`IdleRevert`]).
/// 그래야 다음 기본 프로필 녹음의 첫 조각이 모델 올리기를 기다리지 않는다.
///
/// 기본 경로(프로필 없음)의 방식이 원격을 쓰면(D-55, models.md 「올리기와 준비 운전」) 시작 때 아무것도 올리지 않고,
/// 되돌리기는 내리기다. 원격 경로의 이 기기 칸은 원격이 실패해 처음 올 때 올린다([`LazyStt`]).
pub struct EngineStt {
    runtime: Arc<Runtime>,
    inner: Mutex<SttState>,
    load_lock: Mutex<()>,
    on_change: Box<dyn Fn() + Send + Sync>,
    idle: IdleRevert,
    /// 도는 플레이그라운드 STT(D-69). 녹음 시작이 멈춘다 — 받아쓰기가 이긴다.
    playground: PlaygroundSlot,
}

struct SttState<T = TranscribeCppStt> {
    loaded: Option<Loaded<T>>,
    status: ModelState,
}

/// 올린 엔진과 그것을 올린 설정.
struct Loaded<T> {
    key: LoadKey,
    stt: Arc<T>,
}

/// 엔진에 올릴 모델을 정하는 값: 제공자 이름과 그 설정의 `model`·`model_path`·`quant`·`device`. 이 가운데 하나라도
/// 다르면 다른 모델이라 다시 올린다. 시간 제한(`timeout_ms`)처럼 올린 모델을 바꾸지 않는 필드는 보지 않는다. 카탈로그
/// 모델 ID·양자화는 대소문자를 가리지 않는다(runtime `stt::model_spec` 과 같다).
#[derive(Debug, Clone, PartialEq, Eq)]
struct LoadKey {
    provider: String,
    model: Option<String>,
    model_path: Option<String>,
    quant: Option<String>,
    device: SttDevice,
}

impl LoadKey {
    fn of(provider: &str, config: &SttProviderConfig) -> Self {
        Self {
            provider: provider.to_owned(),
            model: config.model.as_deref().map(str::to_ascii_lowercase),
            model_path: config.model_path.clone(),
            quant: config.quant.as_deref().map(str::to_ascii_lowercase),
            device: config.device(),
        }
    }
}

impl<T> SttState<T> {
    /// `key` 로 올린 엔진. 이름이 같아도 설정이 다르면(낡음) `None` 이다.
    fn current(&self, key: Option<&LoadKey>) -> Option<Arc<T>> {
        self.loaded
            .as_ref()
            .filter(|loaded| Some(&loaded.key) == key)
            .map(|loaded| Arc::clone(&loaded.stt))
    }
}

/// [`EngineStt::load_locked`] 의 몸통(엔진을 가짜로 바꿔 시험한다). `key` 로 올린 것이 있으면 그것을 쓰고 올리지 않는다
/// (두째 값 `false`). 없으면 낡은 것을 버리고 `load` 로 올린다 — 엔진 감독자는 새 모델을 올리기 전에 옛 워커를 내리므로
/// 두 모델이 함께 메모리에 있지 않다(D-46). `key` 가 `None`(지금 설정에 그 제공자가 없음)이면 `load` 가 실패를 알린다.
fn load_into<T>(
    inner: &Mutex<SttState<T>>,
    on_change: &dyn Fn(),
    key: Option<LoadKey>,
    load: impl FnOnce() -> Result<T, talkloft_runtime::stt::SttError>,
) -> Result<(Arc<T>, bool), String> {
    let lock = || inner.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(stt) = lock().current(key.as_ref()) {
        return Ok((stt, false));
    }
    {
        let mut state = lock();
        state.loaded = None;
        state.status = ModelState::Loading;
    }
    on_change();
    match (load(), key) {
        (Ok(stt), Some(key)) => {
            let stt = Arc::new(stt);
            let mut state = lock();
            state.loaded = Some(Loaded {
                key,
                stt: Arc::clone(&stt),
            });
            state.status = ModelState::Ready;
            drop(state);
            on_change();
            Ok((stt, true))
        }
        // 올렸는데 지금 설정에 그 제공자가 없다(올리는 사이 지워짐): 쓰되 기억하지 않는다 — 다음 올리기가 다시 본다.
        (Ok(stt), None) => {
            lock().status = ModelState::Ready;
            on_change();
            Ok((Arc::new(stt), true))
        }
        (Err(error), _) => {
            let detail = error.to_string();
            lock().status = ModelState::Failed {
                problem: ModelProblem::of_stt(&error),
                detail: detail.clone(),
            };
            on_change();
            Err(detail)
        }
    }
}

impl EngineStt {
    /// 기본 모델로 되돌리는 타이머는 `timers` 에 띄운다.
    pub fn new(
        runtime: Arc<Runtime>,
        timers: tokio::runtime::Handle,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new_cyclic(|this: &Weak<Self>| {
            let idle = {
                let runtime = Arc::clone(&runtime);
                let this = Weak::clone(this);
                IdleRevert::new(
                    timers,
                    move || {
                        let seconds = runtime.assembly().config().config.stt.idle_unload_s;
                        Duration::from_secs(u64::from(seconds))
                    },
                    move || {
                        if let Some(stt) = this.upgrade() {
                            stt.revert_to_default();
                        }
                    },
                )
            };
            Self {
                runtime,
                inner: Mutex::new(SttState {
                    loaded: None,
                    status: ModelState::Loading,
                }),
                load_lock: Mutex::new(()),
                on_change: Box::new(on_change),
                idle,
                playground: PlaygroundSlot::default(),
            }
        })
    }

    /// 다른 모델이 올라가 있으면 지금 설정의 `stt.default` 로 바꿔 올린다(스레드에서). 올린 것이 없거나(올리기 실패)
    /// 이미 기본 모델이면 아무것도 하지 않는다. 기본 방식이 원격을 쓰면 올라간 모델을 내린다(D-55).
    fn revert_to_default(self: &Arc<Self>) {
        let assembly = self.runtime.assembly();
        let default = assembly.config().config.stt.default.clone();
        let (loaded, current) = {
            let state = self.lock();
            match state.loaded.as_ref() {
                Some(loaded) => (
                    Some(loaded.key.provider.clone()),
                    state
                        .current(self.key_of(&loaded.key.provider).as_ref())
                        .is_some(),
                ),
                None => (None, false),
            }
        };
        match revert_action(
            assembly.default_stt_mode(),
            &default,
            loaded.as_deref().map(|name| (name, current)),
        ) {
            RevertAction::Keep => {}
            RevertAction::LoadDefault => {
                tracing::info!(
                    from = loaded,
                    to = default,
                    "stt idle; reverting to the default model"
                );
                self.load_default();
            }
            RevertAction::Unload => {
                tracing::info!(from = loaded, "stt idle; default uses remote, unloading");
                self.unload();
                self.set_status(self.on_demand_status(&assembly));
            }
        }
    }

    /// 지금 설정의 기본 경로를 따른다(스레드에서). 기본 방식이 `local` 이면 `stt.default` 를 올린다 — 모델이 없으면
    /// [`ModelState::Missing`] 로 남는다. 원격을 쓰면 올리지 않고, 쓰는 녹음이 없으면 올라간 모델을 바로 내린다(D-55).
    pub fn load_default(self: &Arc<Self>) {
        let this = Arc::clone(self);
        std::thread::Builder::new()
            .name("talkloft-stt-load".into())
            .spawn(move || {
                let assembly = this.runtime.assembly();
                if assembly.default_stt_mode() != SttMode::Local {
                    if !this.idle.in_use() {
                        this.unload();
                    }
                    this.set_status(this.on_demand_status(&assembly));
                    return;
                }
                let name = assembly.config().config.stt.default.clone();
                if let Err(missing) = this.check(&name) {
                    this.set_status(missing);
                    return;
                }
                let _ = this.ensure_loaded(&name);
            })
            .map(drop)
            .unwrap_or_else(|error| tracing::warn!(%error, "stt loader thread not started"));
    }

    /// 기본 방식이 원격을 쓸 때의 상태(D-55, 트레이 준비 상태는 기본 경로로 센다): 원격 먼저면 `stt.default` 모델이
    /// 쓸 수 없을 때(받지 않음·검증 안 됨 등) 그 상태가 할 일이고, 아니면 [`ModelState::OnDemand`]. 원격만이면 이 기기
    /// 모델을 세지 않는다. 이미 올라가 있으면(이 기기 방식 프로필) 준비됨이다.
    fn on_demand_status(&self, assembly: &talkloft_runtime::Assembly) -> ModelState {
        if self.lock().loaded.is_some() {
            return ModelState::Ready;
        }
        match assembly.default_stt_mode() {
            SttMode::RemoteFirst => self
                .check(&assembly.config().config.stt.default)
                .err()
                .unwrap_or(ModelState::OnDemand),
            _ => ModelState::OnDemand,
        }
    }

    /// 올라간 모델을 내린다. 올리는 중이면 끝난 뒤에 내린다.
    fn unload(&self) {
        let _loading = self
            .load_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if self.lock().loaded.take().is_some() {
            self.runtime.engine().unload();
            tracing::info!("stt model unloaded");
            (self.on_change)();
        }
    }

    /// `provider` 가 올라가 있으면 그것을, 아니면 올려서 돌려준다. 블로킹이다(수 초).
    fn ensure_loaded(&self, provider: &str) -> Result<Arc<TranscribeCppStt>, String> {
        let _loading = self
            .load_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.load_locked(provider)
    }

    /// [`Self::ensure_loaded`] 이되, 올리기 차례가 왔을 때 `cancel` 이 울렸으면 올리지 않는다. 진행 중인 올리기는 멈추지
    /// 못한다(엔진이 한 번에 하나를 올린다).
    fn ensure_loaded_unless(
        &self,
        provider: &str,
        cancel: &CancelToken,
    ) -> Result<Result<Arc<TranscribeCppStt>, String>, Cancelled> {
        let _loading = self
            .load_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if cancel.is_cancelled() {
            return Err(Cancelled);
        }
        Ok(self.load_locked(provider))
    }

    /// `load_lock` 을 쥔 채로 부른다. 지금 설정의 그 제공자로 올린 것이 있으면 그것을, 아니면 올린다([`load_into`]).
    fn load_locked(&self, provider: &str) -> Result<Arc<TranscribeCppStt>, String> {
        let result = load_into(&self.inner, &*self.on_change, self.key_of(provider), || {
            self.runtime.load_stt(provider)
        });
        match &result {
            Ok((stt, true)) => tracing::info!(provider, model = stt.model_id(), "stt loaded"),
            Ok((_, false)) => {}
            Err(error) => tracing::warn!(provider, %error, "stt not loaded"),
        }
        result.map(|(stt, _)| stt)
    }

    /// 지금 설정의 그 제공자로 올린 엔진. 같은 이름이라도 모델 설정이 바뀌었으면 `None` 이다 — 녹음(`local_slot`)이 낡은
    /// 엔진을 쓰지 않고 첫 전사 때 새로 올린다.
    fn loaded(&self, provider: &str) -> Option<Arc<TranscribeCppStt>> {
        self.lock().current(self.key_of(provider).as_ref())
    }

    /// 지금 설정에서 `provider` 를 올릴 [`LoadKey`]. 그 제공자가 없으면 `None`.
    fn key_of(&self, provider: &str) -> Option<LoadKey> {
        self.runtime
            .assembly()
            .config()
            .config
            .stt
            .providers
            .get(provider)
            .map(|config| LoadKey::of(provider, config))
    }

    pub fn status(&self) -> ModelState {
        self.lock().status.clone()
    }

    /// 파일을 읽거나 워커를 띄우지 않고 올릴 수 있는지만 본다(`runtime::stt::model_spec`).
    fn check(&self, provider: &str) -> Result<(), ModelState> {
        let assembly = self.runtime.assembly();
        let Some(config) = assembly.config().config.stt.providers.get(provider) else {
            let problem = ModelProblem::UnknownProvider {
                provider: provider.to_owned(),
            };
            return Err(ModelState::Failed {
                detail: problem.to_string(),
                problem,
            });
        };
        match talkloft_runtime::stt::model_spec(self.runtime.models(), provider, config) {
            Ok(_) => Ok(()),
            Err(talkloft_runtime::stt::SttError::NotDownloaded { model, .. }) => {
                Err(ModelState::Missing { model })
            }
            Err(error) => Err(ModelState::Failed {
                problem: ModelProblem::of_stt(&error),
                detail: error.to_string(),
            }),
        }
    }

    fn set_status(&self, status: ModelState) {
        self.lock().status = status;
        (self.on_change)();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, SttState> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl EngineStt {
    /// 이 기기 칸: 올라가 있으면 그것을, 아니면 올릴 수 있는지만 보고 첫 전사 때 올리는 [`LazyStt`]. 녹음 하나가 끝까지
    /// 쥔다 — 그동안은 쓰는 중이라 기본 모델로 되돌리지 않는다. 녹음의 칸이면 `hold`(받아쓰기 보유, D-69)도 함께 쥔다 —
    /// 그동안 플레이그라운드 STT 가 등록하지 못한다.
    fn local_slot(
        self: &Arc<Self>,
        provider: &str,
        hold: Option<DictationHold>,
    ) -> Result<Arc<dyn SttProvider>, ModelState> {
        let stt: Arc<dyn SttProvider> = match self.loaded(provider) {
            Some(stt) => stt,
            None => {
                self.check(provider)?;
                Arc::new(LazyStt {
                    name: provider.to_owned(),
                    owner: Arc::clone(self),
                    cell: OnceCell::new(),
                })
            }
        };
        Ok(Arc::new(Leased {
            inner: stt,
            _lease: self.idle.lease(),
            _hold: hold,
        }))
    }
}

impl EngineStt {
    /// 플레이그라운드 실행 하나를 시작한다. `engine`(STT 부터)이면 녹음이 이 기기 STT 를 쥐고 있을 때 `None` 이고, 등록한
    /// 뒤에 시작한 녹음이 그 토큰을 울린다(`PlaygroundSlot`).
    pub fn begin_playground(&self, engine: bool) -> Option<PlaygroundTurn> {
        self.playground.begin(engine)
    }

    pub fn finish_playground(&self, turn: &PlaygroundTurn) {
        self.playground.finish(turn);
    }

    /// 플레이그라운드의 이 기기 칸. 녹음과 같은 길(올라간 모델이 아니면 첫 전사 때 이 관리자가 바꿔 올린다)이라 받아쓰기가
    /// 아는 「올라간 모델」과 엔진이 어긋나지 않는다. 쓰는 동안 기본 모델로 되돌리지 않는다(임대).
    pub fn playground_local(
        self: &Arc<Self>,
        provider: &str,
    ) -> Result<Arc<dyn SttProvider>, String> {
        self.local_slot(provider, None)
            .map_err(|state| model_not_started(state).detail)
    }
}

impl SttSource for Arc<EngineStt> {
    /// `provider` 는 STT 경로 이름이다(D-55, `Assembly::stt_provider_name`). 지금 구성의 `Assembly::stt_slots` 로 칸을
    /// 푼다: 이 기기만이면 지금처럼(모델이 없으면 시작하지 않는다), 원격 먼저면 원격 + 이 기기(이 기기 모델을 쓸 수
    /// 없으면 원격만 — 녹음은 시작한다), 원격만이면 원격 하나다. 풀리지 않으면(제공자가 사라짐) 「없는 제공자」다.
    fn chain(&self, provider: &str) -> Result<Arc<SttChain>, NotStarted> {
        // 녹음이 시작된다: 도는 플레이그라운드 STT 를 멈추고, 이 기기 칸이 살아 있는 동안 새 실행이 등록하지 못하게
        // 보유를 잡는다(D-69, 받아쓰기가 이긴다). 이 기기 칸이 없으면(원격만) 보유는 이 함수 끝에서 놓인다 — 엔진을 쓰지
        // 않으니 부딪히지 않는다.
        let (hold, cancelled) = self.playground.dictation_started();
        if cancelled {
            tracing::info!("dictation started; playground stt cancelled");
        }
        let mut hold = Some(hold);
        let assembly = self.runtime.assembly();
        let unknown = |detail: String| {
            model_not_started(ModelState::Failed {
                problem: ModelProblem::UnknownProvider {
                    provider: provider.to_owned(),
                },
                detail,
            })
        };
        // 칸 풀기(경로 해석·원격 제공자 만들기)는 host 의 `SttSlots` 다(D-73). 이 기기 칸을 채우는 것만 여기서 한다.
        let SttSlots {
            mode,
            remote,
            local,
        } = assembly
            .stt_slots(provider)
            .map_err(|error| unknown(error.to_string()))?;
        let mut slots: Vec<Arc<dyn SttProvider>> = Vec::with_capacity(2);
        slots.extend(remote);
        if let Some(local) = local.as_deref() {
            match self.local_slot(local, hold.take()) {
                Ok(stt) => slots.push(stt),
                // 원격 먼저인데 이 기기 모델을 쓸 수 없다: 원격만으로 받아쓴다(D-55 「녹음 시작」).
                Err(state) if mode == SttMode::RemoteFirst => {
                    tracing::info!(
                        provider = local,
                        reason = model_not_started(state).detail,
                        "local stt unavailable; remote only"
                    );
                }
                Err(state) => return Err(model_not_started(state)),
            }
        }
        // 시간 제한은 여기서 두지 않는다 — 받아쓰기 흐름이 녹음을 시작할 때의 구성으로 칸마다 다시 감싸
        // `stt.providers.<id>.timeout_ms`(없으면 종류별 기본값)를 건다(`dictation` 의 `Assembly::stt_chain`, 결정 7).
        Ok(Arc::new(SttChain::new(
            slots
                .into_iter()
                .map(|stt| ChainEntry::new(stt, None))
                .collect(),
        )))
    }
}

/// 되돌리기 타이머가 할 일(D-55: 기본 방식이 원격을 쓰면 되돌리기는 내리기다).
#[derive(Debug, PartialEq, Eq)]
enum RevertAction {
    Keep,
    LoadDefault,
    Unload,
}

/// `loaded` 는 올라간 제공자 이름과, 그것이 지금 설정 그대로인가(모델 설정이 바뀌었으면 거짓 — 기본 제공자라도 다시
/// 올린다).
fn revert_action(mode: SttMode, default: &str, loaded: Option<(&str, bool)>) -> RevertAction {
    match (mode, loaded) {
        (_, None) => RevertAction::Keep,
        (SttMode::Local, Some((name, true))) if name == default => RevertAction::Keep,
        (SttMode::Local, Some(_)) => RevertAction::LoadDefault,
        (SttMode::RemoteFirst | SttMode::RemoteOnly, Some(_)) => RevertAction::Unload,
    }
}

/// 녹음 하나가 쓰는 STT. 버려지면(녹음과 그 처리가 끝나 체인을 놓으면) `stt.idle_unload_s` 기다리기가 시작된다.
struct Leased {
    inner: Arc<dyn SttProvider>,
    _lease: Lease,
    _hold: Option<DictationHold>,
}

#[async_trait]
impl SttProvider for Leased {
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
        self.inner.transcribe(req, cancel).await
    }
}

/// 울린 요청이라 올리지 않았다([`EngineStt::ensure_loaded_unless`]).
struct Cancelled;

/// 첫 전사 때 모델을 올리는 제공자. 올리는 시간은 첫 조각의 STT 시간 제한(`timeout_ms`, 결정 7) 안에 든다.
struct LazyStt {
    name: String,
    owner: Arc<EngineStt>,
    cell: OnceCell<Result<Arc<TranscribeCppStt>, String>>,
}

#[async_trait]
impl SttProvider for LazyStt {
    fn id(&self) -> &str {
        &self.name
    }

    fn capabilities(&self) -> SttCapabilities {
        match self.cell.get() {
            Some(Ok(stt)) => stt.capabilities(),
            // 올리기 전에는 모른다. 모르는 기능은 보내지 않는다(체인이 용어·문맥을 비운다).
            _ => SttCapabilities::default(),
        }
    }

    async fn transcribe(
        &self,
        req: SttRequest,
        cancel: CancelToken,
    ) -> Result<SttResult, ProviderError> {
        // 이미 울린 요청은 모델을 올리지 않는다 — 받아쓰기가 멈춘 플레이그라운드가 다른 모델을 올려 받아쓰기의 첫 조각을
        // 기다리게 하지 않게(D-69). 올리기 차례를 기다린 뒤에도 한 번 더 본다. 취소는 칸에 남기지 않는다(다음 요청은 올린다).
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let loaded = self
            .cell
            .get_or_try_init(|| async {
                let owner = Arc::clone(&self.owner);
                let name = self.name.clone();
                let cancel = cancel.clone();
                tokio::task::spawn_blocking(move || owner.ensure_loaded_unless(&name, &cancel))
                    .await
                    .unwrap_or_else(|_| Ok(Err("stt load task failed".to_owned())))
            })
            .await;
        let loaded = match loaded {
            Ok(loaded) => loaded,
            Err(Cancelled) => return Err(ProviderError::Cancelled),
        };
        match loaded {
            Ok(stt) => stt.transcribe(req, cancel).await,
            Err(detail) => Err(ProviderError::Unavailable {
                detail: detail.clone(),
            }),
        }
    }
}

// --- 포커스·붙여넣기 ----------------------------------------------------------------------------

/// Tauri 의 메인 스레드 실행(platform `MainThread`). macOS 약속 클립보드는 메인 런 루프에서 처리해야 한다.
pub struct TauriMainThread(pub AppHandle);

impl MainThread for TauriMainThread {
    fn run(&self, task: Box<dyn FnOnce() + Send + 'static>) -> Result<(), MainThreadError> {
        self.0
            .run_on_main_thread(task)
            .map_err(|e| MainThreadError(e.to_string()))
    }
}

pub struct PlatformOutput {
    inserter: TextInserter<SystemFocus, Paster>,
}

impl PlatformOutput {
    pub fn new(app: AppHandle) -> Self {
        Self {
            inserter: TextInserter::new(SystemFocus, Paster::new(Arc::new(TauriMainThread(app)))),
        }
    }

    /// 비밀이 든 글(동기화 연결 코드)을 기록 제외 표시와 함께 클립보드에 올리고, 나중에 지울 표시를 돌려준다. 받아쓰기와
    /// 같은 붙여넣기 거래 잠금을 지난다.
    pub fn copy_secret(&self, text: &str) -> Result<talkloft_platform::ClipboardMark, String> {
        self.inserter
            .backend()
            .copy_to_clipboard_marked(text, &talkloft_platform::paste::NoGuard)
            .map_err(|error| error.to_string())
    }

    /// `mark` 뒤로 클립보드에 아무것도 쓰이지 않았으면 비운다(더 새 복사는 건드리지 않는다).
    pub fn clear_secret(&self, mark: talkloft_platform::ClipboardMark) -> Result<bool, String> {
        self.inserter
            .backend()
            .clear_if_unchanged(mark)
            .map_err(|error| error.to_string())
    }
}

/// 붙여넣기 거래의 정산. 정산이 오지 않으면 platform 의 제한 시간 뒤 「영수증 없음」이다.
pub(crate) struct Receipt(pub(crate) PasteInFlight);

impl PendingReceipt for Receipt {
    fn wait(self: Box<Self>) -> ReceiptStatus {
        self.0
            .wait()
            .map(|s| s.receipt)
            .unwrap_or(ReceiptStatus::NotReceived)
    }
}

impl Output for PlatformOutput {
    fn focused_app(&self) -> Result<FocusedApp, FocusError> {
        SystemFocus.focused_app()
    }

    fn insert(
        &self,
        text: &str,
        started_in: &FocusedApp,
        options: &InsertOptions,
        cancel: CancelToken,
    ) -> Delivery {
        let cancelled = Arc::new(move || cancel.is_cancelled());
        match self.inserter.insert(text, started_in, options, cancelled) {
            Ok(InsertOutcome::Pasted(in_flight)) => Delivery::Pasted(Box::new(Receipt(in_flight))),
            Ok(InsertOutcome::ClipboardOnly(reason)) => Delivery::ClipboardOnly(reason),
            Ok(InsertOutcome::Cancelled) => Delivery::Cancelled,
            Err(error) => Delivery::Lost(error.to_string()),
        }
    }

    fn activate(&self, target: &FocusedApp) -> bool {
        talkloft_platform::activate(target)
            .map_err(|error| tracing::warn!(%error, "target app not activated"))
            .is_ok()
    }

    fn read_selection(&self) -> talkloft_platform::SelectionRead {
        talkloft_platform::read_selection()
    }

    fn copy_to_clipboard(&self, text: &str) -> Result<(), String> {
        self.inserter
            .backend()
            .copy_to_clipboard(text, &talkloft_platform::paste::NoGuard)
            .map_err(|error| error.to_string())
    }

    fn copy_selection(&self) -> Option<talkloft_core::Sensitive<String>> {
        match self.inserter.backend().copy_selection() {
            Ok(text) => text.map(talkloft_core::Sensitive::new),
            Err(error) => {
                tracing::warn!(%error, "selection not copied");
                None
            }
        }
    }
}

// --- 화면 -----------------------------------------------------------------------------------

/// 음량 이벤트는 이 간격보다 자주 보내지 않는다(초당 약 30번).
const LEVEL_INTERVAL: Duration = Duration::from_millis(33);

pub struct TauriUi {
    pub app: AppHandle,
    pub pill: Arc<Pill>,
    pub preview: Arc<PreviewPanel>,
    pub last_levels: Mutex<Option<Instant>>,
}

impl UiEvents for TauriUi {
    fn pill(&self, state: PillState) {
        self.pill.set(state);
    }

    fn pill_sequence(&self, states: Vec<PillState>) {
        self.pill.set_sequence(states);
    }

    fn levels(&self, levels: Vec<f32>) {
        let mut last = self
            .last_levels
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if last.is_some_and(|t| t.elapsed() < LEVEL_INTERVAL) {
            return;
        }
        *last = Some(Instant::now());
        drop(last);
        let _ = AudioLevels(levels).emit(&self.app);
    }

    fn finished(&self, finished: DictationFinished) {
        if let Err(error) = finished.emit(&self.app) {
            tracing::warn!(%error, "dictation-finished not delivered");
        }
    }

    fn open_editor(&self, id: UtteranceId, source: EditSource) {
        windows::open_main(&self.app, &route::edit(&id.to_string(), source));
    }

    fn transcript_changed(&self, changed: PillTranscriptChanged) {
        // 알약 창에만 보낸다. 텍스트는 싣지 않는다(알약이 `pill_transcript` 로 읽는다).
        if let Err(error) = changed.emit_to(&self.app, pill::LABEL) {
            tracing::warn!(%error, "pill transcript change not delivered");
        }
    }

    fn preview(&self, open: Option<UtteranceId>) {
        self.preview.set(open);
    }

    fn preview_off_screen(&self) -> bool {
        self.preview.off_screen()
    }

    fn preview_changed(&self, id: UtteranceId) {
        // 패널 창에만 보낸다. 내용은 싣지 않는다(패널이 `preview_view` 로 읽는다).
        let changed = PreviewPanelChanged {
            utterance_id: id.to_string(),
        };
        if let Err(error) = changed.emit_to(&self.app, crate::shell::preview_panel::LABEL) {
            tracing::warn!(%error, "preview change not delivered");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 화면은 까닭으로 문구를 고르고, audio·engine 의 오류 문장은 로그에만 간다(F15 「Rust 오류 문구」).
    #[test]
    fn start_errors_become_reasons_and_keep_the_detail_for_the_log() {
        let cases = [
            (AudioError::NoInputDevice, NotReadyReason::NoMicrophone),
            (
                AudioError::PermissionDenied("denied".into()),
                NotReadyReason::MicrophoneDenied,
            ),
            (
                AudioError::Device("stream config rejected".into()),
                NotReadyReason::MicrophoneFailed,
            ),
            (AudioError::MissingSileroModel, NotReadyReason::VadFailed),
        ];
        for (error, reason) in cases {
            let detail = error.to_string();
            assert_eq!(audio_not_started(error), NotStarted { reason, detail });
        }

        let missing = model_not_started(ModelState::Missing {
            model: "whisper-small".into(),
        });
        assert_eq!(
            missing.reason,
            NotReadyReason::ModelMissing {
                model: "whisper-small".into()
            }
        );
        let failed = model_not_started(ModelState::Failed {
            problem: ModelProblem::UnknownProvider {
                provider: "x".into(),
            },
            detail: "`stt.providers`에 `x`가 없습니다".into(),
        });
        assert_eq!(failed.reason, NotReadyReason::ModelFailed);
        assert_eq!(failed.detail, "`stt.providers`에 `x`가 없습니다");
        assert_eq!(
            model_not_started(ModelState::Downloading { percent: 40 }).reason,
            NotReadyReason::ModelDownloading
        );
        assert_eq!(
            model_not_started(ModelState::Loading).reason,
            NotReadyReason::ModelLoading
        );
    }

    // --- STT 경로 (D-55) ------------------------------------------------------------------------

    /// 올린 엔진을 모델 설정으로 기억한다: 같은 제공자에서 모델만 바꾸면 다음 올리기가 새 명세로 다시 올리고, 같은
    /// 명세면 올리지 않는다. 엔진은 가짜(`String` = 올린 모델)로 바꾼다.
    mod load_key {
        use super::super::{LoadKey, ModelState, SttState, load_into};
        use std::cell::{Cell, RefCell};
        use std::sync::Mutex;
        use talkloft_config::config_file::SttProviderConfig;

        fn local(model: &str) -> SttProviderConfig {
            SttProviderConfig {
                model: Some(model.to_owned()),
                ..SttProviderConfig::transcribe_cpp()
            }
        }

        /// `config` 로 `local` 을 올리라고 한다. 올렸으면 그 모델 이름을 `loads` 에 남긴다.
        fn load(
            state: &Mutex<SttState<String>>,
            loads: &RefCell<Vec<String>>,
            config: &SttProviderConfig,
        ) -> String {
            let model = config.model.clone().unwrap_or_default();
            let (stt, _) = load_into(state, &|| {}, Some(LoadKey::of("local", config)), || {
                loads.borrow_mut().push(model.clone());
                Ok(model.clone())
            })
            .expect("loads");
            (*stt).clone()
        }

        fn empty() -> Mutex<SttState<String>> {
            Mutex::new(SttState {
                loaded: None,
                status: ModelState::OnDemand,
            })
        }

        #[test]
        fn switching_the_model_of_the_same_provider_reloads_with_the_new_spec() {
            let state = empty();
            let loads = RefCell::new(Vec::new());
            assert_eq!(
                load(&state, &loads, &local("large-v3-turbo")),
                "large-v3-turbo"
            );
            assert_eq!(
                load(&state, &loads, &local("medium")),
                "medium",
                "새 모델로 전사"
            );
            assert_eq!(*loads.borrow(), ["large-v3-turbo", "medium"]);
            let current = state
                .lock()
                .unwrap()
                .current(Some(&LoadKey::of("local", &local("medium"))));
            assert_eq!(current.as_deref().map(String::as_str), Some("medium"));
            let stale = state
                .lock()
                .unwrap()
                .current(Some(&LoadKey::of("local", &local("large-v3-turbo"))));
            assert!(stale.is_none(), "옛 명세로는 올라간 것이 없다");
        }

        #[test]
        fn the_same_spec_does_not_reload() {
            let state = empty();
            let loads = RefCell::new(Vec::new());
            load(&state, &loads, &local("medium"));
            // 대소문자와 시간 제한은 올릴 모델을 바꾸지 않는다.
            let same = SttProviderConfig {
                timeout_ms: Some(1234),
                ..local("MEDIUM")
            };
            load(&state, &loads, &same);
            assert_eq!(*loads.borrow(), ["medium"]);
        }

        #[test]
        fn quant_device_and_model_path_are_part_of_the_spec() {
            let base = local("medium");
            let key = LoadKey::of("local", &base);
            for changed in [
                SttProviderConfig {
                    quant: Some("q5_0".into()),
                    ..base.clone()
                },
                SttProviderConfig {
                    device: Some(talkloft_config::config_file::SttDevice::Cpu),
                    ..base.clone()
                },
                SttProviderConfig {
                    model_path: Some("/models/x.bin".into()),
                    ..base.clone()
                },
            ] {
                assert_ne!(LoadKey::of("local", &changed), key);
            }
            assert_ne!(
                LoadKey::of("local-whisper", &base),
                key,
                "제공자가 다르면 다르다"
            );
        }

        #[test]
        fn a_failed_reload_drops_the_stale_engine() {
            let state = empty();
            let loads = RefCell::new(Vec::new());
            load(&state, &loads, &local("medium"));
            let calls = Cell::new(0);
            let result = load_into(
                &state,
                &|| {},
                Some(LoadKey::of("local", &local("small"))),
                || {
                    calls.set(calls.get() + 1);
                    Err(talkloft_runtime::stt::SttError::UnknownProvider(
                        "local".into(),
                    ))
                },
            );
            assert!(result.is_err());
            assert_eq!(calls.get(), 1);
            let state = state.lock().unwrap();
            assert!(
                state.loaded.is_none(),
                "옛 모델을 새 설정의 것으로 쓰지 않는다"
            );
            assert!(matches!(state.status, ModelState::Failed { .. }));
        }
    }

    mod stt_route {
        use std::ffi::OsString;
        use std::path::Path;

        use serde_json::{Value, json};
        use talkloft_config::settings::Change;
        use talkloft_config::{KeyPath, Platform};
        use talkloft_engine::supervisor::SupervisorOptions;
        use talkloft_runtime::secrets::MemorySecretStore;
        use talkloft_runtime::settings::Edit;
        use talkloft_runtime::{Paths, RuntimeOptions, Secrets, SettingsSource};

        use super::super::*;

        fn start(root: &Path) -> Arc<Runtime> {
            let options = RuntimeOptions {
                paths: Paths::new(root.join("data")),
                platform: Platform::MacOs,
                secrets: Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>),
                resource_dir: None,
                engine: SupervisorOptions::default(),
                settings: SettingsSource::Database,
            };
            Arc::new(Runtime::start(options).unwrap().0)
        }

        fn set(runtime: &Runtime, path: &str, value: Value) {
            runtime
                .write_settings(Edit::Import(Change::SetKey {
                    path: KeyPath::parse(path),
                    value,
                }))
                .unwrap();
        }

        /// 원격 제공자 `remote`(닫힌 루프백 주소, 부르지 않는다)를 더하고 `stt.remote` 로 둔다. `model_file` 이면
        /// `stt.default`(`local`)를 그 파일로 바꿔 「이 기기 모델을 쓸 수 있다」로 만든다(올리지는 않는다).
        fn configure(runtime: &Runtime, root: &Path, mode: &str, model_file: bool) {
            set(
                runtime,
                "stt.providers.remote",
                json!({ "type": "openai_compatible", "base_url": "http://127.0.0.1:9/v1", "model": "m" }),
            );
            set(runtime, "stt.remote", json!("remote"));
            if model_file {
                let file = root.join("local.gguf");
                std::fs::write(&file, b"not a model").unwrap();
                set(
                    runtime,
                    "stt.providers.local",
                    json!({ "type": "transcribe_cpp", "model_path": file.to_str().unwrap() }),
                );
            }
            set(runtime, "stt.mode", json!(mode));
        }

        fn engine_stt(runtime: &Arc<Runtime>) -> Arc<EngineStt> {
            EngineStt::new(
                Arc::clone(runtime),
                tokio::runtime::Handle::current(),
                || {},
            )
        }

        fn slots(chain: &SttChain) -> Vec<String> {
            chain
                .entries()
                .iter()
                .map(|e| e.provider.id().to_owned())
                .collect()
        }

        /// `load_default` 는 스레드에서 돈다. 상태가 처음 값(`Loading`)에서 바뀔 때까지 기다린다.
        fn settled(stt: &EngineStt) -> ModelState {
            for _ in 0..200 {
                let status = stt.status();
                if status != ModelState::Loading {
                    return status;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            stt.status()
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn local_route_is_as_before_and_needs_the_model() {
            let dir = tempfile::tempdir().unwrap();
            let runtime = start(dir.path());
            let stt = engine_stt(&runtime);
            let name = runtime.assembly().stt_provider_name(None).to_owned();
            assert_eq!(name, "local");
            let error = stt.chain(&name).err().expect("모델을 받지 않았다");
            assert!(
                matches!(error.reason, NotReadyReason::ModelMissing { .. }),
                "{error:?}"
            );
        }

        /// 원격 먼저인데 이 기기 모델이 없으면 원격 한 칸으로 녹음을 시작한다(`NotStarted` 가 아니다).
        #[tokio::test(flavor = "multi_thread")]
        async fn remote_first_without_the_model_is_remote_only() {
            let dir = tempfile::tempdir().unwrap();
            let runtime = start(dir.path());
            configure(&runtime, dir.path(), "remote_first", false);
            let stt = engine_stt(&runtime);
            let name = runtime.assembly().stt_provider_name(None).to_owned();
            assert_eq!(name, "remote>local");
            let chain = stt.chain(&name).expect("녹음을 시작한다");
            assert_eq!(slots(&chain), ["remote"]);
        }

        /// 원격 먼저이고 이 기기 모델을 쓸 수 있으면 두 칸이고, 이 기기 칸은 부르기 전에 올리지 않는다.
        #[tokio::test(flavor = "multi_thread")]
        async fn remote_first_with_the_model_has_a_lazy_local_slot() {
            let dir = tempfile::tempdir().unwrap();
            let runtime = start(dir.path());
            configure(&runtime, dir.path(), "remote_first", true);
            let stt = engine_stt(&runtime);
            let chain = stt.chain("remote>local").unwrap();
            assert_eq!(slots(&chain), ["remote", "local"]);
            assert!(stt.lock().loaded.is_none(), "부르기 전에는 올리지 않는다");
            assert!(runtime.engine().loaded().is_none());
            // 올리기 전에는 능력을 모른다(체인이 용어·문맥을 비운다). 원격 칸은 문맥을 받는다.
            assert!(!chain.entries()[1].provider.capabilities().context_prompt);
            assert!(chain.entries()[0].provider.capabilities().context_prompt);
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn remote_only_is_one_remote_slot_even_without_the_model() {
            let dir = tempfile::tempdir().unwrap();
            let runtime = start(dir.path());
            configure(&runtime, dir.path(), "remote_only", false);
            let stt = engine_stt(&runtime);
            let chain = stt.chain("remote").unwrap();
            assert_eq!(slots(&chain), ["remote"]);
        }

        /// 기본이 이기기만이고 한 프로필만 원격 먼저면, 그 프로필 녹음은 두 칸이고 칸을 만드는 것이 모델을 내리거나
        /// 바꾸지 않는다. 기본이 원격이고 한 프로필만 이 기기면 그 프로필 녹음은 첫 전사에서 올리는 칸이다.
        #[tokio::test(flavor = "multi_thread")]
        async fn profile_routes_differ_from_the_default() {
            let dir = tempfile::tempdir().unwrap();
            let runtime = start(dir.path());
            configure(&runtime, dir.path(), "remote_first", true);
            set(&runtime, "stt.mode", json!("local"));
            runtime
                .write_settings(Edit::Import(Change::SetProfileKey {
                    id: "messenger".into(),
                    path: KeyPath::parse("stt.mode"),
                    value: json!("remote_first"),
                }))
                .unwrap();
            let assembly = runtime.assembly();
            let messenger = assembly.config().profiles.get("messenger").unwrap();
            let name = assembly.stt_provider_name(Some(messenger)).to_owned();
            assert_eq!(name, "remote>local");
            assert_eq!(assembly.stt_provider_name(None), "local");
            let stt = engine_stt(&runtime);
            assert_eq!(slots(&stt.chain(&name).unwrap()), ["remote", "local"]);
            assert_eq!(slots(&stt.chain("local").unwrap()), ["local"]);
            assert!(stt.lock().loaded.is_none());

            set(&runtime, "stt.mode", json!("remote_only"));
            runtime
                .write_settings(Edit::Import(Change::SetProfileKey {
                    id: "messenger".into(),
                    path: KeyPath::parse("stt.mode"),
                    value: json!("local"),
                }))
                .unwrap();
            let assembly = runtime.assembly();
            let messenger = assembly.config().profiles.get("messenger").unwrap();
            let name = assembly.stt_provider_name(Some(messenger)).to_owned();
            assert_eq!(name, "local");
            let chain = stt.chain(&name).unwrap();
            assert_eq!(slots(&chain), ["local"]);
            assert!(stt.lock().loaded.is_none(), "첫 전사 때 올린다");
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn an_unresolvable_route_does_not_start() {
            let dir = tempfile::tempdir().unwrap();
            let runtime = start(dir.path());
            let stt = engine_stt(&runtime);
            let error = stt.chain("gone>local").err().unwrap();
            assert_eq!(error.reason, NotReadyReason::ModelFailed);
        }

        /// 기본 방식이 원격을 쓰면 시작 때 아무것도 올리지 않는다. 이 기기만이면 지금처럼 올린다(가짜 파일이라 실패).
        #[tokio::test(flavor = "multi_thread")]
        async fn load_default_loads_nothing_when_the_default_uses_remote() {
            for (mode, model_file, expected) in [
                ("remote_first", true, Some(ModelState::OnDemand)),
                ("remote_only", true, Some(ModelState::OnDemand)),
                ("remote_only", false, Some(ModelState::OnDemand)),
                ("remote_first", false, None), // 받지 않은 기본 모델은 할 일이다
            ] {
                let dir = tempfile::tempdir().unwrap();
                let runtime = start(dir.path());
                configure(&runtime, dir.path(), mode, model_file);
                let stt = engine_stt(&runtime);
                stt.load_default();
                let status = settled(&stt);
                match expected {
                    Some(state) => assert_eq!(status, state, "{mode} {model_file}"),
                    None => assert!(
                        matches!(status, ModelState::Missing { .. }),
                        "{mode}: {status:?}"
                    ),
                }
                assert!(runtime.engine().loaded().is_none());
            }

            // 대조: 이 기기만이면 올리려 한다(가짜 파일이라 실패로 끝난다).
            let dir = tempfile::tempdir().unwrap();
            let runtime = start(dir.path());
            configure(&runtime, dir.path(), "local", true);
            let stt = engine_stt(&runtime);
            stt.load_default();
            let status = settled(&stt);
            assert!(matches!(status, ModelState::Failed { .. }), "{status:?}");
        }

        /// 녹음 시작(`chain`)이 도는 플레이그라운드 STT 의 토큰을 울린다(F2, 「등록이 먼저」 순서).
        #[tokio::test(flavor = "multi_thread")]
        async fn starting_dictation_cancels_the_playground_run() {
            let dir = tempfile::tempdir().unwrap();
            let runtime = start(dir.path());
            configure(&runtime, dir.path(), "local", true);
            let stt = engine_stt(&runtime);
            let turn = stt.begin_playground(true).expect("받아쓰기 없음");
            let _chain = stt.chain("local").unwrap();
            assert!(turn.token().is_cancelled());
        }

        /// 녹음이 이 기기 칸을 쥔 동안에는 플레이그라운드 STT 가 등록하지 못한다(F1, 「녹음 시작이 먼저」 순서 — 확인 뒤
        /// 등록 전이나 `chain` 이 보유를 잡은 뒤에 끼어든 실행). 엔진을 쓰지 않는 실행과 원격만인 녹음은 부딪히지 않는다.
        #[tokio::test(flavor = "multi_thread")]
        async fn a_dictation_holding_the_local_slot_refuses_playground_stt() {
            let dir = tempfile::tempdir().unwrap();
            let runtime = start(dir.path());
            configure(&runtime, dir.path(), "local", true);
            let stt = engine_stt(&runtime);
            let chain = stt.chain("local").unwrap();
            assert!(stt.begin_playground(true).is_none());
            assert!(stt.begin_playground(false).is_some(), "텍스트 실행은 돈다");
            drop(chain);
            let turn = stt.begin_playground(true).expect("녹음이 끝나면 돈다");
            stt.finish_playground(&turn);

            let remote = stt.chain("remote").unwrap();
            assert!(
                stt.begin_playground(true).is_some(),
                "원격만은 엔진을 쥐지 않는다"
            );
            drop(remote);
        }

        /// 이미 울린 요청은 이 기기 모델을 올리지 않는다(F3 ①). 울리지 않은 요청은 올리려 한다(가짜 파일이라 실패).
        #[tokio::test(flavor = "multi_thread")]
        async fn a_cancelled_request_does_not_load_the_model() {
            let dir = tempfile::tempdir().unwrap();
            let runtime = start(dir.path());
            configure(&runtime, dir.path(), "local", true);
            let stt = engine_stt(&runtime);
            let slot = stt.playground_local("local").unwrap();
            let req = || SttRequest {
                pcm: Arc::from(vec![0.0f32; 160]),
                language: None,
                vocabulary: Vec::new(),
                context_terms: 0,
                context_prompt: None,
            };
            let cancel = CancelToken::new();
            cancel.cancel();
            let error = slot.transcribe(req(), cancel).await.err().unwrap();
            assert!(matches!(error, ProviderError::Cancelled), "{error:?}");
            assert_eq!(
                stt.status(),
                ModelState::Loading,
                "올리기를 시작하지 않았다"
            );

            let error = slot
                .transcribe(req(), CancelToken::new())
                .await
                .err()
                .unwrap();
            assert!(
                matches!(error, ProviderError::Unavailable { .. }),
                "{error:?}"
            );
            assert!(matches!(stt.status(), ModelState::Failed { .. }));
        }

        #[test]
        fn revert_is_unload_when_the_default_uses_remote() {
            use super::super::{RevertAction, revert_action};
            assert_eq!(
                revert_action(SttMode::Local, "local", None),
                RevertAction::Keep
            );
            assert_eq!(
                revert_action(SttMode::Local, "local", Some(("local", true))),
                RevertAction::Keep
            );
            assert_eq!(
                revert_action(SttMode::Local, "local", Some(("local-whisper", true))),
                RevertAction::LoadDefault
            );
            // 기본 제공자라도 모델 설정이 바뀌었으면 되돌릴 때 다시 올린다.
            assert_eq!(
                revert_action(SttMode::Local, "local", Some(("local", false))),
                RevertAction::LoadDefault
            );
            for mode in [SttMode::RemoteFirst, SttMode::RemoteOnly] {
                assert_eq!(revert_action(mode, "local", None), RevertAction::Keep);
                assert_eq!(
                    revert_action(mode, "local", Some(("local", true))),
                    RevertAction::Unload
                );
                assert_eq!(
                    revert_action(mode, "local", Some(("local-whisper", true))),
                    RevertAction::Unload
                );
            }
        }
    }
}
