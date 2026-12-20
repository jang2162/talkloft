import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";
import { errorText, relaySummary, routeOf } from "./format.ts";
import { setLang, t } from "./i18n/index.ts";
import type { OverviewRelay, RelayState } from "./types.ts";

const relay = (state: RelayState, problems: string[] = []): OverviewRelay => ({
  state,
  problems,
  configured: 0,
  running: 0,
});

test("릴레이 상태 다섯의 문구", () => {
  setLang("ko");
  const states: RelayState[] = ["off", "empty", "ready", "missing_keys", "invalid"];
  assert.deepEqual(
    states.map((s) => relaySummary(relay(s)).label),
    ["꺼짐", "추론 서버 없음", "정상", "키를 읽지 못함", "설정 오류"],
  );
  assert.deepEqual(
    states.map((s) => relaySummary(relay(s)).tone),
    ["info", "info", "ok", "warn", "error"],
  );
  setLang("en");
  assert.equal(new Set(states.map((s) => relaySummary(relay(s)).label)).size, 5);
  setLang("ko");
});

test("설정 오류가 있으면 자리 안내를 먼저, 서버의 문장을 덧붙인다", () => {
  const invalid = relaySummary(relay("invalid", ["relay.yaml:2:1: error: x"]));
  assert.equal(invalid.hint, t("relay.hint.invalid"));
  assert.deepEqual(invalid.problems, ["relay.yaml:2:1: error: x"]);
  const missing = relaySummary(relay("missing_keys", ["llm[0].api_key: the key cannot be read"]));
  assert.equal(missing.hint, t("relay.hint.missing_keys"));
  assert.equal(missing.problems.length, 1);
  assert.equal(relaySummary(relay("ready")).hint, null);
});

test("모르는 상태도 죽지 않는다", () => {
  const unknown = relaySummary(relay("later" as RelayState));
  assert.equal(unknown.label, "later");
  assert.equal(unknown.tone, "warn");
});

test("해시가 화면을 정한다", () => {
  assert.equal(routeOf(""), "overview");
  assert.equal(routeOf("#/"), "overview");
  assert.equal(routeOf("#/accounts"), "accounts");
  assert.equal(routeOf("#/relay"), "relay");
  assert.equal(routeOf("#/nope"), "overview");
});

test("오류 코드의 문구", () => {
  assert.equal(errorText("bad_key"), t("error.bad_key"));
  assert.equal(errorText("network"), t("error.network"));
  assert.equal(errorText("bad_host"), t("error.bad_host"));
  assert.equal(errorText("no_such_code"), t("error.other", { code: "no_such_code" }));
  assert.equal(errorText("toString"), t("error.other", { code: "toString" }));
});

test("서버가 내는 오류 코드에는 모두 문구가 있다", () => {
  const admin = new URL("../../src/admin/", import.meta.url);
  const codes = new Set(
    readdirSync(admin)
      .filter((name) => name.endsWith(".rs"))
      .flatMap((name) => {
        const source = readFileSync(new URL(name, admin), "utf8");
        return [...source.matchAll(/StatusCode::[A-Z_]+,\s*"([a-z_]+)"/g)].map((m) => m[1]);
      }),
  );
  // 로그인 화면으로 가는 401 은 문구가 없다.
  codes.delete("not_logged_in");
  assert.ok(codes.size > 20, `${codes.size}`);
  for (const code of codes) assert.notEqual(errorText(code), t("error.other", { code }), code);
});
