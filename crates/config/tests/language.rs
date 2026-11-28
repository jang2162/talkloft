//! 받아쓰기 언어 고르기와 합친 사전(D-76 작업 B, docs/guides/design/language-packs.md 「설정과 합친 사전」).

use std::path::PathBuf;

use serde_json::json;
use talkloft_config::settings::{
    Document, ImportFile, ImportMode, ImportOptions, Part, Settings, import, initial_settings,
};
use talkloft_config::{ConfigSet, Dictionary, KeyPath, Platform, Replacement};

const PHASE1_DICTIONARY: &str = include_str!("fixtures/phase1-dictionary.yaml");

fn file(part: Part, text: &str) -> ImportFile {
    ImportFile {
        part,
        path: PathBuf::from(part.file_name()),
        text: text.to_owned(),
    }
}

fn imported(current: &Settings, mode: ImportMode, files: &[ImportFile]) -> Settings {
    let options = ImportOptions {
        mode,
        platform: Platform::MacOs,
        home: None,
    };
    match import(files, current, &options) {
        Ok(imported) => imported.settings,
        Err(errors) => panic!("{errors}"),
    }
}

fn set(settings: &Settings) -> ConfigSet {
    settings.to_config_set(Platform::MacOs).unwrap().value
}

/// 1단계부터 쓰던 설정 DB(처음 사전 네 줄이 사용자 행).
fn phase1_user() -> Settings {
    imported(
        &initial_settings(Platform::MacOs),
        ImportMode::Replace,
        &[file(Part::Dictionary, PHASE1_DICTIONARY)],
    )
}

fn with_dictionary(text: &str) -> ConfigSet {
    set(&imported(
        &initial_settings(Platform::MacOs),
        ImportMode::Replace,
        &[file(Part::Dictionary, text)],
    ))
}

fn matches(dictionary: &Dictionary) -> Vec<&str> {
    dictionary
        .replacements
        .iter()
        .map(|r| r.pattern.as_str())
        .collect()
}

/// D-76 「기존 사용자」: 옛 설정 DB(사용자 행 네 줄 + 팩)와 새 설정 DB(빈 사전 + 팩)의 합친 사전·STT 언어·언어 층이
/// 1단계의 사전(사용자 행만)과 같다. 그래서 기존 사용자와 새 사용자의 정리 결과가 바뀌지 않는다.
#[test]
fn old_and_new_settings_dbs_merge_to_the_phase1_dictionary() {
    let phase1: Dictionary = talkloft_config::parse_dictionary(
        std::path::Path::new("dictionary.yaml"),
        PHASE1_DICTIONARY,
    )
    .unwrap()
    .value;
    let old = set(&phase1_user());
    let new = set(&initial_settings(Platform::MacOs));
    assert!(
        new.dictionary.vocabulary.is_empty(),
        "새 설정 DB 의 사용자 사전은 비었다"
    );
    for (label, set) in [("old", &old), ("new", &new)] {
        let resolved = set.resolve_language(None);
        assert_eq!(resolved.dictionary.vocabulary, phase1.vocabulary, "{label}");
        assert_eq!(
            resolved.dictionary.replacements, phase1.replacements,
            "{label}"
        );
        assert_eq!(
            resolved.layer,
            *talkloft_config::packs::default_layer(),
            "{label}"
        );
        assert_eq!(
            set.stt_language(None, &resolved.layer).as_deref(),
            Some("ko"),
            "{label}"
        );
        for profile in &set.profiles.profiles {
            let per_profile = set.resolve_language(Some(profile));
            assert_eq!(
                per_profile.dictionary, resolved.dictionary,
                "{label} {}",
                profile.id
            );
            assert_eq!(
                set.stt_language(Some(profile), &per_profile.layer),
                set.stt_language(None, &resolved.layer),
                "{label} {}",
                profile.id
            );
        }
    }
}

/// 같은 자연 키는 사용자 > 팩이다. 사용자가 팩 항목의 `to` 를 바꾸려면 같은 `match` 로 자기 항목을 더한다. 용어는 사용자 →
/// 혼용 칸 → 바탕 칸 순서다.
#[test]
fn user_entries_win_over_pack_entries_with_the_same_key() {
    let set = with_dictionary(
        "version: 1
vocabulary: [Svelte, talkloft]
replacements:
  - { match: 리액트, to: React.js }
  - { match: 스벨트, to: Svelte }
",
    );
    let merged = set.resolve_language(None).dictionary;
    assert_eq!(
        merged.vocabulary,
        ["Svelte", "talkloft", "React", "useEffect", "Kubernetes"]
    );
    assert_eq!(
        matches(&merged),
        [
            "리액트",
            "스벨트",
            "유즈 이펙트",
            "쿠버(네티스|네티즈)",
            "톡 로프트"
        ]
    );
    assert_eq!(merged.replacements[0].to, "React.js");
    // 합친 사전은 실행 중 값일 뿐이다 — 읽은 사용자 사전은 사용자 행 그대로다.
    assert_eq!(set.dictionary.vocabulary, ["Svelte", "talkloft"]);
}

#[test]
fn hide_and_pack_dictionary_take_pack_entries_out_but_never_user_entries() {
    let set = with_dictionary(
        "version: 1
language:
  hide:
    vocabulary: [Kubernetes, NotInThePack]
    replacements: ['쿠버(네티스|네티즈)', 리액트]
vocabulary: [Kubernetes]
replacements:
  - { match: 리액트, to: React }
",
    );
    let merged = set.resolve_language(None).dictionary;
    // 사용자의 Kubernetes·리액트는 `hide` 와 무관하게 남는다. 팩의 쿠버 치환만 빠진다.
    assert_eq!(
        merged.vocabulary,
        ["Kubernetes", "React", "useEffect", "talkloft"]
    );
    assert_eq!(matches(&merged), ["리액트", "유즈 이펙트", "톡 로프트"]);

    let off = with_dictionary(
        "version: 1
language: { pack_dictionary: false }
vocabulary: [Svelte]
",
    );
    let merged = off.resolve_language(None).dictionary;
    assert_eq!(merged.vocabulary, ["Svelte"]);
    assert!(merged.replacements.is_empty());
    // 프롬프트 언어 층은 끌 수 없다(D-76 「켜고 끄기」).
    assert_eq!(
        off.resolve_language(None).layer,
        *talkloft_config::packs::default_layer()
    );
}

/// 혼용 언어를 고르지 않으면 혼용 칸의 사전·규칙 줄이 빠진다. 프로필은 `primary`·`mixed` 를 덮어쓴다.
#[test]
fn mixed_languages_and_profile_overrides_choose_the_layer() {
    let none = with_dictionary("version: 1\nlanguage: { mixed: [] }\n");
    let resolved = none.resolve_language(None);
    assert!(resolved.layer.mixed.is_empty());
    assert_eq!(resolved.dictionary.vocabulary, ["talkloft"]);
    assert_eq!(matches(&resolved.dictionary), ["톡 로프트"]);
    let with_en = talkloft_config::packs::default_layer();
    assert_eq!(resolved.layer.rules.len() + 1, with_en.rules.len());

    let mut settings = initial_settings(Platform::MacOs);
    settings.profiles.items[0]
        .body
        .insert("language".into(), json!({ "mixed": [] }));
    let set = set(&settings);
    let profile = &set.profiles.profiles[0];
    assert_eq!(set.language_choice(Some(profile)), ("ko", &[][..]));
    assert_eq!(
        set.resolve_language(Some(profile)).dictionary.vocabulary,
        ["talkloft"]
    );
    let other = &set.profiles.profiles[1];
    assert_eq!(set.language_choice(Some(other)).1, ["en"]);
}

/// `stt.language`: 프로필 → 기기 → 주 언어 팩. `null` 은 자동 감지이고 팩을 따르지 않는다.
#[test]
fn stt_language_falls_back_to_the_pack_only_when_omitted() {
    let base = initial_settings(Platform::MacOs);
    let layer = talkloft_config::packs::default_layer();

    let mut device_en = base.clone();
    device_en.config.insert("stt".into(), {
        let mut stt = base.config["stt"].as_object().unwrap().clone();
        stt.insert("language".into(), json!("en"));
        stt.into()
    });
    let device_en = set(&device_en);
    assert_eq!(device_en.stt_language(None, layer).as_deref(), Some("en"));

    let mut auto = base.clone();
    auto.config["stt"]
        .as_object_mut()
        .unwrap()
        .insert("language".into(), json!(null));
    let auto = set(&auto);
    assert_eq!(auto.stt_language(None, layer), None);

    let mut profile = base.clone();
    profile.profiles.items[0]
        .body
        .insert("stt".into(), json!({ "language": "ja" }));
    let profile = set(&profile);
    let p = &profile.profiles.profiles[0];
    assert_eq!(profile.stt_language(Some(p), layer).as_deref(), Some("ja"));
    assert_eq!(profile.stt_language(None, layer).as_deref(), Some("ko"));
}

/// D-80: 새 설치의 기본 프로필은 STT 언어를 적지 않아 주 언어 팩을 따른다(1단계 기본값은 `ai_coding` 만 `ko` 고정).
/// 받아쓰기 언어를 영어로 고르면 모든 프로필이 `en` 으로 받아쓰고, 한국어 팩이면 지금처럼 `ko` 다.
#[test]
fn new_install_profiles_take_the_stt_language_from_the_pack() {
    let new = set(&initial_settings(Platform::MacOs));
    assert!(new.profiles.get("ai_coding").is_some());
    let en = talkloft_config::packs::bundled_pack("en")
        .unwrap()
        .layer::<&str>(&[])
        .unwrap();
    for profile in &new.profiles.profiles {
        assert_eq!(profile.stt.language, None, "{}", profile.id);
        assert_eq!(
            new.stt_language(Some(profile), &en).as_deref(),
            Some("en"),
            "{}",
            profile.id
        );
        assert_eq!(
            new.stt_language(Some(profile), talkloft_config::packs::default_layer())
                .as_deref(),
            Some("ko"),
            "{}",
            profile.id
        );
    }
}

fn errors_for(settings: &Settings) -> Vec<(String, KeyPath, String)> {
    let errors = settings.to_config_set(Platform::MacOs).unwrap_err();
    errors
        .errors()
        .map(|e| {
            (
                e.file.display().to_string(),
                e.path.clone(),
                e.message.clone(),
            )
        })
        .collect()
}

fn language(settings: &mut Settings, value: serde_json::Value) {
    settings.dictionary.language = value.as_object().unwrap().clone();
}

#[test]
fn language_choices_are_validated_against_the_packs_on_this_device() {
    let base = initial_settings(Platform::MacOs);

    let mut unknown = base.clone();
    language(&mut unknown, json!({ "primary": "ja" }));
    let errors = errors_for(&unknown);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].0, "dictionary");
    assert_eq!(errors[0].1, KeyPath::parse("language.primary"));
    assert!(
        errors[0].2.contains("`ja`") && errors[0].2.contains("ko"),
        "{errors:?}"
    );

    let mut bad_mixed = base.clone();
    language(&mut bad_mixed, json!({ "mixed": ["en", "en", "fr"] }));
    let errors = errors_for(&bad_mixed);
    let paths: Vec<_> = errors.iter().map(|e| e.1.to_string()).collect();
    assert_eq!(
        paths,
        ["language.mixed", "language.mixed[1]", "language.mixed[2]"],
        "{errors:?}"
    );

    let mut blank = base.clone();
    language(&mut blank, json!({ "primary": " " }));
    assert_eq!(errors_for(&blank)[0].1, KeyPath::parse("language.primary"));

    let mut profile = base.clone();
    profile.profiles.items[1]
        .body
        .insert("language".into(), json!({ "primary": "ja" }));
    let errors = errors_for(&profile);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].0, "profiles");
    assert_eq!(errors[0].1, KeyPath::parse("profiles[1].language.primary"));

    let mut profile_mixed = base.clone();
    profile_mixed.profiles.items[0]
        .body
        .insert("language".into(), json!({ "mixed": ["fr"] }));
    assert_eq!(
        errors_for(&profile_mixed)[0].1,
        KeyPath::parse("profiles[0].language.mixed[0]")
    );
}

/// `language` 은 사전 몫의 문서 하나다: 바꾸기는 통째로, 합치기는 파일에 있는 키만 바꾼다. 내보낸 파일을 다시 가져오면
/// 같은 값이다.
#[test]
fn the_language_document_imports_merges_and_round_trips() {
    let text = "version: 1
language:
  primary: ko
  mixed: []
  hide: { vocabulary: [Kubernetes] }
vocabulary: [Svelte]
";
    let replaced = imported(
        &phase1_user(),
        ImportMode::Replace,
        &[file(Part::Dictionary, text)],
    );
    let expected: Document =
        json!({ "primary": "ko", "mixed": [], "hide": { "vocabulary": ["Kubernetes"] } })
            .as_object()
            .unwrap()
            .clone();
    assert_eq!(replaced.dictionary.language, expected);
    assert_eq!(replaced.dictionary.vocabulary, ["Svelte"]);

    let merged = imported(
        &replaced,
        ImportMode::Merge,
        &[file(
            Part::Dictionary,
            "version: 1\nlanguage: { mixed: [en] }\n",
        )],
    );
    assert_eq!(merged.dictionary.language["mixed"], json!(["en"]));
    assert_eq!(merged.dictionary.language["hide"], expected["hide"]);

    let files = talkloft_config::settings::export(
        &merged,
        &[Part::Dictionary],
        &talkloft_config::settings::ExportOptions {
            redact: false,
            platform: Platform::MacOs,
        },
    );
    let back = imported(
        &initial_settings(Platform::MacOs),
        ImportMode::Replace,
        &[file(Part::Dictionary, &files[0].text)],
    );
    assert_eq!(back.dictionary, merged.dictionary);
}

/// 팩 사전은 쓰기 경로를 거치지 않는다: 합친 사전을 몇 번 만들어도 사용자 값(설정 DB 의 값)은 그대로다(D-27).
#[test]
fn resolving_never_touches_the_user_rows() {
    let settings = initial_settings(Platform::MacOs);
    let before = settings.clone();
    let set = set(&settings);
    let _ = set.resolve_language(None);
    assert_eq!(settings, before);
    let rule = Replacement {
        pattern: "톡 로프트".into(),
        to: "talkloft".into(),
        regex: false,
        particles: false,
    };
    assert!(!set.dictionary.replacements.contains(&rule));
}

/// 판 올림이 끄는 1단계 키(`PHASE1_VOCABULARY`·`PHASE1_REPLACEMENTS`)가 1단계 처음 사전 그대로다. 비지 않은 사용자 사전은
/// 그 키 중 빠진 것만 끈다.
#[test]
fn the_upgrade_hides_exactly_the_missing_phase1_initial_entries() {
    use talkloft_config::settings::{PHASE1_REPLACEMENTS, PHASE1_VOCABULARY, phase1_language};
    let phase1: Dictionary = talkloft_config::parse_dictionary(
        std::path::Path::new("dictionary.yaml"),
        PHASE1_DICTIONARY,
    )
    .unwrap()
    .value;
    assert_eq!(phase1.vocabulary, PHASE1_VOCABULARY);
    assert_eq!(matches(&phase1), PHASE1_REPLACEMENTS);
    assert_eq!(
        phase1_language(&PHASE1_VOCABULARY, &PHASE1_REPLACEMENTS),
        None
    );
    let language = phase1_language(&["talkloft", "Docker"], &["리 액트", "톡 로프트"]).unwrap();
    assert_eq!(
        serde_json::Value::Object(language),
        json!({ "hide": {
            "vocabulary": ["React", "useEffect", "Kubernetes"],
            "replacements": ["리액트", "유즈 이펙트", "쿠버(네티스|네티즈)"],
        } })
    );
}
