//! Tauri 쪽 조립: runtime 을 띄우고 받아쓰기 흐름에 실제 포트를 꽂고, 트레이·알약·설정 감시·준비 상태를 돌린다.

pub mod hotkeys;
pub mod pill;
pub mod ports;
pub mod preview;
pub mod tray;
pub mod watch;
pub mod windows;

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use talkloft_config::Platform;
use talkloft_config::config_file::{LoggingConfig, VadBackend};
use talkloft_platform::{PermissionState, check_permissions};
use talkloft_runtime::logging::{self, ContentLog, LogKind, LogOptions, Logging, SystemInfo};
use talkloft_runtime::{Paths, Runtime, RuntimeOptions};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::content_debug::{self, ContentDebugStatus};
use crate::diagnostics::{self, AppFacts};
use crate::dictation::{Context, Dictation, Ports};
use crate::events::{ConfigReloaded, ReadinessChanged, route};
use crate::model_setup::{self, DownloadJob, ModelDownload};
use crate::onboarding::OnboardingStore;
use crate::readiness::{self, ModelState, Readiness, ReadinessInput};
use hotkeys::Hotkeys;
use pill::Pill;
use ports::{EngineStt, PlatformOutput, SystemRecorder, TauriUi};
use preview::LevelPreview;
use tray::Tray;

/// 권한·단축키를 다시 확인하는 간격(onboarding.md 「권한 (macOS)」: 1초마다).
const TICK: Duration = Duration::from_secs(1);

/// Tauri 관리 상태. 시작에 실패해도 창은 떠서 이유를 보인다(`startup_error`).
#[derive(Default)]
pub struct Shell {
    pub services: OnceLock<Arc<Services>>,
    pub startup_error: Mutex<Option<String>>,
    /// 버리면 남은 로그를 쓰고 닫는다. 앱이 끝날 때까지 쥔다.
    pub logging: Mutex<Option<Logging>>,
}

impl Shell {
    pub fn services(&self) -> Result<&Arc<Services>, String> {
        self.services.get().ok_or_else(|| {
            lock(&self.startup_error)
                .clone()
                .unwrap_or_else(|| "앱이 아직 시작 중이다".to_owned())
        })
    }
}

pub struct Services {
    pub app: AppHandle,
    pub runtime: Arc<Runtime>,
    pub platform: Platform,
    pub dictation: Arc<Dictation>,
    pub hotkeys: Arc<Hotkeys>,
    pub stt: Arc<EngineStt>,
    pub pill: Arc<Pill>,
    pub onboarding: OnboardingStore,
    pub preview: Mutex<Option<LevelPreview>>,
    pub download: Mutex<Option<DownloadJob>>,
    download_percent: Mutex<Option<u8>>,
    /// 기기 사양은 실행 중에 바뀌지 않아 한 번만 잰다.
    pub meets_spec: Option<bool>,
    /// 내용 디버그 로그. 로그를 걸지 못했으면 `None`. 끝 시각은 다시 읽기가 `Logging::apply_config` 로 바꾼다.
    content: Option<ContentLog>,
    last_content_debug: Mutex<Option<ContentDebugStatus>>,
    tray: OnceLock<Tray>,
    last_readiness: Mutex<Option<Readiness>>,
    last_accessibility: Mutex<Option<PermissionState>>,
    /// 다시 읽기의 후처리(단축키 등록·STT 올리기)까지 하나씩 한다. runtime 잠금은 구성을 바꿔 넣는 데까지라,
    /// 설정 감시와 화면 「다시 읽기」가 겹치면 앞 것이 나중에 옛 단축키를 등록할 수 있다.
    reload_lock: Mutex<()>,
}

/// `setup` 에서 부른다. 실패하면 이유를 `Shell::startup_error` 에 남기고 설정 창을 연다.
pub fn start(app: &AppHandle) {
    let shell = app.state::<Shell>();
    match build(app, &shell) {
        Ok(services) => {
            let _ = shell.services.set(Arc::clone(&services));
            services.after_start();
        }
        Err(error) => {
            tracing::error!(%error, "app did not start");
            *lock(&shell.startup_error) = Some(error);
            windows::open_main(app, route::HOME);
        }
    }
}

fn build(app: &AppHandle, shell: &Shell) -> Result<Arc<Services>, String> {
    let paths = Paths::resolve().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&paths.data_dir).map_err(|e| {
        format!(
            "{}: 데이터 폴더를 만들지 못했다: {e}",
            paths.data_dir.display()
        )
    })?;
    let logging = init_logging(&paths);
    let content = logging.as_ref().map(Logging::content);
    *lock(&shell.logging) = logging;

    let mut options = RuntimeOptions::system().map_err(|e| e.to_string())?;
    options.paths = paths;
    options.resource_dir = app.path().resource_dir().ok();
    let (runtime, report) = Runtime::start(options).map_err(|e| e.to_string())?;
    tracing::info!(
        created = report.created_files.len(),
        warnings = report.warnings.len(),
        key_problems = report.key_problems.len(),
        "runtime started"
    );
    let runtime = Arc::new(runtime);
    let platform = Platform::current();

    let pill = Pill::create(app).map_err(|e| e.to_string())?;
    let (commands, receiver) = std::sync::mpsc::channel();
    let hotkeys = Hotkeys::new(platform, commands);
    let stt = EngineStt::new(Arc::clone(&runtime), {
        let app = app.clone();
        move || refresh(&app)
    });
    let ui = Arc::new(TauriUi {
        app: app.clone(),
        pill: Arc::clone(&pill),
        last_levels: Mutex::new(None),
    });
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
        },
        Ports {
            recorder: Arc::new(SystemRecorder {
                runtime: Arc::clone(&runtime),
            }),
            stt: Arc::new(Arc::clone(&stt)),
            output: Arc::new(PlatformOutput::new(app.clone())),
            hotkeys: hotkeys.clone(),
            ui,
        },
    );
    // 단축키 스레드가 보낸 명령을 받은 순서대로 넘긴다(`Dictation::handle` 의 순서 계약). 녹음 시작은 포커스 앱
    // 읽기·마이크 열기를 기다리는 블로킹 일이라 블로킹 스레드 하나에서 돈다. 처리 작업은 그 안에서 tokio 로 띄운다.
    let flow = Arc::clone(&dictation);
    tauri::async_runtime::spawn_blocking(move || {
        for command in receiver {
            drop(flow.handle(&command));
        }
    });

    let onboarding =
        OnboardingStore::new(&runtime.paths().data_dir, !report.created_files.is_empty());
    Ok(Arc::new(Services {
        app: app.clone(),
        meets_spec: model_setup::meets_recommended_spec(&model_setup::device_spec()),
        runtime,
        platform,
        dictation,
        hotkeys,
        stt,
        pill,
        onboarding,
        preview: Mutex::new(None),
        download: Mutex::new(None),
        download_percent: Mutex::new(None),
        content,
        last_content_debug: Mutex::new(None),
        tray: OnceLock::new(),
        last_readiness: Mutex::new(None),
        reload_lock: Mutex::new(()),
        // 시작할 때 이미 한 번 등록을 시도했다(`after_start`). 그때의 권한을 기준으로 바뀜을 본다.
        last_accessibility: Mutex::new(Some(check_permissions().accessibility)),
    }))
}

/// 로그 설정은 `config.yaml` 의 `logging` 을 따른다. 아직 없거나 틀렸으면 기본값 — 설정 오류는 runtime 이 알린다.
fn init_logging(paths: &Paths) -> Option<Logging> {
    let config = logging_config(&paths.config_dir);
    let options = LogOptions::new(LogKind::App, paths.data_dir.join("logs"), &config).with_env();
    logging::init(options)
        .map_err(|error| eprintln!("talkloft-app: 로그를 걸 수 없다: {error}"))
        .ok()
}

fn logging_config(config_dir: &Path) -> LoggingConfig {
    let path = config_dir.join("config.yaml");
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| talkloft_config::parse_config(&path, &text).ok())
        .map(|loaded| loaded.value.logging)
        .unwrap_or_default()
}

impl Services {
    fn after_start(self: &Arc<Self>) {
        self.hotkeys
            .ensure_started(self.runtime.assembly().config().hotkeys());
        self.stt.load_default();

        let app = self.app.clone();
        watch::spawn(self.runtime.paths().config_dir.clone(), move || {
            if let Ok(services) = app.state::<Shell>().services() {
                services.reload();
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

        if !self.onboarding.state().completed {
            windows::open_main(
                &self.app,
                &route::onboarding(readiness::OnboardingStep::Intro),
            );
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

    /// 내용 디버그 모드가 켜지거나 꺼졌으면(끝 시각이 지난 것 포함) 트레이와 화면에 알린다. 1초마다 돈다.
    pub fn refresh_content_debug(&self) {
        let status = self.content_debug();
        let mut last = lock(&self.last_content_debug);
        if last.as_ref() == Some(&status) {
            return;
        }
        *last = Some(status.clone());
        drop(last);
        if let Some(tray) = self.tray.get() {
            tray.set_content_debug(&status);
        }
        let _ = status.emit(&self.app);
    }

    /// 진단 zip 의 입력. `system.txt` 는 runtime 의 `SystemInfo` 뒤에 앱만 아는 줄을 붙인다.
    pub fn diagnostics_input(
        &self,
        include_content_logs: bool,
    ) -> talkloft_runtime::logging::DiagnosticsInput {
        let assembly = self.runtime.assembly();
        let paths = self.runtime.paths();
        let mut system = SystemInfo {
            executable: "talkloft-app",
            version: env!("CARGO_PKG_VERSION"),
            data_dir: &paths.data_dir,
            config: Some(&assembly.config().config),
            engine: Some(self.runtime.engine()),
        }
        .collect();
        system.extend(diagnostics::app_lines(&AppFacts {
            spec: model_setup::device_spec(),
            permissions: check_permissions(),
            hotkeys: self.hotkeys.state(),
        }));
        diagnostics::input(
            paths,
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
        })
    }

    /// 앱 리소스·`TALKLOFT_SILERO_MODEL` 어디에도 Silero 모델이 없는데 설정이 그것을 쓴다.
    fn vad_model_missing(&self) -> bool {
        self.runtime.assembly().config().config.vad.backend == VadBackend::Silero
            && self.runtime.vad_resources().silero_model.is_none()
    }

    /// 바뀌었으면 트레이와 화면에 알린다.
    pub fn refresh_readiness(&self) {
        let readiness = self.readiness();
        let mut last = lock(&self.last_readiness);
        if last.as_ref() == Some(&readiness) {
            return;
        }
        *last = Some(readiness.clone());
        drop(last);
        if let Some(tray) = self.tray.get() {
            tray.update(&readiness);
        }
        let _ = ReadinessChanged(readiness).emit(&self.app);
    }

    fn first_todo_route(&self) -> String {
        match self.readiness().todos.first() {
            Some(todo) => route::onboarding(todo.step),
            None => route::HOME.to_owned(),
        }
    }

    /// 설정을 다시 읽는다. 틀렸으면 이전 설정을 그대로 쓰고 오류 위치를 알린다(config.md). 바꿨으면 내용 디버그
    /// 모드의 끝 시각도 새 값으로 바꾼다(logging.md 「내용 디버그 모드」).
    pub fn reload(&self) -> ConfigReloaded {
        let _reloading = lock(&self.reload_lock);
        let before = self.runtime.assembly();
        let shell = self.app.state::<Shell>();
        let outcome = crate::reload::reload_config(&self.runtime, |config| {
            lock(&shell.logging)
                .as_ref()
                .map(|logging| logging.apply_config(config))
                .unwrap_or_default()
        });
        let messages = outcome.messages;
        if outcome.applied {
            let after = self.runtime.assembly();
            self.hotkeys.set_bindings(after.config().hotkeys());
            let stt = |a: &talkloft_runtime::Assembly| {
                let stt = &a.config().config.stt;
                (
                    stt.default.clone(),
                    stt.providers.get(&stt.default).cloned(),
                )
            };
            if stt(&before) != stt(&after) {
                self.stt.load_default();
            }
        }
        tracing::info!(
            applied = outcome.applied,
            messages = messages.len(),
            "config reloaded"
        );
        let event = ConfigReloaded {
            applied: outcome.applied,
            messages,
        };
        let _ = event.clone().emit(&self.app);
        self.refresh_readiness();
        self.refresh_content_debug();
        event
    }

    /// `stt.default` 모델 받기. 이미 받는 중이면 그대로 둔다. 끝나면 모델을 올린다.
    pub fn start_download(self: &Arc<Self>) -> Result<(), String> {
        let mut download = lock(&self.download);
        if download.as_ref().is_some_and(|job| !job.is_finished()) {
            return Ok(());
        }
        let assembly = self.runtime.assembly();
        let stt = &assembly.config().config.stt;
        let provider = stt
            .providers
            .get(&stt.default)
            .ok_or_else(|| format!("`stt.providers` 에 `{}` 가 없다", stt.default))?;
        if provider.model_path.is_some() {
            return Err("`model_path` 로 지정한 모델은 받지 않는다".into());
        }
        let (model, file) =
            model_setup::catalog_target(provider.model.as_deref(), provider.quant.as_deref())?;
        let this = Arc::clone(self);
        *lock(&self.download_percent) = Some(0);
        let job = DownloadJob::start(
            self.runtime.models().clone(),
            model,
            file,
            assembly.config().config.models.mirrors.clone(),
            move |event| this.on_download(event),
        )
        .map_err(|e| e.to_string())?;
        *download = Some(job);
        drop(download);
        self.refresh_readiness();
        Ok(())
    }

    fn on_download(&self, event: ModelDownload) {
        match &event {
            ModelDownload::Progress { downloaded, total } if *total > 0.0 => {
                *lock(&self.download_percent) = Some((downloaded / total * 100.0).min(100.0) as u8);
            }
            ModelDownload::Finished => {
                *lock(&self.download_percent) = None;
                self.stt.load_default();
            }
            ModelDownload::Cancelled | ModelDownload::Failed { .. } => {
                *lock(&self.download_percent) = None;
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

/// 상태가 바뀐 곳에서 부른다(STT 올리기 끝 등). 시작 전이면 아무것도 하지 않는다.
fn refresh(app: &AppHandle) {
    if let Ok(services) = app.state::<Shell>().services() {
        services.refresh_readiness();
    }
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
