//! 설정 화면 「프로필」 시험(config.md 「설정 화면: 프로필」, D-49). 임시 폴더의 `Runtime` 으로 화면과 같은 길(바꿀 것 →
//! 쓰기 경로 `Edit::Screen`)을 지난다.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use talkloft_config::settings::{Change, Settings};
use talkloft_config::{KeyPath, Platform};
use talkloft_engine::supervisor::SupervisorOptions;
use talkloft_runtime::secrets::MemorySecretStore;
use talkloft_runtime::settings::Edit;
use talkloft_runtime::{Paths, Runtime, RuntimeOptions, Secrets, SettingsSource};

use super::*;
use crate::settings_screen::{
    FieldError, HotkeyName, Saved, ScreenView, YieldView, save, screen_view,
};

fn start(root: &Path) -> Runtime {
    let options = RuntimeOptions {
        paths: Paths::new(root.join("data")),
        platform: Platform::MacOs,
        secrets: Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>),
        resource_dir: None,
        engine: SupervisorOptions::default(),
        settings: SettingsSource::Database,
    };
    Runtime::start(options).unwrap().0
}

fn stored(runtime: &Runtime) -> Settings {
    runtime.stored_settings().unwrap().settings
}

fn view(runtime: &Runtime) -> ProfilesView {
    screen_view(&runtime.stored_settings().unwrap()).profiles
}

fn edit(runtime: &Runtime, edit: ProfileEdit) -> Saved {
    let loaded = runtime.stored_settings().unwrap();
    let change = match profile_change(&edit, &loaded, Platform::MacOs) {
        Ok(change) => change,
        Err(errors) => return Saved::Rejected { errors },
    };
    save(
        |e| runtime.write_settings(e),
        Edit::Screen(change),
        || Ok(screen_view(&runtime.stored_settings().unwrap())),
    )
    .unwrap()
}

fn saved(result: Saved) -> ScreenView {
    match result {
        Saved::Saved { view, .. } => *view,
        Saved::Rejected { errors } => panic!("저장하지 않았다: {errors:?}"),
    }
}

fn rejected(result: Saved) -> Vec<FieldError> {
    match result {
        Saved::Rejected { errors } => errors,
        Saved::Saved { .. } => panic!("저장했다"),
    }
}

fn body(settings: &Settings, id: &str) -> serde_json::Map<String, Value> {
    settings
        .profiles
        .items
        .iter()
        .find(|e| e.key == id)
        .unwrap_or_else(|| panic!("no profile {id}"))
        .body
        .clone()
}

fn ids(settings: &Settings) -> Vec<String> {
    settings
        .profiles
        .items
        .iter()
        .map(|e| e.key.clone())
        .collect()
}

/// `id` 하나의 본문만 바뀌고, 나머지 프로필·다른 몫은 그대로다.
fn only_profile_changed(before: &Settings, after: &Settings, id: &str) {
    assert!(before.config == after.config, "기기 설정은 그대로다");
    assert!(before.dictionary == after.dictionary);
    assert_eq!(ids(before), ids(after));
    for other in ids(before).iter().filter(|other| *other != id) {
        assert!(body(before, other) == body(after, other), "{other}");
    }
}

fn get(id: &str, view: &ProfilesView) -> ProfileView {
    view.profiles
        .iter()
        .find(|p| p.id == id)
        .unwrap_or_else(|| panic!("no profile {id}"))
        .clone()
}

// --- 화면 값 ---------------------------------------------------------------------------------

#[test]
fn view_shows_the_default_profiles_as_stored() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let view = view(&runtime);
    assert_eq!(
        view.profiles
            .iter()
            .map(|p| p.id.as_str())
            .collect::<Vec<_>>(),
        ["ai_coding", "messenger", "document"]
    );
    assert_eq!(view.default.as_deref(), Some("messenger"));
    assert_eq!(view.styles, ["minimal", "casual", "polished"]);

    let ai = get("ai_coding", &view);
    assert_eq!(ai.hotkey.as_deref(), Some("right_cmd"));
    assert_eq!(ai.hotkey_mode, "hybrid");
    assert_eq!(ai.llm_method, Some(ProfileLlmMethod::LocalOnly));
    assert_eq!(ai.stt.provider.as_deref(), Some("local"));
    assert_eq!(ai.stt.model.as_deref(), Some("Qwen3-ASR-1.7B"));
    assert!(!ai.stt.loads_another_model && !ai.stt.custom);
    // D-80: 새 설치의 `ai_coding` 은 STT 언어를 적지 않아 기기 설정(그것도 생략이면 받아쓰기 언어 팩)을 따른다.
    assert_eq!(
        ai.language,
        ProfileLanguageView {
            follows: true,
            value: None
        }
    );
    assert!(ai.skip_llm_max_words_stored, "기본 YAML 은 4 를 적어 둔다");
    assert_eq!(ai.windows_exe, ["WindowsTerminal.exe"]);
    assert!(ai.android_package.is_empty());
    // 기본 프로필은 Android 패키지를 함께 가진다(D-75). 화면은 보이기만 한다.
    assert_eq!(
        get("messenger", &view).android_package,
        ["com.Slack", "com.kakao.talk", "com.discord"]
    );

    let messenger = get("messenger", &view);
    assert!(messenger.is_default && messenger.enabled);
    assert_eq!(messenger.llm_method, Some(ProfileLlmMethod::Follow));
    assert_eq!(messenger.style.as_deref(), Some("casual"));
    assert!(messenger.language.follows);
    assert_eq!(messenger.stt.provider, None);
    assert!(!messenger.skip_llm_max_words_stored);
    assert_eq!(messenger.skip_llm_max_words, 4);
    assert_eq!(messenger.on_focus_change, "clipboard");
    assert_eq!(messenger.output_mode, "auto");
    assert_eq!(messenger.restore, "receipt");
    assert_eq!(messenger.paste_keys, None);
}

/// 정리 방식: 꺼졌으면 「정리 안 함」, 체인이 없으면 「설정 화면 따름」, 넷과 다른 체인(`[]` 포함)은 「사용자 지정」.
#[test]
fn llm_method_of_a_profile() {
    let chain = |c: &[&str]| c.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        ProfileLlmMethod::of(true, None),
        Some(ProfileLlmMethod::Follow)
    );
    assert_eq!(
        ProfileLlmMethod::of(false, Some(&chain(&["local"]))),
        Some(ProfileLlmMethod::Off)
    );
    assert_eq!(
        ProfileLlmMethod::of(true, Some(&chain(&["anthropic-fast", "local"]))),
        Some(ProfileLlmMethod::ApiThenLocal)
    );
    assert_eq!(
        ProfileLlmMethod::of(true, Some(&chain(&["anthropic-fast"]))),
        Some(ProfileLlmMethod::ApiOnly)
    );
    assert_eq!(ProfileLlmMethod::of(true, Some(&chain(&[]))), None);
    assert_eq!(
        ProfileLlmMethod::of(true, Some(&chain(&["local", "anthropic-fast"]))),
        None
    );
}

/// 덮어쓰기(`hotkeys.profiles.<id>`)는 그 프로필에 보이고, 목록에 없는 프로필의 덮어쓰기는 따로 모인다.
#[test]
fn hotkey_overrides_are_shown_and_cleared_from_this_device() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    runtime
        .write_settings(Edit::Import(Change::Batch(vec![
            Change::SetKey {
                path: KeyPath::parse("hotkeys.profiles.ai_coding"),
                value: json!({ "keys": "ctrl+alt+j" }),
            },
            Change::SetKey {
                path: KeyPath::parse("hotkeys.profiles.messenger"),
                value: Value::Null,
            },
            Change::SetKey {
                path: KeyPath::parse("hotkeys.profiles.gone"),
                value: json!({ "keys": "ctrl+alt+g" }),
            },
        ])))
        .unwrap();
    let v = view(&runtime);
    assert_eq!(
        get("ai_coding", &v).hotkey_override,
        Some(HotkeyOverrideView {
            keys: Some("ctrl+alt+j".into())
        })
    );
    assert_eq!(
        get("messenger", &v).hotkey_override,
        Some(HotkeyOverrideView { keys: None })
    );
    assert_eq!(get("document", &v).hotkey_override, None);
    assert_eq!(v.orphan_overrides, ["gone"]);

    let before = stored(&runtime);
    let v = saved(edit(
        &runtime,
        ProfileEdit::ClearHotkeyOverride {
            id: "ai_coding".into(),
        },
    ))
    .profiles;
    assert_eq!(get("ai_coding", &v).hotkey_override, None);
    let after = stored(&runtime);
    assert!(before.profiles == after.profiles, "프로필 몫은 그대로다");
    assert!(
        after.config["hotkeys"]["profiles"]
            .get("ai_coding")
            .is_none()
    );
    assert!(
        after.config["hotkeys"]["profiles"]
            .get("messenger")
            .is_some()
    );
}

// --- 목록: 새로 만들기·복제·지우기·옮기기 ----------------------------------------------------------

#[test]
fn create_refuses_an_empty_or_taken_id_next_to_the_field() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    for id in ["", "  ", "messenger"] {
        let errors = rejected(edit(
            &runtime,
            ProfileEdit::Create {
                name: "새 프로필".into(),
                id: Some(id.into()),
                copy_from: None,
            },
        ));
        assert_eq!(errors[0].part, "profiles");
        assert_eq!(errors[0].path, "id", "{id:?}");
    }
    // `id` 를 고치지 않았으면 이름에서 만든다. 이름도 비면 이름 칸 옆 오류다.
    let errors = rejected(edit(
        &runtime,
        ProfileEdit::Create {
            name: "  ".into(),
            id: None,
            copy_from: None,
        },
    ));
    assert_eq!(
        (errors[0].part.as_str(), errors[0].path.as_str()),
        ("profiles", "name")
    );
    assert!(stored(&runtime) == before);

    saved(edit(
        &runtime,
        ProfileEdit::Create {
            name: " Slack ".into(),
            id: Some(" slack ".into()),
            copy_from: None,
        },
    ));
    let after = stored(&runtime);
    assert_eq!(ids(&after).last().map(String::as_str), Some("slack"));
    assert_eq!(
        body(&after, "slack"),
        json!({ "name": "Slack" }).as_object().unwrap().clone()
    );
}

/// 「자세히」에서 고친 `id` 도 이름에서 만든 `id` 와 같은 겹침 판정을 거친다: 대소문자만 다른 것, 남은 이 기기
/// 덮어쓰기(`hotkeys.profiles.<id>`)가 있는 것은 칸 옆 오류다.
#[test]
fn an_edited_id_is_refused_like_a_made_one() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    runtime
        .write_settings(Edit::Import(Change::SetKey {
            path: KeyPath::parse("hotkeys.profiles.slack"),
            value: Value::Null,
        }))
        .unwrap();
    let before = stored(&runtime);
    for id in ["Messenger", "slack", "SLACK"] {
        let errors = rejected(edit(
            &runtime,
            ProfileEdit::Create {
                name: "새 프로필".into(),
                id: Some(id.into()),
                copy_from: None,
            },
        ));
        assert_eq!(
            (errors[0].part.as_str(), errors[0].path.as_str()),
            ("profiles", "id"),
            "{id:?}"
        );
    }
    assert!(stored(&runtime) == before);
}

/// 「새로」는 이름 하나만 받고 `id` 는 이름에서 만든다(config.md 「설정 화면: 프로필」). 겹치면 뒤에 번호다.
#[test]
fn create_makes_the_id_from_the_name() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    for _ in 0..2 {
        saved(edit(
            &runtime,
            ProfileEdit::Create {
                name: "회의록".into(),
                id: None,
                copy_from: None,
            },
        ));
    }
    let after = stored(&runtime);
    assert_eq!(&ids(&after)[3..], ["hoeuirok", "hoeuirok_2"]);
    assert_eq!(body(&after, "hoeuirok_2")["name"], json!("회의록"));
}

/// 복제는 `id`·`name`·`hotkey` 를 빼고 복사하고, 작은 창에서 받은 이름을 쓴다(단축키는 겹친다).
#[test]
fn duplicate_copies_everything_but_id_name_and_hotkey() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let source = body(&stored(&runtime), "ai_coding");
    saved(edit(
        &runtime,
        ProfileEdit::Create {
            name: "AI 코딩 도구 사본".into(),
            id: None,
            copy_from: Some("ai_coding".into()),
        },
    ));
    let copy = body(&stored(&runtime), "ai_koding_dogu_sabon");
    let mut expected = source.clone();
    expected.remove("hotkey");
    expected.insert("name".into(), json!("AI 코딩 도구 사본"));
    assert!(copy == expected, "{copy:?}");
    assert!(source.contains_key("hotkey") && source.contains_key("name"));
}

/// 한글은 음절마다 로마자로, 영문·숫자는 소문자로 남기고, 띄어쓰기와 구분 기호는 `_` 하나, 나머지는 뺀다.
#[test]
fn ids_are_made_from_names() {
    let none = |_: &str| false;
    for (name, id) in [
        ("메신저", "mesinjeo"),
        ("문서", "munseo"),
        ("회의록", "hoeuirok"),
        ("꽃밭", "kkotbat"),
        ("AI 코딩 도구", "ai_koding_dogu"),
        ("Slack 용", "slack_yong"),
        ("Code.Review/v2", "code_review_v2"),
        ("  -- 메일 · 업무 --  ", "meil_eopmu"),
        ("Slack 😀", "slack"),
        ("😀", "profile"),
        ("ㅋㅋ", "profile"),
        ("", "profile"),
    ] {
        assert_eq!(profile_id_from_name(name, none), id, "{name:?}");
    }
    assert_eq!(
        profile_id_from_name(&"가".repeat(40), none).len(),
        MAX_MADE_ID_LEN
    );
}

/// 겹치면(대소문자 무시) 뒤에 `_2`, `_3`… 를 붙인다.
#[test]
fn a_made_id_that_is_taken_gets_a_number() {
    let taken = ["mesinjeo", "MESINJEO_2"];
    let is_taken = |id: &str| taken.iter().any(|t| t.eq_ignore_ascii_case(id));
    assert_eq!(profile_id_from_name("메신저", is_taken), "mesinjeo_3");
}

/// 목록에 없는 프로필의 이 기기 덮어쓰기(`hotkeys.profiles.<id>`)가 남은 `id` 는 만들지 않는다 — 새 프로필이 그 단축키를
/// 모르게 물려받는다.
#[test]
fn a_made_id_skips_ids_with_a_leftover_hotkey_override() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    runtime
        .write_settings(Edit::Import(Change::SetKey {
            path: KeyPath::parse("hotkeys.profiles.munseo"),
            value: Value::Null,
        }))
        .unwrap();
    // 대소문자만 다른 `id` 도 겹친 것으로 본다(가져오기로 넣은 `Mesinjeo`).
    saved(edit(
        &runtime,
        ProfileEdit::Create {
            name: String::new(),
            id: Some("Mesinjeo".into()),
            copy_from: None,
        },
    ));
    let loaded = runtime.stored_settings().unwrap();
    assert_eq!(made_profile_id(&loaded, "문서"), "munseo_2");
    assert_eq!(made_profile_id(&loaded, "messenger"), "messenger_2");
    assert_eq!(made_profile_id(&loaded, "메신저"), "mesinjeo_2");
}

#[test]
fn deleting_the_default_profile_clears_default_in_the_same_write() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let v = saved(edit(
        &runtime,
        ProfileEdit::Delete {
            id: "messenger".into(),
        },
    ))
    .profiles;
    assert_eq!(v.default, None);
    assert!(v.profiles.iter().all(|p| !p.is_default));
    let after = stored(&runtime);
    assert_eq!(ids(&after), ["ai_coding", "document"]);
    assert!(!after.profiles.document.contains_key("default"));
}

#[test]
fn moving_and_defaulting_change_only_the_order_and_default() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    saved(edit(
        &runtime,
        ProfileEdit::Move {
            id: "document".into(),
            up: true,
        },
    ));
    assert_eq!(
        ids(&stored(&runtime)),
        ["ai_coding", "document", "messenger"]
    );
    let v = saved(edit(
        &runtime,
        ProfileEdit::MakeDefault {
            id: "document".into(),
        },
    ))
    .profiles;
    assert_eq!(v.default.as_deref(), Some("document"));
    assert!(get("document", &v).is_default && !get("messenger", &v).is_default);
    let v = saved(edit(&runtime, ProfileEdit::ClearDefault)).profiles;
    assert_eq!(v.default, None);
}

/// 끌어 놓기는 놓을 때 한 번 쓴다. 놓은 자리가 끝을 넘으면 끝이다.
#[test]
fn moving_to_a_place_writes_the_order_once() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    saved(edit(
        &runtime,
        ProfileEdit::MoveTo {
            id: "document".into(),
            to: 0,
        },
    ));
    assert_eq!(
        ids(&stored(&runtime)),
        ["document", "ai_coding", "messenger"]
    );
    saved(edit(
        &runtime,
        ProfileEdit::MoveTo {
            id: "document".into(),
            to: 9,
        },
    ));
    assert_eq!(
        ids(&stored(&runtime)),
        ["ai_coding", "messenger", "document"]
    );
    let errors = rejected(edit(
        &runtime,
        ProfileEdit::MoveTo {
            id: "nope".into(),
            to: 0,
        },
    ));
    assert_eq!(errors[0].path, "id");
}

// --- 칸 ----------------------------------------------------------------------------------------

/// 칸 하나는 그 프로필의 키 하나만 쓴다. 「기본 따름」·빈 값은 키를 지운다.
#[test]
fn each_field_writes_one_key_of_one_profile() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let id = || "messenger".to_owned();
    let cases: Vec<(ProfileEdit, &str, Option<Value>)> = vec![
        (
            ProfileEdit::SetName {
                id: id(),
                name: " 메신저2 ".into(),
            },
            "name",
            Some(json!("메신저2")),
        ),
        (
            ProfileEdit::SetName {
                id: id(),
                name: "  ".into(),
            },
            "name",
            None,
        ),
        (
            ProfileEdit::SetEnabled {
                id: id(),
                enabled: false,
            },
            "enabled",
            Some(json!(false)),
        ),
        // 켜기는 키를 지운다(앱 기본값이 켜짐). 앱 기본값과 같은 값을 굳히지 않는다.
        (
            ProfileEdit::SetEnabled {
                id: id(),
                enabled: true,
            },
            "enabled",
            None,
        ),
        (
            ProfileEdit::SetLanguage {
                id: id(),
                language: ProfileLanguage::Auto,
            },
            "stt.language",
            Some(Value::Null),
        ),
        (
            ProfileEdit::SetLanguage {
                id: id(),
                language: ProfileLanguage::En,
            },
            "stt.language",
            Some(json!("en")),
        ),
        (
            ProfileEdit::SetLanguage {
                id: id(),
                language: ProfileLanguage::Follow,
            },
            "stt.language",
            None,
        ),
        (
            ProfileEdit::SetStyle {
                id: id(),
                style: Some("polished".into()),
            },
            "llm.style",
            Some(json!("polished")),
        ),
        (
            ProfileEdit::SetStyle {
                id: id(),
                style: None,
            },
            "llm.style",
            None,
        ),
        (
            ProfileEdit::SetInstructions {
                id: id(),
                text: "존댓말로".into(),
            },
            "llm.instructions",
            Some(json!("존댓말로")),
        ),
        (
            ProfileEdit::SetInstructions {
                id: id(),
                text: " \n".into(),
            },
            "llm.instructions",
            None,
        ),
        (
            ProfileEdit::SetSkipLlmMaxWords {
                id: id(),
                words: Some(0),
            },
            "skip_llm_max_words",
            Some(json!(0)),
        ),
        (
            ProfileEdit::SetSkipLlmMaxWords {
                id: id(),
                words: None,
            },
            "skip_llm_max_words",
            None,
        ),
        (
            ProfileEdit::SetOutputMode {
                id: id(),
                value: "preview".into(),
            },
            "output.mode",
            Some(json!("preview")),
        ),
        (
            ProfileEdit::SetPressEnter { id: id(), on: true },
            "output.press_enter",
            Some(json!(true)),
        ),
        (
            ProfileEdit::SetOnFocusChange {
                id: id(),
                value: "paste".into(),
            },
            "output.on_focus_change",
            Some(json!("paste")),
        ),
        (
            ProfileEdit::SetPasteKeys {
                id: id(),
                keys: Some("ctrl+shift+v".into()),
            },
            "output.paste_keys",
            Some(json!("ctrl+shift+v")),
        ),
        (
            ProfileEdit::SetPasteKeys {
                id: id(),
                keys: None,
            },
            "output.paste_keys",
            None,
        ),
        (
            ProfileEdit::SetRestore {
                id: id(),
                value: "fixed_delay".into(),
            },
            "output.restore",
            Some(json!("fixed_delay")),
        ),
        (
            ProfileEdit::SetColor {
                id: id(),
                color: Some("#22aa88".into()),
            },
            "display.color",
            Some(json!("#22aa88")),
        ),
        (
            ProfileEdit::SetColor {
                id: id(),
                color: None,
            },
            "display.color",
            None,
        ),
        (
            ProfileEdit::SetIcon {
                id: id(),
                icon: Some("💬".into()),
            },
            "display.icon",
            Some(json!("💬")),
        ),
    ];
    for (e, dotted, expected) in cases {
        let label = format!("{e:?} {dotted}");
        let before = stored(&runtime);
        saved(edit(&runtime, e));
        let after = stored(&runtime);
        only_profile_changed(&before, &after, "messenger");
        let mut value = Some(Value::Object(body(&after, "messenger")));
        for part in dotted.split('.') {
            value = value.and_then(|v| v.get(part).cloned());
        }
        assert_eq!(value, expected, "{label}");
    }
    // 읽으면 뜻대로다. 껐다 켠 프로필은 키 없이 켜짐으로 읽힌다.
    let v = get("messenger", &view(&runtime));
    assert!(v.enabled && v.press_enter && v.language.follows);
    assert_eq!(
        (v.on_focus_change.as_str(), v.restore.as_str()),
        ("paste", "fixed_delay")
    );
    assert_eq!(v.output_mode, "preview");
    assert_eq!(v.icon.as_deref(), Some("💬"));
}

#[test]
fn edit_debug_hides_instructions_and_patterns() {
    let printed = format!(
        "{:?} {:?}",
        ProfileEdit::SetInstructions {
            id: "p".into(),
            text: "비밀 지시문".into()
        },
        ProfileEdit::AddWindowTitle {
            id: "p".into(),
            pattern: "(?i)secret window".into()
        }
    );
    assert!(
        !printed.contains("비밀") && !printed.contains("secret"),
        "{printed}"
    );
}

/// 쓰기 경로의 검증(색 형식, 붙여넣기 키, 모르는 스타일, 정규식)은 저장하지 않고 그 칸의 키 경로를 보인다.
#[test]
fn write_path_validation_rejects_bad_values_without_writing() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let id = || "document".to_owned();
    let before = stored(&runtime);
    for (e, key) in [
        (
            ProfileEdit::SetColor {
                id: id(),
                color: Some("red".into()),
            },
            "display.color",
        ),
        (
            ProfileEdit::SetPasteKeys {
                id: id(),
                keys: Some("a+b".into()),
            },
            "output.paste_keys",
        ),
        (
            ProfileEdit::SetStyle {
                id: id(),
                style: Some("nope".into()),
            },
            "llm.style",
        ),
        (
            ProfileEdit::AddWindowTitle {
                id: id(),
                pattern: "(".into(),
            },
            "match.window_title",
        ),
    ] {
        let label = format!("{e:?}");
        let errors = rejected(edit(&runtime, e));
        assert!(
            errors
                .iter()
                .any(|err| err.part == "profiles" && err.path.contains(key)),
            "{label}: {errors:?}"
        );
    }
    // 화면 단계에서 거른 것.
    for (e, key) in [
        (
            ProfileEdit::SetPasteKeys {
                id: id(),
                keys: Some(" ".into()),
            },
            "output.paste_keys",
        ),
        (
            ProfileEdit::SetOnFocusChange {
                id: id(),
                value: "x".into(),
            },
            "output.on_focus_change",
        ),
        (
            ProfileEdit::SetOutputMode {
                id: id(),
                value: "x".into(),
            },
            "output.mode",
        ),
        (
            ProfileEdit::SetRestore {
                id: id(),
                value: "x".into(),
            },
            "output.restore",
        ),
        (
            ProfileEdit::SetHotkeyMode {
                id: id(),
                mode: "x".into(),
            },
            "hotkey.mode",
        ),
        (
            ProfileEdit::AddApp {
                id: id(),
                bundle_id: " ".into(),
            },
            "match.macos_bundle",
        ),
        (
            ProfileEdit::AddWindowTitle {
                id: id(),
                pattern: " ".into(),
            },
            "match.window_title",
        ),
    ] {
        let label = format!("{e:?}");
        let errors = rejected(edit(&runtime, e));
        assert_eq!(errors[0].path, key, "{label}");
    }
    assert!(stored(&runtime) == before);
}

/// 전용 단축키: 기록한 키를 쓰고 방식은 그대로, 입력 키와 겹치는 키는 거부, 「없음」은 `hotkey` 를 지운다.
#[test]
fn profile_hotkey_uses_the_recorder_rules() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let id = || "ai_coding".to_owned();
    saved(edit(
        &runtime,
        ProfileEdit::SetHotkeyMode {
            id: id(),
            mode: "toggle".into(),
        },
    ));
    saved(edit(
        &runtime,
        ProfileEdit::SetHotkey {
            id: id(),
            keys: "ctrl+alt+k".into(),
        },
    ));
    assert_eq!(
        body(&stored(&runtime), "ai_coding")["hotkey"],
        json!({ "keys": "ctrl+alt+k", "mode": "toggle" })
    );
    let before = stored(&runtime);
    // 수정 키 없는 입력 키(D-36).
    let errors = rejected(edit(
        &runtime,
        ProfileEdit::SetHotkey {
            id: id(),
            keys: "a".into(),
        },
    ));
    assert_eq!(errors[0].path, "hotkey.keys");
    // 녹음 단축키(right_option)와 겹친다: 쓰기 경로가 거부한다.
    let errors = rejected(edit(
        &runtime,
        ProfileEdit::SetHotkey {
            id: "messenger".into(),
            keys: "right_option".into(),
        },
    ));
    assert!(!errors.is_empty());
    assert!(stored(&runtime) == before);

    saved(edit(&runtime, ProfileEdit::NoHotkey { id: id() }));
    assert!(!body(&stored(&runtime), "ai_coding").contains_key("hotkey"));
    assert_eq!(get("ai_coding", &view(&runtime)).hotkey, None);
}

fn set_config(runtime: &Runtime, path: &str, value: Value) {
    runtime
        .write_settings(Edit::Import(Change::SetKey {
            path: KeyPath::parse(path),
            value,
        }))
        .unwrap();
}

/// 전용 단축키를 녹음 중 두 키와 같은 키로 새로 저장하면 거부한다(기본 설정의 단축키 줄과 같은 규칙).
#[test]
fn a_profile_hotkey_that_takes_a_recording_key_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    set_config(&runtime, "hotkeys.finish_recording", json!("f5"));
    let before = stored(&runtime);
    let f5 = |id: &str| ProfileEdit::SetHotkey {
        id: id.into(),
        keys: "f5".into(),
    };
    assert_eq!(
        rejected(edit(&runtime, f5("messenger"))),
        [FieldError::coded(
            PART,
            "hotkey.keys",
            FieldErrorCode::HotkeyTaken {
                by: YieldView::Hotkey {
                    name: HotkeyName::FinishRecording
                }
            }
        )]
    );
    assert!(stored(&runtime) == before);

    // 이 기기 덮어쓰기가 있으면 저장한 키를 이 기기에서 쓰지 않으므로 겹치지 않는다.
    set_config(&runtime, "hotkeys.profiles.messenger", json!("ctrl+alt+m"));
    let view = saved(edit(&runtime, f5("messenger")));
    assert!(view.hotkeys.iter().all(|h| h.yields_to.is_none()));
}

/// 패널 단축키(D-92)도 같다. 이미 저장된 겹침은 다른 프로필의 저장을 막지 않는다.
#[test]
fn a_profile_hotkey_that_takes_a_panel_key_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let key = |key: &str| format!("{}+{key}", Platform::current().primary_modifier());
    let set = |id: &str, keys: String| ProfileEdit::SetHotkey {
        id: id.into(),
        keys,
    };
    assert_eq!(
        rejected(edit(&runtime, set("messenger", key("j")))),
        [FieldError::coded(
            PART,
            "hotkey.keys",
            FieldErrorCode::HotkeyTaken {
                by: YieldView::Hotkey {
                    name: HotkeyName::PanelEditSelection
                }
            }
        )]
    );
    set_config(&runtime, "hotkeys.paste_last", json!(key("k")));
    saved(edit(&runtime, set("messenger", "ctrl+alt+m".into())));
}

/// 키를 저장하지 않는 바꾸기(프로필 켜기, 이 기기 덮어쓰기 지우기)는 막지 않고, 진 줄에 그 프로필을 까닭으로 보인다.
#[test]
fn turning_on_a_profile_whose_hotkey_takes_a_recording_key_is_saved_with_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    set_config(&runtime, "hotkeys.finish_recording", json!("f5"));
    let by_messenger = Some(YieldView::Profile {
        id: "messenger".into(),
    });
    let reason = |view: &ScreenView| {
        view.hotkeys
            .iter()
            .find(|h| h.action == HotkeyName::FinishRecording)
            .unwrap()
            .yields_to
            .clone()
    };
    let enabled = |enabled| ProfileEdit::SetEnabled {
        id: "messenger".into(),
        enabled,
    };
    saved(edit(&runtime, enabled(false)));
    saved(edit(
        &runtime,
        ProfileEdit::SetHotkey {
            id: "messenger".into(),
            keys: "f5".into(),
        },
    ));
    assert_eq!(reason(&saved(edit(&runtime, enabled(true)))), by_messenger);

    set_config(&runtime, "hotkeys.profiles.messenger", Value::Null);
    let cleared = edit(
        &runtime,
        ProfileEdit::ClearHotkeyOverride {
            id: "messenger".into(),
        },
    );
    assert_eq!(reason(&saved(cleared)), by_messenger);
}

/// 대상 앱: 더하기(대소문자 무시 중복 거부)·빼기, 비면 키를 지운다. `windows_exe` 는 그대로다.
#[test]
fn apps_and_window_titles_are_added_and_removed() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let id = || "document".to_owned();
    saved(edit(
        &runtime,
        ProfileEdit::AddApp {
            id: id(),
            bundle_id: " com.microsoft.Word ".into(),
        },
    ));
    assert_eq!(
        body(&stored(&runtime), "document")["match"]["macos_bundle"],
        json!(["com.apple.mail", "com.microsoft.Word"])
    );
    let errors = rejected(edit(
        &runtime,
        ProfileEdit::AddApp {
            id: id(),
            bundle_id: "COM.APPLE.MAIL".into(),
        },
    ));
    assert_eq!(errors[0].path, "match.macos_bundle");
    for bundle in ["com.apple.mail", "com.microsoft.Word"] {
        saved(edit(
            &runtime,
            ProfileEdit::RemoveApp {
                id: id(),
                bundle_id: bundle.into(),
            },
        ));
    }
    let m = &body(&stored(&runtime), "document")["match"];
    assert!(m.get("macos_bundle").is_none(), "{m}");
    assert_eq!(m["windows_exe"], json!(["OUTLOOK.EXE"]));

    saved(edit(
        &runtime,
        ProfileEdit::AddWindowTitle {
            id: id(),
            pattern: "(?i)draft".into(),
        },
    ));
    saved(edit(
        &runtime,
        ProfileEdit::AddWindowTitle {
            id: id(),
            pattern: "memo".into(),
        },
    ));
    saved(edit(
        &runtime,
        ProfileEdit::RemoveWindowTitle {
            id: id(),
            pattern: "(?i)draft".into(),
        },
    ));
    assert_eq!(
        body(&stored(&runtime), "document")["match"]["window_title"],
        json!(["memo"])
    );
    // 같은 정규식을 다시 더하면 앱처럼 칸 옆에 알린다. 대소문자가 다르면 다른 정규식이다.
    let errors = rejected(edit(
        &runtime,
        ProfileEdit::AddWindowTitle {
            id: id(),
            pattern: "memo".into(),
        },
    ));
    assert_eq!(errors[0].path, "match.window_title");
    saved(edit(
        &runtime,
        ProfileEdit::AddWindowTitle {
            id: id(),
            pattern: "MEMO".into(),
        },
    ));
    assert_eq!(
        body(&stored(&runtime), "document")["match"]["window_title"],
        json!(["memo", "MEMO"])
    );
}

/// 목록 칸은 낡은 화면 값으로 목록을 통째로 쓰지 않는다: 화면을 연 뒤 CLI 가 바꾼 항목이 남고, 빼기는 자리가 아니라
/// 값으로 뺀다.
#[test]
fn list_fields_build_on_the_list_read_inside_the_write() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let id = || "document".to_owned();
    let stale = runtime.stored_settings().unwrap();
    let change = |edit: ProfileEdit| profile_change(&edit, &stale, Platform::MacOs).unwrap();
    let add_app = change(ProfileEdit::AddApp {
        id: id(),
        bundle_id: "com.microsoft.Word".into(),
    });
    let remove_mail = change(ProfileEdit::RemoveApp {
        id: id(),
        bundle_id: "com.apple.mail".into(),
    });
    let remove_memo = change(ProfileEdit::RemoveWindowTitle {
        id: id(),
        pattern: "memo".into(),
    });

    // 화면을 연 뒤 다른 프로세스가 앱과 창 제목을 더했다.
    for (dotted, value) in [
        (
            "match.macos_bundle",
            json!(["com.apple.mail", "com.apple.Notes"]),
        ),
        ("match.window_title", json!(["draft", "memo"])),
    ] {
        runtime
            .write_settings(Edit::Import(Change::SetProfileKey {
                id: id(),
                path: KeyPath::parse(dotted),
                value,
            }))
            .unwrap();
    }
    for change in [add_app, remove_mail, remove_memo] {
        runtime.write_settings(Edit::Screen(change)).unwrap();
    }
    let m = &body(&stored(&runtime), "document")["match"];
    assert_eq!(
        m["macos_bundle"],
        json!(["com.apple.Notes", "com.microsoft.Word"])
    );
    assert_eq!(m["window_title"], json!(["draft"]));
}

/// 정리 방식 다섯: 따름(체인·켜기 지움), 체인 셋(체인 쓰고 켜기 지움), 정리 안 함(꺼짐, 체인 남김).
#[test]
fn llm_method_writes_chain_and_enabled() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let id = || "ai_coding".to_owned();
    let llm = |runtime: &Runtime| body(&stored(runtime), "ai_coding")["llm"].clone();

    saved(edit(
        &runtime,
        ProfileEdit::SetLlmMethod {
            id: id(),
            method: ProfileLlmMethod::Off,
        },
    ));
    assert_eq!(llm(&runtime)["enabled"], json!(false));
    assert_eq!(llm(&runtime)["chain"], json!(["local"]), "체인은 남긴다");
    assert_eq!(
        get("ai_coding", &view(&runtime)).llm_method,
        Some(ProfileLlmMethod::Off)
    );

    saved(edit(
        &runtime,
        ProfileEdit::SetLlmMethod {
            id: id(),
            method: ProfileLlmMethod::ApiOnly,
        },
    ));
    assert_eq!(llm(&runtime)["chain"], json!(["anthropic-fast"]));
    assert!(llm(&runtime).get("enabled").is_none());
    assert_eq!(
        get("ai_coding", &view(&runtime)).llm_method,
        Some(ProfileLlmMethod::ApiOnly)
    );

    saved(edit(
        &runtime,
        ProfileEdit::SetLlmMethod {
            id: id(),
            method: ProfileLlmMethod::ApiThenLocal,
        },
    ));
    assert_eq!(llm(&runtime)["chain"], json!(["anthropic-fast", "local"]));

    saved(edit(
        &runtime,
        ProfileEdit::SetLlmMethod {
            id: id(),
            method: ProfileLlmMethod::Follow,
        },
    ));
    let l = llm(&runtime);
    assert!(
        l.get("chain").is_none() && l.get("enabled").is_none(),
        "{l}"
    );
    assert_eq!(l["style"], json!("minimal"), "다른 키는 그대로다");
    let v = get("ai_coding", &view(&runtime));
    assert_eq!(v.llm_method, Some(ProfileLlmMethod::Follow));
    assert_eq!(v.llm_chain, None);

    // 「정리 안 함」 다음 「따름」: 꺼짐도 지운다.
    for method in [ProfileLlmMethod::Off, ProfileLlmMethod::Follow] {
        saved(edit(
            &runtime,
            ProfileEdit::SetLlmMethod { id: id(), method },
        ));
    }
    let l = llm(&runtime);
    assert!(
        l.get("chain").is_none() && l.get("enabled").is_none(),
        "{l}"
    );
    assert_eq!(
        get("ai_coding", &view(&runtime)).llm_method,
        Some(ProfileLlmMethod::Follow)
    );
}

/// STT 모델: 같은 모델·양자화의 제공자를 다시 쓰고, 없으면 `config` 몫에 만들어 같은 쓰기에서 가리킨다. 그 양자화가
/// 모델에 없으면 저장하지 않는다. 「기본 모델 따름」은 `stt.provider` 를 지우고 만든 제공자는 남는다.
#[test]
fn stt_model_pick_reuses_or_creates_a_provider() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let id = || "messenger".to_owned();

    let v = saved(edit(
        &runtime,
        ProfileEdit::SetSttModel {
            id: id(),
            model: Some("whisper-large-v3-turbo".into()),
        },
    ))
    .profiles;
    assert_eq!(
        get("messenger", &v).stt.provider.as_deref(),
        Some("local-whisper")
    );
    assert!(get("messenger", &v).stt.loads_another_model);

    let before = stored(&runtime);
    let v = saved(edit(
        &runtime,
        ProfileEdit::SetSttModel {
            id: id(),
            model: Some("whisper-small".into()),
        },
    ))
    .profiles;
    let after = stored(&runtime);
    assert_eq!(
        after.config["stt"]["providers"]["local-whisper-small"],
        json!({ "type": "transcribe_cpp", "model": "whisper-small", "quant": "q8_0", "device": "auto" })
    );
    let messenger = get("messenger", &v);
    assert_eq!(
        messenger.stt.provider.as_deref(),
        Some("local-whisper-small")
    );
    assert_eq!(messenger.stt.model.as_deref(), Some("whisper-small"));
    assert!(messenger.stt.loads_another_model);
    // 기기 설정에서 바뀐 것은 새 제공자 하나뿐이다.
    let mut without = after.config.clone();
    without["stt"]["providers"]
        .as_object_mut()
        .unwrap()
        .remove("local-whisper-small");
    assert!(without == before.config);

    // stt.default 와 같은 모델은 기본 제공자를 가리키고 로딩 안내가 없다.
    let v = saved(edit(
        &runtime,
        ProfileEdit::SetSttModel {
            id: id(),
            model: Some("qwen3-asr-1.7b".into()),
        },
    ))
    .profiles;
    assert_eq!(get("messenger", &v).stt.provider.as_deref(), Some("local"));
    assert!(!get("messenger", &v).stt.loads_another_model);

    let v = saved(edit(
        &runtime,
        ProfileEdit::SetSttModel {
            id: id(),
            model: None,
        },
    ))
    .profiles;
    assert_eq!(get("messenger", &v).stt.provider, None);
    assert!(
        stored(&runtime).config["stt"]["providers"]
            .get("local-whisper-small")
            .is_some()
    );
}

#[test]
fn a_quant_the_model_lacks_is_refused_next_to_the_field() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    runtime
        .write_settings(Edit::Import(Change::SetKey {
            path: KeyPath::parse("stt.providers.local.quant"),
            value: json!("bf16"),
        }))
        .unwrap();
    let before = stored(&runtime);
    let errors = rejected(edit(
        &runtime,
        ProfileEdit::SetSttModel {
            id: "messenger".into(),
            model: Some("whisper-small".into()),
        },
    ));
    assert_eq!(
        (errors[0].part.as_str(), errors[0].path.as_str()),
        ("profiles", "stt.provider")
    );
    assert!(stored(&runtime) == before);
}

/// `stt.default` 가 파일(`model_path`)이면 남은 `quant` 는 그 파일의 것이다. 화면 검사와 만드는 제공자가 같은
/// 양자화(카탈로그 기본)를 쓴다 — 그 모델에 없는 양자화의 제공자가 저장되지 않는다.
#[test]
fn a_file_default_providers_quant_is_neither_checked_nor_copied() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    runtime
        .write_settings(Edit::Import(Change::Batch(vec![
            Change::RemoveKey {
                path: KeyPath::parse("stt.providers.local.model"),
            },
            Change::SetKey {
                path: KeyPath::parse("stt.providers.local.model_path"),
                value: json!("/m/mine.gguf"),
            },
            Change::SetKey {
                path: KeyPath::parse("stt.providers.local.quant"),
                value: json!("BF16"),
            },
        ])))
        .unwrap();
    saved(edit(
        &runtime,
        ProfileEdit::SetSttModel {
            id: "messenger".into(),
            model: Some("whisper-small".into()),
        },
    ));
    let after = stored(&runtime);
    assert_eq!(
        after.config["stt"]["providers"]["local-whisper-small"],
        json!({ "type": "transcribe_cpp", "model": "whisper-small", "device": "auto" })
    );
}

/// 받기 단추: 프로필 모델 파일을 받아 두었는지는 모델 저장소가 정한다. 「기본 모델 따름」이면 칸이 없다.
#[test]
fn model_ready_is_filled_only_for_catalog_models() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    saved(edit(
        &runtime,
        ProfileEdit::SetSttModel {
            id: "messenger".into(),
            model: Some("whisper-small".into()),
        },
    ));
    let loaded = runtime.stored_settings().unwrap();
    let mut v = profiles_view(&loaded);
    mark_model_ready(&mut v, &loaded.set, |model, file| {
        model.id == "whisper-small" && file.quant == "Q8_0"
    });
    assert_eq!(get("messenger", &v).stt.model_ready, Some(true));
    assert_eq!(get("ai_coding", &v).stt.model_ready, Some(false));
    assert_eq!(get("document", &v).stt.model_ready, None);
    let (model, file) = profile_model(&loaded.set, "messenger").unwrap();
    assert_eq!(
        (model.id.as_str(), file.quant.as_str()),
        ("whisper-small", "Q8_0")
    );
    assert!(profile_model(&loaded.set, "document").is_none());
}

/// 화면 쓰기는 변경 기록을 남기지 않는다(config.md 「쓰기 경로」).
#[test]
fn profile_edits_are_not_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    saved(edit(
        &runtime,
        ProfileEdit::SetEnabled {
            id: "document".into(),
            enabled: false,
        },
    ));
    assert!(runtime.settings_changes(10).unwrap().is_empty());
}

/// 기본 프로필 이름(D-70): 새 설정 DB 의 셋은 기본 이름 그대로이고, 이름을 고치면 아니며, 같은 글자로 되돌리면 다시 그렇다.
/// 저장된 값은 화면 언어와 무관하게 그대로다.
#[test]
fn name_is_default_follows_the_stored_name() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    for id in ["ai_coding", "messenger", "document"] {
        assert!(get(id, &view(&runtime)).name_is_default, "{id}");
    }
    let rename = |name: &str| {
        saved(edit(
            &runtime,
            ProfileEdit::SetName {
                id: "messenger".into(),
                name: name.into(),
            },
        ))
    };
    let renamed = rename("Messenger").profiles;
    assert!(!get("messenger", &renamed).name_is_default);
    assert_eq!(
        get("messenger", &renamed).name.as_deref(),
        Some("Messenger")
    );
    assert!(
        get("document", &renamed).name_is_default,
        "다른 프로필은 그대로"
    );
    assert!(get("messenger", &rename("메신저").profiles).name_is_default);
    // 이름을 지우면 `id` 를 보인다 — 기본 이름이 아니다.
    assert!(!get("messenger", &rename(" ").profiles).name_is_default);
}
