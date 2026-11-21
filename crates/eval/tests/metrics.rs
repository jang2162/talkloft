//! 지표 함수 시험. 기대값은 손으로 계산했고, 계산 과정을 시험마다 적는다.

use talkloft_core::Sensitive;
use talkloft_eval::{
    CharErrors, Ratio, SentencePair, SentencePairing, SentenceTone, ToneComparison, ToneLevel,
    char_errors, ending_retention, normalize_for_cer, over_restoration, percentile, term_accuracy,
    tone_retention,
};

#[test]
fn normalize_removes_punctuation_whitespace_and_case() {
    assert_eq!(
        normalize_for_cer("음 그 React에서, useEffect 의존성 배열!"),
        "음그react에서useeffect의존성배열"
    );
    // 기호(S 범주: +)는 남고 문장부호(P 범주: / .)는 지운다.
    assert_eq!(normalize_for_cer("C++ / Next.js"), "c++nextjs");
    // 전각·CJK 문장부호와 줄바꿈·탭도 지운다.
    assert_eq!(normalize_for_cer("「안녕」…\n\t됐어?"), "안녕됐어");
    assert_eq!(normalize_for_cer("  \n "), "");
    assert_eq!(normalize_for_cer(""), "");
}

#[test]
fn normalize_composes_nfd_hangul() {
    // macOS 파일 이름 등에서 오는 NFD(자모 분리) 한글: ㅎ+ㅏ+ㄴ, ㄱ+ㅡ+ㄹ
    let nfd = "\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF}";
    assert_eq!(normalize_for_cer(nfd), "한글");
    assert_eq!(char_errors("한글", nfd), CharErrors::new(0, 2));
}

#[test]
fn cer_counts_edits_after_normalization() {
    // 정규화: "react에서useeffect"(16자) 대 "리액트에서useeffect"(14자).
    // react(5) → 리액트(3): 치환 3 + 삭제 2 = 5.
    let e = char_errors("React에서 useEffect", "리액트에서 useEffect");
    assert_eq!(e, CharErrors::new(5, 16));
    assert_eq!(e.rate(), Some(5.0 / 16.0));

    // 띄어쓰기·문장부호·대소문자 차이만 있으면 오류 0.
    assert_eq!(
        char_errors("React 에서, 됐어.", "react에서 됐어"),
        CharErrors::new(0, 9)
    );

    // "음그" 대 "음어그": 삽입 1 → 1/2.
    let e = char_errors("음 그", "음 어 그");
    assert_eq!(e, CharErrors::new(1, 2));
    assert_eq!(e.rate(), Some(0.5));
}

#[test]
fn cer_with_empty_strings() {
    assert_eq!(char_errors("", ""), CharErrors::new(0, 0));
    assert_eq!(char_errors("", "").rate(), None);
    // 정답이 비었는데 무언가 나왔다(환각): 오류 수는 세고 비율은 정의하지 않는다.
    assert_eq!(char_errors("", "abc"), CharErrors::new(3, 0));
    assert_eq!(char_errors("", "abc").rate(), None);
    // 문장부호만 있는 정답은 빈 정답이다.
    assert_eq!(char_errors("?!", "").rate(), None);
    assert_eq!(char_errors("abc", ""), CharErrors::new(3, 3));
    assert_eq!(char_errors("abc", "").rate(), Some(1.0));
}

#[test]
fn cer_sums_over_items() {
    // 발화별 비율의 평균이 아니라 오류 수 합 / 정답 글자 수 합.
    let total = CharErrors::new(1, 2) + CharErrors::new(1, 8);
    assert_eq!(total, CharErrors::new(2, 10));
    assert_eq!(total.rate(), Some(0.2));
}

fn terms(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn term_accuracy_is_case_sensitive_with_ascii_boundaries() {
    let t = terms(&["React", "useEffect"]);
    assert_eq!(
        term_accuracy("음 그 React에서 useEffect 의존성", &t),
        Ratio::new(2, 2)
    );
    // 대소문자가 틀리면 못 맞힌 것이다.
    assert_eq!(term_accuracy("react에서 UseEffect", &t), Ratio::new(0, 2));
    // 더 긴 영어 낱말의 일부는 맞힌 것이 아니다. 한글 조사는 바로 붙어도 된다.
    assert_eq!(
        term_accuracy("ReactNative랑 useEffects", &t),
        Ratio::new(0, 2)
    );
    assert_eq!(
        term_accuracy(
            "Next.js App Router에서 서버 액션",
            &terms(&["Next.js", "App Router", "Server Action"])
        ),
        Ratio::new(2, 3)
    );
    assert_eq!(
        term_accuracy(
            "@Transactional이 CI/CD가",
            &terms(&["@Transactional", "CI"])
        ),
        Ratio::new(2, 2)
    );
}

#[test]
fn term_accuracy_edge_cases() {
    assert_eq!(term_accuracy("아무거나", &[]), Ratio::new(0, 0));
    assert_eq!(term_accuracy("아무거나", &[]).rate(), None);
    assert_eq!(term_accuracy("", &terms(&["React"])), Ratio::new(0, 1));
    assert_eq!(term_accuracy("", &terms(&["React"])).rate(), Some(0.0));
    // 뒤쪽 출현이 경계를 지키면 맞힌 것이다.
    assert_eq!(
        term_accuracy("ReactNative 말고 React", &terms(&["React"])),
        Ratio::new(1, 1)
    );
}

#[test]
fn over_restoration_counts_missing_korean_words() {
    let keep = terms(&["서버", "로그인"]);
    assert_eq!(
        over_restoration("서버에 로그인이 안 돼", &keep),
        Ratio::new(0, 2)
    );
    assert_eq!(
        over_restoration("server에 로그인이 안 돼", &keep),
        Ratio::new(1, 2)
    );
    assert_eq!(over_restoration("", &terms(&["데이터"])), Ratio::new(1, 1));
    assert_eq!(over_restoration("아무거나", &[]), Ratio::new(0, 0));
    // NFD 로 들어온 결과도 같은 글자로 본다. 서 = ㅅ+ㅓ, 버 = ㅂ+ㅓ
    let nfd = "\u{1109}\u{1165}\u{1107}\u{1165}에";
    assert_eq!(over_restoration(nfd, &terms(&["서버"])), Ratio::new(0, 1));
}

fn tone(level: ToneLevel, ending: Option<&str>) -> SentenceTone {
    SentenceTone {
        level,
        ending: ending.map(Sensitive::from),
    }
}

fn levels(input: &[ToneLevel], output: &[ToneLevel]) -> ToneComparison {
    ToneComparison {
        input: input.iter().map(|&l| tone(l, None)).collect(),
        output: output.iter().map(|&l| tone(l, None)).collect(),
        shift: None,
        ending_changes: 0,
    }
}

#[test]
fn tone_retention_scores_paired_and_unpaired_output_sentences() {
    use SentencePair::*;
    use ToneLevel::*;
    let pairing = |output: Vec<SentencePair>, inputs: usize| SentencePairing {
        output,
        ending_inputs: vec![true; inputs],
    };
    // 짝: 결과 문장마다 짝인 입력 문장과 비교. 짝 없음: 입력의 대표 등급(해요체)과 비교하고 따로 센다.
    // 조각: 세지 않는다.
    assert_eq!(
        tone_retention(
            &levels(&[Haeyo, Haeyo], &[Haeyo, Hapsyo, Hapsyo, Hae]),
            &pairing(vec![Input(0), Input(1), Unpaired, Fragment], 2)
        ),
        (Ratio::new(1, 3), Ratio::new(1, 3))
    );
    assert_eq!(
        tone_retention(&levels(&[Unknown], &[Unknown]), &pairing(vec![Input(0)], 1)),
        (Ratio::new(1, 1), Ratio::new(0, 1))
    );
    let (kept, unpaired) = tone_retention(&levels(&[], &[]), &pairing(vec![], 0));
    assert_eq!((kept.rate(), unpaired.rate()), (None, None));
}

fn endings(input: &[Option<&str>], output: &[Option<&str>]) -> ToneComparison {
    ToneComparison {
        input: input.iter().map(|&e| tone(ToneLevel::Unknown, e)).collect(),
        output: output
            .iter()
            .map(|&e| tone(ToneLevel::Unknown, e))
            .collect(),
        shift: None,
        ending_changes: 0,
    }
}

#[test]
fn ending_retention_compares_ending_distributions() {
    // {거든요, 어} 대 {요, 어}: 겹침 1, 큰 쪽 2 → 1/2.
    assert_eq!(
        ending_retention(&endings(
            &[Some("거든요"), Some("어")],
            &[Some("요"), Some("어")]
        )),
        Ratio::new(1, 2)
    );
    // 어미를 못 찾은 문장은 뺀다.
    assert_eq!(
        ending_retention(&endings(&[Some("어"), None], &[Some("어")])),
        Ratio::new(1, 1)
    );
    assert_eq!(ending_retention(&endings(&[], &[])).rate(), None);
}

#[test]
fn ratio_sums_over_items() {
    let total = Ratio::new(1, 2) + Ratio::new(2, 2) + Ratio::new(0, 0);
    assert_eq!(total, Ratio::new(3, 4));
    assert_eq!(total.rate(), Some(0.75));
}

#[test]
fn percentile_uses_nearest_rank() {
    let values = [400, 100, 1000, 300, 200];
    // 정렬 [100 200 300 400 1000]. p50: ceil(0.5×5)=3번째 → 300, p90: ceil(0.9×5)=5번째 → 1000.
    assert_eq!(percentile(&values, 50), Some(300));
    assert_eq!(percentile(&values, 90), Some(1000));
    assert_eq!(percentile(&[7], 50), Some(7));
    assert_eq!(percentile(&[7], 90), Some(7));
    assert_eq!(percentile(&[], 50), None);
}
