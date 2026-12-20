import assert from "node:assert/strict";
import { test } from "node:test";
import { ApiError, createApi, sendKey } from "./api.ts";

type Call = { path: string; init: RequestInit };

function fake(status: number, body?: unknown) {
  const calls: Call[] = [];
  let loggedOut = 0;
  const fetchFn = async (path: string, init: RequestInit) => {
    calls.push({ path, init });
    return new Response(body === undefined ? null : JSON.stringify(body), { status });
  };
  const api = createApi(fetchFn);
  api.onUnauthorized(() => loggedOut++);
  return { api, calls, loggedOut: () => loggedOut };
}

test("get 은 JSON 답을 돌려주고 fetch 의 기본 mode 를 쓴다", async () => {
  const { api, calls } = fake(200, { accounts: 1 });
  assert.deepEqual(await api.get("/api/overview"), { accounts: 1 });
  assert.equal(calls[0].path, "/api/overview");
  assert.equal(calls[0].init.mode, undefined);
});

test("post 는 JSON 본문을 보내고 204 는 값이 없다", async () => {
  const { api, calls } = fake(204);
  assert.equal(await api.post("/api/logout", {}), undefined);
  assert.equal(calls[0].init.method, "POST");
  assert.equal(calls[0].init.body, "{}");
  assert.deepEqual(calls[0].init.headers, { "content-type": "application/json" });
});

test("401 이면 로그인으로 간다", async () => {
  const { api, loggedOut } = fake(401, { error: "not_logged_in", problems: [] });
  await assert.rejects(api.get("/api/overview"), ApiError);
  assert.equal(loggedOut(), 1);
});

test("틀린 키의 401 은 로그인 화면의 오류다", async () => {
  const { api, loggedOut } = fake(401, { error: "bad_key", problems: [] });
  await assert.rejects(api.post("/api/login", { key: "x" }), { code: "bad_key" });
  assert.equal(loggedOut(), 0);
});

test("그 밖의 오류는 코드와 까닭을 담는다", async () => {
  const { api, loggedOut } = fake(422, { error: "invalid", problems: ["llm[0]: x"] });
  await assert.rejects(api.post("/api/relay/save", {}), { code: "invalid", status: 422, problems: ["llm[0]: x"] });
  assert.equal(loggedOut(), 0);
});

test("JSON 이 아닌 오류와 끊긴 요청도 ApiError 다", async () => {
  const html = createApi(async () => new Response("<html>", { status: 502 }));
  await assert.rejects(html.get("/api/overview"), { code: "unknown", status: 502, problems: [] });
  const down = createApi(async () => {
    throw new TypeError("failed to fetch");
  });
  await assert.rejects(down.get("/api/overview"), { code: "network", status: 0 });
});

test("관리자 키는 보내기 전에 입력 칸에서 지운다", async () => {
  const input = { value: "  secret  " };
  const sent: unknown[] = [];
  const api = createApi(async (_path, init) => {
    sent.push([input.value, init.body]);
    return new Response(null, { status: 204 });
  });
  assert.equal(await sendKey(api, input), true);
  assert.deepEqual(sent, [["", JSON.stringify({ key: "secret" })]]);
  assert.equal(input.value, "");
});

test("실패해도 입력 칸은 비고, 빈 키는 보내지 않는다", async () => {
  const { api, calls } = fake(401, { error: "bad_key" });
  const input = { value: "wrong" };
  await assert.rejects(sendKey(api, input), { code: "bad_key" });
  assert.equal(input.value, "");
  assert.equal(await sendKey(api, { value: "   " }), false);
  assert.equal(calls.length, 1);
});
