use std::path::Path;

use talkloft_config::{Platform, ProfilesFile, parse_profiles};

use super::*;

fn profiles(yaml: &str) -> ProfilesFile {
    let yaml = if yaml.contains("version:") {
        yaml.to_owned()
    } else {
        format!("version: 1\n{yaml}")
    };
    parse_profiles(Path::new("profiles.yaml"), &yaml)
        .expect("test profiles are valid")
        .value
}

/// config.md 「profiles.yaml」 예시의 매칭 부분.
fn design_profiles() -> ProfilesFile {
    profiles(
        r#"
version: 1
default: messenger
profiles:
  - id: ai_coding
    name: AI 코딩 도구
    hotkey: { keys: right_cmd, mode: hybrid }
    match:
      macos_bundle: [com.apple.Terminal, com.googlecode.iterm2]
      windows_exe: [WindowsTerminal.exe]
      window_title: ['(?i)claude code']
  - id: messenger
    name: 메신저
    match:
      macos_bundle: [com.tinyspeck.slackmacgap, com.kakao.KakaoTalkMac, com.hnc.Discord]
      windows_exe: [slack.exe, KakaoTalk.exe, Discord.exe]
  - id: document
    name: 문서
    match:
      macos_bundle: [com.apple.mail]
      windows_exe: [OUTLOOK.EXE]
"#,
    )
}

fn choose(
    file: &ProfilesFile,
    platform: Platform,
    forced: Option<&str>,
    app: Option<&str>,
    title: Option<&str>,
) -> Option<(String, ProfileSource)> {
    ProfileMatcher::new(file, platform)
        .choose(forced, app, title)
        .map(|c| (c.id, c.source))
}

fn picked(id: &str, source: ProfileSource) -> Option<(String, ProfileSource)> {
    Some((id.to_owned(), source))
}

#[test]
fn dedicated_hotkey_wins_over_app_match() {
    let file = design_profiles();
    assert_eq!(
        choose(
            &file,
            Platform::MacOs,
            Some("document"),
            Some("com.tinyspeck.slackmacgap"),
            None
        ),
        picked("document", ProfileSource::Hotkey)
    );
}

#[test]
fn app_match_uses_the_platform_list() {
    let file = design_profiles();
    assert_eq!(
        choose(&file, Platform::MacOs, None, Some("com.apple.mail"), None),
        picked("document", ProfileSource::AppMatch)
    );
    assert_eq!(
        choose(&file, Platform::Windows, None, Some("slack.exe"), None),
        picked("messenger", ProfileSource::AppMatch)
    );
    // macOS 에서는 Windows 실행 파일 목록을 보지 않는다.
    assert_eq!(
        choose(&file, Platform::MacOs, None, Some("slack.exe"), None),
        picked("messenger", ProfileSource::Default)
    );
}

#[test]
fn window_title_must_also_match_when_given() {
    let file = design_profiles();
    assert_eq!(
        choose(
            &file,
            Platform::MacOs,
            None,
            Some("com.apple.Terminal"),
            Some("~/talkloft — Claude Code")
        ),
        picked("ai_coding", ProfileSource::AppMatch)
    );
    // 앱은 맞지만 창 제목이 다르면 그 프로필이 아니다.
    assert_eq!(
        choose(
            &file,
            Platform::MacOs,
            None,
            Some("com.apple.Terminal"),
            Some("vim")
        ),
        picked("messenger", ProfileSource::Default)
    );
    // 창 제목을 읽지 못했으면(접근성 권한 없음) 창 제목 조건은 맞지 않는다.
    assert_eq!(
        choose(
            &file,
            Platform::MacOs,
            None,
            Some("com.apple.Terminal"),
            None
        ),
        picked("messenger", ProfileSource::Default)
    );
}

#[test]
fn first_matching_profile_in_list_order_wins() {
    let file = profiles(
        r#"
profiles:
  - id: first
    match: { macos_bundle: [com.example.app] }
  - id: second
    match: { macos_bundle: [com.example.app] }
"#,
    );
    assert_eq!(
        choose(&file, Platform::MacOs, None, Some("com.example.app"), None),
        picked("first", ProfileSource::AppMatch)
    );
}

#[test]
fn app_ids_compare_without_case() {
    let file = design_profiles();
    assert_eq!(
        choose(&file, Platform::Windows, None, Some("outlook.exe"), None),
        picked("document", ProfileSource::AppMatch)
    );
}

#[test]
fn title_only_match_applies_to_any_app() {
    let file = profiles(
        r#"
default: other
profiles:
  - id: other
  - id: pr
    match: { window_title: ['Pull Request'] }
"#,
    );
    assert_eq!(
        choose(
            &file,
            Platform::MacOs,
            None,
            Some("com.google.Chrome"),
            Some("Fix bug · Pull Request #1")
        ),
        picked("pr", ProfileSource::AppMatch)
    );
    assert_eq!(
        choose(&file, Platform::MacOs, None, None, Some("Inbox")),
        picked("other", ProfileSource::Default)
    );
}

#[test]
fn profile_without_match_is_never_auto_selected() {
    let file = profiles(
        r#"
profiles:
  - id: plain
  - id: slack
    match: { macos_bundle: [com.tinyspeck.slackmacgap] }
"#,
    );
    // `plain` 은 match 가 없어 앱 매칭으로는 고르지 않는다. `default` 도 없으니 프로필 없이 녹음한다.
    assert_eq!(
        choose(&file, Platform::MacOs, None, Some("com.apple.mail"), None),
        None
    );
}

#[test]
fn disabled_profile_is_neither_matched_nor_forced() {
    let file = profiles(
        r#"
default: on
profiles:
  - id: muted
    enabled: false
    match: { macos_bundle: [com.apple.mail] }
  - id: on
"#,
    );
    assert_eq!(
        choose(&file, Platform::MacOs, None, Some("com.apple.mail"), None),
        picked("on", ProfileSource::Default)
    );
    assert_eq!(
        choose(&file, Platform::MacOs, Some("muted"), None, None),
        picked("on", ProfileSource::Default)
    );
}

#[test]
fn unknown_forced_profile_falls_back_to_matching() {
    // 설정을 다시 읽어 전용 단축키의 프로필이 사라진 사이에 눌린 경우.
    let file = design_profiles();
    assert_eq!(
        choose(
            &file,
            Platform::MacOs,
            Some("gone"),
            Some("com.apple.mail"),
            None
        ),
        picked("document", ProfileSource::AppMatch)
    );
}

/// 결정 7: `default` 가 없거나 꺼진 프로필을 가리키면 목록의 다른 프로필로 대신하지 않고 프로필 없이
/// `config.yaml` 기본값으로 녹음한다.
#[test]
fn missing_or_disabled_default_means_no_profile() {
    let no_default = profiles(
        r#"
profiles:
  - id: muted
    enabled: false
  - id: a
  - id: b
"#,
    );
    assert_eq!(choose(&no_default, Platform::MacOs, None, None, None), None);
    let disabled_default = profiles(
        r#"
default: muted
profiles:
  - id: muted
    enabled: false
  - id: a
"#,
    );
    assert_eq!(
        choose(&disabled_default, Platform::MacOs, None, None, None),
        None
    );
}

/// 리뷰가 지적한 위험: 설계 예시에서 `default` 를 빼면 첫 프로필 `ai_coding` 의 출력 설정(`press_enter` 등)이
/// 아무 앱에서나 쓰였다. 이제 맞는 앱이 없으면 어느 프로필도 고르지 않는다. 맞는 앱은 그대로 그 프로필이다.
#[test]
fn removing_default_does_not_hand_unmatched_apps_to_the_first_profile() {
    let mut file = design_profiles();
    file.default = None;
    for app in [Some("com.example.Unknown"), None] {
        assert_eq!(
            choose(&file, Platform::MacOs, None, app, None),
            None,
            "{app:?}"
        );
    }
    assert_eq!(
        choose(&file, Platform::MacOs, None, Some("com.apple.mail"), None),
        picked("document", ProfileSource::AppMatch)
    );
    // 목록 순서를 바꿔도 맞지 않는 앱의 결과는 그대로다.
    file.profiles.reverse();
    assert_eq!(
        choose(
            &file,
            Platform::MacOs,
            None,
            Some("com.example.Unknown"),
            None
        ),
        None
    );
}

#[test]
fn no_enabled_profile_means_config_defaults() {
    assert_eq!(
        choose(&ProfilesFile::default(), Platform::MacOs, None, None, None),
        None
    );
    let all_off = profiles(
        r#"
profiles:
  - id: muted
    enabled: false
"#,
    );
    assert_eq!(choose(&all_off, Platform::MacOs, None, None, None), None);
}

#[test]
fn choice_index_points_into_the_profiles_list() {
    let file = design_profiles();
    let choice = ProfileMatcher::new(&file, Platform::MacOs)
        .choose(None, Some("com.apple.mail"), None)
        .unwrap();
    assert_eq!(file.profiles[choice.index].id, choice.id);
    assert_eq!(choice.index, 2);
}

#[test]
fn debug_output_hides_title_patterns() {
    let matcher = ProfileMatcher::new(&design_profiles(), Platform::MacOs);
    let debug = format!("{matcher:?}");
    assert!(!debug.contains("claude code"), "{debug}");
}

/// Android 는 `match.android_package` 만 본다(D-75 「프로필」). 데스크톱 앱 조건도, 창 제목도(Android 에는 창 제목이
/// 없다, config.md 「profiles.yaml」) Android 에서 맞지 않는다 — 데스크톱 번들 ID 나 실행 파일 이름과 같은 글자가
/// 오더라도 `default` 로 간다. 칩(전용 단축키 자리)으로 고른 프로필은 그대로 쓴다.
#[test]
fn android_matches_no_desktop_app_or_window_title_and_uses_the_default() {
    let file = design_profiles();
    for (app, title) in [
        (Some("com.tinyspeck.slackmacgap"), None),
        (Some("slack.exe"), None),
        (Some("com.apple.Terminal"), Some("Claude Code")),
        (None, Some("Claude Code")),
    ] {
        assert_eq!(
            choose(&file, Platform::Android, None, app, title),
            picked("messenger", ProfileSource::Default),
            "{app:?} {title:?}"
        );
    }
    let title_only = profiles(
        "default: b\nprofiles:\n  - id: a\n    match: { window_title: ['(?i)claude'] }\n  - id: b\n",
    );
    assert_eq!(
        choose(&title_only, Platform::Android, None, None, Some("claude")),
        picked("b", ProfileSource::Default)
    );
    assert_eq!(
        choose(&file, Platform::Android, Some("document"), None, None),
        picked("document", ProfileSource::Hotkey)
    );
}

/// 기본 프로필 꼴(D-75 「기본 프로필」): 한 프로필이 데스크톱 목록과 Android 패키지를 함께 가진다.
fn synced_profiles() -> ProfilesFile {
    profiles(
        r#"
default: messenger
profiles:
  - id: ai_coding
    match:
      macos_bundle: [com.apple.Terminal]
      android_package: [com.termux]
      window_title: ['(?i)claude code']
  - id: messenger
    match:
      macos_bundle: [com.tinyspeck.slackmacgap]
      windows_exe: [slack.exe]
      android_package: [com.Slack, com.kakao.talk]
  - id: document
    match:
      macos_bundle: [com.apple.mail]
      android_package: [com.google.android.gm]
  - id: android_only
    match:
      android_package: [org.example.notes]
      window_title: ['(?i)notes']
"#,
    )
}

/// 데스크톱 목록을 함께 가진 프로필도 Android 에서는 패키지로 맞는다(D-72 B2 리뷰 사소 2: 데스크톱 목록이 있다고
/// `unmatchable` 이 되면 「메신저」가 Android 에서 끝내 맞지 않는다). 패키지 이름은 대소문자를 가린다.
#[test]
fn android_matches_its_package_list_case_sensitively() {
    let file = synced_profiles();
    assert_eq!(
        choose(&file, Platform::Android, None, Some("com.kakao.talk"), None),
        picked("messenger", ProfileSource::AppMatch)
    );
    assert_eq!(
        choose(
            &file,
            Platform::Android,
            None,
            Some("com.google.android.gm"),
            None
        ),
        picked("document", ProfileSource::AppMatch)
    );
    for other in [
        "com.slack",
        "COM.SLACK",
        "com.tinyspeck.slackmacgap",
        "slack.exe",
    ] {
        assert_eq!(
            choose(&file, Platform::Android, None, Some(other), None),
            picked("messenger", ProfileSource::Default),
            "{other}"
        );
    }
    // 칩으로 고른 것이 앱 매칭보다 앞선다.
    assert_eq!(
        choose(
            &file,
            Platform::Android,
            Some("document"),
            Some("com.Slack"),
            None
        ),
        picked("document", ProfileSource::Hotkey)
    );
}

/// `window_title` 이 있는 프로필은 Android 에서 자동 선택되지 않는다 — 패키지가 맞아도(D-75 「프로필」).
#[test]
fn a_window_title_makes_a_profile_unmatchable_on_android() {
    let file = synced_profiles();
    for app in ["com.termux", "org.example.notes"] {
        assert_eq!(
            choose(&file, Platform::Android, None, Some(app), Some("notes")),
            picked("messenger", ProfileSource::Default),
            "{app}"
        );
    }
}

/// 데스크톱도 Android 목록만 있는 프로필을 「다른 OS 의 목록만 있음」으로 본다(D-72 B2 리뷰 사소 2). 안 그러면
/// `android_package` 와 창 제목만 가진 프로필이 macOS·Windows 에서 창 제목만으로 맞는다.
#[test]
fn an_android_only_profile_is_unmatchable_on_desktop() {
    let file = synced_profiles();
    for platform in [Platform::MacOs, Platform::Windows] {
        assert_eq!(
            choose(
                &file,
                platform,
                None,
                Some("org.example.notes"),
                Some("notes")
            ),
            picked("messenger", ProfileSource::Default),
            "{platform:?}"
        );
    }
    // 데스크톱 쪽은 여전히 대소문자를 가리지 않는다.
    assert_eq!(
        choose(&file, Platform::MacOs, None, Some("COM.APPLE.MAIL"), None),
        picked("document", ProfileSource::AppMatch)
    );
}
