//! 실제로 등록할 단축키 목록(`ConfigSet::hotkeys`). platform·runtime이 이것만 보면 되게
//! 「단축키 없음」의 두 표기(`null`, `{ keys: null }`)와 꺼진 프로필, 기기별 덮어쓰기를 여기서 푼다.

use serde_json::json;
use talkloft_config::config_file::HotkeysConfig;
use talkloft_config::hotkey::{HotkeyAction, RegisteredHotkey, YieldedHotkey, YieldedTo};
use talkloft_config::settings::initial_settings;
use talkloft_config::{
    ConfigSet, Diagnostic, DiagnosticKind, FileKind, HotkeyBinding, HotkeyMode, HotkeyOrigin,
    KeyPath, Platform, Severity, Sources,
};

/// 오류 없이 읽히고, 경고는 돌려준다.
fn load_with_warnings(config: &str, profiles: &str) -> (ConfigSet, Vec<Diagnostic>) {
    let sources = Sources::new("/cfg")
        .with(FileKind::Config, config)
        .with(FileKind::Profiles, profiles)
        .with(FileKind::Dictionary, "version: 1\n");
    match ConfigSet::from_sources(&sources, Platform::MacOs) {
        Ok(loaded) => (loaded.value, loaded.warnings),
        Err(diagnostics) => panic!("{diagnostics}"),
    }
}

fn load(config: &str, profiles: &str) -> ConfigSet {
    load_with_warnings(config, profiles).0
}

fn keys_of(set: &ConfigSet, action: &HotkeyAction) -> Option<String> {
    set.hotkeys()
        .into_iter()
        .find(|h| h.action == *action)
        .map(|h| h.keys)
}

fn to_hotkey(file: FileKind, path: &str) -> YieldedTo {
    YieldedTo::Hotkey(HotkeyOrigin {
        file,
        path: KeyPath::parse(path),
    })
}

fn summary(set: &ConfigSet) -> Vec<(HotkeyAction, String, HotkeyMode)> {
    set.hotkeys()
        .into_iter()
        .map(|h: RegisteredHotkey| (h.action, h.keys, h.mode))
        .collect()
}

#[test]
fn defaults_register_record_and_the_keys_used_while_busy() {
    let set = load("version: 1\n", "version: 1\n");
    assert_eq!(
        summary(&set),
        [
            (
                HotkeyAction::Record,
                "right_option".into(),
                HotkeyMode::Hybrid
            ),
            (HotkeyAction::Cancel, "escape".into(), HotkeyMode::Hybrid),
            (HotkeyAction::Preview, "tab".into(), HotkeyMode::Hybrid),
            (HotkeyAction::Finish, "enter".into(), HotkeyMode::Hybrid),
        ]
    );
}

#[test]
fn both_spellings_of_no_hotkey_are_skipped() {
    let config = "version: 1\nhotkeys:\n  cancel: null\n  preview_once: null\n  finish_recording: { keys: null }\n  fix_last: { keys: null, mode: toggle }\n  paste_last: f6\n";
    let set = load(config, "version: 1\n");
    assert_eq!(
        summary(&set),
        [
            (
                HotkeyAction::Record,
                "right_option".into(),
                HotkeyMode::Hybrid
            ),
            (HotkeyAction::PasteLast, "f6".into(), HotkeyMode::Hybrid),
        ]
    );
}

#[test]
fn profile_hotkeys_follow_enabled_and_device_overrides() {
    let config =
        "version: 1\nhotkeys:\n  profiles:\n    b: { keys: f8, mode: toggle }\n    c: null\n";
    let profiles = "version: 1\nprofiles:\n  - id: a\n    hotkey: f7\n  - id: b\n    hotkey: f9\n  - id: c\n    hotkey: f10\n  - id: d\n    enabled: false\n    hotkey: f11\n  - id: e\n    hotkey: { keys: null }\n";
    let set = load(config, profiles);
    let profile_keys: Vec<_> = set
        .hotkeys()
        .into_iter()
        .filter_map(|h| match h.action {
            HotkeyAction::Profile(id) => Some((id, h.keys, h.mode, h.origin.file, h.origin.path)),
            _ => None,
        })
        .collect();
    assert_eq!(
        profile_keys,
        [
            (
                "a".to_string(),
                "f7".to_string(),
                HotkeyMode::Hybrid,
                FileKind::Profiles,
                KeyPath::parse("profiles[0].hotkey")
            ),
            (
                "b".to_string(),
                "f8".to_string(),
                HotkeyMode::Toggle,
                FileKind::Config,
                KeyPath::parse("hotkeys.profiles.b")
            ),
        ]
    );
}

#[test]
fn recording_key_defaults_differ_by_platform() {
    for platform in [Platform::MacOs, Platform::Windows] {
        let hotkeys = HotkeysConfig::for_platform(platform);
        assert_eq!(
            hotkeys.preview_once,
            Some(HotkeyBinding::new("tab", HotkeyMode::Hybrid)),
            "{platform:?}"
        );
        assert_eq!(
            hotkeys.finish_recording,
            Some(HotkeyBinding::new("enter", HotkeyMode::Hybrid)),
            "{platform:?}"
        );
    }
    let android = HotkeysConfig::for_platform(Platform::Android);
    assert_eq!(android.preview_once, None);
    assert_eq!(android.finish_recording, None);
}

/// 업데이트 전에 `cancel: tab` 을 쓰던 설정: 그대로 읽히고 `Tab` 은 여전히 취소다. 새 기본 키가 진다.
#[test]
fn a_stored_cancel_on_tab_wins_over_the_default_preview_key() {
    let mut settings = initial_settings(Platform::MacOs);
    settings
        .config
        .insert("hotkeys".into(), json!({ "cancel": "tab" }));
    let loaded = settings
        .to_config_set(Platform::MacOs)
        .expect("저장된 설정을 읽는다");
    let set = loaded.value;
    assert_eq!(keys_of(&set, &HotkeyAction::Cancel).as_deref(), Some("tab"));
    assert_eq!(keys_of(&set, &HotkeyAction::Preview), None);
    assert_eq!(
        keys_of(&set, &HotkeyAction::Finish).as_deref(),
        Some("enter")
    );
    assert_eq!(
        set.yielded_hotkeys(),
        [YieldedHotkey {
            action: HotkeyAction::Preview,
            keys: "tab".into(),
            to: to_hotkey(FileKind::Config, "hotkeys.cancel"),
        }]
    );
    let warnings: Vec<_> = loaded
        .warnings
        .iter()
        .filter(|d| d.path == KeyPath::parse("hotkeys.preview_once"))
        .collect();
    assert_eq!(warnings.len(), 1, "{:#?}", loaded.warnings);
    assert_eq!(warnings[0].severity, Severity::Warning);
    assert_eq!(warnings[0].kind, DiagnosticKind::YieldedHotkey);
    assert!(
        warnings[0].message.contains("hotkeys.cancel"),
        "{}",
        warnings[0].message
    );
}

#[test]
fn a_profile_hotkey_wins_over_finish_recording() {
    let config = "version: 1\nhotkeys:\n  finish_recording: f5\n";
    let profiles = "version: 1\nprofiles:\n  - id: a\n    hotkey: F5\n";
    let (set, warnings) = load_with_warnings(config, profiles);
    assert_eq!(
        keys_of(&set, &HotkeyAction::Profile("a".into())).as_deref(),
        Some("F5")
    );
    assert_eq!(keys_of(&set, &HotkeyAction::Finish), None);
    assert_eq!(
        set.yielded_hotkeys(),
        [YieldedHotkey {
            action: HotkeyAction::Finish,
            keys: "f5".into(),
            to: to_hotkey(FileKind::Profiles, "profiles[0].hotkey"),
        }]
    );
    let found: Vec<_> = warnings
        .iter()
        .map(|d| (d.severity, d.path.clone()))
        .collect();
    assert_eq!(
        found,
        [(
            Severity::Warning,
            KeyPath::parse("hotkeys.finish_recording")
        )]
    );

    // 꺼진 프로필의 단축키는 등록하지 않으므로 지지 않는다.
    let off = "version: 1\nprofiles:\n  - id: a\n    enabled: false\n    hotkey: f5\n";
    let (set, warnings) = load_with_warnings(config, off);
    assert_eq!(keys_of(&set, &HotkeyAction::Finish).as_deref(), Some("f5"));
    assert_eq!(set.yielded_hotkeys(), []);
    assert_eq!(warnings, []);
}

/// `backspace` 는 녹음 중 선택 텍스트 빼기의 고정 키다(D-20). 별칭 `delete` 도 같은 키다.
#[test]
fn backspace_is_kept_for_dropping_the_selection() {
    for keys in ["backspace", "delete"] {
        let config = format!("version: 1\nhotkeys:\n  preview_once: {keys}\n");
        let (set, warnings) = load_with_warnings(&config, "version: 1\n");
        assert_eq!(keys_of(&set, &HotkeyAction::Preview), None);
        assert_eq!(
            set.yielded_hotkeys(),
            [YieldedHotkey {
                action: HotkeyAction::Preview,
                keys: keys.into(),
                to: YieldedTo::DropSelection,
            }]
        );
        assert_eq!(warnings.len(), 1, "{warnings:#?}");
    }
}

#[test]
fn finish_recording_yields_to_the_preview_key() {
    let config = "version: 1\nhotkeys:\n  preview_once: f5\n  finish_recording: f5\n";
    let set = load(config, "version: 1\n");
    assert_eq!(keys_of(&set, &HotkeyAction::Preview).as_deref(), Some("f5"));
    assert_eq!(keys_of(&set, &HotkeyAction::Finish), None);
    assert_eq!(
        set.yielded_hotkeys(),
        [YieldedHotkey {
            action: HotkeyAction::Finish,
            keys: "f5".into(),
            to: to_hotkey(FileKind::Config, "hotkeys.preview_once"),
        }]
    );
    // 진 키는 다른 키를 이기지 않는다: 미리보기가 왼쪽 option 에 졌어도 오른쪽 option 은 비어 있다.
    let config = "version: 1\nhotkeys:\n  cancel: left_alt+f5\n  preview_once: alt+f5\n  finish_recording: right_alt+f5\n";
    let set = load(config, "version: 1\n");
    assert_eq!(keys_of(&set, &HotkeyAction::Preview), None);
    assert_eq!(
        keys_of(&set, &HotkeyAction::Finish).as_deref(),
        Some("right_alt+f5")
    );
}

/// 표기가 틀린 것은 겹침이 아니라 다른 단축키처럼 오류다.
#[test]
fn malformed_recording_keys_are_errors() {
    for name in ["preview_once", "finish_recording"] {
        let sources = Sources::new("/cfg")
            .with(
                FileKind::Config,
                format!("version: 1\nhotkeys:\n  {name}: ctrl++\n"),
            )
            .with(FileKind::Profiles, "version: 1\n")
            .with(FileKind::Dictionary, "version: 1\n");
        let errors = ConfigSet::from_sources(&sources, Platform::MacOs).unwrap_err();
        assert!(
            errors
                .errors()
                .any(|d| d.path == KeyPath::root().key("hotkeys").key(name)),
            "{errors}"
        );
    }
}
