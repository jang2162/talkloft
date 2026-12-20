import assert from "node:assert/strict";
import { test } from "node:test";
import { chordOf, keyName, ModifierSides, panelShortcut, shortcutLabel } from "./panelKeys.ts";

const pressed = (code: string, over = {}) => ({
  code,
  cmd: false,
  ctrl: false,
  alt: false,
  shift: false,
  sides: new ModifierSides(),
  ...over,
});
const only = (keys: string) => ({ edit_all: keys, edit_selection: null, respeak: null, record: [] });

test("물리 키는 설정의 정규 이름과 맞는다", () => {
  const cases = { KeyK: "k", Digit7: "7", F13: "f13", Numpad3: "keypad3", Backspace: "delete", Delete: "forwarddelete", Comma: "comma" };
  for (const [code, name] of Object.entries(cases)) assert.equal(keyName(code), name);
  assert.equal(keyName("MetaLeft"), null);
  assert.equal(keyName("Unidentified"), null);
});

test("수정 키가 모자라거나 남으면 그 단축키가 아니다", () => {
  const keys = only("cmd+shift+k");
  assert.equal(panelShortcut(pressed("KeyK", { cmd: true, shift: true }), keys), "edit_all");
  assert.equal(panelShortcut(pressed("KeyK", { cmd: true }), keys), null);
  assert.equal(panelShortcut(pressed("KeyK", { cmd: true, shift: true, alt: true }), keys), null);
  assert.equal(panelShortcut(pressed("KeyJ", { cmd: true, shift: true }), keys), null);
  // 설정이 없앤 것은 무엇을 눌러도 아니다.
  assert.equal(panelShortcut(pressed("KeyK", { cmd: true }), { edit_all: null, edit_selection: null, respeak: null, record: [] }), null);
});

test("좌우를 가른 단축키는 그쪽 키로만 듣는다", () => {
  const keys = only("right_cmd+k");
  const sides = new ModifierSides();
  const press = () => panelShortcut(pressed("KeyK", { cmd: true, sides }), keys);
  sides.note("keydown", "MetaLeft");
  assert.equal(press(), null);
  sides.note("keyup", "MetaLeft");
  sides.note("keydown", "MetaRight");
  assert.equal(press(), "edit_all");
  sides.note("keydown", "ShiftLeft");
  assert.equal(press(), "edit_all", "다른 수정 키의 좌우는 보지 않는다");
  // 패널이 키를 받기 전부터 눌려 있던 키의 좌우는 모른다. 그때는 듣는다.
  sides.clear();
  assert.equal(press(), "edit_all");
});

test("수정 키만 쓴 녹음 단축키를 누른 채 온 다른 키에는 그 단축키들의 이름이 붙는다", () => {
  const record = ["right_alt", "right_cmd"];
  const sides = new ModifierSides();
  const taken = (keys: string) => ({ keys, intercepted: true });
  const seen = (keys: string) => ({ keys, intercepted: false });
  // 녹음 단축키의 누름은 앱이 가로채 오지 않는다. 좌우를 모르면 Rust 에 묻는다.
  assert.deepEqual(chordOf(pressed("KeyK", { cmd: true, sides }), record), [taken("right_cmd")]);
  assert.deepEqual(chordOf(pressed("Enter", { cmd: true, shift: true, sides }), record), [taken("right_cmd")]);
  assert.deepEqual(chordOf(pressed("Backspace", { alt: true, sides }), record), [taken("right_alt")]);
  assert.deepEqual(chordOf(pressed("KeyK", { sides }), record), []);
  assert.deepEqual(chordOf(pressed("ShiftLeft", { cmd: true, shift: true, sides }), record), [], "수정 키는 다른 키가 아니다");
  assert.deepEqual(chordOf(pressed("KeyK", { cmd: true, sides }), []), []);
  sides.note("keydown", "MetaLeft");
  assert.deepEqual(chordOf(pressed("KeyK", { cmd: true, sides }), record), [], "왼쪽 ⌘");
  assert.deepEqual(chordOf(pressed("KeyK", { cmd: true, sides }), ["cmd"]), [seen("cmd")]);
  // 여럿을 함께 누르는 단축키는 모두 눌려야 한다.
  assert.deepEqual(chordOf(pressed("KeyK", { ctrl: true }), ["ctrl+alt"]), []);
  assert.deepEqual(chordOf(pressed("KeyK", { ctrl: true, alt: true }), ["ctrl+alt"]), [taken("ctrl+alt")]);
  // `fn` 은 실려 오지 않는다.
  assert.deepEqual(chordOf(pressed("KeyK"), ["fn"]), [seen("fn")]);
  assert.deepEqual(chordOf(pressed("KeyK", { cmd: true }), ["cmd+fn"]), [seen("cmd+fn")]);
  assert.deepEqual(chordOf(pressed("KeyK"), ["cmd+fn"]), []);
});

test("웹뷰가 본 누름은 녹음 단축키의 누름이 아니다", () => {
  const record = ["right_alt", "right_cmd"];
  // Shift 를 먼저 누르면 등록기가 ⌘ 을 단축키로 듣지 않아 웹뷰로 온다.
  const sides = new ModifierSides();
  for (const code of ["ShiftLeft", "MetaRight"]) sides.note("keydown", code);
  const shifted = chordOf(pressed("Enter", { cmd: true, shift: true, sides }), record);
  assert.deepEqual(shifted, [{ keys: "right_cmd", intercepted: false }]);
  // 둘을 함께 누르면 먼저 누른 것만 단축키로 듣는다.
  const both = new ModifierSides();
  both.note("keydown", "MetaRight");
  assert.deepEqual(chordOf(pressed("Enter", { cmd: true, alt: true, sides: both }), record), [
    { keys: "right_alt", intercepted: true },
    { keys: "right_cmd", intercepted: false },
  ]);
  // 여럿을 함께 누르는 단축키는 마지막 키에서 듣는다. 앞의 키는 웹뷰로 온다.
  const parts = new ModifierSides();
  parts.note("keydown", "ControlLeft");
  const chord = pressed("KeyK", { ctrl: true, alt: true, sides: parts });
  assert.deepEqual(chordOf(chord, ["ctrl+alt"]), [{ keys: "ctrl+alt", intercepted: true }]);
  parts.note("keydown", "AltLeft");
  assert.deepEqual(chordOf(chord, ["ctrl+alt"]), [{ keys: "ctrl+alt", intercepted: false }]);
});

test("보이는 표기: macOS 는 기호, 그 밖은 이름", () => {
  assert.equal(shortcutLabel("cmd+k", true), "⌘K");
  assert.equal(shortcutLabel("ctrl+alt+e", true), "⌃⌥E");
  assert.equal(shortcutLabel("ctrl+comma", false), "Ctrl+,");
  assert.equal(shortcutLabel("f5", true), "F5");
  assert.equal(shortcutLabel("right_cmd+k", true), "오른쪽 ⌘ Command + K");
  assert.equal(shortcutLabel(null, true), null);
});
