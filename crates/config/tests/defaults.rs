//! 기본 YAML 시험. 기본 YAML은 새 설정 DB의 처음 값이다(docs/guides/design/config.md 「기본 설정」, 처음 값 자체는
//! `tests/settings_values.rs`).

use talkloft_config::config_file::SttMode;
use talkloft_config::defaults::{DEFAULT_FILES, default_text};
use talkloft_config::profiles::OutputMode;
use talkloft_config::{
    Config, ConfigSet, FileKind, HotkeyBinding, HotkeyMode, Platform, Sources, parse_config,
};

const PLATFORMS: [Platform; 3] = [Platform::MacOs, Platform::Windows, Platform::Android];

/// 그 OS의 기본 파일 셋을 그 OS 규칙으로 읽는다.
fn load_defaults(platform: Platform) -> talkloft_config::Loaded<ConfigSet> {
    let sources = DEFAULT_FILES
        .iter()
        .fold(Sources::new("/defaults"), |sources, kind| {
            sources.with(*kind, default_text(*kind, platform).unwrap())
        });
    ConfigSet::from_sources(&sources, platform).unwrap()
}

#[test]
fn default_files_load_cleanly_together() {
    for platform in PLATFORMS {
        assert_eq!(load_defaults(platform).warnings, [], "{platform:?}");
    }
}

#[test]
fn default_config_file_equals_the_built_in_defaults() {
    // 키를 생략했을 때 들어가는 값(`Default`)과 기본 파일이 같은 설정을 말해야 한다. Android 파일은 데스크톱 규칙
    // (`parse_config` 는 빌드 대상 OS 규칙)으로는 걸리므로 셋째로 읽는다.
    for platform in PLATFORMS {
        let parsed = load_defaults(platform).value.config;
        assert_eq!(parsed, Config::for_platform(platform), "{platform:?}");
    }
}

#[test]
fn only_the_coding_profile_previews_by_default() {
    for platform in PLATFORMS {
        for profile in load_defaults(platform).value.profiles.profiles {
            let expected = match profile.id.as_str() {
                "ai_coding" => OutputMode::Preview,
                _ => OutputMode::Auto,
            };
            assert_eq!(profile.output.mode, expected, "{platform:?} {}", profile.id);
        }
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

/// D-72 「Android 기본 설정」: STT 방식 원격, 전역 단축키 없음, 이 기기 모델 칸 없음. 프로필은 데스크톱과 같은 파일이다
/// (동기화된다). Android 규칙으로는 데스크톱 전용 단축키·이 기기 모델 칸을 보지 않아 경고도 없다.
#[test]
fn android_defaults_are_remote_only_without_hotkeys_or_local_models() {
    let android = load_defaults(Platform::Android).value;
    assert_eq!(android.config.stt.mode, SttMode::RemoteOnly);
    assert_eq!(android.config.stt.remote, None);
    assert!(android.config.stt.providers.is_empty());
    assert_eq!(android.config.hotkeys.registered(), []);
    assert_eq!(android.config.audio.input_device, "default");
    assert!(!android.config.history.keep_audio);
    assert!(!android.config.history.keep_recent_audio.enabled);
    assert_eq!(android.config.logging.content_debug_until, None);
    assert_eq!(
        android.profiles,
        load_defaults(Platform::MacOs).value.profiles
    );
}

/// config.md 「기본 설정」: 파일 맨 위 주석은 새 설정 DB의 처음 값이고 앱이 설정 DB를 만들 때 넣는다는 것을 말한다.
#[test]
fn default_files_say_they_are_the_first_values_of_a_new_settings_db() {
    for (kind, platform) in DEFAULT_FILES
        .into_iter()
        .flat_map(|kind| PLATFORMS.map(|platform| (kind, platform)))
    {
        let text = default_text(kind, platform).unwrap();
        let first = text.lines().next().unwrap();
        assert!(
            first.starts_with(&format!("# talkloft {} — ", kind.file_name())),
            "{first}"
        );
        assert!(first.contains("새 설정 DB의 처음 값이다"), "{first}");
        assert!(first.contains("앱이 설정 DB를 만들 때 넣는다"), "{first}");
        assert!(
            !text.contains("고쳐 쓰지 않는다"),
            "옛 규칙 문장이 남았다: {kind:?} {platform:?}"
        );
    }
}

/// D-75 「제외 앱」: Android 기본은 비밀번호 관리자 패키지, 데스크톱 기본은 데스크톱 두 목록뿐이다. 기본 프로필은 Android
/// 패키지를 함께 가진다(「기본 프로필」).
#[test]
fn android_defaults_exclude_password_managers_and_profiles_carry_packages() {
    let android = load_defaults(Platform::Android).value;
    let apps = &android.config.context.exclude_apps;
    assert!(apps.macos_bundle.is_empty() && apps.windows_exe.is_empty());
    assert!(
        apps.android_package
            .contains(&"com.x8bit.bitwarden".to_owned())
    );
    let mac = load_defaults(Platform::MacOs).value;
    assert!(mac.config.context.exclude_apps.android_package.is_empty());
    let package = |id: &str| {
        android
            .profiles
            .get(id)
            .unwrap()
            .app_match
            .android_package
            .clone()
    };
    assert_eq!(
        package("messenger"),
        ["com.Slack", "com.kakao.talk", "com.discord"]
    );
    assert_eq!(package("document"), ["com.google.android.gm"]);
    assert!(package("ai_coding").is_empty());
}
