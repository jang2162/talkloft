//! [`crate::dictation::Ports`] 의 실제 구현: runtime(마이크·STT), platform(포커스·붙여넣기·단축키), Tauri(화면).

use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use talkloft_audio::{AudioError, ChunkSegmenter, LevelCallback, RecordingSource, ReplaySource};
use talkloft_config::config_file::VadConfig;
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
use talkloft_runtime::Runtime;
use talkloft_store::UtteranceId;
use tauri::AppHandle;
use tauri_specta::Event;
use tokio::sync::OnceCell;

use crate::dictation::{
    Delivery, NotStarted, Output, PendingReceipt, Recorder, Recording, SttSource, UiEvents,
};
use crate::events::{
    AudioLevels, DictationFinished, EditSource, NotReadyReason, PillState, PillTranscriptChanged,
    route,
};
use crate::model_setup::ModelProblem;
use crate::readiness::ModelState;
use crate::shell::idle::{IdleRevert, Lease};
use crate::shell::pill::{self, Pill};
use crate::shell::preview_panel::PreviewPanel;
use crate::shell::windows;

// --- 마이크 -----------------------------------------------------------------------------------

/// 녹음마다 마이크 스트림을 열고 녹음이 끝나면 닫는다(Handy 기본값과 같다). 계속 열어 두면 첫 소리 지연은 줄지만
/// macOS 메뉴 막대의 마이크 표시가 늘 켜진다.
pub struct SystemRecorder {
    pub runtime: Arc<Runtime>,
}

impl Recorder for SystemRecorder {
    fn start(&self, levels: LevelCallback) -> Result<Arc<dyn Recording>, NotStarted> {
        let capture = self
            .runtime
            .open_capture(Some(levels))
            .map_err(audio_not_started)?;
        // `RecordingSource` 가 녹음 끝까지 스트림을 쥐고, 멈추면 놓는다. 여기서 쥔 것은 바로 버린다.
        let (source, _first_audio) = RecordingSource::start(&capture).map_err(audio_not_started)?;
        Ok(Arc::new(source))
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
        ModelState::Loading | ModelState::Ready => {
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
/// 다른 모델을 쓴 녹음이 모두 끝나고 `stt.idle_unload_s` 동안 다시 쓰지 않으면 기본 모델로 되돌린다([`IdleRevert`]).
/// 그래야 다음 기본 프로필 녹음의 첫 조각이 모델 올리기를 기다리지 않는다.
pub struct EngineStt {
    runtime: Arc<Runtime>,
    inner: Mutex<SttState>,
    load_lock: Mutex<()>,
    on_change: Box<dyn Fn() + Send + Sync>,
    idle: IdleRevert,
}

struct SttState {
    loaded: Option<(String, Arc<TranscribeCppStt>)>,
    status: ModelState,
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
            }
        })
    }

    /// 다른 모델이 올라가 있으면 지금 설정의 `stt.default` 로 바꿔 올린다(스레드에서). 올린 것이 없거나(올리기 실패)
    /// 이미 기본 모델이면 아무것도 하지 않는다.
    fn revert_to_default(self: &Arc<Self>) {
        let default = self.runtime.assembly().config().config.stt.default.clone();
        let loaded = self.lock().loaded.as_ref().map(|(name, _)| name.clone());
        if let Some(loaded) = loaded.filter(|name| *name != default) {
            tracing::info!(
                from = loaded,
                to = default,
                "stt idle; reverting to the default model"
            );
            self.load_default();
        }
    }

    /// 지금 설정의 `stt.default` 를 스레드에서 올린다. 모델이 없으면 [`ModelState::Missing`] 로 남는다.
    pub fn load_default(self: &Arc<Self>) {
        let this = Arc::clone(self);
        std::thread::Builder::new()
            .name("talkloft-stt-load".into())
            .spawn(move || {
                let name = this.runtime.assembly().config().config.stt.default.clone();
                if let Err(missing) = this.check(&name) {
                    this.set_status(missing);
                    return;
                }
                let _ = this.ensure_loaded(&name);
            })
            .map(drop)
            .unwrap_or_else(|error| tracing::warn!(%error, "stt loader thread not started"));
    }

    /// `provider` 가 올라가 있으면 그것을, 아니면 올려서 돌려준다. 블로킹이다(수 초).
    fn ensure_loaded(&self, provider: &str) -> Result<Arc<TranscribeCppStt>, String> {
        let _loading = self
            .load_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(stt) = self.loaded(provider) {
            return Ok(stt);
        }
        self.set_status(ModelState::Loading);
        match self.runtime.load_stt(provider) {
            Ok(stt) => {
                tracing::info!(provider, model = stt.model_id(), "stt loaded");
                let stt = Arc::new(stt);
                let mut inner = self.lock();
                inner.loaded = Some((provider.to_owned(), Arc::clone(&stt)));
                inner.status = ModelState::Ready;
                drop(inner);
                (self.on_change)();
                Ok(stt)
            }
            Err(error) => {
                tracing::warn!(provider, %error, "stt not loaded");
                let detail = error.to_string();
                self.set_status(ModelState::Failed {
                    problem: ModelProblem::of_stt(&error),
                    detail: detail.clone(),
                });
                Err(detail)
            }
        }
    }

    fn loaded(&self, provider: &str) -> Option<Arc<TranscribeCppStt>> {
        self.lock()
            .loaded
            .as_ref()
            .filter(|(name, _)| name == provider)
            .map(|(_, stt)| Arc::clone(stt))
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

impl SttSource for Arc<EngineStt> {
    fn chain(&self, provider: &str) -> Result<Arc<SttChain>, NotStarted> {
        let stt: Arc<dyn SttProvider> = match self.loaded(provider) {
            Some(stt) => stt,
            None => {
                self.check(provider).map_err(model_not_started)?;
                Arc::new(LazyStt {
                    name: provider.to_owned(),
                    owner: Arc::clone(self),
                    cell: OnceCell::new(),
                })
            }
        };
        // 체인은 녹음 하나가 끝까지 쥔다. 그동안은 쓰는 중이라 기본 모델로 되돌리지 않는다.
        let stt = Arc::new(Leased {
            inner: stt,
            _lease: self.idle.lease(),
        });
        // STT 제공자는 하나뿐이라 체인 길이 1이다. 시간 제한은 여기서 두지 않는다 — 받아쓰기 흐름이 녹음을 시작할 때의
        // 구성으로 칸마다 다시 감싸 `stt.providers.<id>.timeout_ms` 를 건다(`dictation` 의 `Assembly::stt_chain`, 결정 7).
        Ok(Arc::new(SttChain::new(vec![ChainEntry::new(stt, None)])))
    }
}

/// 녹음 하나가 쓰는 STT. 버려지면(녹음과 그 처리가 끝나 체인을 놓으면) `stt.idle_unload_s` 기다리기가 시작된다.
struct Leased {
    inner: Arc<dyn SttProvider>,
    _lease: Lease,
}

#[async_trait]
impl SttProvider for Leased {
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
        self.inner.transcribe(req, cancel).await
    }
}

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
        let loaded = self
            .cell
            .get_or_init(|| async {
                let owner = Arc::clone(&self.owner);
                let name = self.name.clone();
                tokio::task::spawn_blocking(move || owner.ensure_loaded(&name))
                    .await
                    .unwrap_or_else(|_| Err("stt load task failed".to_owned()))
            })
            .await;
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
            detail: "`stt.providers` 에 `x` 가 없다".into(),
        });
        assert_eq!(failed.reason, NotReadyReason::ModelFailed);
        assert_eq!(failed.detail, "`stt.providers` 에 `x` 가 없다");
        assert_eq!(
            model_not_started(ModelState::Downloading { percent: 40 }).reason,
            NotReadyReason::ModelDownloading
        );
        assert_eq!(
            model_not_started(ModelState::Loading).reason,
            NotReadyReason::ModelLoading
        );
    }
}
