import type { EditPurpose, HeldRecordKey, PreviewKeys } from "../bindings";
import { keyLabel } from "../format.ts";

// 패널 안에서만 듣는 단축키(`hotkeys.panel_*`, hotkeys-profiles.md)를 웹뷰의 키 이벤트와 맞춘다. 표기는 Rust 가 고른
// 정규형(crates/config `canonical_keys`)이라 이름이 하나씩이다.

const MODIFIERS = ["cmd", "ctrl", "alt", "shift"] as const;
type Modifier = (typeof MODIFIERS)[number];

/** 물리 키(`KeyboardEvent.code`) → 정규 이름. 글자·숫자·F 키·숫자판의 숫자는 [`keyName`] 이 만든다. */
const NAMES: Record<string, string> = {
  Space: "space",
  Enter: "enter",
  Tab: "tab",
  Escape: "escape",
  Backspace: "delete",
  Delete: "forwarddelete",
  Insert: "insert",
  Pause: "pause",
  Home: "home",
  End: "end",
  PageUp: "pageup",
  PageDown: "pagedown",
  ArrowLeft: "left",
  ArrowRight: "right",
  ArrowUp: "up",
  ArrowDown: "down",
  Minus: "minus",
  Equal: "equal",
  BracketLeft: "leftbracket",
  BracketRight: "rightbracket",
  Backslash: "backslash",
  Semicolon: "semicolon",
  Quote: "quote",
  Comma: "comma",
  Period: "period",
  Slash: "slash",
  Backquote: "grave",
  IntlBackslash: "section",
  IntlYen: "yen",
  IntlRo: "jisunderscore",
  Lang1: "kana",
  Lang2: "eisu",
  NumpadDecimal: "keypaddecimal",
  NumpadMultiply: "keypadmultiply",
  NumpadAdd: "keypadplus",
  NumpadDivide: "keypaddivide",
  NumpadEnter: "keypadenter",
  NumpadSubtract: "keypadminus",
  NumpadEqual: "keypadequals",
  NumpadComma: "keypadcomma",
  CapsLock: "capslock",
  ScrollLock: "scrolllock",
  NumLock: "numlock",
  PrintScreen: "printscreen",
  ContextMenu: "contextmenu",
  MediaPlayPause: "playpause",
  MediaStop: "stop",
  MediaTrackPrevious: "prevtrack",
  MediaTrackNext: "nexttrack",
};

export function keyName(code: string): string | null {
  const plain = /^(?:Key([A-Z])|Digit(\d)|(F\d{1,2}))$/.exec(code);
  if (plain) return (plain[1] ?? plain[2] ?? plain[3]).toLowerCase();
  const pad = /^Numpad(\d)$/.exec(code);
  return pad ? `keypad${pad[1]}` : (NAMES[code] ?? null);
}

const SIDED = /^(Meta|Control|Alt|Shift)(Left|Right)$/;
const GROUPS: Record<string, Modifier> = { Meta: "cmd", Control: "ctrl", Alt: "alt", Shift: "shift" };

/**
 * 눌려 있는 수정 키의 좌우. 키 이벤트의 `metaKey` 는 좌우를 가르지 않으므로 수정 키 이벤트를 따로 센다. 패널이 키를 받기
 * 전부터 눌려 있던 것은 모른다.
 */
export class ModifierSides {
  private readonly held = new Set<string>();

  /** `keydown`·`keyup` 마다 부른다. */
  note(type: string, code: string) {
    const match = SIDED.exec(code);
    if (!match) return;
    const name = `${match[2].toLowerCase()}_${GROUPS[match[1]]}`;
    if (type === "keydown") this.held.add(name);
    else this.held.delete(name);
  }

  clear() {
    this.held.clear();
  }

  /** 그쪽 키의 누름이 웹뷰에 왔고 아직 떼지 않았다. `side` 가 없으면 어느 쪽이든. */
  saw(side: string | null, group: Modifier): boolean {
    return (side ? [side] : ["left", "right"]).some((s) => this.held.has(`${s}_${group}`));
  }

  /** 그쪽 키가 눌려 있다. 좌우를 모르면 맞는 것으로 본다. */
  allows(side: string, group: Modifier): boolean {
    return !this.saw(null, group) || this.saw(side, group);
  }
}

/** 누른 키에서 보는 것. */
export type Pressed = Record<Modifier, boolean> & { code: string; sides: ModifierSides };

function matches(keys: string, pressed: Pressed): boolean {
  const parts = keys.split("+");
  const key = parts.pop();
  if (key !== keyName(pressed.code)) return false;
  const wanted = new Map(
    parts.map((part) => {
      const [side, group] = part.includes("_") ? part.split("_") : [null, part];
      return [group, side] as const;
    }),
  );
  return MODIFIERS.every((group) => {
    if (wanted.has(group) !== pressed[group]) return false;
    const side = wanted.get(group);
    return !side || pressed.sides.allows(side, group);
  });
}

/** 누른 키가 패널 단축키면 그 목적. */
export function panelShortcut(pressed: Pressed, keys: PreviewKeys): EditPurpose | null {
  for (const name of ["edit_all", "edit_selection", "respeak"] as const) {
    const shortcut = keys[name];
    if (shortcut && matches(shortcut, pressed)) return name;
  }
  return null;
}

/**
 * 수정 키만 쓴 녹음 단축키(`record`)를 누른 채 온 다른 키면 그 단축키들. 비었으면 조합이 아니다. 정말 그 누름에 이어 온 것인지는
 * Rust 가 안다(`preview_chord`).
 *
 * 녹음 단축키의 누름은 앱이 가로채 웹뷰에 오지 않는다. 그래서 웹뷰가 본 누름은 단축키로 듣지 않은 것이다. `fn` 은 실려 오지 않아
 * 늘 물어야 하고, 가로챘는지도 알 수 없다.
 */
export function chordOf(pressed: Pressed, record: readonly string[]): HeldRecordKey[] {
  if (SIDED.test(pressed.code)) return [];
  return record.flatMap((keys) => {
    const parts = keys.split("+").filter((part) => part !== "fn");
    const modifiers = parts.map((part): [string | null, Modifier] => {
      const [side, group] = part.includes("_") ? part.split("_") : [null, part];
      return [side, group as Modifier];
    });
    if (!modifiers.every(([side, group]) => pressed[group] && (!side || pressed.sides.allows(side, group)))) return [];
    const fn = keys.split("+").includes("fn");
    return [{ keys, intercepted: !fn && !modifiers.every(([side, group]) => pressed.sides.saw(side, group)) }];
  });
}

const MAC_SYMBOLS: Record<string, string> = { cmd: "⌘", ctrl: "⌃", alt: "⌥", shift: "⇧" };
const OTHER_NAMES: Record<string, string> = { cmd: "Win", ctrl: "Ctrl", alt: "Alt", shift: "Shift" };
const KEY_SYMBOLS: Record<string, string> = {
  left: "←",
  right: "→",
  up: "↑",
  down: "↓",
  minus: "-",
  equal: "=",
  leftbracket: "[",
  rightbracket: "]",
  backslash: "\\",
  semicolon: ";",
  quote: "'",
  comma: ",",
  period: ".",
  slash: "/",
  grave: "`",
};

/** 단추와 키캡에 보일 짧은 표기(「⌘K」「Ctrl+K」). 좌우를 가른 키는 기호로 보일 수 없어 이름으로 쓴다. */
export function shortcutLabel(keys: string | null, mac: boolean): string | null {
  if (!keys) return null;
  if (keys.includes("_")) return keyLabel(keys, mac);
  const parts = keys.split("+");
  const key = parts.pop() ?? "";
  const name = KEY_SYMBOLS[key] ?? (key.length === 1 || /^f\d+$/.test(key) ? key.toUpperCase() : key);
  return mac ? parts.map((p) => MAC_SYMBOLS[p] ?? p).join("") + name : [...parts.map((p) => OTHER_NAMES[p] ?? p), name].join("+");
}
