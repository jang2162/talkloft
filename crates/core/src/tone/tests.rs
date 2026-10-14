use super::*;

fn level(s: &str) -> ToneLevel {
    classify_sentence(s).level
}

fn ending(s: &str) -> Option<String> {
    classify_sentence(s).ending.map(|e| e.expose().clone())
}

#[test]
fn levels_from_design_examples() {
    // playground.md 「말투 변화 감지」: 합쇼체(-습니다, -습니까), 해요체(-요), 해체(-어/-아/-지/-거든)
    assert_eq!(level("고쳤습니다."), ToneLevel::Hapsyo);
    assert_eq!(level("확인했습니까?"), ToneLevel::Hapsyo);
    assert_eq!(level("이걸로 합니다"), ToneLevel::Hapsyo);
    assert_eq!(level("확인해 주십시오."), ToneLevel::Hapsyo);
    assert_eq!(level("고쳤거든요."), ToneLevel::Haeyo);
    assert_eq!(level("확인해 주세요"), ToneLevel::Haeyo);
    assert_eq!(level("그렇죠?"), ToneLevel::Haeyo);
    assert_eq!(level("아 그거 내가 어제 고쳤거든"), ToneLevel::Hae);
    assert_eq!(level("확인해 봐."), ToneLevel::Hae);
    assert_eq!(level("그렇지"), ToneLevel::Hae);
    assert_eq!(level("알아"), ToneLevel::Hae);
    assert_eq!(level("고쳤어"), ToneLevel::Hae);
    assert_eq!(level("그거 내가 했잖아"), ToneLevel::Hae);
    assert_eq!(level("오늘 배포했다"), ToneLevel::Hae);
}

#[test]
fn unknown_when_no_korean_ending() {
    assert_eq!(level("useEffect"), ToneLevel::Unknown);
    assert_eq!(level("React 18"), ToneLevel::Unknown);
    assert_eq!(level("확인 완료"), ToneLevel::Unknown);
    assert_eq!(level(""), ToneLevel::Unknown);
    assert_eq!(ending("useEffect"), None);
}

#[test]
fn trailing_symbols_and_laughter_are_ignored() {
    assert_eq!(level("좋아요 ㅋㅋ"), ToneLevel::Haeyo);
    assert_eq!(level("됐어!!!"), ToneLevel::Hae);
    assert_eq!(level("\"그렇습니다\""), ToneLevel::Hapsyo);
    assert_eq!(level("맞아요~"), ToneLevel::Haeyo);
}

#[test]
fn endings() {
    assert_eq!(ending("고쳤거든요").as_deref(), Some("거든요"));
    assert_eq!(ending("고쳤어요").as_deref(), Some("어요"));
    assert_eq!(ending("고쳤습니다").as_deref(), Some("습니다"));
    assert_eq!(ending("고쳤거든").as_deref(), Some("거든"));
    assert_eq!(ending("확인해 봐").as_deref(), Some("봐"));
}

#[test]
fn sentences_split_on_terminal_punctuation_and_newlines() {
    let tones = analyze("고쳤거든요. 확인해 주세요?\n그리고 배포했어! 끝");
    let levels: Vec<_> = tones.iter().map(|t| t.level).collect();
    assert_eq!(
        levels,
        [
            ToneLevel::Haeyo,
            ToneLevel::Haeyo,
            ToneLevel::Hae,
            ToneLevel::Unknown
        ]
    );
}

#[test]
fn shift_haeyo_to_hapsyo() {
    let c = compare("고쳤거든요. 확인해 주세요.", "고쳤습니다. 확인해 주십시오.");
    assert_eq!(
        c.shift.map(|s| s.to_string()).as_deref(),
        Some("haeyo→hapsyo")
    );
    assert_eq!(c.ending_changes, 2);
}

#[test]
fn shift_banmal_to_jondaemal() {
    let c = compare("그거 내가 고쳤어", "그거 제가 고쳤어요.");
    assert_eq!(c.shift.map(|s| s.to_string()).as_deref(), Some("hae→haeyo"));
    assert_eq!(c.ending_changes, 1);
}

#[test]
fn punctuation_only_cleanup_is_not_a_shift() {
    // playground.md 의 예시 쌍. LLM 이 문장을 나눠도 등급 비율은 같다.
    let c = compare(
        "아 그거 내가 어제 고쳤거든 음 확인해 봐",
        "아 그거 내가 어제 고쳤거든. 확인해 봐.",
    );
    assert_eq!(c.shift, None);
    assert_eq!(c.ending_changes, 0);
}

#[test]
fn same_level_but_different_ending_counts_as_ending_change() {
    // "~거든요" → "~요": 등급은 같아도 말맛이 바뀐 경우.
    let c = compare("어제 고쳤거든요", "어제 고쳤어요.");
    assert_eq!(c.shift, None);
    assert_eq!(c.ending_changes, 1);
}

#[test]
fn identical_text_has_no_change() {
    let text = "배포했[redacted] 내일 볼게";
    let c = compare(text, text);
    assert_eq!(c.shift, None);
    assert_eq!(c.ending_changes, 0);
    assert_eq!(c.level_matches(), (3, 3));
}

#[test]
fn unknown_only_input_reports_unknown_side() {
    let c = compare("useEffect cleanup", "useEffect cleanup이에요.");
    assert_eq!(
        c.shift.map(|s| s.to_string()).as_deref(),
        Some("unknown→haeyo")
    );
}

#[test]
fn level_matches_pairs_sentences_in_order() {
    let c = compare("고쳤어요. 봐 줘.", "고쳤습니다. 봐 줘.");
    assert_eq!(c.level_matches(), (1, 2));
}

/// 문장 끝 음절도 받아쓴 내용이다(규칙 3). `Debug` 로 나가면 안 된다.
#[test]
fn debug_does_not_leak_sentence_endings() {
    let c = compare("내 비밀번호는 호랑이요", "내 비밀번호는 호랑이입니다.");
    let noun = classify_sentence("오늘 점심은 사과");
    for out in [format!("{c:?}"), format!("{noun:?}")] {
        assert!(!out.contains("이요"), "{out}");
        assert!(!out.contains("니다"), "{out}");
        assert!(!out.contains("과\""), "{out}");
        assert!(out.contains("redacted"), "{out}");
    }
    // 비교에는 여전히 쓸 수 있다.
    assert_eq!(
        c.input[0].ending.as_ref().map(|e| e.expose().as_str()),
        Some("이요")
    );
}
