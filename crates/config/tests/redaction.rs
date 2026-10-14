//! 프롬프트 내용과 창 제목 정규식이 `Debug`로 새지 않는지 본다(구현 안내 규칙 3).
//! 소비자가 `tracing::debug!(?config_set)`처럼 통째로 찍어도 내용은 나가지 않아야 한다.

use std::sync::Arc;

use talkloft_config::{ConfigSet, FileKind, LoadError, Platform, Sources, reload};

const CANARY: &str = "CANARY";

fn canary_sources() -> Sources {
    let profiles = "version: 1\nprofiles:\n  - id: a\n    match: { window_title: ['(?i)CANARY-TITLE'] }\n    llm:\n      instructions: |\n        CANARY-INSTRUCTIONS 축약하지 말 것.\n";
    let styles = "version: 1\nstyles:\n  casual:\n    extra_rules: [CANARY-RULE]\n";
    let examples = "version: 1\nexamples:\n  - id: e1\n    input: CANARY-INPUT 확인해 봐\n    output: CANARY-OUTPUT 확인해 봐.\n";
    Sources::new("/cfg")
        .with(FileKind::Config, "version: 1\n")
        .with(FileKind::Profiles, profiles)
        .with(FileKind::Dictionary, "version: 1\n")
        .with(FileKind::Styles, styles)
        .with(FileKind::Examples, examples)
        .with_rules("CANARY-RULES-MD 종결 어미를 바꾸지 말 것.\n")
}

fn load() -> ConfigSet {
    ConfigSet::from_sources(&canary_sources(), Platform::MacOs)
        .unwrap()
        .value
}

#[test]
fn config_set_debug_hides_prompt_content_and_window_titles() {
    let set = load();
    for debug in [format!("{set:?}"), format!("{set:#?}")] {
        assert!(!debug.contains(CANARY), "{debug}");
        assert!(debug.contains("<redacted len="), "{debug}");
    }
    // 내용은 그대로 읽힌다. 가리는 것은 Debug뿐이다.
    let profile = &set.profiles.profiles[0];
    assert!(
        profile
            .llm
            .instructions
            .as_deref()
            .unwrap()
            .contains("CANARY-INSTRUCTIONS")
    );
    assert_eq!(profile.app_match.window_title, ["(?i)CANARY-TITLE"]);
}

#[test]
fn redacted_debug_keeps_structure_visible() {
    let debug = format!("{:?}", load());
    // 구조 정보(ID, 개수, 길이)는 남아 디버깅에 쓸 수 있다.
    assert!(debug.contains("id: \"a\""), "{debug}");
    assert!(debug.contains("id: \"e1\""), "{debug}");
    let instructions = "CANARY-INSTRUCTIONS 축약하지 말 것.\n".chars().count();
    assert!(
        debug.contains(&format!("<redacted len={instructions}>")),
        "{debug}"
    );
}

#[test]
fn reload_debug_hides_prompt_content() {
    let previous = Arc::new(load());
    let outcome = reload(&previous, Err(LoadError::Invalid(Default::default())));
    let debug = format!("{outcome:?}");
    assert!(!debug.contains(CANARY), "{debug}");
}
