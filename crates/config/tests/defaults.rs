//! 첫 실행 기본 파일 시험. 앱은 설정 파일을 고쳐 쓰지 않는다(구현 안내 규칙 6) — 없는 파일만 만든다.

use std::fs;

use talkloft_config::defaults::{DEFAULT_FILES, default_text};
use talkloft_config::{
    Config, ConfigSet, FileKind, HotkeyBinding, HotkeyMode, Platform, create_default_files,
    parse_config,
};

#[test]
fn creates_the_three_files_in_an_empty_dir() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("talkloft");
    let created = create_default_files(&target, Platform::MacOs).unwrap();
    let expected: Vec<_> = DEFAULT_FILES
        .iter()
        .map(|kind| target.join(kind.file_name()))
        .collect();
    assert_eq!(created, expected);
    for kind in DEFAULT_FILES {
        let written = fs::read_to_string(target.join(kind.file_name())).unwrap();
        assert_eq!(written, default_text(kind, Platform::MacOs).unwrap());
        assert!(written.contains('#'), "기본 파일에는 주석이 있어야 한다");
    }
}

#[test]
fn never_touches_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let mine = "version: 1\n# 내가 쓴 주석\nprofiles: []\n";
    fs::write(dir.path().join("profiles.yaml"), mine).unwrap();

    let created = create_default_files(dir.path(), Platform::MacOs).unwrap();
    assert_eq!(
        created,
        [
            dir.path().join("config.yaml"),
            dir.path().join("dictionary.yaml")
        ]
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("profiles.yaml")).unwrap(),
        mine
    );

    let again = create_default_files(dir.path(), Platform::MacOs).unwrap();
    assert!(again.is_empty());
}

#[test]
fn created_files_load_cleanly() {
    for platform in [Platform::MacOs, Platform::Windows] {
        let dir = tempfile::tempdir().unwrap();
        create_default_files(dir.path(), platform).unwrap();
        let loaded = ConfigSet::load_dir(dir.path(), platform).unwrap();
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
