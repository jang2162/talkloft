import assert from "node:assert/strict";
import { test } from "node:test";
import { ApiError } from "./api.ts";
import { setLang } from "./i18n/index.ts";
import { reduce, titleOf } from "./session.ts";

const inside = { session: "in", failed: null } as const;

test("만료된 로그인의 로그아웃 401 은 오류로 남지 않는다", () => {
  // api 가 먼저 로그인 화면으로 보내고, 그 뒤에 로그아웃의 실패가 온다.
  const out = reduce(inside, { type: "session", session: "out" });
  const after = reduce(out, { type: "logoutFailed", error: new ApiError(401, "not_logged_in") });
  assert.deepEqual(after, { session: "out", failed: null });
});

test("그 밖의 로그아웃 실패는 보이고, 세션이 바뀌면 비운다", () => {
  const failed = reduce(inside, { type: "logoutFailed", error: new ApiError(0, "network") });
  assert.deepEqual(failed, { session: "in", failed: "network" });
  assert.deepEqual(reduce(failed, { type: "session", session: "out" }), { session: "out", failed: null });
  assert.deepEqual(reduce(failed, { type: "session", session: "in" }), inside);
});

test("문서 제목은 화면을 따른다", () => {
  setLang("ko");
  assert.equal(titleOf("in", "overview"), "개요 · talkloft 서버");
  assert.equal(titleOf("in", "relay"), "릴레이 · talkloft 서버");
  assert.equal(titleOf("out", "relay"), "관리자 로그인 · talkloft 서버");
  assert.equal(titleOf("checking", "relay"), "talkloft 서버");
  setLang("en");
  assert.equal(titleOf("in", "accounts"), "Accounts · talkloft server");
  setLang("ko");
});
