//! 화면이 부르는 명령(tauri-specta 로 `ui/src/bindings.ts` 에 타입이 생긴다). 오류는 까닭 코드다([`CommandError`]).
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
use crate::dictation::{PreviewOp, PreviewSubmit, PreviewTarget, PreviewView};
use crate::events::{EditSource, PillState, PreviewPanelState};
use crate::history::{self, HistoryDetail, HistoryItem};
use crate::model_setup::{self, ModelStatus};
use crate::onboarding::picks::{self, OnboardingPick, PickOutcome};
use crate::onboarding::{OnboardingState, StepStatus};
use crate::readiness::{self as ready, OnboardingStep, Readiness};
use crate::settings_db::{ImportFailed, SettingsUnreadable};
use crate::shell::key_capture::RecordedHotkey;
use crate::shell::preview::LevelPreview;
use crate::shell::{Services, Shell, lock};

mod error;

pub use error::{CommandError, CommandResult};

type Result<T> = CommandResult<T>;

pub(crate) fn services<'a>(shell: &'a State<'_, Shell>) -> Result<&'a Arc<Services>> {
    shell.services()
}

/// 시작에 실패했으면 그 이유. 정상이거나 설정 DB를 읽지 못한 것이면(그때는 [`settings_unreadable`]) `None`.
#[tauri::command]
#[specta::specta]
pub fn startup_error(shell: State<'_, Shell>) -> Option<String> {
    (shell.services.get().is_none() && shell.recovery.get().is_none()).then(|| {
        lock(&shell.startup_error)
            .clone()
            .unwrap_or_else(|| "앱이 아직 시작 중이다".to_owned())
    })
}

/// 준비 상태. 설정 DB를 읽지 못해 받아쓰기를 시작하지 않았으면 할 일 「설정을 읽지 못함」 하나다.
#[tauri::command]
#[specta::specta]
pub async fn readiness(shell: State<'_, Shell>) -> Result<Readiness> {
    if let Some(recovery) = shell.recovery.get() {
        return Ok(ready::settings_unreadable(&recovery.unreadable.label));
    }
    let services = Arc::clone(services(&shell)?);
    blocking(move || services.readiness()).await
}

// --- 설정 DB를 읽지 못함 (config.md 「시작할 때 설정 DB를 읽지 못하면」) -----------------

/// 시작할 때 설정 DB를 읽지 못했으면 그 사유. 정상으로 떴으면 `None`.
#[tauri::command]
#[specta::specta]
pub fn settings_unreadable(shell: State<'_, Shell>) -> Option<SettingsUnreadable> {
    shell.recovery.get().map(|r| r.unreadable.clone())
}

/// 「기본값으로 초기화」: 원래 설정 DB를 `settings.db.unreadable-…` 로 옮겨 남기고 새로 만든 뒤 앱을 다시 시작한다.
#[tauri::command]
#[specta::specta]
pub async fn reset_settings(app: tauri::AppHandle, shell: State<'_, Shell>) -> Result<()> {
    let recovery = shell
        .recovery
        .get()
        .cloned()
        .ok_or(CommandError::NotRecovering)?;
    blocking(move || recovery.reset())
        .await?
        .map_err(CommandError::of_settings_reset)?;
    app.request_restart();
    Ok(())
}

/// 「YAML 가져오기」: 몫 파일(`folder` 면 그 파일들이 든 폴더)을 고르게 하고, 먼저 검증해 통과하면 원래 설정 DB를 옮겨
/// 남긴 뒤 새로 만들어 넣고 앱을 다시 시작한다. 검증에 실패하면 아무것도 옮기지 않고 오류 위치를 돌려준다. 고르지 않으면
/// `Ok(None)`.
#[tauri::command]
#[specta::specta]
pub async fn import_settings(
    app: tauri::AppHandle,
    shell: State<'_, Shell>,
    folder: bool,
) -> Result<Option<ImportFailed>> {
    use tauri_plugin_dialog::DialogExt;
    let recovery = shell
        .recovery
        .get()
        .cloned()
        .ok_or(CommandError::NotRecovering)?;
    let dialog = app.clone();
    let outcome = blocking(
        move || -> Result<Option<std::result::Result<_, ImportFailed>>> {
            let picker = dialog.dialog().file().set_title("가져올 설정");
            let picked = if folder {
                picker.blocking_pick_folder().map(|p| vec![p])
            } else {
                picker
                    .add_filter("talkloft 설정", &["yaml", "md"])
                    .blocking_pick_files()
            };
            let Some(picked) = picked else {
                return Ok(None);
            };
            let paths = picked
                .into_iter()
                .map(|p| {
                    p.into_path()
                        .map_err(|e| CommandError::PickedPath.logged(e))
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(Some(recovery.import(&paths)))
        },
    )
    .await??;
    match outcome {
        None => Ok(None),
        Some(Ok(_)) => {
            app.request_restart();
            Ok(None)
        }
        Some(Err(failed)) => Ok(Some(failed)),
    }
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

// --- 미리보기 패널 (floating-ui.md 「미리보기 패널」) --------------------------------------

/// 패널 창이 뜰 때 지금 상태를 받는다(이벤트를 놓친 경우).
#[tauri::command]
#[specta::specta]
pub fn preview_panel_state(shell: State<'_, Shell>) -> Result<PreviewPanelState> {
    Ok(services(&shell)?.preview_panel.current())
}

/// 열린 미리보기의 조각·위쪽 줄·트레이스 요약. 받아쓴 내용이라 로그에 남기지 않는다.
#[tauri::command]
#[specta::specta]
pub fn preview_view(shell: State<'_, Shell>) -> Result<PreviewView> {
    services(&shell)?
        .dictation
        .preview_view()
        .map_err(CommandError::of_preview)
}

/// 조각 고치기·원문으로·지우기·전체 편집. 바뀐 상태를 돌려준다.
#[tauri::command]
#[specta::specta]
pub fn preview_apply(shell: State<'_, Shell>, op: PreviewOp) -> Result<PreviewView> {
    services(&shell)?
        .dictation
        .preview_apply(&op)
        .map_err(CommandError::of_preview)
}

/// `Enter`(`enter` 면 `⌘Enter`). 녹음을 시작한 앱이 더 이상 앞에 없으면 `ask_target` 을 돌려주고, 화면이 고른
/// `target` 으로 다시 부른다. 포커스 앱을 읽으므로 블로킹 스레드에서 돈다.
#[tauri::command]
#[specta::specta]
pub async fn preview_submit(
    shell: State<'_, Shell>,
    enter: bool,
    target: Option<PreviewTarget>,
) -> Result<PreviewSubmit> {
    let dictation = Arc::clone(&services(&shell)?.dictation);
    blocking(move || dictation.preview_submit(enter, target))
        .await?
        .map_err(CommandError::of_preview)
}

/// `Esc`. 결과는 기록에 남고 `paste_last` 로 붙일 수 있다(D-52).
#[tauri::command]
#[specta::specta]
pub fn preview_cancel(shell: State<'_, Shell>) -> Result<()> {
    services(&shell)?
        .dictation
        .preview_cancel()
        .map_err(CommandError::of_preview)
}

/// 패널 화면(JS)이 본 포커스·키 상태(실제 앱 확인 3회차 진단, `ui/src/preview/diag.ts`). 받아쓴 내용·키 글자는 없다 —
/// 키는 물리 키 이름(`event.code`)만, 그것도 편집 칸 밖에서만 싣는다(규칙 3). 원인이 정해지면 이 명령과 함께 걷어 낸다.
#[derive(Clone, Debug, serde::Deserialize, Type)]
pub struct PreviewDiag {
    /// `opened`(조각을 받아 그린 뒤)·`focused`(루트에 포커스를 준 뒤)·`key`(키를 받은 직후).
    pub moment: PreviewDiagMoment,
    pub has_focus: bool,
    /// `document.activeElement` 의 태그 이름(소문자). 없으면 `none`.
    pub active_tag: String,
    /// 그 요소의 `role` 또는 클래스 첫 낱말(예: `preview`). 없으면 `None`.
    pub active_role: Option<String>,
    /// 포커스가 패널 루트 안에 있는가.
    pub active_in_root: bool,
    /// `document.visibilityState`.
    pub visibility: String,
    /// 이번에 연 뒤 `window` 에 온 `keydown` 수.
    pub window_keydowns: u32,
    /// 그 가운데 대상이 패널 루트 안인 것의 수(루트에 단 리스너라면 받았을 수).
    pub root_keydowns: u32,
    /// 그 가운데 패널 조작으로 처리한 수.
    pub handled_keydowns: u32,
    /// 마지막 `keydown` 의 `event.code`(편집 칸 안이면 `None`).
    pub last_code: Option<String>,
    /// 아래는 4회차(편집 칸 입력기). 모두 이번에 연 뒤의 수이고 글자는 없다.
    /// 대상이 편집 칸(`textarea`·`input`)인 `keydown` 수.
    pub editor_keydowns: u32,
    /// 그 가운데 ⌘ 또는 Ctrl 이 눌린 것(눌린 채 남은 수정 키면 글자가 들어가지 않는다).
    pub editor_modifier_keydowns: u32,
    /// 그 가운데 처리가 끝난 뒤 `defaultPrevented` 인 것(우리 처리기가 막았으면 글자가 들어가지 않는다).
    pub editor_prevented_keydowns: u32,
    /// `isComposing` 인 `keydown` 수.
    pub composing_keydowns: u32,
    /// `keyCode === 229`(입력기가 받은 키)인 `keydown` 수.
    pub ime_keydowns: u32,
    pub composition_starts: u32,
    pub composition_updates: u32,
    pub composition_ends: u32,
    /// `beforeinput` 의 `inputType` 별 수: `insertText`, `insertCompositionText`, 그 밖.
    pub insert_text_inputs: u32,
    pub composition_text_inputs: u32,
    pub other_inputs: u32,
    /// `input` 이벤트 수(편집 칸 값이 실제로 바뀐 수).
    pub input_events: u32,
}

#[derive(Clone, Copy, Debug, serde::Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PreviewDiagMoment {
    Opened,
    Focused,
    Key,
    /// 편집 칸(조각 고치기·전체 편집)을 열고 포커스를 준 뒤. 네이티브가 웹뷰 입력 문맥을 활성화하고 상태를 적는다.
    EditorFocused,
}

/// 진단 줄 하나에 실을 짧은 이름. 화면이 보낸 문자열이 길게 로그에 남지 않게 자른다.
fn short(text: &str) -> &str {
    text.get(..text.len().min(32)).unwrap_or("?")
}

/// 패널 화면의 포커스·키 진단을 앱 로그에 한 줄로 남긴다(`preview page diag`).
///
/// 편집 칸이 열렸다고(`editor_focused`) 알리면 웹뷰의 입력 문맥을 활성화하고(4회차 고침,
/// `preview_panel::input_context`), 편집 칸에서 온 키면 입력기 상태만 적는다(`preview input context`). 진단을 걷어 낼
/// 때 활성화 호출은 남긴다 — 키마다 부르는 쪽(패널 `sendEvent:`)이 본 고침이고 이것은 편집 칸을 열자마자 한 번 더
/// 부르는 것이다.
#[tauri::command]
#[specta::specta]
pub fn preview_diag(app: tauri::AppHandle, diag: PreviewDiag) {
    let in_editor = matches!(diag.active_tag.as_str(), "textarea" | "input");
    match diag.moment {
        PreviewDiagMoment::EditorFocused => {
            crate::shell::preview_panel::check_input_context(&app, "editor_focused", true);
        }
        PreviewDiagMoment::Key if in_editor => {
            crate::shell::preview_panel::check_input_context(&app, "editor_key", false);
        }
        _ => {}
    }
    tracing::info!(
        moment = ?diag.moment,
        has_focus = diag.has_focus,
        active_tag = short(&diag.active_tag),
        active_role = ?diag.active_role.as_deref().map(short),
        active_in_root = diag.active_in_root,
        visibility = short(&diag.visibility),
        window_keydowns = diag.window_keydowns,
        root_keydowns = diag.root_keydowns,
        handled_keydowns = diag.handled_keydowns,
        last_code = ?diag.last_code.as_deref().map(short),
        editor_keydowns = diag.editor_keydowns,
        editor_modifier_keydowns = diag.editor_modifier_keydowns,
        editor_prevented_keydowns = diag.editor_prevented_keydowns,
        composing_keydowns = diag.composing_keydowns,
        ime_keydowns = diag.ime_keydowns,
        composition_starts = diag.composition_starts,
        composition_updates = diag.composition_updates,
        composition_ends = diag.composition_ends,
        insert_text_inputs = diag.insert_text_inputs,
        composition_text_inputs = diag.composition_text_inputs,
        other_inputs = diag.other_inputs,
        input_events = diag.input_events,
        "preview page diag"
    );
}

// --- 기록 ---------------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn recent_history(shell: State<'_, Shell>, limit: u32) -> Result<Vec<HistoryItem>> {
    let store = Arc::clone(services(&shell)?.runtime.store());
    blocking(move || history::with_store(&store, |s| history::recent(s, limit.min(500))))
        .await?
        .map_err(CommandError::of_history)
}

/// 한 앱·프로필의 최근 발화(통계 「앱·프로필별」 표의 한 줄에서 간다). `None` 은 그 열이 비어 있는 발화다.
#[tauri::command]
#[specta::specta]
pub async fn filtered_history(
    shell: State<'_, Shell>,
    app_id: Option<String>,
    profile_id: Option<String>,
    limit: u32,
) -> Result<Vec<HistoryItem>> {
    let store = Arc::clone(services(&shell)?.runtime.store());
    blocking(move || {
        history::with_store(&store, |s| {
            history::recent_of(s, app_id.as_deref(), profile_id.as_deref(), limit.min(500))
        })
    })
    .await?
    .map_err(CommandError::of_history)
}

/// 「통계」 탭의 보고서(`talkloft stats --json` 과 같은 JSON 문자열). 빈 문자열 필터는 거르지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn stats_report(
    shell: State<'_, Shell>,
    range: crate::stats::StatsRange,
    profile: Option<String>,
    app: Option<String>,
) -> Result<String> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let loaded = services
            .runtime
            .stored_settings()
            .map_err(CommandError::of_settings_read)?;
        let store = Arc::clone(services.runtime.store());
        history::with_store(&store, |s| {
            crate::stats::report_from_store(s, &loaded.set, &range, profile, app)
        })
        .map_err(CommandError::of_stats)
    })
    .await?
}

#[tauri::command]
#[specta::specta]
pub async fn history_detail(shell: State<'_, Shell>, id: String) -> Result<Option<HistoryDetail>> {
    let store = Arc::clone(services(&shell)?.runtime.store());
    blocking(move || history::with_store(&store, |s| history::detail(s, &id)))
        .await?
        .map_err(CommandError::of_history)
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
    .map_err(CommandError::of_history)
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
        .map_err(|e| CommandError::OnboardingFile.logged(e))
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
    .map_err(|e| CommandError::OnboardingFile.logged(e))
}

/// 안내에서 고른 값(3단계 입력 장치, 4단계 저사양 모델, 5단계 녹음 단축키, 6단계 정리 방식)을 쓰기 경로로 저장한다.
/// 지금 값과 같으면 쓰지 않는다 — 「설정 도우미 다시 실행」은 바꾼 항목만 저장한다(onboarding.md 「준비 상태와 다시 실행」).
#[tauri::command]
#[specta::specta]
pub async fn save_onboarding_pick(
    shell: State<'_, Shell>,
    pick: OnboardingPick,
) -> Result<PickOutcome> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let current = services
            .runtime
            .stored_settings()
            .map_err(CommandError::of_settings_read)?
            .set;
        picks::save(&pick, &current, services.platform, |edit| {
            services.write_settings(edit)
        })
    })
    .await?
}

/// 「설정 도우미 다시 실행」. 설정은 건드리지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn restart_onboarding(shell: State<'_, Shell>) -> Result<OnboardingState> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || services.onboarding.restart())
        .await?
        .map_err(|e| CommandError::OnboardingFile.logged(e))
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

/// 권한 상태를 읽기만 한다. 요청 창은 띄우지 않는다(마이크는 [`request_microphone`]).
#[tauri::command]
#[specta::specta]
pub fn permission_status() -> Permissions {
    let status = talkloft_platform::check_permissions();
    Permissions {
        accessibility: permission(status.accessibility),
        microphone: permission(status.microphone),
    }
}

/// 마이크를 아직 묻지 않았으면 시스템 요청 창으로 묻고 답을 돌려준다. 이미 정해졌으면 지금 상태다. 사람이 고를 때까지
/// 기다리고, 시간 제한(`MICROPHONE_REQUEST_TIMEOUT`)을 넘으면 지금 상태를 다시 읽어 돌려준다. 첫 실행 안내의
/// 「권한 요청」과 그 단계를 건너뛰고 온 음량 확인에서만 부른다(talkloft-platform `permissions` 머리 주석).
#[tauri::command]
#[specta::specta]
pub async fn request_microphone() -> Result<Permission> {
    blocking(|| permission(talkloft_platform::permissions::request_microphone())).await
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
    .map_err(|e| CommandError::OpenSystemSettings.logged(e))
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
        .map_err(|e| CommandError::InputDevices.logged(e))?;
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
            return Err(CommandError::DictationBusy);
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

/// 누른 키를 하나 기록해 설정 표기로 돌려준다(onboarding.md 「단축키 연습」: 누른 키를 그대로 기록). 저장하지 않는다 —
/// 부른 화면이 자기 쓰기 경로 길로 저장한다. 기록하는 동안 전역 단축키는 풀려 있다.
#[tauri::command]
#[specta::specta]
pub async fn record_hotkey(shell: State<'_, Shell>) -> Result<RecordedHotkey> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || services.record_hotkey()).await?
}

/// 기록 중인 [`record_hotkey`] 를 멈춘다(결과는 `cancelled`).
#[tauri::command]
#[specta::specta]
pub fn cancel_hotkey_recording(shell: State<'_, Shell>) -> Result<()> {
    services(&shell)?.key_capture.cancel();
    Ok(())
}

// --- 문제 해결 -------------------------------------------------------------------------------

/// 내용 디버그 모드 상태(logging.md 「내용 디버그 모드」). 바뀌면 `content-debug-status` 이벤트로도 온다.
#[tauri::command]
#[specta::specta]
pub fn content_debug_status(shell: State<'_, Shell>) -> Result<ContentDebugStatus> {
    Ok(services(&shell)?.content_debug())
}

/// 진단 zip 의 입력. 설정 DB를 읽지 못한 채 떠 있어도 만든다(그 화면의 선택지 셋 중 하나다).
fn diagnostics_source(shell: &State<'_, Shell>) -> Result<DiagnosticsSource> {
    if let Some(recovery) = shell.recovery.get() {
        return Ok(DiagnosticsSource::Recovery(recovery.clone()));
    }
    Ok(DiagnosticsSource::Services(Arc::clone(services(shell)?)))
}

enum DiagnosticsSource {
    Services(Arc<Services>),
    Recovery(crate::settings_db::Recovery),
}

impl DiagnosticsSource {
    fn input(&self, include_content_logs: bool) -> talkloft_runtime::logging::DiagnosticsInput {
        match self {
            Self::Services(services) => services.diagnostics_input(include_content_logs),
            Self::Recovery(recovery) => recovery.diagnostics_input(
                diagnostics::app_lines(&crate::shell::app_facts_without_hotkeys()),
                include_content_logs,
                jiff::Zoned::now().date(),
            ),
        }
    }

    fn app(&self) -> Option<&tauri::AppHandle> {
        match self {
            Self::Services(services) => Some(&services.app),
            Self::Recovery(_) => None,
        }
    }
}

/// 진단 zip 에 넣을 목록. 만들기 전에 보여 준다.
#[tauri::command]
#[specta::specta]
pub async fn diagnostics_preview(
    shell: State<'_, Shell>,
    include_content_logs: bool,
) -> Result<DiagnosticsPreview> {
    let source = diagnostics_source(&shell)?;
    blocking(move || diagnostics::preview(&source.input(include_content_logs))).await?
}

/// 저장 위치를 대화 상자로 묻고 zip 을 만든 뒤 파일 관리자에서 보인다. 취소하면 `None`.
#[tauri::command]
#[specta::specta]
pub async fn export_diagnostics(
    app: tauri::AppHandle,
    shell: State<'_, Shell>,
    include_content_logs: bool,
) -> Result<Option<DiagnosticsExported>> {
    use tauri_plugin_dialog::DialogExt;
    let source = diagnostics_source(&shell)?;
    blocking(move || {
        let app = source.app().unwrap_or(&app);
        // 대화 상자를 기다리는 동안 메인 스레드를 막지 않게 블로킹 스레드에서 묻는다.
        let Some(chosen) = app
            .dialog()
            .file()
            .set_title("진단 정보 저장")
            .set_file_name(diagnostics::default_file_name(&jiff::Zoned::now()))
            .add_filter("zip", &["zip"])
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let target = diagnostics::SaveTarget::from_dialog(
            chosen
                .into_path()
                .map_err(|e| CommandError::PickedPath.logged(e))?,
        );
        let exported = diagnostics::export(&source.input(include_content_logs), &target)?;
        if let Err(error) = diagnostics::reveal(&target.path) {
            tracing::warn!(%error, "diagnostics file not revealed");
        }
        Ok(Some(exported))
    })
    .await?
}

pub(crate) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| CommandError::Internal.logged(e))
}
