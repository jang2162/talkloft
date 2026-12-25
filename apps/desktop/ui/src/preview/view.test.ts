// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import { setLang } from "../i18n/index.ts";
import { ModifierSides } from "./panelKeys.ts";
import {
  afterChord,
  allKeys,
  appName,
  askChoiceAfter,
  askTargetText,
  behindView,
  COMPOSITION_END_GRACE_MS,
  CompositionTracker,
  chipRow,
  commandNote,
  ESCAPE_SETTLE_MS,
  editTarget,
  failureText,
  floats,
  headLine,
  IME_COMMIT_WINDOW_MS,
  isCompositionInput,
  keyCaps,
  keyTrace,
  localNoteView,
  noteView,
  panelKey,
  recleanText,
  retryable,
  retryPurposes,
  summaryLines,
  voiceText,
  waitingText,
  locksText,
} from "./view.ts";

const key = (over = {}) => ({
  key: "",
  code: "",
  mod: false,
  meta: over.mod ?? false,
  ctrl: false,
  shift: false,
  alt: false,
  sides: new ModifierSides(),
  repeat: false,
  composing: false,
  ...over,
});
const NO_KEYS = { edit_all: null, edit_selection: null, respeak: null, record: [] };
const KEYS = { edit_all: "cmd+k", edit_selection: "cmd+j", respeak: "cmd+r", record: [] };
const panel = (over = {}) => ({
  mode: "edit",
  busy: false,
  command: false,
  help: false,
  popup: false,
  recording: null,
  keys: NO_KEYS,
  ...over,
});
const enter = (over = {}) => key({ key: "Enter", code: "Enter", ...over });
const escape = (over = {}) => key({ key: "Escape", code: "Escape", ...over });
const digit = (n: number, over = {}) => key({ key: String(n), code: `Digit${n}`, mod: true, ...over });

function inLang(lang, body) {
  setLang(lang);
  try {
    body();
  } finally {
    setLang("ko");
  }
}

test("enter_is_a_newline_and_cmd_enter_inserts", () => {
  assert.equal(panelKey(enter(), panel()), null);
  assert.equal(panelKey(enter({ shift: true }), panel()), null);
  assert.deepEqual(panelKey(enter({ mod: true }), panel()), { kind: "insert", enter: false });
  assert.deepEqual(panelKey(enter({ code: "NumpadEnter", mod: true }), panel()), { kind: "insert", enter: false });
  // 작업 중에는 넣지 않지만 웹뷰가 줄을 바꾸지 않게 막는다.
  assert.deepEqual(panelKey(enter({ mod: true }), panel({ busy: true })), { kind: "ignore" });
});

test("cmd_shift_enter_inserts_and_sends", () => {
  assert.deepEqual(panelKey(enter({ mod: true, shift: true }), panel()), { kind: "insert", enter: true });
  assert.deepEqual(panelKey(enter({ mod: true, shift: true }), panel({ command: true })), { kind: "insert", enter: true });
});

test("cmd_enter_during_a_composition_is_not_swallowed", () => {
  // 한글은 마지막 글자가 늘 조합 중이다. 입력기가 `key` 를 바꿔 보내도 물리 키로 알아본다.
  assert.deepEqual(panelKey(enter({ key: "Process", mod: true, composing: true }), panel()), { kind: "insert", enter: false });
  assert.deepEqual(panelKey(digit(2, { composing: true }), panel()), { kind: "reclean", number: 2 });
});

test("letters_are_never_shortcuts", () => {
  const letters = [..."abcdefghijklmnopqrstuvwxyz"].map((c) => key({ key: c, code: `Key${c.toUpperCase()}` }));
  const digits = [1, 2, 3, 4, 5, 6, 7, 8, 9].map((n) => digit(n, { mod: false }));
  const others = [
    key({ key: "ㄷ", code: "KeyE" }),
    key({ key: " ", code: "Space" }),
    key({ key: "?", code: "Slash", shift: true }),
    key({ key: "Delete", code: "Delete" }),
    key({ key: "Backspace", code: "Backspace" }),
    key({ key: "ArrowUp", code: "ArrowUp" }),
    key({ key: "Tab", code: "Tab" }),
  ];
  for (const state of [panel(), panel({ busy: true }), panel({ command: true }), panel({ help: true })]) {
    for (const input of [...letters, ...digits, ...others]) {
      assert.equal(panelKey(input, state), null, `${input.code} ${JSON.stringify(state)}`);
      assert.equal(panelKey({ ...input, shift: true }, state), null, `⇧${input.code}`);
    }
    // 에디터의 편집 키(⌘C, ⌘Z, ⌘A …)도 가로채지 않는다.
    for (const input of letters) assert.equal(panelKey({ ...input, mod: true, meta: true }, state), null, `⌘${input.code}`);
  }
});

const voiceKey = (letter: string, over = {}) => key({ key: letter, code: `Key${letter.toUpperCase()}`, mod: true, ...over });

test("panel_shortcuts_follow_the_settings", () => {
  const on = panel({ keys: KEYS });
  assert.deepEqual(panelKey(voiceKey("k"), on), { kind: "voice", purpose: "edit_all" });
  assert.deepEqual(panelKey(voiceKey("j"), on), { kind: "voice", purpose: "edit_selection" });
  assert.deepEqual(panelKey(voiceKey("r"), on), { kind: "voice", purpose: "respeak" });
  // 한글 입력기가 켜져 있고 조합 중이어도 물리 키로 알아본다.
  assert.deepEqual(panelKey(voiceKey("k", { key: "ㅏ", composing: true }), on), { kind: "voice", purpose: "edit_all" });
  // 없앤 것은 듣지 않고, 바꾼 것은 바꾼 키만 듣는다.
  const changed = panel({ keys: { edit_all: "ctrl+alt+e", edit_selection: null, respeak: "f5", record: [] } });
  for (const letter of ["k", "j", "r"]) assert.equal(panelKey(voiceKey(letter), changed), null, letter);
  assert.deepEqual(panelKey(key({ key: "∑", code: "KeyE", ctrl: true, alt: true }), changed), { kind: "voice", purpose: "edit_all" });
  assert.deepEqual(panelKey(key({ key: "F5", code: "F5" }), changed), { kind: "voice", purpose: "respeak" });
  assert.equal(panelKey(voiceKey("k", { shift: true }), on), null);
  // 명령 방식 패널에서도 듣고, 어디에 넣을지 묻는 동안에는 듣지 않는다.
  assert.deepEqual(panelKey(voiceKey("k"), panel({ keys: KEYS, command: true })), { kind: "voice", purpose: "edit_all" });
  assert.equal(panelKey(voiceKey("k"), panel({ keys: KEYS, mode: "ask_target" })), null);
});

test("same_key_stops_the_recording", () => {
  const recording = panel({ keys: KEYS, busy: true, recording: "edit_all" });
  assert.deepEqual(panelKey(voiceKey("k"), recording), { kind: "voice_stop" });
  // 다른 목적의 키와, 길게 눌러 되풀이된 키는 녹음을 끝내지 않는다.
  assert.deepEqual(panelKey(voiceKey("j"), recording), { kind: "ignore" });
  assert.deepEqual(panelKey(voiceKey("k", { repeat: true }), recording), { kind: "ignore" });
  assert.deepEqual(panelKey(voiceKey("k", { repeat: true }), panel({ keys: KEYS })), { kind: "ignore" });
  // 녹음이 끝나 처리하는 중이면 아무것도 하지 않는다.
  assert.deepEqual(panelKey(voiceKey("k"), panel({ keys: KEYS, busy: true })), { kind: "ignore" });
});

test("⌘1~⌘9 는 다시 정리다. 작업 중에는 막고 명령 방식과 ⌘⇧·AltGr 는 가로채지 않는다", () => {
  assert.deepEqual(panelKey(digit(1), panel()), { kind: "reclean", number: 1 });
  assert.deepEqual(panelKey(digit(9, { key: "(", code: "Numpad9" }), panel()), { kind: "reclean", number: 9 });
  assert.equal(panelKey(digit(0), panel()), null);
  assert.deepEqual(panelKey(digit(1), panel({ busy: true })), { kind: "ignore" });
  assert.equal(panelKey(digit(1), panel({ command: true })), null);
  assert.equal(panelKey(digit(4, { shift: true }), panel()), null);
  // Windows 의 AltGr 는 Ctrl+Alt 로 온다. 기호를 넣는 키다.
  assert.equal(panelKey(digit(2, { alt: true }), panel()), null);
  assert.equal(panelKey(enter({ mod: true, alt: true }), panel()), null);
});

test("escape_closes_one_thing_at_a_time", () => {
  // 1. 조합 중이면 입력기가 쓴다. 무엇이 떠 있어도 같다.
  for (const state of [panel(), panel({ busy: true }), panel({ help: true }), panel({ mode: "ask_target" })]) {
    assert.equal(panelKey(escape({ composing: true }), state), null);
  }
  // 2. 도는 작업. 3. 겹쳐 뜬 것. 4. 패널.
  assert.deepEqual(panelKey(escape(), panel({ busy: true, help: true })), { kind: "stop" });
  assert.deepEqual(panelKey(escape(), panel({ help: true, mode: "ask_target" })), { kind: "close_help" });
  assert.deepEqual(panelKey(escape(), panel({ mode: "ask_target" })), { kind: "back" });
  // 녹음 중에는 떠 있는 것이 있어도 녹음만 멈춘다. 선택 단추나 목적 고르기는 패널보다 먼저 닫는다.
  assert.deepEqual(panelKey(escape(), panel({ busy: true, popup: true, recording: "edit_selection" })), { kind: "stop" });
  assert.deepEqual(panelKey(escape(), panel({ help: true, popup: true })), { kind: "close_help" });
  assert.deepEqual(panelKey(escape(), panel({ popup: true })), { kind: "close_popup" });
  assert.deepEqual(panelKey(escape(), panel()), { kind: "cancel" });
  assert.deepEqual(panelKey(escape(), panel({ command: true })), { kind: "cancel" });
});

test("a_held_escape_closes_only_one_thing", () => {
  const states = [
    panel(),
    panel({ busy: true }),
    panel({ busy: true, recording: "edit_all" }),
    panel({ help: true }),
    panel({ popup: true }),
    panel({ mode: "ask_target" }),
    panel({ command: true }),
  ];
  for (const state of states) {
    assert.deepEqual(panelKey(escape({ repeat: true }), state), { kind: "ignore" }, JSON.stringify(state));
    // 조합 중이면 되풀이된 것도 입력기가 쓴다.
    assert.equal(panelKey(escape({ repeat: true, composing: true }), state), null);
  }
});

test("held_panel_keys_run_once_and_held_editing_keys_repeat", () => {
  for (const state of [panel(), panel({ busy: true }), panel({ mode: "ask_target" })]) {
    for (const over of [{}, { shift: true }, { composing: true, key: "Process" }, { code: "NumpadEnter" }]) {
      assert.deepEqual(panelKey(enter({ mod: true, repeat: true, ...over }), state), { kind: "ignore" }, JSON.stringify([over, state]));
    }
  }
  for (let n = 1; n <= 9; n += 1) assert.deepEqual(panelKey(digit(n, { repeat: true }), panel()), { kind: "ignore" });
  // `⌘Enter` 를 누른 채 `⌘` 만 먼저 떼도, 방금 뜬 안내의 단추를 저절로 고르지 않는다.
  const asking = panel({ mode: "ask_target" });
  assert.deepEqual(panelKey(enter({ repeat: true }), asking), { kind: "ignore" });
  assert.deepEqual(panelKey(key({ key: " ", code: "Space", repeat: true }), asking), { kind: "ignore" });

  const editing = [
    enter(),
    key({ key: "Backspace", code: "Backspace" }),
    key({ key: "ArrowLeft", code: "ArrowLeft" }),
    key({ key: "a", code: "KeyA" }),
    key({ key: "z", code: "KeyZ", mod: true, meta: true }),
    key({ key: "z", code: "KeyZ", mod: true, meta: true, shift: true }),
    key({ key: "Backspace", code: "Backspace", mod: true, meta: true }),
    key({ key: "ArrowLeft", code: "ArrowLeft", mod: true, meta: true }),
  ];
  for (const input of editing) assert.equal(panelKey({ ...input, repeat: true }, panel({ keys: KEYS })), null, input.code);
});

test("어디에 넣을지 묻는 동안: 키보드만으로 단추를 고르고 누른다(포커스가 루트에 있어도, 앱 확인 2회차)", () => {
  const asking = panel({ mode: "ask_target" });
  assert.deepEqual(panelKey(key({ key: "Escape" }), asking), { kind: "back" });
  assert.deepEqual(panelKey(key({ key: "Enter" }), asking), { kind: "ask_confirm" });
  assert.deepEqual(panelKey(key({ key: " ", code: "Space" }), asking), { kind: "ask_confirm" });
  assert.deepEqual(panelKey(key({ key: "Tab" }), asking), { kind: "ask_move", by: 1 });
  assert.deepEqual(panelKey(key({ key: "Tab", shift: true }), asking), { kind: "ask_move", by: -1 });
  assert.deepEqual(panelKey(key({ key: "ArrowRight" }), asking), { kind: "ask_move", by: 1 });
  assert.deepEqual(panelKey(key({ key: "ArrowLeft" }), asking), { kind: "ask_move", by: -1 });
  assert.equal(panelKey(key({ key: "Enter", mod: true }), asking), null);
  assert.equal(panelKey(key({ key: "e", code: "KeyE" }), asking), null);
  assert.equal(panelKey(key({ key: "Enter", composing: true }), asking), null);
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
    "TextEdit 앱이 더 이상 앞에 없습니다. TextEdit에 입력할까요, com.apple.UserNotificationCenter에 입력할까요?",
  );
  assert.match(askTargetText(null, null, names), /^녹음을 시작한 앱이 더 이상.*현재 앱에 입력할까요\?$/);
});

const caps = (list) => list.map((c) => `${c.keys} ${c.label}`);
const context = (over = {}) => ({ mac: true, mode: "edit", busy: false, command: null, keys: NO_KEYS, ...over });

test("아래 키캡: 입력, 입력 후 전송, 되돌리기, 취소. 작업 중에는 멈추기만(D-68)", () => {
  assert.deepEqual(caps(keyCaps(context())), ["⌘↵ 입력", "⌘⇧↵ 입력 후 전송", "⌘Z 실행 취소", "Esc 취소"]);
  assert.deepEqual(caps(keyCaps(context({ mac: false }))).slice(0, 3), [
    "Ctrl+↵ 입력",
    "Ctrl+Shift+↵ 입력 후 전송",
    "Ctrl+Z 실행 취소",
  ]);
  assert.deepEqual(caps(keyCaps(context({ busy: true }))), ["Esc 중지"]);
  assert.deepEqual(caps(allKeys(context({ busy: true }))), ["Esc 중지"]);
  assert.deepEqual(caps(keyCaps(context({ mode: "ask_target" }))), ["←→ 선택", "↵ 입력", "Esc 돌아가기"]);
});

test("모든 키 겹침은 지금 되는 것만 보인다", () => {
  const all = caps(allKeys(context())).join(" / ");
  for (const k of ["↵ 줄바꿈", "⌘Z 실행 취소", "⌘⇧Z 다시 실행", "⌘1~9 다른 프로필로 다시 정리", "녹음 단축키 커서 위치에", "Esc 취소"]) {
    assert.ok(all.includes(k), k);
  }
  // 아직 없는 기능과 없앤 키를 안내하지 않는다.
  assert.doesNotMatch(all, /전체 내용 수정|선택영역 수정|다시 녹음|자동|⌘K|⌘J|⌘R|Space|문장/);
  const voice = caps(allKeys(context({ keys: KEYS }))).join(" / ");
  for (const k of ["⌘K 전체 내용 수정", "⌘J 선택영역 수정", "⌘R 다시 녹음"]) assert.ok(voice.includes(k), k);
  assert.doesNotMatch(voice, /자동/);
});

test("명령 방식 패널의 키캡은 D-66 문구이고, 겹침에서 다시 정리를 뺀다", () => {
  const command = { replaceable: true };
  assert.deepEqual(caps(keyCaps(context({ command }))).slice(0, 2), ["⌘↵ 선택 텍스트 바꾸기", "⌘⇧↵ 바꾸고 Enter"]);
  const all = caps(allKeys(context({ command }))).join(" / ");
  assert.doesNotMatch(all, /다른 프로필/);
  assert.match(all, /녹음 단축키 커서 위치에/);
});

test("편집할 수 없는 곳의 명령 패널은 입력이 클립보드에만 남긴다고 미리 보인다", () => {
  assert.equal(commandNote({ replaceable: false }), "편집할 수 없는 곳이라 클립보드에만 복사합니다");
  assert.equal(commandNote({ replaceable: true }), null);
  assert.equal(commandNote(null), null);
  const command = { replaceable: false };
  assert.equal(caps(keyCaps(context({ command })))[0], "⌘↵ 클립보드에 남기기");
  const all = caps(allKeys(context({ command }))).join(" ");
  assert.doesNotMatch(all, /바꾸기|바꾸고|⇧↵/);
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

const reclean = { kind: "recleaning", profile_id: "document", profile: "문서", name_is_default: false, loading_model: false } as const;

test("녹음 단축키를 누른 채 온 조작: 도는 작업이 없으면 하고, 같은 목적의 녹음이면 끝내고, 다른 작업이면 하지 않는다", () => {
  const voice = { kind: "voice", purpose: "edit_all" } as const;
  const insert = { kind: "insert", enter: false } as const;
  const recording = { kind: "voice", purpose: "edit_all", stage: { kind: "recording", started_at_ms: 0, finish_key: null, held: false } } as const;
  assert.deepEqual(afterChord(voice, null), voice);
  assert.deepEqual(afterChord(insert, null), insert);
  assert.deepEqual(afterChord(voice, recording), { kind: "voice_stop" });
  assert.equal(afterChord({ kind: "voice", purpose: "respeak" }, recording), null);
  assert.equal(afterChord(insert, recording), null);
  assert.equal(afterChord(voice, { ...recording, stage: { kind: "transcribing" } }), null);
  assert.equal(afterChord(insert, reclean), null);
  // 누를 때 돌던 다른 작업이 그사이 끝났다. 도는 중에 누른 것처럼 하지 않는다.
  assert.equal(afterChord(insert, null, true), null);
  assert.equal(afterChord(voice, null, true), null);
  assert.deepEqual(afterChord(voice, recording, true), { kind: "voice_stop" });
});

test("글을 쓰는 명령만 녹음을 버리기를 기다리는 동안 글을 잠근다", () => {
  assert.ok(locksText({ kind: "insert", enter: true }));
  assert.ok(locksText({ kind: "reclean", number: 1 }));
  assert.ok(locksText({ kind: "voice", purpose: "respeak" }));
  for (const kind of ["voice_stop", "ask_confirm", "ignore"] as const) assert.ok(!locksText({ kind }), kind);
  assert.ok(!locksText(null));
});

test("작업 표시: 다시 정리는 프로필, 음성 수정은 목적과 단계", () => {
  assert.equal(recleanText(null), null);
  assert.equal(recleanText(reclean), "정리 중 · 문서");
  assert.equal(recleanText({ ...reclean, loading_model: true }), "모델 불러오는 중 · 문서");
  const recording = { kind: "recording", started_at_ms: 0, finish_key: "enter", held: false } as const;
  assert.equal(recleanText({ kind: "voice", purpose: "append", stage: recording }), null);
  assert.equal(voiceText("respeak", recording), "다시 녹음");
  assert.equal(voiceText("append", { kind: "transcribing" }), "커서 위치에 추가 · 받아쓰는 중");
  assert.equal(voiceText("append", { kind: "cleaning", loading_model: false }), "커서 위치에 추가 · 정리 중");
  assert.equal(voiceText("respeak", { kind: "cleaning", loading_model: true }), "다시 녹음 · 모델 불러오는 중");
});

test("알림: 알약으로만 보이던 것도 패널 안의 문구와 색이 있다", () => {
  assert.equal(noteView(null), null);
  assert.deepEqual(noteView({ kind: "discarded_edits", count: 2 }), { text: "수정 2개를 버리고 다시 정리했습니다", tone: "info" });
  assert.deepEqual(noteView({ kind: "reclean_failed" }), { text: "다시 정리하지 못했습니다", tone: "error" });
  assert.deepEqual(noteView({ kind: "nothing_heard" }), { text: "인식된 말이 없습니다", tone: "info" });
  assert.match(noteView({ kind: "needs_selection" })?.text ?? "", /먼저 선택하세요/);
  assert.match(noteView({ kind: "llm_off" })?.text ?? "", /LLM 정리가 꺼져 있어/);
  assert.equal(noteView({ kind: "nothing_to_edit" })?.tone, "warn");
  assert.deepEqual(noteView({ kind: "notice", notice: { kind: "preview_open" } }), {
    text: "미리보기를 먼저 종료하세요",
    tone: "info",
  });
  // 뒤에서 끝난 받아쓰기의 실패는 이 패널의 글 이야기가 아니라고 밝힌다.
  const behind = behindView({ kind: "transcription_failed" });
  assert.match(behind.text, /^다른 받아쓰기: ./);
  assert.equal(behind.tone, "error");
  assert.equal(localNoteView(null), null);
  assert.match(localNoteView("voice_raw")?.text ?? "", /받아쓴 그대로/);
  assert.match(localNoteView("stale")?.text ?? "", /적용하지 않았습니다/);
});

const failure = (over = {}) => ({
  kind: "voice_failed",
  turn: 3,
  purpose: "edit_selection",
  reason: "timeout",
  heard: "영어로 바꿔 줘",
  purposes: ["edit_all", "edit_selection", "respeak"],
  ...over,
});

test("실패한 음성 수정: 알아들은 말이 있으면 다시 실행할 목적을, 없으면 까닭 한 줄만 보인다", () => {
  const note = failure();
  assert.equal(noteView(note), null);
  assert.deepEqual(retryable(note), note);
  assert.deepEqual(
    retryPurposes(note).map((p) => [p.purpose, p.label]),
    [["edit_selection", "다시 시도"], ["edit_all", "전체 내용 수정"], ["respeak", "선택 부분을 이 말로 변경"]],
  );
  // 선택이 풀려 같은 목적을 할 수 없으면 「다시 시도」가 없다.
  assert.deepEqual(
    retryPurposes(failure({ purposes: ["edit_all", "append"] })).map((p) => p.label),
    ["전체 내용 수정", "이 말을 커서 위치에 삽입"],
  );
  const unheard = failure({ heard: "", purposes: [], reason: "not_transcribed" });
  assert.equal(retryable(unheard), null);
  assert.deepEqual(noteView(unheard), { text: "말을 받아쓰지 못했습니다. 글은 그대로입니다", tone: "error" });
  const reasons = ["not_transcribed", "no_place", "llm_off", "no_provider", "no_key", "timeout", "bad_answer", "unavailable"];
  for (const lang of ["ko", "en"]) {
    inLang(lang, () => assert.equal(new Set(reasons.map(failureText)).size, reasons.length, lang));
  }
});

const now = (over = {}) => ({ busy: null, asking: false, failed: null, applied: null, selected: false, barClosed: false, ...over });

test("typing_hides_the_bar", () => {
  // 글자를 치거나 드래그를 시작하면 에디터가 고른 자리를 거둔다(`onSelectionDone(null)`).
  assert.deepEqual(floats(now({ selected: true })), { status: null, bar: true });
  assert.deepEqual(floats(now()), { status: null, bar: false });
  assert.equal(floats(now({ selected: true, barClosed: true })).bar, false);
  assert.equal(floats(now({ selected: true, asking: true })).bar, false);
});

test("글 옆에는 한 번에 하나만 뜬다: 작업, 실패, 결과, 선택 단추", () => {
  const voice = (purpose: string) => ({ kind: "voice", purpose, stage: { kind: "transcribing" } });
  const busy = floats(now({ busy: voice("edit_selection"), selected: true, failed: failure(), applied: "respeak" }));
  assert.deepEqual([busy.status?.kind, busy.status?.beside, busy.bar], ["voice", true, false]);
  assert.equal(floats(now({ busy: voice("edit_all"), selected: true })).status?.beside, false);
  assert.deepEqual(floats(now({ busy: reclean, selected: true })), { status: null, bar: false });
  const failed = floats(now({ failed: failure(), selected: true, applied: "respeak" }));
  assert.deepEqual([failed.status?.kind, failed.status?.beside, failed.bar], ["failed", true, false]);
  // 전체 내용 수정의 실패는 아래쪽이라 선택 단추와 함께 있을 수 있다.
  const all = floats(now({ failed: failure({ purpose: "edit_all" }), selected: true }));
  assert.deepEqual([all.status?.beside, all.bar], [false, true]);
  assert.deepEqual(floats(now({ applied: "edit_selection" })).status, { kind: "applied", purpose: "edit_selection", beside: true });
  const next = floats(now({ applied: "edit_selection", selected: true }));
  assert.deepEqual([next.status?.beside, next.bar], [false, true]);
});

const names = new Map([["com.tinyspeck.slackmacgap", "Slack"]]);
const header = {
  profile: { id: "messenger", name: "메신저", color: null, icon: null, source: "app_match" },
  app_id: "com.tinyspeck.slackmacgap",
  llm_provider: "anthropic-fast",
  llm_note: null,
};

test("머리: 「→ <앱> 에 넣어요」, LLM 제공자는 머리에 없다(D-68)", () => {
  assert.deepEqual(headLine(header, names, null), { before: "", target: "Slack", rest: "에 입력합니다", warning: null });
  assert.equal(headLine({ ...header, app_id: null }, names, null).target, "녹음을 시작한 앱");
  assert.equal(headLine({ ...header, app_id: "com.example.x" }, names, null).target, "com.example.x");
  assert.doesNotMatch(JSON.stringify(headLine(header, names, null)), /anthropic/);
});

test("머리: 체인이 모두 실패해 원문을 보이면 그렇다고 알린다", () => {
  const view = headLine({ ...header, llm_provider: null, llm_note: "fallback_auth" }, names, null);
  assert.equal(view.warning, "정리 실패 · 원문");
  assert.equal(headLine({ ...header, llm_provider: null, llm_note: "short_utterance" }, names, null).warning, null);
});

test("머리·요약: 정리 체인이 비어 원문인 것(fallback_no_provider)은 실패로 알리지 않는다", () => {
  const empty = { ...header, llm_provider: null, llm_note: "fallback_no_provider" };
  assert.equal(headLine(empty, names, null).warning, null);
  const summary = { stt_provider: "local", stt_model: null, replacements: [], prompt_version: null, base_prompt_version: null };
  assert.equal(summaryLines(summary, empty)[0], "정리: 정리 체인 없음");
  assert.equal(summaryLines(summary, { ...empty, llm_note: "fallback_auth" })[0], "정리: 정리 실패(원문)");
  inLang("en", () => {
    assert.equal(headLine(empty, names, null).warning, null);
    assert.equal(headLine({ ...empty, llm_note: "fallback_timeout" }, names, null).warning, "Cleanup failed");
    assert.equal(summaryLines(summary, empty)[0], "Cleanup: No cleanup chain");
  });
});

test("머리: 명령 방식은 선택을 바꾸거나 클립보드에 남긴다고 말한다", () => {
  assert.deepEqual(headLine(header, names, { selected_text: "옛 글", replaceable: true }), {
    before: "",
    target: "Slack",
    rest: "의 선택 텍스트를 바꿉니다",
    warning: null,
  });
  assert.deepEqual(headLine(header, names, { selected_text: "옛 글", replaceable: false }), {
    before: "",
    target: null,
    rest: "클립보드에 복사합니다",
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
    "음성 인식: local · qwen3-asr-1.7b",
    "사전 치환: 깃헙 → GitHub",
    "프롬프트: 0123456789ab (기본 3)",
  ]);
  const none = summaryLines(
    { stt_provider: null, stt_model: null, replacements: [], prompt_version: null, base_prompt_version: null },
    { ...header, llm_provider: null, llm_note: "short_utterance" },
  );
  assert.deepEqual(none, ["정리: 짧아서 정리 안 함", "음성 인식: 알 수 없음", "사전 치환: 없음", "프롬프트: LLM 호출 없음"]);
  for (const [note, text] of [
    ["fallback_timeout", "정리 실패(원문)"],
    ["disabled", "정리 꺼짐"],
    [null, "정리 안 함"],
  ]) {
    const empty = { stt_provider: null, stt_model: null, replacements: [], prompt_version: null, base_prompt_version: null };
    assert.equal(summaryLines(empty, { ...header, llm_provider: null, llm_note: note })[0], `정리: ${text}`);
  }
});

test("뒤에 기다리는 받아쓰기가 있을 때만 그 수를 한 줄로 보인다", () => {
  assert.equal(waitingText(0), null);
  assert.match(waitingText(2) ?? "", /대기 중인 받아쓰기 2개/);
});

test("칩·다시 정리 표시는 기본 프로필 이름 그대로면 화면 언어의 이름이다(D-70)", () => {
  const profiles = [
    { number: 1, id: "ai_coding", name: "AI 코딩 도구", name_is_default: true, color: null, current: false },
    { number: 2, id: "document", name: "문서", name_is_default: false, color: null, current: true },
  ];
  const busy = { ...reclean, profile_id: "messenger", profile: "메신저", name_is_default: true };
  assert.deepEqual(chipRow(profiles).chips.map((c) => c.name), ["AI 코딩 도구", "문서"]);
  assert.equal(recleanText(busy), "정리 중 · 메신저");
  inLang("en", () => {
    assert.deepEqual(chipRow(profiles).chips.map((c) => c.name), ["AI Coding Tools", "문서"]);
    assert.equal(recleanText(busy), "Cleaning up · Messenger");
    assert.equal(recleanText({ ...busy, name_is_default: false, loading_model: true }), "Loading model · 메신저");
  });
});

test("영어 화면: 머리 줄·키캡·알림·요약", () => {
  inLang("en", () => {
    assert.deepEqual(headLine(header, names, null), { before: "Into ", target: "Slack", rest: "", warning: null });
    assert.equal(headLine(header, names, { selected_text: "옛 글", replaceable: true }).before, "Replace selection in ");
    assert.deepEqual(caps(keyCaps(context())), ["⌘↵ Insert", "⌘⇧↵ Insert and send", "⌘Z Undo", "Esc Cancel"]);
    assert.equal(noteView({ kind: "discarded_edits", count: 1 })?.text, "Discarded 1 edit and cleaned up again");
    assert.equal(waitingText(2), "2 dictations waiting. They're inserted after this preview");
    assert.equal(
      askTargetText("com.tinyspeck.slackmacgap", null, names),
      "Slack is no longer in front. Go back and insert into Slack, or insert into the current app?",
    );
    assert.equal(voiceText("append", { kind: "transcribing" }), "Add at cursor · Transcribing");
  });
});

// --- 조합과 `Esc` (D-61) ---

const EDITOR = editTarget("edit", "a");
const esc = { isComposing: false, keyCode: 27 };
/** 에디터에서 누른 `Esc` 의 조작. */
const escapeWith = (composing: boolean) => panelKey(escape({ composing }), panel())?.kind ?? null;

test("조합이 끝난 직후의 Escape 는 조합 키로 본다(결함 1: 패널이 닫히지 않는다)", () => {
  const tracker = new CompositionTracker();
  tracker.editing(EDITOR);
  assert.equal(tracker.composing(esc, 1000), false);
  // 조합 시작 → (조합 중의 키는 229) → Esc 가 조합을 끝냄(compositionend) → 조합이 아닌 Escape keydown.
  tracker.start();
  assert.equal(tracker.composing({ isComposing: true, keyCode: 229 }, 1010), true);
  assert.equal(tracker.composing(esc, 1015), true, "still inside the composition");
  tracker.end(1020);
  assert.equal(escapeWith(tracker.composing(esc, 1021)), null);
  // 조합이 끝나고 잠시 뒤의 Escape 는 패널 취소다.
  assert.equal(escapeWith(tracker.composing(esc, 1020 + COMPOSITION_END_GRACE_MS + 1)), "cancel");
});

test("조합 끝 이벤트 없이 에디터를 떠나도 조합이 갇혀 뒤의 Esc 를 삼키지 않는다", () => {
  const leave: [string, (tracker: CompositionTracker) => void][] = [
    ["묻는 안내가 떴다 닫힘", (t) => (t.editing(editTarget("ask_target", "a")), t.editing(EDITOR))],
    ["다음 발화의 에디터", (t) => t.editing(editTarget("edit", "b"))],
    ["패널이 닫히고 다시 열림", (t) => (t.reset(), t.editing(EDITOR))],
    ["잠그며 포커스를 뺌", (t) => t.blur()],
  ];
  for (const [what, go] of leave) {
    const tracker = new CompositionTracker();
    tracker.editing(EDITOR);
    tracker.start();
    go(tracker);
    assert.equal(tracker.composing(esc, 9000), false, what);
  }
  // 같은 에디터가 다시 그려지는 것은 조합을 버리지 않는다.
  const tracker = new CompositionTracker();
  tracker.editing(EDITOR);
  tracker.start();
  tracker.editing(EDITOR);
  assert.equal(tracker.composing(esc, 5001), true);
});

test("조합 이벤트는 에디터가 키를 받을 때만 본다", () => {
  const tracker = new CompositionTracker();
  tracker.start();
  assert.equal(tracker.composing({ isComposing: false, keyCode: 13 }, 100), false);
  tracker.end(100);
  assert.equal(tracker.composing(esc, 101), false);
  // 입력기가 알려 준 조합 키는 어느 때나 조합이다.
  assert.equal(tracker.composing({ isComposing: true, keyCode: 229 }, 102), true);
  assert.equal(editTarget("ask_target", "a"), null);
});

// 결함 1 다시 재현(d388097): 50ms 창으로는 실제 앱의 조합 중 Esc 가 편집 칸을 닫았다. 두 순서를 다 본다.
test("조합 끝 뒤 IPC 로 늦게 온 Escape 도 조합을 끝낸 키로 보고, 그 다음 Escape 는 패널 취소다", () => {
  const tracker = new CompositionTracker();
  tracker.editing(EDITOR);
  tracker.start(1000);
  tracker.end(1100);
  // 50ms 를 훌쩍 넘겨 와도 조합 끝을 가져가는 첫 keydown 이다.
  const first = tracker.composing(esc, 1100 + 200);
  assert.equal(first, true);
  assert.equal(panelKey(escape({ composing: first }), panel()), null);
  // 조합 끝은 한 번만 쓴다 — 바로 이어 누른 Escape 는 패널을 닫는다.
  const second = tracker.composing(esc, 1100 + 210);
  assert.equal(second, false);
  assert.deepEqual(panelKey(escape({ composing: second }), panel()), { kind: "cancel" });
  // 창이 지난 뒤의 조합 끝은 가져가지 않는다.
  tracker.start(2000);
  tracker.end(2010);
  assert.equal(tracker.composing(esc, 2010 + COMPOSITION_END_GRACE_MS + 1), false);
});

test("keyup 은 조합 끝을 가져가지 않는다", () => {
  const tracker = new CompositionTracker();
  tracker.editing(EDITOR);
  tracker.end(100);
  assert.equal(tracker.composing({ isComposing: false, keyCode: 27 }, 110, false), true);
  assert.equal(tracker.composing({ isComposing: false, keyCode: 27 }, 120), true, "keydown still claims it");
  assert.equal(tracker.composing({ isComposing: false, keyCode: 27 }, 130), false);
});

test("Escape 가 조합 이벤트보다 먼저 오면 미룬 패널 취소를 버린다", () => {
  const tracker = new CompositionTracker();
  const target = EDITOR;
  tracker.editing(target);
  // 조합 시작을 못 본 채(또는 조합이 아닌 것으로 온) Escape keydown → 패널 취소를 미룬다.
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

test("미룬 패널 취소는 그사이 조합이 없고 같은 에디터일 때만 닫는다", () => {
  const tracker = new CompositionTracker();
  const target = EDITOR;
  tracker.editing(target);
  // 앞 조합은 Escape 를 누르기 전에 끝났다.
  tracker.start(100);
  tracker.end(200);
  assert.equal(tracker.escapeSettled(1000, target), true);
  // 에디터가 바뀌었거나 닫혔으면 닫지 않는다.
  tracker.editing(editTarget("edit", "b"));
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
  const esc = keyTrace({ type: "keydown", key: "Escape", code: "Escape", isComposing: false, keyCode: 27 }, 12.34, "edit", "cancel");
  assert.deepEqual(esc, {
    event: "keydown",
    key: "Escape",
    code: "Escape",
    is_composing: false,
    key_code: 27,
    input_type: null,
    t_ms: 12.3,
    mode: "edit",
    decision: "cancel",
  });
  for (const [k, c] of [["g", "KeyG"], ["ㅎ", "KeyG"], ["하", "KeyK"], [" ", "Space"], ["😀", ""], ["1", "Digit1"]]) {
    const t = keyTrace({ type: "keydown", key: k, code: c }, 0, "edit");
    assert.equal(t.key, "<char>", k);
    if (c !== "") assert.equal(t.code, "<char>", c);
  }
  assert.equal(keyTrace({ type: "keydown", key: "Process", code: "KeyG", keyCode: 229 }, 0, "edit").key, "Process");
  // keyCode 도 글자를 되살린다(영문 g·a 는 71·65). 이름 있는 키의 keyCode 만 남긴다.
  for (const code of [71, 65, 32, 49, 188]) {
    assert.equal(keyTrace({ type: "keydown", key: "a", code: "KeyA", keyCode: code }, 0, "edit").key_code, 0, String(code));
  }
  for (const code of [229, 27, 13, 9, 8, 46, 16, 17, 18, 20, 91, 93, 37, 40, 0]) {
    assert.equal(keyTrace({ type: "keydown", key: "Process", keyCode: code }, 0, "edit").key_code, code, String(code));
  }
  // 입력 이벤트는 종류만 남는다(data 는 넣지 않는다).
  const input = keyTrace({ type: "beforeinput", inputType: "insertCompositionText" }, 0, "edit");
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

/** `Preview.tsx` 의 리스너처럼 이벤트를 먹이고, keydown 마다 판정(조작 이름, 조합이면 `composing`)을 돌려준다. */
function replay(tracker: CompositionTracker, events: Ev[], state = panel()): (string | null)[] {
  const decisions: (string | null)[] = [];
  for (const e of events) {
    if (e.type === "beforeinput") tracker.input(e.inputType ?? "", e.t);
    if (e.type !== "keydown") continue;
    const composing = tracker.composing({ isComposing: false, keyCode: e.keyCode ?? 0 }, e.t);
    const action = panelKey(key({ key: e.key ?? "", code: e.key ?? "", composing }), state);
    decisions.push(action?.kind ?? (composing ? "composing" : null));
  }
  return decisions;
}

test("결함 2: 조합 이벤트 없이 insertReplacementText 직후에 온 Escape 는 조합을 끝낸 키라 패널을 닫지 않는다", () => {
  const tracker = new CompositionTracker();
  tracker.editing(EDITOR);
  const first = { type: "keydown", key: "Escape", keyCode: 27, t: 229718 };
  assert.deepEqual(replay(tracker, [...HA_THEN_ESC, first]), ["composing", "composing", "composing"]);
  // 두 번째 Escape(조합 없음)는 패널을 닫는다 — 미룬 판정도 닫는다.
  assert.deepEqual(replay(tracker, [{ type: "keydown", key: "Escape", keyCode: 27, t: 231000 }]), ["cancel"]);
  assert.equal(tracker.escapeSettled(231000, EDITOR), true);
});

test("결함 2: 묻는 안내의 Enter·화살표는 에디터의 조합에 막히지 않는다", () => {
  const tracker = new CompositionTracker();
  tracker.editing(EDITOR);
  replay(tracker, HA_THEN_ESC);
  tracker.editing(editTarget("ask_target", "a"));
  const asking = panel({ mode: "ask_target" });
  assert.deepEqual(
    replay(tracker, [
      { type: "keydown", key: "ArrowRight", keyCode: 39, t: 229718 },
      { type: "keydown", key: "Enter", keyCode: 13, t: 229719 },
    ], asking),
    ["ask_move", "ask_confirm"],
  );
});

test("결함 2: 229 keydown 이 없던 글자 입력(영문) 직후의 Escape 는 패널 취소다", () => {
  const tracker = new CompositionTracker();
  tracker.editing(EDITOR);
  const decisions = replay(
    tracker,
    [
      { type: "keydown", key: "a", keyCode: 65, t: 100 },
      { type: "beforeinput", inputType: "insertText", t: 101 },
      { type: "keydown", key: "Escape", keyCode: 27, t: 110 },
    ],
  );
  assert.deepEqual(decisions, [null, "cancel"]);
});

test("결함 2: 조합을 확정하는 입력 없이 한참 뒤에 온 Escape 는 패널 취소다", () => {
  const tracker = new CompositionTracker();
  tracker.editing(EDITOR);
  const late = HA_THEN_ESC.slice(0, 8);
  const decisions = replay(tracker, [...late, { type: "keydown", key: "Escape", keyCode: 27, t: 228137 + IME_COMMIT_WINDOW_MS + 500 }]);
  assert.equal(decisions.at(-1), "cancel");
});

test("결함 2: 수정 키 keydown 은 조합을 풀지 않고, 조합과 무관한 keydown·blur·에디터 바뀜은 푼다", () => {
  const shift = { type: "keydown", key: "Shift", keyCode: 16, t: 229000 };
  const esc = { type: "keydown", key: "Escape", keyCode: 27, t: 229718 };
  // Shift(쌍자음)가 끼어도 확정 Escape 는 조합 키다.
  const t1 = new CompositionTracker();
  t1.editing(EDITOR);
  assert.equal(replay(t1, [...HA_THEN_ESC.slice(0, 8), shift, ...HA_THEN_ESC.slice(8), esc]).at(-1), "composing");
  // 조합과 무관한 keydown(예: Tab) 뒤에는 풀린다.
  const t2 = new CompositionTracker();
  t2.editing(EDITOR);
  const tab = { type: "keydown", key: "Tab", keyCode: 9, t: 229000 };
  assert.equal(replay(t2, [...HA_THEN_ESC.slice(0, 8), tab, ...HA_THEN_ESC.slice(8), esc]).at(-1), "cancel");
  // blur 뒤에도.
  const t3 = new CompositionTracker();
  t3.editing(EDITOR);
  replay(t3, HA_THEN_ESC);
  t3.blur();
  assert.equal(replay(t3, [esc]).at(-1), "cancel");
  // 에디터가 바뀐 뒤에도.
  const t4 = new CompositionTracker();
  t4.editing(EDITOR);
  replay(t4, HA_THEN_ESC);
  t4.editing(editTarget("edit", "b"));
  assert.equal(replay(t4, [esc]).at(-1), "cancel");
  // 에디터가 키를 받지 않으면(묻는 안내) 이 판정은 쓰지 않는다.
  const t5 = new CompositionTracker();
  const asking = panel({ mode: "ask_target" });
  replay(t5, HA_THEN_ESC, asking);
  assert.deepEqual(replay(t5, [esc], asking), ["back"]);
});
