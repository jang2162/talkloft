// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import { appName, askChoiceAfter, askTargetText, changeMark, clampIndex, headerParts, keyHints, opLabel, panelKey, summaryLines, waitingText } from "./view.ts";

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

test("키 안내에 B 의 키(1~9, Space)는 없다", () => {
  const hints = keyHints("browse", true).join(" ");
  assert.match(hints, /⌘Enter 입력\+전송/);
  assert.doesNotMatch(hints, /Space|1~9/);
  assert.match(keyHints("browse", false).join(" "), /Ctrl\+Enter/);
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
