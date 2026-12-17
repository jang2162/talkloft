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
  segmentClick,
  startEdit,
  ESCAPE_SETTLE_MS,
  IME_COMMIT_WINDOW_MS,
  isCompositionInput,
  keyTrace,
  changeMark,
  clampIndex,
  commandNote,
  allKeys,
  chipRow,
  headLine,
  keyCaps,
  noteText,
  segmentBusyText,
  opLabel,
  keepsDefault,
  panelKey,
  panelKeyUp,
  RESPEAK_HOLD_MS,
  SpaceHold,
  selectedAfterChange,
  summaryLines,
  waitingText,
  wordDiff,
} from "./view.ts";
import { setLang } from "../i18n/index.ts";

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

const caps = (list) => list.map((c) => `${c.keys} ${c.label}`);

test("아래 키캡은 넷(↵ 입력, ⌘↵ 입력+전송, E 고치기, Esc 취소)이고, 작업 중에는 멈추기만(D-68)", () => {
  assert.deepEqual(caps(keyCaps("browse", true)), ["↵ 입력", "⌘↵ 입력+전송", "E 고치기", "Esc 취소"]);
  assert.deepEqual(caps(keyCaps("browse", false)), ["↵ 입력", "Ctrl+↵ 입력+전송", "E 고치기", "Esc 취소"]);
  assert.deepEqual(caps(keyCaps("browse", true, true)), ["Esc 멈추기", "↑↓ 문장 이동"]);
  assert.deepEqual(caps(keyCaps("edit_segment", true)), ["↵ 고치기 끝", "Esc 고치기 취소"]);
  assert.deepEqual(caps(keyCaps("edit_all", true)), ["⌘↵ 전체 편집 끝", "Esc 전체 편집 취소"]);
  assert.deepEqual(caps(keyCaps("ask_target", true)), ["←→ 고르기", "↵ 넣기", "Esc 돌아가기"]);
});

test("? 겹침: 보기 모드는 안내에 없는 키(R·Space 길게·1~9·Delete·⌘E·I)까지 모두", () => {
  const all = caps(allKeys("browse", true)).join(" / ");
  for (const k of ["↵ 입력", "⌘↵ 입력+전송", "↑↓ 문장 이동", "E 고치기", "R 원문으로", "Space 길게 다시 말하기", "1~9 다른 프로필로 다시 정리", "Delete 지우기", "⌘E 전체 편집", "I 정보", "Esc 취소"]) {
    assert.match(all, new RegExp(k.replace(/[+?]/g, "\\$&")), k);
  }
  assert.match(caps(allKeys("browse", false)).join(" "), /Ctrl\+E 전체 편집/);
});

test("? 겹침은 지금 상태에 맞춘다: 고치기·전체 편집·대상 묻기·작업 중", () => {
  assert.deepEqual(caps(allKeys("edit_segment", true)), ["↵ 고치기 끝", "⇧↵ 줄바꿈", "Esc 고치기 취소"]);
  assert.deepEqual(caps(allKeys("edit_all", true)), ["⌘↵ 전체 편집 끝", "↵ 줄바꿈", "Esc 전체 편집 취소"]);
  assert.deepEqual(caps(allKeys("ask_target", true)), ["←→ · Tab 고르기", "↵ · Space 넣기", "Esc 돌아가기"]);
  assert.deepEqual(caps(allKeys("browse", true, true)), ["Esc 멈추기", "↑↓ 문장 이동"]);
});

test("? 키는 보기·대상 묻기·작업 중에 겹침을 열고 닫는다. 편집 칸에서는 글자다", () => {
  const help = { kind: "help" };
  assert.deepEqual(panelKey(key({ key: "?", code: "Slash", shift: true }), "browse"), help);
  assert.deepEqual(panelKey(key({ key: "?", code: "Slash", shift: true }), "ask_target"), help);
  assert.deepEqual(panelKey(key({ key: "?", code: "Slash", shift: true }), "browse", true), help);
  assert.deepEqual(panelKey(key({ key: "?", code: "Slash", shift: true }), "browse", false, true), help);
  assert.equal(panelKey(key({ key: "?", code: "Slash", shift: true }), "edit_segment"), null);
  assert.equal(panelKey(key({ key: "?", code: "Slash", shift: true }), "edit_all"), null);
  // 조합 중이면 조합 키다.
  assert.equal(panelKey(key({ key: "?", code: "Slash", shift: true, composing: true }), "browse"), null);
  // `/`(Shift 없음)는 아무것도 아니다 — 지금 키 동작에 없던 키라 새로 가로채지 않는다.
  assert.equal(panelKey(key({ key: "/", code: "Slash" }), "browse"), null);
});

test("? 겹침이 열려 있으면 Esc 는 어느 상태에서든 겹침만 닫는다(D-87)", () => {
  const esc = key({ key: "Escape" });
  const close = { kind: "close_help" };
  // 겹침이 닫혀 있으면 그 상태의 Esc 다.
  assert.deepEqual(panelKey(esc, "browse"), { kind: "cancel" });
  // 열려 있으면 패널을 취소하지 않고, 편집·대상 묻기·작업도 그대로 둔다.
  assert.deepEqual(panelKey(esc, "browse", false, false, true), close);
  assert.deepEqual(panelKey(esc, "browse", false, true, true), close);
  assert.deepEqual(panelKey(esc, "edit_segment", false, false, true), close);
  assert.deepEqual(panelKey(esc, "edit_all", false, false, true), close);
  assert.deepEqual(panelKey(esc, "ask_target", false, false, true), close);
  assert.deepEqual(panelKey(esc, "browse", true, false, true), close);
  // 조합 중의 Esc 는 입력기 몫이다.
  assert.equal(panelKey(key({ key: "Escape", composing: true }), "edit_segment", false, false, true), null);
  // 다른 키는 겹침이 열려 있어도 원래대로다(화면이 겹침을 닫는다).
  assert.deepEqual(panelKey(key({ key: "Enter" }), "browse", false, false, true), { kind: "insert", enter: false });
  assert.deepEqual(panelKey(key({ key: "?", code: "Slash", shift: true }), "browse", false, false, true), { kind: "help" });
});

test("편집 칸에서 받은 Esc 는 겹침을 닫을 때도 기본 동작을 막지 않는다(입력기가 조합을 끝내게, D-87)", () => {
  for (const mode of ["edit_segment", "edit_all"] as const) {
    assert.equal(keepsDefault({ kind: "close_help" }, mode), true, mode);
    assert.equal(keepsDefault({ kind: "cancel_edit" }, mode), true, mode);
  }
  // 편집 칸이 없으면 막는다(패널이 그 키를 다 쓴다).
  for (const mode of ["browse", "ask_target"] as const) assert.equal(keepsDefault({ kind: "close_help" }, mode), false, mode);
  assert.equal(keepsDefault({ kind: "cancel" }, "browse"), false);
  assert.equal(keepsDefault({ kind: "commit_edit" }, "edit_segment"), false);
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
  assert.equal(segmentBusyText({ kind: "recleaning", profile_id: "document", profile: "문서", name_is_default: true, loading_model: false }, 0), null);
  assert.equal(segmentBusyText(null, 0), null);
});

const chip = (number, name, current = false) => ({ number, id: `p${number}`, name, name_is_default: false, color: null, current });

test("위쪽 줄 프로필 칩: 앞 셋과 「+N」, 지금 프로필은 넘쳐도 보인다", () => {
  const two = [chip(1, "AI 코딩 도구"), chip(2, "메신저", true)];
  assert.deepEqual(chipRow(two), {
    chips: [
      { number: 1, name: "AI 코딩 도구", current: false },
      { number: 2, name: "메신저", current: true },
    ],
    more: 0,
  });
  const five = [chip(1, "기본"), chip(2, "Slack", true), chip(3, "메일"), chip(4, "코딩"), chip(5, "회의")];
  assert.deepEqual(
    chipRow(five).chips.map((c) => c.number),
    [1, 2, 3],
  );
  assert.equal(chipRow(five).more, 2);
  const late = [chip(1, "기본"), chip(2, "Slack"), chip(3, "메일"), chip(4, "코딩"), chip(5, "회의", true)];
  assert.deepEqual(
    chipRow(late).chips.map((c) => c.number),
    [1, 2, 5],
  );
  assert.equal(chipRow(late).more, 2);
  assert.deepEqual(chipRow([]), { chips: [], more: 0 });
});

test("작업 표시, 알림 문구", () => {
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

const names = new Map([["com.tinyspeck.slackmacgap", "Slack"]]);
const header = {
  profile: { id: "messenger", name: "메신저", color: null, icon: null, source: "app_match" },
  app_id: "com.tinyspeck.slackmacgap",
  llm_provider: "anthropic-fast",
  llm_note: null,
};

test("머리: 「→ <앱> 에 넣어요 · N곳 바뀜」, LLM 제공자는 머리에 없다(D-68)", () => {
  // 지운 조각은 글이 원문과 같아도 바뀐 곳이다.
  const segments = [
    segment(),
    segment({ text: "그대로.", original: "그대로." }),
    segment({ text: "지울 말", original: "지울 말", op: "delete" }),
  ];
  assert.deepEqual(headLine(header, segments, names, null), {
    before: "",
    target: "Slack",
    rest: "에 넣어요 · 2곳 바뀜",
    warning: null,
  });
  const same = [segment({ text: "그대로.", original: "그대로." })];
  assert.equal(headLine(header, same, names, null).rest, "에 넣어요 · 바뀐 곳 없음");
  assert.equal(headLine({ ...header, app_id: null }, same, names, null).target, "녹음을 시작한 앱");
  assert.equal(headLine({ ...header, app_id: "com.example.x" }, same, names, null).target, "com.example.x");
  assert.doesNotMatch(JSON.stringify(headLine(header, segments, names, null)), /anthropic/);
});

test("머리: 체인이 모두 실패해 원문을 보이면 그렇다고 알린다", () => {
  const view = headLine({ ...header, llm_provider: null, llm_note: "fallback_auth" }, [segment()], names, null);
  assert.equal(view.warning, "정리 실패 · 원문");
  assert.equal(headLine({ ...header, llm_provider: null, llm_note: "short_utterance" }, [], names, null).warning, null);
});

test("머리·요약: 정리 체인이 비어 원문인 것(fallback_no_provider)은 실패로 알리지 않는다", () => {
  const empty = { ...header, llm_provider: null, llm_note: "fallback_no_provider" };
  assert.equal(headLine(empty, [segment()], names, null).warning, null);
  const summary = { stt_provider: "local", stt_model: null, replacements: [], prompt_version: null, base_prompt_version: null };
  assert.equal(summaryLines(summary, empty)[0], "정리: 정리 체인 없음");
  assert.equal(summaryLines(summary, { ...empty, llm_note: "fallback_auth" })[0], "정리: 정리 실패 — 원문");
  inLang("en", () => {
    assert.equal(headLine(empty, [segment()], names, null).warning, null);
    assert.equal(headLine({ ...empty, llm_note: "fallback_timeout" }, [segment()], names, null).warning, "Cleanup failed");
    assert.equal(summaryLines(summary, empty)[0], "Cleanup: No cleanup chain");
  });
});

test("머리: 명령 방식은 선택을 바꾸거나 클립보드에 남긴다고 말한다", () => {
  const rewritten = [segment({ text: "새 글", original: "새 글" })];
  assert.deepEqual(headLine(header, rewritten, names, { selected_text: "옛 글", replaceable: true }), {
    before: "",
    target: "Slack",
    rest: "의 선택을 바꿔요",
    warning: null,
  });
  assert.deepEqual(headLine(header, rewritten, names, { selected_text: "옛 글", replaceable: false }), {
    before: "",
    target: null,
    rest: "클립보드에 남겨요",
    warning: null,
  });
  assert.equal(appName("com.example.unknown", names), "com.example.unknown");
  assert.equal(appName(null, names), null);
});

test("트레이스 요약: LLM 제공자(머리에서 옮겨 옴)·STT·사전 치환·프롬프트", () => {
  const lines = summaryLines(
    {
      stt_provider: "local",
      stt_model: "qwen3-asr-1.7b",
      replacements: [{ from: "깃헙", to: "GitHub" }],
      prompt_version: "0123456789abcdef",
      base_prompt_version: "3",
    },
    header,
  );
  assert.deepEqual(lines, [
    "정리: anthropic-fast",
    "STT: local · qwen3-asr-1.7b",
    "사전 치환: 깃헙 → GitHub",
    "프롬프트: 0123456789ab (기본 3)",
  ]);
  const none = summaryLines(
    { stt_provider: null, stt_model: null, replacements: [], prompt_version: null, base_prompt_version: null },
    { ...header, llm_provider: null, llm_note: "short_utterance" },
  );
  assert.deepEqual(none, ["정리: 짧아서 정리 안 함", "STT: 알 수 없음", "사전 치환: 없음", "프롬프트: LLM 을 부르지 않음"]);
  for (const [note, text] of [
    ["fallback_timeout", "정리 실패 — 원문"],
    ["disabled", "정리 끔"],
    [null, "정리 안 함"],
  ]) {
    const empty = { stt_provider: null, stt_model: null, replacements: [], prompt_version: null, base_prompt_version: null };
    assert.equal(summaryLines(empty, { ...header, llm_provider: null, llm_note: note })[0], `정리: ${text}`);
  }
});

const diff = (original, text) => wordDiff(original, text).map((p) => (p.kind === "same" ? p.text : `${p.kind === "del" ? "-" : "+"}[${p.text}]`)).join("");

test("문장 안 차이: 지운 낱말과 넣은 낱말, 공백은 그대로", () => {
  assert.equal(
    diff("어 스테이징은 그 오늘 저녁에 좀 확인 부탁드릴게요", "스테이징은 오늘 저녁에 확인 부탁드려요."),
    "-[어 ]스테이징은 -[그 ]오늘 저녁에 -[좀 ]확인 부탁드-[릴게요]+[려요.]",
  );
  assert.equal(diff("확인해 봐요", "확인해 봐."), "확인해 봐-[요]+[.]");
});

test("문장 안 차이: 한국어·영어 섞인 문장은 영어 낱말을 반으로 가르지 않는다", () => {
  assert.equal(diff("main 에 rebase 하고 배포", "main에 리베이스하고 deploy"), "main-[ ]에 -[rebase ]+[리베이스]하고 -[배포]+[deploy]");
  assert.equal(diff("cat 을 봤어", "car 를 봤어"), "-[cat 을]+[car 를] 봤어");
  assert.equal(diff("React 훅", "리액트 훅"), "-[React]+[리액트] 훅");
});

test("문장 안 차이: 바뀐 곳 사이의 영어 낱말은 지우고 다시 넣은 것으로 보이지 않는다", () => {
  const parts = wordDiff("음 그 rebase 하고 push 해 줘", "rebase하고 push해 줘.");
  assert.ok(
    parts.some((p) => p.kind === "same" && p.text.includes("rebase")),
    diff("음 그 rebase 하고 push 해 줘", "rebase하고 push해 줘."),
  );
  assert.ok(!parts.some((p) => p.kind !== "same" && /rebase|push/.test(p.text)));
  // 글자 하나는 그대로 합친다.
  assert.equal(diff("확인 부탁드릴게요", "확인 부탁드려요."), "확인 부탁드-[릴게요]+[려요.]");
});

test("문장 안 차이: 조사 경계는 낱말 뒤 조사를 공통으로 남긴다", () => {
  assert.equal(diff("깃헙에 올렸어", "GitHub에 올렸어"), "-[깃헙]+[GitHub]에 올렸어");
  assert.equal(diff("PR 확인", "PR을 확인"), "PR+[을] 확인");
});

test("문장 안 차이: 빈 문장과 같은 문장", () => {
  assert.deepEqual(wordDiff("", ""), []);
  assert.deepEqual(wordDiff("같아요", "같아요"), [{ kind: "same", text: "같아요" }]);
  assert.equal(diff("", "새로 넣음"), "+[새로 넣음]");
  assert.equal(diff("다 지움", ""), "-[다 지움]");
});

test("문장 안 차이: 앞뒤 공통 부분은 비교 전에 떼어 긴 문장도 끝만 바뀐 것으로 본다", () => {
  const long = Array.from({ length: 400 }, (_, i) => `w${i}`).join(" ");
  assert.deepEqual(wordDiff(long, `${long} 끝`), [
    { kind: "same", text: long },
    { kind: "ins", text: " 끝" },
  ]);
});

test("문장 안 차이: 아주 긴 문장이 통째로 다르면 낱말 비교를 건너뛰고 통째로 바꾼다", () => {
  // 사이사이 두 글자 넘는 공통 조각(「같은말」)이 있어, 낱말 비교를 하면 그것이 그대로 남는다 — 상한이 있어야 통째다.
  const a = Array.from({ length: 400 }, (_, i) => `w${i} 같은말`).join(" ");
  const b = Array.from({ length: 400 }, (_, i) => `v${i} 같은말`).join(" ");
  // 끝의 공통 「 같은말」만 떼고 가운데는 통째다.
  const tail = " 같은말";
  assert.deepEqual(wordDiff(a, b), [
    { kind: "del", text: a.slice(0, -tail.length) },
    { kind: "ins", text: b.slice(0, -tail.length) },
    { kind: "same", text: tail },
  ]);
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

test("명령 방식 패널의 키캡은 D-66 문구이고, 겹침에서 다시 말하기·다른 프로필·원문으로를 뺀다", () => {
  assert.deepEqual(caps(keyCaps("browse", true, false, true)), ["↵ 선택을 바꾸기", "⌘↵ 바꾸고 Enter", "E 고치기", "Esc 취소"]);
  const all = caps(allKeys("browse", true, false, true)).join(" / ");
  for (const k of ["↑↓ 문장 이동", "Delete 지우기", "⌘E 전체 편집", "I 정보"]) assert.match(all, new RegExp(k), k);
  assert.doesNotMatch(all, /다시 말하기|다른 프로필|원문으로/);
  assert.deepEqual(keyCaps("edit_segment", true, false, true), keyCaps("edit_segment", true));
});

test("편집할 수 없는 곳의 명령 패널은 Enter 가 클립보드에만 남긴다고 미리 보인다", () => {
  assert.equal(commandNote({ replaceable: false }), "편집할 수 없는 곳이라 바꾸지 않고 클립보드에만 남겨요");
  assert.equal(commandNote({ replaceable: true }), null);
  assert.equal(commandNote(null), null);
  assert.deepEqual(caps(keyCaps("browse", true, false, true, false)), ["↵ 클립보드에 남기기", "E 고치기", "Esc 취소"]);
  const all = caps(allKeys("browse", true, false, true, false)).join(" ");
  assert.match(all, /↵ 클립보드에 남기기/);
  assert.doesNotMatch(all, /바꾸기|⌘↵/);
});

function inLang(lang, body) {
  setLang(lang);
  try {
    body();
  } finally {
    setLang("ko");
  }
}

test("칩·다시 정리 표시는 기본 프로필 이름 그대로면 화면 언어의 이름이다(D-70)", () => {
  const profiles = [
    { number: 1, id: "ai_coding", name: "AI 코딩 도구", name_is_default: true, color: null, current: false },
    { number: 2, id: "document", name: "문서", name_is_default: false, color: null, current: true },
  ];
  const busy = { kind: "recleaning", profile_id: "messenger", profile: "메신저", name_is_default: true, loading_model: false };
  assert.deepEqual(chipRow(profiles).chips.map((c) => c.name), ["AI 코딩 도구", "문서"]);
  assert.equal(busyText(busy), "정리 중 · 메신저");
  inLang("en", () => {
    assert.deepEqual(chipRow(profiles).chips.map((c) => c.name), ["AI Coding Tools", "문서"]);
    assert.equal(busyText(busy), "Cleaning up · Messenger");
    assert.equal(busyText({ ...busy, name_is_default: false, loading_model: true }), "Loading model · 메신저");
  });
});

test("영어 화면: 머리 줄·키캡·알림·요약", () => {
  inLang("en", () => {
    const segments = [segment(), segment({ text: "그대로.", original: "그대로." })];
    assert.deepEqual(headLine(header, segments, names, null), {
      before: "Into ",
      target: "Slack",
      rest: "· 1 change",
      warning: null,
    });
    assert.equal(headLine(header, [segments[1]], names, null).rest, "· no changes");
    assert.equal(headLine(header, segments, names, { selected_text: "옛 글", replaceable: true }).before, "Replace selection in ");
    assert.deepEqual(caps(keyCaps("browse", true)), ["↵ Insert", "⌘↵ Insert+Send", "E Edit", "Esc Cancel"]);
    assert.match(caps(allKeys("browse", false)).join(" "), /Hold Space Say it again/);
    assert.equal(noteText({ kind: "discarded_edits", count: 1 }), "Discarded 1 edit and cleaned up again");
    assert.equal(waitingText(2), "2 dictations waiting — they'll be inserted after this preview");
    assert.equal(askTargetText("com.tinyspeck.slackmacgap", null, names), "Slack is no longer in front. Go back and insert into Slack, or insert into the current app?");
    assert.equal(changeMark({ ...segment(), tone_changed: true, words_changed: true }), "Tone changed · Changed a lot");
    assert.equal(opLabel("respeak"), "Said again");
  });
});

// 결함 2(편집 덮어쓰기): 고치는 중 다른 조각을 누르면 앞 조각의 고친 글이 새 조각의 편집 칸으로 넘어가 Enter 에 새 조각을
// 덮었다. 누른 조각의 글로 편집 칸을 채우고, 고치던 글은 앞 조각에 확정한다.
const pieces = [
  { text: "첫째.", original: "첫째." },
  { text: "둘째.", original: "둘째요." },
  { text: "셋째.", original: "셋째." },
  { text: "", original: "지운 넷째." },
];
const browsing = { mode: "browse" as const, selected: 0, draft: "", editedFrom: "" };
const editingSecond = { mode: "edit_segment" as const, selected: 1, draft: "고친 둘째.", editedFrom: "둘째." };

test("보기에서 조각을 누르면 그 조각의 글로 고치기를 연다", () => {
  assert.deepEqual(segmentClick(browsing, 1, pieces, false), {
    next: { mode: "edit_segment", selected: 1, draft: "둘째.", editedFrom: "둘째." },
    commit: null,
  });
  // 지운 조각은 원문으로 연다(`E` 와 같다).
  assert.equal(segmentClick(browsing, 3, pieces, false).next.draft, "지운 넷째.");
  // 전체 편집 뒤라 조각이 하나면 전체 편집 칸이다.
  assert.equal(segmentClick(browsing, 0, pieces.slice(0, 1), true).next.mode, "edit_all");
});

test("고치는 중 다른 조각을 누르면 고치던 글을 확정하고 누른 조각의 글로 편집 칸을 채운다", () => {
  const { next, commit } = segmentClick(editingSecond, 2, pieces, false);
  assert.deepEqual(commit, { index: 1, text: "고친 둘째." });
  assert.deepEqual(next, { mode: "edit_segment", selected: 2, draft: "셋째.", editedFrom: "셋째." });
  // 그 뒤 Enter 는 셋째 조각을 편집 칸의 글로 확정한다 — 둘째 조각의 글이 아니다.
  assert.deepEqual(panelKey(key({ key: "Enter" }), next.mode), { kind: "commit_edit" });
  assert.notEqual(next.draft, editingSecond.draft);
});

test("고치지 않은 채 다른 조각을 누르면 확정을 보내지 않는다", () => {
  const untouched = { ...editingSecond, draft: "둘째." };
  assert.equal(segmentClick(untouched, 0, pieces, false).commit, null);
  // 지운 조각은 원문으로 열린다 — 그대로 확정하면 지운 조각이 되살아난다.
  const deleted = { mode: "edit_segment" as const, selected: 3, draft: "지운 넷째.", editedFrom: "지운 넷째." };
  const click = segmentClick(deleted, 0, pieces, false);
  assert.equal(click.commit, null);
  assert.equal(click.next.draft, "첫째.");
  // 앞뒤 공백만 더한 것도 그대로다 — core 가 공백을 떼고 확정하므로 보내면 원문으로 되살아난다.
  assert.equal(segmentClick({ ...deleted, draft: "지운 넷째. " }, 0, pieces, false).commit, null);
  assert.equal(segmentClick({ ...deleted, draft: "\n 지운 넷째." }, 0, pieces, false).commit, null);
  // 글을 비웠으면 확정한다(비운 조각은 지운 것이다, core `PreviewDraft::edit`).
  assert.deepEqual(segmentClick({ ...editingSecond, draft: "" }, 0, pieces, false).commit, { index: 1, text: "" });
});

test("고치는 조각 안(편집 칸)을 누르면 아무것도 바꾸지 않는다", () => {
  assert.deepEqual(segmentClick(editingSecond, 1, pieces, false), { next: editingSecond, commit: null });
});

test("대상 묻기 중 조각을 누르면 고르기만 한다", () => {
  const asking = { mode: "ask_target" as const, selected: 0, draft: "", editedFrom: "" };
  assert.deepEqual(segmentClick(asking, 2, pieces, false), { next: { ...asking, selected: 2 }, commit: null });
});

test("키보드로 줄을 옮기면 편집 칸은 새 조각의 글로 열린다", () => {
  // 고치는 중의 ↑↓ 는 조각을 옮기지 않는다(편집 칸의 커서 이동). 줄을 옮기려면 Enter(확정)나 Esc(버림)로 먼저 나온다.
  assert.equal(panelKey(key({ key: "ArrowDown" }), "edit_segment"), null);
  assert.equal(panelKey(key({ key: "ArrowUp" }), "edit_segment"), null);
  assert.deepEqual(panelKey(key({ key: "Escape" }), "edit_segment"), { kind: "cancel_edit" });
  assert.deepEqual(panelKey(key({ key: "ArrowDown" }), "browse"), { kind: "move", by: 1 });
  assert.deepEqual(panelKey(key({ key: "e", code: "KeyE" }), "browse"), { kind: "edit" });
  assert.deepEqual(startEdit(pieces, 2, false), { mode: "edit_segment", selected: 2, draft: "셋째.", editedFrom: "셋째." });
  assert.equal(startEdit(pieces, 3, false).draft, "지운 넷째.");
});

test("편집 칸 이름은 고치는 조각이 바뀔 때만 달라진다(포커스 effect 가 기댄다)", () => {
  // 고치는 중 다른 조각을 클릭하면 모드는 그대로라 편집 칸 이름이 달라져야 새 편집 칸에 포커스가 간다.
  const click = segmentClick(editingSecond, 2, pieces, false).next;
  assert.notEqual(editTarget(click.mode, click.selected), editTarget(editingSecond.mode, editingSecond.selected));
  // 보기 중 ↑↓ 로 고른 조각이 바뀌어도 같다 — 루트에 포커스를 다시 주지 않는다.
  assert.equal(editTarget("browse", 1), editTarget("browse", 2));
});
