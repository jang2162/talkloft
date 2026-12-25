// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { afterEach, test } from "node:test";
import type { PipelineDisclosureView, RelayScreenView,
  SyncView, } from "../bindings.ts";
import { setLang } from "../i18n/index.ts";
import {
  askSyncRelay,
  checkLine,
  connectInputOk,
  disclosureLines,
  disconnectNotes,
  disconnectOutcome,
  gatewayReplaceText,
  gatewayUsersLine,
  integratedProfilesLine,
  leaveScopes,
  linkFailureLines,
  offerNoneText,
  offerStatusLine,
  offerVisible,
  relayConnectedLines,
  relayWanted,
  sharedFromResult,
  sharedRelayLine,
  showSyncRelayButton,
  settleDisconnect,
} from "./relayLogic.ts";

afterEach(() => setLang("ko"));

const disclosure = (over: Partial<PipelineDisclosureView> = {}): PipelineDisclosureView => ({
  relay: "home",
  relay_host: "relay.home.ts.net",
  audio: true,
  dictionary: true,
  style_and_instructions: true,
  selected_text: false,
  upstreams: null,
  cloud_vendors: [],
  ...over,
});

const view = (over: Partial<RelayScreenView> = {}): RelayScreenView => ({
  relay: { id: "home", base_url: "https://relay.home.ts.net", host: "relay.home.ts.net", in_use: true },
  integrated: false,
  integrated_profiles: [],
  disclosure: disclosure(),
  gateway_users: [],
  sync_connected: false,
  ...over,
});

test("연결 링크는 talkloft-relay: 로 시작해야 누를 수 있다", () => {
  assert.equal(connectInputOk("  talkloft-relay:1:abc:https://a"), true);
  assert.equal(connectInputOk("https://relay.home.ts.net"), false);
  assert.equal(connectInputOk(""), false);
});

test("전송 표시: 무엇이 어느 릴레이로 가는가(현재형), 연결 확인 전이면 그 안내", () => {
  assert.deepEqual(disclosureLines(disclosure()), [
    "음성, 사전과 말투·지시문이 릴레이(relay.home.ts.net)로 전송됩니다.",
    "서버 목록은 ‘연결 확인’ 뒤에 표시됩니다.",
  ]);
  assert.equal(
    disclosureLines(disclosure({ selected_text: true }))[0],
    "음성, 사전, 말투·지시문과 선택 텍스트가 릴레이(relay.home.ts.net)로 전송됩니다.",
  );
});

test("릴레이 주소 쓰기: 다른 주소를 덮을 때만 묻는다", () => {
  const gw = "https://relay.home.ts.net/v1";
  assert.equal(gatewayReplaceText(null, gw), null);
  assert.equal(gatewayReplaceText(gw, gw), null);
  assert.equal(
    gatewayReplaceText("http://100.64.0.9:8080/v1", gw),
    "주소(http://100.64.0.9:8080/v1)와 키를 릴레이 게이트웨이(https://relay.home.ts.net/v1)와 릴레이 토큰으로 변경합니다. 이전 주소로 되돌릴 수 없습니다.",
  );
});

test("전송 표시: 연결 확인 뒤 자체 서버 수와 클라우드 회사 이름", () => {
  const lines = disclosureLines(
    disclosure({
      upstreams: [
        { id: "gpu", role: "stt", vendor: null, host: "gpu:8080", retention: "unknown", status: "up" },
        { id: "gpu-llm", role: "llm", vendor: null, host: "gpu:11434", retention: "unknown", status: "down" },
        { id: "dg", role: "stt", vendor: "deepgram", host: "api.deepgram.com", retention: "not_stored", status: "unchecked" },
      ],
      cloud_vendors: ["deepgram"],
    }),
  );
  assert.deepEqual(lines.slice(1), [
    "릴레이가 알린 처리 방식: 자체 서버 2곳",
    "릴레이가 클라우드(Deepgram)도 사용합니다. 해당 회사의 정책에 따라 기록이 남을 수 있습니다.",
    "릴레이가 직접 알린 목록입니다. 신뢰하는 릴레이만 연결하세요.",
  ]);
});

test("연결 확인: 코드별 문구, 모르는 코드, 묶음을 읽지 못하는 릴레이", () => {
  assert.deepEqual(checkLine({ status: "failed", code: "unauthorized" }).tone, "error");
  assert.match(checkLine({ status: "failed", code: "unauthorized" }).text, /토큰/);
  assert.equal(checkLine({ status: "failed", code: "새 코드" }).text, "연결을 확인하지 못했습니다.");
  const old = checkLine({ status: "ok", relay_version: "0.3.0", protocol: 1, reads_bundle: false, disclosure: null });
  assert.equal(old.tone, "warn");
  assert.ok(old.warning);
  const ok = checkLine({ status: "ok", relay_version: "0.3.0", protocol: 1, reads_bundle: true, disclosure: null });
  assert.deepEqual([ok.text, ok.tone, ok.warning], ["연결됨 · 릴레이 0.3.0", "ok", null]);
});

test("부작용 ①: 통합 처리 프로필을 이름으로 알린다", () => {
  assert.equal(integratedProfilesLine(view()), null);
  assert.equal(
    integratedProfilesLine(view({ integrated_profiles: [{ id: "chat", name: "메신저", name_is_default: false }] })),
    "통합 처리를 선택한 프로필(메신저)은 이 설정과 상관없이 릴레이를 사용합니다.",
  );
});

test("해제 안내: 릴레이 서버 토큰, 동기화를 쓰면 동기화 기기 목록도", () => {
  assert.equal(disconnectNotes(view()).length, 1);
  const both = disconnectNotes(view({ sync_connected: true }));
  assert.equal(both.length, 2);
  assert.match(both[0]!, /device revoke/);
  assert.match(both[1]!, /동기화/);
  assert.equal(gatewayUsersLine([]), null);
  assert.equal(
    gatewayUsersLine([{ part: "stt", provider: "remote" }]),
    "연결을 해제하면 릴레이 주소를 쓰는 제공자(음성 인식 remote)의 키가 삭제됩니다.",
  );
});

test("영어 문구도 같은 꼴이다", () => {
  setLang("en");
  assert.equal(
    disclosureLines(disclosure())[0],
    "Your spoken audio, the dictionary and style and instructions are sent to the relay (relay.home.ts.net).",
  );
  assert.match(disconnectNotes(view({ sync_connected: true }))[1]!, /device list on the “Sync” screen/);
});

const offer = (over: Record<string, unknown> = {}) =>
  ({ status: "offer", host: "home.ts.net", disclosure: disclosure(), preselected: true, already_used: false, ...over }) as never;
const removed = [{ part: "llm" as const, provider: "local" }];

test("제안: 있고 아직 안 쓸 때만 보이고, 처음 값은 preselected 를 따른다", () => {
  assert.equal(offerVisible(offer()), true);
  assert.equal(offerVisible(offer({ already_used: true })), false);
  assert.equal(offerVisible({ status: "none", code: "connect" }), false);
  assert.equal(offerVisible(null), false);
  assert.equal(relayWanted(offer(), null), true);
  assert.equal(relayWanted(offer({ preselected: false }), null), false);
  assert.equal(relayWanted(offer({ preselected: false }), true), true);
  assert.equal(relayWanted(offer(), false), false);
  assert.equal(relayWanted(null, true), false);
});

test("「다음」: 고른 때에만 릴레이를 쓰고, 실패해도 릴레이만 실패했다고 알린다", async () => {
  let calls = 0;
  const fail = async () => {
    calls += 1;
    return { status: "error" as const, error: { kind: "keychain" as const } };
  };
  assert.equal(await leaveScopes(false, fail), null);
  assert.equal(calls, 0);
  const notice = await leaveScopes(true, fail);
  assert.equal(calls, 1);
  assert.equal(notice?.tone, "error");
  assert.match(notice!.text, /동기화는 연결했지만 릴레이는/);
  assert.match(notice!.text, /‘릴레이’에서 다시/);
  assert.match(notice!.text, /키체인/);
  const done = await leaveScopes(true, async () => ({
    status: "ok" as const,
    data: { status: "connected" as const, reconnected: false, replaced_other: true, keys_removed: removed, view: view() },
  }));
  assert.equal(done?.tone, "warn");
  assert.match(done!.text, /정리 local/);
  assert.match(done!.text, /이전 릴레이 서버에 이 기기가 남아.*기기 해제를 요청/);
});

test("연결 실패 셋은 서로 다른 할 일을 알리고, 지운 키의 제공자도 알린다", () => {
  const keyRequired = linkFailureLines({ status: "key_required", providers: ["dg"] }).join(" ");
  assert.match(keyRequired, /dg/);
  assert.match(keyRequired, /키를 변경한/);
  const notApplied = linkFailureLines({ status: "not_applied", reason: { code: "llm_provider", provider: "gate" }, replaced_other: false, keys_removed: removed, view: view() }).join(" ");
  assert.match(notApplied, /LLM 제공자 gate/);
  assert.match(notApplied, /설정 오류를 수정하고 다시 연결/);
  assert.match(notApplied, /정리 local/);
  const notStored = linkFailureLines({ status: "token_not_stored", replaced_other: false, keys_removed: removed, view: view() }).join(" ");
  assert.match(notStored, /다시 연결/);
  assert.doesNotMatch(notStored, /설정 오류/);
  assert.match(notStored, /정리 local/);
});

test("연결 결과: 지운 키가 있으면 그 제공자를 알린다", () => {
  const lines = relayConnectedLines({ status: "connected", reconnected: true, replaced_other: false, keys_removed: removed, view: view() });
  assert.equal(lines.length, 2);
  assert.match(lines[1]!, /정리 local/);
});

test("제안이 없는 까닭과 「동기화 서버의 릴레이 쓰기」 단추", () => {
  assert.match(offerNoneText("no_relay"), /사용할 수 있는 릴레이가 없습니다/);
  assert.match(offerNoneText("connect"), /연결하지 못했습니다/);
  assert.match(offerNoneText("unreachable"), /서버에 연결하지 못했습니다/);
  const synced = view({ sync_connected: true });
  assert.equal(showSyncRelayButton(synced, false), true);
  assert.equal(showSyncRelayButton(synced, true), false);
  assert.equal(showSyncRelayButton(synced, null), false);
  assert.equal(showSyncRelayButton(view(), false), false);
});

test("동기화와 같은 토큰을 릴레이가 거절하면 새 연결 링크가 아니라 운영자·다시 연결을 안내한다", () => {
  const rejected = { status: "failed" as const, code: "unauthorized" };
  assert.match(checkLine(rejected).text, /새 연결 링크/);
  assert.match(checkLine(rejected, true).text, /서버 운영자.*동기화 연결을 해제하고/);
  assert.doesNotMatch(checkLine(rejected, true).text, /연결 링크/);
  assert.equal(checkLine({ status: "failed", code: "connect" }, true).text, checkLine({ status: "failed", code: "connect" }).text);
});

test("릴레이 없음 안내는 꺼져 있을 수 있음과 물어볼 곳을 말한다", () => {
  assert.match(offerNoneText("no_relay"), /사용할 수 있는 릴레이가 없습니다.*서버 운영자/);
});

test("끊기가 막혀도 먼저 끊은 릴레이로 키를 잃은 제공자를 알린다", () => {
  const blocked = disconnectOutcome({ status: "relay_blocked", error: { kind: "keychain" }, errors: [], keyless_providers: ["gw"] }, false);
  assert.match(blocked.keys!, /제공자\(gw\)/);
});

test("같은 기기 토큰의 릴레이: 해제하면 동기화와 릴레이가 함께 해제긴다고 적는다", () => {
  const synced = view({ sync_connected: true });
  const shared = disconnectNotes(synced, ["home"]).join(" ");
  assert.match(shared, /동기화와 릴레이가 함께 해제/);
  assert.doesNotMatch(shared, /기기 목록이 둘/);
  assert.equal(sharedRelayLine({ relays: [], keyless_providers: [] }), null);
  assert.match(sharedRelayLine({ relays: ["home"], keyless_providers: [] })!, /home/);
  assert.match(sharedRelayLine({ relays: ["home"], keyless_providers: ["gw"] })!, /home[\s\S]*제공자\(gw\)/);
});

test("다른 릴레이를 바꾸다 실패해도 옛 기기 해제를 요청하라고 알린다", () => {
  for (const status of ["not_applied", "token_not_stored"] as const) {
    const base = { status, reason: null, keys_removed: [], view: view() };
    assert.match(linkFailureLines({ ...base, replaced_other: true }).join(" "), /이전 릴레이 서버에 이 기기가 남아.*기기 해제/);
    assert.doesNotMatch(linkFailureLines({ ...base, replaced_other: false }).join(" "), /옛 릴레이/);
  }
});

test("연결 흐름의 제안 자리: 묻는 중과 no_relay 밖의 실패에만 한 줄", () => {
  assert.equal(offerStatusLine(null), "확인 중");
  assert.match(offerStatusLine({ status: "none", code: "timeout" })!, /‘릴레이’에서 다시/);
  assert.match(offerStatusLine({ status: "none", code: "command" })!, /‘릴레이’에서 다시/);
  assert.equal(offerStatusLine({ status: "none", code: "no_relay" }), null);
  assert.equal(offerStatusLine(offer({ already_used: true })), null);
});

test("함께 끊기는 릴레이를 읽지 못하면 모름이라 단추를 숨긴다", () => {
  assert.deepEqual(sharedFromResult({ status: "ok", data: { relays: ["home"], keyless_providers: [] } }), ["home"]);
  assert.equal(sharedFromResult({ status: "error" }), null);
});

test("동기화 끊기의 결과: 막힌 까닭, 이미 끊은 릴레이, 「그래도 끊기」의 토큰 안내", () => {
  const blocked = disconnectOutcome({ status: "relay_blocked", error: { kind: "keychain" }, errors: [], keyless_providers: [] }, false);
  assert.equal(blocked.kind, "blocked");
  assert.match(blocked.text, /키체인/);
  const failed = disconnectOutcome({ status: "sync_failed", error: { kind: "keychain" }, relays: ["home"], keyless_providers: [] }, false);
  assert.equal(failed.kind, "failed");
  assert.match(failed.text, /키체인.*릴레이\(home\) 연결은 이미 해제했습니다/);
  const done = disconnectOutcome({ status: "disconnected", revoked: true, keyless_providers: [] }, false);
  assert.deepEqual(done, { kind: "done", text: "연결을 해제했습니다." });
  assert.match(disconnectOutcome({ status: "disconnected", revoked: true, keyless_providers: [] }, true).text, /릴레이 토큰이 이 기기에 남아/);
});

test("끊기: 설정에 없는 사본을 지워 키를 잃은 제공자를 알린다(D-93)", () => {
  const done = disconnectOutcome({ status: "disconnected", revoked: true, keyless_providers: ["gw"] }, false);
  assert.equal(done.text, "연결을 해제했습니다. 제공자(gw)의 키를 삭제했습니다.");
  const failed = disconnectOutcome({ status: "sync_failed", error: { kind: "keychain" }, relays: [], keyless_providers: ["gw"] }, false);
  assert.match(failed.text, /제공자\(gw\)의 키를 삭제했습니다/);
  assert.doesNotMatch(failed.text, /릴레이\(\)/);
});

test("끊기는 어느 결과든 상태를 다시 읽는다. 막힘·못 끊음·명령 오류도", async () => {
  const fresh = { connection: null } as unknown as SyncView;
  let reads = 0;
  const read = async () => {
    reads += 1;
    return { status: "ok" as const, data: fresh };
  };
  const results = [
    { status: "ok" as const, data: { status: "disconnected" as const, revoked: true, keyless_providers: [] } },
    { status: "ok" as const, data: { status: "relay_blocked" as const, error: { kind: "keychain" as const }, errors: [], keyless_providers: [] } },
    { status: "ok" as const, data: { status: "sync_failed" as const, error: { kind: "keychain" as const }, relays: ["home"], keyless_providers: [] } },
    { status: "error" as const, error: { kind: "keychain" as const } },
  ];
  const settled = [];
  for (const result of results) settled.push(await settleDisconnect(result, false, read));
  assert.equal(reads, 4);
  assert.deepEqual(settled.map((s) => s.kind), ["done", "blocked", "failed", "failed"]);
  assert.ok(settled.every((s) => s.view === fresh));
  assert.match(settled[3]!.text, /키체인/);
  const unread = await settleDisconnect(results[0]!, false, async () => ({ status: "error" as const }));
  assert.equal(unread.view, null);
});

const tick = () => new Promise((done) => setImmediate(done));

/** `askSyncRelay` 를 손으로 답하는 두 명령으로 돌린다. */
function asking() {
  const calls: string[] = [];
  const got: unknown[] = [];
  let answer!: (result: { status: "ok"; data: { relays: string[]; keyless_providers: string[] } }) => void;
  let fail!: (error: Error) => void;
  const cancel = askSyncRelay(
    {
      shared: () => {
        calls.push("shared");
        return new Promise((resolve, reject) => {
          answer = resolve;
          fail = reject;
        });
      },
      inUse: async () => {
        calls.push("inUse");
        return { status: "ok" as const, data: true };
      },
    },
    { shared: (ids) => got.push(ids), inUse: (value) => got.push(value) },
  );
  const ok = () => answer({ status: "ok", data: { relays: ["home"], keyless_providers: [] } });
  return { calls, got, cancel, ok, fail: () => fail(new Error("keychain")) };
}

test("동기화 릴레이 묻기: 첫 명령이 끝난 뒤에 둘째를 부른다", async () => {
  const a = asking();
  await tick();
  assert.deepEqual(a.calls, ["shared"]);
  a.ok();
  await tick();
  assert.deepEqual(a.calls, ["shared", "inUse"]);
  assert.deepEqual(a.got, [["home"], true]);
});

test("동기화 릴레이 묻기: 첫째가 실패해도 둘째를 부른다", async () => {
  const a = asking();
  a.fail();
  await tick();
  assert.deepEqual(a.calls, ["shared", "inUse"]);
  assert.deepEqual(a.got, [null, true]);
});

test("동기화 릴레이 묻기: 그만둔 뒤의 늦은 답은 버린다", async () => {
  const a = asking();
  a.cancel();
  a.ok();
  await tick();
  assert.deepEqual(a.calls, ["shared"]);
  assert.deepEqual(a.got, []);
});
