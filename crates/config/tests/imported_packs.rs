//! 파일로 가져온 언어 팩(D-76 작업 C, docs/guides/design/language-packs.md 「가져온 팩」): 설정 값에 얹기, 이 기기의 팩으로
//! 고르기·검증, 내장 팩과 같은 `id` 일 때의 규칙, 가져오기 미리보기, 설정 DB 본문 다시 읽기, 「팩에서」 묶음의 상태.

use std::path::Path;

use serde_json::json;
use talkloft_config::packs::import::{self, Replaces};
use talkloft_config::packs::view::{PackItemState, pack_group};
use talkloft_config::packs::{self, LanguagePack, PackSource};
use talkloft_config::settings::{Change, EditError, PackItemKind, Settings, initial_settings};
use talkloft_config::{ConfigSet, KeyPath, Platform};

/// 혼용 칸 `en` 이 있는 일본어 팩. 바탕 칸에 용어 하나·치환 하나, 혼용 칸에 치환 하나.
fn ja(revision: u32) -> LanguagePack {
    let text = format!(
        r#"format: 1
id: ja
revision: {revision}
name: {{ ko: 일본어, en: Japanese, native: 日本語 }}
status: experimental
license: CC0-1.0
authors: [someone]
changelog:
  - {{ revision: 1, note: "first" }}
  - {{ revision: {revision}, note: "now" }}
stt:
  language: ja
text:
  suffixes: none
  formality: none
prompt:
  rules:
    - "Remove Japanese fillers (えーと, あの)."
  style_rules:
    polished: ["Keep the politeness level (です/ます)."]
  examples:
    common:
      - {{ input: "えーと明日", output: "明日" }}
dictionary:
  vocabulary: [talkloft]
  replacements:
    - {{ match: トークロフト, to: talkloft }}
mixed:
  en:
    prompt:
      rules: ["Restore katakana spellings of technical terms to English."]
    dictionary:
      replacements:
        - {{ match: リアクト, to: React }}
"#
    );
    packs::parse_pack(Path::new("ja/pack.yaml"), &text).unwrap()
}

/// 내장 한국어 팩을 고쳐 `revision` 을 올린 것(같은 `id` 의 가져온 팩).
fn ko_imported(revision: u32) -> LanguagePack {
    let mut pack = packs::bundled_pack("ko").unwrap().clone();
    pack.revision = revision;
    pack.changelog.push(packs::ChangelogEntry {
        revision,
        note: "imported".into(),
    });
    pack
}

fn set(settings: &Settings) -> ConfigSet {
    settings.to_config_set(Platform::MacOs).unwrap().value
}

fn errors(settings: &Settings) -> Vec<(String, String)> {
    match settings.to_config_set(Platform::MacOs) {
        Ok(_) => Vec::new(),
        Err(d) => d
            .errors()
            .map(|e| (e.file.display().to_string(), e.path.to_string()))
            .collect(),
    }
}

fn apply(settings: &mut Settings, change: Change) {
    settings.apply(&change).unwrap();
}

#[test]
fn an_imported_pack_becomes_pickable_and_is_traced_as_imported() {
    let mut settings = initial_settings(Platform::MacOs);
    apply(
        &mut settings,
        Change::SetLanguageKey {
            path: KeyPath::root().key("primary"),
            value: json!("ja"),
        },
    );
    apply(
        &mut settings,
        Change::SetLanguageKey {
            path: KeyPath::root().key("mixed"),
            value: json!(["en"]),
        },
    );
    assert_eq!(
        errors(&settings),
        [("dictionary".to_owned(), "language.primary".to_owned())],
        "가져오기 전에는 이 기기에 없는 팩이다"
    );

    apply(&mut settings, Change::PutLanguagePack(Box::new(ja(2))));
    let set = set(&settings);
    let resolved = set.resolve_language(None);
    assert_eq!(resolved.layer.pack_id, "ja");
    assert_eq!(resolved.layer.revision, 2);
    assert_eq!(resolved.layer.source, PackSource::Imported);
    assert_eq!(resolved.layer.mixed, ["en"]);
    assert_eq!(
        set.stt_language(None, &resolved.layer).as_deref(),
        Some("ja")
    );
    let matches: Vec<&str> = resolved
        .dictionary
        .replacements
        .iter()
        .map(|r| r.pattern.as_str())
        .collect();
    assert_eq!(matches, ["リアクト", "トークロフト"], "혼용 칸 → 바탕 칸");

    // 고른 혼용 칸이 가져온 팩에 없으면 검증 오류다(내장 팩의 칸으로 보지 않는다).
    let mut bad = settings.clone();
    apply(
        &mut bad,
        Change::SetLanguageKey {
            path: KeyPath::root().key("mixed"),
            value: json!(["fr"]),
        },
    );
    assert_eq!(
        errors(&bad),
        [("dictionary".to_owned(), "language.mixed[0]".to_owned())]
    );
}

#[test]
fn an_imported_pack_with_a_bundled_id_replaces_it_on_this_device_until_removed() {
    let mut settings = initial_settings(Platform::MacOs);
    apply(
        &mut settings,
        Change::PutLanguagePack(Box::new(ko_imported(7))),
    );
    let layer = set(&settings).resolve_language(None).layer;
    assert_eq!(
        (layer.pack_id.as_str(), layer.revision, layer.source),
        ("ko", 7, PackSource::Imported)
    );
    let available: Vec<(String, PackSource)> = packs::available(&settings.language_packs)
        .into_iter()
        .map(|(p, s)| (p.id.clone(), s))
        .collect();
    assert_eq!(
        available,
        [
            ("en".to_owned(), PackSource::Bundled),
            ("ko".to_owned(), PackSource::Imported)
        ]
    );

    apply(&mut settings, Change::RemoveLanguagePack("ko".into()));
    let layer = set(&settings).resolve_language(None).layer;
    assert_eq!((layer.revision, layer.source), (1, PackSource::Bundled));
    assert_eq!(
        settings.apply(&Change::RemoveLanguagePack("ko".into())),
        Err(EditError::NoLanguagePack("ko".into())),
        "내장 팩은 삭제할 수 없습니다"
    );
}

#[test]
fn putting_a_pack_replaces_the_same_id_and_keeps_id_order() {
    let mut settings = initial_settings(Platform::MacOs);
    apply(&mut settings, Change::PutLanguagePack(Box::new(ja(2))));
    apply(
        &mut settings,
        Change::PutLanguagePack(Box::new(ko_imported(3))),
    );
    apply(&mut settings, Change::PutLanguagePack(Box::new(ja(5))));
    let ids: Vec<(&str, u32)> = settings
        .language_packs
        .iter()
        .map(|p| (p.id.as_str(), p.revision))
        .collect();
    assert_eq!(ids, [("ja", 5), ("ko", 3)]);
}

#[test]
fn removing_a_pack_that_a_choice_still_uses_fails_validation() {
    let mut settings = initial_settings(Platform::MacOs);
    apply(&mut settings, Change::PutLanguagePack(Box::new(ja(1))));
    apply(
        &mut settings,
        Change::SetLanguageKey {
            path: KeyPath::root().key("primary"),
            value: json!("ja"),
        },
    );
    apply(
        &mut settings,
        Change::SetLanguageKey {
            path: KeyPath::root().key("mixed"),
            value: json!([]),
        },
    );
    assert!(errors(&settings).is_empty());
    apply(&mut settings, Change::RemoveLanguagePack("ja".into()));
    assert_eq!(
        errors(&settings),
        [("dictionary".to_owned(), "language.primary".to_owned())]
    );
}

#[test]
fn hiding_and_unhiding_edit_only_the_hide_lists() {
    let mut settings = initial_settings(Platform::MacOs);
    apply(
        &mut settings,
        Change::SetLanguageKey {
            path: KeyPath::root().key("mixed"),
            value: json!([]),
        },
    );
    let hide = |kind, key: &str| Change::HidePackItem {
        kind,
        key: key.into(),
    };
    apply(&mut settings, hide(PackItemKind::Vocabulary, "talkloft"));
    apply(&mut settings, hide(PackItemKind::Vocabulary, "talkloft"));
    apply(&mut settings, hide(PackItemKind::Replacements, "톡 로프트"));
    assert_eq!(
        serde_json::Value::Object(settings.dictionary.language.clone()),
        json!({ "mixed": [], "hide": { "vocabulary": ["talkloft"], "replacements": ["톡 로프트"] } })
    );
    apply(
        &mut settings,
        Change::UnhidePackItem {
            kind: PackItemKind::Vocabulary,
            key: "talkloft".into(),
        },
    );
    apply(
        &mut settings,
        Change::UnhidePackItem {
            kind: PackItemKind::Replacements,
            key: "톡 로프트".into(),
        },
    );
    assert_eq!(
        serde_json::Value::Object(settings.dictionary.language.clone()),
        json!({ "mixed": [] }),
        "빈 목록과 빈 hide 맵은 지운다"
    );
    apply(
        &mut settings,
        Change::RemoveLanguageKey {
            path: KeyPath::root().key("mixed"),
        },
    );
    assert!(settings.dictionary.language.is_empty());
}

#[test]
fn the_import_preview_carries_the_full_language_layer_and_what_it_replaces() {
    let text = packs::bundled_text("ko").unwrap();
    let preview = import::preview_file(&[], Path::new("ko/pack.yaml"), text).unwrap();
    assert_eq!(preview.replaces, Some(Replaces::Bundled { revision: 1 }));
    assert!(!preview.unchanged);
    let ko = packs::bundled_pack("ko").unwrap();
    assert_eq!(
        preview.counts.rules,
        ko.prompt.rules.len() + ko.mixed["en"].prompt.rules.len()
    );
    assert_eq!(preview.sections.len(), 2);
    assert_eq!(preview.sections[0].mixed, None);
    assert_eq!(preview.sections[1].mixed.as_deref(), Some("en"));
    let text = import::layer_text(&preview.sections);
    for rule in ko.prompt.rules.iter().chain(&ko.mixed["en"].prompt.rules) {
        assert!(text.contains(&format!("- {rule}\n")), "{rule}");
    }
    for line in &ko.prompt.style_rules.polished {
        assert!(text.contains(&format!("- {line}\n")));
    }
    for example in &ko.prompt.examples.common {
        assert!(text.contains(&example.input) && text.contains(&example.output));
    }

    let again = import::preview(std::slice::from_ref(&preview.pack), preview.pack.clone());
    assert_eq!(again.replaces, Some(Replaces::Imported { revision: 1 }));
    assert!(again.unchanged, "같은 본문은 바뀌는 것이 없다");

    let errors = import::preview_file(&[], Path::new("x.yaml"), "format: 2\nid: ko\n").unwrap_err();
    assert!(!errors.is_empty(), "새 format 은 읽지 않는다");
}

#[test]
fn stored_bodies_read_back_with_the_same_loader() {
    let pack = ja(3);
    let body = import::stored_body(&pack);
    assert_eq!(import::parse_stored("ja", &body).unwrap(), pack);

    let errors = import::parse_stored("ko", &body).unwrap_err();
    assert_eq!(errors[0].path, KeyPath::root().key("id"));

    let mut value: serde_json::Value = serde_json::from_str(&body).unwrap();
    value["surprise"] = json!(1);
    assert!(
        import::parse_stored("ja", &value.to_string()).is_err(),
        "모르는 키는 오류다(프롬프트에 들어갈 내용일 수 있다)"
    );
}

#[test]
fn the_pack_group_shows_active_hidden_overridden_and_missing_entries() {
    let mut settings = initial_settings(Platform::MacOs);
    apply(&mut settings, Change::AddTerm("React".into()));
    apply(
        &mut settings,
        Change::PutReplacement(talkloft_config::settings::Entry {
            key: "리액트".into(),
            body: json!({ "to": "React.js" }).as_object().unwrap().clone(),
        }),
    );
    let hide = |kind, key: &str| Change::HidePackItem {
        kind,
        key: key.into(),
    };
    apply(&mut settings, hide(PackItemKind::Vocabulary, "Kubernetes"));
    apply(&mut settings, hide(PackItemKind::Replacements, "깃헙"));
    let group = pack_group(&set(&settings)).unwrap();
    assert_eq!(
        (group.pack_id.as_str(), group.source, group.mixed.as_slice()),
        ("ko", PackSource::Bundled, ["en".to_owned()].as_slice())
    );
    let state = |key: &str| {
        let item = group.items.iter().find(|i| i.key == key).unwrap();
        (item.state, item.user_differs, item.mixed.clone())
    };
    assert_eq!(
        state("React"),
        (PackItemState::Overridden, false, Some("en".into()))
    );
    assert_eq!(
        state("Kubernetes"),
        (PackItemState::Hidden, false, Some("en".into()))
    );
    assert_eq!(state("talkloft"), (PackItemState::Active, false, None));
    assert_eq!(
        state("리액트"),
        (PackItemState::Overridden, true, Some("en".into()))
    );
    let keys: Vec<&str> = group.items.iter().map(|i| i.key.as_str()).collect();
    let ko = packs::bundled_pack("ko").unwrap();
    let layer = ko.layer(&["en"]).unwrap();
    let expected: Vec<&str> = layer
        .dictionary
        .vocabulary
        .iter()
        .map(String::as_str)
        .chain(
            layer
                .dictionary
                .replacements
                .iter()
                .map(|r| r.pattern.as_str()),
        )
        .collect();
    assert_eq!(keys, expected, "합친 사전과 같은 순서");
    let missing: Vec<(PackItemKind, &str)> = group
        .missing
        .iter()
        .map(|m| (m.kind, m.key.as_str()))
        .collect();
    assert_eq!(missing, [(PackItemKind::Replacements, "깃헙")]);

    apply(
        &mut settings,
        Change::SetLanguageKey {
            path: KeyPath::root().key("pack_dictionary"),
            value: json!(false),
        },
    );
    let off = pack_group(&set(&settings)).unwrap();
    assert!(!off.pack_dictionary);
    assert!(
        off.items
            .iter()
            .all(|i| i.state == PackItemState::DictionaryOff)
    );
}

/// 쓰기 경로의 검증(`to_config_set`)이 가져온 팩 본문도 가져올 때와 같은 로더로 본다. 손으로 만든 틀린 팩 값이 저장돼 다음
/// 열기가 「읽지 못함」이 되지 않게 한다.
#[test]
fn an_invalid_pack_value_fails_validation_before_it_is_stored() {
    let mut settings = initial_settings(Platform::MacOs);
    let mut pack = ja(1);
    pack.mixed.clear(); // 시험의 `mixed: [en]` 은 그대로라 팩 안 참조가 깨진다
    pack.tests.replacements.push(packs::ReplacementTest {
        mixed: vec!["en".into()],
        input: "x".into(),
        expect: "x".into(),
    });
    apply(&mut settings, Change::PutLanguagePack(Box::new(pack)));
    let errors = errors(&settings);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].0, "language_pack/ja");
}

/// 리뷰 재현: 50만 자 용어·200만 자 예시는 칸의 글자 한도로, 6.5MB 본문은 파일 크기 한도로 거절한다. 내장 한국어 팩은 넉넉히
/// 지난다(이 파일의 다른 시험이 읽는다).
#[test]
fn huge_terms_examples_and_files_are_refused() {
    let base = import::stored_body(&ja(1));
    let mut value: serde_json::Value = serde_json::from_str(&base).unwrap();
    value["dictionary"]["vocabulary"] = json!(["가".repeat(500_000)]);
    let errors = import::parse_stored("ja", &value.to_string()).unwrap_err();
    assert_eq!(errors[0].path, KeyPath::parse("dictionary.vocabulary[0]"));
    assert!(!errors[0].message.contains("가가"), "값을 싣지 않는다");

    let mut value: serde_json::Value = serde_json::from_str(&base).unwrap();
    value["prompt"]["examples"]["common"][0]["output"] = json!("x".repeat(2_000_000));
    let errors = import::parse_stored("ja", &value.to_string()).unwrap_err();
    assert_eq!(
        errors[0].path,
        KeyPath::parse("prompt.examples.common[0].output")
    );

    let mut value: serde_json::Value = serde_json::from_str(&base).unwrap();
    value["dictionary"]["replacements"][0]["to"] = json!("y".repeat(201));
    assert!(import::parse_stored("ja", &value.to_string()).is_err());

    let huge = format!(
        "{}\n# {}",
        packs::bundled_text("ko").unwrap(),
        "z".repeat(6_500_000)
    );
    let errors = import::preview_file(&[], Path::new("big.yaml"), &huge).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert!(
        errors[0].message.contains("바이트까지"),
        "{}",
        errors[0].message
    );

    // 한도에 딱 맞는 용어는 지난다.
    let mut value: serde_json::Value = serde_json::from_str(&base).unwrap();
    value["dictionary"]["vocabulary"] = json!(["a".repeat(packs::limits::TERM_CHARS)]);
    assert!(import::parse_stored("ja", &value.to_string()).is_ok());
    assert!((packs::bundled_text("ko").unwrap().len() as u64) < packs::limits::FILE_BYTES / 100);
}
