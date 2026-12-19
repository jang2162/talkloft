import assert from "node:assert/strict";
import { test } from "node:test";
import { setField, toDraft } from "./relayLogic.ts";
import { initial, locate, problemsAt, reduceRelay, type State, testOf } from "./relayState.ts";
import { view } from "./test/relay.ts";
import type { RelayTestReply } from "./types.ts";

const loaded = () => reduceRelay(initial, { type: "loaded", view: view() });
const reply: RelayTestReply = { ok: true, code: "connected", elapsed_ms: 3 };
const items = (s: State) => s.draft!.llm;
const edit = (s: State, index: number, model: string) => {
  const llm = items(s).map((item, i) => (i === index ? setField(item, "model", model) : item));
  return reduceRelay(s, { type: "edit", draft: { ...s.draft!, llm } });
};

test("409 stale 은 편집을 버리지 않는다", () => {
  const edited = edit(loaded(), 0, "x");
  const saving = reduceRelay(edited, { type: "saving" });
  const after = reduceRelay(saving, { type: "saveFailed", failure: { code: "stale", places: [] } });
  assert.equal(after.draft, edited.draft);
  assert.equal(after.saving, false);
  assert.equal(after.failure?.code, "stale");
});

test("저장하는 동안의 편집은 받지 않는다", () => {
  const saving = reduceRelay(loaded(), { type: "saving" });
  assert.equal(edit(saving, 0, "x").draft, saving.draft);
});

test("저장에 성공하면 새 키와 시험 결과를 버린다", () => {
  let s = loaded();
  const typed = { ...items(s)[0], newKey: "sk-secret" };
  s = reduceRelay(s, { type: "edit", draft: { ...s.draft!, llm: [typed, items(s)[1]] } });
  s = reduceRelay(s, { type: "testing", item: typed });
  s = reduceRelay(s, { type: "tested", item: typed, reply });
  s = reduceRelay(s, { type: "saved", view: view({ revision: "r2" }), notice: "saved" });
  assert.ok(!JSON.stringify(s).includes("sk-secret"));
  assert.deepEqual(s.tests, {});
  assert.equal(s.draft?.revision, "r2");
  assert.equal(s.notice, "saved");
});

test("시험 결과는 초안을 바꾸면 사라지고, 늦게 온 것은 붙지 않는다", () => {
  let s = loaded();
  const [first, second] = items(s);
  s = reduceRelay(s, { type: "testing", item: first });
  s = reduceRelay(s, { type: "tested", item: first, reply });
  assert.equal(testOf(s, items(s)[0])?.reply, reply);
  assert.equal(testOf(s, second), undefined);
  s = edit(s, 0, "x");
  assert.equal(testOf(s, items(s)[0]), undefined);

  // 바뀐 초안으로 다시 시험하는 동안 앞 시험의 답이 와도 붙지 않는다.
  const changed = items(s)[0];
  s = reduceRelay(s, { type: "testing", item: changed });
  s = reduceRelay(s, { type: "tested", item: first, reply });
  assert.equal(testOf(s, changed)?.reply, undefined);
});

test("다시 읽은 뒤 늦게 온 시험 답은 남지 않는다", () => {
  let s = loaded();
  const first = items(s)[0];
  s = reduceRelay(s, { type: "testing", item: first });
  s = reduceRelay(s, { type: "loaded", view: view() });
  s = reduceRelay(s, { type: "tested", item: first, reply });
  assert.deepEqual(s.tests, {});
});

test("problems 의 자리를 보낸 목록의 항목으로 옮긴다", () => {
  const s = loaded();
  const places = locate(["llm[1].api_key: the key cannot be read", "stt[0]", "relay.yaml cannot be written"], s.draft!);
  assert.equal(places[0].item, items(s)[1]);
  assert.deepEqual(
    [places[0].role, places[0].index, places[0].id, places[0].field],
    ["llm", 1, "claude", "api_key"],
  );
  assert.deepEqual([places[1].role, places[1].id, places[1].field], ["stt", "whisper-home", null]);
  assert.deepEqual([places[2].role, places[2].item], [null, null]);
});

test("직전 판의 자리는 직전 판의 이름이다", () => {
  const places = locate(["llm[1].api_key"], view().previous!);
  assert.deepEqual([places[0].id, places[0].item], ["old-claude", null]);
});

test("저장 거절은 그 항목에 보이고, 그 항목을 바꾸면 사라진다", () => {
  let s = loaded();
  const places = locate(["llm[0]"], s.draft!);
  s = reduceRelay(s, { type: "saving" });
  s = reduceRelay(s, { type: "saveFailed", failure: { code: "key_required", places } });
  assert.equal(problemsAt(s, items(s)[0]).length, 1);
  assert.equal(problemsAt(s, items(s)[1]).length, 0);
  s = edit(s, 0, "x");
  assert.equal(problemsAt(s, items(s)[0]).length, 0);
});

test("읽기 실패는 앞 초안을 둔다", () => {
  const before = loaded();
  const after = reduceRelay(reduceRelay(before, { type: "loading" }), { type: "loadFailed", code: "network" });
  assert.equal(after.draft, before.draft);
  assert.equal(after.loadFailed, "network");
  assert.equal(after.loading, false);
});

test("처음 상태의 초안은 toDraft 다", () => {
  assert.equal(loaded().draft?.llm.length, toDraft(view()).llm.length);
});

test("버린 키를 쥔 시험 결과와 거절은 상태에 남지 않고, 「이 항목으로」는 남는다", () => {
  let s = loaded();
  const typed = { ...items(s)[0], newKey: "sk-secret" };
  s = reduceRelay(s, { type: "edit", draft: { ...s.draft!, llm: [typed, items(s)[1]] } });
  s = reduceRelay(s, { type: "testing", item: typed });
  s = reduceRelay(s, { type: "tested", item: typed, reply });
  s = reduceRelay(s, { type: "saving" });
  s = reduceRelay(s, { type: "saveFailed", failure: { code: "invalid", places: locate(["llm[0].model: x"], s.draft!) } });
  s = reduceRelay(s, { type: "edit", draft: { ...s.draft!, llm: [{ ...typed, newKey: "" }, items(s)[1]] } });
  assert.ok(!JSON.stringify(s).includes("sk-secret"));
  assert.equal(s.failure?.places[0].uid, typed.uid);
});

test("자리에 칸이 없는 「missing field」는 문장에서 칸을 읽는다", () => {
  const places = locate(["llm[0]: missing field `model`"], loaded().draft!);
  assert.equal(places[0].field, "model");
});

test("초점을 옮기는 번호는 거절과 저장 결과에만 오르고 편집·시험에는 그대로다", () => {
  const reject = (s: State) =>
    reduceRelay(reduceRelay(s, { type: "saving" }), {
      type: "saveFailed",
      failure: { code: "invalid", places: locate(["llm[0].model: x"], s.draft!) },
    });
  const first = reject(loaded());
  assert.ok(first.announced > 0);
  let s = edit(first, 0, "a");
  s = edit(s, 0, "ab");
  s = edit(s, 1, "c");
  const item = items(s)[1];
  s = reduceRelay(s, { type: "testing", item });
  s = reduceRelay(s, { type: "tested", item, reply });
  assert.equal(s.announced, first.announced);
  const again = reject(s);
  assert.ok(again.announced > s.announced);
  const saved = reduceRelay(again, { type: "saved", view: view(), notice: "saved" });
  assert.ok(saved.announced > again.announced);
  assert.equal(edit(saved, 0, "z").announced, saved.announced);
});
