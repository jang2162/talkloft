//! 설정 DB 값 시험: 값 → `ConfigSet`, 새 DB 처음 값, 한 키 정하기·지우기, 사전 항목 편집.
//! 규칙 원본은 docs/guides/design/config.md 「불러오기, 검증, 변경 반영」·「쓰기 경로」·「기본 설정」.

use serde_json::{Value, json};
use talkloft_config::defaults::default_text;
use talkloft_config::settings::{
    Change, DictionaryValue, EditError, Entry, Part, PartValue, Settings, SttModel,
    initial_settings,
};
use talkloft_config::{ConfigSet, FileKind, KeyPath, Platform, Severity, Sources};

fn doc(value: Value) -> serde_json::Map<String, Value> {
    match value {
        Value::Object(map) => map,
        other => panic!("not an object: {other}"),
    }
}

fn entry(key: &str, body: Value) -> Entry {
    Entry {
        key: key.to_owned(),
        body: doc(body),
    }
}

/// 기본 YAML 세 파일을 옛 파일 읽기 길(`Sources`)로 읽은 설정.
fn default_files_set(platform: Platform) -> ConfigSet {
    let sources = [FileKind::Config, FileKind::Profiles, FileKind::Dictionary]
        .into_iter()
        .fold(Sources::new("/defaults"), |sources, kind| {
            sources.with(kind, default_text(kind, platform).unwrap())
        });
    ConfigSet::from_sources(&sources, platform).unwrap().value
}

fn apply(settings: &Settings, change: Change) -> Settings {
    let mut next = settings.clone();
    next.apply(&change).unwrap();
    next
}

fn read(settings: &Settings) -> ConfigSet {
    settings.to_config_set(Platform::MacOs).unwrap().value
}

// --- 기본 설정 ------------------------------------------------------------------

/// 「기본 설정」: 새 DB에는 기본 YAML을 가져오기 길로 넣고 내장 기본값과 같은 값은 저장하지 않는다. 제공자 정의는
/// 정의째로(`device: auto`도), 체인·프로필·사전 예시는 저장한다.
#[test]
fn initial_values_store_only_what_has_no_built_in_default() {
    for platform in [Platform::MacOs, Platform::Windows] {
        let settings = initial_settings(platform);
        assert_eq!(
            Value::Object(settings.config.clone()),
            json!({
                "stt": { "providers": {
                    "local": { "type": "transcribe_cpp", "model": "qwen3-asr-1.7b", "quant": "q8_0", "device": "auto" },
                    "local-whisper": { "type": "transcribe_cpp", "model": "whisper-large-v3-turbo", "quant": "q8_0" },
                } },
                "llm": {
                    "chain": ["anthropic-fast", "local"],
                    "providers": {
                        "local": { "type": "openai_compatible", "base_url": "http://localhost:11434/v1", "model": "gemma4:e4b", "reasoning_effort": "none" },
                        "anthropic-fast": { "type": "anthropic", "model": "claude-haiku-5-5", "api_key": "keychain:anthropic", "timeout_ms": 2000, "effort": "low" },
                        "openai-fast": { "type": "openai_compatible", "base_url": "https://api.openai.com/v1", "model": "<빠른 소형 등급 모델>", "api_key": "keychain:openai" },
                    },
                },
            }),
            "{platform:?}"
        );
        assert_eq!(
            settings.profiles.document,
            doc(json!({ "default": "messenger" }))
        );
        let ids: Vec<_> = settings
            .profiles
            .items
            .iter()
            .map(|e| e.key.as_str())
            .collect();
        assert_eq!(ids, ["ai_coding", "messenger", "document"]);
        assert!(!settings.profiles.items[0].body.contains_key("id"));
        assert_eq!(
            settings.dictionary.vocabulary,
            ["React", "useEffect", "Kubernetes", "talkloft"]
        );
        let matches: Vec<_> = settings
            .dictionary
            .replacements
            .iter()
            .map(|e| e.key.as_str())
            .collect();
        assert_eq!(
            matches,
            ["리액트", "유즈 이펙트", "쿠버(네티스|네티즈)", "톡 로프트"]
        );
        assert_eq!(
            settings.dictionary.replacements[2].body,
            doc(json!({ "regex": true, "to": "Kubernetes" }))
        );
        assert_eq!(settings.prompt_rules, None);
    }
}

/// 처음 값을 읽으면 기본 YAML을 그대로 읽은 것과 같은 설정이다(그 OS의 기본 녹음 키 포함).
#[test]
fn initial_values_read_as_the_default_files() {
    for platform in [Platform::MacOs, Platform::Windows] {
        let loaded = initial_settings(platform).to_config_set(platform).unwrap();
        assert_eq!(loaded.warnings, [], "{platform:?}");
        assert_eq!(loaded.value, default_files_set(platform), "{platform:?}");
    }
}

/// 정하지 않은 키는 읽을 때 앱 기본값이 채운다. 그 OS의 녹음 키도 읽는 쪽의 플랫폼을 따른다.
#[test]
fn unset_keys_are_filled_from_the_platform_defaults() {
    let settings = initial_settings(Platform::MacOs);
    let windows = settings.to_config_set(Platform::Windows).unwrap().value;
    assert_eq!(
        windows.config.hotkeys.record.unwrap().keys.as_deref(),
        Some("ctrl+alt+space")
    );
    let mac = read(&settings);
    assert_eq!(mac.config.vad.pause_ms, 400);
    assert_eq!(mac.config.stt.language.as_deref(), Some("ko"));
}

/// 제공자·체인에는 내장 기본값이 없다. 지우면 비고, `stt.default`가 가리킬 제공자가 없어 검증 오류다.
#[test]
fn providers_have_no_built_in_default() {
    let settings = apply(
        &initial_settings(Platform::MacOs),
        Change::RemoveKey {
            path: KeyPath::parse("stt.providers"),
        },
    );
    let errors = settings.to_config_set(Platform::MacOs).unwrap_err();
    let error = errors.errors().next().unwrap();
    assert_eq!(error.path, KeyPath::parse("stt.default"));

    let chainless = apply(
        &initial_settings(Platform::MacOs),
        Change::RemoveKey {
            path: KeyPath::parse("llm.chain"),
        },
    );
    assert_eq!(read(&chainless).config.llm.chain, Vec::<String>::new());
}

// --- 값의 검증 오류 위치 ---------------------------------------------------------------

/// 「검증과 오류 위치」: 설정 DB의 값이면 몫과 키 경로다(줄·열 없음).
#[test]
fn errors_in_stored_values_name_the_part_and_key_path() {
    let mut settings = initial_settings(Platform::MacOs);
    settings
        .config
        .insert("vad".into(), json!({ "pause_ms": "abc" }));
    let errors = settings.to_config_set(Platform::MacOs).unwrap_err();
    let error = errors.errors().next().unwrap();
    assert_eq!(error.file.to_str(), Some("config"));
    assert_eq!(error.path, KeyPath::parse("vad.pause_ms"));
    assert_eq!(error.location, None);
    assert!(!error.message.contains("abc"), "{}", error.message);

    let mut settings = initial_settings(Platform::MacOs);
    settings.profiles.items[1]
        .body
        .insert("stt".into(), json!({ "provider": "nope" }));
    let errors = settings.to_config_set(Platform::MacOs).unwrap_err();
    let error = errors.errors().next().unwrap();
    assert_eq!(error.file.to_str(), Some("profiles"));
    assert_eq!(error.path, KeyPath::parse("profiles[1].stt.provider"));
}

#[test]
fn relative_model_path_in_stored_values_is_an_error() {
    let settings = apply(
        &initial_settings(Platform::MacOs),
        Change::SetSttModel(SttModel::File("models/mine.gguf".into())),
    );
    let errors = settings.to_config_set(Platform::MacOs).unwrap_err();
    let error = errors.errors().next().unwrap();
    assert_eq!(error.path, KeyPath::parse("stt.providers.local.model_path"));
    assert_eq!(error.severity, Severity::Error);
}

// --- 한 키 정하기·지우기 ---------------------------------------------------------------

/// 「기본 설정」: 키가 없으면 앱 기본값이고, `null`은 그 키의 뜻대로 저장된 사용자 값이다.
#[test]
fn null_is_a_user_value_and_removing_the_key_restores_the_default() {
    let base = initial_settings(Platform::MacOs);

    let auto_detect = apply(
        &base,
        Change::SetKey {
            path: KeyPath::parse("stt.language"),
            value: Value::Null,
        },
    );
    assert_eq!(
        auto_detect.config["stt"]["language"],
        Value::Null,
        "null 은 저장된다"
    );
    assert_eq!(read(&auto_detect).config.stt.language, None);

    let back = apply(
        &auto_detect,
        Change::RemoveKey {
            path: KeyPath::parse("stt.language"),
        },
    );
    assert!(
        !back.config["stt"]
            .as_object()
            .unwrap()
            .contains_key("language")
    );
    assert_eq!(read(&back).config.stt.language.as_deref(), Some("ko"));

    let no_cancel = apply(
        &base,
        Change::SetKey {
            path: KeyPath::parse("hotkeys.cancel"),
            value: Value::Null,
        },
    );
    assert_eq!(read(&no_cancel).config.hotkeys.cancel, None);
    let cancel_back = apply(
        &no_cancel,
        Change::RemoveKey {
            path: KeyPath::parse("hotkeys.cancel"),
        },
    );
    assert_eq!(read(&cancel_back), read(&base));
    assert_eq!(cancel_back, base, "빈 부모 맵은 남기지 않는다");
}

#[test]
fn set_key_creates_parents_and_keeps_siblings() {
    let settings = apply(
        &initial_settings(Platform::MacOs),
        Change::SetKey {
            path: KeyPath::parse("hotkeys.record.keys"),
            value: json!("f5"),
        },
    );
    assert_eq!(
        settings.config["hotkeys"],
        json!({ "record": { "keys": "f5" } })
    );
    let record = read(&settings).config.hotkeys.record.unwrap();
    assert_eq!(record.keys.as_deref(), Some("f5"));
    assert_eq!(record.mode, talkloft_config::HotkeyMode::Hybrid);
}

#[test]
fn set_key_rejects_paths_it_cannot_place() {
    let mut settings = initial_settings(Platform::MacOs);
    let root = settings.apply(&Change::SetKey {
        path: KeyPath::root(),
        value: json!(1),
    });
    assert!(matches!(root, Err(EditError::NotAKey { .. })), "{root:?}");
    let index = settings.apply(&Change::SetKey {
        path: KeyPath::parse("llm.chain[0]"),
        value: json!("local"),
    });
    assert!(matches!(index, Err(EditError::NotAKey { .. })), "{index:?}");
    let scalar_parent = settings.apply(&Change::SetKey {
        path: KeyPath::parse("llm.chain.x"),
        value: json!(1),
    });
    assert!(
        matches!(scalar_parent, Err(EditError::NotAMap { .. })),
        "{scalar_parent:?}"
    );
    assert_eq!(
        settings,
        initial_settings(Platform::MacOs),
        "실패하면 그대로"
    );
}

/// 「1단계 설정 화면」: STT 모델은 `stt.providers.<stt.default>`의 `model`·`model_path` 중 하나를 쓰고 다른 하나는 지운다.
#[test]
fn stt_model_choice_writes_one_of_model_and_model_path() {
    let base = initial_settings(Platform::MacOs);
    let file = std::env::temp_dir().join("mine.gguf");
    let file = file.to_string_lossy().into_owned();

    let custom = apply(&base, Change::SetSttModel(SttModel::File(file.clone())));
    let local = &custom.config["stt"]["providers"]["local"];
    assert_eq!(local["model_path"], json!(file));
    assert!(local.get("model").is_none());
    assert_eq!(local["quant"], json!("q8_0"), "다른 필드는 그대로");
    let provider = &read(&custom).config.stt.providers["local"];
    assert_eq!(provider.model, None);
    assert_eq!(provider.model_path.as_deref(), Some(file.as_str()));

    let catalog = apply(
        &custom,
        Change::SetSttModel(SttModel::Catalog("whisper-small".into())),
    );
    let local = &catalog.config["stt"]["providers"]["local"];
    assert_eq!(local["model"], json!("whisper-small"));
    assert!(local.get("model_path").is_none());

    // 기본 제공자를 바꿨으면 그 제공자에 쓴다.
    let whisper_default = apply(
        &base,
        Change::SetKey {
            path: KeyPath::parse("stt.default"),
            value: json!("local-whisper"),
        },
    );
    let whisper = apply(
        &whisper_default,
        Change::SetSttModel(SttModel::Catalog("whisper-small".into())),
    );
    assert_eq!(
        whisper.config["stt"]["providers"]["local-whisper"]["model"],
        json!("whisper-small")
    );
    assert_eq!(
        whisper.config["stt"]["providers"]["local"]["model"],
        json!("qwen3-asr-1.7b")
    );
}

// --- 사전 항목 --------------------------------------------------------------------

#[test]
fn dictionary_items_are_added_and_removed_by_natural_key() {
    let base = Settings {
        dictionary: DictionaryValue {
            vocabulary: vec!["React".into(), "Vue".into()],
            replacements: vec![
                entry("리액트", json!({ "to": "React" })),
                entry("뷰", json!({ "to": "Vue" })),
            ],
        },
        ..initial_settings(Platform::MacOs)
    };

    let added = apply(&base, Change::AddTerm("Svelte".into()));
    assert_eq!(added.dictionary.vocabulary, ["React", "Vue", "Svelte"]);
    let again = apply(&added, Change::AddTerm("React".into()));
    assert_eq!(again.dictionary.vocabulary, ["React", "Vue", "Svelte"]);
    let removed = apply(&again, Change::RemoveTerm("Vue".into()));
    assert_eq!(removed.dictionary.vocabulary, ["React", "Svelte"]);

    let replaced = apply(
        &base,
        Change::PutReplacement(entry("리액트", json!({ "to": "React.js" }))),
    );
    assert_eq!(replaced.dictionary.replacements[0].key, "리액트");
    assert_eq!(
        replaced.dictionary.replacements[0].body,
        doc(json!({ "to": "React.js" }))
    );
    let appended = apply(
        &replaced,
        Change::PutReplacement(entry("스벨트", json!({ "to": "Svelte" }))),
    );
    let keys: Vec<_> = appended
        .dictionary
        .replacements
        .iter()
        .map(|e| e.key.as_str())
        .collect();
    assert_eq!(keys, ["리액트", "뷰", "스벨트"]);
    let dropped = apply(&appended, Change::RemoveReplacement("뷰".into()));
    assert_eq!(dropped.dictionary.replacements.len(), 2);
}

// --- 몫 값 ----------------------------------------------------------------------

/// 변경 기록(`settings_change.before`)이 몫 값을 JSON으로 담는다.
#[test]
fn part_values_round_trip_through_json() {
    let mut settings = initial_settings(Platform::MacOs);
    settings.prompt_rules = Some("규칙\n".into());
    for part in Part::ALL {
        let value = settings.part(part);
        let json = serde_json::to_string(&value).unwrap();
        let back: PartValue = serde_json::from_str(&json).unwrap();
        assert_eq!(back, value, "{part:?}");
        let mut restored = Settings::default();
        restored.apply(&Change::ReplaceParts(vec![back])).unwrap();
        assert_eq!(restored.part(part), settings.part(part));
    }
}

#[test]
fn part_names_and_file_names() {
    let names: Vec<_> = Part::ALL.iter().map(|p| p.name()).collect();
    assert_eq!(
        names,
        [
            "config",
            "profiles",
            "dictionary",
            "prompt_rules",
            "prompt_styles",
            "prompt_examples"
        ]
    );
    let files: Vec<_> = Part::ALL.iter().map(|p| p.file_name()).collect();
    assert_eq!(
        files,
        [
            "config.yaml",
            "profiles.yaml",
            "dictionary.yaml",
            "prompts/rules.md",
            "prompts/styles.yaml",
            "prompts/examples.yaml"
        ]
    );
    for part in Part::ALL {
        assert_eq!(Part::from_file_name(part.file_name()), Some(part));
        let base = part.file_name().rsplit('/').next().unwrap();
        assert_eq!(Part::from_file_name(base), Some(part));
    }
    assert_eq!(Part::from_file_name("notes.yaml"), None);
}

// --- 단축키 바인딩 (`Change::SetHotkeyBinding`) ----------------------------------

/// 그 OS 처음 값에 `hotkeys.record` 만 둔(또는 지운) 설정.
fn record_doc(record: Option<Value>) -> Settings {
    let mut settings = initial_settings(Platform::MacOs);
    settings.config.remove("hotkeys");
    if let Some(record) = record {
        settings
            .config
            .insert("hotkeys".into(), json!({ "record": record }));
    }
    settings
}

fn set_binding(settings: &Settings, keys: Option<Value>, mode: Option<Value>) -> Value {
    let next = apply(
        settings,
        Change::SetHotkeyBinding {
            path: KeyPath::parse("hotkeys.record"),
            keys,
            mode,
        },
    );
    next.config["hotkeys"]["record"].clone()
}

/// 녹음 단축키는 맵(`{ keys, mode }`)이면 그 안의 것만 바꾸고, 줄임 꼴(문자열)·`null`(없음)·키 없음이면 맵으로 바꿔
/// 쓴다. 키를 바꿨다고 방식이 기본값으로 돌아가거나, 방식을 바꿨다고 「없음」·줄임 꼴의 키가 기본값으로 돌아가지 않는다.
#[test]
fn hotkey_binding_edits_keep_the_other_half_in_every_stored_shape() {
    let keys = || Some(json!("ctrl+shift+space"));
    let toggle = || Some(json!("toggle"));
    // 맵: 키만 바꾸면 방식은 그대로.
    let map = record_doc(Some(json!({ "keys": "right_option", "mode": "toggle" })));
    assert_eq!(
        set_binding(&map, keys(), None),
        json!({ "keys": "ctrl+shift+space", "mode": "toggle" })
    );
    assert_eq!(
        set_binding(&map, None, Some(json!("push_to_talk"))),
        json!({ "keys": "right_option", "mode": "push_to_talk" })
    );
    // 줄임 꼴(`record: f13`).
    let short = record_doc(Some(json!("f13")));
    assert_eq!(
        set_binding(&short, keys(), None),
        json!({ "keys": "ctrl+shift+space" })
    );
    assert_eq!(
        set_binding(&short, None, toggle()),
        json!({ "keys": "f13", "mode": "toggle" })
    );
    // 없음(`null`).
    let none = record_doc(Some(Value::Null));
    assert_eq!(
        set_binding(&none, keys(), None),
        json!({ "keys": "ctrl+shift+space" })
    );
    assert_eq!(
        set_binding(&none, None, toggle()),
        json!({ "keys": null, "mode": "toggle" })
    );
    // 저장된 값이 없음(앱 기본값).
    let absent = record_doc(None);
    assert_eq!(
        set_binding(&absent, keys(), None),
        json!({ "keys": "ctrl+shift+space" })
    );
    assert_eq!(
        set_binding(&absent, None, toggle()),
        json!({ "mode": "toggle" })
    );

    // 읽으면 뜻이 그대로다: 줄임 꼴에 방식을 얹어도 키는 `f13`.
    let read_back = |settings: &Settings, mode| {
        let mut next = settings.clone();
        next.apply(&Change::SetHotkeyBinding {
            path: KeyPath::parse("hotkeys.record"),
            keys: None,
            mode: Some(json!(mode)),
        })
        .unwrap();
        read(&next).config.hotkeys.record.clone().unwrap()
    };
    let short = read_back(&short, "toggle");
    assert_eq!(short.keys.as_deref(), Some("f13"));
    assert_eq!(short.mode, talkloft_config::HotkeyMode::Toggle);
    assert_eq!(read_back(&none, "toggle").keys, None);
}

#[test]
fn hotkey_binding_edit_needs_a_key_path() {
    let mut settings = Settings::default();
    let error = settings
        .apply(&Change::SetHotkeyBinding {
            path: KeyPath::parse("profiles[0]"),
            keys: Some(json!("f13")),
            mode: None,
        })
        .unwrap_err();
    assert!(matches!(error, EditError::NotAKey { .. }), "{error:?}");
}

/// 부모(`hotkeys`)가 없으면 저장된 바인딩도 없는 것이다. 루트의 같은 이름 키(`record`)를 바인딩으로 읽지 않는다.
#[test]
fn hotkey_binding_edit_does_not_read_a_same_named_root_key_when_the_parent_is_missing() {
    let mut settings = record_doc(None);
    settings.config.insert("record".into(), json!("leak"));
    let next = apply(
        &settings,
        Change::SetHotkeyBinding {
            path: KeyPath::parse("hotkeys.record"),
            keys: None,
            mode: Some(json!("toggle")),
        },
    );
    assert_eq!(
        next.config["hotkeys"]["record"],
        json!({ "mode": "toggle" })
    );
    assert_eq!(next.config["record"], json!("leak"));

    // 부모가 맵이 아니어도(`hotkeys: f13`) 바인딩은 없는 것이다 — 쓰기는 맵이 아닌 부모 아래라 거절된다.
    let mut odd = record_doc(None);
    odd.config.insert("hotkeys".into(), json!("f13"));
    odd.config.insert("record".into(), json!("leak"));
    let error = odd
        .clone()
        .apply(&Change::SetHotkeyBinding {
            path: KeyPath::parse("hotkeys.record"),
            keys: None,
            mode: Some(json!("toggle")),
        })
        .unwrap_err();
    assert!(matches!(error, EditError::NotAMap { .. }), "{error:?}");
}
