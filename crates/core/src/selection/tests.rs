use talkloft_config::{AppSet, Platform};
use talkloft_store::SelectionSource;

use super::*;

fn global() -> AppSet {
    AppSet {
        macos_bundle: vec!["com.1password.1password".into()],
        windows_exe: vec!["KeePassXC.exe".into()],
        android_package: Vec::new(),
    }
}

// --- 제외 판정 ---

#[test]
fn an_app_in_the_global_list_is_excluded() {
    assert!(excluded(
        Some("com.1password.1password"),
        Platform::MacOs,
        &global(),
        &AppSet::default()
    ));
    assert!(!excluded(
        Some("com.apple.TextEdit"),
        Platform::MacOs,
        &global(),
        &AppSet::default()
    ));
}

#[test]
fn the_profile_list_adds_to_the_global_one() {
    let profile = AppSet {
        macos_bundle: vec!["com.apple.TextEdit".into()],
        windows_exe: Vec::new(),
        android_package: Vec::new(),
    };
    assert!(excluded(
        Some("com.apple.TextEdit"),
        Platform::MacOs,
        &global(),
        &profile
    ));
    assert!(excluded(
        Some("com.1password.1password"),
        Platform::MacOs,
        &global(),
        &profile
    ));
}

#[test]
fn windows_compares_executables_without_case_and_ignores_bundles() {
    assert!(excluded(
        Some("keepassxc.EXE"),
        Platform::Windows,
        &global(),
        &AppSet::default()
    ));
    // 번들 ID 목록은 Windows 에서 보지 않는다.
    assert!(!excluded(
        Some("com.1password.1password"),
        Platform::Windows,
        &global(),
        &AppSet::default()
    ));
    // macOS 번들 ID 는 대소문자를 가린다.
    assert!(!excluded(
        Some("COM.1PASSWORD.1PASSWORD"),
        Platform::MacOs,
        &global(),
        &AppSet::default()
    ));
}

#[test]
fn an_unknown_app_is_not_excluded() {
    assert!(!excluded(None, Platform::MacOs, &global(), &global()));
    assert!(!excluded(Some("  "), Platform::MacOs, &global(), &global()));
}

// --- 길이 ---

#[test]
fn text_within_the_limit_is_kept_whole() {
    let text = "가".repeat(4000);
    let (kept, truncated) = truncate_middle(&text, 4000);
    assert_eq!(kept, text);
    assert!(!truncated);
    assert!(!exceeds(&text, 4000));
}

#[test]
fn text_over_the_limit_keeps_both_ends_and_fits() {
    let text = format!(
        "{}{}{}",
        "앞".repeat(3000),
        "중".repeat(3000),
        "뒤".repeat(3000)
    );
    let (kept, truncated) = truncate_middle(&text, 4000);
    assert!(truncated);
    assert!(exceeds(&text, 4000));
    assert_eq!(kept.chars().count(), 4000);
    assert!(kept.starts_with(&"앞".repeat(1999)));
    assert!(kept.ends_with(&"뒤".repeat(1998)));
    assert!(kept.contains(TRUNCATION_MARK));
    assert!(!kept.contains('중'));
}

#[test]
fn a_limit_smaller_than_the_mark_keeps_the_head() {
    let (kept, truncated) = truncate_middle("abcdef", 2);
    assert_eq!(kept, "ab");
    assert!(truncated);
}

#[test]
fn context_is_cut_in_the_middle_and_counts_what_was_read() {
    let text = "x".repeat(50);
    let ctx = SelectionContext::new(&text, SelectionSource::Accessibility, Some(true), 10).unwrap();
    assert_eq!(ctx.chars(), 10);
    assert_eq!(ctx.read_chars, 50);
    assert!(ctx.truncated);
    assert_eq!(ctx.editable, Some(true));
}

#[test]
fn blank_selection_is_no_context() {
    assert!(
        SelectionContext::new(" \n\t", SelectionSource::Accessibility, Some(true), 10).is_none()
    );
}

#[test]
fn copy_fallback_never_knows_whether_it_is_editable() {
    let ctx =
        SelectionContext::new("hello", SelectionSource::CopyFallback, Some(true), 10).unwrap();
    assert_eq!(ctx.editable, None);
}

// --- 기록 열 ---

#[test]
fn record_keeps_the_text_when_store_context_is_on() {
    let ctx = SelectionContext::new("안녕 Kim", SelectionSource::Accessibility, Some(false), 100)
        .unwrap();
    let r = ctx.record(true);
    assert_eq!(
        r.text.as_ref().map(|t| t.expose().as_str()),
        Some("안녕 Kim")
    );
    assert_eq!(r.len, 6);
    assert_eq!(r.hash, text_hash("안녕 Kim"));
    assert!(r.hash.starts_with("sha256:"));
    assert_eq!(r.hash.len(), "sha256:".len() + 64);
    assert_eq!(r.source, SelectionSource::Accessibility);
    assert_eq!(r.editable, Some(false));
}

#[test]
fn store_context_false_keeps_only_length_and_hash() {
    let ctx =
        SelectionContext::new("secret plan", SelectionSource::CopyFallback, None, 100).unwrap();
    let r = ctx.record(false);
    assert!(r.text.is_none());
    assert_eq!(r.len, 11);
    assert_eq!(r.hash, text_hash("secret plan"));
    assert_eq!(r.source, SelectionSource::CopyFallback);
}

#[test]
fn debug_never_shows_the_selection() {
    let ctx =
        SelectionContext::new("canary-7f3a", SelectionSource::Accessibility, None, 100).unwrap();
    let printed = format!("{ctx:?} {:?}", ctx.record(true));
    assert!(!printed.contains("canary"), "{printed}");
}

// --- STT 용어 ---

#[test]
fn terms_are_latin_words_and_names_in_order() {
    let terms =
        context_terms("Kim님, PR #42 의 useEffect 랑 React.memo 확인 부탁해요. node.js 버전도요.");
    assert_eq!(terms, ["Kim", "PR", "useEffect", "React.memo", "node.js"]);
}

#[test]
fn terms_drop_stopwords_short_words_and_duplicates() {
    let terms = context_terms("The API and the api of a Kubernetes x cluster, Kubernetes!");
    assert_eq!(terms, ["API", "Kubernetes", "cluster"]);
}

#[test]
fn terms_are_capped() {
    let text: String = (0..50).map(|i| format!("Term{i} ")).collect();
    assert_eq!(context_terms(&text).len(), MAX_CONTEXT_TERMS);
}

#[test]
fn hangul_only_text_has_no_terms() {
    assert!(context_terms("내일 회의는 세 시에 하자").is_empty());
}

// --- 선택 뒤 띄어쓰기 (D-62) ---

#[test]
fn a_space_goes_between_a_selection_and_a_result_that_would_touch() {
    assert!(space_after_selection("설명합니다.", "이 문장을 고쳐 줘"));
    assert!(space_after_selection("Kim님", "PR 봤어요"));
}

#[test]
fn no_space_when_either_side_already_has_one() {
    assert!(!space_after_selection("설명합니다. ", "이 문장을"));
    assert!(!space_after_selection("한 줄\n", "다음 줄"));
    assert!(!space_after_selection("설명합니다.\t", "이 문장을"));
    assert!(!space_after_selection("설명합니다.", " 이 문장을"));
    assert!(!space_after_selection("설명합니다.", "\n이 문장을"));
}

#[test]
fn no_space_for_an_empty_side() {
    assert!(!space_after_selection("", "이 문장을"));
    assert!(!space_after_selection("설명합니다.", ""));
}

/// Android 는 `android_package` 만 보고 대소문자를 가린다(D-75 「제외 앱」). 데스크톱 목록은 같은 글자가 와도 맞추지 않는다.
#[test]
fn android_matches_only_package_lists_with_case() {
    for app in ["com.1password.1password", "KeePassXC.exe"] {
        assert!(!excluded(
            Some(app),
            Platform::Android,
            &global(),
            &global()
        ));
    }
    let global = AppSet {
        android_package: vec!["com.x8bit.bitwarden".into()],
        ..AppSet::default()
    };
    let profile = AppSet {
        android_package: vec!["org.example.vault".into()],
        ..AppSet::default()
    };
    let empty = AppSet::default();
    for app in ["com.x8bit.bitwarden", "org.example.vault"] {
        assert!(
            excluded(Some(app), Platform::Android, &global, &profile),
            "{app}"
        );
    }
    assert!(!excluded(
        Some("COM.X8BIT.BITWARDEN"),
        Platform::Android,
        &global,
        &empty
    ));
    assert!(!excluded(
        Some("com.x8bit.bitwarden"),
        Platform::MacOs,
        &global,
        &empty
    ));
}
