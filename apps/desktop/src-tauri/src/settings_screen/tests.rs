use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use secrecy::SecretString;
use serde_json::json;
use talkloft_config::settings::PartValue;
use talkloft_engine::supervisor::SupervisorOptions;
use talkloft_runtime::logging::{self, LogKind, LogOptions, SystemClock};
use talkloft_runtime::secrets::MemorySecretStore;
use talkloft_runtime::{Paths, Runtime, RuntimeOptions, SettingsSource};

use super::*;
use crate::content_debug;
use crate::model_setup::ModelDownload;

fn start(root: &Path) -> Runtime {
    start_with(root, Arc::new(MemorySecretStore::new()))
}

fn start_with(root: &Path, keys: Arc<MemorySecretStore>) -> Runtime {
    let options = RuntimeOptions {
        paths: Paths::new(root.join("data")),
        platform: Platform::MacOs,
        secrets: Secrets::new(keys, |_| None::<OsString>),
        resource_dir: None,
        engine: SupervisorOptions::default(),
        settings: SettingsSource::Database,
    };
    Runtime::start(options).unwrap().0
}

fn stored(runtime: &Runtime) -> Settings {
    runtime.stored_settings().unwrap().settings
}

fn view(runtime: &Runtime) -> ScreenView {
    screen_view(&runtime.stored_settings().unwrap())
}

fn keys(runtime: &Runtime) -> Vec<ApiKeyView> {
    api_key_status(&runtime.stored_settings().unwrap().set, runtime.secrets())
}

/// 화면의 「칸 하나 바꾸기」와 같은 길: 바꿀 것을 만들고 쓰기 경로(`Edit::Screen`, 가져온 팩 지우기는 기록하는 길)로 쓴다.
fn edit(runtime: &Runtime, edit: ScreenEdit) -> Saved {
    let loaded = runtime.stored_settings().unwrap();
    let change = match change_for(&edit, &loaded, Platform::MacOs) {
        Ok(change) => change,
        Err(errors) => return Saved::Rejected { errors },
    };
    save(
        |e| runtime.write_settings(e),
        language::edit_for(change),
        || Ok(view(runtime)),
    )
    .unwrap()
}

fn saved(result: Saved) -> (ScreenView, Vec<String>) {
    match result {
        Saved::Saved { view, warnings } => (*view, warnings),
        Saved::Rejected { errors } => panic!("저장하지 않았다: {errors:?}"),
    }
}

fn rejected_errors(result: Saved) -> Vec<FieldError> {
    match result {
        Saved::Rejected { errors } => errors,
        Saved::Saved { .. } => panic!("저장했다"),
    }
}

/// 거부 이유를 「몫: 키 경로: 이유」 한 줄씩. 구조는 `rejections_are_structured_by_part_key_path_and_message` 가 본다.
fn rejected(result: Saved) -> Vec<String> {
    rejected_errors(result)
        .into_iter()
        .map(|e| format!("{}: {}: {}", e.part, e.path, e.message))
        .collect()
}

fn config_at<'a>(settings: &'a Settings, dotted: &str) -> Option<&'a Value> {
    let mut parts = dotted.split('.');
    let mut value = settings.config.get(parts.next()?)?;
    for part in parts {
        value = value.get(part)?;
    }
    Some(value)
}

/// `before` 에서 `dotted` 키 하나만 `value` 로(또는 지워) 바꾼 기기 설정.
fn with_key(before: &Settings, dotted: &str, value: Option<Value>) -> Settings {
    let mut expected = before.clone();
    let path = KeyPath::parse(dotted);
    let change = match value {
        Some(value) => Change::SetKey { path, value },
        None => Change::RemoveKey { path },
    };
    expected.apply(&change).unwrap();
    expected
}

fn field(view: &ScreenView, action: HotkeyName) -> &HotkeyField {
    view.hotkeys.iter().find(|h| h.action == action).unwrap()
}

// --- 칸 하나 = 키 하나 (config.md 「1단계 설정 화면」 「쓰기 경로」) ----------------------------------

#[test]
fn changing_one_field_writes_only_that_key() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);

    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::SetInputDevice {
            name: "USB 마이크".into(),
        },
    ));

    assert_eq!(
        stored(&runtime),
        with_key(&before, "audio.input_device", Some(json!("USB 마이크"))),
        "그 키 하나만 바뀐다(다른 몫·다른 키는 그대로)"
    );
    assert_eq!(view.input_device.value, "USB 마이크");
    assert_eq!(view.input_device.origin, Origin::Stored);
    // 실행 중 설정도 바로 바뀐다(다음 발화부터).
    assert_eq!(
        runtime.assembly().config().config.audio.input_device,
        "USB 마이크"
    );
    // 화면 쓰기는 변경 기록을 남기지 않는다.
    assert!(runtime.settings_changes(10).unwrap().is_empty());
}

/// 「녹음 중 미디어」(D-89): 고른 값 하나만 쓰고, 「기본값으로」는 키를 지워 `keep` 으로 돌아온다. 동작하지 않는 OS 에서는
/// 화면 값이 없다(칸을 보이지 않는다).
#[test]
fn media_during_recording_is_one_key_and_resets_to_keep() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    let shown = |value, origin| {
        talkloft_platform::media::SUPPORTED.then_some(MediaSetting { value, origin })
    };
    assert_eq!(
        view(&runtime).media_during_recording,
        shown(MediaMode::Keep, Origin::Default)
    );
    for (mode, key, value) in [
        (MediaMode::Pause, "pause", MediaDuringRecording::Pause),
        (
            MediaMode::LowerVolume,
            "lower_volume",
            MediaDuringRecording::LowerVolume,
        ),
        (MediaMode::Keep, "keep", MediaDuringRecording::Keep),
    ] {
        let (view, _) = saved(edit(&runtime, ScreenEdit::SetMediaDuringRecording { mode }));
        assert_eq!(
            stored(&runtime),
            with_key(&before, "audio.media_during_recording", Some(json!(key)))
        );
        assert_eq!(view.media_during_recording, shown(mode, Origin::Stored));
        let config = runtime.assembly();
        assert_eq!(config.config().config.audio.media_during_recording, value);
    }
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::Reset {
            field: ScreenField::MediaDuringRecording,
        },
    ));
    assert_eq!(
        stored(&runtime),
        with_key(&before, "audio.media_during_recording", None)
    );
    assert_eq!(
        view.media_during_recording,
        shown(MediaMode::Keep, Origin::Default)
    );
}

/// 칸 옆에 보일 검증 오류는 몫·키 경로·이유로 나뉜다(첫 실행 안내와 같은 타입). 쓰기 전에 거른 것도, 설정 전체 검증이
/// 거부한 것도 같다. 경고는 거부 이유가 아니라 싣지 않는다.
#[test]
fn rejections_are_structured_by_part_key_path_and_message() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());

    let errors = rejected_errors(edit(
        &runtime,
        ScreenEdit::SetHotkey {
            action: HotkeyName::PasteLast,
            keys: "ctrl+없는키".into(),
        },
    ));
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].part, "config");
    assert_eq!(errors[0].path, "hotkeys.paste_last");
    assert!(!errors[0].message.is_empty());
    assert!(
        !errors[0].message.contains("hotkeys.paste_last"),
        "{errors:?}"
    );

    // 설정 전체 검증(단축키 겹침)의 진단도 몫과 키 경로가 따로 온다.
    let errors = rejected_errors(edit(
        &runtime,
        ScreenEdit::SetHotkey {
            action: HotkeyName::Cancel,
            keys: "right_option".into(),
        },
    ));
    assert!(!errors.is_empty());
    assert!(
        errors
            .iter()
            .all(|e| e.part == "config" && e.path.starts_with("hotkeys.")),
        "{errors:?}"
    );

    let errors = rejected_errors(edit(&runtime, ScreenEdit::AddTerm { term: "  ".into() }));
    assert_eq!(
        (errors[0].part.as_str(), errors[0].path.as_str()),
        ("dictionary", "vocabulary")
    );
    assert_eq!(
        serde_json::to_value(&errors[0]).unwrap(),
        json!({
            "part": "dictionary",
            "path": "vocabulary",
            "message": "용어를 입력하세요",
            "code": { "kind": "term_empty" },
        })
    );
}

/// 화면에서 고치는 칸의 거절은 코드를 싣고(화면이 그 언어로 문장을 고른다, D-70), 문장은 코드를 달기 전 그대로다. 설정
/// 전체 검증의 진단은 코드 없이 문장만 싣는다.
#[test]
fn screen_refusals_carry_a_code_and_validation_diagnostics_do_not() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());

    let errors = rejected_errors(edit(
        &runtime,
        ScreenEdit::SetUiLanguage {
            language: "fr".into(),
        },
    ));
    assert_eq!(
        errors,
        [FieldError {
            part: "config".into(),
            path: "ui.language".into(),
            message: "알 수 없는 화면 언어입니다: `fr`".into(),
            code: Some(FieldErrorCode::UnknownUiLanguage { value: "fr".into() }),
        }]
    );

    let errors = rejected_errors(edit(
        &runtime,
        ScreenEdit::SetHotkey {
            action: HotkeyName::PasteLast,
            keys: "a".into(),
        },
    ));
    assert_eq!(
        errors[0].code,
        Some(FieldErrorCode::TypingKey),
        "{errors:?}"
    );
    assert_eq!(
        errors[0].message,
        talkloft_config::hotkey::TYPING_KEY_REFUSAL
    );

    let errors = rejected_errors(edit(
        &runtime,
        ScreenEdit::SetHotkey {
            action: HotkeyName::PasteLast,
            keys: "ctrl+없는키".into(),
        },
    ));
    assert!(
        matches!(errors[0].code, Some(FieldErrorCode::KeysUnknown { .. })),
        "{errors:?}"
    );

    let errors = rejected_errors(edit(
        &runtime,
        ScreenEdit::SetLocalBaseUrl {
            base_url: "ftp://example".into(),
        },
    ));
    assert_eq!(
        errors[0].code,
        Some(FieldErrorCode::UrlInvalid),
        "{errors:?}"
    );
    assert_eq!(errors[0].message, "올바른 http(s) 주소를 입력하세요");

    // 단축키 겹침은 쓰기 경로의 설정 검증이 거부한다 — 코드가 없다.
    let errors = rejected_errors(edit(
        &runtime,
        ScreenEdit::SetHotkey {
            action: HotkeyName::Cancel,
            keys: "right_option".into(),
        },
    ));
    assert!(!errors.is_empty());
    assert!(errors.iter().all(|e| e.code.is_none()), "{errors:?}");
}

#[test]
fn a_failed_validation_saves_nothing_and_points_at_the_key() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    let record = field(&view(&runtime), HotkeyName::Record)
        .keys
        .clone()
        .unwrap();

    // 녹음 단축키와 같은 키를 cancel 에: 설정 전체 검증(단축키 겹침)이 거부한다.
    let messages = rejected(edit(
        &runtime,
        ScreenEdit::SetHotkey {
            action: HotkeyName::Cancel,
            keys: record,
        },
    ));
    assert!(
        messages.iter().any(|m| m.contains("hotkeys")),
        "키 경로가 보인다: {messages:?}"
    );
    assert_eq!(stored(&runtime), before);

    // handy-keys 가 읽지 못하는 표기는 쓰기 전에 거른다.
    let messages = rejected(edit(
        &runtime,
        ScreenEdit::SetHotkey {
            action: HotkeyName::PasteLast,
            keys: "ctrl+없는키".into(),
        },
    ));
    assert!(
        messages.iter().any(|m| m.contains("hotkeys.paste_last")),
        "{messages:?}"
    );
    assert_eq!(stored(&runtime), before);
}

#[test]
fn reset_removes_the_key_while_auto_and_none_store_null() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);

    // 「자동 감지」는 null.
    let (view, _) = saved(edit(&runtime, ScreenEdit::SetLanguage { language: None }));
    assert_eq!(
        config_at(&stored(&runtime), "stt.language"),
        Some(&Value::Null)
    );
    assert_eq!(view.language.value, None);
    assert_eq!(view.language.origin, Origin::Stored);
    assert_eq!(runtime.assembly().config().config.stt.language, Some(None));

    // 「기본값으로」는 키를 지운다 — 앱 기본값(ko)을 따른다.
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::Reset {
            field: ScreenField::Language,
        },
    ));
    assert_eq!(config_at(&stored(&runtime), "stt.language"), None);
    assert_eq!(view.language.origin, Origin::Default);
    // 생략은 받아쓰기 언어 팩을 따른다(D-76) — 한국어 팩이라 `ko` 다.
    assert_eq!(view.language.value.as_deref(), Some("ko"));
    assert_eq!(stored(&runtime), with_key(&before, "stt.language", None));

    // 「없음」은 null, 「기본값으로」는 키 없음(cancel 의 기본값은 escape).
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::NoHotkey {
            action: HotkeyName::Cancel,
        },
    ));
    assert_eq!(
        config_at(&stored(&runtime), "hotkeys.cancel"),
        Some(&Value::Null)
    );
    assert_eq!(field(&view, HotkeyName::Cancel).keys, None);
    assert_eq!(field(&view, HotkeyName::Cancel).origin, Origin::Stored);
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::Reset {
            field: ScreenField::Hotkey(HotkeyName::Cancel),
        },
    ));
    assert_eq!(config_at(&stored(&runtime), "hotkeys.cancel"), None);
    assert_eq!(
        field(&view, HotkeyName::Cancel).keys.as_deref(),
        Some("escape")
    );
    assert_eq!(field(&view, HotkeyName::Cancel).origin, Origin::Default);
}

/// 기기 설정의 `hotkeys` 를 통째로 가져온 것처럼 바꾼다(가져오기 길, 화면을 지나지 않는다).
fn import_hotkeys(runtime: &Runtime, hotkeys: Value) {
    let mut config = stored(runtime).config;
    config.insert("hotkeys".into(), hotkeys);
    runtime
        .write_settings(Edit::Import(Change::ReplaceParts(vec![PartValue::Config(
            config,
        )])))
        .unwrap();
}

#[test]
fn changing_the_record_mode_keeps_a_none_or_shorthand_record_key() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());

    // 가져오기로 녹음 단축키를 끈(`null`) 사용자가 방식을 바꿔도 키는 「없음」 그대로다 — 앱 기본값이 되살아나지 않는다.
    import_hotkeys(&runtime, json!({ "record": null }));
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::SetRecordMode {
            mode: "toggle".into(),
        },
    ));
    assert_eq!(
        config_at(&stored(&runtime), "hotkeys.record"),
        Some(&json!({ "keys": null, "mode": "toggle" }))
    );
    assert_eq!(field(&view, HotkeyName::Record).keys, None);
    assert_eq!(field(&view, HotkeyName::Record).origin, Origin::Stored);
    assert_eq!(view.record_mode.value, "toggle");

    // 문자열 꼴(`record: right_shift`)이면 그 키를 맵으로 옮긴다(맵이 아니라고 거부하지 않는다).
    import_hotkeys(&runtime, json!({ "record": "right_shift" }));
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::SetRecordMode {
            mode: "toggle".into(),
        },
    ));
    assert_eq!(
        config_at(&stored(&runtime), "hotkeys.record"),
        Some(&json!({ "keys": "right_shift", "mode": "toggle" }))
    );
    assert_eq!(
        field(&view, HotkeyName::Record).keys.as_deref(),
        Some("right_shift")
    );
}

#[test]
fn always_registered_hotkeys_refuse_typing_keys_but_cancel_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    // 녹음 단축키는 가로채므로 글자 키·Shift 만 붙인 키는 받지 않는다(platform `record_key_refusal`, 첫 실행 안내와 같은 규칙).
    for keys in ["a", "space", "shift+a"] {
        let messages = rejected(edit(
            &runtime,
            ScreenEdit::SetHotkey {
                action: HotkeyName::Record,
                keys: keys.into(),
            },
        ));
        assert!(
            messages.iter().any(|m| m.contains("hotkeys.record.keys")),
            "{keys}: {messages:?}"
        );
        assert_eq!(stored(&runtime), before, "{keys}");
    }
    // 늘 등록되는 전역 단축키(`paste_last`·`retry_last`·`fix_last`)도 같다 — 단축키 서비스는 등록한 키를 모두 차단
    // 모드로 가로채므로, 글자 키 하나를 쓰면 어느 앱에서도 그 키를 칠 수 없게 된다. 이유 문구는 「녹음」이라 하지 않는다.
    for (action, keys) in [
        (HotkeyName::PasteLast, "a"),
        (HotkeyName::RetryLast, "space"),
        (HotkeyName::FixLast, "shift+a"),
    ] {
        let messages = rejected(edit(
            &runtime,
            ScreenEdit::SetHotkey {
                action,
                keys: keys.into(),
            },
        ));
        let path = format!("hotkeys.{}", action.key());
        assert!(
            messages.iter().any(|m| m.contains(&path)),
            "{keys}: {messages:?}"
        );
        assert!(messages.iter().all(|m| !m.contains("녹음")), "{messages:?}");
        assert_eq!(stored(&runtime), before, "{keys}");
    }
    saved(edit(
        &runtime,
        ScreenEdit::SetHotkey {
            action: HotkeyName::RetryLast,
            keys: "f14".into(),
        },
    ));
    saved(edit(
        &runtime,
        ScreenEdit::SetHotkey {
            action: HotkeyName::PasteLast,
            keys: "ctrl+alt+v".into(),
        },
    ));
    // `cancel` 은 녹음·처리 중에만 등록되므로 단독 키(`escape`, `end`)를 그대로 받는다.
    for keys in ["end", "escape"] {
        saved(edit(
            &runtime,
            ScreenEdit::SetHotkey {
                action: HotkeyName::Cancel,
                keys: keys.into(),
            },
        ));
    }
    assert_eq!(
        config_at(&stored(&runtime), "hotkeys.cancel"),
        Some(&json!({ "keys": "escape" }))
    );
}

/// 「이번만 미리보기」·「녹음 끝내고 제출」은 `cancel` 바로 뒤에 온다. 셋은 녹음·처리 중에만 등록하는 키다.
#[test]
fn the_two_recording_keys_have_rows_right_after_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let view = view(&runtime);
    let rows: Vec<(HotkeyName, Option<&str>)> = view
        .hotkeys
        .iter()
        .map(|h| (h.action, h.keys.as_deref()))
        .collect();
    assert_eq!(rows.len(), 11);
    assert_eq!(
        rows[..4],
        [
            (HotkeyName::Record, Some("right_option")),
            (HotkeyName::Cancel, Some("escape")),
            (HotkeyName::PreviewOnce, Some("tab")),
            (HotkeyName::FinishRecording, Some("enter")),
        ]
    );
    assert!(view.hotkeys.iter().all(|h| h.yields_to.is_none()));
    assert_eq!(
        serde_json::to_value(HotkeyName::FinishRecording).unwrap(),
        json!("finish_recording")
    );
}

fn set_hotkey(runtime: &Runtime, action: HotkeyName, keys: &str) -> Saved {
    edit(
        runtime,
        ScreenEdit::SetHotkey {
            action,
            keys: keys.into(),
        },
    )
}

/// 거부가 겹침 하나이고 그 상대가 `by` 인지, 아무것도 쓰지 않았는지 본다.
fn refused_as_taken(runtime: &Runtime, action: HotkeyName, keys: &str, by: YieldView) {
    let before = stored(runtime);
    let errors = rejected_errors(set_hotkey(runtime, action, keys));
    assert_eq!(
        errors,
        [FieldError::config(
            &format!("hotkeys.{}", action.key()),
            FieldErrorCode::HotkeyTaken { by }
        )],
        "{action:?} {keys}"
    );
    assert_eq!(stored(runtime), before, "{action:?} {keys}");
}

#[test]
fn the_recording_keys_accept_typing_keys_and_the_others_still_refuse_them() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    for (action, keys) in [
        (HotkeyName::PreviewOnce, "space"),
        (HotkeyName::FinishRecording, "tab"),
        (HotkeyName::PreviewOnce, "enter"),
    ] {
        let (view, warnings) = saved(set_hotkey(&runtime, action, keys));
        assert_eq!(field(&view, action).keys.as_deref(), Some(keys));
        assert_eq!(field(&view, action).origin, Origin::Stored);
        assert_eq!(field(&view, action).yields_to, None);
        assert!(warnings.is_empty(), "{warnings:?}");
    }
    let errors = rejected_errors(set_hotkey(&runtime, HotkeyName::PasteLast, "tab"));
    assert_eq!(
        errors[0].code,
        Some(FieldErrorCode::TypingKey),
        "{errors:?}"
    );
}

/// 새로 저장하는 값이 녹음 중 두 키와 겹치면 어느 쪽을 저장하든 거부한다.
#[test]
fn a_new_overlap_with_a_recording_key_is_refused_from_either_side() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let hotkey = |name| YieldView::Hotkey { name };
    use HotkeyName::{Cancel, FinishRecording, PasteLast, PreviewOnce, Record};
    refused_as_taken(&runtime, PreviewOnce, "escape", hotkey(Cancel));
    refused_as_taken(&runtime, Cancel, "tab", hotkey(PreviewOnce));
    refused_as_taken(&runtime, Cancel, "return", hotkey(FinishRecording));
    refused_as_taken(
        &runtime,
        FinishRecording,
        "backspace",
        YieldView::DropSelection,
    );
    // 기록기는 macOS delete 키(백스페이스 자리)를 `delete` 로 적는다.
    refused_as_taken(&runtime, PreviewOnce, "delete", YieldView::DropSelection);
    // 둘끼리 겹쳐도 어느 쪽을 저장하든 거부한다.
    refused_as_taken(&runtime, FinishRecording, "tab", hotkey(PreviewOnce));
    refused_as_taken(&runtime, PreviewOnce, "enter", hotkey(FinishRecording));
    // 늘 등록되는 단축키도 같다.
    saved(set_hotkey(&runtime, FinishRecording, "f5"));
    refused_as_taken(&runtime, PasteLast, "f5", hotkey(FinishRecording));
    let before = stored(&runtime);
    let errors = rejected_errors(set_hotkey(&runtime, Record, "f5"));
    assert_eq!(errors[0].path, "hotkeys.record.keys");
    assert_eq!(
        errors[0].code,
        Some(FieldErrorCode::HotkeyTaken {
            by: hotkey(FinishRecording)
        })
    );
    assert_eq!(stored(&runtime), before);
    // 켜진 프로필의 전용 단축키(기본 설정의 AI 코딩 도구 `right_cmd`)와도 겹친다.
    refused_as_taken(
        &runtime,
        PreviewOnce,
        "right_cmd",
        YieldView::Profile {
            id: "ai_coding".into(),
        },
    );
}

/// 업데이트 전에 `cancel: tab` 을 저장해 둔 사용자: 새 기본 키가 지고 그 줄에 까닭이 보인다. 이미 있는 겹침은 어느 칸의
/// 저장도 막지 않고, 저장한 칸 옆에 경고로 나오지도 않는다.
#[test]
fn a_stored_overlap_is_explained_on_its_row_and_blocks_no_save() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    import_hotkeys(&runtime, json!({ "cancel": "tab" }));
    let shown = view(&runtime);
    let preview = field(&shown, HotkeyName::PreviewOnce);
    assert_eq!(preview.keys.as_deref(), Some("tab"));
    assert_eq!(preview.origin, Origin::Default);
    assert_eq!(
        preview.yields_to,
        Some(YieldView::Hotkey {
            name: HotkeyName::Cancel
        })
    );
    assert_eq!(field(&shown, HotkeyName::Cancel).yields_to, None);

    let (after, warnings) = saved(edit(
        &runtime,
        ScreenEdit::SetInputDevice {
            name: "USB 마이크".into(),
        },
    ));
    assert_eq!(warnings, [] as [String; 0], "무관한 저장");
    assert_eq!(
        field(&after, HotkeyName::PreviewOnce).yields_to,
        preview.yields_to,
        "까닭은 그 줄에 남는다"
    );
    for (action, keys) in [
        (HotkeyName::PasteLast, "ctrl+alt+v"),
        (HotkeyName::FinishRecording, "f5"),
        // 같은 키를 다시 저장하는 것은 새 겹침이 아니다.
        (HotkeyName::Cancel, "tab"),
    ] {
        let (_, warnings) = saved(set_hotkey(&runtime, action, keys));
        assert_eq!(warnings, [] as [String; 0], "{action:?} {keys}");
    }
    // 겹친 줄을 다른 키로 바꾸면 다시 쓴다.
    let (view, warnings) = saved(set_hotkey(&runtime, HotkeyName::PreviewOnce, "f6"));
    assert_eq!(field(&view, HotkeyName::PreviewOnce).yields_to, None);
    assert!(warnings.is_empty(), "{warnings:?}");
}

/// 이미 `cmd+k` 를 전역으로 쓰던 설정이 패널의 새 기본 단축키(D-92)와 겹쳐도, 다른 칸을 저장할 때 경고가 되풀이되지 않고
/// 저장된 단축키도 그대로다.
#[test]
fn a_stored_overlap_with_a_panel_key_is_not_repeated_on_every_save() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let keys = HotkeyName::PasteLast;
    let stored_key = format!("{}+k", Platform::current().primary_modifier());
    import_hotkeys(&runtime, json!({ "paste_last": stored_key }));
    let overlaps = || {
        let warnings = runtime.stored_settings().unwrap().warnings;
        warnings
            .iter()
            .filter(|d| d.path.to_string() == "hotkeys.panel_edit_all")
            .count()
    };
    assert_eq!(overlaps(), 1);

    let (view, warnings) = saved(set_hotkey(&runtime, HotkeyName::PreviewOnce, "f6"));
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        field(&view, keys).keys.as_deref(),
        Some(stored_key.as_str())
    );
    assert_eq!(
        stored(&runtime).config["hotkeys"],
        json!({ "paste_last": stored_key, "preview_once": { "keys": "f6" } })
    );
    assert_eq!(overlaps(), 1);
}

/// 패널 단축키 셋도 줄이 있고, 바꾸고 없애고 되돌린다.
#[test]
fn the_panel_keys_have_rows_that_are_saved_removed_and_reset() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let primary = Platform::current().primary_modifier();
    let action = HotkeyName::PanelRespeak;
    let shown = view(&runtime);
    for (action, key) in [
        (HotkeyName::PanelEditAll, "k"),
        (HotkeyName::PanelEditSelection, "j"),
        (HotkeyName::PanelRespeak, "r"),
    ] {
        let row = field(&shown, action);
        assert_eq!(row.keys, Some(format!("{primary}+{key}")));
        assert_eq!((row.origin, &row.yields_to), (Origin::Default, &None));
    }
    let (after, warnings) = saved(set_hotkey(&runtime, action, "ctrl+shift+m"));
    assert_eq!(field(&after, action).keys.as_deref(), Some("ctrl+shift+m"));
    assert!(warnings.is_empty(), "{warnings:?}");
    let (after, _) = saved(edit(&runtime, ScreenEdit::NoHotkey { action }));
    assert_eq!(field(&after, action).keys, None);
    assert_eq!(field(&after, action).origin, Origin::Stored);
    let reset = ScreenEdit::Reset {
        field: ScreenField::Hotkey(action),
    };
    let (after, _) = saved(edit(&runtime, reset));
    assert_eq!(field(&after, action), field(&shown, action));
}

/// 에디터가 쓰는 키, 글자, 패널이 알아볼 수 없는 키는 까닭마다 다른 코드로 거부한다.
#[test]
fn a_panel_key_the_panel_cannot_use_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    let primary = Platform::current().primary_modifier();
    for (keys, code) in [
        (format!("{primary}+z"), FieldErrorCode::PanelEditorKey),
        (format!("{primary}+1"), FieldErrorCode::PanelEditorKey),
        (format!("{primary}+enter"), FieldErrorCode::PanelEditorKey),
        ("shift+a".into(), FieldErrorCode::PanelTypingKey),
        ("right_option".into(), FieldErrorCode::PanelKeyUnreadable),
    ] {
        let errors = rejected_errors(set_hotkey(&runtime, HotkeyName::PanelEditAll, &keys));
        assert_eq!(
            errors,
            [FieldError::config("hotkeys.panel_edit_all", code)],
            "{keys}"
        );
    }
    assert_eq!(stored(&runtime), before);
}

/// 패널 키와의 새 겹침은 패널 키를 저장하든 전역 단축키를 저장하든 거부한다.
#[test]
fn a_new_overlap_with_a_panel_key_is_refused_from_either_side() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let hotkey = |name| YieldView::Hotkey { name };
    let key = |key: &str| format!("{}+{key}", Platform::current().primary_modifier());
    use HotkeyName::{Cancel, PanelEditAll, PanelEditSelection, PanelRespeak, PasteLast, Record};
    saved(set_hotkey(&runtime, PasteLast, "ctrl+alt+v"));
    refused_as_taken(&runtime, PanelRespeak, "ctrl+alt+v", hotkey(PasteLast));
    refused_as_taken(&runtime, PanelEditAll, &key("r"), hotkey(PanelRespeak));
    refused_as_taken(&runtime, PanelRespeak, &key("k"), hotkey(PanelEditAll));
    refused_as_taken(&runtime, PasteLast, &key("j"), hotkey(PanelEditSelection));
    refused_as_taken(&runtime, Cancel, &key("r"), hotkey(PanelRespeak));
    let errors = rejected_errors(set_hotkey(&runtime, Record, &key("k")));
    assert_eq!(
        errors,
        [FieldError::config(
            "hotkeys.record.keys",
            FieldErrorCode::HotkeyTaken {
                by: hotkey(PanelEditAll)
            }
        )]
    );
}

/// 이미 저장된 겹침은 패널 키의 줄에 까닭이 보이고, 다른 칸의 저장도 같은 키의 재저장도 막지 않는다.
#[test]
fn a_stored_overlap_with_a_panel_key_is_explained_on_its_row() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let key = |key: &str| format!("{}+{key}", Platform::current().primary_modifier());
    import_hotkeys(
        &runtime,
        json!({ "paste_last": key("k"), "panel_respeak": key("j") }),
    );
    let reason = |view: &ScreenView, action| field(view, action).yields_to.clone();
    let hotkey = |name| Some(YieldView::Hotkey { name });
    let shown = view(&runtime);
    assert_eq!(
        reason(&shown, HotkeyName::PanelEditAll),
        hotkey(HotkeyName::PasteLast)
    );
    assert_eq!(
        reason(&shown, HotkeyName::PanelRespeak),
        hotkey(HotkeyName::PanelEditSelection)
    );
    for (action, keys) in [
        (HotkeyName::RetryLast, "f14".to_owned()),
        (HotkeyName::PasteLast, key("k")),
        (HotkeyName::PanelRespeak, key("j")),
        (HotkeyName::PanelEditAll, key("k")),
    ] {
        let (_, warnings) = saved(set_hotkey(&runtime, action, &keys));
        assert!(warnings.is_empty(), "{action:?}: {warnings:?}");
    }
    let (after, _) = saved(set_hotkey(&runtime, HotkeyName::PanelEditAll, "ctrl+alt+e"));
    assert_eq!(reason(&after, HotkeyName::PanelEditAll), None);
}

/// 저장한 결과에서 빠지는 것은 진 단축키의 경고뿐이다. 같은 단축키 줄의 다른 경고(수정 키 겹침)와 다른 몫의 경고는
/// 그대로 나온다.
#[test]
fn a_save_keeps_every_warning_except_the_unused_key() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    // `right_cmd` 는 프로필 「AI 코딩 도구」에 지고, 그와 따로 `cancel` 의 앞부분이다.
    import_hotkeys(
        &runtime,
        json!({ "cancel": "right_cmd+f6", "preview_once": "right_cmd" }),
    );
    let (_, warnings) = saved(edit(
        &runtime,
        ScreenEdit::PutReplacement {
            replacement: ReplacementView {
                pattern: "(열린".into(),
                to: "x".into(),
                regex: true,
                particles: true,
            },
        },
    ));
    let at_preview: Vec<&String> = warnings
        .iter()
        .filter(|w| w.contains("warning: hotkeys.preview_once:"))
        .collect();
    assert_eq!(at_preview.len(), 1, "{warnings:?}");
    assert!(at_preview[0].contains("수정 키가 겹칩니다"), "{warnings:?}");
    assert!(
        warnings.iter().any(|w| w.contains("replacements")),
        "{warnings:?}"
    );
    // 저장된 설정에는 진 단축키의 경고까지 있다.
    let all = runtime.stored_settings().unwrap().warnings.len();
    assert_eq!(warnings.len() + 1, all, "{warnings:?}");
}

/// 가져오기 미리보기는 진 단축키를 경고로 알린다. 아직 저장하지 않아 그 단축키 줄에는 까닭이 없다.
#[test]
fn an_import_preview_still_warns_about_the_unused_key() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let file = dir.path().join("config.yaml");
    let text =
        talkloft_config::defaults::default_text(talkloft_config::FileKind::Config, Platform::MacOs)
            .unwrap()
            .replace("  cancel: escape", "  cancel: tab");
    fs::write(&file, text).unwrap();
    let imported = prepare_import(
        std::slice::from_ref(&file),
        false,
        &stored(&runtime),
        Platform::MacOs,
    )
    .unwrap();
    let warnings = lines(&imported.warnings);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("hotkeys.preview_once"), "{warnings:?}");
}

/// 이미 진 줄은 같은 키를 다시 저장해도, 그 키를 다른 칸에 새로 저장해도 막지 않는다. 새로 생긴 겹침이 아니다.
#[test]
fn an_already_unused_key_is_not_a_new_overlap() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    import_hotkeys(
        &runtime,
        json!({ "cancel": "tab", "finish_recording": "backspace" }),
    );
    let (view, _) = saved(set_hotkey(&runtime, HotkeyName::PreviewOnce, "tab"));
    assert_eq!(
        field(&view, HotkeyName::PreviewOnce).yields_to,
        Some(YieldView::Hotkey {
            name: HotkeyName::Cancel
        })
    );
    assert_eq!(
        field(&view, HotkeyName::FinishRecording).yields_to,
        Some(YieldView::DropSelection)
    );
    let (view, _) = saved(set_hotkey(&runtime, HotkeyName::Cancel, "backspace"));
    assert_eq!(
        field(&view, HotkeyName::FinishRecording).yields_to,
        Some(YieldView::Hotkey {
            name: HotkeyName::Cancel
        })
    );
}

/// 이긴 키를 풀었더니 진 키 둘이 서로 겹친다. 저장한 칸이 만든 겹침이 아니므로 막지 않는다.
#[test]
fn freeing_a_key_is_saved_even_if_two_waiting_keys_then_overlap() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    import_hotkeys(
        &runtime,
        json!({ "cancel": "f5", "preview_once": "f5", "finish_recording": "f5" }),
    );
    let (view, _) = saved(set_hotkey(&runtime, HotkeyName::Cancel, "escape"));
    assert_eq!(field(&view, HotkeyName::PreviewOnce).yields_to, None);
    assert_eq!(
        field(&view, HotkeyName::FinishRecording).yields_to,
        Some(YieldView::Hotkey {
            name: HotkeyName::PreviewOnce
        })
    );
}

/// 제거(「없음」)는 저장된 값으로 보이고 되돌리기가 기본 키를 돌려준다. 되돌린 기본 키가 저장된 다른 키와 겹치면 거부하지
/// 않고 까닭만 보인다.
#[test]
fn a_removed_recording_key_comes_back_with_reset_even_if_it_then_yields() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let remove = ScreenEdit::NoHotkey {
        action: HotkeyName::PreviewOnce,
    };
    let reset = ScreenEdit::Reset {
        field: ScreenField::Hotkey(HotkeyName::PreviewOnce),
    };
    let row = |view: &ScreenView| field(view, HotkeyName::PreviewOnce).clone();

    let (view, _) = saved(edit(&runtime, remove.clone()));
    assert_eq!(
        config_at(&stored(&runtime), "hotkeys.preview_once"),
        Some(&Value::Null)
    );
    assert_eq!(
        row(&view),
        HotkeyField {
            action: HotkeyName::PreviewOnce,
            keys: None,
            origin: Origin::Stored,
            yields_to: None,
        }
    );
    let (view, _) = saved(edit(&runtime, reset.clone()));
    assert_eq!(config_at(&stored(&runtime), "hotkeys.preview_once"), None);
    assert_eq!(row(&view).keys.as_deref(), Some("tab"));
    assert_eq!(row(&view).origin, Origin::Default);

    // 제거한 사이에 `Tab` 을 취소로 정했다.
    saved(edit(&runtime, remove));
    saved(set_hotkey(&runtime, HotkeyName::Cancel, "tab"));
    let (view, _) = saved(edit(&runtime, reset));
    assert_eq!(row(&view).keys.as_deref(), Some("tab"));
    assert_eq!(
        row(&view).yields_to,
        Some(YieldView::Hotkey {
            name: HotkeyName::Cancel
        })
    );
}

/// D-68 「기본 설정」: 「선택 텍스트 고치기」(`edit_selection`) 칸. 키만 고르고 방식은 저장된 값을 둔다. 「없음」·되돌리기도
/// 녹음 칸처럼 키 자리만 바꾼다 — 방식을 정해 둔 사용자가 「없음」을 눌러도 방식이 지워지지 않는다.
#[test]
fn the_edit_selection_field_sets_clears_and_resets_only_its_key() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    let edit_selection = |view: &ScreenView| field(view, HotkeyName::EditSelection).clone();

    let shown = edit_selection(&view(&runtime));
    assert_eq!((shown.keys, shown.origin), (None, Origin::Default));

    // 늘 등록되는 단축키라 입력 키는 받지 않는다(D-36).
    let messages = rejected(edit(
        &runtime,
        ScreenEdit::SetHotkey {
            action: HotkeyName::EditSelection,
            keys: "a".into(),
        },
    ));
    assert!(
        messages
            .iter()
            .any(|m| m.contains("hotkeys.edit_selection")),
        "{messages:?}"
    );
    assert_eq!(stored(&runtime), before);

    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::SetHotkey {
            action: HotkeyName::EditSelection,
            keys: "ctrl+alt+e".into(),
        },
    ));
    assert_eq!(
        config_at(&stored(&runtime), "hotkeys.edit_selection"),
        Some(&json!({ "keys": "ctrl+alt+e" }))
    );
    let shown = edit_selection(&view);
    assert_eq!(
        (shown.keys.as_deref(), shown.origin),
        (Some("ctrl+alt+e"), Origin::Stored)
    );

    // 가져오기로 방식을 정해 둔 것은 키를 바꾸고 「없음」으로 해도 남는다.
    import_hotkeys(
        &runtime,
        json!({ "edit_selection": { "keys": "ctrl+alt+e", "mode": "toggle" } }),
    );
    saved(edit(
        &runtime,
        ScreenEdit::SetHotkey {
            action: HotkeyName::EditSelection,
            keys: "ctrl+alt+r".into(),
        },
    ));
    assert_eq!(
        config_at(&stored(&runtime), "hotkeys.edit_selection"),
        Some(&json!({ "keys": "ctrl+alt+r", "mode": "toggle" }))
    );
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::NoHotkey {
            action: HotkeyName::EditSelection,
        },
    ));
    assert_eq!(
        config_at(&stored(&runtime), "hotkeys.edit_selection"),
        Some(&json!({ "keys": null, "mode": "toggle" }))
    );
    let shown = edit_selection(&view);
    assert_eq!((shown.keys, shown.origin), (None, Origin::Stored));

    // 되돌리기는 키 자리만 지운다(방식만 남은 맵은 「바뀜」이 아니다).
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::Reset {
            field: ScreenField::Hotkey(HotkeyName::EditSelection),
        },
    ));
    assert_eq!(
        config_at(&stored(&runtime), "hotkeys.edit_selection"),
        Some(&json!({ "mode": "toggle" }))
    );
    let shown = edit_selection(&view);
    assert_eq!((shown.keys, shown.origin), (None, Origin::Default));

    // 줄임 꼴(문자열)이면 되돌리기가 그 자리를 지운다.
    import_hotkeys(&runtime, json!({ "edit_selection": "ctrl+alt+e" }));
    saved(edit(
        &runtime,
        ScreenEdit::Reset {
            field: ScreenField::Hotkey(HotkeyName::EditSelection),
        },
    ));
    assert_eq!(config_at(&stored(&runtime), "hotkeys.edit_selection"), None);
}

/// D-68 「기본 설정」: 모델 카드의 한 줄 설명은 카탈로그 `recommended` 에서, 받음·받기는 모델 저장소에서 온다.
/// 화면 값은 모델 저장소를 읽지 않고(`None`), 명령이 `mark_catalog_downloaded` 로 채운다.
#[test]
fn catalog_cards_carry_the_recommendation_and_whether_each_file_is_downloaded() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let mut view = view(&runtime);
    let recommended = |view: &ScreenView, id: &str| {
        view.stt
            .catalog
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(id))
            .unwrap()
            .recommended
    };
    assert_eq!(
        recommended(&view, "qwen3-asr-1.7b"),
        Some(CatalogRecommendation::Default)
    );
    assert_eq!(
        recommended(&view, "whisper-small"),
        Some(CatalogRecommendation::LowSpec)
    );
    assert_eq!(recommended(&view, "whisper-large-v3-turbo"), None);
    assert!(view.stt.catalog.iter().all(|m| m.downloaded.is_none()));

    let stored = runtime.stored_settings().unwrap();
    mark_catalog_downloaded(&mut view.stt, &stored.set, |model, file| {
        // 지금 양자화의 파일을 본다(크기와 같은 파일).
        assert_eq!(file.quant, model.default_quant);
        model.id == "whisper-small"
    });
    let downloaded: Vec<_> = view
        .stt
        .catalog
        .iter()
        .map(|m| (m.id.as_str(), m.downloaded))
        .collect();
    assert!(
        downloaded
            .iter()
            .all(|(id, d)| *d == Some(*id == "whisper-small")),
        "{downloaded:?}"
    );
}

fn catalog_file(id: &str) -> &'static talkloft_engine::catalog::ModelFile {
    crate::model_setup::catalog_target(Some(id), None)
        .unwrap()
        .1
}

fn current_model(view: &ScreenView) -> Option<String> {
    view.stt
        .catalog
        .iter()
        .find(|m| m.current)
        .map(|m| m.id.clone())
}

/// 모델 카드 「받기」의 앞 절반(D-86): 쓰지 않고 받을 수 있는지만 본다. 다른 파일을 받는 중이면 받기가 거절된다.
fn plan(
    runtime: &Runtime,
    id: &str,
    running: Option<&talkloft_engine::catalog::ModelFile>,
) -> Result<Result<DownloadPick, Vec<FieldError>>, CommandError> {
    plan_download_pick(
        id,
        &runtime.stored_settings().unwrap(),
        Platform::MacOs,
        running,
    )
}

/// 받기가 끝났을 때(D-86) 셸이 하는 것과 같은 길.
fn finish(runtime: &Runtime, pick: &DownloadPick, event: &ModelDownload) -> PickFinish {
    finish_download_pick(
        pick,
        event,
        &runtime.stored_settings().unwrap(),
        Platform::MacOs,
        |e| runtime.write_settings(e),
    )
    .unwrap()
}

/// D-86: 「받기」를 눌러도 받기가 끝나 검증될 때까지는 쓰는 모델을 바꾸지 않는다. 먼저 바꾸면 받는 내내, 그리고 받기가
/// 실패하거나 멈춘 뒤에도 `stt.default` 가 받지 않은 모델을 가리켜 받아쓰기가 막힌다(모델 상태 `Missing`).
#[test]
fn a_download_pick_changes_the_model_only_after_the_download_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    let used = current_model(&view(&runtime));
    assert_ne!(
        used.as_deref(),
        Some("whisper-small"),
        "시험 전제: 다른 모델을 쓰는 중"
    );

    let pick = plan(&runtime, "whisper-small", None).unwrap().unwrap();
    assert_eq!(pick.file.filename, catalog_file("whisper-small").filename);
    assert_eq!(stored(&runtime), before, "누른 때는 쓰지 않는다");

    // 실패·멈춤: 쓰던 모델이 그대로다.
    let failed = ModelDownload::Failed {
        failure: crate::model_setup::DownloadFailure::Network,
    };
    assert_eq!(finish(&runtime, &pick, &failed), PickFinish::NotFinished);
    assert_eq!(stored(&runtime), before);
    assert_eq!(
        finish(&runtime, &pick, &ModelDownload::Cancelled),
        PickFinish::NotFinished
    );
    assert_eq!(stored(&runtime), before);
    assert_eq!(current_model(&view(&runtime)), used);

    // 끝나 검증됨: 그때 그 모델로 쓴다(화면 출처, 변경 기록에 남는다).
    assert_eq!(
        finish(&runtime, &pick, &ModelDownload::Finished),
        PickFinish::Wrote
    );
    assert_eq!(
        current_model(&view(&runtime)).as_deref(),
        Some("whisper-small")
    );
}

/// D-86: 받는 동안 사용자가 다른 모델을 골랐으면(「쓰기」·파일 고르기·다른 곳에서 바꿈) 받기가 끝나도 덮지 않는다.
#[test]
fn a_download_pick_does_not_overwrite_a_model_picked_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let pick = plan(&runtime, "whisper-small", None).unwrap().unwrap();
    saved(edit(
        &runtime,
        ScreenEdit::SetCatalogModel {
            id: "whisper-large-v3-turbo".into(),
        },
    ));
    let meanwhile = stored(&runtime);

    assert_eq!(
        finish(&runtime, &pick, &ModelDownload::Finished),
        PickFinish::ChangedMeanwhile
    );
    assert_eq!(stored(&runtime), meanwhile);
    assert_eq!(
        current_model(&view(&runtime)).as_deref(),
        Some("whisper-large-v3-turbo")
    );
}

/// 앞 절반은 받기가 거절될 때와 바꿀 수 없을 때 받기를 시작하지 않게 한다. 어느 쪽도 쓰지 않는다.
#[test]
fn planning_a_download_pick_refuses_while_another_file_is_downloading_and_rejects_unknown_models() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);

    // 다른 파일(turbo)을 받는 중: 거절한다.
    let busy = plan(
        &runtime,
        "whisper-small",
        Some(catalog_file("whisper-large-v3-turbo")),
    );
    assert_eq!(busy.err(), Some(CommandError::ModelDownloadBusy));

    // 같은 파일을 받는 중이면 이어서 그 받기에 붙는다.
    assert!(
        plan(
            &runtime,
            "whisper-small",
            Some(catalog_file("whisper-small"))
        )
        .unwrap()
        .is_ok()
    );

    // 모르는 모델은 쓰기 경로와 같은 까닭으로 거부한다.
    let errors = plan(&runtime, "no-such-model", None).unwrap().unwrap_err();
    assert!(!errors.is_empty());
    assert_eq!(stored(&runtime), before);
}

#[test]
fn recording_a_hotkey_keeps_the_mode_and_reads_every_binding_form() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());

    // 가져온 YAML 의 문자열 꼴(`record: right_shift`)도 키만 바꾼다. 방식은 기본값(hybrid)을 그대로 따른다.
    let mut config = stored(&runtime).config;
    config.insert("hotkeys".into(), json!({ "record": "right_shift" }));
    runtime
        .write_settings(Edit::Import(Change::ReplaceParts(vec![PartValue::Config(
            config,
        )])))
        .unwrap();
    assert_eq!(
        field(&view(&runtime), HotkeyName::Record).origin,
        Origin::Stored
    );
    saved(edit(
        &runtime,
        ScreenEdit::SetHotkey {
            action: HotkeyName::Record,
            keys: "f13".into(),
        },
    ));
    assert_eq!(
        config_at(&stored(&runtime), "hotkeys.record"),
        Some(&json!({ "keys": "f13" }))
    );

    // 맵 꼴이면 `keys` 만 바꾸고 사용자가 정한 방식은 둔다.
    saved(edit(
        &runtime,
        ScreenEdit::SetRecordMode {
            mode: "toggle".into(),
        },
    ));
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::SetHotkey {
            action: HotkeyName::Record,
            keys: "ctrl+alt+space".into(),
        },
    ));
    assert_eq!(
        config_at(&stored(&runtime), "hotkeys.record"),
        Some(&json!({ "keys": "ctrl+alt+space", "mode": "toggle" }))
    );
    assert_eq!(view.record_mode.value, "toggle");
    assert_eq!(view.record_mode.origin, Origin::Stored);

    // 녹음 단축키의 「기본값으로」는 `keys` 만 지운다.
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::Reset {
            field: ScreenField::Hotkey(HotkeyName::Record),
        },
    ));
    assert_eq!(
        config_at(&stored(&runtime), "hotkeys.record"),
        Some(&json!({ "mode": "toggle" }))
    );
    assert_eq!(
        field(&view, HotkeyName::Record).keys.as_deref(),
        Some(Platform::MacOs.default_record_keys())
    );
    assert_eq!(field(&view, HotkeyName::Record).origin, Origin::Default);

    // 모르는 방식은 쓰지 않는다.
    rejected(edit(
        &runtime,
        ScreenEdit::SetRecordMode {
            mode: "hold".into(),
        },
    ));
}

#[test]
fn the_stt_model_is_a_catalog_id_or_an_absolute_file_never_both() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let provider = view(&runtime).stt.provider;
    let at = |key: &str| {
        config_at(
            &stored(&runtime),
            &format!("stt.providers.{provider}.{key}"),
        )
        .cloned()
    };

    let file = dir.path().join("models/my.gguf");
    let change = model_file_change(&file).unwrap();
    runtime.write_settings(Edit::Screen(change)).unwrap();
    assert_eq!(at("model_path"), Some(json!(file.to_string_lossy())));
    assert_eq!(at("model"), None, "model_path 를 쓰면 model 은 지운다");
    assert_eq!(
        view(&runtime).stt.model_path.as_deref(),
        Some(&*file.to_string_lossy())
    );

    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::SetCatalogModel {
            id: "whisper-small".into(),
        },
    ));
    assert_eq!(at("model"), Some(json!("whisper-small")));
    assert_eq!(at("model_path"), None);
    assert_eq!(view.stt.model.as_deref(), Some("whisper-small"));
    assert!(view.stt.catalog.iter().any(|m| m.id == "whisper-small"));

    // 상대 경로·모르는 모델은 쓰지 않는다.
    assert!(model_file_change(Path::new("models/my.gguf")).is_err());
    let messages = rejected(edit(
        &runtime,
        ScreenEdit::SetCatalogModel {
            id: "no-such-model".into(),
        },
    ));
    assert!(messages.iter().any(|m| m.contains("no-such-model")));
}

#[test]
fn screen_values_never_print_user_paths_in_debug() {
    // 사용자 이름이 든 경로는 로그(`Debug`)에 싣지 않는다(crates/config/src/redact.rs 머리의 경로 규칙).
    const USER: &str = "사용자-폴더-c41d";
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let file = dir.path().join(USER).join("my.gguf");
    runtime
        .write_settings(Edit::Screen(model_file_change(&file).unwrap()))
        .unwrap();
    let view = view(&runtime);
    assert!(
        view.stt.model_path.as_deref().unwrap().contains(USER),
        "화면에는 보인다"
    );
    let saved = Saved::Saved {
        view: Box::new(view.clone()),
        warnings: Vec::new(),
    };
    let plan = ExportPlan {
        token: 1,
        folder: format!("/Users/{USER}/out"),
        files: Vec::new(),
    };
    let pending = Pending::default();
    pending.hold_export(
        PathBuf::from(format!("/Users/{USER}/out")),
        vec![Part::Config],
    );
    for printed in [
        format!("{view:?}"),
        format!("{:?}", view.stt),
        format!("{saved:?}"),
        format!("{plan:?}"),
        format!("{pending:?}"),
    ] {
        assert!(!printed.contains(USER), "{printed}");
        assert!(printed.contains("<redacted len="), "{printed}");
    }
    // 경로가 아닌 값은 그대로 보인다.
    assert!(format!("{:?}", view.stt).contains(&view.stt.provider));
}

#[test]
fn the_catalog_choice_refuses_a_quant_the_model_does_not_ship() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let provider = view(&runtime).stt.provider;
    runtime
        .write_settings(Edit::Screen(Change::SetKey {
            path: KeyPath::parse(&format!("stt.providers.{provider}.quant")),
            value: json!("q3_x"),
        }))
        .unwrap();
    let before = stored(&runtime);
    let messages = rejected(edit(
        &runtime,
        ScreenEdit::SetCatalogModel {
            id: "whisper-small".into(),
        },
    ));
    assert!(messages.iter().any(|m| m.contains("q3_x")), "{messages:?}");
    assert_eq!(
        stored(&runtime),
        before,
        "다른 키(quant)를 몰래 바꾸지 않는다"
    );
}

#[test]
fn dictionary_items_are_added_and_removed_one_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);

    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::AddTerm {
            term: " Tauri ".into(),
        },
    ));
    assert_eq!(view.vocabulary.last().map(String::as_str), Some("Tauri"));
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::PutReplacement {
            replacement: ReplacementView {
                pattern: "타우리".into(),
                to: "Tauri".into(),
                regex: false,
                particles: true,
            },
        },
    ));
    let added = view.replacements.last().unwrap();
    assert_eq!(added.pattern, "타우리");
    let after = stored(&runtime);
    assert_eq!(after.config, before.config, "사전만 바뀐다");
    assert_eq!(after.profiles, before.profiles);
    let entry = after.dictionary.replacements.last().unwrap();
    assert_eq!(
        entry.body,
        json!({ "to": "Tauri" }).as_object().unwrap().clone(),
        "기본값(regex: false, particles: true)은 적지 않는다"
    );

    // 같은 match 는 그 자리에서 바꾼다.
    saved(edit(
        &runtime,
        ScreenEdit::PutReplacement {
            replacement: ReplacementView {
                pattern: "타우리".into(),
                to: "Tauri!".into(),
                regex: true,
                particles: false,
            },
        },
    ));
    let entry = stored(&runtime)
        .dictionary
        .replacements
        .last()
        .unwrap()
        .clone();
    assert_eq!(
        entry.body,
        json!({ "to": "Tauri!", "regex": true, "particles": false })
            .as_object()
            .unwrap()
            .clone()
    );

    saved(edit(
        &runtime,
        ScreenEdit::RemoveReplacement {
            pattern: "타우리".into(),
        },
    ));
    saved(edit(
        &runtime,
        ScreenEdit::RemoveTerm {
            term: "Tauri".into(),
        },
    ));
    assert_eq!(stored(&runtime).dictionary, before.dictionary);

    // 빈 용어·빈 match 는 쓰지 않는다.
    rejected(edit(&runtime, ScreenEdit::AddTerm { term: "  ".into() }));
    rejected(edit(
        &runtime,
        ScreenEdit::PutReplacement {
            replacement: ReplacementView {
                pattern: "".into(),
                to: "x".into(),
                regex: false,
                particles: true,
            },
        },
    ));
}

#[test]
fn a_replacement_is_edited_in_place_even_when_its_match_changes() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let rule = |pattern: &str, to: &str| ReplacementView {
        pattern: pattern.into(),
        to: to.into(),
        regex: false,
        particles: true,
    };
    for (pattern, to) in [("타우리", "Tauri"), ("러스트", "Rust")] {
        saved(edit(
            &runtime,
            ScreenEdit::PutReplacement {
                replacement: rule(pattern, to),
            },
        ));
    }
    let patterns = |view: &ScreenView| -> Vec<String> {
        view.replacements
            .iter()
            .map(|r| r.pattern.clone())
            .collect()
    };
    let before = patterns(&view(&runtime));
    let at = before.iter().position(|p| p == "타우리").unwrap();

    let (after, _) = saved(edit(
        &runtime,
        ScreenEdit::EditReplacement {
            from: "타우리".into(),
            replacement: ReplacementView {
                regex: true,
                ..rule("타우리앱", "Tauri app")
            },
        },
    ));
    let mut expected = before.clone();
    expected[at] = "타우리앱".into();
    assert_eq!(patterns(&after), expected, "자리는 그대로다");
    let entry = stored(&runtime)
        .dictionary
        .replacements
        .into_iter()
        .find(|e| e.key == "타우리앱")
        .unwrap();
    assert_eq!(
        entry.body,
        json!({ "to": "Tauri app", "regex": true })
            .as_object()
            .unwrap()
            .clone(),
        "기본값(particles: true)은 적지 않는다"
    );

    // 그 사이 지워진 규칙, 다른 규칙과 겹치는 찾을 말, 빈 찾을 말은 쓰지 않고 칸 옆에 알린다.
    let unchanged = stored(&runtime);
    for (from, pattern) in [
        ("타우리", "새 말"),
        ("타우리앱", "러스트"),
        ("타우리앱", " "),
    ] {
        let messages = rejected(edit(
            &runtime,
            ScreenEdit::EditReplacement {
                from: from.into(),
                replacement: rule(pattern, "x"),
            },
        ));
        assert!(!messages.is_empty(), "{from} → {pattern}");
    }
    assert_eq!(stored(&runtime), unchanged);
}

#[test]
fn a_regex_that_does_not_compile_is_saved_with_a_warning() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let (_, warnings) = saved(edit(
        &runtime,
        ScreenEdit::PutReplacement {
            replacement: ReplacementView {
                pattern: "(열린".into(),
                to: "x".into(),
                regex: true,
                particles: true,
            },
        },
    ));
    assert!(
        warnings.iter().any(|w| w.contains("replacements")),
        "{warnings:?}"
    );
}

#[test]
fn the_view_shows_where_each_value_comes_from_and_which_keys_are_missing() {
    let dir = tempfile::tempdir().unwrap();
    let keys = Arc::new(MemorySecretStore::new());
    let runtime = start_with(dir.path(), Arc::clone(&keys));
    let view = view(&runtime);

    assert_eq!(view.input_device.origin, Origin::Default);
    assert_eq!(view.input_device.value, "default");
    assert_eq!(view.language.value.as_deref(), Some("ko"));
    let record = field(&view, HotkeyName::Record);
    assert_eq!(record.keys.as_deref(), Some("right_option"));
    assert_eq!(field(&view, HotkeyName::PasteLast).keys, None);
    assert_eq!(view.hotkeys.len(), HotkeyName::ALL.len());
    assert!(view.stt.model.is_some());
    assert!(
        view.stt
            .catalog
            .iter()
            .all(|m| m.korean_and_english && m.size_bytes.is_some())
    );
}

// --- API 키 상태 (config.md 「1단계 설정 화면」 API 키) ----------------------------------------------

/// 가져오기마다 실패하는 보안 저장소(잠김·접근 거부).
struct LockedStore;

impl talkloft_runtime::secrets::SecretStore for LockedStore {
    fn get(&self, _: &str) -> Result<Option<SecretString>, talkloft_runtime::secrets::StoreError> {
        Err(talkloft_runtime::secrets::StoreError::new(
            "user interaction is not allowed",
        ))
    }
    fn set(&self, _: &str, _: &SecretString) -> Result<(), talkloft_runtime::secrets::StoreError> {
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<bool, talkloft_runtime::secrets::StoreError> {
        Ok(false)
    }
}

fn anthropic(keys: &[ApiKeyView]) -> &ApiKeyView {
    keys.iter().find(|k| k.name == "anthropic").unwrap()
}

/// 기본 설정의 LLM 제공자가 참조하는 보안 저장소 키는 넣기 전에는 없음, 넣은 뒤에는 있음이다. 값은 어디에도 싣지 않는다.
#[test]
fn a_key_is_missing_until_it_is_stored() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = keys(&runtime);
    let key = anthropic(&before);
    assert_eq!(key.source, KeySource::Keychain);
    assert_eq!(key.state, KeyState::Missing);
    assert!(!key.providers.is_empty());

    runtime
        .secrets()
        .set_api_key("anthropic", SecretString::from("sk-CANARY-screen-77"))
        .unwrap();
    let after = keys(&runtime);
    assert_eq!(anthropic(&after).state, KeyState::Present);
    let shown = format!("{after:?} {}", serde_json::to_string(&after).unwrap());
    assert!(!shown.contains("CANARY"), "{shown}");
}

/// 저장소 오류(잠김·거부)는 「없음」이 아니라 「읽지 못함」이고 그 이유를 싣는다.
#[test]
fn a_store_that_cannot_be_read_is_not_shown_as_missing() {
    let config = talkloft_config::settings::initial_settings(Platform::MacOs)
        .to_config_set(Platform::MacOs)
        .unwrap()
        .value;
    let secrets = Secrets::new(Arc::new(LockedStore), |_| None::<OsString>);
    let keys = api_key_status(&config, &secrets);
    let KeyState::Unreadable { reason } = &anthropic(&keys).state else {
        panic!("{keys:?}");
    };
    assert!(
        reason.contains("user interaction is not allowed"),
        "{reason}"
    );
    assert!(reason.contains("anthropic"), "{reason}");
    assert_eq!(
        serde_json::to_value(&anthropic(&keys).state).unwrap()["kind"],
        "unreadable"
    );
}

/// 환경 변수 참조(`env:<변수>`)도 있음·없음·읽지 못함을 나눈다.
#[test]
fn an_env_reference_is_present_missing_or_unreadable() {
    let mut config = talkloft_config::settings::initial_settings(Platform::MacOs)
        .to_config_set(Platform::MacOs)
        .unwrap()
        .value;
    for provider in config.config.llm.providers.values_mut() {
        provider.api_key = Some(SecretRef::Env("TALKLOFT_SCREEN_KEY".into()));
    }
    let unset = Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>);
    let set = Secrets::new(Arc::new(MemorySecretStore::new()), |name| {
        (name == "TALKLOFT_SCREEN_KEY").then(|| OsString::from("sk-CANARY-env-12"))
    });
    let key = |secrets: &Secrets| api_key_status(&config, secrets).remove(0);
    assert_eq!(key(&unset).source, KeySource::Env);
    assert_eq!(key(&unset).state, KeyState::Missing);
    assert_eq!(key(&set).state, KeyState::Present);

    // 변수는 있지만 값이 UTF-8 이 아니면 「없음」이 아니라 「읽지 못함」이다. 그런 값은 unix 에서만 만들 수 있다.
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let garbled = Secrets::new(Arc::new(MemorySecretStore::new()), |name| {
            (name == "TALKLOFT_SCREEN_KEY").then(|| OsString::from_vec(vec![b's', b'k', 0xff]))
        });
        let KeyState::Unreadable { reason } = key(&garbled).state else {
            panic!("{:?}", key(&garbled));
        };
        assert!(reason.contains("TALKLOFT_SCREEN_KEY"), "{reason}");
        assert!(
            !reason.contains("sk"),
            "값의 일부가 이유에 실렸다: {reason}"
        );
    }
}

#[test]
fn providers_sharing_one_key_reference_show_as_one_key() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let mut config = stored(&runtime).config;
    config["llm"]["providers"]["anthropic-slow"] = json!({
        "type": "anthropic",
        "model": "m",
        "api_key": "keychain:anthropic",
    });
    runtime
        .write_settings(Edit::Import(Change::ReplaceParts(vec![PartValue::Config(
            config,
        )])))
        .unwrap();
    let keys: Vec<_> = keys(&runtime)
        .into_iter()
        .filter(|k| k.name == "anthropic")
        .collect();
    assert_eq!(
        keys.len(),
        1,
        "같은 참조는 한 줄이다(화면의 React key 도 겹치지 않는다)"
    );
    assert_eq!(keys[0].providers, ["anthropic-fast", "anthropic-slow"]);
}

// --- 내용 디버그 (logging.md 「내용 디버그 모드」, 구현 안내 작업 14) --------------------------------

#[test]
fn content_debug_buttons_write_now_plus_the_hours_or_now_to_switch_off() {
    let now: Timestamp = "2026-10-14T05:00:00Z".parse().unwrap();
    let seoul = TimeZone::get("Asia/Seoul").unwrap();
    let until = |change: Change| match change {
        Change::SetKey { path, value } => {
            assert_eq!(path, KeyPath::parse(content_debug::UNTIL_KEY));
            value
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(
        until(content_debug_change(Some(1), now, &seoul).unwrap()),
        json!("2026-10-14T15:00:00+09:00")
    );
    assert_eq!(
        until(content_debug_change(Some(24), now, &seoul).unwrap()),
        json!("2026-10-15T14:00:00+09:00")
    );
    // 끄기는 지금 시각이다(null 이 아니다 — 꺼진 시각을 남긴다).
    assert_eq!(
        until(content_debug_change(None, now, &seoul).unwrap()),
        json!("2026-10-14T14:00:00+09:00")
    );
    assert!(content_debug_change(Some(2), now, &seoul).is_err());
}

#[test]
fn switching_content_debug_on_and_off_moves_the_tray_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let options = LogOptions::new(
        LogKind::App,
        dir.path().join("data/logs"),
        &runtime.assembly().config().config.logging,
    );
    let (_dispatch, logging) = logging::build(options, Arc::new(SystemClock)).unwrap();
    let press = |hours: Option<i64>| {
        let now = Timestamp::now();
        let change = content_debug_change(hours, now, &TimeZone::system()).unwrap();
        let written = runtime.write_settings(Edit::ContentDebug(change)).unwrap();
        // 앱의 `Services::after_settings_change` 와 같은 길(그 뒤 `refresh_content_debug` 가 트레이를 맞춘다).
        crate::reload::apply_outcome(&runtime, &written.outcome, |c| logging.apply_config(c));
        (now, content_debug::current(Some(&logging.content())))
    };

    let (_, on) = press(Some(1));
    assert!(on.active);
    assert!(
        content_debug::tray_text(&on, crate::ui_language::Lang::Ko).is_some(),
        "트레이 맨 위 항목"
    );

    let (now, off) = press(None);
    assert!(!off.active);
    assert_eq!(
        content_debug::tray_text(&off, crate::ui_language::Lang::Ko),
        None
    );
    // 끄기가 저장한 값은 그 시각이다. 앱은 이 값을 지우지 않는다.
    let stored_until: Timestamp = config_at(&stored(&runtime), "logging.content_debug_until")
        .and_then(Value::as_str)
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(stored_until.as_second(), now.as_second());
    // 내용 디버그 버튼도 변경 기록을 남기지 않는다.
    assert!(runtime.settings_changes(10).unwrap().is_empty());
}

// --- 가져오기·되돌리기 (config.md 「YAML 가져오기·내보내기」) -------------------------------------

#[test]
fn an_import_is_previewed_then_written_and_can_be_undone() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    // 새 설정 DB 의 사용자 사전은 비어 있다(D-76). 순서 바뀜을 보려고 용어 둘을 먼저 넣는다.
    for term in ["React", "useEffect"] {
        saved(edit(&runtime, ScreenEdit::AddTerm { term: term.into() }));
    }
    let before = stored(&runtime);
    let mut vocabulary = before.dictionary.vocabulary.clone();
    vocabulary.reverse();
    vocabulary.push("Vite".into());
    let folder = dir.path().join("picked");
    fs::create_dir_all(&folder).unwrap();
    let yaml = format!(
        "version: 1\nvocabulary: {}\n",
        serde_json::to_string(&vocabulary).unwrap()
    );
    fs::write(folder.join("dictionary.yaml"), yaml).unwrap();

    let imported = prepare_import(
        std::slice::from_ref(&folder),
        false,
        &before,
        Platform::MacOs,
    )
    .unwrap();
    let parts = preview_view(&imported.preview);
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].part, "dictionary");
    assert_eq!(parts[0].file, "dictionary.yaml");
    assert_eq!(parts[0].vocabulary.added, ["Vite"]);
    assert!(parts[0].vocabulary.reordered, "순서 바뀜도 보인다");
    assert_eq!(stored(&runtime), before, "미리보기는 쓰지 않는다");

    let pending = Pending::default();
    let token = pending.hold_import(imported.change.clone());
    assert_eq!(pending.take_import(token.wrapping_add(1)), None);
    let change = pending.take_import(token).unwrap();
    assert_eq!(pending.take_import(token), None, "한 번만 쓴다");
    runtime.write_settings(Edit::Import(change)).unwrap();
    assert_eq!(stored(&runtime).dictionary.vocabulary, vocabulary);

    let history = runtime.settings_changes(50).unwrap();
    let line = change_view(&history[0], &TimeZone::UTC);
    assert_eq!(line.source, "import");
    assert_eq!(line.kinds, ["dictionary"]);

    let record = runtime.settings_change(&history[0].id).unwrap().unwrap();
    let undo =
        undo_preview_view(&stored(&runtime), record, Platform::MacOs, &TimeZone::UTC).unwrap();
    assert!(undo.errors.is_empty());
    assert_eq!(undo.parts[0].vocabulary.removed, ["Vite"]);
    assert!(undo.parts[0].vocabulary.reordered);
    runtime.write_settings(Edit::Undo(history[0].id)).unwrap();
    assert_eq!(stored(&runtime), before);
    // 되돌리기도 기록에 남는다.
    let history = runtime.settings_changes(50).unwrap();
    assert_eq!(change_view(&history[0], &TimeZone::UTC).source, "undo");
}

/// 꼴 밖 릴레이 ID 가 든 백업 YAML 을 새 기기(처음 값의 설정 DB)로 가져오면 가져오기 전체를 거절한다. 미리보기가 먼저
/// 그 키(`pipeline.relays.<id>`)와 할 일을 코드(`new_relay_id`)로 알리고, 미리보기를 건너뛴 쓰기도 같은 코드로 거절한다.
#[test]
fn a_backup_with_a_relay_id_outside_the_shape_is_refused_with_its_key_and_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    // 지금 설정에 꼴 밖 ID 의 릴레이만 더한 백업(JSON 은 YAML 이다).
    let backup = |id: &str| {
        let mut config = before.config.clone();
        config.entry("version").or_insert(json!(1));
        config.insert(
            "pipeline".into(),
            json!({ "relays": { id: { "base_url": "https://relay.example.ts.net", "token": format!("keychain:relay-{id}") } } }),
        );
        serde_json::to_string_pretty(&config).unwrap()
    };
    let file = dir.path().join("config.yaml");
    fs::write(&file, backup("My.Relay")).unwrap();

    let rejected =
        prepare_import(std::slice::from_ref(&file), false, &before, Platform::MacOs).unwrap_err();
    assert!(rejected.messages.is_empty(), "{rejected:?}");
    assert_eq!(rejected.errors.len(), 1, "{rejected:?}");
    let error = &rejected.errors[0];
    assert_eq!(error.path, r#"pipeline.relays["My.Relay"]"#);
    assert_eq!(
        error.code,
        Some(FieldErrorCode::NewRelayId {
            id: "My.Relay".into()
        })
    );
    assert!(
        error.message.contains("`pipeline.relays.My.Relay`"),
        "{}",
        error.message
    );
    assert!(
        error.message.contains("다시 가져오세요"),
        "{}",
        error.message
    );

    // 미리보기를 건너뛰어도(그사이 바뀐 등) 쓰기 경로가 같은 코드로 거절하고 아무것도 쓰지 않는다.
    let mut forced = before.clone();
    forced.config.insert(
        "pipeline".into(),
        json!({ "relays": { "My.Relay": { "base_url": "https://relay.example.ts.net", "token": "keychain:relay-My.Relay" } } }),
    );
    let saved = save(
        |edit| runtime.write_settings(edit),
        Edit::Import(Change::ReplaceParts(vec![PartValue::Config(
            forced.config.clone(),
        )])),
        || unreachable!("거절되면 화면 값을 다시 읽지 않는다"),
    )
    .unwrap();
    let Saved::Rejected { errors } = saved else {
        panic!("{saved:?}");
    };
    assert_eq!(
        errors.iter().map(|e| e.code.clone()).collect::<Vec<_>>(),
        [Some(FieldErrorCode::NewRelayId {
            id: "My.Relay".into()
        })]
    );
    assert_eq!(stored(&runtime), before);

    // 꼴 안의 ID 로 고친 파일은 미리보기를 지난다.
    fs::write(&file, backup("my-relay")).unwrap();
    prepare_import(std::slice::from_ref(&file), false, &before, Platform::MacOs).unwrap();
}

#[test]
fn an_import_that_fails_validation_shows_where_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    let file = dir.path().join("config.yaml");
    fs::write(&file, "version: 1\nstt:\n  default: nowhere\n").unwrap();

    let messages = prepare_import(std::slice::from_ref(&file), false, &before, Platform::MacOs)
        .unwrap_err()
        .messages;
    assert!(
        messages.iter().any(|m| m.contains("config.yaml")),
        "{messages:?}"
    );
    // 합치기는 프로필과 사전만.
    let messages = prepare_import(std::slice::from_ref(&file), true, &before, Platform::MacOs)
        .unwrap_err()
        .messages;
    assert!(!messages.is_empty());
    assert_eq!(stored(&runtime), before);
}

#[test]
fn undo_preview_shows_screen_edits_made_after_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let mut config = stored(&runtime).config;
    config.insert("vad".into(), json!({ "pause_ms": 450 }));
    runtime
        .write_settings(Edit::Import(Change::ReplaceParts(vec![PartValue::Config(
            config,
        )])))
        .unwrap();
    let id = runtime.settings_changes(1).unwrap()[0].id;
    // 기록 뒤에 화면에서 바꾼 같은 몫의 값도 함께 되돌아간다 — 미리보기가 그것을 보인다.
    saved(edit(
        &runtime,
        ScreenEdit::SetInputDevice { name: "USB".into() },
    ));
    let record = runtime.settings_change(&id).unwrap().unwrap();
    let undo =
        undo_preview_view(&stored(&runtime), record, Platform::MacOs, &TimeZone::UTC).unwrap();
    let keys = &undo.parts[0].keys;
    // 한쪽에만 있는 맵은 그 맵의 키 경로 하나로 센다(config `preview`).
    assert_eq!(keys.removed, ["audio", "vad"], "{keys:?}");
    assert!(undo.errors.is_empty());
    assert_eq!(undo.change.kinds, ["config"]);
}

#[test]
fn undo_preview_refuses_when_another_part_now_depends_on_the_undone_values() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    // 기기 설정에 LLM 제공자 `extra` 를 더해 가져오고(기록 1), 그 제공자를 쓰는 프로필을 합쳐 가져온다(기록 2).
    let mut config = stored(&runtime).config;
    config["llm"]["providers"]["extra"] = json!({
        "type": "openai_compatible",
        "base_url": "http://localhost:1/v1",
        "model": "m",
    });
    runtime
        .write_settings(Edit::Import(Change::ReplaceParts(vec![PartValue::Config(
            config,
        )])))
        .unwrap();
    let first = runtime.settings_changes(1).unwrap()[0].id;
    let profile = Entry {
        key: "uses_extra".into(),
        body: json!({ "name": "P", "llm": { "chain": ["extra"] } })
            .as_object()
            .unwrap()
            .clone(),
    };
    runtime
        .write_settings(Edit::Import(Change::MergeItems {
            profiles: Some(talkloft_config::settings::ProfilesValue {
                document: Map::new(),
                items: vec![profile],
            }),
            dictionary: None,
        }))
        .unwrap();
    let before = stored(&runtime);

    // 기록 1 을 되돌리면 프로필이 모르는 제공자를 가리킨다: 미리보기가 오류를 보이고, 쓰기 경로도 거부한다.
    let record = runtime.settings_change(&first).unwrap().unwrap();
    let undo = undo_preview_view(&before, record, Platform::MacOs, &TimeZone::UTC).unwrap();
    assert!(
        undo.errors.iter().any(|e| e.contains("extra")),
        "{:?}",
        undo.errors
    );
    let error = runtime.write_settings(Edit::Undo(first)).unwrap_err();
    assert!(matches!(
        error,
        SettingsWriteError::Write(WriteError::Invalid(_))
    ));
    assert_eq!(stored(&runtime), before);
}

// --- 내보내기 ---------------------------------------------------------------------------------

#[test]
fn export_overwrites_existing_files_only_when_approved() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let files = export_files(
        &stored(&runtime),
        &parts_named(&[]).unwrap(),
        Platform::MacOs,
    );
    let folder = dir.path().join("out");
    fs::create_dir_all(&folder).unwrap();

    let targets = export_targets(&folder, &files);
    assert!(targets.iter().any(|t| t.file == "config.yaml" && !t.exists));
    let written = write_export(&folder, &files, &[]).unwrap();
    assert!(written.contains(&"config.yaml".to_owned()));
    assert!(folder.join("config.yaml").is_file());

    // 같은 이름 파일이 있는데 승인하지 않았으면 아무것도 쓰지 않는다.
    fs::write(folder.join("config.yaml"), "사람이 고친 파일").unwrap();
    fs::remove_file(folder.join("dictionary.yaml")).unwrap();
    assert!(
        export_targets(&folder, &files)
            .iter()
            .any(|t| t.file == "config.yaml" && t.exists)
    );
    assert_eq!(
        write_export(&folder, &files, &[]).unwrap_err(),
        CommandError::ExportExists {
            files: vec![
                "config.yaml".into(),
                "profiles.yaml".into(),
                "prompts/styles.yaml".into(),
                "prompts/examples.yaml".into()
            ]
        }
    );
    // 승인한 목록에 없는 파일이 있어도 그렇다(미리보기 뒤에 생긴 파일).
    assert_eq!(
        write_export(&folder, &files, &["profiles.yaml".into()]).unwrap_err(),
        CommandError::ExportExists {
            files: vec![
                "config.yaml".into(),
                "prompts/styles.yaml".into(),
                "prompts/examples.yaml".into()
            ]
        }
    );
    assert_eq!(
        fs::read_to_string(folder.join("config.yaml")).unwrap(),
        "사람이 고친 파일"
    );
    assert!(
        !folder.join("dictionary.yaml").exists(),
        "하나도 쓰지 않는다"
    );

    // 승인하면 바꿔치기로 덮어쓰고 임시 파일을 남기지 않는다.
    let approved: Vec<String> = export_targets(&folder, &files)
        .into_iter()
        .filter(|t| t.exists)
        .map(|t| t.file)
        .collect();
    assert!(approved.contains(&"config.yaml".to_owned()));
    write_export(&folder, &files, &approved).unwrap();
    assert_ne!(
        fs::read_to_string(folder.join("config.yaml")).unwrap(),
        "사람이 고친 파일"
    );
    let leftovers: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("tmp") || name.starts_with('.'))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");

    // 내보낸 폴더를 그대로 가져오면 같은 설정이다(바뀌는 것 없음).
    let imported = prepare_import(
        std::slice::from_ref(&folder),
        false,
        &stored(&runtime),
        Platform::MacOs,
    )
    .unwrap();
    assert_eq!(imported.settings, stored(&runtime));
    assert!(parts_named(&["nope".into()]).is_err());
}

#[test]
fn an_undo_is_confirmed_only_with_the_token_of_the_preview_it_showed() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    runtime
        .write_settings(Edit::Import(Change::AddTerm("first".into())))
        .unwrap();
    runtime
        .write_settings(Edit::Import(Change::AddTerm("second".into())))
        .unwrap();
    let changes = runtime.settings_changes(2).unwrap();
    let pending = Pending::default();
    let older = pending.hold_undo(changes[1].id);
    // 그사이 다른 기록의 미리보기를 열었으면 앞 표로는 되돌리지 않는다.
    let newer = pending.hold_undo(changes[0].id);
    assert_eq!(pending.take_undo(older), None);
    assert_eq!(pending.take_undo(newer), Some(changes[0].id));
    assert_eq!(pending.take_undo(newer), None, "한 번만 쓴다");
    // 가져오기 표와 되돌리기 표는 서로를 지우지 않는다.
    let undo = pending.hold_undo(changes[1].id);
    let import = pending.hold_import(Change::AddTerm("x".into()));
    assert_eq!(pending.take_undo(undo), Some(changes[1].id));
    assert!(pending.take_import(import).is_some());
}

#[test]
fn an_export_plan_token_is_taken_once() {
    let pending = Pending::default();
    let token = pending.hold_export(PathBuf::from("/x"), vec![Part::Config]);
    assert_eq!(pending.take_export(token + 1), None);
    assert_eq!(
        pending.take_export(token),
        Some((PathBuf::from("/x"), vec![Part::Config]))
    );
    assert_eq!(pending.take_export(token), None);
}

#[test]
fn change_lines_use_the_user_time_zone() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    runtime
        .write_settings(Edit::Import(Change::AddTerm("x".into())))
        .unwrap();
    let change = &runtime.settings_changes(1).unwrap()[0];
    let line = change_view(change, &TimeZone::UTC);
    assert_eq!(line.id, change.id.to_string());
    let expected = Timestamp::from_millisecond(change.created_at.0)
        .unwrap()
        .to_zoned(TimeZone::UTC)
        .strftime("%Y-%m-%d %H:%M:%S")
        .to_string();
    assert_eq!(line.at_local, expected);
}

#[test]
fn edits_from_the_ui_deserialize_from_their_json_shape() {
    let edit: ScreenEdit = serde_json::from_value(json!({
        "kind": "reset",
        "field": { "hotkey": "paste_last" }
    }))
    .unwrap();
    assert_eq!(
        edit,
        ScreenEdit::Reset {
            field: ScreenField::Hotkey(HotkeyName::PasteLast)
        }
    );
    let edit: ScreenEdit = serde_json::from_value(json!({
        "kind": "put_replacement",
        "replacement": { "match": "a", "to": "b", "regex": false, "particles": true }
    }))
    .unwrap();
    assert!(matches!(edit, ScreenEdit::PutReplacement { .. }));
    let edit: ScreenEdit =
        serde_json::from_value(json!({ "kind": "reset", "field": "language" })).unwrap();
    assert_eq!(
        edit,
        ScreenEdit::Reset {
            field: ScreenField::Language
        }
    );
}

// --- 「통계」의 타이핑 속도 (stats-dashboard.md 「지표」) -----------------------------------------------

#[test]
fn typing_speed_is_one_key_and_resets_to_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    let first = view(&runtime);
    assert_eq!(first.typing_cpm.value, 300);
    assert_eq!(first.typing_cpm.origin, Origin::Default);

    let (view, _) = saved(edit(&runtime, ScreenEdit::SetTypingCpm { cpm: 420 }));
    assert_eq!(
        stored(&runtime),
        with_key(&before, "stats.typing_cpm", Some(json!(420)))
    );
    assert_eq!(view.typing_cpm.value, 420);
    assert_eq!(view.typing_cpm.origin, Origin::Stored);

    assert_eq!(
        rejected(edit(&runtime, ScreenEdit::SetTypingCpm { cpm: 0 })),
        ["config: stats.typing_cpm: 타이핑 속도는 1 이상이어야 합니다"]
    );

    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::Reset {
            field: ScreenField::TypingCpm,
        },
    ));
    assert_eq!(stored(&runtime), before, "기본값으로: 키를 지운다");
    assert_eq!(view.typing_cpm.origin, Origin::Default);

    // 내장 기본값과 같은 값으로 바꾸면 굳히지 않고 키를 지운다.
    saved(edit(&runtime, ScreenEdit::SetTypingCpm { cpm: 420 }));
    let (view, _) = saved(edit(&runtime, ScreenEdit::SetTypingCpm { cpm: 300 }));
    assert_eq!(
        stored(&runtime),
        before,
        "기본값과 같은 값은 저장하지 않는다"
    );
    assert_eq!(view.typing_cpm.origin, Origin::Default);
    assert_eq!(view.typing_cpm.value, 300);
}

// --- 홈의 화면 언어 (D-70 「언어 고르기」) -----------------------------------------------------

/// `ko`·`en` 은 그 값을 쓰고 `system` 은 키를 지운다. 실행 중 화면 언어(`Runtime::ui`)도 함께 바뀌고, 받아쓰기 흐름의
/// 구성(`assembly().config()`)에는 오지 않는다.
#[test]
fn ui_language_writes_one_key_and_system_clears_it() {
    use talkloft_config::config_file::{UiConfig, UiLanguage};
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    let first = view(&runtime);
    assert_eq!(first.ui_language.value, "system");
    assert_eq!(first.ui_language.origin, Origin::Default);

    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::SetUiLanguage {
            language: "en".into(),
        },
    ));
    assert_eq!(
        stored(&runtime),
        with_key(&before, "ui.language", Some(json!("en")))
    );
    assert_eq!(view.ui_language.value, "en");
    assert_eq!(view.ui_language.origin, Origin::Stored);
    assert_eq!(runtime.ui().language, UiLanguage::En);
    assert_eq!(runtime.assembly().config().config.ui, UiConfig::default());

    assert_eq!(
        rejected(edit(
            &runtime,
            ScreenEdit::SetUiLanguage {
                language: "fr".into(),
            },
        )),
        ["config: ui.language: 알 수 없는 화면 언어입니다: `fr`"]
    );

    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::SetUiLanguage {
            language: "system".into(),
        },
    ));
    assert_eq!(stored(&runtime), before, "시스템 언어 따르기: 키를 지운다");
    assert_eq!(view.ui_language.value, "system");
    assert_eq!(view.ui_language.origin, Origin::Default);
    assert_eq!(runtime.ui().language, UiLanguage::System);
}

/// 업데이트 자동 확인(distribution.md 「자동 업데이트」): 처음에는 꺼짐이고, 켜면 `updates.auto_check: true` 하나를 쓰고,
/// 끄면 그 키를 지운다(내장 기본값이 꺼짐이라 `false` 로 굳히지 않는다).
#[test]
fn auto_update_check_starts_off_and_writes_one_key() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    assert!(!runtime.assembly().config().config.updates.auto_check);

    saved(edit(&runtime, ScreenEdit::SetAutoUpdateCheck { on: true }));
    assert_eq!(
        stored(&runtime),
        with_key(&before, "updates.auto_check", Some(json!(true)))
    );
    assert!(runtime.assembly().config().config.updates.auto_check);

    saved(edit(&runtime, ScreenEdit::SetAutoUpdateCheck { on: false }));
    assert_eq!(stored(&runtime), before, "끄기: 키를 지운다");
    assert!(!runtime.assembly().config().config.updates.auto_check);
}

/// 업데이트 채널(distribution.md 「업데이트 채널」): 처음에는 정식이고, 시험을 고르면 키 하나를 쓰고, 정식은 그 키를 지운다.
#[test]
fn the_update_channel_starts_stable_and_writes_one_key() {
    use crate::updater::UpdateChannel;
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    let channel = || UpdateChannel::from(runtime.assembly().config().config.updates.channel);
    assert_eq!(channel(), UpdateChannel::Stable);

    let pick = |channel| saved(edit(&runtime, ScreenEdit::SetUpdateChannel { channel }));
    pick(UpdateChannel::Preview);
    assert_eq!(
        stored(&runtime),
        with_key(&before, "updates.channel", Some(json!("preview")))
    );
    assert_eq!(channel(), UpdateChannel::Preview);

    pick(UpdateChannel::Stable);
    assert_eq!(stored(&runtime), before, "정식: 키를 지운다");
    assert_eq!(channel(), UpdateChannel::Stable);
}

/// 저장은 했지만 실행 중 구성을 만들지 못했으면 그 이유가 경고 줄로 실린다(설정 화면과 첫 실행 안내가 같이 쓴다).
#[test]
fn an_assembly_error_after_saving_is_a_warning_line() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let loaded = runtime.stored_settings().unwrap();
    let written = SettingsWritten {
        written: talkloft_runtime::settings::Written {
            before: loaded.settings.clone(),
            loaded,
            change: None,
        },
        outcome: talkloft_runtime::ReloadOutcome {
            applied: false,
            diagnostics: talkloft_config::Diagnostics(Vec::new()),
            assembly_error: Some(talkloft_runtime::AssemblyError::UnknownLlmProvider(
                "gone".into(),
            )),
            key_problems: Vec::new(),
        },
    };
    let warnings = written_warnings(&written);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].contains("반영하지 못해") && warnings[0].contains("gone"),
        "{warnings:?}"
    );
}

// --- 받아쓰기 언어 팩(D-76 작업 C) -------------------------------------------------------------

/// 혼용 칸 없는 가져온 팩 `ja`(내장 한국어 팩의 바탕 칸을 빌린다).
fn ja_pack() -> talkloft_config::packs::LanguagePack {
    let mut pack = talkloft_config::packs::bundled_pack("ko").unwrap().clone();
    pack.id = "ja".into();
    pack.name.ko = "일본어".into();
    pack.mixed.clear();
    pack.tests.replacements.clear();
    pack
}

#[test]
fn switching_the_dictation_pack_drops_mixed_languages_the_new_pack_lacks() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = view(&runtime);
    assert_eq!(before.dictation.primary, "ko");
    assert_eq!(before.dictation.mixed, ["en"]);
    assert_eq!(before.dictation.origin, Origin::Default);
    // 내장 팩 둘. 안정 팩(`ko`)이 실험 팩(`en`)보다 먼저다(`id` 순이 아니다).
    let ids: Vec<(&str, bool)> = before
        .dictation
        .packs
        .iter()
        .map(|p| (p.id.as_str(), p.experimental))
        .collect();
    assert_eq!(ids, [("ko", false), ("en", true)]);

    let refused = rejected_errors(edit(
        &runtime,
        ScreenEdit::SetPrimaryPack { id: "ja".into() },
    ));
    assert_eq!(
        refused[0].code,
        Some(FieldErrorCode::PackNotHere { id: "ja".into() })
    );

    runtime
        .write_settings(Edit::Import(Change::PutLanguagePack(Box::new(ja_pack()))))
        .unwrap();
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::SetPrimaryPack { id: "ja".into() },
    ));
    assert_eq!(view.dictation.primary, "ja");
    assert!(
        view.dictation.mixed.is_empty(),
        "ja 에 없는 en 은 같은 쓰기에서 뺀다"
    );
    assert_eq!(view.dictation.origin, Origin::Stored);
    assert_eq!(
        view.language.value.as_deref(),
        Some("ko"),
        "STT 언어는 팩을 따른다"
    );
    // 가져온 안정 팩도 실험 팩보다 먼저이고, 안정 팩끼리는 `id` 순이다.
    let order: Vec<&str> = view.dictation.packs.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(order, ["ja", "ko", "en"]);
    let ja = view.dictation.packs.iter().find(|p| p.id == "ja").unwrap();
    assert_eq!(ja.origin, language::PackOrigin::Imported);

    // 한국어로 돌아가면 기본값과 같은 키는 지운다(섞어 쓰는 언어는 사람이 다시 켠다).
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::SetPrimaryPack { id: "ko".into() },
    ));
    assert!(view.dictation.mixed.is_empty());
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::SetMixedLanguages {
            codes: vec!["en".into()],
        },
    ));
    assert_eq!(view.dictation.origin, Origin::Default);
    assert!(stored(&runtime).dictionary.language.is_empty());

    let refused = rejected_errors(edit(
        &runtime,
        ScreenEdit::SetMixedLanguages {
            codes: vec!["fr".into()],
        },
    ));
    assert_eq!(
        refused[0].code,
        Some(FieldErrorCode::MixedNotInPack { value: "fr".into() })
    );
    let refused = rejected_errors(edit(
        &runtime,
        ScreenEdit::SetMixedLanguages {
            codes: vec!["en".into(), "ja".into(), "fr".into()],
        },
    ));
    assert_eq!(refused[0].code, Some(FieldErrorCode::TooManyMixed));
}

#[test]
fn auto_detect_writes_null_and_turning_it_off_follows_the_pack() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let (view, _) = saved(edit(&runtime, ScreenEdit::SetAutoDetect { on: true }));
    assert!(view.dictation.auto_detect);
    assert_eq!(view.language.value, None);
    let (view, _) = saved(edit(&runtime, ScreenEdit::SetAutoDetect { on: false }));
    assert!(!view.dictation.auto_detect);
    assert_eq!(view.dictation.stt_origin, Origin::Default);
    assert_eq!(view.language.value.as_deref(), Some("ko"));
}

#[test]
fn the_pack_group_hides_copies_and_shows_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let group = view(&runtime).pack_dictionary.unwrap();
    assert_eq!(group.pack_id, "ko");
    assert!(
        group
            .items
            .iter()
            .all(|i| i.state == language::PackItemStateView::Active)
    );
    let rule = |view: &ScreenView, key: &str| {
        view.pack_dictionary
            .as_ref()
            .unwrap()
            .items
            .iter()
            .find(|i| i.key == key)
            .unwrap()
            .clone()
    };
    let kind = language::PackItemKindView::Replacements;

    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::HidePackItem {
            item: kind,
            key: "리액트".into(),
        },
    ));
    assert_eq!(
        rule(&view, "리액트").state,
        language::PackItemStateView::Hidden
    );
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::UnhidePackItem {
            item: kind,
            key: "리액트".into(),
        },
    ));
    assert_eq!(
        rule(&view, "리액트").state,
        language::PackItemStateView::Active
    );

    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::CopyPackItem {
            item: kind,
            key: "리액트".into(),
        },
    ));
    let copied = rule(&view, "리액트");
    assert_eq!(copied.state, language::PackItemStateView::Overridden);
    assert!(!copied.user_differs, "복사한 값은 팩 값과 같다");
    let mine = view
        .replacements
        .iter()
        .find(|r| r.pattern == "리액트")
        .unwrap();
    assert_eq!(mine.to, "React");

    let refused = rejected_errors(edit(
        &runtime,
        ScreenEdit::CopyPackItem {
            item: kind,
            key: "없는 말".into(),
        },
    ));
    assert_eq!(refused[0].code, Some(FieldErrorCode::PackItemGone));

    // 「팩 값이 바뀜」은 상태 파일의 바뀐 키 중 덮어쓴 것만이다.
    let mut state = talkloft_runtime::settings::pack_notice::PackState::default();
    let set = runtime.stored_settings().unwrap().set;
    talkloft_runtime::settings::pack_notice::observe(&mut state, &set);
    let mut newer = set.as_ref().clone();
    let mut ko = talkloft_config::packs::bundled_pack("ko").unwrap().clone();
    ko.revision = 2;
    for rule in &mut ko.mixed.get_mut("en").unwrap().dictionary.replacements {
        rule.to.push_str(".js");
    }
    newer.language_packs = vec![ko];
    talkloft_runtime::settings::pack_notice::observe(&mut state, &newer);
    let mut group = Some(view.pack_dictionary.clone().unwrap());
    language::mark_pack_changed(&mut group, &state);
    let group = group.unwrap();
    let marked: Vec<&str> = group
        .items
        .iter()
        .filter(|i| i.pack_changed)
        .map(|i| i.key.as_str())
        .collect();
    assert_eq!(marked, ["리액트"], "바뀐 치환 중 덮어쓴 것 하나");
}

#[test]
fn removing_an_imported_pack_from_the_screen_is_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let mut ko = talkloft_config::packs::bundled_pack("ko").unwrap().clone();
    ko.revision = 0;
    ko.changelog.retain(|c| c.revision == 0);
    ko.changelog.push(talkloft_config::packs::ChangelogEntry {
        revision: 0,
        note: "old".into(),
    });
    let mut older = talkloft_config::packs::bundled_pack("ko").unwrap().clone();
    older.revision = 1;
    older.status = talkloft_config::packs::PackStatus::Experimental;
    runtime
        .write_settings(Edit::Import(Change::PutLanguagePack(Box::new(older))))
        .unwrap();
    let choice = view(&runtime);
    let ko_choice = choice
        .dictation
        .packs
        .iter()
        .find(|p| p.id == "ko")
        .unwrap();
    assert_eq!(ko_choice.origin, language::PackOrigin::Imported);
    assert!(ko_choice.shadows_bundled);
    assert_eq!(
        ko_choice.newer_bundled, None,
        "같은 판이면 더 새 판이 아니다"
    );
    assert!(ko_choice.experimental);

    let before = runtime.settings_changes(50).unwrap().len();
    let (view, _) = saved(edit(
        &runtime,
        ScreenEdit::RemoveLanguagePack { id: "ko".into() },
    ));
    assert_eq!(
        view.dictation
            .packs
            .iter()
            .find(|p| p.id == "ko")
            .unwrap()
            .origin,
        language::PackOrigin::Bundled
    );
    let changes = runtime.settings_changes(50).unwrap();
    assert_eq!(
        changes.len(),
        before + 1,
        "지우기는 되돌릴 수 있게 기록한다"
    );
    assert_eq!(changes[0].kinds, ["language_packs"]);
    assert!(matches!(
        language::edit_for(Change::AddTerm("x".into())),
        Edit::Screen(_)
    ));
}
