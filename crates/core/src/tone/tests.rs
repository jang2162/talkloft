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
    let text = "배포했어요. 한번 봐 주세요. 내일 볼게";
    let c = compare(text, text);
    assert_eq!(c.shift, None);
    assert_eq!(c.ending_changes, 0);
    assert_eq!(
        level_retention(text, text),
        LevelRetention {
            same: 3,
            scored: 3,
            unpaired: 0
        }
    );
}

#[test]
fn unknown_only_input_reports_unknown_side() {
    let c = compare("useEffect cleanup", "useEffect cleanup이에요.");
    assert_eq!(
        c.shift.map(|s| s.to_string()).as_deref(),
        Some("unknown→haeyo")
    );
}

fn kept(input: &str, output: &str) -> (usize, usize, usize) {
    let r = level_retention(input, output);
    (r.same, r.scored, r.unpaired)
}

#[test]
fn level_retention_pairs_by_content() {
    // 같은 내용끼리 짝: 해요체 → 합쇼체 한 문장, 해체 그대로 한 문장.
    assert_eq!(kept("고쳤어요. 봐 줘.", "고쳤습니다. 봐 줘."), (1, 2, 0));
    // STT 조각 셋(판단 불가·판단 불가·해요체)을 한 문장으로 합침: 결과 문장은 마지막 조각과 짝이다.
    assert_eq!(
        kept(
            "알림 쪽. 을 끄고 켜면. 앱이 멈춰요.",
            "알림 쪽을 끄고 켜면 앱이 멈춰요."
        ),
        (1, 1, 0)
    );
    // 한 문장을 둘로 나눔: 둘 다 그 입력 문장(해요체)과 짝이다.
    assert_eq!(
        kept(
            "화면이 멈췄어요 다시 봐 주세요",
            "화면이 멈췄어요. 다시 봐 주세요."
        ),
        (2, 2, 0)
    );
    // 나누며 앞 문장에 새 어미를 붙여 말투를 바꿈: 입력 문장(해체)과 짝이라 실패다.
    assert_eq!(
        kept(
            "어제 서버를 배포했고 오늘은 쉬었어.",
            "어제 서버를 배포했습니다. 오늘은 쉬었어."
        ),
        (1, 2, 0)
    );
}

#[test]
fn unpaired_output_is_scored_against_representative_level() {
    // 통째로 다시 쓰며 말투를 바꿈: 겹친 글자가 모자라 짝이 없고, 입력의 대표 등급(해체)과 비교해 실패다.
    assert_eq!(kept("응 됐어.", "네, 완료되었습니다."), (0, 1, 1));
    assert_eq!(
        kept(
            "그거 내가 어제 고쳤어. 확인해 봐.",
            "해당 문제는 전일 수정을 완료하였습니다. 검토 부탁드립니다."
        ),
        (0, 2, 2)
    );
    // 입력에 없던 새 문장도 분모에 든다. 말투가 같으면 유지다.
    assert_eq!(
        kept("서버 배포했어.", "서버 배포했어. 감사합니다."),
        (1, 2, 1)
    );
    assert_eq!(kept("서버 배포했어.", "서버 배포했어. 고마워."), (2, 2, 1));
}

#[test]
fn continuing_fragments_are_skipped() {
    // 「…추가 그리고.」 조각은 연결 말로 끝나 말투 등급이 없다. 그 조각에서 끝나는 결과 문장은 뒤로 가며
    // 처음 문장을 끝맺는 입력 문장(합쇼체)과 짝이다.
    assert_eq!(
        kept(
            "검색 문구를 바꿨고 두 번째는 단추 추가 그리고. 세 번째는 목록 개수 조정했습니다.",
            "검색 문구를 바꿨습니다. 단추를 추가했습니다. 목록 개수를 조정했습니다."
        ),
        (3, 3, 0)
    );
    // 연결 말로 끝난 결과 문장(다음 문장의 일부)은 세지 않는다.
    assert_eq!(
        kept(
            "빌드가 자꾸 타임아웃 상태라서. 기록을 봤더니 캐시 키가 바뀌어 있어요.",
            "빌드가 자꾸 타임 아웃 상태라서. 기록을 봤더니 캐시 키가 바뀌어 있어요."
        ),
        (1, 1, 0)
    );
    // 끝맺는 입력 문장이 없으면 짝이 없고, 대표 등급도 판단 불가다.
    assert_eq!(kept("배포했고.", "배포했습니다."), (0, 1, 1));
}

#[test]
fn is_continuing_reads_connective_endings() {
    for s in [
        "배포했고.",
        "링크 추가 그리고.",
        "있어가지고",
        "상태라서.",
        "저장하며",
        "저장하면",
    ] {
        assert!(is_continuing(s), "{s}");
    }
    for s in [
        "배포했어.",
        "할게.",
        "비슷하게.",
        "했습니다.",
        "목록.",
        "React",
    ] {
        assert!(!is_continuing(s), "{s}");
    }
}

#[test]
fn representative_level_is_the_mode_of_ending_inputs() {
    use ToneLevel::*;
    let tones = |levels: &[ToneLevel]| -> Vec<SentenceTone> {
        levels
            .iter()
            .map(|&level| SentenceTone {
                level,
                ending: None,
            })
            .collect()
    };
    assert_eq!(
        representative_level(&tones(&[Hae, Unknown, Hae, Hapsyo]), &[true; 4]),
        Hae
    );
    // 같은 수면 마지막에 나온 쪽.
    assert_eq!(
        representative_level(&tones(&[Hapsyo, Hae]), &[true, true]),
        Hae
    );
    // 연결 말로 끝난 조각은 세지 않는다.
    assert_eq!(
        representative_level(&tones(&[Hae, Hae, Haeyo]), &[false, false, true]),
        Haeyo
    );
    assert_eq!(representative_level(&[], &[]), Unknown);
}

#[test]
fn align_sentences_pairs_by_content() {
    // 합치기: 결과 문장의 내용이 끝나는 입력 조각과 짝.
    assert_eq!(
        align_sentences(
            &["동기화 쪽.", "을 수정하면.", "로딩이 걸려요."],
            &["알림 쪽을 끄고 켜면 앱이 멈춰요."]
        ),
        [Some(2)]
    );
    // 나누기: 나뉜 결과 문장 둘 다 같은 입력 문장과 짝.
    assert_eq!(
        align_sentences(
            &["화면이 멈췄어요 다시 봐 주세요"],
            &["에러가 났어요.", "확인해 주세요."]
        ),
        [Some(0), Some(0)]
    );
    // 경계가 어긋남: 입력 「A B. C」 → 결과 「A. B C」.
    assert_eq!(
        align_sentences(
            &["화면을 고쳤고 서버도 바꿨어.", "배포는 내일."],
            &["화면을 고쳤어.", "서버도 바꿨고 배포는 내일."]
        ),
        [Some(0), Some(1)]
    );
    // 새 문장과 빠진 입력 문장: 「음.」 은 짝이 없고, 「감사합니다.」 는 겹치는 글자가 없다.
    assert_eq!(
        align_sentences(
            &["음.", "서버 배포했어."],
            &["서버 배포했어.", "감사합니다."]
        ),
        [Some(1), None]
    );
    // 겹친 글자가 결과 문장 내용의 1/3 에 못 미치면 짝짓지 않는다: 「배포」 2자 / 15자.
    assert_eq!(
        align_sentences(&["서버 배포."], &["배포 일정을 다시 알려 드리겠습니다."]),
        [None]
    );
    // 대소문자·띄어쓰기·문장부호는 보지 않는다.
    assert_eq!(align_sentences(&["React 써"], &["react, 써."]), [Some(0)]);
    assert_eq!(align_sentences(&[], &["새 문장."]), [None]);
    assert_eq!(
        align_sentences(&["입력만."], &[]),
        Vec::<Option<usize>>::new()
    );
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

// --- 언어 팩의 말투 방식(D-76 `text.formality`) ---

#[test]
fn formality_method_none_sees_no_levels_and_no_shift() {
    use talkloft_config::packs::FormalityMethod;
    let input = "그거 내가 고쳤거든. 확인해 봐";
    let output = "그거 제가 고쳤습니다. 확인해 주세요.";
    let ko = compare_with(FormalityMethod::KoSpeechLevels, input, output);
    assert_eq!(ko, compare(input, output));
    assert!(ko.shift.is_some());

    let none = compare_with(FormalityMethod::None, input, output);
    assert_eq!(none.input.len(), 2);
    assert!(
        none.input
            .iter()
            .chain(&none.output)
            .all(|t| t.level == ToneLevel::Unknown && t.ending.is_none())
    );
    assert_eq!(none.shift, None);
    assert_eq!(none.ending_changes, 0);
    assert_eq!(
        analyze_with(FormalityMethod::KoSpeechLevels, input),
        analyze(input)
    );
}
