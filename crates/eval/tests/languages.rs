//! 언어 팩에 따른 지표 범위(D-76 「평가」, evaluation.md 「지표」 언어 팩 문단).
//!
//! - 말투 방식 `none`(영어 팩): 말투 등급 유지율·말투 짝 없는 결과 문장·종결 어미 유지율은 0 이나 100% 가 아니라
//!   「해당 없음」이다. 분류기를 붙여도 재지 않는다.
//! - 과잉 복원율은 매니페스트에 `keep_korean` 이 있을 때만 낸다.
//! - 띄어 쓰는 언어는 단어 오류율(WER)을 기록 지표로 더한다. 한국어 실행의 `items.jsonl` 에는 WER 칸이 없다.

use talkloft_eval::{
    Applicable, CoreToneClassifier, LanguageInfo, Manifest, MicFilter, NOT_APPLICABLE, RunInfo,
    RunSummary, SplitFilter, Summary, ToneClassifier, normalize_for_wer, parse_stage_outputs,
    render_summary_md, score_outputs, score_outputs_in, word_errors,
};

const EN_MANIFEST: &str = r#"
version: 1
items:
  - id: en-001
    category: ai_coding_question
    profile: ai_coding
    split: dev
    audio: { builtin: en-001.builtin.wav }
    verbatim: "um what happens if I leave out the dependency array in useEffect"
    expected: "What happens if I leave out the dependency array in useEffect?"
    terms: [useEffect]
  - id: en-002
    category: messenger
    profile: messenger
    split: dev
    audio: { builtin: en-002.builtin.wav }
    verbatim: "I'll push the fix tonight"
    expected: "I'll push the fix tonight."
    terms: []
"#;

const EN_OUTPUTS: &str = r#"
{"id":"en-001","texts":{"stt":"um what happens if I leave out the dependency array in use effect","replaced":"um what happens if I leave out the dependency array in useEffect","final":"um what happens if I leave out the dependency array in useEffect"}}
{"id":"en-002","texts":{"stt":"I'll push the fix to night","replaced":"I'll push the fix to night","final":"I'll push the fix to night"}}
"#;

/// 영어 팩의 지표 범위: 말투 방식 `none`, 붙는 꼴 `none`(CLI `applicable`).
const ENGLISH: Applicable = Applicable {
    tone: false,
    over_restoration: true,
    word_errors: true,
};

fn english_scoring() -> talkloft_eval::Scoring {
    let manifest = Manifest::parse(EN_MANIFEST).unwrap();
    let outputs = parse_stage_outputs(EN_OUTPUTS).unwrap();
    let classifier: &dyn ToneClassifier = &CoreToneClassifier;
    score_outputs_in(
        &manifest,
        outputs,
        SplitFilter::Dev,
        MicFilter::Builtin,
        Some(classifier),
        ENGLISH,
    )
    .unwrap()
}

#[test]
fn word_errors_count_words_after_dropping_punctuation_and_case() {
    assert_eq!(
        normalize_for_wer("Don't push, Next.js!  OK?"),
        ["dont", "push", "nextjs", "ok"]
    );
    // 「tonight」 → 「to night」: 치환 1 + 삽입 1, 정답 5단어(「I'll」 은 문장부호를 지워 「ill」 한 단어).
    let e = word_errors("I'll push the fix tonight.", "I'll push the fix to night");
    assert_eq!((e.edits, e.reference_len), (2, 5));
    assert_eq!(word_errors("", "").rate(), None);
}

#[test]
fn an_english_run_marks_tone_and_over_restoration_not_applicable_and_records_wer() {
    let scoring = english_scoring();
    // 매니페스트에 `keep_korean` 이 하나도 없으면 과잉 복원율은 해당 없음이다.
    assert_eq!(
        scoring.applicable,
        Applicable {
            over_restoration: false,
            ..ENGLISH
        }
    );
    for item in &scoring.items {
        // 분류기를 붙였어도 말투 방식 `none` 이면 재지 않는다.
        assert_eq!(item.metrics.tone_retention, None, "{}", item.id);
        assert_eq!(item.metrics.ending_retention, None, "{}", item.id);
        assert!(item.metrics.stt_wer.is_some(), "{}", item.id);
        assert!(item.metrics.final_wer.is_some(), "{}", item.id);
    }
    // en-001: STT 「use effect」(정답 「useEffect」 한 단어) = 치환 1 + 삽입 1, 정답 12단어.
    // en-002: 「to night」 = 2, 정답 5단어. 합: 4 / 17(발화별 비율의 평균이 아니다).
    let summary = Summary::from_items_in(&scoring.items, scoring.applicable);
    let rows = summary.metrics.rows();
    let row = |key: &str| rows.iter().find(|r| r.key == key).unwrap().clone();
    let stt_wer = row("stt_wer");
    assert_eq!((stt_wer.value, stt_wer.items), (Some(4.0 / 17.0), 2));
    assert!(stt_wer.applicable);
    assert_eq!(stt_wer.target, "기록");
    for key in [
        "tone_retention",
        "tone_unpaired",
        "ending_retention",
        "over_restoration",
    ] {
        let r = row(key);
        assert!(!r.applicable, "{key}");
        assert_eq!((r.value, r.items), (None, 0), "{key}");
        assert_eq!(r.format_value(), NOT_APPLICABLE, "{key}");
    }
}

#[test]
fn the_summary_names_the_pack_and_writes_not_applicable_cells() {
    let scoring = english_scoring();
    let summary = RunSummary::from_items_in(&scoring.items, MicFilter::Builtin, scoring.applicable);
    let info = RunInfo {
        run_id: "en-run".to_owned(),
        mode: "score".to_owned(),
        manifest: "packs/en/eval/manifest.yaml".into(),
        input: None,
        split: SplitFilter::Dev,
        mic: MicFilter::Builtin,
        tone_classifier: false,
        skipped: 0,
        missing: Vec::new(),
        pipeline: None,
        language: Some(LanguageInfo {
            id: "en".to_owned(),
            revision: 1,
            source: "file".to_owned(),
            sha256: "ab".repeat(32),
            mixed: Vec::new(),
            suffixes: "none".to_owned(),
            formality: "none".to_owned(),
            stt_language: [("ai_coding".to_owned(), "en".to_owned())].into(),
        }),
    };
    let md = render_summary_md(&info, &summary);
    for line in [
        format!(
            "- 언어 팩: en rev 1 (파일, 가져오지 않음, sha256 {}), 혼용 언어 없음, 붙는 꼴 none, 말투 none",
            "ab".repeat(32)
        ),
        "- STT 언어(프로필별): ai_coding=en".to_owned(),
        "- 말투 등급 유지율·말투 짝 없는 결과 문장·종결 어미 유지율은 이 팩의 말투 방식이 `none` 이라 해당 없음이다."
            .to_owned(),
        "| STT WER | 23.5% | 2 | 기록 |".to_owned(),
        "| 말투 등급 유지율 | 해당 없음 | 0 | 98% 이상 |".to_owned(),
        "| 과잉 복원율 | 해당 없음 | 0 | 0% |".to_owned(),
        "| messenger | 1 | ".to_owned(),
    ] {
        assert!(md.contains(&line), "missing {line:?} in\n{md}");
    }
    // 분류기 없음 문구는 「해당 없음」 문구와 겹쳐 쓰지 않는다.
    assert!(!md.contains("말투 분류기를 붙이지 않아"), "{md}");
    // 범주별 표의 과잉 복원율·말투 칸도 「해당 없음」이다.
    let category = md.lines().find(|l| l.starts_with("| messenger |")).unwrap();
    assert!(
        category.ends_with("| 해당 없음 | 해당 없음 |"),
        "{category}"
    );
}

/// 한국어(팩을 주지 않은 실행, 1단계 그대로)는 WER 을 재지 않고 `items.jsonl` 에 그 칸이 없다. 표의 WER 행은 해당 없음이다.
#[test]
fn a_korean_run_keeps_its_items_without_wer() {
    let manifest = Manifest::parse(
        r#"
version: 1
items:
  - id: ko-001
    category: messenger
    profile: messenger
    split: dev
    audio: { builtin: ko-001.builtin.wav }
    verbatim: "서버 배포했어"
    expected: "서버 배포했어."
    terms: []
    keep_korean: [서버]
"#,
    )
    .unwrap();
    let outputs = parse_stage_outputs(
        r#"{"id":"ko-001","texts":{"stt":"서버 배포했어","replaced":"서버 배포했어","final":"서버 배포했어."}}"#,
    )
    .unwrap();
    let classifier: &dyn ToneClassifier = &CoreToneClassifier;
    let scoring = score_outputs(
        &manifest,
        outputs,
        SplitFilter::Dev,
        MicFilter::Builtin,
        Some(classifier),
    )
    .unwrap();
    assert_eq!(scoring.applicable, Applicable::default());
    let item = &scoring.items[0];
    assert!(item.metrics.tone_retention.is_some());
    assert!(item.metrics.over_restoration.is_some());
    let line = serde_json::to_string(item).unwrap();
    assert!(!line.contains("wer"), "{line}");
    let rows = Summary::from_items_in(&scoring.items, scoring.applicable)
        .metrics
        .rows();
    let wer = rows.iter().find(|r| r.key == "final_wer").unwrap();
    assert_eq!(wer.format_value(), NOT_APPLICABLE);
    let tone = rows.iter().find(|r| r.key == "tone_retention").unwrap();
    assert!(tone.applicable && tone.items == 1);
}
