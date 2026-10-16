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

/// 설정 DB 값 타입도 같은 내용을 `serde_json` 값으로 든다. 쓰기 경로가 `?change`·`?imported`를 찍어도 지시문·공통
/// 지침·스타일 규칙·예시 문장·창 제목 정규식·모델 파일 경로가 나가지 않아야 한다. 몫 이름·자연 키·수는 보여도 된다.
#[test]
fn settings_value_types_debug_hide_prompt_content_and_window_titles() {
    use talkloft_config::settings::{
        Change, ExportOptions, ImportFile, ImportMode, ImportOptions, Part, Settings, SttModel,
        export, import, initial_settings,
    };
    let sources = canary_sources();
    let files: Vec<ImportFile> = [
        (Part::Profiles, sources.profiles.clone()),
        (Part::PromptStyles, sources.styles.clone()),
        (Part::PromptExamples, sources.examples.clone()),
        (Part::PromptRules, sources.rules.clone()),
    ]
    .into_iter()
    .map(|(part, text)| ImportFile {
        part,
        path: part.file_name().into(),
        text: text.unwrap(),
    })
    .collect();
    let options = ImportOptions {
        mode: ImportMode::Replace,
        platform: Platform::MacOs,
        home: None,
    };
    let imported = import(&files, &initial_settings(Platform::MacOs), &options).unwrap();
    let settings: Settings = imported.settings.clone();
    let exported = export(
        &settings,
        &Part::ALL,
        &ExportOptions {
            platform: Platform::MacOs,
            redact: false,
        },
    );
    assert!(
        exported.iter().any(|f| f.text.contains(CANARY)),
        "시험 전제: 내용이 들어 있다"
    );

    let mut printed = vec![
        format!("{imported:?}"),
        format!("{settings:?}"),
        format!("{files:?}"),
        format!("{exported:?}"),
        format!(
            "{:?}",
            Change::SetSttModel(SttModel::File("/Users/CANARY/m.gguf".into()))
        ),
        format!(
            "{:?}",
            Change::SetKey {
                path: talkloft_config::KeyPath::parse("hotkeys.record.keys"),
                value: "CANARY-VALUE".into(),
            }
        ),
    ];
    printed.extend(Part::ALL.map(|part| format!("{:?}", settings.part(part))));
    for text in &printed {
        assert!(!text.contains(CANARY), "{text}");
    }
    assert!(
        printed[1].contains("\"a\""),
        "자연 키는 보인다: {}",
        printed[1]
    );
}
