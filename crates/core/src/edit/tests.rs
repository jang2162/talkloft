use super::*;

fn utf16(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).unwrap()
}

/// `▓…▓` 로 선택을, `|` 로 선택 없는 커서를 적은 글. 선택이 있으면 커서는 그 끝이다.
pub(crate) fn target(marked: &str) -> EditTarget {
    let mut parts = marked.split(['▓', '|']);
    let before = parts.next().unwrap();
    let middle = parts.next().unwrap_or_default();
    match parts.next() {
        Some(after) => {
            let from = utf16(before);
            let to = from + utf16(middle);
            EditTarget::new(
                format!("{before}{middle}{after}").into(),
                Utf16Range { from, to },
                to,
            )
        }
        None => {
            let at = utf16(before);
            let cursor = Utf16Range { from: at, to: at };
            EditTarget::new(format!("{before}{middle}").into(), cursor, at)
        }
    }
    .expect("positions on character boundaries")
}

/// `content` 를 그 목적의 자리에 넣은 글 전체.
pub(crate) fn applied(target: &EditTarget, purpose: EditPurpose, insert: &str) -> String {
    let mut text = target.text().expose().clone();
    let bytes = target
        .range(purpose)
        .expect("a range for the purpose")
        .to_bytes(&text)
        .expect("a range inside the text");
    text.replace_range(bytes, insert);
    text
}

fn spaced(marked: &str, purpose: EditPurpose, content: &str) -> String {
    let target = target(marked);
    let insert = target.spaced(purpose, content);
    applied(&target, purpose, insert.expose())
}

#[test]
fn utf16_positions_map_across_hangul_emoji_and_newlines() {
    // 가(1) 👨‍👩‍👧(2+1+2+1+2=8) \n(1) b(1) 😀(2)
    let text = "가👨‍👩‍👧\nb😀";
    for (from, to, expected) in [
        (0, 0, ""),
        (0, 1, "가"),
        (1, 9, "👨‍👩‍👧"),
        (9, 10, "\n"),
        (10, 11, "b"),
        (11, 13, "😀"),
        (0, 13, text),
        (13, 13, ""),
    ] {
        let bytes = Utf16Range { from, to }.to_bytes(text).unwrap();
        assert_eq!(&text[bytes], expected, "{from}..{to}");
    }
    assert_eq!(Utf16Range { from: 0, to: 0 }.to_bytes(""), Some(0..0));
}

#[test]
fn a_position_inside_a_surrogate_pair_is_rejected() {
    let text = "a😀b";
    for (from, to) in [(0, 2), (2, 3), (2, 2), (0, 5), (5, 5), (3, 1)] {
        assert_eq!(Utf16Range { from, to }.to_bytes(text), None, "{from}..{to}");
    }
    let at = |p| Utf16Range { from: p, to: p };
    assert!(EditTarget::new(text.into(), at(1), 1).is_some());
    assert!(EditTarget::new(text.into(), at(2), 1).is_none());
    assert!(EditTarget::new(text.into(), at(1), 2).is_none());
    assert!(EditTarget::new(text.into(), at(1), 9).is_none());
}

#[test]
fn selection_purposes_need_a_selection() {
    let without = target("회의 자료|를 보내 줘");
    let with = target("회의 ▓자료▓를 보내 줘");
    for purpose in [EditPurpose::Selection, EditPurpose::Respeak] {
        assert_eq!(without.range(purpose), None);
        assert_eq!(with.range(purpose), Some(Utf16Range { from: 3, to: 5 }));
    }
    for target in [&without, &with] {
        assert_eq!(
            target.range(EditPurpose::All),
            Some(Utf16Range { from: 0, to: 11 })
        );
    }
    for (purpose, instruction, name) in [
        (EditPurpose::All, true, "edit_all"),
        (EditPurpose::Selection, true, "edit_selection"),
        (EditPurpose::Respeak, false, "respeak"),
        (EditPurpose::Append, false, "append"),
    ] {
        assert_eq!(purpose.is_instruction(), instruction);
        assert_eq!(purpose.as_str(), name);
    }
}

#[test]
fn append_goes_to_the_cursor() {
    let cursor = target("가나😀|다");
    assert_eq!(
        cursor.range(EditPurpose::Append),
        Some(Utf16Range { from: 4, to: 4 })
    );
    // 선택이 있어도 지우지 않고 커서 자리에 끼운다.
    let with = target("가 ▓나▓ 다");
    assert_eq!(
        with.range(EditPurpose::Append),
        Some(Utf16Range { from: 3, to: 3 })
    );
}

#[test]
fn content_is_spaced_from_its_neighbours() {
    for (marked, content, expected) in [
        // 앞뒤가 글자
        ("회의|자료", "내일", "회의 내일 자료"),
        ("v2|beta", "1", "v2 1 beta"),
        // 이미 띄어져 있다
        ("회의 | 자료", "내일", "회의 내일 자료"),
        ("회의 |자료", " 내일\n", "회의 내일 자료"),
        // 앞이 문장 부호
        ("보내 줘.|", "그리고 내일", "보내 줘. 그리고 내일"),
        ("보내 줘.|", "(참고)", "보내 줘. (참고)"),
        ("첫째,|", "둘째", "첫째, 둘째"),
        // 뒤가 문장 부호·닫는 괄호
        ("회의|.", "자료", "회의 자료."),
        ("(회의|)", "자료", "(회의 자료)"),
        ("“회의|”", "자료", "“회의 자료”"),
        ("정말.|)", "그래", "정말. 그래)"),
        ("(회의|)", "끝.", "(회의 끝.)"),
        ("회의|…", "정말!", "회의 정말!…"),
        // 여는 괄호 뒤
        ("(|)", "회의", "(회의)"),
        // 줄 처음과 끝
        (
            "첫 줄.\n|\n셋째 줄",
            "둘째 줄.",
            "첫 줄.\n둘째 줄.\n셋째 줄",
        ),
        ("첫 줄\n|", "둘째 줄", "첫 줄\n둘째 줄"),
        // 빈 글, 글 처음과 끝
        ("|", "처음 하는 말", "처음 하는 말"),
        ("|회의", "내일", "내일 회의"),
        ("회의|", "내일", "회의 내일"),
        // 이모지 옆은 건드리지 않는다
        ("좋아요😀|", "내일", "좋아요😀내일"),
    ] {
        assert_eq!(
            spaced(marked, EditPurpose::Append, content),
            expected,
            "{marked:?} + {content:?}"
        );
    }
}

/// 조사가 붙은 선택, 소수점 뒤, 끝에 줄바꿈이 든 한 줄 선택. 새 공백을 넣지 않고 선택 안의 앞뒤 공백만 되살린다.
#[test]
fn replacing_a_selection_keeps_its_seams() {
    for purpose in [EditPurpose::Respeak, EditPurpose::Selection] {
        for (marked, content, expected) in [
            ("▓테스트 코드▓도 추가해", "단위 시험", "단위 시험도 추가해"),
            ("원주율은 3.▓14▓다", "15", "원주율은 3.15다"),
            (
                "첫 줄\n▓둘째 줄\n▓셋째 줄",
                "새 줄",
                "첫 줄\n새 줄\n셋째 줄",
            ),
            // 붙어 있지 않던 자리는 그대로 띄어져 있고, 답의 공백과 겹치지 않는다.
            ("회의▓ 자료 ▓보내", " 문서 ", "회의 문서 보내"),
            ("회의 ▓자료▓ 보내", "\n문서\n", "회의 문서 보내"),
            ("if x:\n▓    foo()▓\n", "bar()", "if x:\n    bar()\n"),
            ("▓😀\n▓끝", "🎉", "🎉\n끝"),
            ("▓모두▓", "전부", "전부"),
        ] {
            assert_eq!(
                spaced(marked, purpose, content),
                expected,
                "{purpose:?} {marked:?}"
            );
        }
    }
}

/// 되살릴 낱말이 없는 선택(공백뿐)은 커서에 추가와 같은 규칙으로 띄운다.
#[test]
fn a_blank_selection_is_spaced_like_an_insertion() {
    for purpose in [EditPurpose::Respeak, EditPurpose::Selection] {
        assert_eq!(spaced("회의▓ ▓자료", purpose, "내일"), "회의 내일 자료");
    }
}

#[test]
fn blank_content_stays_empty() {
    let target = target("회의▓ 자료 ▓보내");
    for purpose in [
        EditPurpose::All,
        EditPurpose::Selection,
        EditPurpose::Respeak,
        EditPurpose::Append,
    ] {
        for blank in ["", " \n"] {
            assert!(target.spaced(purpose, blank).is_empty(), "{purpose:?}");
        }
    }
}

#[test]
fn debug_never_shows_the_text() {
    let target = target("비밀 ▓회의▓ 자료");
    assert_eq!(format!("{target:?}"), "EditTarget(<redacted len=8>)");
}
