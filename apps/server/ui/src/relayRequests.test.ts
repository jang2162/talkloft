import assert from "node:assert/strict";
import { test } from "node:test";
import { ApiError, createApi } from "./api.ts";
import { setLang } from "./i18n/index.ts";
import { setField, toDraft } from "./relayLogic.ts";
import { restoreRelay, saveRelay, testUpstream } from "./relayRequests.ts";
import { view } from "./test/relay.ts";

/** 보낸 요청을 모으고 정한 답을 내는 `api`. */
function fake(status: number, body: unknown) {
  const sent: { path: string; body: any }[] = [];
  const api = createApi(async (path, init) => {
    sent.push({ path, body: JSON.parse(init.body as string) });
    return new Response(JSON.stringify(body), { status });
  });
  return { api, sent };
}

test("저장은 보낸 초안으로 자리를 구한다", async () => {
  const v = view();
  const draft = toDraft(v);
  const llm = [draft.llm[1], setField(draft.llm[0], "model", "m")];
  const { api, sent } = fake(422, { error: "invalid", problems: ["llm[0].model: bad"] });
  const event = await saveRelay(api, v, { ...draft, llm });
  assert.equal(sent[0].path, "/api/relay/save");
  assert.deepEqual(sent[0].body.llm.map((e: any) => e.id), ["claude", "ollama-home"]);
  assert.equal(event.type, "saveFailed");
  if (event.type !== "saveFailed") return;
  assert.equal(event.failure.places[0].item, llm[0]);
  assert.equal(event.failure.places[0].id, "claude");
});

test("되돌리기의 거절은 직전 판의 이름이다", async () => {
  setLang("ko");
  const { api, sent } = fake(422, { error: "missing_key", problems: ["llm[1].api_key"] });
  const error = await restoreRelay(api, view()).then(
    () => assert.fail(),
    (e: ApiError) => e,
  );
  assert.deepEqual(sent[0], { path: "/api/relay/restore", body: { revision: "r1" } });
  assert.equal(error.code, "missing_key");
  assert.ok(error.problems[0].startsWith("정리 2번 「old-claude」 · API 키"));
});

test("시험은 누른 항목만 보낸다", async () => {
  const v = view();
  const item = toDraft(v).llm[1];
  const { api, sent } = fake(200, { ok: true, code: "connected", elapsed_ms: 1 });
  const event = await testUpstream(api, v, "llm", item);
  assert.equal(sent[0].path, "/api/relay/test");
  assert.deepEqual([sent[0].body.role, sent[0].body.entry.id, Object.keys(sent[0].body)], ["llm", "claude", ["role", "entry"]]);
  assert.equal(event.type, "tested");
});
