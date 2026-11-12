use super::*;

fn texts(segments: &[Segment]) -> Vec<(&str, &str)> {
    segments
        .iter()
        .map(|s| (s.text.expose().as_str(), s.original.expose().as_str()))
        .collect()
}

#[test]
fn output_is_split_into_sentences_aligned_with_the_unpunctuated_input() {
    let input = "아 그거 내가 어제 고쳤거든 확인해 봐요";
    let output = "아 그거 내가 어제 고쳤거든. 확인해 봐.";
    let segments = segments(output, input);
    assert_eq!(
        texts(&segments),
        vec![
            ("아 그거 내가 어제 고쳤거든.", "아 그거 내가 어제 고쳤거든"),
            ("확인해 봐.", "확인해 봐요"),
        ]
    );
}

#[test]
fn filler_dropped_by_the_llm_goes_to_the_next_segment_original() {
    let input = "PR 올렸어 음 리뷰 부탁해";
    let output = "PR 올렸어. 리뷰 부탁해.";
    let segments = segments(output, input);
    assert_eq!(
        texts(&segments),
        vec![
            ("PR 올렸어.", "PR 올렸어"),
            ("리뷰 부탁해.", "음 리뷰 부탁해")
        ]
    );
}

#[test]
fn punctuation_only_pieces_join_the_previous_segment() {
    let segments = segments("정말? ... 그래.", "정말 그래");
    assert_eq!(segments.len(), 2);
    assert_eq!(segments[0].text.expose(), "정말? ...");
}

#[test]
fn originals_cover_the_whole_input_and_unedited_join_is_the_output() {
    let input = "첫째 문장이고 둘째 문장이야 셋째도 있어";
    let output = "첫째 문장이고.\n둘째 문장이야.  셋째도 있어.";
    let draft = PreviewDraft::new(output, input);
    assert_eq!(draft.text().expose(), output);
    let originals: Vec<String> = draft
        .segments()
        .iter()
        .map(|s| s.original.expose().clone())
        .collect();
    assert_eq!(originals.join(" "), input);
}

#[test]
fn a_tone_change_is_marked_only_on_that_segment() {
    let segments = segments("고쳤어요. 확인해 봐.", "고쳤어요 확인해 봐요");
    assert!(!segments[0].marks.any(), "{:?}", segments[0].marks);
    assert!(segments[1].marks.tone);
    assert!(segments[1].marks.ending);
}

#[test]
fn a_rewritten_segment_is_marked_as_a_large_word_change() {
    let segments = segments(
        "배포했어. 서버 설정을 전부 바꿔야 합니다.",
        "배포했어 그거 좀 고쳐 줘",
    );
    assert!(segments[1].marks.words);
    assert!(!segments[0].marks.words);
}

#[test]
fn punctuation_only_changes_are_not_marked() {
    let segments = segments("그럼 내일 보자.", "그럼 내일 보자");
    assert!(!segments[0].marks.any());
}

#[test]
fn long_texts_fall_back_to_proportional_bounds() {
    let sentence = "가나다라마바사 아자차카타파하 ";
    let input = sentence.repeat(200);
    let output = input.replace("하 ", "하. ");
    assert!(content_chars(&output).len() * content_chars(&input).len() > ALIGN_LIMIT);
    let segments = segments(&output, &input);
    assert!(segments.len() > 1);
    let joined: Vec<&str> = segments
        .iter()
        .map(|s| s.original.expose().as_str())
        .collect();
    assert_eq!(
        joined.join(" ").split_whitespace().count(),
        input.split_whitespace().count()
    );
}

#[test]
fn edits_reverts_and_deletes_change_the_inserted_text() {
    let mut draft = PreviewDraft::new("하나야. 둘이야. 셋이야.", "하나야요 둘이야요 셋이야요");
    assert_eq!(draft.edit_count(), 0);
    assert!(!draft.changed());
    assert!(draft.edit(0, " 첫째야. "));
    assert!(draft.revert(1));
    assert!(draft.delete(2));
    assert_eq!(draft.text().expose(), "첫째야. 둘이야요");
    assert_eq!(draft.edit_count(), 3);
    let ops: serde_json::Value = serde_json::from_str(&draft.ops_json()).unwrap();
    assert_eq!(
        ops,
        json!([
            { "segment": 0, "op": "edit" },
            { "segment": 1, "op": "revert" },
            { "segment": 2, "op": "delete" },
        ])
    );
    // 지운 조각도 원문으로 되살릴 수 있다.
    assert!(draft.revert(2));
    assert_eq!(draft.text().expose(), "첫째야. 둘이야요 셋이야요");
    assert!(!draft.edit(9, "없음"));
}

#[test]
fn editing_back_to_the_shown_text_is_not_a_change() {
    let mut draft = PreviewDraft::new("하나야. 둘이야.", "하나야 둘이야");
    draft.edit(1, "다른 말.");
    draft.edit(1, "둘이야.");
    assert_eq!(draft.edit_count(), 0);
    assert_eq!(draft.ops_json(), "[]");
    // 비워서 고치면 지운 것이다.
    draft.edit(0, "  ");
    assert_eq!(draft.segments()[0].op, Some(EditOp::Delete));
    assert_eq!(draft.text().expose(), "둘이야.");
}

#[test]
fn full_edit_replaces_the_segments() {
    let mut draft = PreviewDraft::new("하나야. 둘이야.", "하나야 둘이야");
    draft.edit_all("완전히 다른 글.");
    assert_eq!(draft.text().expose(), "완전히 다른 글.");
    assert_eq!(draft.edit_count(), 2);
    assert_eq!(draft.segments().len(), 1);
    assert_eq!(draft.segments()[0].original.expose(), "하나야 둘이야");
    let ops: serde_json::Value = serde_json::from_str(&draft.ops_json()).unwrap();
    assert_eq!(ops, json!([{ "op": "edit_all", "segments": 2 }]));
    draft.edit_all("하나야. 둘이야.");
    assert_eq!(draft.edit_count(), 0);
}

#[test]
fn respeaking_replaces_one_segment_and_keeps_its_original() {
    let mut draft = PreviewDraft::new("하나야. 둘이야. 셋이야.", "하나야 둘이야 셋이야");
    assert!(draft.respeak(1, " 둘이에요. "));
    assert_eq!(draft.text().expose(), "하나야. 둘이에요. 셋이야.");
    assert_eq!(draft.segments()[1].op, Some(EditOp::Respeak));
    assert_eq!(draft.edit_count(), 1);
    let ops: serde_json::Value = serde_json::from_str(&draft.ops_json()).unwrap();
    assert_eq!(ops, json!([{ "segment": 1, "op": "respeak" }]));
    // `R` 은 처음 LLM 입력의 그 부분으로 돌아간다(다시 말한 것이 아니다).
    assert!(draft.revert(1));
    assert_eq!(draft.segments()[1].text.expose(), "둘이야");
    // 받아쓴 것이 없으면 바꾸지 않는다.
    assert!(!draft.respeak(0, "  "));
    assert_eq!(draft.segments()[0].text.expose(), "하나야.");
    assert!(!draft.respeak(9, "없음"));
}

#[test]
fn respeaking_after_a_full_edit_replaces_the_whole() {
    let mut draft = PreviewDraft::new("하나야. 둘이야.", "하나야 둘이야");
    draft.edit_all("고친 전체.");
    assert!(draft.respeak(0, "다시 말한 전체."));
    assert_eq!(draft.text().expose(), "다시 말한 전체.");
    assert!(!draft.respeak(1, "없음"));
    assert_eq!(draft.input().expose(), "하나야 둘이야");
}
