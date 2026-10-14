//! core 말투 분류기 연결 시험. 문장은 playground.md 「말투 변화 감지」 와 core 시험의 설계 예시다.

use talkloft_eval::{
    CoreToneClassifier, Manifest, MicFilter, Ratio, RunSummary, SplitFilter, parse_stage_outputs,
    score_outputs,
};

const MANIFEST: &str = "\
version: 1
items:
  - id: tone-001
    category: messenger
    profile: messenger
    split: dev
    audio: { builtin: tone-001.builtin.wav }
    expected: 아 그거 내가 어제 고쳤거든. 확인해 봐.
  - id: tone-002
    category: document
    profile: document
    split: dev
    audio: { builtin: tone-002.builtin.wav }
    expected: 고쳤거든요. 확인해 주세요.
";

// tone-001: LLM 이 문장부호만 넣어 문장을 둘로 나눔(변화 아님).
// tone-002: 해요체 → 합쇼체(haeyo→hapsyo, 「~거든요」가 「~습니다」로).
const OUTPUTS: &str = r#"
{"id":"tone-001","texts":{"replaced":"아 그거 내가 어제 고쳤거든 음 확인해 봐","final":"아 그거 내가 어제 고쳤거든. 확인해 봐."}}
{"id":"tone-002","texts":{"replaced":"고쳤거든요. 확인해 주세요.","final":"고쳤습니다. 확인해 주십시오."}}
"#;

#[test]
fn core_classifier_measures_tone_retention() {
    let manifest = Manifest::parse(MANIFEST).unwrap();
    let scoring = score_outputs(
        &manifest,
        parse_stage_outputs(OUTPUTS).unwrap(),
        SplitFilter::Dev,
        MicFilter::Builtin,
        Some(&CoreToneClassifier),
    )
    .unwrap();
    let kept = &scoring.items[0].metrics;
    // 입력 1문장(해체) 대 결과 2문장(해체·해체): 짝 1, 같음 1.
    assert_eq!(kept.tone_retention, Some(Ratio::new(1, 1)));
    // 어미 {거든, 봐} 대 {거든, 봐}.
    assert_eq!(kept.ending_retention, Some(Ratio::new(2, 2)));

    let shifted = &scoring.items[1].metrics;
    // 해요체 2문장 → 합쇼체 2문장.
    assert_eq!(shifted.tone_retention, Some(Ratio::new(0, 2)));
    // 어미 {거든요, 세요} 대 {습니다, 십시오}.
    assert_eq!(shifted.ending_retention, Some(Ratio::new(0, 2)));

    let summary = RunSummary::from_items(&scoring.items, MicFilter::Builtin);
    let m = &summary.mics.values().next().unwrap().metrics;
    // (1 + 0) / (1 + 2)
    assert_eq!(m.tone_retention.value, Ratio::new(1, 3));
    assert_eq!(m.ending_retention.value, Ratio::new(2, 4));
}
