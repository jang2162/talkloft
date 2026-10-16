//! 화면이 부르는 명령(tauri-specta 로 `ui/src/bindings.ts` 에 타입이 생긴다). 오류는 사람이 읽는 문장이다.
//!
//! 받아쓴 텍스트는 기록 명령의 결과로 화면에 간다(기능). 명령 안에서 그 텍스트를 로그에 넣지 않는다.
//!
//! 파일·DB·키 저장소·마이크·단축키 스레드를 기다리는 명령은 `async` 로 두고 그 일을 [`blocking`] 으로 돌린다.
//! 동기 명령은 메인 스레드에서 돌아, 그동안 macOS 붙여넣기(메인 런 루프의 약속 클립보드)와 창 갱신이 멈춘다.

use std::sync::Arc;

use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::content_debug::ContentDebugStatus;
use crate::diagnostics::{self, DiagnosticsExported, DiagnosticsPreview};
use crate::events::{EditSource, PillState};
use crate::history::{self, HistoryDetail, HistoryItem};
use crate::model_setup::{self, ModelStatus};
use crate::onboarding::{OnboardingState, StepStatus};
use crate::readiness::{OnboardingStep, Readiness};
use crate::shell::preview::LevelPreview;
use crate::shell::{Services, Shell, lock};

type Result<T> = std::result::Result<T, String>;

fn services<'a>(shell: &'a State<'_, Shell>) -> Result<&'a Arc<Services>> {
    shell.services()
}

/// 시작에 실패했으면 그 이유(설정 파일 오류 위치 등). 정상이면 `None`.
#[tauri::command]
#[specta::specta]
pub fn startup_error(shell: State<'_, Shell>) -> Option<String> {
    shell.services.get().is_none().then(|| {
        lock(&shell.startup_error)
            .clone()
            .unwrap_or_else(|| "앱이 아직 시작 중이다".to_owned())
    })
}

#[tauri::command]
#[specta::specta]
pub async fn readiness(shell: State<'_, Shell>) -> Result<Readiness> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || services.readiness()).await
}

/// 알약 창이 뜰 때 지금 상태를 받는다(이벤트를 놓친 경우).
#[tauri::command]
#[specta::specta]
pub fn pill_state(shell: State<'_, Shell>) -> Result<PillState> {
    Ok(services(&shell)?.pill.current())
}

/// 녹음 중인 발화의 지금까지 전사된 조각 텍스트. `pill-transcript-changed` 를 받은 알약이 읽는다. 녹음 중이 아니면
/// `None`. 받아쓴 내용이라 로그에 남기지 않는다.
#[tauri::command]
#[specta::specta]
pub fn pill_transcript(shell: State<'_, Shell>) -> Result<Option<String>> {
    Ok(services(&shell)?
        .dictation
        .partial_transcript()
        .map(|text| text.expose().clone()))
}

// --- 기록 ---------------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn recent_history(shell: State<'_, Shell>, limit: u32) -> Result<Vec<HistoryItem>> {
    let store = Arc::clone(services(&shell)?.runtime.store());
    blocking(move || history::with_store(&store, |s| history::recent(s, limit.min(500))))
        .await?
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn history_detail(shell: State<'_, Shell>, id: String) -> Result<Option<HistoryDetail>> {
    let store = Arc::clone(services(&shell)?.runtime.store());
    blocking(move || history::with_store(&store, |s| history::detail(s, &id)))
        .await?
        .map_err(|e| e.to_string())
}

/// 고친 결과를 수정 로그에 저장한다. 돌려주는 것은 수정 행 ID. 지금 보이는 결과와 같으면 저장하지 않고 `None`.
#[tauri::command]
#[specta::specta]
pub async fn save_correction(
    shell: State<'_, Shell>,
    id: String,
    text: String,
    source: EditSource,
) -> Result<Option<String>> {
    let services = services(&shell)?;
    let store = Arc::clone(services.runtime.store());
    let device = services.runtime.device_id();
    blocking(move || {
        history::with_store(&store, |s| {
            history::save_correction(s, device, &id, &text, source)
        })
    })
    .await?
    .map_err(|e| e.to_string())
}

/// `fix_last` 단축키와 같다: 마지막 결과를 편집 창으로 연다.
#[tauri::command]
#[specta::specta]
pub async fn fix_last(shell: State<'_, Shell>) -> Result<Option<String>> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || services.dictation.fix_last().map(|id| id.to_string())).await
}

// --- 첫 실행 안내 -------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn onboarding_state(shell: State<'_, Shell>) -> Result<OnboardingState> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || services.onboarding.state()).await
}

#[tauri::command]
#[specta::specta]
pub async fn record_onboarding_step(
    shell: State<'_, Shell>,
    step: OnboardingStep,
    status: StepStatus,
) -> Result<OnboardingState> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || services.onboarding.record(step, status))
        .await?
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn complete_onboarding(shell: State<'_, Shell>) -> Result<OnboardingState> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        services
            .onboarding
            .complete(talkloft_store::UnixMillis::now().0)
    })
    .await?
    .map_err(|e| e.to_string())
}

/// 「설정 도우미 다시 실행」. 설정 파일은 건드리지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn restart_onboarding(shell: State<'_, Shell>) -> Result<OnboardingState> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || services.onboarding.restart())
        .await?
        .map_err(|e| e.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    Granted,
    Denied,
    NotDetermined,
    Restricted,
    NotRequired,
    Unknown,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct Permissions {
    pub accessibility: Permission,
    pub microphone: Permission,
}

#[derive(Clone, Copy, Debug, Serialize, serde::Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PermissionKind {
    Accessibility,
    Microphone,
}

fn permission(state: talkloft_platform::PermissionState) -> Permission {
    use talkloft_platform::PermissionState as S;
    match state {
        S::Granted => Permission::Granted,
        S::Denied => Permission::Denied,
        S::NotDetermined => Permission::NotDetermined,
        S::Restricted => Permission::Restricted,
        S::NotRequired => Permission::NotRequired,
        S::Unknown => Permission::Unknown,
    }
}

/// 권한 상태를 읽기만 한다. 요청 창은 띄우지 않는다(마이크는 음량 확인을 시작할 때 시스템이 묻는다).
#[tauri::command]
#[specta::specta]
pub fn permission_status() -> Permissions {
    let status = talkloft_platform::check_permissions();
    Permissions {
        accessibility: permission(status.accessibility),
        microphone: permission(status.microphone),
    }
}

#[tauri::command]
#[specta::specta]
pub fn open_permission_settings(kind: PermissionKind) -> Result<()> {
    match kind {
        PermissionKind::Accessibility => {
            talkloft_platform::permissions::open_accessibility_settings()
        }
        PermissionKind::Microphone => talkloft_platform::permissions::open_microphone_settings(),
    }
    .map_err(|e| e.to_string())
}

/// 권한을 켠 뒤 단축키를 다시 등록해 본다. 그래도 안 되면 화면이 「앱 다시 시작」을 보인다.
#[tauri::command]
#[specta::specta]
pub async fn retry_hotkeys(shell: State<'_, Shell>) -> Result<Readiness> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        services
            .hotkeys
            .ensure_started(services.runtime.assembly().config().hotkeys());
        services.refresh_readiness();
        services.readiness()
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub fn restart_app(app: tauri::AppHandle) {
    // 메인 스레드에서 `restart` 를 부르면 Tauri 가 `RunEvent::Exit` 없이 바로 다시 시작해 로그 가드를 버리지 못한다.
    app.request_restart();
}

// --- 마이크 -------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Type)]
pub struct InputDevices {
    pub devices: Vec<InputDevice>,
    /// 설정 `audio.input_device`(장치 이름 또는 `default`).
    pub configured: String,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct InputDevice {
    pub name: String,
    pub is_default: bool,
}

#[tauri::command]
#[specta::specta]
pub async fn input_devices(shell: State<'_, Shell>) -> Result<InputDevices> {
    let configured = services(&shell)?
        .runtime
        .assembly()
        .config()
        .config
        .audio
        .input_device
        .clone();
    let devices = blocking(talkloft_audio::list_input_devices)
        .await?
        .map_err(|e| e.to_string())?;
    Ok(InputDevices {
        devices: devices
            .into_iter()
            .map(|d| InputDevice {
                name: d.name,
                is_default: d.is_default,
            })
            .collect(),
        configured,
    })
}

/// 음량 확인을 시작한다. 값은 `audio-levels` 이벤트로 온다. 받아쓰기 녹음 중에는 열지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn start_level_preview(shell: State<'_, Shell>) -> Result<()> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        if services.dictation.is_recording() {
            return Err("받아쓰기 녹음 중이다".into());
        }
        let mut preview = lock(&services.preview);
        if preview.is_some() {
            return Ok(());
        }
        let app = services.app.clone();
        let levels: talkloft_audio::LevelCallback = Arc::new(move |levels| {
            use tauri_specta::Event;
            let _ = crate::events::AudioLevels(levels).emit(&app);
        });
        *preview = Some(LevelPreview::start(&services.runtime, levels)?);
        drop(preview);
        services.refresh_readiness();
        Ok(())
    })
    .await?
}

/// 마이크 스트림을 닫는 동안(정상 수 ms, 장치가 빠졌으면 최대 2초) 기다린다.
#[tauri::command]
#[specta::specta]
pub async fn stop_level_preview(shell: State<'_, Shell>) -> Result<()> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || drop(lock(&services.preview).take())).await
}

// --- STT 모델 ------------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn model_status(shell: State<'_, Shell>) -> Result<ModelStatus> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let data_dir = &services.runtime.paths().data_dir;
        model_setup::status(
            services.runtime.models(),
            services.runtime.assembly().config(),
            services.meets_spec,
            fs4::available_space(data_dir).ok(),
        )
    })
    .await
}

/// 받기 시작. 진행은 `model-download` 이벤트로 오고, 끝나면 모델을 올린다. 받는 동안 다른 단계를 진행해도 된다.
#[tauri::command]
#[specta::specta]
pub async fn start_model_download(shell: State<'_, Shell>) -> Result<()> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || services.start_download()).await?
}

#[tauri::command]
#[specta::specta]
pub fn cancel_model_download(shell: State<'_, Shell>) -> Result<()> {
    services(&shell)?.cancel_download();
    Ok(())
}

// --- 단축키 연습·설정 -------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Type)]
pub struct PracticeInfo {
    /// handy-keys 표기(`right_option` 등). 녹음 단축키가 없으면 `None`.
    pub record_keys: Option<String>,
    /// `hybrid`, `push_to_talk`, `toggle`, `double_tap`.
    pub record_mode: String,
}

/// 단축키 연습 화면에 보일 녹음 단축키. 결과와 처리 시간은 `dictation-finished` 이벤트로 온다.
#[tauri::command]
#[specta::specta]
pub fn practice_info(shell: State<'_, Shell>) -> Result<PracticeInfo> {
    let assembly = services(&shell)?.runtime.assembly();
    let record = &assembly.config().config.hotkeys.record;
    Ok(PracticeInfo {
        record_keys: record.as_ref().and_then(|b| b.keys.clone()),
        record_mode: serde_json::to_value(record.as_ref().map(|b| b.mode).unwrap_or_default())
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default(),
    })
}

/// 설정 폴더를 다시 읽는다(파일 감시가 2초마다 하는 것을 바로). 파일·키 저장소를 읽는 동안 기다린다.
#[tauri::command]
#[specta::specta]
pub async fn reload_config(shell: State<'_, Shell>) -> Result<crate::events::ConfigReloaded> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || services.reload()).await
}

/// 설정 폴더를 파일 관리자로 연다(config.md: MVP 설정 UI 는 파일 열기·다시 읽기).
#[tauri::command]
#[specta::specta]
pub fn open_config_folder(shell: State<'_, Shell>) -> Result<()> {
    let dir = services(&shell)?.runtime.paths().config_dir.clone();
    let program = if cfg!(windows) { "explorer" } else { "open" };
    std::process::Command::new(program)
        .arg(&dir)
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

// --- 문제 해결 -------------------------------------------------------------------------------

/// 내용 디버그 모드 상태(logging.md 「내용 디버그 모드」). 바뀌면 `content-debug-status` 이벤트로도 온다.
#[tauri::command]
#[specta::specta]
pub fn content_debug_status(shell: State<'_, Shell>) -> Result<ContentDebugStatus> {
    Ok(services(&shell)?.content_debug())
}

/// 진단 zip 에 넣을 목록. 만들기 전에 보여 준다.
#[tauri::command]
#[specta::specta]
pub async fn diagnostics_preview(
    shell: State<'_, Shell>,
    include_content_logs: bool,
) -> Result<DiagnosticsPreview> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || diagnostics::preview(&services.diagnostics_input(include_content_logs)))
        .await?
}

/// 저장 위치를 대화 상자로 묻고 zip 을 만든 뒤 파일 관리자에서 보인다. 취소하면 `None`.
#[tauri::command]
#[specta::specta]
pub async fn export_diagnostics(
    shell: State<'_, Shell>,
    include_content_logs: bool,
) -> Result<Option<DiagnosticsExported>> {
    use tauri_plugin_dialog::DialogExt;
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        // 대화 상자를 기다리는 동안 메인 스레드를 막지 않게 블로킹 스레드에서 묻는다.
        let Some(chosen) = services
            .app
            .dialog()
            .file()
            .set_title("진단 정보 저장")
            .set_file_name(diagnostics::default_file_name(&jiff::Zoned::now()))
            .add_filter("zip", &["zip"])
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let target =
            diagnostics::SaveTarget::from_dialog(chosen.into_path().map_err(|e| e.to_string())?);
        let exported =
            diagnostics::export(&services.diagnostics_input(include_content_logs), &target)?;
        if let Err(error) = diagnostics::reveal(&target.path) {
            tracing::warn!(%error, "diagnostics file not revealed");
        }
        Ok(Some(exported))
    })
    .await?
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())
}
