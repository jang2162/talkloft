import assert from "node:assert/strict";
import { test } from "node:test";
import type { Account } from "./types.ts";
import { bytesText, durationText, fieldNotes, inputOf, levelOf, limitsBody, monthText, overLines, upstreamText, usageFacts } from "./usageLogic.ts";

const HOUR = 3_600_000;
const none = { audio_ms: 0, tokens: 0, estimated_tokens: 0 };
const RESET = Date.UTC(2027, 0, 1);
const account = (over: Partial<Account> = {}): Account => ({
  id: "a",
  name: "가",
  created_at: 0,
  relay_enabled: true,
  has_recovery_key: true,
  rows: 1,
  storage_bytes: 0,
  last_seen_at: null,
  devices: [],
  usage: { audio_ms: 0, tokens: 0, estimated_tokens: 0, gone: none },
  limits: {},
  ...over,
});
const texts = (a: Account) => usageFacts(a).map((f) => f.text);

test("길이와 크기", () => {
  assert.deepEqual([0, 59_000, 60_000, HOUR, HOUR + 720_000].map(durationText), ["0분", "1분 미만", "1분", "1시간", "1시간 12분"]);
  assert.deepEqual([1, 999_000, 1_240_000, 2_500_000_000].map(bytesText), ["1 KB", "999 KB", "1.2 MB", "2.5 GB"]);
});

test("한도가 없으면 쓴 것만 한 줄, 쓰지 않았으면 아무것도 없다", () => {
  assert.deepEqual(texts(account()), []);
  const used = account({ storage_bytes: 1_240_000, usage: { audio_ms: 72 * 60_000, tokens: 48_200, estimated_tokens: 5, gone: none } });
  assert.deepEqual(texts(used), ["이번 달 음성 1시간 12분, 토큰 48,200(추정 포함)", "저장량 1.2 MB"]);
  assert.deepEqual(overLines(used, RESET), []);
});

test("한도는 같아진 때부터 넘은 것이고 기기 수만 다르다", () => {
  assert.equal(levelOf("tokens", 79, 100), "ok");
  assert.equal(levelOf("tokens", 80, 100), "near");
  assert.equal(levelOf("tokens", 100, 100), "over");
  assert.equal(levelOf("audio_ms", 0, 0), "over");
  assert.equal(levelOf("devices", 5, 5), "ok");
  assert.equal(levelOf("devices", 6, 5), "over");
});

test("릴레이가 꺼진 계정은 릴레이의 한도를 넘었다고 알리지 않는다", () => {
  const over = { limits: { audio_ms: 1, storage_bytes: 1 }, storage_bytes: 2, usage: { ...none, audio_ms: 2, gone: none } };
  assert.equal(overLines(account(over), RESET).length, 2);
  assert.equal(overLines(account({ ...over, relay_enabled: false }), RESET).length, 1);
});

test("창의 빈 칸은 제한 없음, 0은 0이다", () => {
  const input = inputOf({ audio_ms: 30 * HOUR, storage_bytes: 200_000_000 });
  assert.equal(input.audio_ms, "30");
  assert.equal(input.storage_bytes, "200");
  assert.deepEqual(limitsBody({ ...input, audio_ms: "", tokens: "0" }), {
    audio_ms: null,
    tokens: 0,
    storage_bytes: 200_000_000,
    devices: null,
    concurrent: null,
    requests_per_minute: null,
  });
});

test("이미 넘은 값을 넣으면 저장하기 전에 알린다", () => {
  const a = account({ usage: { audio_ms: 27 * HOUR, tokens: 0, estimated_tokens: 0, gone: none } });
  const warned = (hours: string) => fieldNotes(a, { ...inputOf({}), audio_ms: hours }, RESET)[0].warning;
  assert.equal(warned(""), null);
  assert.equal(warned("28"), null);
  assert.match(warned("27")!, /이미 이 값을 넘었습니다/);
});

test("막아 둔 한도 0은 넘은 것이 아니다", () => {
  const blocked = account({ limits: { audio_ms: 0 } });
  assert.deepEqual(texts(blocked), ["이번 달 음성 사용할 수 없음(한도 0)"]);
  assert.deepEqual(overLines(blocked, RESET), []);
});

test("기기의 이번 달: 쓰지 않았으면 적지 않는다", () => {
  assert.equal(monthText(none), null);
  assert.equal(monthText({ audio_ms: 30_000, tokens: 1200, estimated_tokens: 1 }), "이번 달 음성 1분 미만, 토큰 1,200(추정 포함)");
});

test("추론 서버의 호출: 0인 것은 적지 않는다", () => {
  const row = { role: "llm" as const, upstream: "x", calls: 1380, failed_calls: 0, unknown_token_calls: 0, audio_ms: 0, input_tokens: 10, output_tokens: 2, estimated_tokens: 0 };
  assert.equal(upstreamText(row), "이번 달 호출 1,380회 · 토큰 입력 10, 출력 2");
  assert.match(upstreamText({ ...row, failed_calls: 3, unknown_token_calls: 2, estimated_tokens: 1 }), /실패 3회.*추정 포함.*모르는 호출 2회/);
});
