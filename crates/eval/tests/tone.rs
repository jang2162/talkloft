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
    // 입력 1문장(해체) 대 결과 2문장(해체·해체): 두 결과 문장 모두 그 입력 문장과 짝, 같음 2.
    assert_eq!(kept.tone_retention, Some(Ratio::new(2, 2)));
    // 어미 {거든, 봐} 대 {거든, 봐}.
    assert_eq!(kept.ending_retention, Some(Ratio::new(2, 2)));

    let shifted = &scoring.items[1].metrics;
    // 해요체 2문장 → 합쇼체 2문장.
    assert_eq!(shifted.tone_retention, Some(Ratio::new(0, 2)));
    // 어미 {거든요, 세요} 대 {습니다, 십시오}.
    assert_eq!(shifted.ending_retention, Some(Ratio::new(0, 2)));

    let summary = RunSummary::from_items(&scoring.items, MicFilter::Builtin);
    let m = &summary.mics.values().next().unwrap().metrics;
    // (2 + 0) / (2 + 2)
    assert_eq!(m.tone_retention.value, Ratio::new(2, 4));
    assert_eq!(m.ending_retention.value, Ratio::new(2, 4));
}

// 말투 등급 유지율의 짝 짓기(evaluation.md 「지표」): 결과 문장마다 내용이 끝나는 입력 문장과 짝짓는다.
// 입력 문장은 평가에서 걸린 꼴(조각 합침·연결 말·목록 나누기)을 본떠 새로 지은 문장이다(D-83 — 실제 발화를 쓰지 않는다).
fn tone_retention_of(replaced: &str, final_text: &str) -> Option<Ratio> {
    tone_metrics(replaced, final_text).tone_retention
}

fn tone_unpaired_of(replaced: &str, final_text: &str) -> Option<Ratio> {
    tone_metrics(replaced, final_text).tone_unpaired
}

fn tone_metrics(replaced: &str, final_text: &str) -> talkloft_eval::ItemMetrics {
    let manifest = Manifest::parse(
        "\
version: 1
items:
  - id: t
    category: document
    profile: document
    split: dev
    audio: { builtin: t.builtin.wav }
",
    )
    .unwrap();
    let line = serde_json::json!({"id": "t", "texts": {"replaced": replaced, "final": final_text}});
    let mut scoring = score_outputs(
        &manifest,
        parse_stage_outputs(&line.to_string()).unwrap(),
        SplitFilter::Dev,
        MicFilter::Builtin,
        Some(&CoreToneClassifier),
    )
    .unwrap();
    scoring.items.remove(0).metrics
}

#[test]
fn merged_stt_fragments_keep_tone() {
    // STT 조각 셋(판단 불가·판단 불가·해요체)을 한 문장으로 합침. 결과 문장의 내용은 「멈춰 버려요」에서
    // 끝나므로 그 조각과 짝짓는다. 순서대로 짝지으면 판단 불가 ↔ 해요체, 판단 불가 ↔ 합쇼체로 0/2 였다.
    assert_eq!(
        tone_retention_of(
            "알림 설정에서 소리 쪽. 을 끄고 다시 설정하면은. 앱이 멈춰 버려요. 알림 소리가 다시 나오지 않습니다.",
            "알림 설정에서 소리 쪽을 끄고 다시 설정하면 앱이 멈춰 버려요. 알림 소리가 다시 나오지 않습니다.",
        ),
        Some(Ratio::new(2, 2))
    );
    // 말을 고친 조각(「봤더니.」)이 빠지고 뒤 조각과 합쳐짐. 순서대로면 해체 ↔ 해요체로 1/2 였다.
    // 「…상태라서.」 는 연결 말로 끝난 결과 문장이라 세지 않는다.
    assert_eq!(
        tone_retention_of(
            "빌드가 자꾸 타임아웃 상태라서. 기록을 봤더니. 러너 기록으로 봤더니 캐시 키가 바뀌어 있어요.",
            "빌드가 자꾸 timeout 상태라서. runner 기록으로 봤더니 캐시 키가 바뀌어 있어요.",
        ),
        Some(Ratio::new(1, 1))
    );
    // 연결 말로 끝난 STT 조각(「…추가 그리고.」)에서 끝나는 결과 문장은 다음 끝맺는 조각(합쇼체)과 짝이다.
    // PR 설명을 목록으로 나누는 꼴이다. 순서대로면 2/4 였다.
    assert_eq!(
        tone_retention_of(
            "이번 PR 에서 고친 것은 세 가지입니다. 하나는. 검색 창 자리 표시 글을 바꿨고 두 번째는 정렬 단추 추가 그리고. 세 번째는 목록 기본 개수 조정했습니다.",
            "이번 PR 에서 고친 것은 세 가지입니다.\n- 검색 창 자리 표시 글을 바꿨습니다.\n- 정렬 단추를 추가했습니다.\n- 목록 기본 개수를 조정했습니다.",
        ),
        Some(Ratio::new(4, 4))
    );
}

#[test]
fn split_sentence_keeps_tone() {
    // 문장부호 없는 한 문장을 둘로 나눔. 두 결과 문장 모두 그 입력 문장(해요체)과 짝짓는다.
    assert_eq!(
        tone_retention_of(
            "어제 올린 판에서 화면이 하얗게 나와요 한번 봐 주세요",
            "어제 올린 판에서 화면이 하얗게 나와요. 한번 봐 주세요.",
        ),
        Some(Ratio::new(2, 2))
    );
}

#[test]
fn real_shift_fails_even_when_sentences_merge() {
    // 반말 → 합쇼체. 조각이 합쳐져도 각 결과 문장이 짝인 입력 문장(해체)과 등급이 달라 실패다.
    assert_eq!(
        tone_retention_of(
            "이번 주에는 지도 기능 정리를 오래 했는데. 우선. 길 찾기 화면을 새로 만들었어.",
            "이번 주에는 지도 기능 정리를 오래 했습니다. 우선 길 찾기 화면을 새로 만들었습니다.",
        ),
        Some(Ratio::new(0, 2))
    );
    // 한 문장을 나누며 앞 문장에 새 어미를 붙임: 「배포했고」 → 「배포했습니다」. 입력 문장은 해체다.
    assert_eq!(
        tone_retention_of(
            "어제 서버를 배포했고 오늘은 쉬었어.",
            "어제 서버를 배포했습니다. 오늘은 쉬었어.",
        ),
        Some(Ratio::new(1, 2))
    );
}

#[test]
fn rewritten_sentence_is_scored_against_representative_level() {
    // 통째로 다시 쓰며 반말 → 합쇼체: 짝이 없어도 분모에 들고, 입력의 대표 등급(해체)과 달라 실패다.
    assert_eq!(
        tone_retention_of("응 됐어.", "네, 완료되었습니다."),
        Some(Ratio::new(0, 1))
    );
    assert_eq!(
        tone_unpaired_of("응 됐어.", "네, 완료되었습니다."),
        Some(Ratio::new(1, 1))
    );
    // 입력에 없던 새 문장도 대표 등급과 비교한다.
    assert_eq!(
        tone_retention_of("서버 배포했어.", "서버 배포했어. 감사합니다."),
        Some(Ratio::new(1, 2))
    );
    assert_eq!(
        tone_unpaired_of("서버 배포했어.", "서버 배포했어. 감사합니다."),
        Some(Ratio::new(1, 2))
    );
}
