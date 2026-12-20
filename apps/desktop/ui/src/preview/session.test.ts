// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import { undo } from "@codemirror/commands";
import { compositionSettled, createState, locksNow, metaOf, waitForComposition } from "./editor/state.ts";
import { EditorSession } from "./session.ts";

const tick = () => new Promise((done) => setTimeout(done));

const viewOf = (over = {}) => ({
  utterance_id: "a",
  text: "처음 글",
  result: 0,
  ops: [],
  revision: 0,
  outcome: null,
  busy: null,
  ...over,
});
const BUSY = { kind: "voice", purpose: "append", stage: { kind: "transcribing" } };
const outcome = (over = {}) => ({ seq: 1, revision: 0, kind: "append", from: 4, to: 4, insert: " 더", result: 0, raw: false, ...over });

/**
 * 세션과 에디터 한 벌. 에디터는 실제 CodeMirror 상태이고, 바뀜·잠김 알림은 `TextEditor` 가 하는 대로 보낸다.
 * `send` 는 `release()` 를 부를 때까지 답하지 않는다.
 */
function open(over = {}) {
  const sent: any[] = [];
  const pending: (() => void)[] = [];
  const session = new EditorSession(viewOf(over) as never, (sync) => {
    sent.push(sync);
    return new Promise((done) => pending.push(() => done(null)));
  });
  const editor = {
    composing: false,
    state: createState(session.initial.text, "잠김", [], session.initial.meta),
    dispatch(spec) {
      const before = editor.state;
      let tr = before.update(spec);
      if (editor.composing && locksNow(tr)) tr = before.update(spec, { effects: waitForComposition.of(null) });
      editor.take(before, tr);
    },
    take(before, tr) {
      editor.state = tr.state;
      if (tr.docChanged || tr.selection || metaOf(before) !== metaOf(tr.state)) session.changed();
      if (tr.state.readOnly && !before.readOnly) session.locked();
    },
    type(text: string) {
      editor.dispatch({ ...editor.state.replaceSelection(text), userEvent: "input.type" });
    },
    endComposition() {
      editor.composing = false;
      editor.dispatch({ effects: compositionSettled.of(null) });
    },
    undo() {
      const before = editor.state;
      undo({ state: before, dispatch: (tr) => editor.take(before, tr) });
    },
  };
  session.attach(editor);
  return {
    session,
    editor,
    sent,
    text: () => editor.state.doc.toString(),
    last: () => sent.at(-1),
    async release() {
      pending.shift()?.();
      await tick();
    },
    async releaseAll() {
      while (pending.length > 0) {
        pending.shift()?.();
        await tick();
      }
    },
  };
}

test("preview_sync 는 한 번에 하나만 보내고, 그 사이 것은 마지막 것으로 합친다", async () => {
  const p = open();
  for (const c of "가나다라") p.editor.type(c);
  assert.deepEqual(p.sent.map((s) => s.text), ["처음 글가"]);
  await p.release();
  assert.deepEqual(p.sent.map((s) => s.text), ["처음 글가", "처음 글가나다라"]);
  assert.ok(p.sent[1].revision > p.sent[0].revision);
  assert.deepEqual([p.sent[1].from, p.sent[1].to, p.sent[1].head], [8, 8, 8]);
  await p.release();
  assert.equal(p.sent.length, 2);
});

test("녹음 단축키를 누르고 있는 동안에는 잠그지 않고, 떼면 잠근 글을 보낸다", async () => {
  const p = open();
  const recording = (held: boolean) => ({ kind: "voice", purpose: "append", stage: { kind: "recording", held } });
  p.session.receive({ outcome: null, busy: recording(true) } as never);
  assert.equal(p.editor.state.readOnly, false);
  p.editor.type("!");
  p.session.receive({ outcome: null, busy: recording(false) } as never);
  assert.equal(p.editor.state.readOnly, true);
  await p.releaseAll();
  assert.deepEqual([p.last().text, p.last().locked], ["처음 글!", true]);
  p.session.receive({ outcome: null, busy: null } as never);
  assert.equal(p.editor.state.readOnly, false);
  // 떼는 순간 녹음이 끝나도(`push_to_talk`) 잠근다.
  p.session.receive({ outcome: null, busy: recording(true) } as never);
  p.session.receive({ outcome: null, busy: BUSY } as never);
  assert.equal(p.editor.state.readOnly, true);
});

test("보내기가 실패해도 다음 글을 보낸다", async () => {
  const sent: string[] = [];
  const session = new EditorSession(viewOf() as never, (sync) => {
    sent.push(sync.text);
    return Promise.reject(new Error("ipc"));
  });
  let state = createState("처음 글", "잠김");
  session.attach({ get state() { return state; }, dispatch() {} } as never);
  for (const c of ["1", "2"]) {
    state = state.update(state.replaceSelection(c)).state;
    session.changed();
    await tick();
  }
  assert.deepEqual(sent, ["처음 글1", "처음 글12"]);
});

test("빠르게 치고 바로 입력해도 마지막 글자까지 싣고, 기다리던 사본은 그 뒤에 가지 않는다", async () => {
  const p = open();
  p.editor.type("빠");
  p.editor.type("르게");
  assert.equal(await p.session.freeze(), true);
  const submitted = p.session.submission();
  assert.equal(submitted?.text, "처음 글빠르게");
  assert.equal(submitted?.locked, true);
  await p.releaseAll();
  assert.equal(p.sent.length, 1);
  // 먼저 떠난 사본은 번호가 작아 Rust 가 버린다.
  assert.ok(p.sent.every((s) => s.revision < (submitted?.revision ?? 0)));
});

test("locking_waits_for_the_composition", async () => {
  const p = open();
  p.editor.composing = true;
  p.editor.type("하");
  let locked: boolean | null = null;
  void p.session.freeze().then((ok) => (locked = ok));
  await tick();
  assert.equal(locked, null);
  assert.equal(p.editor.state.readOnly, false);
  // 조합이 끝날 때까지 들어온 글자도 잠긴 글에 든다.
  p.editor.type("ㄴ");
  p.editor.endComposition();
  await p.releaseAll();
  assert.equal(locked, true);
  assert.deepEqual([p.last().text, p.last().locked], ["처음 글하ㄴ", true]);
  p.editor.type("x");
  assert.equal(p.text(), "처음 글하ㄴ");
});

test("작업이 시작되면 잠긴 글을 보내고, 끝나면 결과를 넣은 뒤에 푼다", async () => {
  const p = open();
  p.session.receive({ busy: BUSY, outcome: null } as never);
  assert.equal(p.editor.state.readOnly, true);
  assert.deepEqual([p.last().text, p.last().locked], ["처음 글", true]);
  const at = p.last().revision;
  await p.releaseAll();
  assert.equal(p.session.receive({ busy: null, outcome: outcome({ revision: at }) } as never), "applied");
  assert.equal(p.text(), "처음 글 더");
  assert.equal(p.editor.state.readOnly, false);
  await p.releaseAll();
  // Rust 가 결과가 든 글로 알게 한다.
  assert.deepEqual([p.last().text, p.last().locked, p.last().seq, p.last().ops], ["처음 글 더", false, 1, ["append"]]);
});

test("an_outcome_is_applied_once", () => {
  const p = open();
  const done = { busy: null, outcome: outcome() } as never;
  assert.equal(p.session.receive(done), "applied");
  assert.equal(p.session.receive(done), null);
  assert.equal(p.text(), "처음 글 더");
  // 되돌린 뒤 패널이 다시 읽어도 되살아나지 않는다.
  p.editor.undo();
  assert.equal(p.session.receive(done), null);
  assert.equal(p.text(), "처음 글");
});

test("an_outcome_for_another_revision_is_dropped", async () => {
  const p = open();
  p.editor.type("!");
  await p.releaseAll();
  // 자리를 잰 글(0)보다 뒤에 글이 바뀌었다.
  assert.equal(p.session.receive({ busy: null, outcome: outcome() } as never), "stale");
  assert.equal(p.text(), "처음 글!");
  // Rust 의 사본에는 결과가 들어 있으므로 화면의 글로 되돌린다.
  assert.deepEqual([p.last().text, p.last().seq], ["처음 글!", 1]);
  assert.equal(p.session.receive({ busy: null, outcome: outcome() } as never), null);
  // 글 밖의 자리도 넣지 않는다.
  assert.equal(p.session.receive({ busy: null, outcome: outcome({ seq: 2, revision: 99, to: 50 }) } as never), "stale");
});

test("잠긴 뒤 커서만 옮겼으면 결과를 넣는다", () => {
  const p = open();
  p.session.receive({ busy: BUSY, outcome: null } as never);
  const at = p.last().revision;
  p.editor.dispatch({ selection: { anchor: 1 } });
  assert.equal(p.session.receive({ busy: null, outcome: outcome({ revision: at }) } as never), "applied");
});

test("다시 정리를 되돌리고 다시 정리해도 결과 번호와 조작이 글을 따라간다", async () => {
  const p = open();
  p.editor.type("!");
  await p.releaseAll();
  const reclean = (seq: number, insert: string) =>
    p.session.receive({
      busy: null,
      outcome: outcome({ seq, revision: p.last().revision, kind: "reclean", from: 0, to: p.text().length, insert, result: seq }),
    } as never);
  assert.equal(reclean(1, "둘째 결과"), "applied");
  await p.releaseAll();
  assert.deepEqual([p.last().text, p.last().result, p.last().ops], ["둘째 결과", 1, []]);
  p.editor.undo();
  await p.releaseAll();
  assert.deepEqual([p.last().text, p.last().result, p.last().ops], ["처음 글!", 0, ["edit"]]);
  assert.equal(reclean(2, "셋째 결과"), "applied");
  await p.releaseAll();
  assert.deepEqual([p.last().text, p.last().result, p.last().ops], ["셋째 결과", 2, []]);
});

test("화면을 다시 읽으면 고친 글과 조작을 이어 간다", async () => {
  const p = open({ text: "고친 글", result: 1, ops: ["edit"], revision: 7, outcome: outcome({ seq: 3 }) });
  assert.equal(p.text(), "고친 글");
  // 그 결과는 글에 이미 들어 있다.
  assert.equal(p.session.receive({ busy: null, outcome: outcome({ seq: 3 }) } as never), null);
  p.editor.type("!");
  assert.deepEqual([p.last().revision, p.last().result, p.last().ops, p.last().seq], [8, 1, ["edit"], 3]);
});

test("잠금은 까닭이 모두 사라져야 풀리고, 풀렸다고 알린다", async () => {
  const p = open();
  await p.session.freeze();
  p.session.receive({ busy: BUSY, outcome: null } as never);
  p.session.hold("command", false);
  assert.equal(p.editor.state.readOnly, true);
  p.session.receive({ busy: null, outcome: null } as never);
  assert.equal(p.editor.state.readOnly, false);
  await p.releaseAll();
  assert.equal(p.last().locked, false);
});

test("잠긴 채 다음 작업이 시작돼도 잠긴 글을 다시 보낸다", async () => {
  const p = open();
  p.session.receive({ busy: BUSY, outcome: null } as never);
  await p.releaseAll();
  const n = p.sent.length;
  p.session.receive({ busy: BUSY, outcome: null } as never);
  assert.equal(p.sent.length, n + 1);
  assert.equal(p.last().locked, true);
});

test("에디터가 사라지면 잠기기를 기다리던 명령을 놓아준다", async () => {
  const p = open();
  p.editor.composing = true;
  const frozen = p.session.freeze();
  p.session.detach();
  assert.equal(await frozen, false);
  assert.equal(p.session.submission(), null);
});

test("에디터가 붙기 전에 온 결과는 붙을 때 넣는다", async () => {
  const sent: any[] = [];
  const session = new EditorSession(viewOf() as never, async (sync) => sent.push(sync));
  session.receive({ outcome: outcome(), busy: null } as never);
  let state = createState(session.initial.text, "잠김", [], session.initial.meta);
  session.attach({
    get state() {
      return state;
    },
    dispatch(spec) {
      state = state.update(spec).state;
      session.changed();
    },
  });
  await tick();
  assert.equal(state.doc.toString(), "처음 글 더");
  // 이것이 낡은 번호면 Rust 는 그 뒤에 친 글을 모두 버린다.
  assert.equal(sent.at(-1).seq, 1);
});

test("조합을 기다리며 잠근 글은 이어진 명령이 다시 보내고, 명령 없이 끝나면 풀린다", async () => {
  const { session, editor, sent, text, releaseAll } = open();
  session.hold("chord", true);
  assert.equal(editor.state.readOnly, true);
  editor.type("x");
  assert.equal(text(), "처음 글");
  await releaseAll();
  const before = sent.length;
  assert.deepEqual([before, sent[0].locked], [1, true]);
  // 첫 사본은 버린 녹음이 가져갔다. 명령이 잠근 글을 한 번 더 보낸다.
  session.hold("command", true);
  await releaseAll();
  assert.deepEqual([sent.length, sent.at(-1).locked], [before + 1, true]);
  session.hold("chord", false);
  assert.equal(editor.state.readOnly, true);
  session.hold("command", false);
  assert.equal(editor.state.readOnly, false);
  session.hold("chord", true);
  session.hold("chord", false);
  editor.type("x");
  assert.equal(text(), "처음 글x");
});
