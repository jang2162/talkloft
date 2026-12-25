//! 언어 팩 로더·검증·한도 시험(D-76, docs/guides/design/language-packs.md).

use std::path::Path;

use serde_json::Value;
use talkloft_config::packs::{
    self, FormalityMethod, LayerError, PackStatus, SuffixMethod, limits, parse_pack,
};
use talkloft_config::parse_dictionary;
use talkloft_config::schema::yaml_to_json;

const MINIMAL_PACK: &str = "\
format: 1
id: xx
revision: 2
name: { ko: 시험어, en: Testish, native: Testish }
status: experimental
license: MIT
authors: [someone]
changelog:
  - { revision: 1, note: first }
  - { revision: 2, note: second }
stt:
  language: xx
text:
  suffixes: none
  formality: none
prompt:
  rules:
    - Rule one.
dictionary:
  vocabulary: [Alpha]
  replacements:
    - { match: alfa, to: Alpha }
mixed:
  en:
    dictionary:
      vocabulary: [Beta]
";

fn parse(text: &str) -> Result<packs::LanguagePack, Vec<String>> {
    parse_pack(Path::new("pack.yaml"), text)
        .map_err(|errors| errors.iter().map(ToString::to_string).collect())
}

/// `MINIMAL_PACK` 의 `from` 을 `to` 로 바꿔 읽고, 오류 중 `needle` 이 든 것이 있는지 본다.
fn rejects(from: &str, to: &str, needle: &str) {
    assert!(MINIMAL_PACK.contains(from), "fixture has {from:?}");
    let text = MINIMAL_PACK.replacen(from, to, 1);
    let errors = parse(&text).expect_err(&format!("{to:?} must be rejected"));
    assert!(
        errors.iter().any(|e| e.contains(needle)),
        "expected {needle:?} in {errors:#?}"
    );
}

#[test]
fn minimal_pack_parses() {
    let pack = parse(MINIMAL_PACK).unwrap();
    assert_eq!(pack.id, "xx");
    assert_eq!(pack.status, PackStatus::Experimental);
    assert_eq!(pack.text.suffixes, SuffixMethod::None);
    assert_eq!(pack.text.formality, FormalityMethod::None);
}

// --- 내장 한국어 팩: 지금 코드에서 옮긴 값 ---

#[test]
fn bundled_korean_pack_is_the_phase1_built_in() {
    let ko = packs::bundled_pack("ko").expect("bundled ko");
    assert_eq!(ko.format, packs::PACK_FORMAT);
    assert_eq!(ko.revision, 1);
    assert_eq!(ko.status, PackStatus::Stable);
    assert_eq!(ko.license, "MIT");
    assert_eq!(ko.stt.language, "ko");
    assert_eq!(ko.text.suffixes, SuffixMethod::KoParticles);
    assert_eq!(ko.text.formality, FormalityMethod::KoSpeechLevels);
    assert_eq!(
        (
            ko.name.ko.as_str(),
            ko.name.en.as_str(),
            ko.name.native.as_str()
        ),
        ("한국어", "Korean", "한국어")
    );
}

// --- 내장 영어 팩(작업 D) ---

/// D-76 「한국어·영어 기준 팩의 범위」: 영어 발화(혼용 없음), `experimental`, 붙는 꼴·말투 `none`, 고정 예시 4개(질문·요청에
/// 답하지 않는 것 둘 포함), 스타일 예시 셋, 사전은 `talkloft` 와 개발 용어 몇 개.
#[test]
fn bundled_english_pack_is_the_d76_english_pack() {
    let ids: Vec<&str> = packs::bundled().iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["en", "ko"], "내장 팩은 id 순");
    let en = packs::bundled_pack("en").expect("bundled en");
    assert_eq!((en.format, en.revision), (packs::PACK_FORMAT, 1));
    assert_eq!(en.status, PackStatus::Experimental);
    assert_eq!(en.license, "MIT");
    assert_eq!(
        (
            en.name.ko.as_str(),
            en.name.en.as_str(),
            en.name.native.as_str()
        ),
        ("영어", "English", "English")
    );
    assert_eq!(en.stt.language, "en");
    assert_eq!(en.text.suffixes, SuffixMethod::None);
    assert_eq!(en.text.formality, FormalityMethod::None);
    assert!(en.mixed.is_empty(), "혼용 칸은 기여로 연다");
    assert_eq!(en.prompt.examples.common.len(), 4);
    let examples = &en.prompt.examples;
    assert_eq!(
        (
            examples.minimal.len(),
            examples.casual.len(),
            examples.polished.len()
        ),
        (1, 1, 1)
    );
    // 질문·요청에 답하지 않는 고정 예시가 둘 이상(기여 안내 3).
    let unanswered = en
        .prompt
        .examples
        .common
        .iter()
        .filter(|e| e.output.ends_with('?') || e.input.starts_with("refactor"))
        .count();
    assert!(unanswered >= 2, "{unanswered}");
    assert!(en.dictionary.vocabulary.contains(&"talkloft".to_owned()));
    // 한국어 낱말이 영어 팩의 프롬프트 줄에 없다(한국어 팩의 줄을 그대로 옮기지 않았다).
    let hangul = |s: &str| s.chars().any(|c| ('가'..='힣').contains(&c));
    assert!(!en.prompt.rules.iter().any(|r| hangul(r)));
    let layer = en.layer::<&str>(&[]).unwrap();
    assert_eq!(layer.stt_language, "en");
    assert_eq!(layer.rules, en.prompt.rules);
}

#[test]
fn default_layer_is_korean_with_english_mixed() {
    let layer = packs::default_layer();
    assert_eq!(layer.pack_id, packs::DEFAULT_PRIMARY);
    assert_eq!(layer.mixed, packs::DEFAULT_MIXED);
    assert_eq!(layer.stt_language, "ko");
    // 1단계 `<RULES>` 2~7째 줄 그대로, 그 순서(7째 줄이 혼용 `en` 칸).
    let expected = [
        "Preserve the speaker's meaning, wording, tone, certainty, and politeness level (존댓말/반말). Do not paraphrase, summarize, or add information.",
        "Remove fillers (음, 어, 그, 저, 뭐지, 그러니까 when used as filler), stutters, and accidental repetition.",
        "For clear self-corrections (\"화요일, 아 아니다 수요일\", \"아니 그게 아니라\", \"다시 말하면\", \"wait, actually\"), keep only the final intended wording.",
        "Fix spacing (띄어쓰기), punctuation, and obvious recognition errors. When uncertain, keep the original wording.",
        "Keep English technical terms, code identifiers, file names, and commands in their original spelling and case.",
        "Restore Korean phonetic spellings of technical terms to English (리액트 → React, 유즈이펙트 → useEffect), but keep established loanwords in Korean (서버, 데이터, 리뷰, 로그인, 버튼).",
    ];
    assert_eq!(layer.rules, expected);
    assert_eq!(
        layer.style_rules.polished,
        ["Keep the meaning and the politeness level (존댓말/반말)."]
    );
    assert!(layer.style_rules.minimal.is_empty() && layer.style_rules.casual.is_empty());
    assert_eq!(layer.examples.common.len(), 4);
    assert_eq!(
        [
            layer.examples.minimal.len(),
            layer.examples.casual.len(),
            layer.examples.polished.len()
        ],
        [1, 1, 1]
    );
    assert_eq!(
        layer.examples.polished[0].output,
        "이번 배포에서 바뀐 건 세 가지예요.\n\n- 로그인 화면 개선\n- 알림 설정 추가\n- 버그 수정"
    );
}

/// 팩의 사전(혼용 `en` 칸 → 바탕 칸)이 1단계 처음 사전 네 줄과 항목·순서까지 같다(D-76 「기존 사용자」).
#[test]
fn default_layer_dictionary_is_the_phase1_initial_dictionary() {
    let text = include_str!("fixtures/phase1-dictionary.yaml");
    let initial = parse_dictionary(Path::new("dictionary.yaml"), text)
        .unwrap()
        .value;
    let layer = packs::default_layer();
    assert_eq!(layer.dictionary.vocabulary, initial.vocabulary);
    assert_eq!(layer.dictionary.replacements, initial.replacements);
}

#[test]
fn bundled_pack_validates_against_the_committed_schema() {
    let schema: Value =
        serde_json::from_str(include_str!("../../../packs/pack.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for id in ["ko", "en"] {
        let instance = yaml_to_json(packs::bundled_text(id).unwrap()).unwrap();
        let errors: Vec<String> = validator
            .iter_errors(&instance)
            .map(|e| e.to_string())
            .collect();
        assert!(errors.is_empty(), "{id}: {errors:#?}");
    }
}

/// `packs/pack.schema.json` 은 [`packs::json_schema`] 의 출력이다. 타입을 바꾸면 `talkloft packs schema --output
/// packs/pack.schema.json`(또는 `TALKLOFT_WRITE_PACK_SCHEMA=1 cargo test -p talkloft-config --test packs`)로 다시 쓴다.
#[test]
fn committed_schema_is_current() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packs/pack.schema.json");
    let generated = packs::schema_text();
    if std::env::var_os("TALKLOFT_WRITE_PACK_SCHEMA").is_some() {
        std::fs::write(path, &generated).unwrap();
    }
    let committed = std::fs::read_to_string(path).unwrap();
    assert_eq!(committed, generated, "packs/pack.schema.json is stale");
}

// --- 형식 판 ---

#[test]
fn newer_format_is_not_read() {
    rejects("format: 1", "format: 2", "새 팩");
}

#[test]
fn missing_format_is_an_error() {
    rejects("format: 1\n", "", "`format`이 없습니다");
}

// --- 모르는 키·빈 줄·중복 ---

#[test]
fn unknown_keys_are_errors_not_warnings() {
    const UNKNOWN: &str = "알 수 없는 키입니다. 팩은 알 수 없는 키가 있으면 읽지 않습니다";
    rejects(
        "status: experimental",
        "status: experimental\nextra: 1",
        UNKNOWN,
    );
    rejects("  rules:\n", "  rulez:\n", UNKNOWN);
    // `dictionary.yaml` 항목 꼴 안의 모르는 키도. 설정 파일 쪽 문구(「무시한다」)가 새지 않는다.
    rejects(
        "{ match: alfa, to: Alpha }",
        "{ match: alfa, to: Alpha, partcles: false }",
        UNKNOWN,
    );
    let text = MINIMAL_PACK.replacen(
        "{ match: alfa, to: Alpha }",
        "{ match: alfa, to: Alpha, partcles: false }",
        1,
    );
    let errors = parse(&text).unwrap_err();
    assert!(
        errors.iter().all(|e| !e.contains("무시합니다")),
        "{errors:#?}"
    );
    // serde 의 영어 문구 대신 쓸 수 있는 키를 보인다.
    let errors = parse(&MINIMAL_PACK.replacen("  rules:\n", "  rulez:\n", 1)).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.contains("쓸 수 있는 키: one of `rules`")),
        "{errors:#?}"
    );
}

#[test]
fn blank_lines_are_errors() {
    rejects("    - Rule one.", "    - \"  \"", "빈 줄");
    rejects("vocabulary: [Alpha]", "vocabulary: [Alpha, \"\"]", "빈 값");
}

#[test]
fn duplicate_natural_keys_inside_a_pack_are_errors() {
    rejects("vocabulary: [Beta]", "vocabulary: [Alpha]", "같은 용어");
    rejects(
        "      vocabulary: [Beta]",
        "      replacements:\n        - { match: alfa, to: Alpha }",
        "같은 `match`",
    );
}

#[test]
fn invalid_regex_is_an_error() {
    rejects(
        "{ match: alfa, to: Alpha }",
        "{ match: \"(\", regex: true, to: x }",
        "정규식",
    );
}

#[test]
fn metadata_rules() {
    rejects("id: xx", "id: Korean", "BCP 47");
    rejects("  - { revision: 2, note: second }\n", "", "현재 버전");
    rejects(
        "{ revision: 1, note: first }",
        "{ revision: 3, note: first }",
        "이하",
    );
    rejects("authors: [someone]", "authors: []", "한 사람");
    rejects("status: experimental", "status: beta", "unknown variant");
    rejects(
        "suffixes: none",
        "suffixes: ja_particles",
        "unknown variant",
    );
    rejects("  en:\n", "  xx:\n", "주 언어와 같습니다");
}

// --- 한도 ---

fn list(prefix: &str, n: usize) -> String {
    (0..n)
        .map(|i| format!("{prefix}{i}"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn vocabulary_limit_counts_the_whole_pack() {
    // 바탕 1개 + 혼용 칸 Beta 1개에 더해, 한도를 딱 채우면 통과하고 하나 넘치면 실패한다.
    let at_limit = format!("vocabulary: [Alpha, {}]", list("T", limits::VOCABULARY - 2));
    parse(&MINIMAL_PACK.replacen("vocabulary: [Alpha]", &at_limit, 1)).unwrap();
    let over = format!("vocabulary: [Alpha, {}]", list("T", limits::VOCABULARY - 1));
    rejects("vocabulary: [Alpha]", &over, "용어는 팩 전체");
}

#[test]
fn replacement_limit() {
    let rules: String = (0..=limits::REPLACEMENTS)
        .map(|i| format!("\n    - {{ match: m{i}, to: x }}"))
        .collect();
    rejects(
        "    - { match: alfa, to: Alpha }",
        &rules[1..],
        "치환은 팩 전체",
    );
}

#[test]
fn rule_line_limits() {
    let lines: String = (0..limits::RULES)
        .map(|i| format!("    - Rule {i}.\n"))
        .collect();
    parse(&MINIMAL_PACK.replacen("    - Rule one.\n", &lines, 1)).unwrap();
    rejects(
        "    - Rule one.\n",
        &format!("{lines}    - One more.\n"),
        "규칙 줄은",
    );

    let long = "a".repeat(limits::RULE_CHARS + 1);
    rejects("    - Rule one.", &format!("    - {long}"), "자까지");
    parse(&MINIMAL_PACK.replacen("    - Rule one.", &format!("    - {}", &long[1..]), 1)).unwrap();
}

#[test]
fn example_limits() {
    let examples = |key: &str, n: usize| {
        let items: String = (0..n)
            .map(|i| format!("      - {{ input: in{i}, output: out{i} }}\n"))
            .collect();
        format!("  examples:\n    {key}:\n{items}dictionary:")
    };
    let common = examples("common", limits::COMMON_EXAMPLES);
    parse(&MINIMAL_PACK.replacen("dictionary:", &common, 1)).unwrap();
    rejects(
        "dictionary:",
        &examples("common", limits::COMMON_EXAMPLES + 1),
        "고정 예시는",
    );
    parse(&MINIMAL_PACK.replacen(
        "dictionary:",
        &examples("casual", limits::STYLE_EXAMPLES),
        1,
    ))
    .unwrap();
    rejects(
        "dictionary:",
        &examples("casual", limits::STYLE_EXAMPLES + 1),
        "스타일 예시는",
    );
    // 내장 스타일이 아닌 키는 모르는 키다.
    rejects("dictionary:", &examples("formal", 1), "알 수 없는 키입니다");
}

#[test]
fn replacement_tests_must_name_mixed_languages_of_the_pack() {
    let tests = "tests:\n  replacements:\n    - { mixed: [ja], input: a, expect: b }\n";
    let errors = parse(&format!("{MINIMAL_PACK}{tests}")).unwrap_err();
    assert!(errors.iter().any(|e| e.contains("`ja`")), "{errors:#?}");
}

// --- 언어 층 ---

#[test]
fn layer_stacks_base_then_mixed_and_puts_mixed_dictionary_first() {
    let mut pack = parse(MINIMAL_PACK).unwrap();
    pack.mixed.get_mut("en").unwrap().prompt.rules = vec!["Mixed rule.".to_owned()];
    let layer = pack.layer(&["en"]).unwrap();
    assert_eq!(layer.rules, ["Rule one.", "Mixed rule."]);
    assert_eq!(layer.dictionary.vocabulary, ["Beta", "Alpha"]);
    let bare = pack.layer::<&str>(&[]).unwrap();
    assert_eq!(bare.rules, ["Rule one."]);
    assert_eq!(bare.dictionary.vocabulary, ["Alpha"]);
}

#[test]
fn layer_rejects_bad_mixed_choices() {
    let pack = parse(MINIMAL_PACK).unwrap();
    assert!(matches!(
        pack.layer(&["ja"]),
        Err(LayerError::UnknownMixed { .. })
    ));
    assert_eq!(
        pack.layer(&["en", "en"]),
        Err(LayerError::DuplicateMixed("en".into()))
    );
    assert_eq!(
        pack.layer(&["en", "ja", "zh"]),
        Err(LayerError::TooManyMixed)
    );
}
