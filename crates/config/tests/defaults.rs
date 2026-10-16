//! 기본 YAML 시험. 기본 YAML은 새 설정 DB의 처음 값이다(docs/guides/design/config.md 「기본 설정」, 처음 값 자체는
//! `tests/settings_values.rs`).

use talkloft_config::defaults::{DEFAULT_FILES, default_text};
use talkloft_config::{
    Config, ConfigSet, FileKind, HotkeyBinding, HotkeyMode, Platform, Sources, parse_config,
};

#[test]
fn default_files_load_cleanly_together() {
    for platform in [Platform::MacOs, Platform::Windows] {
        let sources = DEFAULT_FILES
            .iter()
            .fold(Sources::new("/defaults"), |sources, kind| {
                sources.with(*kind, default_text(*kind, platform).unwrap())
            });
        let loaded = ConfigSet::from_sources(&sources, platform).unwrap();
        assert_eq!(loaded.warnings, [], "{platform:?}");
    }
}

#[test]
fn default_config_file_equals_the_built_in_defaults() {
    // 키를 생략했을 때 들어가는 값(`Default`)과 기본 파일이 같은 설정을 말해야 한다.
    for platform in [Platform::MacOs, Platform::Windows] {
        let text = default_text(FileKind::Config, platform).unwrap();
        let parsed = parse_config("config.yaml".as_ref(), &text).unwrap().value;
        assert_eq!(parsed, Config::for_platform(platform), "{platform:?}");
    }
}

#[test]
fn record_hotkey_default_differs_by_platform() {
    let record = |platform| {
        let text = default_text(FileKind::Config, platform).unwrap();
        parse_config("config.yaml".as_ref(), &text)
            .unwrap()
            .value
            .hotkeys
            .record
    };
    assert_eq!(
        record(Platform::MacOs),
        Some(HotkeyBinding::new("right_option", HotkeyMode::Hybrid))
    );
    assert_eq!(
        record(Platform::Windows),
        Some(HotkeyBinding::new("ctrl+alt+space", HotkeyMode::Hybrid))
    );
}

/// config.md 「기본 설정」: 파일 맨 위 주석은 새 설정 DB의 처음 값이고 앱이 설정 DB를 만들 때 넣는다는 것을 말한다.
#[test]
fn default_files_say_they_are_the_first_values_of_a_new_settings_db() {
    for kind in DEFAULT_FILES {
        let text = default_text(kind, Platform::MacOs).unwrap();
        let first = text.lines().next().unwrap();
        assert!(
            first.starts_with(&format!("# talkloft {} — ", kind.file_name())),
            "{first}"
        );
        assert!(first.contains("새 설정 DB의 처음 값이다"), "{first}");
        assert!(first.contains("앱이 설정 DB를 만들 때 넣는다"), "{first}");
        assert!(
            !text.contains("고쳐 쓰지 않는다"),
            "옛 규칙 문장이 남았다: {kind:?}"
        );
    }
}
