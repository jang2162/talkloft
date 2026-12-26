// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { UpdateView } from "../bindings.ts";
import { setLang } from "../i18n/index.ts";
import { checkDisabled, homeUpdateNotice, lastCheckedText, restartPrompt, updateStatus } from "./updateLogic.ts";

function view(over: Partial<UpdateView>): UpdateView {
  return {
    current_version: "0.1.0",
    configured: true,
    auto_check: false,
    channel: "stable",
    last_checked_ms: null,
    phase: { kind: "idle" },
    restart_offer: false,
    restart_waiting: false,
    ...over,
  };
}

test("녹음·처리·미리보기 중이면 재시작 단추를 보이지 않고 기다린다는 줄만 보인다", () => {
  const ready = { kind: "ready", version: "0.2.0" } as const;
  assert.equal(restartPrompt(view({ phase: ready, restart_offer: false, restart_waiting: true })), "waiting");
  assert.equal(restartPrompt(view({ phase: ready, restart_offer: true })), "offer");
  assert.equal(restartPrompt(view({ phase: { kind: "up_to_date" } })), null);
});

test("서명이 맞지 않으면 설치하지 않았다는 까닭을 오류로 보인다(한·영)", () => {
  const failed = { kind: "failed", reason: { kind: "bad_signature" } } as const;
  setLang("ko");
  const ko = updateStatus(failed);
  assert.equal(ko.tone, "error");
  assert.match(ko.text, /서명/);
  assert.match(ko.text, /설치하지 않았습니다/);
  setLang("en");
  const en = updateStatus(failed);
  assert.equal(en.tone, "error");
  assert.match(en.text, /signature/);
  assert.match(en.text, /wasn't installed/);
  setLang("ko");
});

test("받는 중에는 판과 비율을, 받아 두었으면 재시작하면 적용된다고 보인다", () => {
  assert.match(updateStatus({ kind: "downloading", version: "0.2.0", percent: 40 }).text, /0\.2\.0.*40%/);
  assert.match(updateStatus({ kind: "downloading", version: "0.2.0", percent: null }).text, /0\.2\.0/);
  assert.match(updateStatus({ kind: "ready", version: "0.2.0" }).text, /다시 시작/);
});

test("확인·받는 중·받아 둔 동안은 확인 단추를 막는다", () => {
  assert.equal(checkDisabled({ kind: "checking" }), true);
  assert.equal(checkDisabled({ kind: "downloading", version: "0.2.0", percent: null }), true);
  assert.equal(checkDisabled({ kind: "ready", version: "0.2.0" }), true);
  assert.equal(checkDisabled({ kind: "idle" }), false);
  assert.equal(checkDisabled({ kind: "failed", reason: { kind: "network" } }), false);
});

test("홈 알림은 받아 둔 새 판이 있을 때 보인다", () => {
  assert.equal(homeUpdateNotice(null), null);
  assert.equal(homeUpdateNotice(view({ phase: { kind: "up_to_date" } })), null);
  const ready = homeUpdateNotice(view({ phase: { kind: "ready", version: "0.2.0" } }));
  assert.match(ready?.text ?? "", /0\.2\.0/);
  assert.equal(ready?.tone, "ok");
});

test("지난 실행이 설치하지 못한 새 판은 정보와 홈이 까닭과 함께 보이고, 다시 확인할 수 있다(한·영)", () => {
  const phase = { kind: "install_failed", version: "0.2.0", reason: { kind: "read_only_location" } } as const;
  assert.match(updateStatus(phase).text, /0\.2\.0.*설치하지 못했습니다.*응용 프로그램/);
  assert.deepEqual(homeUpdateNotice(view({ phase })), updateStatus(phase));
  assert.equal(updateStatus(phase).tone, "warn");
  assert.equal(checkDisabled(phase), false);
  setLang("en");
  assert.match(updateStatus(phase).text, /0\.2\.0 wasn't installed.*Applications folder/);
  setLang("ko");
});

test("한 번도 확인하지 않았으면 그렇다고 보인다", () => {
  assert.match(lastCheckedText(null), /확인 기록 없음/);
  assert.doesNotMatch(lastCheckedText(Date.UTC(2026, 11, 3)), /확인 기록 없음/);
});
