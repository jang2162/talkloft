// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { insertNewline, redo, undo, undoDepth } from "@codemirror/commands";
import { applyResult, compositionSettled, createState, highlighted, metaOf, setLocked, waitForComposition } from "./state.ts";

const open = (doc: string) => createState(doc, "잠김");

/** 에디터가 키 입력마다 내는 것과 같은 거래. 커서 자리에 `text` 를 넣는다. */
const type = (state, text: string, userEvent = "input.type") => state.update({ ...state.replaceSelection(text), userEvent }).state;

/** 명령(`undo` 등)을 돌린 뒤의 상태. 할 것이 없으면 `null`. */
const run = (command, state) => {
  let next = null;
  command({ state, dispatch: (tr) => (next = tr.state) });
  return next;
};

const text = (state) => state.doc.toString();
const apply = (state, change, kind, result = 0) => state.update(applyResult(state, change, kind, result)).state;

test("typing_after_a_voice_edit_is_a_separate_undo_step", () => {
  let s = type(open("가나"), "다");
  s = apply(s, { from: 0, to: 1, insert: "하" }, "edit_selection");
  s = type(s, "x");
  s = type(s, "y");
  assert.equal(text(s), "하xy나다");

  // 곧바로 이어 쳐도 직접 입력, 음성 수정, 그 앞의 직접 입력이 한 번씩 따로 돌아간다.
  s = run(undo, s);
  assert.equal(text(s), "하나다");
  s = run(undo, s);
  assert.equal(text(s), "가나다");
  s = run(undo, s);
  assert.equal(text(s), "가나");
  assert.equal(run(undo, s), null);
});

test("undo_of_a_voice_edit_restores_text_and_ops", () => {
  let s = type(open("원래 글"), "!");
  const before = s.selection.main;
  s = apply(s, { from: 0, to: 2, insert: "새로운" }, "respeak");
  assert.equal(text(s), "새로운 글!");
  assert.deepEqual(metaOf(s).ops, ["edit", "respeak"]);
  // 커서는 넣은 글 뒤에 있다.
  assert.equal(s.selection.main.empty, true);
  assert.equal(s.selection.main.head, 3);

  s = run(undo, s);
  assert.equal(text(s), "원래 글!");
  assert.deepEqual(metaOf(s).ops, ["edit"]);
  assert.equal(s.selection.main.eq(before), true);
});

test("undo_of_a_reclean_restores_the_result_number", () => {
  let s = apply(open("처음 결과"), { from: 0, to: 2, insert: "첫" }, "edit_all");
  s = apply(s, { from: 0, to: s.doc.length, insert: "다시 정리한 내용" }, "reclean", 1);
  // 다시 정리는 그동안 고친 것을 버린다.
  assert.deepEqual(metaOf(s), { result: 1, ops: [] });

  s = type(s, ".");
  assert.deepEqual(metaOf(s), { result: 1, ops: ["edit"] });
  s = run(undo, run(undo, s));
  assert.equal(text(s), "첫 결과");
  assert.deepEqual(metaOf(s), { result: 0, ops: ["edit_all"] });
});

test("redo_brings_both_back", () => {
  let s = apply(open("하나"), { from: 0, to: 2, insert: "둘" }, "reclean", 3);
  s = apply(s, { from: 1, to: 1, insert: " 셋" }, "append");
  s = run(undo, run(undo, s));
  assert.equal(text(s), "하나");
  assert.deepEqual(metaOf(s), { result: 0, ops: [] });

  s = run(redo, s);
  assert.equal(text(s), "둘");
  assert.deepEqual(metaOf(s), { result: 3, ops: [] });
  s = run(redo, s);
  assert.equal(text(s), "둘 셋");
  assert.deepEqual(metaOf(s), { result: 3, ops: ["append"] });
});

test("a_composition_across_a_voice_edit_goes_back_with_it", () => {
  // 에디터는 이어지는 조합을 늘 앞 변경에 합친다. 그래도 글과 조작은 같은 때로 돌아간다.
  let s = type(open("가"), "ㅎ", "input.type.compose.start");
  s = apply(s, { from: 0, to: 1, insert: "나" }, "respeak");
  s = s.update({ changes: { from: 1, to: 2, insert: "하" }, userEvent: "input.type.compose" }).state;
  assert.equal(text(s), "나하");
  assert.deepEqual(metaOf(s).ops, ["edit", "respeak", "edit"]);
  s = run(undo, s);
  assert.equal(text(s), "가ㅎ");
  assert.deepEqual(metaOf(s).ops, ["edit"]);
});

test("repeated_typing_counts_once", () => {
  let s = open("");
  for (const c of "받아쓰기") s = type(s, c);
  assert.deepEqual(metaOf(s).ops, ["edit"]);

  // 음성 수정은 같은 것이 이어져도 하나씩 센다. 사이에 직접 고친 것은 다시 하나다.
  s = apply(s, { from: 0, to: 4, insert: "a" }, "edit_all");
  s = apply(s, { from: 0, to: 1, insert: "b" }, "edit_all");
  s = type(type(s, "c"), "d");
  assert.deepEqual(metaOf(s).ops, ["edit", "edit_all", "edit_all", "edit"]);

  // 커서만 옮긴 것은 고친 것이 아니다.
  const moved = open("글").update({ selection: { anchor: 0 } }).state;
  assert.deepEqual(metaOf(moved).ops, []);
});

test("locked_state_rejects_typing_but_accepts_applyResult", () => {
  let s = type(open("가나다"), "라");
  s = s.update({ selection: { anchor: 0, head: 2 } }).state;
  s = s.update(setLocked(true)).state;
  assert.equal(s.readOnly, true);

  // 직접 입력과 줄바꿈 명령은 글도 선택도 바꾸지 않는다.
  for (const after of [type(s, "x"), run(insertNewline, s)]) {
    assert.equal(text(after), "가나다라");
    assert.deepEqual(metaOf(after).ops, ["edit"]);
    assert.deepEqual([after.selection.main.from, after.selection.main.to], [0, 2]);
  }
  assert.equal(run(undo, s), null);
  assert.equal(s.update({ selection: { anchor: 1 } }).state.selection.main.head, 1); // 선택은 옮길 수 있다

  s = apply(s, { from: 0, to: 2, insert: "하" }, "edit_selection");
  assert.equal(text(s), "하다라");
  assert.equal(s.readOnly, true);

  s = s.update(setLocked(false)).state;
  assert.equal(text(type(s, "x")), "하x다라");
  assert.equal(text(run(undo, s)), "가나다라");
});

test("a_lock_during_a_composition_waits_for_it_to_settle", () => {
  const lock = (state) => state.update(setLocked(true), { effects: waitForComposition.of(null) }).state;
  let s = lock(type(open(""), "하", "input.type.compose.start"));
  assert.equal(s.readOnly, false);
  s = s.update({ changes: { from: 0, to: 1, insert: "한" }, userEvent: "input.type.compose" }).state;
  assert.equal(text(s), "한");

  // 기다리는 동안 다시 잠가도 조합을 끊지 않는다.
  assert.equal(s.update(setLocked(true)).state.readOnly, false);
  const settled = s.update({ effects: compositionSettled.of(null) }).state;
  assert.equal(settled.readOnly, true);
  // 이미 잠긴 것은 조합이 시작돼도 풀리지 않는다.
  assert.equal(lock(settled).readOnly, true);

  // 기다리다 풀면, 늦게 온 조합 끝이 다시 잠그지 않는다.
  s = s.update(setLocked(false)).state;
  assert.equal(s.update({ effects: compositionSettled.of(null) }).state.readOnly, false);
});

test("highlight_is_cleared_by_the_next_input", () => {
  let s = apply(open("앞 가운데 뒤"), { from: 2, to: 5, insert: "😀 새\n글" }, "edit_selection");
  assert.deepEqual(highlighted(s), { from: 2, to: 8 });
  assert.equal(s.sliceDoc(2, 8), "😀 새\n글");

  // 커서를 옮기거나 잠가도 남고, 글이 바뀌면 사라진다.
  s = s.update({ selection: { anchor: 0 } }).state;
  s = s.update(setLocked(true)).state.update(setLocked(false)).state;
  assert.deepEqual(highlighted(s), { from: 2, to: 8 });
  assert.equal(highlighted(type(s, "x")), null);
  assert.equal(highlighted(run(undo, s)), null);

  // 다음 수정은 제 자리만 표시한다. 지우기만 했거나 글을 통째로 바꾼 다시 정리에는 표시가 없다.
  assert.deepEqual(highlighted(apply(s, { from: 0, to: 1, insert: "위" }, "respeak")), { from: 0, to: 1 });
  assert.equal(highlighted(apply(s, { from: 0, to: 2, insert: "" }, "edit_selection")), null);
  assert.equal(highlighted(apply(s, { from: 0, to: s.doc.length, insert: "새 결과" }, "reclean", 1)), null);
});

test("the_first_text_cannot_be_undone", () => {
  const s = open("첫 글\n둘째 줄");
  assert.equal(undoDepth(s), 0);
  assert.equal(run(undo, s), null);
  assert.deepEqual(metaOf(s), { result: 0, ops: [] });
  assert.equal(highlighted(s), null);
  assert.equal(s.selection.main.head, s.doc.length);
});

test("line_breaks_become_newlines", () => {
  let s = open("가\r\n나\r다");
  assert.equal(text(s), "가\n나\n다");
  assert.equal(s.selection.main.head, 5);

  // 표시와 커서는 바뀐 뒤의 길이로 잡는다.
  s = apply(s, { from: 0, to: 1, insert: "a\r\nb" }, "respeak");
  assert.equal(text(s), "a\nb\n나\n다");
  assert.deepEqual(highlighted(s), { from: 0, to: 3 });
  assert.equal(s.selection.main.head, 3);
});

test("index_html_keeps_the_place_for_the_style_nonce", () => {
  // 이 자리가 없으면 출시 빌드에서만 CSP 가 에디터 모양을 막는다. 개발 서버에는 CSP 가 없어 보이지 않는다.
  const html = readFileSync(new URL("../../../index.html", import.meta.url), "utf8");
  assert.match(html, /<style id="style-nonce"><\/style>/);
  assert.match(readFileSync(new URL("./TextEditor.tsx", import.meta.url), "utf8"), /querySelector<HTMLElement>\("#style-nonce"\)/);
});
