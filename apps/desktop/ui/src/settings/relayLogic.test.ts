// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { afterEach, test } from "node:test";
import type { PipelineDisclosureView, RelayScreenView } from "../bindings.ts";
import { setLang } from "../i18n/index.ts";
import {
  checkLine,
  connectInputOk,
  disclosureLines,
  disconnectNotes,
  gatewayReplaceText,
  gatewayUsersLine,
  integratedProfilesLine,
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
    "말한 오디오, 사전과 말투·지시문이 릴레이(relay.home.ts.net)로 전송돼요.",
    "업스트림 목록은 「연결 확인」 뒤에 보여요.",
  ]);
  assert.equal(
    disclosureLines(disclosure({ selected_text: true }))[0],
    "말한 오디오, 사전, 말투·지시문과 선택 텍스트 맥락이 릴레이(relay.home.ts.net)로 전송돼요.",
  );
});

test("릴레이 주소 쓰기: 다른 주소를 덮을 때만 묻는다", () => {
  const gw = "https://relay.home.ts.net/v1";
  assert.equal(gatewayReplaceText(null, gw), null);
  assert.equal(gatewayReplaceText(gw, gw), null);
  assert.equal(
    gatewayReplaceText("http://100.64.0.9:8080/v1", gw),
    "지금 주소(http://100.64.0.9:8080/v1)를 릴레이 게이트웨이(https://relay.home.ts.net/v1)로 바꾸고 키도 릴레이 토큰으로 바꿔요. 앞 주소는 되돌릴 수 없어요.",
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
    "릴레이는 자체 서버 2곳으로 처리한다고 알려요.",
    "릴레이는 클라우드(Deepgram)도 쓴다고 알려요. 그 회사의 정책대로 기록이 남을 수 있어요.",
    "업스트림 목록은 릴레이의 자기 신고예요. 릴레이가 놓인 기기를 믿을 수 있어야 해요.",
  ]);
});

test("연결 확인: 코드별 문구, 모르는 코드, 묶음을 읽지 못하는 릴레이", () => {
  assert.deepEqual(checkLine({ status: "failed", code: "unauthorized" }).tone, "error");
  assert.match(checkLine({ status: "failed", code: "unauthorized" }).text, /토큰/);
  assert.equal(checkLine({ status: "failed", code: "새 코드" }).text, "연결을 확인하지 못했어요.");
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
    "통합 처리를 고른 프로필(메신저)은 이 칸과 상관없이 릴레이를 써요.",
  );
});

test("해제 안내: 릴레이 서버 토큰, 동기화를 쓰면 동기화 기기 목록도", () => {
  assert.equal(disconnectNotes(view()).length, 1);
  const both = disconnectNotes(view({ sync_connected: true }));
  assert.equal(both.length, 2);
  assert.match(both[0]!, /token revoke/);
  assert.match(both[1]!, /동기화/);
  assert.equal(gatewayUsersLine([]), null);
  assert.equal(
    gatewayUsersLine([{ part: "stt", provider: "remote" }]),
    "릴레이 주소를 쓰는 제공자(음성 인식 remote)는 끊으면 키가 없어져요.",
  );
});

test("영어 문구도 같은 꼴이다", () => {
  setLang("en");
  assert.equal(
    disclosureLines(disclosure())[0],
    "Your spoken audio, the dictionary and style and instructions are sent to the relay (relay.home.ts.net).",
  );
  assert.match(disconnectNotes(view({ sync_connected: true }))[1]!, /two device lists/);
});
