//! Tauri 쪽 조립: runtime 을 띄우고 받아쓰기 흐름에 실제 포트를 꽂고, 트레이·알약·설정 감시·준비 상태를 돌린다.
//! 설정 DB를 읽지 못하면 받아쓰기를 시작하지 않고 트레이와 설정 창으로 선택지만 보인다(`settings_db`).

pub mod anchor;
pub mod hotkeys;
pub mod idle;
pub mod key_capture;
#[cfg(target_os = "macos")]
pub mod nonactivating;
pub mod pill;
pub mod playground_mic;
pub mod playground_slot;
pub mod ports;
pub mod preview;
pub mod preview_panel;
pub mod secure_input;
pub mod tray;
pub mod watch;
pub mod windows;

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use talkloft_config::Platform;
use talkloft_config::config_file::VadBackend;
use talkloft_platform::{PermissionState, check_permissions};
use talkloft_runtime::logging::{self, ContentLog, LogKind, LogOptions, Logging};
use talkloft_runtime::settings::Edit;
use talkloft_runtime::{
    Assembly, Paths, ReloadOutcome, Runtime, RuntimeError, RuntimeOptions, SettingsWriteError,
    SettingsWritten,
};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::commands::CommandError;
use crate::content_debug::{self, ContentDebugStatus};
use crate::diagnostics::{self, AppFacts};
use crate::dictation::{ConfiguredLlm, Context, Dictation, Ports};
use crate::events::{ConfigReloaded, ReadinessChanged, ReloadSource, route};
use crate::media::RecordingMedia;
use crate::model_setup::{self, DownloadJob, ModelDownload, ModelProblem};
use crate::onboarding::OnboardingStore;
use crate::readiness::{self, ModelState, Readiness, ReadinessInput};
use crate::settings_db::Recovery;
use hotkeys::Hotkeys;
use pill::Pill;
use ports::{EngineStt, PlatformOutput, SystemRecorder, TauriUi};
use preview::LevelPreview;
use preview_panel::PreviewPanel;
use secure_input::SecureInput;
use tray::Tray;

/// 권한·단축키를 다시 확인하는 간격(onboarding.md 「권한 (macOS)」: 1초마다).
const TICK: Duration = Duration::from_secs(1);
/// 최근 오디오 보관의 정리 간격. `hours` 는 시간 단위라 1분이면 넉넉하다(보관 폴더는 많아야 `count` 개다).
const RECENT_AUDIO_PRUNE: Duration = Duration::from_secs(60);

/// Tauri 관리 상태. 시작에 실패해도 창은 떠서 이유를 보인다(`startup_error`). 설정 DB를 읽지 못했으면 받아쓰기 없이
/// `recovery` 로 선택지를 보인다.
#[derive(Default)]
pub struct Shell {
    pub services: OnceLock<Arc<Services>>,
    pub startup_error: Mutex<Option<String>>,
    pub recovery: OnceLock<Recovery>,
    /// 받아쓰기 없이 뜬 앱의 트레이(할 일 「설정을 읽지 못함」). 정상으로 떴으면 트레이는 `Services` 가 쥔다.
    recovery_tray: Mutex<Option<Tray>>,
    /// 버리면 남은 로그를 쓰고 닫는다. 앱이 끝날 때까지 쥔다.
    pub logging: Mutex<Option<Logging>>,
}

impl Shell {
    pub fn services(&self) -> Result<&Arc<Services>, CommandError> {
        self.services.get().ok_or_else(|| {
            if lock(&self.startup_error).is_some() {
                CommandError::StartFailed
            } else {
                CommandError::Starting
            }
        })
    }
}

pub struct Services {
    pub app: AppHandle,
    pub runtime: Arc<Runtime>,
    pub platform: Platform,
    pub dictation: Arc<Dictation>,
    pub hotkeys: Arc<Hotkeys>,
    pub secure_input: Arc<SecureInput>,
    pub stt: Arc<EngineStt>,
    pub pill: Arc<Pill>,
    pub preview_panel: Arc<PreviewPanel>,
    pub onboarding: OnboardingStore,
    pub key_capture: key_capture::KeyCapture,
    /// 음량 확인(첫 실행 안내 3단계, 기본 설정 「입력」 탭). 받아쓰기 녹음이 시작되면 닫는다(`SystemRecorder`).
    pub preview: Arc<Mutex<Option<LevelPreview>>>,
    /// 플레이그라운드 녹음(D-69). 받아쓰기 녹음이 시작되면 버린다(`SystemRecorder`).
    pub playground_mic: Arc<playground_mic::PlaygroundMic>,
    /// 녹음 중 미디어 처리(D-89). 앱이 끝날 때 되돌리기를 마친다(`lib.rs` 의 `RunEvent::Exit`).
    pub media: Arc<RecordingMedia>,
    pub download: Mutex<Option<DownloadJob>>,
    download_percent: Mutex<Option<u8>>,
    /// 모델 카드 「받기」가 받기를 마친 뒤 쓸 모델(D-86). 받기가 끝나면 `settings_screen::commands::after_download` 가 꺼낸다.
    pub download_pick: Mutex<Option<crate::settings_screen::DownloadPick>>,
    /// 기기 사양은 실행 중에 바뀌지 않아 한 번만 잰다.
    pub meets_spec: Option<bool>,
    /// 내용 디버그 로그. 로그를 걸지 못했으면 `None`. 끝 시각은 설정이 바뀔 때(쓰기 경로·다른 프로세스가 쓴 변경 감시)
    /// `after_settings_change` 가 `Logging::apply_config` 로 바꾼다.
    content: Option<ContentLog>,
    last_content_debug: Mutex<Option<ContentDebugStatus>>,
    tray: OnceLock<Tray>,
    last_readiness: Mutex<Option<Readiness>>,
    last_accessibility: Mutex<Option<PermissionState>>,
    /// 동기화를 언제 돌릴지(D-71 「언제 도는가」). 1초마다 동기화 루프가 본다.
    sync_schedule: Mutex<talkloft_runtime::sync_schedule::SyncSchedule>,
    /// 홈·트레이에 할 일로 보일 동기화 오류(`SyncProblem::kind`). 오류가 이어질 때만 있다.
    pub(crate) sync_trouble: Mutex<Option<String>>,
    /// 연결한 뒤 연결 흐름 ④(첫 동기화 고르기)를 기다린다. 그동안 타이머는 돌지 않는다 — 사람이 「서버 값으로 바꾸기」를
    /// 고르기 전에 합치기가 먼저 돌지 않게. 앱을 다시 켜면 풀리고 기본(합치기)으로 돈다.
    pub(crate) sync_first_pending: std::sync::atomic::AtomicBool,
    /// 받아쓰기가 쓰는 입력 백엔드(`Ports::output` 과 같은 것). 비밀을 복사하고 나중에 지울 때 쓴다.
    pub(crate) output: Arc<PlatformOutput>,
    /// 설정 바꾸기의 후처리(단축키 등록·STT 올리기)까지 하나씩 한다. runtime 잠금은 구성을 바꿔 넣는 데까지라,
    /// 설정 감시와 쓰기 경로가 겹치면 앞 것이 나중에 옛 단축키를 등록할 수 있다.
    reload_lock: Mutex<()>,
    /// 자동 업데이트(distribution.md 「자동 업데이트」). 받아 둔 새 판은 앱이 끝날 때 설치한다(`lib.rs` 의 `RunEvent::Exit`).
    pub updater: Arc<crate::updater::UpdaterCore>,
}

/// 시작하지 못한 이유.
enum StartError {
    /// 설정 DB를 읽지 못했다. 받아쓰기 없이 선택지를 보인다.
    Settings(Recovery),
    Other(String),
}

impl<E: std::fmt::Display> From<E> for StartError {
    fn from(error: E) -> Self {
        Self::Other(error.to_string())
    }
}

/// `setup` 에서 부른다. 설정 DB를 읽지 못하면 단축키를 등록하지 않고 트레이에 할 일 「설정을 읽지 못함」을 세고 설정
/// 창을 연다(이 앱의 알림 관례). 다른 이유로 실패하면 이유를 `Shell::startup_error` 에 남기고 설정 창을 연다.
pub fn start(app: &AppHandle) {
    let shell = app.state::<Shell>();
    // 설정을 읽기 전(읽지 못한 화면 포함)에는 시스템 언어다. 읽으면 `build` 가 설정 값으로 다시 정한다.
    crate::ui_language::replace(crate::ui_language::resolve(
        talkloft_config::config_file::UiLanguage::System,
        &crate::ui_language::preferred_languages(),
    ));
    let built = build(app, &shell);
    // 로그는 `build` 가 연다.
    windows::log_activation_policy();
    match built {
        Ok(services) => {
            let _ = shell.services.set(Arc::clone(&services));
            services.after_start();
        }
        Err(StartError::Settings(recovery)) => {
            tracing::warn!(
                kind = recovery.unreadable.kind,
                "settings database unreadable; dictation not started"
            );
            let label = recovery.unreadable.label.clone();
            let _ = shell.recovery.set(recovery);
            match Tray::create(app, || route::HOME.to_owned()) {
                Ok(tray) => {
                    tray.update(&readiness::settings_unreadable(&label));
                    *lock(&shell.recovery_tray) = Some(tray);
                }
                Err(error) => tracing::warn!(%error, "tray not created"),
            }
            windows::open_main(app, route::HOME);
        }
        Err(StartError::Other(error)) => {
            tracing::error!(%error, "app did not start");
            *lock(&shell.startup_error) = Some(error);
            windows::open_main(app, route::HOME);
        }
    }
}

fn build(app: &AppHandle, shell: &Shell) -> Result<Arc<Services>, StartError> {
    let paths = Paths::resolve()?;
    std::fs::create_dir_all(&paths.data_dir).map_err(|e| {
        StartError::Other(format!(
            "{}: 데이터 폴더를 만들지 못했습니다: {e}",
            paths.data_dir.display()
        ))
    })?;
    let logging = init_logging(&paths);
    let content = logging.as_ref().map(Logging::content);
    *lock(&shell.logging) = logging;

    let mut options = RuntimeOptions::system()?;
    options.paths = paths.clone();
    options.resource_dir = app.path().resource_dir().ok();
    let platform = options.platform;
    let (runtime, report) = match Runtime::start(options) {
        Ok(started) => started,
        Err(RuntimeError::Settings(unreadable)) => {
            return Err(StartError::Settings(Recovery::new(
                paths,
                platform,
                &unreadable,
            )));
        }
        Err(error) => return Err(error.into()),
    };
    tracing::info!(
        settings_created = report.settings_created,
        warnings = report.warnings.len(),
        key_problems = report.key_problems.len(),
        "runtime started"
    );
    let runtime = Arc::new(runtime);
    let platform = Platform::current();
    crate::ui_language::replace(crate::ui_language::resolve(
        runtime.ui().language,
        &crate::ui_language::preferred_languages(),
    ));

    // 알약이 정한 자리를 패널이 이어 쓴다.
    let anchors = Arc::default();
    let pill = Pill::create(app, Arc::clone(&anchors))?;
    let preview_panel = PreviewPanel::create(app, anchors)?;
    let (commands, receiver) = std::sync::mpsc::channel();
    let secure_input = SecureInput::new(app);
    let hotkeys = Hotkeys::new(platform, commands, Arc::clone(&secure_input));
    let timers = tauri::async_runtime::handle().inner().clone();
    let stt = EngineStt::new(Arc::clone(&runtime), timers, {
        let app = app.clone();
        move || refresh(&app)
    });
    let ui = Arc::new(TauriUi {
        app: app.clone(),
        pill: Arc::clone(&pill),
        preview: Arc::clone(&preview_panel),
        last_levels: Mutex::new(None),
    });
    let level_preview = Arc::new(Mutex::new(None));
    let playground_mic = playground_mic::PlaygroundMic::new(playground_mic::LIMIT, {
        let app = app.clone();
        move |id, end| crate::events::PlaygroundRecordingEnded::of(id, end).send(&app)
    });
    let media = RecordingMedia::start(
        Box::new(talkloft_platform::media::SystemMedia),
        runtime.paths().data_dir.join(crate::media::MARK_FILE),
    );
    // 받아쓰기와 같은 붙여넣기 백엔드(거래 잠금)를 동기화 연결 코드 복사도 쓴다.
    let output = Arc::new(PlatformOutput::new(app.clone()));
    let dictation = Dictation::new(
        Context {
            platform,
            assembly: {
                let runtime = Arc::clone(&runtime);
                Arc::new(move || runtime.assembly())
            },
            store: Arc::clone(runtime.store()),
            device_id: runtime.device_id(),
            traces: runtime.trace_recorder().clone(),
            content: content.clone(),
            recent_audio: talkloft_runtime::recent_audio::RecentAudio::in_data_dir(
                &runtime.paths().data_dir,
            ),
            data_dir: runtime.paths().data_dir.clone(),
        },
        Ports {
            recorder: Arc::new(SystemRecorder {
                runtime: Arc::clone(&runtime),
                level_preview: Arc::clone(&level_preview),
                playground_mic: Arc::clone(&playground_mic),
                media: Arc::clone(&media),
            }),
            stt: Arc::new(Arc::clone(&stt)),
            llm: Arc::new(ConfiguredLlm),
            output: Arc::clone(&output) as _,
            hotkeys: hotkeys.clone(),
            ui,
        },
    );
    // 패널 창이 키를 얻고 잃으면 전역 `cancel` 등록을 고친다(D-59). 메인 스레드에서 상태를 차례대로 적고, 단축키
    // 서비스는 응답을 기다리므로 넘기기는 메인 스레드 밖에서 한다(넘길 때 상태를 다시 읽어 순서가 바뀌어도 맞다).
    preview_panel::on_key_change({
        let dictation = Arc::downgrade(&dictation);
        move |has_key| {
            let Some(dictation) = dictation.upgrade() else {
                return;
            };
            if dictation.note_preview_key(has_key) {
                tauri::async_runtime::spawn_blocking(move || dictation.sync_busy());
            }
        }
    });
    // 단축키 스레드가 보낸 명령을 받은 순서대로 넘긴다(`Dictation::handle` 의 순서 계약). 녹음 시작은 포커스 앱
    // 읽기·마이크 열기를 기다리는 블로킹 일이라 블로킹 스레드 하나에서 돈다. 처리 작업은 그 안에서 tokio 로 띄운다.
    let flow = Arc::clone(&dictation);
    tauri::async_runtime::spawn_blocking(move || {
        for command in receiver {
            drop(flow.handle(&command));
        }
    });

    let onboarding = OnboardingStore::for_runtime(&runtime);
    let updater = crate::updater::UpdaterCore::new(crate::updater::CoreParts {
        current_version: env!("CARGO_PKG_VERSION").to_owned(),
        configured: crate::updater::configured_pubkey(app),
        installable: crate::updater::installable(),
        read_only: Box::new(|| {
            std::env::current_exe().is_ok_and(|exe| crate::updater::on_read_only_volume(&exe))
        }),
        data_dir: runtime.paths().data_dir.clone(),
        make: crate::updater::make_updater(app.clone()),
        releases_api: crate::updater::RELEASES_API.to_owned(),
        channel: {
            let runtime = Arc::clone(&runtime);
            Box::new(move || runtime.assembly().config().config.updates.channel.into())
        },
        // 녹음·처리·미리보기 패널·플레이그라운드 녹음 중에는 재시작을 묻지 않는다.
        busy: {
            let dictation = Arc::downgrade(&dictation);
            let playground_mic = Arc::downgrade(&playground_mic);
            Box::new(move || {
                dictation.upgrade().is_some_and(|d| d.is_busy())
                    || playground_mic.upgrade().is_some_and(|m| m.is_recording())
            })
        },
        changed: {
            let app = app.clone();
            Box::new(move || {
                use tauri_specta::Event as _;
                let _ = crate::updater::UpdateChanged.emit(&app);
            })
        },
    });
    Ok(Arc::new(Services {
        updater,
        app: app.clone(),
        meets_spec: model_setup::meets_recommended_spec(&model_setup::device_spec()),
        runtime,
        platform,
        dictation,
        hotkeys,
        secure_input,
        stt,
        pill,
        preview_panel,
        onboarding,
        key_capture: key_capture::KeyCapture::default(),
        preview: level_preview,
        playground_mic,
        media,
        download: Mutex::new(None),
        download_percent: Mutex::new(None),
        download_pick: Mutex::new(None),
        content,
        last_content_debug: Mutex::new(None),
        tray: OnceLock::new(),
        last_readiness: Mutex::new(None),
        reload_lock: Mutex::new(()),
        sync_schedule: Mutex::new(talkloft_runtime::sync_schedule::SyncSchedule::start(
            std::time::Instant::now(),
        )),
        sync_trouble: Mutex::new(None),
        sync_first_pending: std::sync::atomic::AtomicBool::new(false),
        output,
        // 시작할 때 이미 한 번 등록을 시도했다(`after_start`). 그때의 권한을 기준으로 바뀜을 본다.
        last_accessibility: Mutex::new(Some(check_permissions().accessibility)),
    }))
}

/// 로그 설정은 설정 DB의 `logging` 을 따른다(로그를 건 뒤에 runtime 이 설정 DB를 열므로 읽기 전용으로 본다). 아직
/// 없거나 읽지 못하면 기본값 — 읽지 못함은 runtime 이 알린다.
fn init_logging(paths: &Paths) -> Option<Logging> {
    let config = talkloft_runtime::settings::logging_config(&paths.data_dir, Platform::current());
    let options = LogOptions::new(LogKind::App, paths.data_dir.join("logs"), &config).with_env();
    logging::init(options)
        .map_err(|error| eprintln!("talkloft-app: 로그를 걸 수 없습니다: {error}"))
        .ok()
}

impl Services {
    fn after_start(self: &Arc<Self>) {
        self.hotkeys
            .ensure_started(self.runtime.assembly().config().hotkeys());
        self.secure_input.start_monitor();
        self.stt.load_default();

        let app = self.app.clone();
        watch::spawn(move || {
            if let Ok(services) = app.state::<Shell>().services() {
                services.poll_settings();
            }
        });

        let this = Arc::clone(self);
        match Tray::create(&self.app, move || this.first_todo_route()) {
            Ok(tray) => {
                let _ = self.tray.set(tray);
            }
            Err(error) => tracing::warn!(%error, "tray not created"),
        }

        let this = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            loop {
                this.tick();
                tokio::time::sleep(TICK).await;
            }
        });

        // 자동 업데이트 확인: 설정 `updates.auto_check` 를 켰을 때만 하루 한 번 묻는다(구현 안내 규칙 11). 판정은 1분마다
        // 설정과 상태 파일만 본다.
        let runtime = Arc::clone(&self.runtime);
        crate::updater::spawn_scheduler(Arc::clone(&self.updater), move || {
            runtime.assembly().config().config.updates.auto_check
        });

        // 동기화(D-71 「언제 도는가」): 시간 맞추기만 1초마다 하고, 서버에는 그 때에만 묻는다. 연결하지 않았으면 묻지 않는다.
        let this = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            loop {
                let due = lock(&this.sync_schedule).due(std::time::Instant::now());
                if let Some(trigger) = due {
                    // 15분마다 도는 것이 실패해도 그때 할 일을 다시 셈해 「하루 넘게」 문턱을 넘는지 본다(`after_sync`).
                    this.run_sync(trigger).await;
                }
                tokio::time::sleep(TICK).await;
            }
        });

        // 최근 오디오 보관(D-17): 시작할 때와 1분마다 정리한다 — `hours` 가 지난 것, 기록을 지운 발화의 것, 끈 뒤 남은 것.
        let dictation = Arc::clone(&self.dictation);
        tauri::async_runtime::spawn(async move {
            loop {
                let d = Arc::clone(&dictation);
                drop(tokio::task::spawn_blocking(move || d.prune_recent_audio()).await);
                tokio::time::sleep(RECENT_AUDIO_PRUNE).await;
            }
        });

        if !self.onboarding.state().completed {
            windows::open_main(&self.app, &route::onboarding(self.onboarding.resume_step()));
        }
    }

    /// 접근성 권한이 켜졌으면 단축키를 등록하고 준비 상태를 새로 낸다. 등록은 권한 상태가 바뀐 때만 다시 시도한다 —
    /// 권한과 상관없는 이유로 실패한 것을 1초마다 되풀이하지 않는다(그때는 화면의 「다시 시도」·「앱 다시 시작」).
    fn tick(&self) {
        let accessibility = check_permissions().accessibility;
        let changed = lock(&self.last_accessibility).replace(accessibility) != Some(accessibility);
        if changed && !self.hotkeys.is_running() && accessibility != PermissionState::Denied {
            self.hotkeys
                .ensure_started(self.runtime.assembly().config().hotkeys());
        }
        self.refresh_readiness();
        self.refresh_content_debug();
    }

    pub fn content_debug(&self) -> ContentDebugStatus {
        content_debug::current(self.content.as_ref())
    }

    /// 내용 디버그 모드 표시를 트레이에 맞추고, 켜지거나 꺼졌으면(끝 시각이 지난 것 포함) 화면에 알린다. 1초마다
    /// 돈다. 잠근 채 상태를 읽고 반영한다 — 1초 확인과 다시 읽기가 겹쳐도 늦게 읽은 상태가 마지막에 반영된다.
    /// 트레이는 이미 반영한 것이면 아무것도 하지 않고, 실패했으면 다음 확인 때 다시 시도한다.
    pub fn refresh_content_debug(&self) {
        let mut last = lock(&self.last_content_debug);
        let status = self.content_debug();
        if let Some(tray) = self.tray.get() {
            tray.set_content_debug(&status);
        }
        if last.as_ref() != Some(&status) {
            *last = Some(status.clone());
            let _ = status.emit(&self.app);
        }
    }

    /// 진단 zip 의 입력. `system.txt` 는 runtime 의 `SystemInfo` 뒤에 앱만 아는 줄을 붙인다.
    pub fn diagnostics_input(
        &self,
        include_content_logs: bool,
    ) -> talkloft_runtime::logging::DiagnosticsInput {
        let system = diagnostics::system_lines(
            &self.runtime,
            &AppFacts {
                spec: model_setup::device_spec(),
                permissions: check_permissions(),
                hotkeys: self.hotkeys.state(),
            },
        );
        diagnostics::input(
            self.runtime.paths(),
            self.platform,
            system,
            include_content_logs,
            jiff::Zoned::now().date(),
        )
    }

    pub fn readiness(&self) -> Readiness {
        let permissions = check_permissions();
        let model = match *lock(&self.download_percent) {
            Some(percent) => ModelState::Downloading { percent },
            None => self.stt.status(),
        };
        readiness::compute(&ReadinessInput {
            accessibility: permissions.accessibility,
            microphone: permissions.microphone,
            model,
            hotkeys: self.hotkeys.state(),
            vad_model_missing: self.vad_model_missing(),
            sync_trouble: lock(&self.sync_trouble).clone(),
        })
    }

    /// 앱 리소스·`TALKLOFT_SILERO_MODEL` 어디에도 Silero 모델이 없는데 설정이 그것을 쓴다.
    fn vad_model_missing(&self) -> bool {
        self.runtime.assembly().config().config.vad.backend == VadBackend::Silero
            && self.runtime.vad_resources().silero_model.is_none()
    }

    /// 바뀌었으면 트레이와 화면에 알린다. Secure Input 경고는 준비 상태와 따로 트레이에만 보인다.
    pub fn refresh_readiness(&self) {
        if let Some(tray) = self.tray.get() {
            tray.set_warning(
                self.secure_input
                    .tray_warning(crate::ui_language::current()),
            );
        }
        let readiness = self.readiness();
        let mut last = lock(&self.last_readiness);
        if last.as_ref() == Some(&readiness) {
            return;
        }
        *last = Some(readiness.clone());
        // 잠근 채 알린다: 겹친 두 호출이 반영 순서를 뒤집어 트레이에 낡은 상태가 남지 않게.
        if let Some(tray) = self.tray.get() {
            tray.update(&readiness);
        }
        let _ = ReadinessChanged(readiness).emit(&self.app);
    }

    fn first_todo_route(&self) -> String {
        match self.readiness().todos.first() {
            Some(todo) => todo
                .route
                .clone()
                .unwrap_or_else(|| route::onboarding(todo.step)),
            None => route::HOME.to_owned(),
        }
    }

    /// 바로 한 번 동기화하게 한다(설정 창을 열 때, 몫을 켤 때). 연결하지 않았으면 루프가 묻지 않고 넘어간다.
    pub fn request_sync(&self) {
        lock(&self.sync_schedule).request_now();
    }

    /// 다른 프로세스(CLI)가 설정 DB에 커밋했으면 다시 읽어 바꾼다(config.md 「다른 프로세스가 쓴 변경」). 설정 감시가
    /// 2초마다 부른다. 다시 읽은 설정이 틀렸으면 마지막으로 정상이던 설정을 계속 쓰고 키 경로를 화면에 알린다.
    pub fn poll_settings(&self) -> Option<ConfigReloaded> {
        let _reloading = lock(&self.reload_lock);
        let before = self.runtime.assembly();
        let outcome = self.runtime.poll_settings()?;
        Some(self.after_settings_change(&before, &outcome, ReloadSource::Outside))
    }

    /// 쓰기 경로(config.md 「쓰기 경로」). 설정 화면·첫 실행 안내·내용 디버그 버튼·가져오기가 이것을 부른다. 커밋한 뒤
    /// 단축키·STT·로그를 새 설정에 맞춘다. 오류면 아무것도 쓰지 않았고 실행 중 설정도 그대로다.
    pub fn write_settings(&self, edit: Edit) -> Result<SettingsWritten, SettingsWriteError> {
        let _reloading = lock(&self.reload_lock);
        let before = self.runtime.assembly();
        let written = self.runtime.write_settings(edit)?;
        self.after_settings_change(&before, &written.outcome, ReloadSource::Window);
        Ok(written)
    }

    /// 플레이그라운드 「프로필로 저장」의 쓰기 경로(출처 `playground`, D-69). 저장 창의 저장 단추만 부른다
    /// (`playground::playground_save`). 뒤처리는 [`Self::write_settings`] 와 같다.
    pub fn write_settings_playground(
        &self,
        make: impl FnOnce(
            &talkloft_config::settings::Settings,
        ) -> Result<talkloft_config::settings::Change, String>,
    ) -> Result<SettingsWritten, SettingsWriteError> {
        let _reloading = lock(&self.reload_lock);
        let before = self.runtime.assembly();
        let written = self.runtime.write_settings_playground(make)?;
        self.after_settings_change(&before, &written.outcome, ReloadSource::Window);
        Ok(written)
    }

    /// 설정 창에서 API 키를 넣거나 지운 뒤: 설정 DB와 키를 다시 읽어 구성을 바꾼다(`Runtime::reload`). 설정 값은 그대로라
    /// 쓰기 경로를 지나지 않는다.
    pub fn reload_keys(&self) -> ConfigReloaded {
        let _reloading = lock(&self.reload_lock);
        let before = self.runtime.assembly();
        let outcome = self.runtime.reload();
        self.after_settings_change(&before, &outcome, ReloadSource::Window)
    }

    /// 실행 중 설정이 바뀐 뒤(또는 바꾸지 못한 뒤)의 후처리. 바꿨으면 단축키 목록을 넘기고(녹음·처리 중이면 끝난 뒤
    /// 등록한다, `Hotkeys::set_bindings`), 기본 STT 가 바뀌었으면 다시 올리고, 내용 디버그 끝 시각을 새 값으로 바꾼다
    /// (logging.md 「내용 디버그 모드」). 진행 중인 발화는 시작할 때 받은 구성을 끝까지 쓴다.
    fn after_settings_change(
        &self,
        before: &Assembly,
        outcome: &ReloadOutcome,
        source: ReloadSource,
    ) -> ConfigReloaded {
        let shell = self.app.state::<Shell>();
        let applied = outcome.applied;
        let messages = crate::reload::apply_outcome(&self.runtime, outcome, |config| {
            lock(&shell.logging)
                .as_ref()
                .map(|logging| logging.apply_config(config))
                .unwrap_or_default()
        })
        .messages;
        if applied {
            let after = self.runtime.assembly();
            self.hotkeys.set_bindings(after.config().hotkeys());
            // 기본 경로의 방식(D-55)도 본다: 원격으로 바꾸면 내리고, 이 기기로 바꾸면 올린다.
            let stt = |a: &Assembly| {
                let stt = &a.config().config.stt;
                (
                    stt.default.clone(),
                    stt.providers.get(&stt.default).cloned(),
                    a.default_stt_mode(),
                )
            };
            if stt(before) != stt(&after) {
                self.stt.load_default();
            }
        }
        // 동기화 몫이 바뀌었을 수 있다. 5초 뒤 올릴 것이 있을 때만 서버에 보낸다(동기화 자신의 커밋은 올릴 것을 남기지 않는다).
        lock(&self.sync_schedule).changed(std::time::Instant::now());
        tracing::info!(applied, messages = messages.len(), "settings changed");
        let event = ConfigReloaded {
            applied,
            messages,
            source,
        };
        self.refresh_ui_language();
        self.follow_update_channel();
        let _ = event.clone().emit(&self.app);
        self.refresh_readiness();
        self.refresh_content_debug();
        event
    }

    /// 업데이트 채널이 바뀌었으면 받아 둔 것을 버리고, 자동 확인을 켰으면 새 채널로 바로 확인한다. 바뀌지 않았으면 아무
    /// 요청도 하지 않는다.
    fn follow_update_channel(&self) {
        if !self.updater.follow_channel() {
            return;
        }
        let auto_check = self.runtime.assembly().config().config.updates.auto_check;
        let updater = Arc::clone(&self.updater);
        tauri::async_runtime::spawn(async move {
            updater.tick(auto_check, crate::updater::now_ms()).await;
        });
    }

    /// 화면 언어를 지금 설정으로 다시 정하고, 바뀌었으면 트레이를 다시 쓰고 창에 알린다(D-70: 다시 시작하지 않는다).
    /// `system` 이면 OS 선호 언어를 이때 다시 읽는다.
    fn refresh_ui_language(&self) {
        let lang = crate::ui_language::resolve(
            self.runtime.ui().language,
            &crate::ui_language::preferred_languages(),
        );
        if !crate::ui_language::replace(lang) {
            return;
        }
        tracing::info!(?lang, "ui language changed");
        if let Some(tray) = self.tray.get() {
            tray.relabel(lang, lock(&self.last_readiness).as_ref());
        }
        let _ = crate::ui_language::UiLanguageChanged { language: lang }.emit(&self.app);
    }

    /// `stt.default` 모델 받기. 같은 파일을 받는 중이면 그대로 두고, 다른 파일을 받는 중이면 `busy_is_error` 에 따라
    /// 오류이거나 그대로 둔다([`model_setup::when_downloading`]). 끝나면 모델을 올린다.
    pub fn start_download(self: &Arc<Self>, busy_is_error: bool) -> Result<(), CommandError> {
        let assembly = self.runtime.assembly();
        let stt = &assembly.config().config.stt;
        let provider = stt
            .providers
            .get(&stt.default)
            .ok_or_else(|| CommandError::Model {
                problem: ModelProblem::UnknownProvider {
                    provider: stt.default.clone(),
                },
            })?;
        if provider.model_path.is_some() {
            return Err(CommandError::ExternalModel);
        }
        let (model, file) =
            model_setup::catalog_target(provider.model.as_deref(), provider.quant.as_deref())
                .map_err(|problem| CommandError::Model { problem })?;
        self.start_download_of(model, file, busy_is_error)
    }

    /// 아직 끝나지 않은 받기의 파일. 받는 것이 없으면 `None`.
    pub fn running_download(&self) -> Option<&'static talkloft_engine::catalog::ModelFile> {
        lock(&self.download)
            .as_ref()
            .filter(|job| !job.is_finished())
            .map(|job| job.file())
    }

    /// 카탈로그 모델 파일 하나 받기(설정 화면 「프로필」의 받기 단추, D-49). 같은 파일을 이미 받고 있으면 오류 없이
    /// 그대로 둔다. `busy_is_error` 면 다른 파일을 받는 중일 때 [`CommandError::ModelDownloadBusy`] 다(받기는 한 번에
    /// 하나다). 판정은 [`model_setup::when_downloading`].
    pub fn start_download_of(
        self: &Arc<Self>,
        model: &'static talkloft_engine::catalog::CatalogModel,
        file: &'static talkloft_engine::catalog::ModelFile,
        busy_is_error: bool,
    ) -> Result<(), CommandError> {
        let mut download = lock(&self.download);
        let running = download
            .as_ref()
            .filter(|job| !job.is_finished())
            .map(|job| job.file());
        if let Some(result) = model_setup::when_downloading(running, file, busy_is_error) {
            return result;
        }
        let assembly = self.runtime.assembly();
        let this = Arc::clone(self);
        *lock(&self.download_percent) = Some(0);
        let job = DownloadJob::start(
            self.runtime.models().clone(),
            model,
            file,
            assembly.config().config.models.mirrors.clone(),
            move |event| this.on_download(file, event),
        )
        .map_err(|e| CommandError::Internal.logged(e))?;
        *download = Some(job);
        drop(download);
        self.refresh_readiness();
        Ok(())
    }

    fn on_download(&self, file: &talkloft_engine::catalog::ModelFile, event: ModelDownload) {
        match &event {
            ModelDownload::Progress { downloaded, total } if *total > 0.0 => {
                *lock(&self.download_percent) = Some((downloaded / total * 100.0).min(100.0) as u8);
            }
            ModelDownload::Finished => {
                *lock(&self.download_percent) = None;
                crate::settings_screen::commands::after_download(self, file, &event);
                self.stt.load_default();
            }
            ModelDownload::Cancelled | ModelDownload::Failed { .. } => {
                *lock(&self.download_percent) = None;
                crate::settings_screen::commands::after_download(self, file, &event);
            }
            _ => {}
        }
        let _ = event.emit(&self.app);
        self.refresh_readiness();
    }

    pub fn cancel_download(&self) {
        if let Some(job) = lock(&self.download).as_ref() {
            job.cancel();
        }
    }
}

/// 받아쓰기 없이 뜬 앱(설정 DB를 읽지 못함)의 `system.txt` 앱 줄. 단축키는 등록하지 않았다.
pub fn app_facts_without_hotkeys() -> AppFacts {
    AppFacts {
        spec: model_setup::device_spec(),
        permissions: check_permissions(),
        hotkeys: readiness::HotkeyState::NotStarted {
            reason: readiness::HotkeyStartFailure::SettingsUnreadable,
            detail: "설정 DB를 읽지 못해 단축키를 등록하지 않았습니다".to_owned(),
        },
    }
}

/// 상태가 바뀐 곳에서 부른다(STT 올리기 끝 등). 시작 전이면 아무것도 하지 않는다.
fn refresh(app: &AppHandle) {
    if let Ok(services) = app.state::<Shell>().services() {
        services.refresh_readiness();
    }
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
