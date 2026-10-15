// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import { ROUTES } from "../bindings.ts";
import {
  diskShortfall,
  editRoute,
  hrefOf,
  onboardingRoute,
  downloadView,
  fromResult,
  lowSpecKey,
  modelFileText,
  parseRoute,
  permissionsJustGranted,
  permissionView,
  practiceOpen,
  readinessSummary,
  sectionOf,
  STEP_ORDER,
  stepNav,
  stepsToShow,
} from "./logic.ts";

test("src-tauri 가 여는 경로(바인딩 ROUTES)마다 그 화면이 열린다", () => {
  // 트레이 「내용 디버그 모드 켜짐」은 ROUTES.troubleshoot, 「기록」은 ROUTES.history, fix_last 는 편집 경로를 연다.
  assert.deepEqual(parseRoute(hrefOf(ROUTES.home)), { section: "home" });
  assert.deepEqual(parseRoute(hrefOf(ROUTES.history)), { section: "history" });
  assert.deepEqual(parseRoute(hrefOf(ROUTES.troubleshoot)), { section: "troubleshoot" });
  assert.deepEqual(parseRoute(hrefOf(ROUTES.onboarding)), { section: "onboarding", step: null });
  assert.deepEqual(parseRoute(hrefOf(onboardingRoute("model"))), { section: "onboarding", step: "model" });
  assert.deepEqual(parseRoute(hrefOf(editRoute("01ABC", "fix_last"))), { section: "edit", id: "01ABC", source: "fix_last" });
  // 일반 말고는 모두 다른 화면이다(한 경로가 일반으로 떨어지면 메뉴가 엉뚱한 화면을 연다).
  for (const key of ["history", "troubleshoot", "onboarding", "edit"]) {
    assert.notEqual(ROUTES[key], ROUTES.home, key);
  }
});

test("경로: src-tauri events::route 의 모양", () => {
  assert.deepEqual(parseRoute("#/"), { section: "home" });
  assert.deepEqual(parseRoute(""), { section: "home" });
  assert.deepEqual(parseRoute("#/history"), { section: "history" });
  assert.deepEqual(parseRoute("#/edit/01ABC/fix_last"), { section: "edit", id: "01ABC", source: "fix_last" });
  assert.deepEqual(parseRoute("#/edit/01ABC/history_edit"), { section: "edit", id: "01ABC", source: "history_edit" });
  assert.deepEqual(parseRoute("#/edit"), { section: "history" });
  assert.deepEqual(parseRoute("#/onboarding/model"), { section: "onboarding", step: "model" });
  assert.deepEqual(parseRoute("#/onboarding"), { section: "onboarding", step: null });
  assert.deepEqual(parseRoute("#/troubleshoot"), { section: "troubleshoot" });
  assert.deepEqual(parseRoute("#/nope"), { section: "home" });
  // 편집 창은 탐색 막대에서 「기록」 절이다.
  assert.equal(sectionOf(parseRoute("#/edit/x/fix_last")), "history");
});

const todo = (step, kind = "model_missing") => ({ step, item: { kind, model: "m" } });

test("전체 안내는 모든 단계, 빠진 것만 묻는 안내는 할 일 단계와 마지막 단계", () => {
  assert.deepEqual(stepsToShow(null, null), STEP_ORDER);
  const full = { completed: false, mode: "full", steps: [] };
  assert.deepEqual(stepsToShow(full, { ready: false, todos: [todo("model")] }), STEP_ORDER);
  const missing = { completed: false, mode: "missing_only", steps: [] };
  assert.deepEqual(stepsToShow(missing, { ready: false, todos: [todo("model"), todo("permissions")] }), [
    "permissions",
    "model",
    "try_elsewhere",
  ]);
  assert.deepEqual(stepsToShow(missing, { ready: true, todos: [] }), ["try_elsewhere"]);
});

test("단계 이동: 앞뒤, 모르는 단계면 처음", () => {
  assert.deepEqual(stepNav(STEP_ORDER, "model"), { current: "model", index: 3, prev: "microphone", next: "practice" });
  assert.deepEqual(stepNav(STEP_ORDER, null), { current: "intro", index: 0, prev: null, next: "permissions" });
  assert.deepEqual(stepNav(["model", "try_elsewhere"], "intro"), {
    current: "model",
    index: 0,
    prev: null,
    next: "try_elsewhere",
  });
  assert.equal(stepNav(STEP_ORDER, "try_elsewhere").next, null);
});

test("권한 상태 표시", () => {
  assert.deepEqual(permissionView("granted"), { label: "켜짐", tone: "ok" });
  assert.deepEqual(permissionView("denied"), { label: "꺼짐", tone: "error" });
  assert.equal(permissionView("not_determined").tone, "warn");
  assert.equal(permissionView(undefined).label, "확인 중");
});

test("마지막 권한이 켜진 순간에만 다음 단계로 간다", () => {
  const p = (accessibility, microphone) => ({ accessibility, microphone });
  assert.equal(permissionsJustGranted(p("denied", "granted"), p("granted", "granted")), true);
  // 처음 읽은 값이 이미 켜져 있으면 넘기지 않는다.
  assert.equal(permissionsJustGranted(null, p("granted", "granted")), false);
  assert.equal(permissionsJustGranted(p("granted", "granted"), p("granted", "granted")), false);
  // 하나만 켜졌으면 아직이다.
  assert.equal(permissionsJustGranted(p("denied", "not_determined"), p("granted", "not_determined")), false);
  // Windows 는 접근성이 필요 없다.
  assert.equal(permissionsJustGranted(p("not_required", "denied"), p("not_required", "granted")), true);
});

const status = (over = {}) => ({
  provider: "local",
  model: { id: "whisper-large-v3-turbo", name: "Whisper Large v3 Turbo", quant: "q8_0", size_bytes: 900, license: "MIT" },
  file: { state: "missing" },
  meets_spec: true,
  low_spec_alternative: null,
  disk_free_bytes: 10_000,
  ...over,
});

test("남은 공간이 모자랄 때만 모자란 양을 알린다", () => {
  assert.equal(diskShortfall(status()), null);
  assert.equal(diskShortfall(status({ disk_free_bytes: 400 })), 500);
  assert.equal(diskShortfall(status({ disk_free_bytes: null })), null);
  // 이미 받았으면 공간은 상관없다.
  assert.equal(diskShortfall(status({ disk_free_bytes: 1, file: { state: "ready" } })), null);
});

test("저사양 모델은 바꿀 설정 키를 안내한다", () => {
  assert.equal(lowSpecKey(status()), null);
  const alt = { id: "whisper-small", name: "Whisper Small", quant: "q8_0", size_bytes: 200, license: "MIT" };
  assert.equal(lowSpecKey(status({ low_spec_alternative: alt })), "stt.providers.local.model: whisper-small");
});

test("모델 파일 상태와 받기 진행", () => {
  assert.equal(modelFileText({ state: "ready" }).tone, "ok");
  assert.equal(modelFileText({ state: "external", exists: false }).tone, "error");
  assert.deepEqual(modelFileText({ state: "invalid", detail: "모델 x 없음" }), { label: "모델 x 없음", tone: "error" });
  assert.deepEqual(downloadView({ phase: "progress", downloaded: 250, total: 1000 }), {
    text: "받는 중 25%",
    percent: 25,
    tone: "info",
  });
  assert.equal(downloadView({ phase: "progress", downloaded: 5, total: null }).percent, null);
  assert.equal(downloadView({ phase: "failed", detail: "sha256 다름" }).text, "받지 못했어요: sha256 다름");
  assert.equal(downloadView({ phase: "retrying", attempt: 2 }).tone, "warn");
});

test("단축키 연습은 모델 할 일이 없을 때 열린다", () => {
  assert.equal(practiceOpen(null), false);
  assert.equal(practiceOpen({ ready: false, todos: [todo("model")] }), false);
  assert.equal(practiceOpen({ ready: false, todos: [todo("permissions", "accessibility_missing")] }), true);
});

test("준비 상태 요약은 트레이와 같은 말", () => {
  assert.deepEqual(readinessSummary({ ready: true, todos: [] }), { text: "준비됨", tone: "ok" });
  assert.deepEqual(readinessSummary({ ready: false, todos: [todo("model"), todo("permissions")] }), {
    text: "할 일 2개",
    tone: "warn",
  });
  assert.equal(readinessSummary(null).text, "확인 중");
});

test("명령 결과를 화면 상태로", () => {
  assert.deepEqual(fromResult({ status: "ok", data: 3 }), { state: "ready", data: 3 });
  assert.deepEqual(fromResult({ status: "error", error: "x" }), { state: "error", message: "x" });
});
