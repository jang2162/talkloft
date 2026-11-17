// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  appName,
  askChoiceAfter,
  askTargetText,
  busyText,
  COMPOSITION_END_GRACE_MS,
  CompositionTracker,
  editTarget,
  ESCAPE_SETTLE_MS,
  IME_COMMIT_WINDOW_MS,
  isCompositionInput,
  keyTrace,
  changeMark,
  clampIndex,
  commandNote,
  headerParts,
  keyHints,
  noteText,
  segmentBusyText,
  opLabel,
  panelKey,
  panelKeyUp,
  profileChips,
  RESPEAK_HOLD_MS,
  SpaceHold,
  selectedAfterChange,
  summaryLines,
  waitingText,
} from "./view.ts";

const key = (over = {}) => ({ key: "", code: "", meta: false, ctrl: false, shift: false, composing: false, ...over });

test("둘러보기: 설계의 키가 조작이 된다", () => {
  assert.deepEqual(panelKey(key({ key: "ArrowUp" }), "browse"), { kind: "move", by: -1 });
  assert.deepEqual(panelKey(key({ key: "ArrowDown" }), "browse"), { kind: "move", by: 1 });
  assert.deepEqual(panelKey(key({ key: "Enter" }), "browse"), { kind: "insert", enter: false });
  assert.deepEqual(panelKey(key({ key: "Enter", meta: true }), "browse"), { kind: "insert", enter: true });
  assert.deepEqual(panelKey(key({ key: "Enter", ctrl: true }), "browse"), { kind: "insert", enter: true });
  assert.deepEqual(panelKey(key({ key: "Escape" }), "browse"), { kind: "cancel" });
  assert.deepEqual(panelKey(key({ key: "Delete" }), "browse"), { kind: "delete" });
  assert.deepEqual(panelKey(key({ key: "Backspace" }), "browse"), { kind: "delete" });
  assert.deepEqual(panelKey(key({ key: "e", code: "KeyE" }), "browse"), { kind: "edit" });
  assert.deepEqual(panelKey(key({ key: "e", code: "KeyE", meta: true }), "browse"), { kind: "edit_all" });
  assert.deepEqual(panelKey(key({ key: "r", code: "KeyR" }), "browse"), { kind: "revert" });
  assert.deepEqual(panelKey(key({ key: "i", code: "KeyI" }), "browse"), { kind: "info" });
  assert.equal(panelKey(key({ key: "x", code: "KeyX" }), "browse"), null);
});

test("한글 입력 소스에서도 물리 키로 고른다", () => {
  assert.deepEqual(panelKey(key({ key: "ㄷ", code: "KeyE" }), "browse"), { kind: "edit" });
  assert.deepEqual(panelKey(key({ key: "ㄱ", code: "KeyR" }), "browse"), { kind: "revert" });
});

test("입력기 조합 중의 Enter·화살표는 조작으로 새지 않는다", () => {
  for (const mode of ["browse", "edit_segment", "edit_all"]) {
    assert.equal(panelKey(key({ key: "Enter", composing: true }), mode), null);
    assert.equal(panelKey(key({ key: "ArrowDown", composing: true }), mode), null);
    assert.equal(panelKey(key({ key: "Escape", composing: true }), mode), null);
  }
});

test("조각 고치기: Enter 로 끝내고 Esc 로 취소, 나머지 키는 편집 칸이 받는다", () => {
  assert.deepEqual(panelKey(key({ key: "Enter" }), "edit_segment"), { kind: "commit_edit" });
  assert.deepEqual(panelKey(key({ key: "Escape" }), "edit_segment"), { kind: "cancel_edit" });
  assert.equal(panelKey(key({ key: "Enter", shift: true }), "edit_segment"), null);
  assert.equal(panelKey(key({ key: "r", code: "KeyR" }), "edit_segment"), null);
  assert.equal(panelKey(key({ key: "ArrowUp" }), "edit_segment"), null);
});

test("전체 편집: Enter 는 줄바꿈, ⌘Enter 로 끝낸다", () => {
  assert.equal(panelKey(key({ key: "Enter" }), "edit_all"), null);
  assert.deepEqual(panelKey(key({ key: "Enter", meta: true }), "edit_all"), { kind: "commit_edit" });
  assert.deepEqual(panelKey(key({ key: "Escape" }), "edit_all"), { kind: "cancel_edit" });
});

test("편집 칸의 글자 키는 수정 키가 있어도 패널이 가로채지 않는다(전체 편집에서 글자가 사라진 갈래, 4회차)", () => {
  for (const mode of ["edit_segment", "edit_all"]) {
    for (const code of ["KeyG", "KeyH", "KeyK", "KeyE", "KeyR", "KeyI", "KeyD"]) {
      const letter = code.slice(3).toLowerCase();
      assert.equal(panelKey(key({ key: letter, code }), mode), null);
      assert.equal(panelKey(key({ key: letter, code, meta: true }), mode), null);
      assert.equal(panelKey(key({ key: letter, code, ctrl: true }), mode), null);
      assert.equal(panelKey(key({ key: letter, code, shift: true }), mode), null);
    }
    assert.equal(panelKey(key({ key: "Backspace" }), mode), null);
    assert.equal(panelKey(key({ key: "Process", code: "KeyG" }), mode), null);
  }
});

test("어디에 넣을지 묻는 동안: 키보드만으로 단추를 고르고 누른다(포커스가 루트에 있어도, 앱 확인 2회차)", () => {
  assert.deepEqual(panelKey(key({ key: "Escape" }), "ask_target"), { kind: "back" });
  assert.deepEqual(panelKey(key({ key: "Enter" }), "ask_target"), { kind: "ask_confirm" });
  assert.deepEqual(panelKey(key({ key: " ", code: "Space" }), "ask_target"), { kind: "ask_confirm" });
  assert.deepEqual(panelKey(key({ key: "Tab" }), "ask_target"), { kind: "ask_move", by: 1 });
  assert.deepEqual(panelKey(key({ key: "Tab", shift: true }), "ask_target"), { kind: "ask_move", by: -1 });
  assert.deepEqual(panelKey(key({ key: "ArrowRight" }), "ask_target"), { kind: "ask_move", by: 1 });
  assert.deepEqual(panelKey(key({ key: "ArrowLeft" }), "ask_target"), { kind: "ask_move", by: -1 });
  assert.equal(panelKey(key({ key: "Enter", meta: true }), "ask_target"), null);
  assert.equal(panelKey(key({ key: "e", code: "KeyE" }), "ask_target"), null);
  assert.equal(panelKey(key({ key: "Enter", composing: true }), "ask_target"), null);
});

test("안내 단추는 둘 사이를 돈다", () => {
  assert.equal(askChoiceAfter("original", 1), "current");
  assert.equal(askChoiceAfter("current", 1), "original");
  assert.equal(askChoiceAfter("original", -1), "current");
  assert.equal(askChoiceAfter("current", -1), "original");
});

test("안내 문구는 번들 ID 대신 설치된 앱 이름을 쓰고, 모르면 번들 ID 로 둔다(앱 확인 2회차)", () => {
  const names = new Map([["com.apple.TextEdit", "TextEdit"]]);
  assert.equal(
    askTargetText("com.apple.TextEdit", "com.apple.UserNotificationCenter", names),
    "TextEdit이(가) 더 이상 앞에 없어요. TextEdit으로 돌아가 넣을까요, com.apple.UserNotificationCenter에 넣을까요?",
  );
  assert.match(askTargetText(null, null, names), /^녹음을 시작한 앱이\(가\).*지금 앱에 넣을까요\?$/);
});

test("키 안내에 다시 말하기(Space)와 1~9 가 있고, 작업 중에는 멈추기만 보인다", () => {
  const hints = keyHints("browse", true).join(" ");
  assert.match(hints, /⌘Enter 입력\+전송/);
  assert.match(hints, /Space 길게 다시 말하기/);
  assert.match(hints, /1~9 다른 프로필/);
  assert.match(keyHints("browse", false).join(" "), /Ctrl\+Enter/);
  assert.deepEqual(keyHints("browse", true, true), ["Esc 멈추기 · ↑↓ 문장 이동"]);
});

test("보기 모드의 1~9 는 다시 정리, Space 는 길게 누르기를 잰다", () => {
  assert.deepEqual(panelKey(key({ key: "3", code: "Digit3" }), "browse"), { kind: "reclean", number: 3 });
  // 한글 입력 소스에서도 숫자 키는 물리 키로.
  assert.deepEqual(panelKey(key({ key: "1", code: "Digit1" }), "browse"), { kind: "reclean", number: 1 });
  assert.equal(panelKey(key({ key: "0", code: "Digit0" }), "browse"), null);
  assert.equal(panelKey(key({ key: "!", code: "Digit1", shift: true }), "browse"), null);
  assert.equal(panelKey(key({ key: "1", code: "Digit1", meta: true }), "browse"), null);
  assert.deepEqual(panelKey(key({ key: " ", code: "Space" }), "browse"), { kind: "hold_space" });
  assert.deepEqual(panelKeyUp(key({ key: " ", code: "Space" }), "browse"), { kind: "release_space" });
});

test("편집 칸이 열려 있으면 Space 와 숫자는 글자다(다시 말하기·다시 정리가 아니다)", () => {
  for (const mode of ["edit_segment", "edit_all"]) {
    assert.equal(panelKey(key({ key: " ", code: "Space" }), mode), null, mode);
    assert.equal(panelKeyUp(key({ key: " ", code: "Space" }), mode), null, mode);
    assert.equal(panelKey(key({ key: "2", code: "Digit2" }), mode), null, mode);
  }
});

test("작업 중에는 줄 이동과 Esc(그 작업만 멈춤) 말고는 받지 않는다", () => {
  assert.deepEqual(panelKey(key({ key: "Escape" }), "browse", true), { kind: "cancel" });
  assert.deepEqual(panelKey(key({ key: "ArrowDown" }), "browse", true), { kind: "move", by: 1 });
  for (const k of [
    { key: "Enter" },
    { key: "e", code: "KeyE" },
    { key: "r", code: "KeyR" },
    { key: "Delete" },
    { key: "2", code: "Digit2" },
  ]) {
    assert.equal(panelKey(key(k), "browse", true), null, JSON.stringify(k));
  }
});

test("Space 를 0.3초 넘게 누르면 다시 말하기를 시작하고 떼면 끝낸다. 짧게 누르면 아무것도 하지 않는다", () => {
  const timers = [];
  const schedule = (f, ms) => {
    timers.push({ f, ms, live: true });
    return timers.length - 1;
  };
  const unschedule = (t) => {
    timers[t].live = false;
  };
  const calls = [];
  const hold = new SpaceHold(() => calls.push("start"), () => calls.push("stop"), schedule, unschedule);

  // 짧게: 타이머가 돌기 전에 뗀다.
  hold.press();
  hold.release();
  assert.equal(timers[0].ms, RESPEAK_HOLD_MS);
  assert.equal(timers[0].live, false);
  assert.deepEqual(calls, []);

  // 길게: 되풀이 keydown 은 타이머를 다시 걸지 않는다.
  hold.press();
  hold.press();
  assert.equal(timers.length, 2);
  timers[1].f();
  assert.deepEqual(calls, ["start"]);
  hold.press();
  hold.release();
  assert.deepEqual(calls, ["start", "stop"]);
  hold.release();
  assert.deepEqual(calls, ["start", "stop"]);
});

test("조합이 끝난 직후의 Escape 는 조합 키로 본다(결함 1: 편집 칸이 닫히지 않는다)", () => {
  const tracker = new CompositionTracker();
  tracker.editing(editTarget("edit_segment", 0));
  const esc = { isComposing: false, keyCode: 27 };
  // 조합 없이 누른 Escape 는 편집을 끝낸다.
  assert.equal(tracker.composing(esc, 1000), false);
  // WebKit: 조합 시작 → (조합 중의 키는 229) → Esc 가 조합을 끝냄(compositionend) → 조합이 아닌 Escape keydown.
  tracker.start();
  assert.equal(tracker.composing({ isComposing: true, keyCode: 229 }, 1010), true);
  assert.equal(tracker.composing(esc, 1015), true, "still inside the composition");
  tracker.end(1020);
  const composing = tracker.composing(esc, 1021);
  assert.equal(composing, true);
  for (const mode of ["edit_segment", "edit_all"]) {
    assert.equal(panelKey(key({ key: "Escape", composing }), mode), null, mode);
  }
  // 조합이 끝나고 잠시 뒤의 Escape 는 다시 편집 취소다.
  const later = tracker.composing(esc, 1020 + COMPOSITION_END_GRACE_MS + 1);
  assert.equal(later, false);
  assert.deepEqual(panelKey(key({ key: "Escape", composing: later }), "edit_segment"), { kind: "cancel_edit" });
});

// 리뷰 반영 1회차: 조합 중 편집 칸이 사라져 `compositionend` 가 오지 않으면 조합 상태가 갇혀 보기 모드의 키까지 삼켰다.
const plainKey = (k: string, keyCode: number) => ({ event: { isComposing: false, keyCode }, key: k });

function browseKeysWork(tracker: CompositionTracker, now: number) {
  const enter = plainKey("Enter", 13);
  const esc = plainKey("Escape", 27);
  assert.deepEqual(panelKey(key({ key: enter.key, composing: tracker.composing(enter.event, now) }), "browse"), {
    kind: "insert",
    enter: false,
  });
  assert.deepEqual(panelKey(key({ key: esc.key, composing: tracker.composing(esc.event, now) }), "browse"), {
    kind: "cancel",
  });
}

test("조합 중 녹음 단축키의 다시 말하기가 편집 칸을 접어도 보기 모드의 Enter·Esc 는 동작한다", () => {
  const tracker = new CompositionTracker();
  tracker.editing(editTarget("edit_segment", 0));
  tracker.start();
  // 작업이 시작돼 편집을 접는다(compositionend 없음). 작업 중의 Esc 는 멈추기다.
  tracker.editing(editTarget("browse", 0));
  const esc = { isComposing: false, keyCode: 27 };
  assert.deepEqual(panelKey(key({ key: "Escape", composing: tracker.composing(esc, 5000) }), "browse", true), {
    kind: "cancel",
  });
  browseKeysWork(tracker, 5000);
});

test("조합 중 다른 줄을 눌러 편집 칸이 바뀌면 새 편집 칸의 Esc 는 편집 취소다", () => {
  const tracker = new CompositionTracker();
  tracker.editing(editTarget("edit_segment", 0));
  tracker.start();
  tracker.editing(editTarget("edit_segment", 1));
  const esc = { isComposing: false, keyCode: 27 };
  assert.deepEqual(panelKey(key({ key: "Escape", composing: tracker.composing(esc, 5000) }), "edit_segment"), {
    kind: "cancel_edit",
  });
  // 같은 편집 칸에 다시 그려지는 것은 조합을 버리지 않는다.
  tracker.start();
  tracker.editing(editTarget("edit_segment", 1));
  assert.equal(tracker.composing(esc, 5001), true);
});

test("조합 중 전역 cancel 로 패널이 닫히면 다음 패널의 Enter·Esc 는 동작한다", () => {
  const tracker = new CompositionTracker();
  tracker.editing(editTarget("edit_all", 0));
  tracker.start();
  // 패널이 닫힌다(모드는 그대로, compositionend 없음). 다음 패널을 열면(`load`) 버린다.
  tracker.reset();
  browseKeysWork(tracker, 9000);
  // 다음 패널에서 편집 칸을 열어도 앞 조합은 남지 않는다.
  tracker.editing(editTarget("edit_segment", 0));
  assert.equal(tracker.composing({ isComposing: false, keyCode: 27 }, 9001), false);
});

test("조합 이벤트는 편집 칸이 열려 있을 때만 본다", () => {
  const tracker = new CompositionTracker();
  tracker.start();
  assert.equal(tracker.composing({ isComposing: false, keyCode: 13 }, 100), false);
  tracker.end(100);
  assert.equal(tracker.composing({ isComposing: false, keyCode: 27 }, 101), false);
  // 입력기가 알려 준 조합 키는 어느 모드에서나 조합이다.
  assert.equal(tracker.composing({ isComposing: true, keyCode: 229 }, 102), true);
  assert.equal(editTarget("ask_target", 0), null);
});

test("다시 말하는 중 표시는 고른 줄이 아니라 다시 말하는 조각에 붙는다", () => {
  const busy = { kind: "respeaking", index: 2, recording: true } as const;
  assert.equal(segmentBusyText(busy, 0), null);
  assert.equal(segmentBusyText(busy, 2), "다시 말하는 중");
  assert.equal(segmentBusyText({ kind: "recleaning", profile: "문서", loading_model: false }, 0), null);
  assert.equal(segmentBusyText(null, 0), null);
});

test("위쪽 줄 [번호 이름], 작업 표시, 알림 문구", () => {
  const profiles = [
    { number: 1, id: "ai_coding", name: "AI 코딩 도구", color: null, current: false },
    { number: 2, id: "messenger", name: "메신저", color: null, current: true },
  ];
  assert.deepEqual(profileChips(profiles), [
    { label: "1 AI 코딩 도구", current: false, number: 1 },
    { label: "2 메신저", current: true, number: 2 },
  ]);
  assert.equal(busyText(null), null);
  assert.equal(busyText({ kind: "recleaning", profile: "문서", loading_model: false }), "정리 중 · 문서");
  assert.equal(busyText({ kind: "recleaning", profile: "문서", loading_model: true }), "모델을 올리는 중 · 문서");
  assert.equal(busyText({ kind: "respeaking", index: 1, recording: true }), "다시 말하는 중");
  assert.equal(busyText({ kind: "respeaking", index: 1, recording: false }), "정리 중");
  assert.equal(noteText({ kind: "discarded_edits", count: 2 }), "고친 것 2개를 버리고 다시 정리했어요");
  assert.equal(noteText({ kind: "reclean_failed" }), "다시 정리하지 못했어요");
  assert.equal(noteText({ kind: "nothing_heard" }), "들리지 않았어요");
  assert.equal(noteText({ kind: "segment_gone" }), "다시 말한 문장을 찾지 못했어요");
  assert.equal(noteText(null), null);
  assert.equal(opLabel("respeak"), "다시 말함");
});

test("패널이 바뀐 뒤 선택은 그대로이고, 조각이 줄었으면 마지막 조각으로 줄인다", () => {
  assert.equal(selectedAfterChange(1, 3), 1);
  assert.equal(selectedAfterChange(4, 2), 1);
  assert.equal(selectedAfterChange(0, 0), 0);
});

const segment = (over = {}) => ({
  text: "확인해 봐.",
  original: "확인해 봐요",
  tone_changed: false,
  ending_changed: false,
  words_changed: false,
  op: null,
  ...over,
});

test("크게 바뀐 조각 표시", () => {
  assert.equal(changeMark(segment()), null);
  assert.equal(changeMark(segment({ tone_changed: true, ending_changed: true })), "말투 바뀜");
  assert.equal(changeMark(segment({ ending_changed: true })), "어미 바뀜");
  assert.equal(changeMark(segment({ tone_changed: true, words_changed: true })), "말투 바뀜 · 많이 바뀜");
  assert.equal(opLabel("revert"), "원문");
  assert.equal(opLabel(null), null);
});

test("위쪽 줄: 프로필 · 앱 이름 · 제공자, 정리하지 않았으면 까닭", () => {
  const names = new Map([["com.tinyspeck.slackmacgap", "Slack"]]);
  const header = {
    profile: { id: "messenger", name: "메신저", color: null, icon: null, source: "app_match" },
    app_id: "com.tinyspeck.slackmacgap",
    llm_provider: "anthropic-fast",
    llm_note: null,
  };
  assert.deepEqual(headerParts(header, names), ["메신저", "Slack", "anthropic-fast"]);
  assert.deepEqual(headerParts({ ...header, profile: null, llm_provider: null, llm_note: "fallback_auth" }, names), [
    "기본",
    "Slack",
    "정리 실패 — 원문",
  ]);
  assert.equal(appName("com.example.unknown", names), "com.example.unknown");
  assert.equal(appName(null, names), null);
});

test("트레이스 요약", () => {
  const lines = summaryLines({
    stt_provider: "local",
    stt_model: "qwen3-asr-1.7b",
    replacements: [{ from: "깃헙", to: "GitHub" }],
    prompt_version: "0123456789abcdef",
    base_prompt_version: "3",
  });
  assert.deepEqual(lines, ["STT: local · qwen3-asr-1.7b", "사전 치환: 깃헙 → GitHub", "프롬프트: 0123456789ab (기본 3)"]);
  const none = summaryLines({
    stt_provider: null,
    stt_model: null,
    replacements: [],
    prompt_version: null,
    base_prompt_version: null,
  });
  assert.deepEqual(none, ["STT: 알 수 없음", "사전 치환: 없음", "프롬프트: LLM 을 부르지 않음"]);
});

test("선택 칸은 조각 수 안에 있다", () => {
  assert.equal(clampIndex(5, 2), 1);
  assert.equal(clampIndex(-1, 2), 0);
  assert.equal(clampIndex(0, 0), 0);
});

test("뒤에 기다리는 받아쓰기가 있을 때만 그 수를 한 줄로 보인다", () => {
  assert.equal(waitingText(0), null);
  assert.match(waitingText(2) ?? "", /뒤에 기다리는 받아쓰기 2개/);
});

// 결함 1 다시 재현(d388097): 50ms 창으로는 실제 앱의 조합 중 Esc 가 편집 칸을 닫았다. 두 순서를 다 본다.

test("조합 끝 뒤 IPC 로 늦게 온 Escape 도 조합을 끝낸 키로 보고, 그 다음 Escape 는 편집 취소다", () => {
  const tracker = new CompositionTracker();
  tracker.editing(editTarget("edit_segment", 0));
  const esc = { isComposing: false, keyCode: 27 };
  tracker.start(1000);
  tracker.end(1100);
  // 50ms 를 훌쩍 넘겨 와도 조합 끝을 가져가는 첫 keydown 이다.
  const first = tracker.composing(esc, 1100 + 200);
  assert.equal(first, true);
  assert.equal(panelKey(key({ key: "Escape", composing: first }), "edit_segment"), null);
  // 조합 끝은 한 번만 쓴다 — 바로 이어 누른 Escape 는 편집을 끝낸다.
  const second = tracker.composing(esc, 1100 + 210);
  assert.equal(second, false);
  assert.deepEqual(panelKey(key({ key: "Escape", composing: second }), "edit_segment"), { kind: "cancel_edit" });
  // 창이 지난 뒤의 조합 끝은 가져가지 않는다.
  tracker.start(2000);
  tracker.end(2010);
  assert.equal(tracker.composing(esc, 2010 + COMPOSITION_END_GRACE_MS + 1), false);
});

test("keyup 은 조합 끝을 가져가지 않는다", () => {
  const tracker = new CompositionTracker();
  tracker.editing(editTarget("edit_all", 0));
  tracker.end(100);
  assert.equal(tracker.composing({ isComposing: false, keyCode: 27 }, 110, false), true);
  assert.equal(tracker.composing({ isComposing: false, keyCode: 27 }, 120), true, "keydown still claims it");
  assert.equal(tracker.composing({ isComposing: false, keyCode: 27 }, 130), false);
});

test("Escape 가 조합 이벤트보다 먼저 오면 미룬 편집 취소를 버린다", () => {
  const tracker = new CompositionTracker();
  const target = editTarget("edit_segment", 0);
  tracker.editing(target);
  // 조합 시작을 못 본 채(또는 조합이 아닌 것으로 온) Escape keydown → 편집 취소를 미룬다.
  const pressedAt = 1000;
  assert.equal(tracker.composing({ isComposing: false, keyCode: 27 }, pressedAt), false);
  // 미루는 동안 조합 끝이 온다 → 닫지 않는다.
  tracker.end(pressedAt + 5);
  assert.equal(tracker.escapeSettled(pressedAt, target), false);
  // 조합 beforeinput·compositionupdate 도 같다.
  const t2 = new CompositionTracker();
  t2.editing(target);
  t2.activity(pressedAt + 1);
  assert.equal(t2.escapeSettled(pressedAt, target), false);
  // 조합 중이면 닫지 않는다.
  const t3 = new CompositionTracker();
  t3.editing(target);
  t3.start(pressedAt - 50);
  assert.equal(t3.escapeSettled(pressedAt, target), false);
});

test("미룬 편집 취소는 그사이 조합이 없고 같은 편집 칸일 때만 닫는다", () => {
  const tracker = new CompositionTracker();
  const target = editTarget("edit_segment", 0);
  tracker.editing(target);
  // 앞 조합은 Escape 를 누르기 전에 끝났다.
  tracker.start(100);
  tracker.end(200);
  assert.equal(tracker.escapeSettled(1000, target), true);
  // 편집 칸이 바뀌었거나 닫혔으면 닫지 않는다.
  tracker.editing(editTarget("edit_segment", 1));
  assert.equal(tracker.escapeSettled(1000, target), false);
  assert.equal(tracker.escapeSettled(1000, null), false);
  assert.ok(ESCAPE_SETTLE_MS < COMPOSITION_END_GRACE_MS);
});

test("조합 입력 종류", () => {
  assert.equal(isCompositionInput("insertCompositionText"), true);
  assert.equal(isCompositionInput("deleteCompositionText"), true);
  assert.equal(isCompositionInput("insertFromComposition"), true);
  assert.equal(isCompositionInput("insertText"), false);
  assert.equal(isCompositionInput("deleteContentBackward"), false);
});

test("진단 한 줄은 글자 키를 가린다", () => {
  const esc = keyTrace({ type: "keydown", key: "Escape", code: "Escape", isComposing: false, keyCode: 27 }, 12.34, "edit_segment", "cancel_edit");
  assert.deepEqual(esc, {
    event: "keydown",
    key: "Escape",
    code: "Escape",
    is_composing: false,
    key_code: 27,
    input_type: null,
    t_ms: 12.3,
    mode: "edit_segment",
    decision: "cancel_edit",
  });
  for (const [k, c] of [["g", "KeyG"], ["ㅎ", "KeyG"], ["하", "KeyK"], [" ", "Space"], ["😀", ""], ["1", "Digit1"]]) {
    const t = keyTrace({ type: "keydown", key: k, code: c }, 0, "edit_segment");
    assert.equal(t.key, "<char>", k);
    if (c !== "") assert.equal(t.code, "<char>", c);
  }
  assert.equal(keyTrace({ type: "keydown", key: "Process", code: "KeyG", keyCode: 229 }, 0, "edit_segment").key, "Process");
  // keyCode 도 글자를 되살린다(영문 g·a 는 71·65). 이름 있는 키의 keyCode 만 남긴다.
  for (const code of [71, 65, 32, 49, 188]) {
    assert.equal(keyTrace({ type: "keydown", key: "a", code: "KeyA", keyCode: code }, 0, "edit_segment").key_code, 0, String(code));
  }
  for (const code of [229, 27, 13, 9, 8, 46, 16, 17, 18, 20, 91, 93, 37, 40, 0]) {
    assert.equal(keyTrace({ type: "keydown", key: "Process", keyCode: code }, 0, "edit_segment").key_code, code, String(code));
  }
  // 입력 이벤트는 종류만 남는다(data 는 넣지 않는다).
  const input = keyTrace({ type: "beforeinput", inputType: "insertCompositionText" }, 0, "edit_segment");
  assert.equal(input.input_type, "insertCompositionText");
  assert.equal(input.key, "");
});


// 앱 확인 결함 2(2f18880): 이 웹뷰는 조합 이벤트(compositionstart/update/end, insertCompositionText)를 한 번도 보내지
// 않는다. 조합은 `insertText`(첫 자모) → `insertReplacementText`(바뀐 글자)와 keyCode 229 keydown 으로만 보이고, 조합을
// 끝낸 키는 확정용 `insertReplacementText` 1~2ms 뒤 `isComposing=false` 로 온다. 아래 열은 실제 로그(`preview key trace`) 그대로다.

type Ev = { type: string; key?: string; keyCode?: number; inputType?: string; t: number };

const HA_THEN_ESC: Ev[] = [
  { type: "beforeinput", inputType: "insertText", t: 227415 },
  { type: "input", inputType: "insertText", t: 227416 },
  { type: "keydown", key: "Process", keyCode: 229, t: 227417 },
  { type: "keyup", key: "g", keyCode: 71, t: 227500 },
  { type: "beforeinput", inputType: "insertReplacementText", t: 228135 },
  { type: "input", inputType: "insertReplacementText", t: 228136 },
  { type: "keydown", key: "Process", keyCode: 229, t: 228137 },
  { type: "keyup", key: "k", keyCode: 75, t: 228200 },
  // Esc 가 조합을 확정한다.
  { type: "beforeinput", inputType: "insertReplacementText", t: 229716 },
  { type: "input", inputType: "insertReplacementText", t: 229717 },
];

/** `Preview.tsx` 의 리스너처럼 이벤트를 먹이고, keydown·keyup 마다 판정(조작 이름, 조합이면 `composing`)을 돌려준다. */
function replay(tracker: CompositionTracker, events: Ev[], mode: "edit_segment" | "edit_all" | "browse"): (string | null)[] {
  const decisions: (string | null)[] = [];
  for (const e of events) {
    if (e.type === "beforeinput") tracker.input(e.inputType ?? "", e.t);
    if (e.type !== "keydown" && e.type !== "keyup") continue;
    const down = e.type === "keydown";
    const composing = tracker.composing({ isComposing: false, keyCode: e.keyCode ?? 0 }, e.t, down);
    const input = key({ key: e.key ?? "", composing });
    const action = down ? panelKey(input, mode) : panelKeyUp(input, mode);
    decisions.push(composing && down ? "composing" : (action?.kind ?? null));
  }
  return decisions;
}

test("결함 2: 조합 이벤트 없이 insertReplacementText 직후에 온 Escape 는 조합을 끝낸 키라 편집 칸을 닫지 않는다", () => {
  for (const mode of ["edit_segment", "edit_all"] as const) {
    const tracker = new CompositionTracker();
    const target = editTarget(mode, 0);
    tracker.editing(target);
    const esc = { type: "keydown", key: "Escape", keyCode: 27, t: 229718 };
    const decisions = replay(tracker, [...HA_THEN_ESC, esc, { type: "keyup", key: "Escape", keyCode: 27, t: 229800 }], mode);
    assert.deepEqual(decisions, ["composing", null, "composing", null, "composing", null], mode);
    // 두 번째 Escape(조합 없음)는 편집 칸을 닫는다 — 미룬 판정도 닫는다.
    const second = replay(tracker, [{ type: "keydown", key: "Escape", keyCode: 27, t: 231000 }], mode);
    assert.deepEqual(second, ["cancel_edit"], mode);
    assert.equal(tracker.escapeSettled(231000, target), true, mode);
  }
});

test("결함 2: 같은 순서에서 조합을 끝낸 Enter·화살표도 편집을 끝내지 않고, 그 다음 Enter 는 고치기 끝이다", () => {
  for (const [k, keyCode] of [["Enter", 13], ["ArrowDown", 40], ["ArrowUp", 38]] as const) {
    const tracker = new CompositionTracker();
    tracker.editing(editTarget("edit_segment", 0));
    const decisions = replay(tracker, [...HA_THEN_ESC, { type: "keydown", key: k, keyCode, t: 229718 }], "edit_segment");
    assert.equal(decisions.at(-1), "composing", k);
    assert.deepEqual(replay(tracker, [{ type: "keydown", key: "Enter", keyCode: 13, t: 231000 }], "edit_segment"), [
      "commit_edit",
    ]);
  }
});

test("결함 2: 229 keydown 이 없던 글자 입력(영문) 직후의 Escape 는 편집 취소다", () => {
  const tracker = new CompositionTracker();
  tracker.editing(editTarget("edit_segment", 0));
  const decisions = replay(
    tracker,
    [
      { type: "keydown", key: "a", keyCode: 65, t: 100 },
      { type: "beforeinput", inputType: "insertText", t: 101 },
      { type: "keydown", key: "Escape", keyCode: 27, t: 110 },
    ],
    "edit_segment",
  );
  assert.deepEqual(decisions, [null, "cancel_edit"]);
});

test("결함 2: 조합을 확정하는 입력 없이 한참 뒤에 온 Escape 는 편집 취소다", () => {
  const tracker = new CompositionTracker();
  tracker.editing(editTarget("edit_segment", 0));
  const late = HA_THEN_ESC.slice(0, 8);
  const decisions = replay(tracker, [...late, { type: "keydown", key: "Escape", keyCode: 27, t: 228137 + IME_COMMIT_WINDOW_MS + 500 }], "edit_segment");
  assert.equal(decisions.at(-1), "cancel_edit");
});

test("결함 2: 수정 키 keydown 은 조합을 풀지 않고, 조합과 무관한 keydown·blur·편집 칸 바뀜은 푼다", () => {
  const shift = { type: "keydown", key: "Shift", keyCode: 16, t: 229000 };
  const esc = { type: "keydown", key: "Escape", keyCode: 27, t: 229718 };
  // Shift(쌍자음)가 끼어도 확정 Escape 는 조합 키다.
  const t1 = new CompositionTracker();
  t1.editing(editTarget("edit_segment", 0));
  assert.equal(replay(t1, [...HA_THEN_ESC.slice(0, 8), shift, ...HA_THEN_ESC.slice(8), esc], "edit_segment").at(-1), "composing");
  // 조합과 무관한 keydown(예: Tab) 뒤에는 풀린다.
  const t2 = new CompositionTracker();
  t2.editing(editTarget("edit_segment", 0));
  const tab = { type: "keydown", key: "Tab", keyCode: 9, t: 229000 };
  assert.equal(replay(t2, [...HA_THEN_ESC.slice(0, 8), tab, ...HA_THEN_ESC.slice(8), esc], "edit_segment").at(-1), "cancel_edit");
  // blur 뒤에도.
  const t3 = new CompositionTracker();
  t3.editing(editTarget("edit_segment", 0));
  replay(t3, HA_THEN_ESC, "edit_segment");
  t3.blur();
  assert.equal(replay(t3, [esc], "edit_segment").at(-1), "cancel_edit");
  // 편집 칸이 바뀐 뒤에도.
  const t4 = new CompositionTracker();
  t4.editing(editTarget("edit_segment", 0));
  replay(t4, HA_THEN_ESC, "edit_segment");
  t4.editing(editTarget("edit_segment", 1));
  assert.equal(replay(t4, [esc], "edit_segment").at(-1), "cancel_edit");
  // 편집 칸이 없으면(보기) 이 판정은 쓰지 않는다.
  const t5 = new CompositionTracker();
  replay(t5, HA_THEN_ESC, "browse");
  assert.deepEqual(replay(t5, [esc], "browse"), ["cancel"]);
});

// 앱 확인 결함 3(2f18880): `Space` 길게가 다시 말하기를 시작하지 않았다. WebKit 은 `Window` 가 아닌 수신자로 부른
// `setTimeout`·`clearTimeout` 을 `TypeError` 로 거절한다(「Can only call Window.setTimeout on instances of Window」).
// 기본 타이머를 `this.schedule(...)` 로 부르면 수신자가 `SpaceHold` 라 keydown 처리가 거기서 던지고 타이머는 걸리지 않는다.
// 노드의 `setTimeout` 은 수신자를 보지 않아 여기서는 흉내 낸다.
test("결함 3: SpaceHold 의 기본 타이머는 수신자 없이 부른다(WebKit 의 Window.setTimeout)", () => {
  const realSet = globalThis.setTimeout;
  const realClear = globalThis.clearTimeout;
  const fired: (() => void)[] = [];
  const cleared: unknown[] = [];
  function webkitSet(this: unknown, f: () => void) {
    if (this !== undefined && this !== globalThis) throw new TypeError("Can only call Window.setTimeout on instances of Window");
    fired.push(f);
    return fired.length;
  }
  function webkitClear(this: unknown, t: unknown) {
    if (this !== undefined && this !== globalThis) throw new TypeError("Can only call Window.clearTimeout on instances of Window");
    cleared.push(t);
  }
  globalThis.setTimeout = webkitSet as unknown as typeof setTimeout;
  globalThis.clearTimeout = webkitClear as unknown as typeof clearTimeout;
  try {
    const calls: string[] = [];
    const hold = new SpaceHold(() => calls.push("start"), () => calls.push("stop"));
    hold.press();
    hold.release();
    assert.deepEqual(cleared, [1]);
    hold.press();
    fired[1]();
    hold.release();
    assert.deepEqual(calls, ["start", "stop"]);
  } finally {
    globalThis.setTimeout = realSet;
    globalThis.clearTimeout = realClear;
  }
});

test("명령 방식 패널: R·Space·1~9 는 가로채지 않고 나머지 조작은 그대로다", () => {
  const command = (over = {}) => panelKey(key(over), "browse", false, true);
  assert.equal(command({ code: "KeyR" }), null);
  assert.equal(command({ key: " " }), null);
  assert.equal(command({ code: "Digit1" }), null);
  assert.deepEqual(command({ key: "Enter" }), { kind: "insert", enter: false });
  assert.deepEqual(command({ key: "Enter", meta: true }), { kind: "insert", enter: true });
  assert.deepEqual(command({ code: "KeyE" }), { kind: "edit" });
  assert.deepEqual(command({ code: "KeyE", meta: true }), { kind: "edit_all" });
  assert.deepEqual(command({ key: "Delete" }), { kind: "delete" });
  assert.deepEqual(command({ code: "KeyI" }), { kind: "info" });
  assert.deepEqual(command({ key: "Escape" }), { kind: "cancel" });
  // 정리 패널은 그대로다.
  assert.deepEqual(panelKey(key({ code: "KeyR" }), "browse"), { kind: "revert" });
  assert.deepEqual(panelKey(key({ code: "Digit1" }), "browse"), { kind: "reclean", number: 1 });
});

test("명령 방식 패널의 키 안내는 대체를 말하고 다시 말하기·다른 프로필을 뺀다", () => {
  const hints = keyHints("browse", true, false, true).join(" ");
  assert.match(hints, /Enter 선택을 바꾸기/);
  assert.match(hints, /⌘Enter 바꾸고 Enter/);
  assert.doesNotMatch(hints, /다시 말하기|다른 프로필|원문으로/);
  assert.deepEqual(keyHints("edit_segment", true, false, true), keyHints("edit_segment", true));
});

test("편집할 수 없는 곳의 명령 패널은 Enter 가 클립보드에만 남긴다고 미리 보인다", () => {
  assert.equal(commandNote({ replaceable: false }), "편집할 수 없는 곳이라 바꾸지 않고 클립보드에만 남겨요");
  assert.equal(commandNote({ replaceable: true }), null);
  assert.equal(commandNote(null), null);
  const hints = keyHints("browse", true, false, true, false).join(" ");
  assert.match(hints, /Enter 클립보드에 남기기/);
  assert.doesNotMatch(hints, /바꾸기|⌘Enter/);
});
