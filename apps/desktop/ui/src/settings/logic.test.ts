// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import { ROUTES } from "../bindings.ts";
import {
  afterGrant,
  GRANT_SETTLE_MS,
  hotkeysFailing,
  diskShortfall,
  editRoute,
  hrefOf,
  onboardingRoute,
  downloadView,
  fromResult,
  capturedHotkey,
  hotkeyRecordingText,
  captureSession,
  commandGate,
  deviceChoices,
  askMicrophone,
  lowSpecOffer,
  microphoneAction,
  previewAfterAsking,
  recordThenAdvance,
  singleFlight,
  withMicRequest,
  pickResultView,
  combinePickResults,
  savePicksInOrder,
  stepTitle,
  modelFileText,
  offerRestartForAccessibility,
  parseRoute,
  permissionsJustGranted,
  permissionView,
  practiceOpen,
  practiceTasks,
  readinessSummary,
  sectionOf,
  settingsTrip,
  STEP_ORDER,
  stepNav,
  stepsToShow,
  stepMark,
  stepProgress,
  permissionCard,
  pickSaveResult,
  pickWrote,
} from "./logic.ts";

test("src-tauri 가 여는 경로(바인딩 ROUTES)마다 그 화면이 열린다", () => {
  // 트레이 「내용 디버그 모드 켜짐」은 ROUTES.troubleshoot, 「기록」은 ROUTES.history, fix_last 는 편집 경로를 연다.
  assert.deepEqual(parseRoute(hrefOf(ROUTES.home)), { section: "home" });
  assert.deepEqual(parseRoute(hrefOf(ROUTES.history)), { section: "history" });
  assert.deepEqual(parseRoute(hrefOf(ROUTES.troubleshoot)), { section: "troubleshoot" });
  // 1단계 설정 화면의 묶음(config.md 「1단계 설정 화면」).
  assert.deepEqual(parseRoute(hrefOf(ROUTES.settings)), { section: "settings" });
  assert.deepEqual(parseRoute(hrefOf(ROUTES.dictionary)), { section: "dictionary" });
  assert.deepEqual(parseRoute(hrefOf(ROUTES.playground)), { section: "playground" });
  assert.deepEqual(parseRoute(hrefOf(ROUTES.api_keys)), { section: "api_keys" });
  assert.deepEqual(parseRoute(hrefOf(ROUTES.transfer)), { section: "transfer" });
  assert.deepEqual(parseRoute(hrefOf(ROUTES.onboarding)), { section: "onboarding", step: null });
  assert.deepEqual(parseRoute(hrefOf(onboardingRoute("model"))), { section: "onboarding", step: "model" });
  assert.deepEqual(parseRoute(hrefOf(editRoute("01ABC", "fix_last"))), { section: "edit", id: "01ABC", source: "fix_last" });
  // 일반 말고는 모두 다른 화면이다(한 경로가 일반으로 떨어지면 메뉴가 엉뚱한 화면을 연다).
  for (const key of ["history", "troubleshoot", "onboarding", "edit", "settings", "dictionary", "api_keys", "transfer", "about"]) {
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
  // 전체 안내의 마지막은 업데이트 자동 확인이고, 빠진 것만 묻는 안내의 마지막은 다른 앱에서 해 보기다(「마치기」 자리).
  assert.equal(stepNav(STEP_ORDER, "try_elsewhere").next, "updates");
  assert.equal(stepNav(STEP_ORDER, "updates").next, null);
  assert.equal(stepNav(["model", "try_elsewhere"], "try_elsewhere").next, null);
});

test("9단계 업데이트 자동 확인은 마지막이고, 빠진 것만 묻는 안내에는 없다(기존 사용자는 꺼짐 그대로)", () => {
  assert.equal(STEP_ORDER.at(-1), "updates");
  assert.equal(stepTitle("updates"), "업데이트");
  const missing = { completed: false, mode: "missing_only", steps: [] };
  assert.ok(!stepsToShow(missing, { ready: false, todos: [todo("model")] }).includes("updates"));
  assert.ok(!stepsToShow(missing, { ready: true, todos: [] }).includes("updates"));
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

test("권한이 켜진 뒤: 단축키 감시가 돌 때만 넘기고, 못 켰으면 머물러 「앱 다시 시작」", () => {
  const p = (accessibility, microphone = "granted") => ({ accessibility, microphone });
  const r = (...kinds) => ({ ready: kinds.length === 0, todos: kinds.map((k) => todo("permissions", k)) });
  const settled = GRANT_SETTLE_MS;
  // ① 접근성 켜짐 + 감시 돎(준비 상태에 권한·감시 할 일이 없다) → 넘긴다. 다른 할 일(모델)은 상관없다.
  assert.equal(afterGrant(p("granted"), r(), 0), "advance");
  assert.equal(afterGrant(p("granted"), r("model_missing"), 0), "advance");
  // ② 접근성 켜짐 + 감시 실패 → 넘기지 않는다. 백엔드가 등록을 다시 해 볼 틈 동안은 기다리고, 그 뒤 「앱 다시 시작」.
  assert.equal(afterGrant(p("granted"), r("hotkeys_not_started"), 0), "wait");
  assert.equal(afterGrant(p("granted"), r("hotkeys_not_started"), settled - 1), "wait");
  assert.equal(afterGrant(p("granted"), r("hotkeys_not_started"), settled), "restart");
  // 켜진 순간 이미 감시 실패가 보이고 있었으면(마이크가 마지막) 유예 없이 「앱 다시 시작」 — 숨었다 나오지 않게.
  assert.equal(afterGrant(p("granted"), r("hotkeys_not_started"), 0, true), "restart");
  assert.equal(hotkeysFailing(r("hotkeys_not_started")), true);
  assert.equal(hotkeysFailing(r("accessibility_missing")), false);
  assert.equal(hotkeysFailing(null), false);
  // 백엔드가 아직 권한 변화를 보지 못했거나 준비 상태를 아직 받지 못했으면 기다린다.
  assert.equal(afterGrant(p("granted"), r("accessibility_missing"), settled * 10), "wait");
  assert.equal(afterGrant(p("granted"), null, settled * 10), "wait");
  // ③ 접근성 꺼짐(다시 꺼졌다) → 넘기지 않는다.
  assert.equal(afterGrant(p("denied"), r("accessibility_missing"), settled), "wait");
  assert.equal(afterGrant(p("granted", "denied"), r(), settled), "wait");
  // 접근성이 없는 OS(Windows)는 마이크만 보고 넘긴다.
  assert.equal(afterGrant(p("not_required"), r("hotkeys_not_started"), 0), "advance");
});

test("마이크 요청의 답이 허용이면 1초 읽기가 「아직 묻지 않음」이어도 켜짐이고, 마지막 권한이면 넘김 판정을 탄다", () => {
  const polled = { accessibility: "granted", microphone: "not_determined" };
  const answered = (result) => ({ state: "answered", result });
  const r = (...kinds) => ({ ready: false, todos: kinds.map((k) => todo("permissions", k)) });
  const before = withMicRequest(polled, { state: "requesting" });
  assert.equal(before.microphone, "not_determined");
  const after = withMicRequest(polled, answered("granted"));
  assert.equal(after.microphone, "granted");
  assert.equal(permissionView(after.microphone).label, "켜짐");
  // 마이크가 마지막 권한이었다 → 이번에 켜졌다(D-37 「마지막 권한이 이번에 켜졌고…」). 준비 상태가 아직 마이크를
  // 「아직 묻지 않음」으로 세고 있어도 넘김 판정은 감시만 본다.
  assert.equal(permissionsJustGranted(before, after), true);
  assert.equal(afterGrant(after, r("microphone_not_asked"), 0), "advance");
  // 감시가 이미 실패하고 있었으면 넘기지 않고 「앱 다시 시작」(D-37).
  assert.equal(afterGrant(after, r("hotkeys_not_started"), 0, true), "restart");
  // 접근성이 아직 꺼져 있으면 마이크가 켜져도 넘기지 않는다.
  const axOff = withMicRequest({ accessibility: "denied", microphone: "not_determined" }, answered("granted"));
  assert.equal(permissionsJustGranted(withMicRequest(axOff, { state: "idle" }), axOff), false);
  // 읽은 값이 정해져 있으면 읽은 값을 따른다(실행 중에 시스템 설정에서 바꿨다). 시간 제한으로 「아직 묻지 않음」을
  // 돌려받았으면 덮지 않는다.
  assert.equal(withMicRequest({ accessibility: "granted", microphone: "denied" }, answered("granted")).microphone, "denied");
  assert.equal(withMicRequest(polled, answered("not_determined")).microphone, "not_determined");
  assert.equal(withMicRequest(polled, { state: "idle" }).microphone, "not_determined");
});

test("마이크 요청의 답이 거부면 「설정 열기」", () => {
  const answered = { state: "answered", result: "denied" };
  const mic = withMicRequest({ accessibility: "granted", microphone: "not_determined" }, answered).microphone;
  assert.equal(mic, "denied");
  assert.deepEqual(microphoneAction(mic, answered), { kind: "settings" });
  assert.deepEqual(microphoneAction("restricted", { state: "idle" }), { kind: "settings" });
  assert.deepEqual(microphoneAction("not_determined", { state: "idle" }), { kind: "request", busy: false });
  assert.equal(microphoneAction("granted", { state: "idle" }), null);
  assert.equal(microphoneAction("unknown", { state: "idle" }), null);
});

test("마이크 요청 중에는 버튼을 누를 수 없고, 겹쳐 눌러도 한 번만 묻는다", async () => {
  assert.deepEqual(microphoneAction("not_determined", { state: "requesting" }), { kind: "request", busy: true });
  let calls = 0;
  let finish: (value: string) => void = () => {};
  const ask = singleFlight(() => {
    calls++;
    return new Promise<string>((resolve) => (finish = resolve));
  });
  const first = ask();
  // 다시 그리기 전에 들어온 두 번째 누름도 막는다(이번에 4번 눌렸다). 막지 못하면 두 번째도 답을 기다리므로 짧게 끊는다.
  const second = await Promise.race([ask(), new Promise((resolve) => setTimeout(() => resolve("waiting"), 50))]);
  assert.equal(second, null);
  assert.equal(calls, 1);
  finish("granted");
  assert.equal(await first, "granted");
  // 끝난 뒤에는 다시 물을 수 있다. 실패해도 막힌 채 남지 않는다.
  const failing = singleFlight(async () => {
    calls++;
    throw new Error("x");
  });
  await assert.rejects(failing());
  await assert.rejects(failing());
  assert.equal(calls, 3);
});

test("마이크 요청: 묻는 동안 잠그고, 명령이 던지거나 거부돼도 잠금이 풀린다", async () => {
  const seen = [];
  const set = (r) => seen.push(r.state === "answered" ? `answered:${r.result}` : r.state);
  await askMicrophone(async () => ({ status: "ok", data: "granted" }), set);
  assert.deepEqual(seen, ["requesting", "answered:granted"]);
  seen.length = 0;
  await askMicrophone(async () => ({ status: "error", error: { kind: "internal" } }), set);
  assert.deepEqual(seen, ["requesting", "idle"]);
  // `typedError` 는 Error 를 다시 던진다. 그때도 버튼이 영구히 막히지 않는다.
  seen.length = 0;
  await assert.rejects(
    askMicrophone(async () => {
      throw new Error("ipc");
    }, set),
  );
  assert.deepEqual(seen, ["requesting", "idle"]);
});

test("음량 확인은 먼저 마이크를 묻고 연다. 떠나면 열지 않거나 연 것을 닫는다", async () => {
  const log: string[] = [];
  const steps = (gate?: Promise<void>) => ({
    ask: async () => {
      log.push("ask");
      await gate;
    },
    open: async () => {
      log.push("open");
      return "ok";
    },
    close: () => log.push("close"),
    opened: (r: string) => log.push(`opened:${r}`),
  });
  const normal = previewAfterAsking(steps());
  await normal.settled;
  normal.dispose();
  assert.deepEqual(log, ["ask", "open", "opened:ok", "close"]);

  // 요청 창 앞에 있는 동안 떠나면 열지 않는다(닫기는 그 사이 장치를 골라 연 것을 닫는다).
  log.length = 0;
  let answer: () => void = () => {};
  const leaving = previewAfterAsking(steps(new Promise((resolve) => (answer = resolve))));
  leaving.dispose();
  answer();
  await leaving.settled;
  assert.deepEqual(log, ["ask", "close"]);

  // 여는 중에 떠나면 열린 뒤 닫는다(닫기가 먼저 가면 열린 채 남는다). 묻기에 실패해도 연다.
  log.length = 0;
  let opened: (r: string) => void = () => {};
  const opening = previewAfterAsking({
    ...steps(),
    ask: async () => {
      throw new Error("no services");
    },
    open: () => new Promise<string>((resolve) => (opened = resolve)),
  });
  await new Promise((resolve) => setTimeout(resolve, 0));
  opening.dispose();
  assert.deepEqual(log, []);
  opened("ok");
  await opening.settled;
  assert.deepEqual(log, ["close"]);
});

test("설정을 열고 돌아왔는데 접근성이 그대로면 「앱 다시 시작」을 권한다", () => {
  const trip = (...events) => events.reduce(settingsTrip, "idle");
  assert.equal(offerRestartForAccessibility(trip("open", "blur", "focus"), "denied"), true);
  // 돌아오기 전(시스템 설정을 보는 중)이나, 열지 않고 창만 오간 것은 아니다.
  assert.equal(offerRestartForAccessibility(trip("open"), "denied"), false);
  assert.equal(offerRestartForAccessibility(trip("open", "blur"), "denied"), false);
  assert.equal(offerRestartForAccessibility(trip("blur", "focus"), "denied"), false);
  // 켜졌으면(또는 아직 읽지 못했으면) 권하지 않는다.
  assert.equal(offerRestartForAccessibility(trip("open", "blur", "focus"), "granted"), false);
  assert.equal(offerRestartForAccessibility(trip("open", "blur", "focus"), undefined), false);
  // 돌아온 뒤 또 오가도 그대로이고, 다시 누르면 처음부터 센다.
  assert.equal(trip("open", "blur", "focus", "blur", "focus"), "back");
  assert.equal(trip("open", "blur", "focus", "open"), "opened");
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

test("저사양 모델은 권장 사양 미만으로 판정했고 아직 쓰지 않을 때만 권한다", () => {
  const alt = { id: "whisper-small", name: "Whisper Small", quant: "q8_0", size_bytes: 200, license: "MIT" };
  assert.equal(lowSpecOffer(status()), null);
  assert.equal(lowSpecOffer(status({ low_spec_alternative: alt })), null);
  assert.deepEqual(lowSpecOffer(status({ meets_spec: false, low_spec_alternative: alt })), alt);
  // 사양을 읽지 못하면 권하지 않는다(onboarding.md 「STT 모델 추천」).
  assert.equal(lowSpecOffer(status({ meets_spec: null, low_spec_alternative: alt })), null);
  // 이미 저사양 모델을 쓰면(고른 뒤) 다시 권하지 않는다.
  assert.equal(lowSpecOffer(status({ meets_spec: false, low_spec_alternative: alt, model: { ...alt } })), null);
  // 카탈로그 밖 파일(`model_path`)을 쓰는 중이어도 권한다.
  assert.deepEqual(lowSpecOffer(status({ meets_spec: false, low_spec_alternative: alt, model: null })), alt);
});

test("입력 장치 목록: 맨 앞은 시스템 기본, 쓰는 장치 표시, 설정한 장치가 없으면 알림", () => {
  const devices = [
    { name: "MacBook Pro Microphone", is_default: true },
    { name: "USB Mic", is_default: false },
  ];
  const d = deviceChoices({ devices, configured: "default" });
  assert.deepEqual(
    d.choices.map((c) => [c.name, c.label, c.systemDefault, c.used]),
    [
      ["default", "시스템 기본 장치", false, true],
      ["MacBook Pro Microphone", "MacBook Pro Microphone", true, false],
      ["USB Mic", "USB Mic", false, false],
    ],
  );
  assert.equal(d.missing, null);
  assert.deepEqual(
    deviceChoices({ devices, configured: "USB Mic" }).choices.filter((c) => c.used).map((c) => c.name),
    ["USB Mic"],
  );
  assert.equal(deviceChoices({ devices, configured: "Desk Mic" }).missing, "Desk Mic");
});

test("단축키 기록 결과: 누른 키는 저장으로, 나머지는 문구로", () => {
  assert.deepEqual(capturedHotkey({ status: "ok", data: { kind: "keys", keys: "ctrl+alt+space" } }), {
    keys: "ctrl+alt+space",
  });
  assert.deepEqual(capturedHotkey({ status: "ok", data: { kind: "cancelled" } }), { text: "바꾸지 않았어요", tone: "info" });
  assert.equal(capturedHotkey({ status: "ok", data: { kind: "timed_out" } }).tone, "info");
  assert.deepEqual(capturedHotkey({ status: "error", error: { kind: "capture_failed", reason: "accessibility" } }), {
    text: "접근성 권한이 없어 키를 기록하지 못했어요",
    tone: "error",
  });
  assert.deepEqual(capturedHotkey({ status: "error", error: { kind: "dictation_busy" } }), {
    text: "받아쓰기가 끝난 뒤 다시 해 주세요",
    tone: "error",
  });
});

test("단축키 기록의 「없음」: 기록 중 Delete 는 「없음」 저장으로, 기록 중 문구는 「없음」이 있는 칸에만 Delete 를 알린다", () => {
  assert.deepEqual(capturedHotkey({ status: "ok", data: { kind: "none" } }), { none: true });
  assert.match(hotkeyRecordingText(true), /Delete/);
  assert.doesNotMatch(hotkeyRecordingText(false), /Delete/);
  assert.equal(
    hotkeyRecordingText(false),
    "새 단축키를 누르세요. 수정 키만 쓰려면 눌렀다 떼면 돼요. Esc 를 누르면 그만둬요.",
  );
});

test("단축키 기록: 화면을 떠나면 멈추고 늦게 온 결과를 버린다", async () => {
  let cancels = 0;
  let finish;
  const session = captureSession(() => cancels++);
  const pending = session.run(() => new Promise((resolve) => (finish = resolve)));
  session.dispose();
  assert.equal(cancels, 1);
  finish({ status: "ok", data: { kind: "keys", keys: "h" } });
  assert.equal(await pending, null);

  // 기록 중이 아닐 때 떠나면 멈출 것이 없다. 떠나지 않았으면 결과를 그대로 준다.
  const idle = captureSession(() => cancels++);
  assert.deepEqual(await idle.run(async () => "f13"), "f13");
  idle.dispose();
  assert.equal(cancels, 1);
});

test("자기 명령이 도는 동안 온 설정 바뀜 알림은 다시 읽지 않는다(명령 결과가 이미 다시 읽은 값이다)", async () => {
  const gate = commandGate();
  assert.equal(gate.shouldReload(), true, "다른 곳(CLI)이 바꾼 것은 다시 읽는다");
  let finish: (value: string) => void = () => {};
  const pending = gate.run(() => new Promise<string>((resolve) => (finish = resolve)));
  assert.equal(gate.shouldReload(), false, "키를 넣는 동안 온 알림은 건너뛴다");
  finish("keys");
  assert.equal(await pending, "keys");
  assert.equal(gate.shouldReload(), true);

  // 두 명령이 겹치면 둘 다 끝나야 다시 읽는다. 실패해도 문이 닫힌 채 남지 않는다.
  let first: () => void = () => {};
  const a = gate.run(() => new Promise<void>((resolve) => (first = resolve)));
  const b = gate.run(() => Promise.reject(new Error("잠김")));
  await assert.rejects(b);
  assert.equal(gate.shouldReload(), false);
  first();
  await a;
  assert.equal(gate.shouldReload(), true);
});

test("고른 값 저장 결과 문구", () => {
  assert.deepEqual(pickResultView({ status: "ok", data: { kind: "saved", warnings: [] } }), {
    text: "저장했어요",
    tone: "ok",
    messages: [],
  });
  assert.equal(pickResultView({ status: "ok", data: { kind: "unchanged" } }).tone, "info");
  // 거부 이유는 설정 화면과 같은 칸 옆 오류(몫·키 경로·이유)로 오고, 같은 문구로 보인다.
  const errors = [{ part: "config", path: "hotkeys.record", message: "cancel 과 같은 단축키다" }];
  assert.deepEqual(pickResultView({ status: "ok", data: { kind: "rejected", errors } }), {
    text: "저장하지 않았어요",
    tone: "error",
    messages: ["hotkeys.record: cancel 과 같은 단축키다"],
  });
  assert.deepEqual(pickResultView({ status: "error", error: { kind: "settings_write" } }), {
    text: "저장하지 못했어요: 설정을 저장하지 못했어요",
    tone: "error",
    messages: [],
  });
});

test("모델 파일 상태와 받기 진행", () => {
  assert.equal(modelFileText({ state: "ready" }).tone, "ok");
  assert.equal(modelFileText({ state: "external", exists: false }).tone, "error");
  assert.deepEqual(modelFileText({ state: "invalid", problem: { kind: "unknown_model", model: "x" } }), {
    label: "카탈로그에 없는 모델이에요(x). 카탈로그 밖 모델은 모델 파일을 직접 골라 주세요",
    tone: "error",
  });
  assert.deepEqual(downloadView({ phase: "progress", downloaded: 250, total: 1000 }), {
    text: "받는 중 25%",
    percent: 25,
    tone: "info",
  });
  assert.equal(downloadView({ phase: "progress", downloaded: 5, total: null }).percent, null);
  assert.equal(
    downloadView({ phase: "failed", failure: { kind: "verification" } }).text,
    "받지 못했어요: 받은 파일이 카탈로그와 맞지 않아요. 다시 받아 주세요",
  );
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
  assert.deepEqual(fromResult({ status: "error", error: { kind: "history_store" } }), {
    state: "error",
    message: "기록을 읽거나 저장하지 못했어요",
  });
});

test("단계를 옮긴 뒤 늦게 돌아온 진행 기록은 다음 단계로 넘기지 않는다", async () => {
  let step = "permissions";
  const went: string[] = [];
  let finishLate = () => {};
  // 권한 단계의 자동 넘김: 기록이 늦게 돌아온다.
  const late = recordThenAdvance(
    "permissions",
    () => new Promise<void>((resolve) => (finishLate = resolve)),
    () => step,
    () => went.push("microphone"),
  );
  // 그사이 「다음」으로 마이크 단계, 다시 모델 단계로 옮겼다.
  assert.equal(
    await recordThenAdvance("permissions", async () => {}, () => step, () => {
      went.push("microphone");
      step = "microphone";
    }),
    true,
  );
  step = "model";
  finishLate();
  assert.equal(await late, false);
  assert.deepEqual(went, ["microphone"], "떠난 마이크 단계로 끌려 돌아가지 않는다");
});

test("단축키 연습은 실제로 누른 방식으로 과제를 센다", () => {
  const r = (status: string, style: "held" | "tapped" | null) => ({ status, style });
  const done = (mode: string, results: ReturnType<typeof r>[]) =>
    practiceTasks(mode, results).map((t) => [t.style, t.done]);
  // 누른 채 두 번 해도 둘째 과제(짧게 눌러 켜고 끄기)는 마치지 않는다.
  assert.deepEqual(done("hybrid", [r("inserted", "held"), r("inserted", "held")]), [
    ["held", true],
    ["tapped", false],
  ]);
  assert.deepEqual(done("hybrid", [r("inserted", "tapped")]), [
    ["held", false],
    ["tapped", true],
  ]);
  // 입력하지 못한 발화와 단축키로 끝내지 않은 발화(다시 처리)는 세지 않는다.
  assert.deepEqual(done("hybrid", [r("empty", "held"), r("failed", "tapped"), r("inserted", null)]), [
    ["held", false],
    ["tapped", false],
  ]);
  assert.deepEqual(done("hybrid", [r("insert_unconfirmed", "tapped"), r("inserted", "held")]), [
    ["held", true],
    ["tapped", true],
  ]);
});

test("단축키 연습 과제는 녹음 방식이 낼 수 있는 끝내기만 낸다", () => {
  // talkloft-platform `hotkey::trigger`: 방식마다 녹음을 끝내는 길.
  const ends: Record<string, string[]> = {
    hybrid: ["held", "tapped"],
    push_to_talk: ["held"],
    toggle: ["tapped"],
    double_tap: ["tapped"],
  };
  for (const [mode, styles] of Object.entries(ends)) {
    const tasks = practiceTasks(mode, []);
    assert.deepEqual(
      tasks.map((t) => t.style),
      styles,
      mode,
    );
    // 그 방식으로 끝낸 발화들이면 과제를 모두 마친다.
    const all = practiceTasks(
      mode,
      styles.map((style) => ({ status: "inserted", style: style as "held" | "tapped" })),
    );
    assert.ok(
      all.every((t) => t.done),
      mode,
    );
  }
  // 방식마다 문구가 다르다(같은 `tapped` 라도 두 번 누르기는 그렇다고 쓴다).
  assert.match(practiceTasks("double_tap", [])[0].text, /두 번/);
  assert.doesNotMatch(practiceTasks("toggle", [])[0].text, /짧게|이번엔/);
  assert.equal(practiceTasks("unknown", []).length, 2, "모르는 방식은 기본값 hybrid 로 본다");
});

test("6단계 정리 방식은 단축키 연습과 7단계 프로필 사이에 있다", () => {
  assert.deepEqual(STEP_ORDER, [
    "intro",
    "permissions",
    "microphone",
    "model",
    "practice",
    "llm",
    "profiles",
    "try_elsewhere",
    "updates",
  ]);
  assert.equal(stepTitle("llm"), "정리 방식");
  assert.deepEqual(stepNav(STEP_ORDER, "llm"), { current: "llm", index: 5, prev: "practice", next: "profiles" });
  // 할 일이 없으므로 빠진 것만 묻는 안내에는 나오지 않는다(onboarding.md: 권한·모델만 묻는다).
  const missing = { completed: false, mode: "missing_only", steps: [] };
  assert.ok(!stepsToShow(missing, { ready: false, todos: [todo("model")] }).includes("llm"));
});

test("7단계 프로필은 정리 방식과 다른 앱에서 해 보기 사이에 있고, 할 일이 없어 빠진 것만 묻는 안내에는 없다", () => {
  assert.equal(stepTitle("profiles"), "프로필");
  assert.deepEqual(stepNav(STEP_ORDER, "profiles"), { current: "profiles", index: 6, prev: "llm", next: "try_elsewhere" });
  const missing = { completed: false, mode: "missing_only", steps: [] };
  assert.ok(!stepsToShow(missing, { ready: false, todos: [todo("model")] }).includes("profiles"));
});

test("프로필 화면 경로", () => {
  assert.deepEqual(parseRoute(hrefOf(ROUTES.profiles)), { section: "profiles" });
});

const ok = { text: "저장했어요", tone: "ok", messages: [] };
const same = { text: "지금 쓰는 값이라 그대로 뒀어요", tone: "info", messages: [] };
const refused = { text: "저장하지 않았어요", tone: "error", messages: ["llm.providers.local.base_url: 주소가 비었다"] };

test("6단계의 여러 저장 결과: 거부가 이기고, 하나라도 썼으면 저장, 모두 같으면 그대로", () => {
  assert.deepEqual(combinePickResults([same, ok, same]), ok);
  assert.deepEqual(combinePickResults([same, same]), same);
  assert.deepEqual(combinePickResults([ok, refused]), refused);
  assert.deepEqual(combinePickResults([]), same);
});

test("6단계 고르기는 차례로 저장하고, 거부되면 뒤의 것(방식)을 보내지 않는다", async () => {
  const sent = [];
  const result = await savePicksInOrder(["server", "model", "method"], async (pick) => {
    sent.push(pick);
    return pick === "model" ? refused : ok;
  });
  assert.deepEqual(sent, ["server", "model"]);
  assert.deepEqual(result, refused);

  const all = [];
  assert.deepEqual(
    await savePicksInOrder(["server", "model", "method"], async (pick) => {
      all.push(pick);
      return same;
    }),
    same,
  );
  assert.deepEqual(all, ["server", "model", "method"]);
});

test("단계 이름은 D-68 의 여덟과 공개 배포의 업데이트(D-25)", () => {
  assert.deepEqual(
    STEP_ORDER.map((s) => stepTitle(s)),
    ["데이터가 가는 곳", "권한", "마이크", "음성 인식 모델", "단축키 연습", "정리 방식", "프로필", "다른 앱에서 해 보기", "업데이트"],
  );
});

test("단계 목록 표시: 지금 단계가 기록보다 앞서고, 기록 없는 단계는 할 일", () => {
  assert.equal(stepMark("model", "model", "done"), "current");
  assert.equal(stepMark("intro", "model", "done"), "done");
  assert.equal(stepMark("permissions", "model", "skipped"), "skipped");
  assert.equal(stepMark("practice", "model", null), "todo");
});

test("진행 막대: 보이는 단계 수 안의 자리", () => {
  assert.deepEqual(stepProgress(1, 8), { text: "2 / 8", percent: 25 });
  assert.deepEqual(stepProgress(7, 8), { text: "8 / 8", percent: 100 });
  // 빠진 것만 묻는 안내는 보이는 단계로 센다.
  assert.deepEqual(stepProgress(0, 3), { text: "1 / 3", percent: 33 });
  assert.deepEqual(stepProgress(0, 0), { text: "0 / 0", percent: 0 });
});

test("권한 행 카드의 버튼 하나: 허용되면 체크, 아니면 그 권한의 길", () => {
  const idle = { state: "idle" };
  assert.deepEqual(permissionCard("microphone", "granted", idle), { kind: "granted" });
  assert.deepEqual(permissionCard("accessibility", "granted", idle), { kind: "granted" });
  assert.deepEqual(permissionCard("microphone", "not_determined", idle), { kind: "request", busy: false });
  assert.deepEqual(permissionCard("microphone", "not_determined", { state: "requesting" }), { kind: "request", busy: true });
  assert.deepEqual(permissionCard("microphone", "denied", idle), { kind: "settings" });
  // 접근성은 시스템 설정에서 켠다. 묻는 창이 없다(onboarding.md 「권한 (macOS)」).
  assert.deepEqual(permissionCard("accessibility", "denied", idle), { kind: "settings" });
  assert.deepEqual(permissionCard("accessibility", "not_determined", idle), { kind: "settings" });
  // 아직 읽지 못했거나 알 수 없으면 버튼을 두지 않는다.
  assert.deepEqual(permissionCard("accessibility", undefined, idle), { kind: "none" });
  assert.deepEqual(permissionCard("microphone", "unknown", idle), { kind: "none" });
});

test("저장한 뒤의 경고는 고른 자리 옆에 진단 줄로 보인다", () => {
  const warnings = ["dictionary.replacements[0]: 정규식을 컴파일하지 못했다"];
  assert.deepEqual(pickResultView({ status: "ok", data: { kind: "saved", warnings } }), {
    text: "저장했어요. 확인할 것이 있어요",
    tone: "warn",
    messages: warnings,
  });
  // 여러 고르기를 묶어도 경고를 잃지 않는다. 거부는 여전히 이긴다.
  const warned = { text: "저장했어요. 확인할 것이 있어요", tone: "warn", messages: warnings };
  assert.deepEqual(combinePickResults([ok, warned, same]), warned);
  assert.deepEqual(combinePickResults([warned, refused]), refused);
  const other = { ...warned, messages: ["llm: 다른 경고"] };
  assert.deepEqual(combinePickResults([warned, other]).messages, [...warnings, "llm: 다른 경고"]);
});

test("고른 값을 썼는지는 저장 결과의 종류로 본다 — 경고가 붙어도 썼다", () => {
  const warnings = ["dictionary.replacements[0]: 정규식을 컴파일하지 못했다"];
  const warned = pickSaveResult({ status: "ok", data: { kind: "saved", warnings } });
  assert.equal(warned.tone, "warn");
  assert.equal(warned.kind, "saved");
  assert.equal(pickWrote(warned), true);
  assert.equal(pickWrote(pickSaveResult({ status: "ok", data: { kind: "saved", warnings: [] } })), true);
  assert.equal(pickWrote(pickSaveResult({ status: "ok", data: { kind: "unchanged" } })), false);
  assert.equal(pickWrote(pickSaveResult({ status: "ok", data: { kind: "rejected", errors: [] } })), false);
  const failed = pickSaveResult({ status: "error", error: { kind: "settings_write" } });
  assert.equal(failed.kind, "failed");
  assert.equal(pickWrote(failed), false);
});
