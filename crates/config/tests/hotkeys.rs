//! 실제로 등록할 단축키 목록(`ConfigSet::hotkeys`). platform·runtime이 이것만 보면 되게
//! 「단축키 없음」의 두 표기(`null`, `{ keys: null }`)와 꺼진 프로필, 기기별 덮어쓰기를 여기서 푼다.

use talkloft_config::hotkey::{HotkeyAction, RegisteredHotkey};
use talkloft_config::{ConfigSet, FileKind, HotkeyMode, KeyPath, Platform, Sources};

fn load(config: &str, profiles: &str) -> ConfigSet {
    let sources = Sources::new("/cfg")
        .with(FileKind::Config, config)
        .with(FileKind::Profiles, profiles)
        .with(FileKind::Dictionary, "version: 1\n");
    match ConfigSet::from_sources(&sources, Platform::MacOs) {
        Ok(loaded) => loaded.value,
        Err(diagnostics) => panic!("{diagnostics}"),
    }
}

fn summary(set: &ConfigSet) -> Vec<(HotkeyAction, String, HotkeyMode)> {
    set.hotkeys()
        .into_iter()
        .map(|h: RegisteredHotkey| (h.action, h.keys, h.mode))
        .collect()
}

#[test]
fn defaults_register_record_and_cancel_only() {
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
        ]
    );
}

#[test]
fn both_spellings_of_no_hotkey_are_skipped() {
    let config = "version: 1\nhotkeys:\n  cancel: null\n  fix_last: { keys: null, mode: toggle }\n  paste_last: f6\n";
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
