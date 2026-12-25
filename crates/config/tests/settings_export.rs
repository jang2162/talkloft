//! YAML 내보내기와 평가 스냅숏 시험. 규칙 원본은 docs/guides/design/config.md 「내보내기」,
//! 가린 사본은 docs/guides/design/logging.md 「충돌 기록과 진단 정보 내보내기」, 스냅숏은 evaluation.md
//! `config.snapshot.yaml` 문장.

use std::path::PathBuf;

use serde_json::{Value, json};
use talkloft_config::Platform;
use talkloft_config::settings::{
    Change, Entry, ExportFile, ExportOptions, ImportFile, ImportMode, ImportOptions, Part,
    Settings, SttModel, export, import, initial_settings, snapshot,
};

fn doc(value: Value) -> serde_json::Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn plain() -> ExportOptions {
    ExportOptions {
        platform: Platform::MacOs,
        redact: false,
    }
}

fn reimport(files: &[ExportFile], current: &Settings) -> Settings {
    let files: Vec<_> = files
        .iter()
        .map(|f| ImportFile {
            part: f.part,
            path: PathBuf::from(f.part.file_name()),
            text: f.text.clone(),
        })
        .collect();
    let options = ImportOptions {
        mode: ImportMode::Replace,
        platform: Platform::MacOs,
        home: None,
    };
    match import(&files, current, &options) {
        Ok(imported) => {
            assert_eq!(imported.warnings, [], "다시 가져와도 경고가 없다");
            imported.settings
        }
        Err(errors) => panic!(
            "{errors}\n---\n{}",
            files
                .iter()
                .map(|f| f.text.as_str())
                .collect::<Vec<_>>()
                .join("\n---\n")
        ),
    }
}

fn text_of(files: &[ExportFile], part: Part) -> &str {
    &files.iter().find(|f| f.part == part).unwrap().text
}

/// 까다로운 값을 고루 담은 설정: 여러 줄 지시문, `#`·`: `·따옴표가 든 문자열, 숫자처럼 보이는 문자열, 점이 든 키,
/// `null`, 빈 맵·목록, 유니코드.
fn tricky() -> Settings {
    let mut settings = initial_settings(Platform::MacOs);
    settings.config.insert(
        "hotkeys".into(),
        json!({ "record": "f5", "paste_last": null, "profiles": { "team.chat": null, "messenger": { "keys": "ctrl+m" } } }),
    );
    settings.config.insert(
        "stats".into(),
        json!({ "typing_cpm": 280, "prices": { "openai-fast": { "input_per_mtok": 0.15, "output_per_mtok": 0.6, "currency": "USD" } } }),
    );
    settings.config.insert(
        "history".into(),
        json!({ "retention_days": null, "keep_recent_audio": {} }),
    );
    settings
        .config
        .insert("models".into(), json!({ "mirrors": [] }));
    settings.config.insert(
        "context".into(),
        json!({ "exclude_apps": ["com.example.a", "B.exe"] }),
    );
    let ai = &mut settings.profiles.items[0].body;
    ai.insert(
        "name".into(),
        json!("  앞뒤 공백 # 그리고: 콜론 \"따옴표\" 'ㅎ' "),
    );
    ai.insert(
        "llm".into(),
        json!({ "chain": ["local"], "style": "minimal", "instructions": "첫 줄\n  들여쓴 둘째 줄\n\n빈 줄 뒤 # 해시\n\n" }),
    );
    let messenger = &mut settings.profiles.items[1].body;
    messenger.insert("name".into(), json!("yes"));
    messenger.insert("stt".into(), json!({ "language": null }));
    messenger.insert(
        "match".into(),
        json!({ "window_title": ["(?i)^- [x]: .*$", "123", "", "multi\nline"] }),
    );
    settings.profiles.items.push(Entry {
        key: "team.chat".into(),
        body: doc(json!({ "hotkey": "ctrl+t", "enabled": false })),
    });
    settings.dictionary.replacements.push(Entry {
        key: "- 대시로 시작".into(),
        body: doc(json!({ "to": "true", "particles": false })),
    });
    settings.dictionary.vocabulary.push("null".into());
    settings.dictionary.vocabulary.push("1.0".into());
    settings.prompt_rules = Some("  들여쓴 첫 줄\n끝 줄바꿈 없음".into());
    settings.prompt_styles =
        doc(json!({ "styles": { "casual": { "extra_rules": ["반말", "이모지: 없음"] } } }));
    settings.prompt_examples = doc(json!({ "examples": [
        { "id": "e1", "scope": { "style": "casual" }, "input": "입력\n", "output": "출력", "source": null }
    ] }));
    settings
}

/// 원격 STT 제공자와 STT 방식(D-55)을 담은 설정.
fn remote_stt() -> Settings {
    let mut settings = initial_settings(Platform::MacOs);
    let stt = settings
        .config
        .get_mut("stt")
        .and_then(Value::as_object_mut)
        .expect("처음 설정에 stt 제공자가 있다");
    stt.insert("mode".into(), json!("remote_first"));
    stt.insert("remote".into(), json!("remote"));
    stt.get_mut("providers")
        .and_then(Value::as_object_mut)
        .expect("제공자 맵")
        .insert(
            "remote".into(),
            json!({ "type": "openai_compatible", "base_url": "http://100.64.0.10:8080/v1", "model": "whisper-large-v3-turbo", "api_key": "keychain:remote-stt", "timeout_ms": 8000, "vocabulary": false }),
        );
    settings.profiles.items[1]
        .body
        .insert("stt".into(), json!({ "mode": "local" }));
    settings
}

/// 통합 처리(D-74): 기기 `pipeline.*` 와 프로필 `pipeline.mode`.
fn integrated_pipeline() -> Settings {
    let mut settings = initial_settings(Platform::MacOs);
    settings.config.insert(
        "pipeline".into(),
        json!({
            "mode": "integrated",
            "relay": "home",
            "relays": { "home": { "base_url": "https://relay.home.ts.net", "token": "keychain:relay-home", "finish_timeout_ms": 20000, "opus_kbps": 24 } },
        }),
    );
    settings.profiles.items[1]
        .body
        .insert("pipeline".into(), json!({ "mode": "steps" }));
    settings
}

// --- 왕복 ---------------------------------------------------------------------

/// 내보낸 것을 그대로 가져오면 같은 값이 된다.
#[test]
fn export_then_import_gives_the_same_values() {
    for settings in [
        initial_settings(Platform::MacOs),
        tricky(),
        remote_stt(),
        integrated_pipeline(),
    ] {
        settings
            .to_config_set(Platform::MacOs)
            .expect("시험 설정이 검증을 지난다");
        let files = export(&settings, &Part::ALL, &plain());
        let back = reimport(&files, &Settings::default());
        assert_eq!(back, settings);
    }
}

/// 저장된 값만 쓴다. 기기 설정에서 저장되지 않은 키는 앱 기본값을 주석 줄로 쓰고, 주석이라 다시 가져와도 저장되지 않는다.
#[test]
fn unset_config_keys_are_written_as_commented_defaults() {
    let mut settings = initial_settings(Platform::MacOs);
    settings
        .config
        .insert("vad".into(), json!({ "pause_ms": 300 }));
    let files = export(&settings, &[Part::Config], &plain());
    let text = text_of(&files, Part::Config);
    assert!(text.contains("\nvad:\n  # backend: silero  # 기본값\n  pause_ms: 300\n  # max_chunk_ms: 12000  # 기본값\n"), "{text}");
    assert!(
        text.contains(
            "\n# audio:  # 기본값\n#   input_device: default\n#   media_during_recording: keep\n"
        ),
        "{text}"
    );
    // `stt.language` 의 내장 기본값은 「생략 = 받아쓰기 언어 팩 따름」이다. 키를 찾을 수 있게 고른 팩(내장 기본 `ko`)의 값을
    // 기본값 주석으로 쓴다(D-76).
    assert!(text.contains("\n  # language: ko  # 기본값\n"), "{text}");
    assert!(
        !text.contains("\n  # chain"),
        "chain 은 저장돼 있어 주석이 아니다: {text}"
    );
    let back = reimport(&files, &settings);
    assert_eq!(back.config, settings.config);
    assert_eq!(back.config["vad"], json!({ "pause_ms": 300 }));
}

#[test]
fn exported_files_start_with_the_header_and_follow_schema_order() {
    let mut settings = initial_settings(Platform::MacOs);
    settings.dictionary.vocabulary = vec!["React".into()];
    settings.dictionary.replacements = vec![talkloft_config::settings::Entry {
        key: "리액트".into(),
        body: json!({ "to": "React" }).as_object().unwrap().clone(),
    }];
    settings.dictionary.language = json!({ "primary": "ko", "mixed": [] })
        .as_object()
        .unwrap()
        .clone();
    let files = export(&settings, &Part::ALL, &plain());
    for file in &files {
        // 맨 위 줄은 에디터(yaml-language-server)가 몫 파일 옆의 스키마 파일을 찾는 줄이다.
        let name = file.part.file_name();
        let schema = name
            .rsplit('/')
            .next()
            .unwrap()
            .replace(".yaml", ".schema.json");
        assert!(
            file.text.starts_with(&format!(
                "# yaml-language-server: $schema={schema}\n\
                 # 스키마 파일(에디터 자동 완성·검사)은 `talkloft settings schema --output <내보낸 폴더>`로 만듭니다.\n\
                 # talkloft {name} — talkloft에서 내보낸 설정입니다. 수정한 뒤 가져오기로 적용하세요.\n",
            )),
            "{}",
            file.text
        );
        assert!(file.text.contains("docs/guides/design/config.md"));
    }
    let config = text_of(&files, Part::Config);
    let at = |needle: &str| {
        config
            .find(needle)
            .unwrap_or_else(|| panic!("`{needle}` 없음:\n{config}"))
    };
    let order = [
        "\nversion: 1\n",
        "\n# hotkeys:",
        "\n# audio:",
        "\n# vad:",
        "\nstt:\n",
        "\n# logging:",
        "\n# updates:",
        "\n# models:",
        "\nllm:\n",
        "\n# history:",
        "\n# context:",
        "\n# stats:",
    ];
    let positions: Vec<_> = order.iter().map(|n| at(n)).collect();
    assert!(positions.windows(2).all(|w| w[0] < w[1]), "{config}");
    assert!(at("      type: transcribe_cpp\n      model: qwen3") < at("      quant: q8_0"));
    let profiles = text_of(&files, Part::Profiles);
    assert!(
        profiles.contains(
            "\nprofiles:\n  - id: ai_coding\n    name: AI 코딩 도구\n    enabled: true\n"
        ),
        "{profiles}"
    );
    assert!(profiles.find("\ndefault: messenger").unwrap() < profiles.find("\nprofiles:").unwrap());
    let dictionary = text_of(&files, Part::Dictionary);
    assert!(
        dictionary.contains("  - match: 리액트\n    to: React\n"),
        "{dictionary}"
    );
    // `language:` 은 맨 위(`version` 바로 아래)다(D-76 「설정」).
    assert!(
        dictionary.contains("\nversion: 1\n\nlanguage:\n  primary: ko\n  mixed: []\n"),
        "{dictionary}"
    );
    let back = reimport(&files, &Settings::default());
    assert_eq!(back.dictionary, settings.dictionary);
}

/// 녹음 중에 쓰는 두 단축키의 바꾼 값과 「없음」이 내보내고 다시 읽어도 같다. 저장되지 않았으면 기본값 주석 줄이다.
#[test]
fn recording_keys_survive_export_and_import() {
    let mut settings = initial_settings(Platform::MacOs);
    let files = export(&settings, &[Part::Config], &plain());
    let text = text_of(&files, Part::Config);
    assert!(
        text.contains("\n#   preview_once:\n#     keys: tab\n"),
        "{text}"
    );
    assert!(
        text.contains("\n#   finish_recording:\n#     keys: enter\n"),
        "{text}"
    );

    settings.config.insert(
        "hotkeys".into(),
        json!({ "preview_once": "f6", "finish_recording": null }),
    );
    let files = export(&settings, &Part::ALL, &plain());
    let back = reimport(&files, &Settings::default());
    assert_eq!(back, settings);
    let hotkeys = back
        .to_config_set(Platform::MacOs)
        .unwrap()
        .value
        .config
        .hotkeys;
    assert_eq!(hotkeys.preview_once.unwrap().keys.as_deref(), Some("f6"));
    assert_eq!(hotkeys.finish_recording, None);
}

/// 패널 단축키와 음성 수정의 시간 제한도 바꾼 값과 「없음」이 내보내고 다시 읽어도 같다.
#[test]
fn panel_keys_and_edit_limits_survive_export_and_import() {
    let mut settings = initial_settings(Platform::MacOs);
    let text = text_of(&export(&settings, &[Part::Config], &plain()), Part::Config).to_owned();
    for line in [
        "\n#   panel_edit_all:\n#     keys: cmd+k\n",
        "\n  # edit_timeout_ms: 15000 ",
        "\n  # edit_budget_ms: 30000 ",
    ] {
        assert!(text.contains(line), "{line:?}\n{text}");
    }

    settings.config.insert(
        "hotkeys".into(),
        json!({ "panel_edit_all": "f6", "panel_respeak": null }),
    );
    let llm = settings.config["llm"].as_object_mut().unwrap();
    llm.insert("edit_timeout_ms".into(), json!(20_000));
    let files = export(&settings, &Part::ALL, &plain());
    let back = reimport(&files, &Settings::default());
    assert_eq!(back, settings);
    let config = back.to_config_set(Platform::MacOs).unwrap().value.config;
    let all = config.hotkeys.panel_edit_all.unwrap();
    assert_eq!(all.keys.as_deref(), Some("f6"));
    assert_eq!(config.hotkeys.panel_respeak, None);
    assert_eq!(config.llm.edit_timeout_ms, 20_000);
}

/// 옛 입력 방식 `preview_on_change` 는 내보낼 때 새 값으로 쓴다. 저장된 값은 그대로다.
#[test]
fn export_writes_the_new_mode() {
    let mut settings = initial_settings(Platform::MacOs);
    settings.profiles.items[1]
        .body
        .insert("output".into(), json!({ "mode": "preview_on_change" }));
    let files = export(&settings, &[Part::Profiles], &plain());
    let text = text_of(&files, Part::Profiles);
    let messenger = &text[text.find("id: messenger").unwrap()..];
    assert!(messenger.contains("mode: preview\n"), "{text}");
    assert!(!text.contains("preview_on_change"), "{text}");
    assert_eq!(
        settings.profiles.items[1].body["output"]["mode"],
        json!("preview_on_change")
    );
}

#[test]
fn rules_are_written_only_when_stored() {
    let files = export(&initial_settings(Platform::MacOs), &Part::ALL, &plain());
    assert!(files.iter().all(|f| f.part != Part::PromptRules));
    let only = export(
        &initial_settings(Platform::MacOs),
        &[Part::Dictionary],
        &plain(),
    );
    assert_eq!(only.len(), 1);

    // 마크다운 본문이라 스키마 줄도 머리 주석도 달지 않는다.
    let rules = export(&tricky(), &[Part::PromptRules], &plain());
    assert_eq!(
        text_of(&rules, Part::PromptRules),
        "  들여쓴 첫 줄\n끝 줄바꿈 없음"
    );
}

// --- 가린 내보내기 -----------------------------------------------------------------

fn leaky() -> Settings {
    let mut settings = initial_settings(Platform::MacOs);
    let providers = settings.config["llm"]["providers"].as_object_mut().unwrap();
    providers.insert(
        "proxy".into(),
        json!({ "type": "openai_compatible", "base_url": "https://user:CANARY-PASS@proxy.example.com/v1?key=CANARY-QUERY", "model": "m", "api_key": "env:PROXY_KEY" }),
    );
    providers.insert(
        "raw-key".into(),
        json!({ "type": "anthropic", "model": "m", "api_key": "sk-ant-CANARY-KEY" }),
    );
    settings.config.insert(
        "models".into(),
        json!({ "mirrors": ["https://m.example.com/?token=CANARY-MIRROR"] }),
    );
    settings
}

/// 진단 사본에 쓰는 가린 변형: 키 이름 규칙(`api_key`·`token` 등)의 평문 값과 URL의 userinfo·쿼리를 가린다.
#[test]
fn redacted_export_hides_plaintext_keys_and_url_secrets() {
    let options = ExportOptions {
        platform: Platform::MacOs,
        redact: true,
    };
    let files = export(&leaky(), &Part::ALL, &options);
    let config = text_of(&files, Part::Config);
    assert!(!config.contains("CANARY"), "{config}");
    assert!(
        config.contains("proxy.example.com/v1?<redacted>"),
        "{config}"
    );
    assert!(
        config.contains("api_key: env:PROXY_KEY"),
        "참조는 그대로: {config}"
    );
    assert!(config.contains("api_key: keychain:anthropic"), "{config}");

    let unmasked = export(&leaky(), &[Part::Config], &plain());
    assert!(text_of(&unmasked, Part::Config).contains("CANARY-QUERY"));
}

/// 진단 사본은 파일 경로(`model_path`)도 가린다 — 사용자 이름이 든다(redact.rs 머리의 경로 규칙). 보통 내보내기는
/// 사용자가 고친 뒤 다시 가져올 파일이라 그대로 쓴다.
#[test]
fn redacted_export_hides_model_paths() {
    let mut settings = initial_settings(Platform::MacOs);
    let path = std::env::temp_dir().join("CANARY-user/mine.gguf");
    settings
        .apply(&Change::SetSttModel(SttModel::File(
            path.to_string_lossy().into_owned(),
        )))
        .unwrap();
    let options = ExportOptions {
        platform: Platform::MacOs,
        redact: true,
    };
    let redacted = export(&settings, &[Part::Config], &options);
    let config = text_of(&redacted, Part::Config);
    assert!(!config.contains("CANARY-user"), "{config}");
    assert!(config.contains("model_path: <redacted>"), "{config}");
    let unmasked = export(&settings, &[Part::Config], &plain());
    let plain_config = text_of(&unmasked, Part::Config);
    assert!(plain_config.contains("CANARY-user"), "{plain_config}");
}

// --- 평가 스냅숏 -------------------------------------------------------------------

/// 평가 스냅숏은 기본값까지 채운 몫별 YAML이고, `config.yaml`의 URL userinfo·쿼리만 가린다.
#[test]
fn snapshot_writes_filled_values_and_masks_config_urls() {
    let mut settings = leaky();
    settings.config["llm"]["providers"]
        .as_object_mut()
        .unwrap()
        .remove("raw-key");
    settings.profiles.items[0].body.insert(
        "name".into(),
        json!("https://u:p@keep.example.com/?q=profile-text"),
    );
    let set = settings.to_config_set(Platform::MacOs).unwrap().value;
    let files = snapshot(&set);
    let config = text_of(&files, Part::Config);
    assert!(
        config.contains("\n  pause_ms: 400\n"),
        "기본값도 채운다: {config}"
    );
    assert!(!config.contains("# 기본값"), "{config}");
    assert!(!config.contains("CANARY"), "{config}");
    let profiles = text_of(&files, Part::Profiles);
    assert!(
        profiles.contains("q=profile-text"),
        "다른 몫은 원문 그대로: {profiles}"
    );
    assert!(files.iter().all(|f| f.part != Part::PromptRules));

    // 채운 값 YAML 을 다시 읽으면 같은 설정이다(URL 을 가리지 않은 몫과 키에 한해).
    let profiles_back = talkloft_config::parse_profiles("profiles.yaml".as_ref(), profiles)
        .unwrap()
        .value;
    assert_eq!(profiles_back, set.profiles);
    let dictionary = text_of(&files, Part::Dictionary);
    let dictionary_back = talkloft_config::parse_dictionary("dictionary.yaml".as_ref(), dictionary)
        .unwrap()
        .value;
    assert_eq!(dictionary_back, set.dictionary);
}
