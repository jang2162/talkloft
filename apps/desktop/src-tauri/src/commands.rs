//! 화면이 부르는 명령(tauri-specta 로 `ui/src/bindings.ts` 에 타입이 생긴다). 오류는 까닭 코드다([`CommandError`]).
//!
//! 받아쓴 텍스트는 기록 명령의 결과로 화면에 간다(기능). 명령 안에서 그 텍스트를 로그에 넣지 않는다.
//!
//! 파일·DB·키 저장소·마이크·단축키 스레드를 기다리는 명령은 `async` 로 두고 그 일을 [`blocking`] 으로 돌린다.
//! 동기 명령은 메인 스레드에서 돌아, 그동안 macOS 붙여넣기(메인 런 루프의 약속 클립보드)와 창 갱신이 멈춘다.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::content_debug::ContentDebugStatus;
use crate::diagnostics::{self, DiagnosticsExported, DiagnosticsPreview};
use crate::dictation::{
    EditPurpose, HeldRecordKey, PreviewChord, PreviewSubmit, PreviewSync, PreviewTarget,
    PreviewView,
};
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
            .unwrap_or_else(|| "앱이 아직 시작 중입니다".to_owned())
    })
}

/// 셸이 정한 화면 언어(D-70). 창은 처음 그리기 전에 이것을 읽고, 바뀌면 `UiLanguageChanged` 를 받는다.
#[tauri::command]
#[specta::specta]
pub fn ui_language() -> crate::ui_language::Lang {
    crate::ui_language::current()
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
            let picker = dialog
                .dialog()
                .file()
                .set_title(crate::ui_language::Text::PickImport.get(crate::ui_language::current()));
            let picked = if folder {
                picker.blocking_pick_folder().map(|p| vec![p])
            } else {
                picker
                    .add_filter(
                        crate::ui_language::Text::FilterSettings.get(crate::ui_language::current()),
                        &["yaml", "md"],
                    )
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

/// 알약의 「미리보기」: 이번 발화의 미리보기를 켜고 끈다. 단축키 `preview_once` 와 같은 일이다. `utterance_id` 는 알약이
/// 보던 녹음이고, 그 녹음이 이미 끝났으면 아무것도 하지 않는다.
///
/// 메인 스레드에서 돌면 다른 스레드가 먼저 보낸 알약 상태를 앞질러, 화면에 옛 상태가 나중에 닿는다. 그래서 `async` 다.
#[tauri::command]
#[specta::specta]
pub async fn pill_toggle_preview(shell: State<'_, Shell>, utterance_id: String) -> Result<()> {
    services(&shell)?
        .dictation
        .toggle_preview_this_time(Some(&utterance_id));
    Ok(())
}

/// 알약의 「완료」: 녹음을 끝내고 제출한다. 단축키 `finish_recording` 과 같은 일이다. `utterance_id` 는
/// [`pill_toggle_preview`] 와 같다. 마이크를 멈추므로 블로킹 스레드에서 돈다.
#[tauri::command]
#[specta::specta]
pub async fn pill_finish(shell: State<'_, Shell>, utterance_id: String) -> Result<()> {
    let at = tokio::time::Instant::now();
    let dictation = Arc::clone(&services(&shell)?.dictation);
    blocking(move || drop(dictation.finish_recording(at, Some(&utterance_id)))).await
}

// --- 미리보기 패널 (floating-ui.md 「미리보기 패널」) --------------------------------------

/// 패널 창이 뜰 때 지금 상태를 받는다(이벤트를 놓친 경우).
#[tauri::command]
#[specta::specta]
pub fn preview_panel_state(shell: State<'_, Shell>) -> Result<PreviewPanelState> {
    Ok(services(&shell)?.preview_panel.current())
}

/// 열린 미리보기의 글·위쪽 줄·트레이스 요약. 받아쓴 내용이라 로그에 남기지 않는다.
#[tauri::command]
#[specta::specta]
pub fn preview_view(shell: State<'_, Shell>) -> Result<PreviewView> {
    services(&shell)?
        .dictation
        .preview_view()
        .map_err(CommandError::of_preview)
}

/// 에디터가 바뀔 때마다 글의 사본을 받는다. 전역 `cancel` 과 앱 종료가 이것을 기록한다(D-92).
#[tauri::command]
#[specta::specta]
pub fn preview_sync(shell: State<'_, Shell>, sync: PreviewSync) -> Result<()> {
    services(&shell)?
        .dictation
        .preview_sync(sync)
        .map_err(CommandError::of_preview)
}

/// `⌘Enter`(`enter` 면 `⌘⇧Enter`): `sync` 의 글을 넣는다. 녹음을 시작한 앱이 더 이상 앞에 없으면 `ask_target` 을 돌려주고, 화면이 고른
/// `target` 으로 다시 부른다. 포커스 앱을 읽으므로 블로킹 스레드에서 돈다.
#[tauri::command]
#[specta::specta]
pub async fn preview_submit(
    shell: State<'_, Shell>,
    sync: PreviewSync,
    enter: bool,
    target: Option<PreviewTarget>,
) -> Result<PreviewSubmit> {
    let dictation = Arc::clone(&services(&shell)?.dictation);
    blocking(move || dictation.preview_submit(sync, enter, target))
        .await?
        .map_err(CommandError::of_preview)
}

/// 패널을 취소한다(`Esc`). 결과는 기록에 남고 `paste_last` 로 붙일 수 있다(D-52).
#[tauri::command]
#[specta::specta]
pub fn preview_cancel(shell: State<'_, Shell>) -> Result<()> {
    services(&shell)?
        .dictation
        .preview_cancel()
        .map_err(CommandError::of_preview)
}

/// 패널 안에서 도는 작업만 멈춘다(작업 중의 `Esc`). 작업이 이미 끝났으면 아무것도 하지 않고 패널은 남는다.
#[tauri::command]
#[specta::specta]
pub fn preview_stop(shell: State<'_, Shell>) -> Result<()> {
    services(&shell)?.dictation.preview_stop();
    Ok(())
}

/// `⌘1`~`⌘9`: 그 번호의 프로필로 전체를 다시 정리한다(D-61). 정리는 따로 돌고 「정리 중」 상태를 바로 돌려준다. 끝나면
/// `preview-panel-changed` 이벤트가 온다.
#[tauri::command]
#[specta::specta]
pub fn preview_reclean(shell: State<'_, Shell>, number: u32) -> Result<PreviewView> {
    services(&shell)?
        .dictation
        .preview_reclean(number)
        .map_err(CommandError::of_preview)
}

/// 패널의 글을 말로 고치는 녹음을 시작한다(D-92). 마이크를 열므로 블로킹 스레드에서 돈다.
#[tauri::command]
#[specta::specta]
pub async fn preview_voice_start(shell: State<'_, Shell>, purpose: EditPurpose) -> Result<()> {
    let dictation = Arc::clone(&services(&shell)?.dictation);
    blocking(move || dictation.preview_voice_start(purpose))
        .await?
        .map_err(CommandError::of_preview)
}

/// 패널이 녹음 단축키 `held` 를 누른 채 온 다른 키를 받았다. 그 단축키의 누름이 방금 시작한 녹음이 있으면 버린 뒤에 답한다.
#[tauri::command]
#[specta::specta]
pub async fn preview_chord(
    shell: State<'_, Shell>,
    held: Vec<HeldRecordKey>,
) -> Result<PreviewChord> {
    let dictation = Arc::clone(&services(&shell)?.dictation);
    Ok(dictation.preview_chord(held).await)
}

/// 그 녹음을 끝낸다.
#[tauri::command]
#[specta::specta]
pub fn preview_voice_stop(shell: State<'_, Shell>) -> Result<()> {
    services(&shell)?.dictation.preview_voice_stop();
    Ok(())
}

/// 실패한 음성 수정이 알아들은 말로 다시 한다. 다시 녹음하지 않는다.
#[tauri::command]
#[specta::specta]
pub fn preview_voice_retry(shell: State<'_, Shell>, purpose: EditPurpose) -> Result<()> {
    services(&shell)?
        .dictation
        .preview_voice_retry(purpose)
        .map_err(CommandError::of_preview)
}

/// 패널의 에디터에 포커스를 준 뒤 화면이 부른다. 웹뷰의 입력 문맥을 활성화해 첫 글자부터
/// 입력기가 조합하게 한다(실제 앱 확인 4회차, `preview_panel::input_context`). 키마다 켜는 패널 `sendEvent:` 와 함께
/// 확인된 동작이라 둘 다 둔다(판단 기록 6회차). 로그는 남기지 않는다.
#[tauri::command]
#[specta::specta]
pub fn preview_editor_focused(app: tauri::AppHandle) {
    crate::shell::preview_panel::activate_input_context(&app);
}

/// 패널의 키·조합 이벤트 한 줄(판단 기록 「결함 1 다시 재현」의 진단). 화면이 글자 키의
/// `key`·`code`·`key_code` 를 가려 보내고(`keyTrace`), 여기서도 한 번 더 가린다 — 받아쓴 글·편집한 글은 오지 않는다.
#[derive(Debug, Deserialize, Type)]
pub struct PreviewKeyTrace {
    event: String,
    key: String,
    code: String,
    is_composing: bool,
    key_code: u32,
    input_type: Option<String>,
    t_ms: f64,
    mode: String,
    decision: Option<String>,
}

/// 이름 있는 키(`Escape`·`Process`)만 남긴다. 글자 키의 `key` 는 글자 자체다.
fn named_key(key: &str) -> &str {
    let named = key.len() > 1
        && key.starts_with(|c: char| c.is_ascii_uppercase())
        && key.chars().all(|c| c.is_ascii_alphanumeric());
    if key.is_empty() || named {
        key
    } else {
        "<char>"
    }
}

/// 글자를 드러내지 않는 물리 키만 남긴다.
fn control_code(code: &str) -> &str {
    let control = code.is_empty()
        || code.starts_with("Arrow")
        || code.starts_with("Lang")
        || matches!(
            code,
            "Escape"
                | "Enter"
                | "NumpadEnter"
                | "Tab"
                | "Backspace"
                | "Delete"
                | "CapsLock"
                | "ShiftLeft"
                | "ShiftRight"
                | "MetaLeft"
                | "MetaRight"
                | "ControlLeft"
                | "ControlRight"
                | "AltLeft"
                | "AltRight"
        );
    if control { code } else { "<char>" }
}

/// 이름 있는 키의 keyCode 만 남기고 나머지는 0 으로 가린다. 글자 키의 keyCode 는 글자를 되살린다(영문 g 는 71).
/// 남기는 것은 `control_code` 가 남기는 물리 키(Backspace 8, Tab 9, Enter 13, Shift·Control·Alt 16~18, CapsLock 20,
/// 한/영·한자 21·25, Escape 27, 화살표 37~40, Delete 46, Meta 91~93)와 조합 중 229 다. 화면의 `keyTrace` 와 같은 목록이다.
fn control_key_code(key_code: u32) -> u32 {
    match key_code {
        8 | 9 | 13 | 16..=18 | 20 | 21 | 25 | 27 | 37..=40 | 46 | 91..=93 | 229 => key_code,
        _ => 0,
    }
}

/// 진단 한 줄을 남긴다. 로그 수준이 debug 이상일 때(`TALKLOFT_LOG` 또는 설정의 로그 수준)만 로그에 나온다.
#[tauri::command]
#[specta::specta]
pub async fn preview_key_trace(trace: PreviewKeyTrace) {
    tracing::debug!(
        event = %trace.event,
        key = named_key(&trace.key),
        code = control_code(&trace.code),
        is_composing = trace.is_composing,
        key_code = control_key_code(trace.key_code),
        input_type = trace.input_type.as_deref().unwrap_or("-"),
        t_ms = trace.t_ms,
        mode = %trace.mode,
        decision = trace.decision.as_deref().unwrap_or("-"),
        "preview key trace"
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

/// 기록 화면의 검색·필터 칩·드롭다운(storage.md 「수정을 어떻게 수집하나」). 검색어는 받아쓴 내용과 같이 다루고 로그에
/// 남기지 않는다(`HistoryFilter` 의 `Debug` 는 길이만).
#[tauri::command]
#[specta::specta]
pub async fn search_history(
    shell: State<'_, Shell>,
    filter: history::HistoryFilter,
    limit: u32,
) -> Result<Vec<HistoryItem>> {
    let store = Arc::clone(services(&shell)?.runtime.store());
    let now = talkloft_store::UnixMillis::from_system_time(std::time::SystemTime::now());
    blocking(move || history::with_store(&store, |s| history::search(s, filter, limit, now)))
        .await?
        .map_err(CommandError::of_history)
}

/// 내비 「기록」 배지와 필터 칩의 「주의 필요」 수(최근 168시간). 받아쓰기가 끝나면(`dictation-finished`) 화면이 다시 부른다.
#[tauri::command]
#[specta::specta]
pub async fn attention_count(shell: State<'_, Shell>) -> Result<u32> {
    let store = Arc::clone(services(&shell)?.runtime.store());
    let now = talkloft_store::UnixMillis::from_system_time(std::time::SystemTime::now());
    blocking(move || history::with_store(&store, |s| s.attention_count(now)))
        .await?
        .map_err(|e| CommandError::of_history(history::HistoryError::Store(e)))
}

/// 기록 화면 앱·프로필 드롭다운에 올릴 값.
#[tauri::command]
#[specta::specta]
pub async fn history_keys(shell: State<'_, Shell>) -> Result<history::HistoryKeysView> {
    let store = Arc::clone(services(&shell)?.runtime.store());
    blocking(move || history::with_store(&store, history::keys))
        .await?
        .map_err(CommandError::of_history)
}

/// 「사전」 화면의 규칙별 최근 30일 적용 횟수(지금 설정의 규칙 순서, 0회 포함). 수와 규칙 `match` 만 싣는다.
#[tauri::command]
#[specta::specta]
pub async fn dictionary_rule_hits(
    shell: State<'_, Shell>,
) -> Result<Vec<crate::stats::RuleHitsView>> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let loaded = services
            .runtime
            .stored_settings()
            .map_err(CommandError::of_settings_read)?;
        let store = Arc::clone(services.runtime.store());
        history::with_store(&store, |s| {
            crate::stats::rule_hits_from_store(s, &loaded.set)
        })
        .map_err(CommandError::of_stats)
    })
    .await?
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

/// 기록 화면 줄 끝 「복사」. 기록 DB 에서 그 줄의 보이는 결과를 읽어 클립보드 기록 제외 표시와 함께 올린다
/// (text-insertion.md 「클립보드 기록 제외」). 받아쓴 내용은 화면에서 다시 건너오지 않는다 — 화면은 ID 만 보낸다.
#[tauri::command]
#[specta::specta]
pub async fn copy_history_result(shell: State<'_, Shell>, id: String) -> Result<()> {
    let services = services(&shell)?;
    let store = Arc::clone(services.runtime.store());
    let dictation = Arc::clone(&services.dictation);
    blocking(move || {
        // 저장소 잠금은 읽는 동안만 쥔다. 올리기는 앞 붙여넣기 거래를 기다릴 수 있다(수 초).
        let text = history::with_store(&store, |s| history::shown_text(s, &id))
            .map_err(CommandError::of_history)?;
        dictation
            .copy_to_clipboard(text.expose())
            .map_err(|error| CommandError::Clipboard.logged(error))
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

/// 음량 확인을 시작한다. 값은 `audio-levels` 이벤트로 온다. 받아쓰기 녹음 중에는 열지 않는다. 플레이그라운드 녹음은 멈춘다.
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
        // 잠금을 잡은 뒤 다시 본다. 위 확인과 잠금 사이에 녹음이 시작됐으면 그 녹음의 닫기(`SystemRecorder::start`)는
        // 이미 지나갔다. 녹음이 마이크를 연 뒤 `recording` 을 세우기 전의 짧은 틈은 남는다 — 그때 연 것은 화면이
        // `pill-state` 녹음을 받고 닫는다.
        if services.dictation.is_recording() {
            return Err(CommandError::DictationBusy);
        }
        // 나중에 연 쪽이 이긴다: 플레이그라운드 녹음이 돌고 있으면 멈춰 버린다(화면에 알린다). 같은 마이크를 둘이 열지 않는다.
        services.playground_mic.level_preview_started();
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
    blocking(move || crate::shell::preview::close(&services.preview)).await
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

/// `stt.default` 모델 받기 시작. 진행은 `model-download` 이벤트로 오고, 끝나면 모델을 올린다. 받는 동안 다른 단계를
/// 진행해도 된다. `busy_is_error` 면 다른 파일을 받는 중일 때 `model_download_busy` 다 — 기본 설정의 모델 카드는 그
/// 카드 아래에 진행을 보이므로, 다른 파일의 진행을 그 카드의 것으로 보이면 안 된다(이벤트에 파일 이름이 없다).
#[tauri::command]
#[specta::specta]
pub async fn start_model_download(shell: State<'_, Shell>, busy_is_error: bool) -> Result<()> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || services.start_download(busy_is_error)).await?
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
            .set_title(crate::ui_language::Text::SaveDiagnostics.get(crate::ui_language::current()))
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

#[cfg(test)]
mod tests {
    use super::{control_code, control_key_code, named_key};

    /// 진단 로그는 글자 키를 남기지 않는다(규칙 3). 화면이 가리지 못해도 여기서 가린다.
    #[test]
    fn key_trace_masks_character_keys() {
        for key in ["Escape", "Process", "Enter", "ArrowUp", "Unidentified", ""] {
            assert_eq!(named_key(key), key);
        }
        for key in ["g", "ㅎ", "하", " ", "G", "😀", "<char>"] {
            assert_eq!(named_key(key), "<char>", "{key}");
        }
        for code in ["Escape", "Enter", "ArrowDown", "ShiftLeft", "Lang1", ""] {
            assert_eq!(control_code(code), code);
        }
        for code in ["KeyG", "KeyK", "Digit1", "Space", "Comma", "Numpad1"] {
            assert_eq!(control_code(code), "<char>", "{code}");
        }
        // keyCode 도 글자를 되살린다(영문 g·a 는 71·65). 이름 있는 키의 keyCode 만 남긴다.
        for key_code in [229, 27, 13, 9, 8, 46, 16, 17, 18, 20, 91, 93, 37, 40, 0] {
            assert_eq!(control_key_code(key_code), key_code);
        }
        for key_code in [71, 65, 32, 49, 188] {
            assert_eq!(control_key_code(key_code), 0, "{key_code}");
        }
    }
}
