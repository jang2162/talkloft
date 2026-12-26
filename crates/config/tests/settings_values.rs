//! 설정 DB 값 시험: 값 → `ConfigSet`, 새 DB 처음 값, 한 키 정하기·지우기, 사전 항목 편집.
//! 규칙 원본은 docs/guides/design/config.md 「불러오기, 검증, 변경 반영」·「쓰기 경로」·「기본 설정」.

use serde_json::{Value, json};
use talkloft_config::defaults::default_text;
use talkloft_config::profiles::OutputMode;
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
        // 새 설정 DB 의 처음 사전은 비고, 언어 선택 행도 없다(내장 기본값 `ko` + `[en]`). 용어·치환은 팩이 채운다(D-76).
        assert_eq!(
            settings.dictionary,
            DictionaryValue::default(),
            "{platform:?}"
        );
        assert_eq!(settings.prompt_rules, None);
    }
}

/// Android 의 처음 값(D-72 「Android 기본 설정」): 방식 `remote_only`·단축키 없음은 Android 내장 기본값과 같아
/// 저장하지 않고, 이 기기 모델 제공자도 없어 기기 설정에는 LLM 칸만 남는다. 프로필·사전은 데스크톱과 같다.
#[test]
fn android_initial_values_store_only_the_llm_part_of_the_device_settings() {
    let android = initial_settings(Platform::Android);
    let desktop = initial_settings(Platform::MacOs);
    let mut desktop_llm_only = desktop.config.clone();
    desktop_llm_only.retain(|key, _| key == "llm");
    assert_eq!(android.config, desktop_llm_only);
    assert_eq!(android.profiles, desktop.profiles);
    assert_eq!(android.dictionary, desktop.dictionary);

    // 저장하지 않은 방식은 Android 로 읽으면 원격뿐이다. 같은 값을 데스크톱으로 읽으면 이 기기 모델 칸이 없어 걸린다.
    let read = android.to_config_set(Platform::Android).unwrap().value;
    assert_eq!(read.config.stt.mode.as_str(), "remote_only");
    assert!(android.to_config_set(Platform::MacOs).is_err());
}

/// 처음 값을 읽으면 기본 YAML을 그대로 읽은 것과 같은 설정이다(그 OS의 기본 녹음 키 포함).
#[test]
fn initial_values_read_as_the_default_files() {
    for platform in [Platform::MacOs, Platform::Windows, Platform::Android] {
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
    // `stt.language` 는 처음 값에 없다(생략 = 받아쓰기 언어 팩을 따름, D-76). 한국어 팩이라 요청 언어는 `ko` 다.
    assert_eq!(mac.config.stt.language, None);
    let layer = mac.resolve_language(None).layer;
    assert_eq!(mac.stt_language(None, &layer).as_deref(), Some("ko"));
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
    assert_eq!(read(&auto_detect).config.stt.language, Some(None));
    let auto = read(&auto_detect);
    assert_eq!(
        auto.stt_language(None, &auto.resolve_language(None).layer),
        None
    );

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
    let back = read(&back);
    assert_eq!(back.config.stt.language, None);
    assert_eq!(
        back.stt_language(None, &back.resolve_language(None).layer)
            .as_deref(),
        Some("ko")
    );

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
            language: Default::default(),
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

#[test]
fn editing_a_replacement_keeps_its_place_even_when_the_match_changes() {
    let base = Settings {
        dictionary: DictionaryValue {
            language: Default::default(),
            vocabulary: Vec::new(),
            replacements: vec![
                entry("리액트", json!({ "to": "React" })),
                entry("뷰", json!({ "to": "Vue" })),
                entry("스벨트", json!({ "to": "Svelte" })),
            ],
        },
        ..initial_settings(Platform::MacOs)
    };
    let keys = |s: &Settings| -> Vec<String> {
        s.dictionary
            .replacements
            .iter()
            .map(|e| e.key.clone())
            .collect()
    };

    let renamed = apply(
        &base,
        Change::EditReplacement {
            from: "뷰".into(),
            entry: entry("뷰제이에스", json!({ "to": "Vue.js", "regex": true })),
        },
    );
    assert_eq!(keys(&renamed), ["리액트", "뷰제이에스", "스벨트"]);
    assert_eq!(
        renamed.dictionary.replacements[1].body,
        doc(json!({ "to": "Vue.js", "regex": true })),
        "본문은 통째로 바뀐다(꺼 둔 방식은 적지 않은 채로 온다)"
    );
    let same_key = apply(
        &renamed,
        Change::EditReplacement {
            from: "리액트".into(),
            entry: entry("리액트", json!({ "to": "React.js" })),
        },
    );
    assert_eq!(keys(&same_key), ["리액트", "뷰제이에스", "스벨트"]);
    assert_eq!(
        same_key.dictionary.replacements[0].body,
        doc(json!({ "to": "React.js" }))
    );

    // 고치던 규칙이 그 사이 지워졌으면 다시 더하지 않는다. 다른 규칙의 `match` 로 바꾸면 둘을 합치지 않는다.
    let mut gone = base.clone();
    assert_eq!(
        gone.apply(&Change::EditReplacement {
            from: "없는 규칙".into(),
            entry: entry("새 규칙", json!({ "to": "x" })),
        }),
        Err(EditError::NoReplacement)
    );
    assert_eq!(
        gone.apply(&Change::EditReplacement {
            from: "뷰".into(),
            entry: entry("스벨트", json!({ "to": "x" })),
        }),
        Err(EditError::ReplacementExists)
    );
    assert_eq!(gone, base, "실패하면 값은 그대로다");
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

// --- 프로필 편집 (설정 화면 「프로필」, D-49) ------------------------------------------

fn profile<'a>(settings: &'a Settings, id: &str) -> &'a serde_json::Map<String, Value> {
    &settings
        .profiles
        .items
        .iter()
        .find(|e| e.key == id)
        .unwrap_or_else(|| panic!("no profile {id}"))
        .body
}

fn ids(settings: &Settings) -> Vec<&str> {
    settings
        .profiles
        .items
        .iter()
        .map(|e| e.key.as_str())
        .collect()
}

/// 칸 하나는 그 프로필 본문의 키 하나만 바꾼다. 지우면 비게 된 부모 맵도 지운다. 다른 프로필은 그대로다.
#[test]
fn profile_keys_are_set_and_removed_inside_one_profile() {
    let settings = initial_settings(Platform::MacOs);
    let next = apply(
        &settings,
        Change::SetProfileKey {
            id: "messenger".into(),
            path: KeyPath::parse("output.press_enter"),
            value: json!(true),
        },
    );
    assert_eq!(
        profile(&next, "messenger")["output"],
        json!({ "press_enter": true })
    );
    assert_eq!(
        profile(&next, "messenger")["llm"],
        json!({ "style": "casual" })
    );
    assert!(profile(&next, "document") == profile(&settings, "document"));
    assert!(
        read(&next)
            .profiles
            .get("messenger")
            .unwrap()
            .output
            .press_enter
    );

    let removed = apply(
        &next,
        Change::RemoveProfileKey {
            id: "messenger".into(),
            path: KeyPath::parse("output.press_enter"),
        },
    );
    assert!(!profile(&removed, "messenger").contains_key("output"));
    assert!(removed == settings);

    // 없는 프로필은 바꾸지 않고 오류다. 값은 그대로다.
    let mut copy = settings.clone();
    let error = copy
        .apply(&Change::SetProfileKey {
            id: "nope".into(),
            path: KeyPath::parse("enabled"),
            value: json!(false),
        })
        .unwrap_err();
    assert_eq!(error, EditError::NoProfile);
    assert!(!error.to_string().contains("nope"), "{error}");
    assert!(copy == settings);
}

/// 메신저·문서 프로필에 옛 입력 방식 `preview_on_change` 가 저장된 설정.
fn with_the_old_output_mode() -> Settings {
    let mut settings = initial_settings(Platform::MacOs);
    for entry in &mut settings.profiles.items {
        if entry.key != "ai_coding" {
            entry
                .body
                .insert("output".into(), json!({ "mode": "preview_on_change" }));
        }
    }
    settings
}

/// 옛 값은 읽을 때만 새 값으로 본다. 저장된 값은 앱이 먼저 고쳐 쓰지 않는다(D-27).
#[test]
fn reading_the_old_mode_does_not_rewrite_the_row() {
    let settings = with_the_old_output_mode();
    let read = read(&settings);
    for id in ["messenger", "document"] {
        assert_eq!(
            read.profiles.get(id).unwrap().output.mode,
            OutputMode::Preview
        );
        assert_eq!(
            profile(&settings, id)["output"]["mode"],
            json!("preview_on_change")
        );
    }
}

/// 사용자가 프로필 본문을 고치는 쓰기는 어느 칸이든 그 프로필의 옛 입력 방식을 새 값으로 쓴다. 다른 프로필은 그대로다.
#[test]
fn saving_a_profile_key_rewrites_the_old_mode() {
    let settings = with_the_old_output_mode();
    let id = || "messenger".to_owned();
    let changes = [
        Change::SetProfileKey {
            id: id(),
            path: KeyPath::parse("name"),
            value: json!("채팅"),
        },
        Change::RemoveProfileKey {
            id: id(),
            path: KeyPath::parse("llm.style"),
        },
        Change::SetProfileHotkey {
            id: id(),
            keys: Some(json!("f13")),
            mode: None,
        },
        Change::SetProfileSttModel {
            id: id(),
            model: "whisper-large-v3-turbo".into(),
            quant: None,
        },
        Change::AddProfileListItem {
            id: id(),
            path: KeyPath::parse("match.macos_bundle"),
            value: "com.example.chat".into(),
        },
        Change::RemoveProfileListItem {
            id: id(),
            path: KeyPath::parse("match.macos_bundle"),
            value: "com.hnc.Discord".into(),
        },
    ];
    for change in changes {
        let next = apply(&settings, change.clone());
        assert_eq!(
            profile(&next, "messenger")["output"],
            json!({ "mode": "preview" }),
            "{change:?}"
        );
        assert!(
            profile(&next, "document") == profile(&settings, "document"),
            "{change:?}"
        );
    }

    // 복제한 새 프로필도 사용자가 저장하는 것이다. 원본은 그대로다.
    let next = apply(
        &settings,
        Change::AddProfile(Entry {
            key: "copy".into(),
            body: profile(&settings, "messenger").clone(),
        }),
    );
    assert_eq!(profile(&next, "copy")["output"]["mode"], json!("preview"));
    assert!(profile(&next, "messenger") == profile(&settings, "messenger"));

    // 본문을 건드리지 않는 순서 바꾸기는 옛 값을 그대로 둔다.
    let moved = apply(
        &settings,
        Change::MoveProfile {
            id: "messenger".into(),
            up: true,
        },
    );
    assert!(profile(&moved, "messenger") == profile(&settings, "messenger"));
}

/// 프로필 전용 단축키도 녹음 단축키와 같은 규칙: 저장된 꼴이 맵이면 그 안의 것만, 아니면 맵으로 바꿔 쓴다.
#[test]
fn profile_hotkey_keeps_the_other_half() {
    let settings = initial_settings(Platform::MacOs);
    let next = apply(
        &settings,
        Change::SetProfileHotkey {
            id: "ai_coding".into(),
            keys: Some(json!("ctrl+alt+k")),
            mode: None,
        },
    );
    assert_eq!(
        profile(&next, "ai_coding")["hotkey"],
        json!({ "keys": "ctrl+alt+k", "mode": "hybrid" })
    );
    let next = apply(
        &settings,
        Change::SetProfileHotkey {
            id: "messenger".into(),
            keys: None,
            mode: Some(json!("toggle")),
        },
    );
    assert_eq!(
        profile(&next, "messenger")["hotkey"],
        json!({ "mode": "toggle" })
    );
    let next = apply(
        &next,
        Change::SetProfileHotkey {
            id: "messenger".into(),
            keys: Some(json!("f13")),
            mode: None,
        },
    );
    assert_eq!(
        profile(&next, "messenger")["hotkey"],
        json!({ "keys": "f13", "mode": "toggle" })
    );
}

/// 새로 만들기는 끝에 더하고 같은 `id` 는 덮어쓰지 않는다. 지우기는 `default` 가 그 프로필이면 함께 지운다.
#[test]
fn profiles_are_added_removed_and_moved_by_id() {
    let settings = initial_settings(Platform::MacOs);
    let added = apply(
        &settings,
        Change::AddProfile(entry("slack", json!({ "name": "슬랙" }))),
    );
    assert_eq!(ids(&added), ["ai_coding", "messenger", "document", "slack"]);

    let mut copy = added.clone();
    assert_eq!(
        copy.apply(&Change::AddProfile(entry("slack", json!({})))),
        Err(EditError::ProfileExists)
    );
    assert!(copy == added);

    // 기본 프로필(messenger)을 지우면 `default` 도 같이 지운다.
    assert_eq!(added.profiles.document["default"], json!("messenger"));
    let removed = apply(&added, Change::RemoveProfile("messenger".into()));
    assert_eq!(ids(&removed), ["ai_coding", "document", "slack"]);
    assert!(!removed.profiles.document.contains_key("default"));
    // 기본이 아닌 프로필을 지우면 `default` 는 그대로다.
    let removed = apply(&added, Change::RemoveProfile("document".into()));
    assert_eq!(removed.profiles.document["default"], json!("messenger"));

    let up = apply(
        &added,
        Change::MoveProfile {
            id: "document".into(),
            up: true,
        },
    );
    assert_eq!(ids(&up), ["ai_coding", "document", "messenger", "slack"]);
    let down = apply(
        &added,
        Change::MoveProfile {
            id: "ai_coding".into(),
            up: false,
        },
    );
    assert_eq!(ids(&down), ["messenger", "ai_coding", "document", "slack"]);
    // 끝에서는 그대로다.
    for (id, up) in [("ai_coding", true), ("slack", false)] {
        let same = apply(&added, Change::MoveProfile { id: id.into(), up });
        assert!(same == added, "{id} {up}");
    }

    let defaulted = apply(&added, Change::SetDefaultProfile(Some("slack".into())));
    assert_eq!(defaulted.profiles.document["default"], json!("slack"));
    let cleared = apply(&defaulted, Change::SetDefaultProfile(None));
    assert!(!cleared.profiles.document.contains_key("default"));
}

fn stt_providers(settings: &Settings) -> &serde_json::Map<String, Value> {
    settings.config["stt"]["providers"].as_object().unwrap()
}

/// 화면처럼 `profile_model_quant` 로 양자화를 정해 고른다.
fn pick_model(settings: &Settings, id: &str, model: &str) -> Settings {
    pick_model_with(settings, id, model, settings.profile_model_quant())
}

fn pick_model_with(settings: &Settings, id: &str, model: &str, quant: Option<String>) -> Settings {
    apply(
        settings,
        Change::SetProfileSttModel {
            id: id.into(),
            model: model.into(),
            quant,
        },
    )
}

/// 새 제공자에 쓸 양자화: `stt.default` 가 카탈로그 모델이면 그 `quant`, 파일(`model_path`)이면 남은 `quant` 가
/// 있어도 `None`(카탈로그 기본). 만드는 제공자는 실은 양자화를 쓴다 — 화면이 검사한 값과 갈리지 않는다.
#[test]
fn the_quant_for_a_new_profile_provider_ignores_a_file_providers_quant() {
    let settings = initial_settings(Platform::MacOs);
    assert_eq!(settings.profile_model_quant().as_deref(), Some("q8_0"));

    let mut file = settings.clone();
    let local = file.config["stt"]["providers"]["local"]
        .as_object_mut()
        .unwrap();
    local.remove("model");
    local.insert("model_path".into(), json!("/m/mine.gguf"));
    local.insert("quant".into(), json!("BF16"));
    assert_eq!(file.profile_model_quant(), None);
    let created = pick_model(&file, "messenger", "whisper-small");
    assert_eq!(
        stt_providers(&created)["local-whisper-small"],
        json!({ "type": "transcribe_cpp", "model": "whisper-small", "device": "auto" })
    );

    let mut bare = settings.clone();
    bare.config["stt"]["providers"]["local"]
        .as_object_mut()
        .unwrap()
        .remove("quant");
    assert_eq!(bare.profile_model_quant(), None);

    // `model_path: null` 은 파싱된 설정에서 없음이라 카탈로그 제공자다. 그 `quant` 를 그대로 쓴다.
    let mut null_path = settings.clone();
    null_path.config["stt"]["providers"]["local"]
        .as_object_mut()
        .unwrap()
        .insert("model_path".into(), Value::Null);
    assert_eq!(null_path.profile_model_quant().as_deref(), Some("q8_0"));
}

/// 양자화는 `Option` 끼리 비교한다: 한쪽만 적었으면 같은 제공자로 치지 않는다(카탈로그 기본으로 풀지 않는다).
#[test]
fn a_provider_is_reused_only_when_both_quants_are_absent_or_equal() {
    let settings = initial_settings(Platform::MacOs);
    // local-whisper 는 q8_0 이다. 양자화 없이 고르면 다시 쓰지 않는다.
    let unset = pick_model_with(&settings, "messenger", "whisper-large-v3-turbo", None);
    assert_eq!(
        profile(&unset, "messenger")["stt"]["provider"],
        json!("local-whisper-large-v3-turbo")
    );
    assert!(
        stt_providers(&unset)["local-whisper-large-v3-turbo"]
            .get("quant")
            .is_none()
    );
    // 양자화를 적지 않은 제공자는 양자화를 적어 고를 때 다시 쓰지 않고, 적지 않고 고를 때 다시 쓴다.
    let mut bare = settings.clone();
    bare.config["stt"]["providers"]["mine"] =
        json!({ "type": "transcribe_cpp", "model": "whisper-small" });
    let quanted = pick_model_with(&bare, "messenger", "whisper-small", Some("Q8_0".into()));
    assert_eq!(
        profile(&quanted, "messenger")["stt"]["provider"],
        json!("local-whisper-small")
    );
    let reused = pick_model_with(&bare, "messenger", "whisper-small", None);
    assert_eq!(
        profile(&reused, "messenger")["stt"]["provider"],
        json!("mine")
    );
}

/// `model_path: null` 은 파싱된 설정에서 없음이라 카탈로그 제공자다. 같은 모델·양자화면 다시 쓴다(새 제공자를
/// 만들지 않는다).
#[test]
fn a_provider_with_a_null_model_path_is_reused() {
    let mut settings = initial_settings(Platform::MacOs);
    settings.config["stt"]["providers"]["mine"] = json!({
        "type": "transcribe_cpp", "model": "whisper-small", "model_path": null
    });
    let picked = pick_model_with(&settings, "messenger", "whisper-small", None);
    assert_eq!(
        profile(&picked, "messenger")["stt"]["provider"],
        json!("mine")
    );
    assert!(!stt_providers(&picked).contains_key("local-whisper-small"));
}

/// 더하기의 「이미 있음」: 번들 ID 는 대소문자를 가리지 않고(설정 화면의 거부와 같다), 창 제목 정규식은 같은 문자열만
/// 같은 값이다(대소문자가 정규식의 뜻을 바꾼다).
#[test]
fn bundle_ids_are_the_same_ignoring_case_and_window_titles_are_not() {
    let settings = initial_settings(Platform::MacOs);
    let add = |s: &Settings, dotted: &str, value: &str| {
        apply(
            s,
            Change::AddProfileListItem {
                id: "document".into(),
                path: KeyPath::parse(dotted),
                value: value.into(),
            },
        )
    };
    // document 에는 `com.apple.mail` 이 있다.
    assert!(
        add(&settings, "match.macos_bundle", "COM.Apple.Mail") == settings,
        "대소문자만 다른 번들 ID 는 이미 있는 것"
    );
    let titled = add(&settings, "match.window_title", "draft");
    let both = add(&titled, "match.window_title", "DRAFT");
    assert_eq!(
        profile(&both, "document")["match"]["window_title"],
        json!(["draft", "DRAFT"])
    );
    assert!(add(&both, "match.window_title", "draft") == both);
}

/// 프로필 목록 키에 값 하나를 더하고 뺀다: 이미 있으면·없으면 그대로, 다른 항목은 지키고, 비면 키와 빈 `match` 를
/// 지운다. 목록이 아닌 값에는 얹지 않는다.
#[test]
fn profile_list_items_are_added_and_removed_by_value() {
    let settings = initial_settings(Platform::MacOs);
    let path = || KeyPath::parse("match.macos_bundle");
    let add = |s: &Settings, value: &str| {
        apply(
            s,
            Change::AddProfileListItem {
                id: "document".into(),
                path: path(),
                value: value.into(),
            },
        )
    };
    let remove = |s: &Settings, value: &str| {
        apply(
            s,
            Change::RemoveProfileListItem {
                id: "document".into(),
                path: path(),
                value: value.into(),
            },
        )
    };
    let added = add(&settings, "com.microsoft.Word");
    assert_eq!(
        profile(&added, "document")["match"]["macos_bundle"],
        json!(["com.apple.mail", "com.microsoft.Word"])
    );
    assert!(
        add(&added, "com.microsoft.Word") == added,
        "이미 있으면 그대로"
    );
    assert!(remove(&added, "com.nope") == added, "없으면 그대로");
    let one = remove(&added, "com.apple.mail");
    assert_eq!(
        profile(&one, "document")["match"]["macos_bundle"],
        json!(["com.microsoft.Word"])
    );

    // 비게 되면 키를 지운다. 다른 키가 남은 `match` 는 남는다.
    let empty = remove(&one, "com.microsoft.Word");
    let m = &profile(&empty, "document")["match"];
    assert!(m.get("macos_bundle").is_none(), "{m}");
    assert_eq!(m["windows_exe"], json!(["OUTLOOK.EXE"]));
    // `match` 가 그 목록 하나뿐이면 `match` 도 지운다. 없는 목록에 더하면 만든다.
    let mut only = settings.clone();
    only.profiles
        .items
        .iter_mut()
        .find(|e| e.key == "document")
        .unwrap()
        .body
        .insert("match".into(), json!({ "macos_bundle": ["a.b"] }));
    let gone = remove(&only, "a.b");
    assert!(!profile(&gone, "document").contains_key("match"));
    let back = add(&gone, "a.b");
    assert_eq!(
        profile(&back, "document")["match"],
        json!({ "macos_bundle": ["a.b"] })
    );

    let mut copy = settings.clone();
    assert_eq!(
        copy.apply(&Change::AddProfileListItem {
            id: "document".into(),
            path: KeyPath::parse("match"),
            value: "x".into(),
        }),
        Err(EditError::NotAList {
            path: KeyPath::parse("match")
        })
    );
    assert_eq!(
        copy.apply(&Change::RemoveProfileListItem {
            id: "nope".into(),
            path: path(),
            value: "x".into(),
        }),
        Err(EditError::NoProfile)
    );
    assert!(copy == settings);
}

/// D-49: 같은 모델·양자화의 로컬 제공자가 있으면 그것을 쓰고(대소문자 무시), 없으면 `local-<ID 소문자>` 를 `stt.default`
/// 의 `quant`·`device` 로 만들어 같은 쓰기에서 가리킨다. 겹치면 `-2`. 쓰지 않게 된 제공자는 지우지 않는다.
#[test]
fn profile_stt_model_reuses_or_creates_a_local_provider() {
    let settings = initial_settings(Platform::MacOs);
    // 기본 YAML 의 local-whisper(whisper-large-v3-turbo, q8_0)를 다시 쓴다.
    let reused = pick_model(&settings, "messenger", "Whisper-Large-V3-Turbo");
    assert_eq!(
        profile(&reused, "messenger")["stt"],
        json!({ "provider": "local-whisper" })
    );
    assert!(stt_providers(&reused) == stt_providers(&settings));
    // stt.default 와 같은 모델은 stt.default 제공자다.
    let same = pick_model(&settings, "messenger", "qwen3-asr-1.7b");
    assert_eq!(
        profile(&same, "messenger")["stt"]["provider"],
        json!("local")
    );

    // 없으면 만든다: stt.default(local)의 quant·device 를 옮긴다(timeout_ms 등 다른 필드는 옮기지 않는다).
    let mut base = settings.clone();
    base.config["stt"]["providers"]["local"]["timeout_ms"] = json!(30000);
    let created = pick_model(&base, "messenger", "Whisper-Small");
    assert_eq!(
        stt_providers(&created)["local-whisper-small"],
        json!({ "type": "transcribe_cpp", "model": "Whisper-Small", "quant": "q8_0", "device": "auto" })
    );
    assert_eq!(
        profile(&created, "messenger")["stt"]["provider"],
        json!("local-whisper-small")
    );
    let read_back = read(&created);
    assert_eq!(
        read_back
            .profiles
            .get("messenger")
            .unwrap()
            .stt
            .provider
            .as_deref(),
        Some("local-whisper-small")
    );

    // 다른 프로필이 같은 모델을 고르면 만든 것을 다시 쓴다(제공자가 늘지 않는다).
    let again = pick_model(&created, "document", "whisper-small");
    assert_eq!(stt_providers(&again).len(), stt_providers(&created).len());
    assert_eq!(
        profile(&again, "document")["stt"]["provider"],
        json!("local-whisper-small")
    );

    // 이름이 이미 있지만 다른 것(양자화가 다름)이면 -2 를 붙인다.
    let mut taken = settings.clone();
    taken.config["stt"]["providers"]["local-whisper-small"] =
        json!({ "type": "transcribe_cpp", "model": "whisper-small", "quant": "f16" });
    let numbered = pick_model(&taken, "messenger", "whisper-small");
    assert!(stt_providers(&numbered).contains_key("local-whisper-small-2"));
    assert_eq!(
        stt_providers(&numbered)["local-whisper-small"]["quant"],
        json!("f16")
    );
    // 파일(model_path)로 쓰는 제공자는 같은 모델로 치지 않는다.
    let mut file = settings.clone();
    file.config["stt"]["providers"]["mine"] =
        json!({ "type": "transcribe_cpp", "model_path": "/m/whisper-small.gguf" });
    let created = pick_model(&file, "messenger", "whisper-small");
    assert_eq!(
        profile(&created, "messenger")["stt"]["provider"],
        json!("local-whisper-small")
    );

    // 다른 모델로 바꾸거나 「기본 모델 따름」(키 지우기)으로 돌아가도 만든 제공자는 남는다.
    let back = apply(
        &again,
        Change::RemoveProfileKey {
            id: "messenger".into(),
            path: KeyPath::parse("stt.provider"),
        },
    );
    assert!(stt_providers(&back).contains_key("local-whisper-small"));
    assert!(!profile(&back, "messenger").contains_key("stt"));

    // 없는 프로필이면 기기 설정도 바꾸지 않는다.
    let mut copy = settings.clone();
    assert_eq!(
        copy.apply(&Change::SetProfileSttModel {
            id: "nope".into(),
            model: "whisper-small".into(),
            quant: None,
        }),
        Err(EditError::NoProfile)
    );
    assert!(copy == settings);
}

/// 여럿을 한 번에: 모두 얹히거나, 하나라도 실패하면 아무것도 얹히지 않는다.
#[test]
fn a_batch_applies_all_or_nothing() {
    let settings = initial_settings(Platform::MacOs);
    let both = apply(
        &settings,
        Change::Batch(vec![
            Change::RemoveProfileKey {
                id: "ai_coding".into(),
                path: KeyPath::parse("llm.chain"),
            },
            Change::RemoveProfileKey {
                id: "ai_coding".into(),
                path: KeyPath::parse("llm.enabled"),
            },
        ]),
    );
    let llm = &profile(&both, "ai_coding")["llm"];
    assert!(
        llm.get("chain").is_none() && llm.get("enabled").is_none(),
        "{llm}"
    );

    let mut copy = settings.clone();
    let error = copy
        .apply(&Change::Batch(vec![
            Change::RemoveProfileKey {
                id: "ai_coding".into(),
                path: KeyPath::parse("llm.chain"),
            },
            Change::RemoveProfileKey {
                id: "nope".into(),
                path: KeyPath::parse("llm.enabled"),
            },
        ]))
        .unwrap_err();
    assert_eq!(error, EditError::NoProfile);
    assert!(copy == settings);
}

// --- 화면 언어 (D-70) -------------------------------------------------------------

/// `ui.language` 는 `system`·`ko`·`en` 이고 내장 기본값은 `system` 이다. 새 DB 에는 저장하지 않는다(`system` 은 저장된
/// 값이 없는 상태). 그 밖의 값은 키 경로가 붙은 오류다.
#[test]
fn ui_language_reads_three_values_and_rejects_others() {
    use talkloft_config::config_file::UiLanguage;
    let initial = initial_settings(Platform::MacOs);
    assert!(!initial.config.contains_key("ui"));
    assert_eq!(read(&initial).config.ui.language, UiLanguage::System);

    for (value, expected) in [
        ("system", UiLanguage::System),
        ("ko", UiLanguage::Ko),
        ("en", UiLanguage::En),
    ] {
        let mut settings = initial.clone();
        settings
            .config
            .insert("ui".into(), json!({ "language": value }));
        assert_eq!(read(&settings).config.ui.language, expected, "{value}");
    }

    let mut wrong = initial.clone();
    wrong
        .config
        .insert("ui".into(), json!({ "language": "fr" }));
    let errors = wrong.to_config_set(Platform::MacOs).unwrap_err();
    assert!(
        errors
            .0
            .iter()
            .any(|d| d.severity == Severity::Error && d.path == KeyPath::parse("ui.language")),
        "{errors:?}"
    );
}

/// `updates.channel` 의 모르는 값은 오류가 아니라 정식이다: 고른 적 없는 사람에게 시험 버전이 가지 않고, 뒤에 채널이 늘어도
/// 옛 앱이 설정을 읽지 못하게 되지 않는다. 새 DB 에는 저장하지 않는다.
#[test]
fn an_unknown_update_channel_is_stable_and_not_an_error() {
    use talkloft_config::config_file::UpdateChannel;
    let initial = initial_settings(Platform::MacOs);
    assert!(!initial.config.contains_key("updates"));
    assert_eq!(read(&initial).config.updates.channel, UpdateChannel::Stable);

    for (value, expected) in [
        (json!("stable"), UpdateChannel::Stable),
        (json!("preview"), UpdateChannel::Preview),
        (json!("nightly"), UpdateChannel::Stable),
        (json!("Preview"), UpdateChannel::Stable),
        (json!(null), UpdateChannel::Stable),
        (json!(3), UpdateChannel::Stable),
    ] {
        let mut settings = initial.clone();
        settings.config.insert(
            "updates".into(),
            json!({ "auto_check": true, "channel": value }),
        );
        let updates = &read(&settings).config.updates;
        assert_eq!(updates.channel, expected, "{value}");
        assert!(updates.auto_check, "{value}");
    }
}

/// 동기화(D-71)는 프로필 몫을 나르고 제공자 정의(config 문서)는 나르지 않는다. 다른 기기에서 온 프로필이 이 기기에 없는
/// 원격 STT 제공자를 `stt.remote` 로 가리키면, 그 프로필 몫을 이 기기 config 에 얹은 값이 검증에서 거부된다 — D-71
/// 「합친 결과가 이 기기에서 틀릴 때」가 그 몫을 보류하는 근거다(D-73 작업 H). 이 기기가 그 제공자를 더하면 같은 몫이
/// 얹힌다.
#[test]
fn a_synced_profile_remote_missing_on_this_device_fails_validation_until_it_is_added() {
    let this_device = initial_settings(Platform::MacOs);
    let mut other_device = this_device.clone();
    other_device
        .apply(&Change::SetKey {
            path: KeyPath::parse("stt.providers.dg"),
            value: json!({ "type": "deepgram", "api_key": "keychain:dg" }),
        })
        .unwrap();
    // 프로필 항목 하나(자연 키 `id` 는 본문 밖이다).
    other_device.profiles = talkloft_config::settings::ProfilesValue {
        document: doc(json!({})),
        items: vec![entry(
            "messenger",
            json!({ "stt": { "mode": "remote_only", "remote": "dg" } }),
        )],
    };
    other_device
        .to_config_set(Platform::MacOs)
        .expect("그 기기에서는 맞는 설정");

    // 받은 프로필 몫 + 이 기기의 config 문서(제공자 정의는 동기화되지 않는다).
    let mut merged = this_device.clone();
    merged.profiles = other_device.profiles.clone();
    let errors = merged.to_config_set(Platform::MacOs).unwrap_err();
    let paths: Vec<String> = errors.errors().map(|d| d.path.to_string()).collect();
    assert_eq!(paths, ["profiles[0].stt.remote"], "{errors}");
    assert!(!errors.to_string().contains("keychain:dg"), "{errors}");

    // 이 기기에서 제공자를 더하면(사람이 고침) 같은 몫이 얹힌다.
    merged
        .apply(&Change::SetKey {
            path: KeyPath::parse("stt.providers.dg"),
            value: json!({ "type": "deepgram", "api_key": "keychain:dg" }),
        })
        .unwrap();
    let set = merged.to_config_set(Platform::MacOs).unwrap().value;
    assert_eq!(
        set.profiles.get("messenger").unwrap().stt.remote.as_deref(),
        Some("dg")
    );
    assert_eq!(
        set.stt_remotes_in_use().into_iter().collect::<Vec<_>>(),
        ["dg"]
    );
}
