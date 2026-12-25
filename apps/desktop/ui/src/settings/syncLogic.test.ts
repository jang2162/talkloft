// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { afterEach, test } from "node:test";
import type { SyncView } from "../bindings.ts";
import { setLang } from "../i18n/index.ts";
import {
  connectInputOk,
  connectOrigin,
  firstSyncLine,
  flowAfterUnlock,
  heldText,
  keyTrouble,
  overwrittenText,
  passphraseOk,
  recoveryLinkOk,
  rotateReady,
  scopeNote,
  statusSummary,
  stepAfterScopes,
  syncProblemText,
} from "./syncLogic.ts";

const view = (over: Partial<SyncView> = {}): SyncView => ({
  connection: { server_url: "https://sync.example.ts.net", device_id: "01J" },
  last_synced_at: null,
  pending: 0,
  scopes: [
    { scope: "profiles", enabled: true, held: null },
    { scope: "dictionary", enabled: true, held: null },
    { scope: "prompts", enabled: false, held: null },
  ],
  last_error: null,
  overwritten: [],
  running: false,
  needs_attention: false,
  key_version: 1,
  needs_key: false,
  rotating: false,
  ...over,
});

afterEach(() => setLang("ko"));

test("the history part always carries its cost sentence unless a hold explains it", () => {
  const off = scopeNote({ scope: "history", enabled: false, held: null });
  assert.equal(off?.tone, "info");
  assert.ok(off?.text.includes("모든 기기에 저장됩니다"));
  assert.deepEqual(scopeNote({ scope: "history", enabled: true, held: null }), off);
  const held = scopeNote({ scope: "history", enabled: true, held: { kind: "newer_schema", found: 2, supported: 1 } });
  assert.equal(held?.tone, "warn");
  assert.ok(held?.text.includes("앱을 업데이트하세요"));
  assert.equal(scopeNote({ scope: "profiles", enabled: true, held: null }), null);
  const missing = scopeNote({ scope: "history", enabled: true, held: { kind: "rejected", messages: ["x"], missing_language_packs: [] } });
  assert.ok(missing?.text.includes("기록을 만든 기기에서 다시 연결"));
  assert.deepEqual(missing?.details, []);
  assert.ok(scopeNote({ scope: "profiles", enabled: true, held: { kind: "rejected", messages: ["x"], missing_language_packs: [] } })?.text.includes("제공자를 추가"));
  setLang("en");
  assert.ok(scopeNote({ scope: "history", enabled: false, held: null })?.text.includes("every connected device"));
});

test("picks a problem text by kind and falls back for unknown kinds", () => {
  assert.ok(syncProblemText("unauthorized").includes("해제된 기기"));
  assert.ok(syncProblemText("insecure_http").includes("https"));
  assert.equal(syncProblemText("toString"), "동기화하지 못했습니다");
  setLang("en");
  assert.ok(syncProblemText("unreachable").includes("Could not reach"));
});

test("explains a hold and keeps the validation lines for a rejected scope", () => {
  const rejected = heldText({ kind: "rejected", messages: ["profiles.yaml: profiles[0].stt.remote: 없는 제공자"], missing_language_packs: [] });
  assert.ok(rejected.text.includes("이 기기의 설정과 맞지 않아"));
  assert.deepEqual(rejected.details, ["profiles.yaml: profiles[0].stt.remote: 없는 제공자"]);
  assert.ok(heldText({ kind: "newer_schema", found: 3, supported: 2 }).text.includes("버전 3"));
  assert.deepEqual(heldText({ kind: "unreadable" }).details, []);
});

test("a received value that picks a language pack missing here names only the pack id", () => {
  const only = heldText({ kind: "rejected", messages: [], missing_language_packs: ["ja"] });
  assert.equal(only.text, "이 기기에 없는 언어 팩을 사용하는 설정을 받았습니다: ja. 언어 팩을 가져오면 적용됩니다.");
  assert.deepEqual(only.details, []);
  // 다른 문제가 함께 있으면 일반 문구와 진단 줄이 뒤따른다.
  const both = heldText({ kind: "rejected", messages: ["profiles.yaml: profiles[1].stt.remote: 없는 제공자"], missing_language_packs: ["ja", "zh"] });
  assert.ok(both.text.startsWith("이 기기에 없는 언어 팩을 사용하는 설정을 받았습니다: ja, zh."), both.text);
  assert.ok(both.text.includes("제공자를 추가"), both.text);
  assert.deepEqual(both.details, ["profiles.yaml: profiles[1].stt.remote: 없는 제공자"]);
  assert.ok(scopeNote({ scope: "dictionary", enabled: true, held: { kind: "rejected", messages: [], missing_language_packs: ["ja"] } })?.text.includes("받았습니다: ja."));
  setLang("en");
  assert.equal(
    heldText({ kind: "rejected", messages: [], missing_language_packs: ["ja"] }).text,
    "Received settings that use the language pack ja, which is not on this device. Import that pack here and they apply.",
  );
});

test("summarises status with a tone that only warns on holds and errors", () => {
  assert.equal(statusSummary(view()).tone, "ok");
  assert.equal(statusSummary(view()).lastSynced, "기록 없음");
  const held = view({ scopes: [{ scope: "profiles", enabled: true, held: { kind: "unreadable" } }] });
  assert.equal(statusSummary(held).held, 1);
  assert.equal(statusSummary(held).tone, "warn");
  assert.equal(statusSummary(view({ last_error: { problem: "unreachable", since: 0 } })).tone, "error");
});

test("says which scopes lost local changes to another device", () => {
  assert.equal(overwrittenText([]), null);
  assert.equal(overwrittenText([{ scope: "dictionary", count: 0 }]), null);
  assert.equal(
    overwrittenText([
      { scope: "profiles", count: 2 },
      { scope: "dictionary", count: 1 },
    ]),
    "다른 기기에서 나중에 변경한 값을 적용함: 프로필 2개, 사전 1개",
  );
});

test("lists first-sync counts per scope", () => {
  assert.equal(
    firstSyncLine({ scope: "profiles", from_server: 2, kept_local: 0, removed_local: 1 }),
    "프로필: 서버 값 2개 적용, 이 기기에서 1개 삭제",
  );
  assert.equal(
    firstSyncLine({ scope: "prompts", from_server: 0, kept_local: 0, removed_local: 0 }),
    "프롬프트: 변경 없음",
  );
});

test("checks the passphrase length after NFC like the sync crate", () => {
  assert.equal(passphraseOk("짧은 문구"), false);
  assert.equal(passphraseOk("열두 글자를 넘는 긴 문구"), true);
  // 한글을 자모로 풀어 쓴(NFD) 입력도 NFC 글자 수로 센다.
  assert.equal(passphraseOk("가나다라마바사아자차카".normalize("NFD")), false);
});

test("accepts invite links and link codes only", () => {
  assert.equal(connectInputOk(" https://sync.example.ts.net/invite/abc-_9 "), true);
  assert.equal(connectInputOk("talkloft-sync:1?server=x"), true);
  assert.equal(connectInputOk("https://sync.example.ts.net"), false);
  assert.equal(connectInputOk(""), false);
});

test("only the device that made the account (invite) sets the recovery passphrase in the connect flow", () => {
  assert.equal(connectOrigin(" https://sync.example.ts.net/invite/abc "), "invite");
  assert.equal(connectOrigin("talkloft-sync:1?server=x"), "link");
  assert.equal(stepAfterScopes("invite"), "recovery");
  assert.equal(stepAfterScopes("link"), "first");
});

test("tells a recovery invite link apart from an invite link", () => {
  assert.ok(recoveryLinkOk(" https://sync.example.ts.net/recover/abc-_9 "));
  assert.ok(!recoveryLinkOk("https://sync.example.ts.net/invite/abc"));
  assert.ok(!recoveryLinkOk("https://sync.example.ts.net/recover/"));
  assert.ok(!connectInputOk("https://sync.example.ts.net/recover/abc"), "the connect card takes invites and link codes only");
});

test("asks for the passphrase when the key changed elsewhere or is missing here", () => {
  assert.equal(keyTrouble(view()), null);
  assert.equal(keyTrouble(view({ needs_key: true, key_version: null })), "missing");
  const changed = view({
    scopes: [
      { scope: "profiles", enabled: true, held: { kind: "key_version" } },
      { scope: "dictionary", enabled: true, held: { kind: "key_version" } },
    ],
  });
  assert.equal(keyTrouble(changed), "changed");
  assert.equal(keyTrouble(view({ connection: null, needs_key: true })), null);
  assert.ok(heldText({ kind: "key_version" }).text.includes("다시 연결"));
  setLang("en");
  assert.ok(heldText({ kind: "key_version" }).text.includes("recovery passphrase"));
});

test("every key rotation and recovery problem has its own text in both languages", () => {
  // host `SyncProblem::kind` 가 D-79 에 더한 값.
  const kinds = [
    "bad_recovery_link",
    "wrong_passphrase",
    "no_recovery_key",
    "recovery_stale",
    "stale_key",
    "key_conflict",
    "rotation_in_progress",
  ];
  for (const lang of ["ko", "en"] as const) {
    setLang(lang);
    const unknown = syncProblemText("no_such_kind");
    for (const kind of kinds) assert.notEqual(syncProblemText(kind), unknown, `${lang} ${kind}`);
  }
});

test("a device that had no key walks the connect flow after recovering it; an old-key device just merges", () => {
  assert.equal(flowAfterUnlock(true), "scopes");
  assert.equal(flowAfterUnlock(false), null);
});

test("키 바꾸기: 단추와 칸의 Enter 가 같은 판정을 쓴다 — 12자 미만이면 묻지 않고, 「없이 바꾸기」면 칸을 보지 않는다", () => {
  assert.equal(rotateReady(false, ""), false);
  assert.equal(rotateReady(false, "가".repeat(11)), false);
  assert.equal(rotateReady(false, "가".repeat(12)), true);
  assert.equal(rotateReady(true, ""), true);
});
