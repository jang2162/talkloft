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
    // `plain` 은 match 가 없어 앱 매칭으로는 고르지 않는다. 여기서 `plain` 이 나온 것은 첫 켜진 프로필이라서다.
    assert_eq!(
        choose(&file, Platform::MacOs, None, Some("com.apple.mail"), None),
        picked("plain", ProfileSource::FirstEnabled)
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

#[test]
fn missing_or_disabled_default_uses_the_first_enabled_profile() {
    let no_default = profiles(
        r#"
profiles:
  - id: muted
    enabled: false
  - id: a
  - id: b
"#,
    );
    assert_eq!(
        choose(&no_default, Platform::MacOs, None, None, None),
        picked("a", ProfileSource::FirstEnabled)
    );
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
        picked("a", ProfileSource::FirstEnabled)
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
