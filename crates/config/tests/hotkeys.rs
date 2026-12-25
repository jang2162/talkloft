//! 실제로 등록할 단축키 목록(`ConfigSet::hotkeys`). platform·runtime이 이것만 보면 되게
//! 「단축키 없음」의 두 표기(`null`, `{ keys: null }`)와 꺼진 프로필, 기기별 덮어쓰기를 여기서 푼다.

use serde_json::json;
use talkloft_config::config_file::HotkeysConfig;
use talkloft_config::hotkey::{
    HotkeyAction, PANEL_EDITOR_KEY_REFUSAL, PANEL_TYPING_KEY_REFUSAL, PANEL_UNREADABLE_KEY_REFUSAL,
    PanelAction, PanelHotkey, RegisteredHotkey, YieldedHotkey, YieldedPanelHotkey, YieldedTo,
    panel_key_refusal,
};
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

// --- 미리보기 패널 단축키 (D-92) ---

/// 처음 값에 `config` 의 칸을 얹어 저장된 설정을 읽는다.
fn load_stored(
    config: serde_json::Value,
    platform: Platform,
) -> Result<(ConfigSet, Vec<Diagnostic>), Vec<Diagnostic>> {
    let mut settings = initial_settings(platform);
    for (part, values) in config.as_object().unwrap() {
        let stored = settings.config.entry(part.clone()).or_insert(json!({}));
        let values = values.as_object().unwrap().clone();
        stored.as_object_mut().unwrap().extend(values);
    }
    match settings.to_config_set(platform) {
        Ok(loaded) => Ok((loaded.value, loaded.warnings)),
        Err(diagnostics) => Err(diagnostics.errors().cloned().collect()),
    }
}

fn active(set: &ConfigSet) -> Vec<(PanelAction, String)> {
    let panel = set.panel_hotkeys().active.into_iter();
    panel
        .map(|PanelHotkey { action, keys }| (action, keys))
        .collect()
}

fn origin(file: FileKind, path: &str) -> HotkeyOrigin {
    HotkeyOrigin {
        file,
        path: KeyPath::parse(path),
    }
}

#[test]
fn settings_without_the_new_keys_still_load() {
    use PanelAction::{EditAll, EditSelection, Respeak};
    let stored = json!({
        "hotkeys": { "record": "f13", "cancel": "escape" },
        "llm": { "timeout_ms": 1500 },
    });
    for (platform, primary) in [(Platform::MacOs, "cmd"), (Platform::Windows, "ctrl")] {
        let (set, warnings) = load_stored(stored.clone(), platform).unwrap();
        assert_eq!(warnings, [], "{platform:?}");
        assert_eq!(set.config.llm.edit_timeout_ms, 15_000);
        assert_eq!(set.config.llm.edit_budget_ms, 30_000);
        assert_eq!(
            active(&set),
            [(EditAll, "k"), (EditSelection, "j"), (Respeak, "r")]
                .map(|(action, key)| (action, format!("{primary}+{key}"))),
        );
        assert_eq!(set.panel_hotkeys().yielded, []);
    }
    let (android, warnings) = load_stored(json!({}), Platform::Android).unwrap();
    assert_eq!(warnings, []);
    assert_eq!(active(&android), []);
    assert_eq!(android.config.llm.edit_timeout_ms, 15_000);
}

/// 업데이트 전에 `cmd+k` 를 다른 단축키로 쓰던 설정: 그대로 읽히고 사용자의 키가 이긴다. 경고는 저장할 때마다 되풀이하지
/// 않도록 거를 수 있는 종류다.
#[test]
fn a_saved_global_cmd_k_wins_over_the_new_default() {
    let stored = json!({ "hotkeys": { "paste_last": "cmd+k", "retry_last": "left_cmd+r" } });
    let (set, warnings) = load_stored(stored.clone(), Platform::MacOs).unwrap();
    assert_eq!(
        keys_of(&set, &HotkeyAction::PasteLast).as_deref(),
        Some("cmd+k")
    );
    assert_eq!(
        active(&set),
        [(PanelAction::EditSelection, "cmd+j".to_owned())]
    );
    assert_eq!(
        set.panel_hotkeys().yielded,
        [
            YieldedPanelHotkey {
                action: PanelAction::EditAll,
                keys: "cmd+k".into(),
                to: origin(FileKind::Config, "hotkeys.paste_last"),
            },
            YieldedPanelHotkey {
                action: PanelAction::Respeak,
                keys: "cmd+r".into(),
                to: origin(FileKind::Config, "hotkeys.retry_last"),
            },
        ]
    );
    assert_eq!(warnings.len(), 2, "{warnings:#?}");
    for (warning, (path, winner)) in warnings.iter().zip([
        ("hotkeys.panel_edit_all", "hotkeys.paste_last"),
        ("hotkeys.panel_respeak", "hotkeys.retry_last"),
    ]) {
        assert_eq!(warning.path, KeyPath::parse(path));
        assert_eq!(warning.severity, Severity::Warning);
        assert_eq!(warning.kind, DiagnosticKind::YieldedHotkey);
        assert!(warning.message.contains(winner), "{}", warning.message);
    }
    // 저장된 값은 고쳐 쓰지 않는다.
    let mut settings = initial_settings(Platform::MacOs);
    settings
        .config
        .insert("hotkeys".into(), stored["hotkeys"].clone());
    settings.to_config_set(Platform::MacOs).unwrap();
    assert_eq!(settings.config["hotkeys"], stored["hotkeys"]);
}

#[test]
fn a_profile_hotkey_and_an_earlier_panel_key_win_over_a_panel_key() {
    let profiles = "version: 1\nprofiles:\n  - id: work\n    hotkey: cmd+k\n  - id: off\n    enabled: false\n    hotkey: cmd+j\n";
    let set = load("version: 1\n", profiles);
    assert_eq!(
        set.panel_hotkeys().yielded,
        [YieldedPanelHotkey {
            action: PanelAction::EditAll,
            keys: "cmd+k".into(),
            to: origin(FileKind::Profiles, "profiles[0].hotkey"),
        }]
    );

    // 서로 겹치면 앞의 것이 이기고, 진 것은 다른 것을 이기지 않는다.
    let config = "version: 1\nhotkeys:\n  paste_last: left_cmd+f6\n  panel_edit_all: cmd+f6\n  panel_edit_selection: right_cmd+f6\n  panel_respeak: right_cmd+f6\n";
    let (set, warnings) = load_with_warnings(config, "version: 1\n");
    assert_eq!(
        active(&set),
        [(PanelAction::EditSelection, "right_cmd+f6".to_owned())]
    );
    let to: Vec<_> = set
        .panel_hotkeys()
        .yielded
        .into_iter()
        .map(|y| (y.action, y.to.path.to_string()))
        .collect();
    assert_eq!(
        to,
        [
            (PanelAction::EditAll, "hotkeys.paste_last".to_owned()),
            (
                PanelAction::Respeak,
                "hotkeys.panel_edit_selection".to_owned()
            ),
        ]
    );
    assert_eq!(warnings.len(), 2, "{warnings:#?}");
}

/// `hotkeys.<name>: <keys>` 하나를 읽었을 때 그 칸의 오류.
fn panel_error(name: &str, keys: &str, platform: Platform) -> Option<String> {
    let errors = load_stored(json!({ "hotkeys": { name: keys } }), platform).err()?;
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert_eq!(errors[0].path, KeyPath::root().key("hotkeys").key(name));
    Some(errors[0].message.clone())
}

#[test]
fn a_plain_letter_is_refused() {
    for action in PanelAction::ALL {
        for (keys, reason) in [
            ("k", PANEL_TYPING_KEY_REFUSAL),
            ("shift+k", PANEL_TYPING_KEY_REFUSAL),
            ("space", PANEL_TYPING_KEY_REFUSAL),
            ("enter", PANEL_TYPING_KEY_REFUSAL),
            ("cmd", PANEL_UNREADABLE_KEY_REFUSAL),
            ("right_option", PANEL_UNREADABLE_KEY_REFUSAL),
            ("fn+k", PANEL_UNREADABLE_KEY_REFUSAL),
            ("cmd+mouse4", PANEL_UNREADABLE_KEY_REFUSAL),
            ("mouseleft", PANEL_UNREADABLE_KEY_REFUSAL),
        ] {
            assert_eq!(
                panel_error(action.key(), keys, Platform::MacOs).as_deref(),
                Some(reason),
                "{} {keys}",
                action.key()
            );
        }
        for keys in ["f6", "cmd+shift+k", "ctrl+alt+e", "right_cmd+u"] {
            assert_eq!(panel_error(action.key(), keys, Platform::MacOs), None);
        }
        // 표기가 틀린 것은 표기 오류다.
        let error = panel_error(action.key(), "cmd++", Platform::MacOs).unwrap();
        assert!(error.contains("빈 칸"), "{error}");
        assert_eq!(panel_key_refusal("cmd++", Platform::MacOs), None);
    }
}

#[test]
fn editor_keys_are_refused() {
    let keys = [
        "c",
        "v",
        "x",
        "a",
        "z",
        "1",
        "5",
        "9",
        "enter",
        "return",
        "shift+z",
        "shift+enter",
    ];
    for (platform, primary, other) in [
        (Platform::MacOs, "cmd", "ctrl"),
        (Platform::Windows, "ctrl", "cmd"),
    ] {
        for key in keys {
            for primary in [primary.to_owned(), format!("right_{primary}")] {
                assert_eq!(
                    panel_error("panel_respeak", &format!("{primary}+{key}"), platform).as_deref(),
                    Some(PANEL_EDITOR_KEY_REFUSAL),
                    "{platform:?} {primary}+{key}"
                );
            }
            assert_eq!(panel_key_refusal(&format!("{other}+{key}"), platform), None);
        }
        assert_eq!(
            panel_key_refusal("esc", platform),
            Some(PANEL_EDITOR_KEY_REFUSAL)
        );
        for free in ["0", "shift+c", "alt+enter", "k"] {
            assert_eq!(
                panel_key_refusal(&format!("{primary}+{free}"), platform),
                None
            );
        }
    }
    // 다시 하기의 다른 키는 Windows 에만 있다.
    assert_eq!(
        panel_key_refusal("ctrl+y", Platform::Windows),
        Some(PANEL_EDITOR_KEY_REFUSAL)
    );
    assert_eq!(panel_key_refusal("cmd+y", Platform::MacOs), None);
}

#[test]
fn panel_keys_are_never_registered_globally() {
    let config = "version: 1\nhotkeys:\n  panel_edit_all: f6\n  panel_edit_selection: f7\n  panel_respeak: f8\n";
    let set = load(config, "version: 1\n");
    assert_eq!(set.panel_hotkeys().active.len(), 3);
    let registered: Vec<String> = set.hotkeys().into_iter().map(|h| h.keys).collect();
    assert_eq!(registered, ["right_option", "escape", "tab", "enter"]);
    assert_eq!(set.yielded_hotkeys(), []);
}

#[test]
fn null_turns_a_panel_key_off() {
    let stored = json!({ "hotkeys": {
        "paste_last": "cmd+k", "panel_edit_all": null, "panel_respeak": { "keys": null },
    } });
    let (set, warnings) = load_stored(stored, Platform::MacOs).unwrap();
    assert_eq!(warnings, []);
    assert_eq!(
        active(&set),
        [(PanelAction::EditSelection, "cmd+j".to_owned())]
    );
    assert_eq!(set.panel_hotkeys().yielded, []);
}

/// Android 는 패널이 없어 저장된 값도 보지 않는다.
#[test]
fn android_does_not_check_panel_keys() {
    let stored = json!({ "hotkeys": { "panel_edit_all": "k" } });
    let (_, warnings) = load_stored(stored, Platform::Android).unwrap();
    assert_eq!(warnings, []);
}

#[test]
fn edit_time_limits_have_a_range() {
    for key in ["edit_timeout_ms", "edit_budget_ms"] {
        for ok in [1, 120_000] {
            assert!(load_stored(json!({ "llm": { key: ok } }), Platform::MacOs).is_ok());
        }
        for platform in [Platform::MacOs, Platform::Android] {
            for bad in [0, 120_001] {
                let errors = load_stored(json!({ "llm": { key: bad } }), platform).unwrap_err();
                assert_eq!(errors.len(), 1, "{errors:#?}");
                assert_eq!(errors[0].path, KeyPath::root().key("llm").key(key));
            }
        }
    }
}
