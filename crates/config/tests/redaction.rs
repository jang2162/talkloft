//! 프롬프트 내용과 창 제목 정규식이 `Debug`로 새지 않는지 본다(구현 안내 규칙 3).
//! 소비자가 `tracing::debug!(?config_set)`처럼 통째로 찍어도 내용은 나가지 않아야 한다.

use talkloft_config::{ConfigSet, FileKind, Platform, Sources};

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

/// `model_path` 는 사용자 이름이 들 수 있는 파일 경로라 `Debug` 에 싣지 않는다(`redact.rs` 머리의 경로 규칙).
/// `ConfigSet`·`LoadedSettings` 를 통째로 찍어도 이 타입의 `Debug` 를 지난다.
#[test]
fn stt_provider_debug_hides_the_model_path() {
    use talkloft_config::config_file::{SttDevice, SttProviderConfig, SttProviderType};
    let provider = SttProviderConfig {
        kind: SttProviderType::TranscribeCpp,
        model: None,
        model_path: Some("/Users/CANARY/models/m.gguf".into()),
        quant: Some("q5_0".into()),
        device: Some(SttDevice::Auto),
        timeout_ms: Some(9000),
        base_url: None,
        api_key: None,
        vocabulary: None,
        language: None,
        zero_retention: None,
    };
    for debug in [format!("{provider:?}"), format!("{provider:#?}")] {
        assert!(!debug.contains(CANARY), "{debug}");
        assert!(debug.contains("model_path"), "{debug}");
        assert!(debug.contains("q5_0"), "다른 필드는 그대로 보인다: {debug}");
    }
}

/// 원격 STT 제공자의 `base_url` 은 userinfo·쿼리에 키를 넣는 서버가 있어 `Debug` 에 싣지 않는다(D-55).
#[test]
fn stt_provider_debug_hides_the_base_url() {
    use talkloft_config::config_file::SttProviderConfig;
    let provider = SttProviderConfig::openai_compatible(
        "http://user:CANARY@gpu-box.local:8080/v1?key=CANARY",
        "whisper-large-v3-turbo",
    );
    for debug in [format!("{provider:?}"), format!("{provider:#?}")] {
        assert!(!debug.contains(CANARY), "{debug}");
        assert!(!debug.contains("gpu-box"), "주소 전체를 가린다: {debug}");
        assert!(debug.contains("whisper-large-v3-turbo"), "{debug}");
    }
}

/// 진단 사본(내보내기의 가림)과 평가 스냅숏(`config.snapshot.yaml`)은 원격 STT 주소의 userinfo·쿼리도 가린다(D-55).
#[test]
fn stt_provider_base_url_secrets_are_masked_in_diagnostics_and_snapshots() {
    use talkloft_config::settings::{
        ExportOptions, ImportFile, ImportMode, ImportOptions, Part, export, import,
        initial_settings, snapshot,
    };
    let config = "version: 1\nstt:\n  mode: remote_first\n  remote: remote\n  providers:\n    local:\n      type: transcribe_cpp\n      model: qwen3-asr-1.7b\n    remote:\n      type: openai_compatible\n      base_url: http://user:CANARY@gpu-box.local:8080/v1?key=CANARY\n      model: whisper-large-v3-turbo\nllm:\n  providers:\n    local:\n      type: openai_compatible\n      base_url: http://localhost:11434/v1\n      model: m\n";
    let imported = import(
        &[ImportFile {
            part: Part::Config,
            path: "config.yaml".into(),
            text: config.into(),
        }],
        &initial_settings(Platform::MacOs),
        &ImportOptions {
            mode: ImportMode::Replace,
            platform: Platform::MacOs,
            home: None,
        },
    )
    .expect("가져온다");
    let diagnostic: String = export(
        &imported.settings,
        &[Part::Config],
        &ExportOptions {
            platform: Platform::MacOs,
            redact: true,
        },
    )
    .into_iter()
    .map(|f| f.text)
    .collect();
    assert!(!diagnostic.contains(CANARY), "{diagnostic}");
    assert!(diagnostic.contains("gpu-box.local:8080/v1"), "{diagnostic}");

    let set = imported
        .settings
        .to_config_set(Platform::MacOs)
        .expect("검증을 지난다")
        .value;
    let snapshot_text: String = snapshot(&set).into_iter().map(|f| f.text).collect();
    assert!(!snapshot_text.contains(CANARY), "{snapshot_text}");
    assert!(
        snapshot_text.contains("gpu-box.local:8080/v1"),
        "{snapshot_text}"
    );
}
