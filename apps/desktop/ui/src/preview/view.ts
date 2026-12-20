import type {
  EditPurpose,
  Notice,
  PreviewBusy,
  PreviewCommand,
  PreviewHeader,
  PreviewKeys,
  PreviewNote,
  PreviewProfile,
  TraceSummary,
  VoiceFailure,
  VoiceStage,
} from "../bindings";
import { noticeText, noticeTone, type Tone } from "../format.ts";
import { t } from "../i18n/index.ts";
import { profileName } from "../i18n/profileName.ts";
import { type ModifierSides, panelShortcut, shortcutLabel } from "./panelKeys.ts";

// 미리보기 패널(floating-ui.md 「미리보기 패널」)의 키 → 조작, 표시 문구. 순수 함수라 `view.test.ts` 가 시험한다.

/** 키 이벤트에서 판단에 쓰는 것. `code` 는 물리 키라 입력기가 `key` 를 바꿔도 그대로다. */
export type KeyInput = {
  key: string;
  code: string;
  /** macOS 의 `⌘`, 그 밖의 `Ctrl`. */
  mod: boolean;
  meta: boolean;
  ctrl: boolean;
  shift: boolean;
  alt: boolean;
  sides: ModifierSides;
  /** 누르고 있어 되풀이된 것. 패널의 조작은 한 번 누르면 한 번만 한다. 에디터의 편집 키는 되풀이된다. */
  repeat: boolean;
  /** 입력기 조합 중(`isComposing` 또는 keyCode 229). 이때의 `Enter`·`Esc`·화살표는 조합을 끝내는 키라 조작으로 쓰지 않는다. */
  composing: boolean;
};

/** 패널이 지금 키를 받는 곳: 에디터, 또는 어디에 넣을지 묻는 단추. */
export type PanelMode = "edit" | "ask_target";

export type PanelState = {
  mode: PanelMode;
  /** 다시 정리·음성 수정이 돈다. 멈추는 것 말고는 받지 않는다. */
  busy: boolean;
  /** 선택 텍스트 명령 방식(D-20)의 패널. 다시 정리가 없다. */
  command: boolean;
  /** 「모든 키」 겹침이 떠 있다. */
  help: boolean;
  /** 글 위에 선택 단추나 다시 실행할 목적을 고르는 것이 떠 있다. */
  popup: boolean;
  /** 음성 수정을 녹음하는 중이면 그 목적. */
  recording: EditPurpose | null;
  keys: PreviewKeys;
};

export type EscapeAction =
  | { kind: "stop" }
  | { kind: "close_help" }
  | { kind: "back" }
  | { kind: "close_popup" }
  | { kind: "cancel" };
export type PanelAction =
  | EscapeAction
  | { kind: "insert"; enter: boolean }
  | { kind: "reclean"; number: number }
  /** 말로 고치기를 녹음한다. `voice_stop` 은 그 녹음을 끝낸다. */
  | { kind: "voice"; purpose: EditPurpose }
  | { kind: "voice_stop" }
  | { kind: "ask_move"; by: -1 | 1 }
  | { kind: "ask_confirm" }
  /** 지금은 하지 않지만 웹뷰도 쓰지 않게 막는다. */
  | { kind: "ignore" };

/** 수정 키만 쓴 녹음 단축키를 누른 채 녹음하고 있다. 다른 키가 이어 오면 없던 일이 된다. */
export function keyHeld(busy: PreviewBusy | null): boolean {
  return busy?.kind === "voice" && busy.stage.kind === "recording" && busy.stage.held;
}

/**
 * 녹음 단축키를 누른 채 온 키의 조작 `wanted` 를, 그 누름을 되돌린 뒤의 작업 `busy` 에서 할 것으로. 같은 목적의 키는 도는 녹음을
 * 끝내고, 다른 작업이 돌면 하지 않는다. `wasBusy` 는 누를 때 다른 작업이 돌고 있었다는 뜻이다. 그사이 끝났어도 하지 않는다 —
 * 사용자는 그 결과를 아직 보지 못했다.
 */
export function afterChord(wanted: PanelAction, busy: PreviewBusy | null, wasBusy = false): PanelAction | null {
  if (!busy) return wasBusy ? null : wanted;
  const same = wanted.kind === "voice" && busy.kind === "voice" && busy.stage.kind === "recording" && busy.purpose === wanted.purpose;
  return same ? { kind: "voice_stop" } : null;
}

/** 글을 쓰는 명령이라 누르는 순간부터 글을 더 받지 않는다. */
export function locksText(action: PanelAction | null): boolean {
  return action?.kind === "insert" || action?.kind === "reclean" || action?.kind === "voice";
}

/** 어디에 넣을지 묻는 안내의 단추 순서. 안내가 뜨면 첫 단추(원래 앱)를 고른다. */
export const ASK_CHOICES = ["original", "current"] as const;
export type AskChoice = (typeof ASK_CHOICES)[number];

/** 안내 단추 사이를 옮긴다. 단추가 둘이라 끝에서 넘기면 반대쪽으로 돈다(`Tab` 이 단추 밖으로 나가지 않게). */
export function askChoiceAfter(choice: AskChoice, by: -1 | 1): AskChoice {
  const n = ASK_CHOICES.length;
  const i = ASK_CHOICES.indexOf(choice);
  return ASK_CHOICES[(i + by + n) % n];
}

/** `Esc` 는 한 번에 하나만 닫는다: 도는 작업, 겹쳐 뜬 것, 묻는 안내, 패널 차례다. */
export function escapeAction(panel: PanelState): EscapeAction {
  if (panel.busy) return { kind: "stop" };
  if (panel.help) return { kind: "close_help" };
  if (panel.mode === "ask_target") return { kind: "back" };
  if (panel.popup) return { kind: "close_popup" };
  return { kind: "cancel" };
}

/**
 * 키 하나를 조작으로. `null` 이면 패널이 가로채지 않고 에디터가 받는다. 수정 키 없는 글자는 어떤 상태에서도 조작이 아니다.
 *
 * `⌘` 조합은 조합 중에도 받는다. 한글은 마지막 글자가 늘 조합 중이라 막으면 `⌘Enter` 를 두 번 눌러야 한다. 보내기 전에
 * 에디터를 잠그며 조합을 끝내므로 그 글자가 빠지지 않는다(`session.ts`).
 */
export function panelKey(input: KeyInput, panel: PanelState): PanelAction | null {
  const once = (action: PanelAction): PanelAction => (input.repeat ? { kind: "ignore" } : action);
  if (input.key === "Escape") return input.composing ? null : once(escapeAction(panel));
  // AltGr 는 Windows 에서 Ctrl+Alt 로 온다. 기호를 넣는 키다.
  const mod = input.mod && !input.alt;
  // 조합 중의 `key` 는 `Process` 일 수 있다.
  const enter = input.key === "Enter" || input.code === "Enter" || input.code === "NumpadEnter";
  if (panel.mode === "ask_target") {
    // 단추의 기본 동작에 기대지 않는다 — 포커스가 단추 밖으로 나가면 `Enter` 가 아무 데도 닿지 않는다. 고른 단추는 상태로 든다.
    // 안내를 띄운 `⌘Enter` 를 아직 누르고 있다. `⌘` 만 먼저 떼도 단추를 고르지 않는다.
    if (enter && input.repeat) return { kind: "ignore" };
    if (mod || input.composing) return null;
    if (input.key === "Enter" || input.key === " ") return once({ kind: "ask_confirm" });
    if (input.key === "Tab") return { kind: "ask_move", by: input.shift ? -1 : 1 };
    if (input.key === "ArrowLeft" || input.key === "ArrowUp") return { kind: "ask_move", by: -1 };
    if (input.key === "ArrowRight" || input.key === "ArrowDown") return { kind: "ask_move", by: 1 };
    return null;
  }
  const { code, meta: cmd, ctrl, alt, shift, sides } = input;
  const purpose = panelShortcut({ code, cmd, ctrl, alt, shift, sides }, panel.keys);
  if (purpose) {
    if (panel.recording === purpose) return once({ kind: "voice_stop" });
    return panel.busy ? { kind: "ignore" } : once({ kind: "voice", purpose });
  }
  if (!mod) return null;
  if (enter) return panel.busy ? { kind: "ignore" } : once({ kind: "insert", enter: input.shift });
  const digit = /^(?:Digit|Numpad)([1-9])$/.exec(input.code);
  if (digit && !input.shift && !panel.command) {
    return panel.busy ? { kind: "ignore" } : once({ kind: "reclean", number: Number(digit[1]) });
  }
  return null;
}

/**
 * 입력기 조합을 따라간다(D-61, 결함 1). 조합 중 `Esc` 가 오는 순서를 WebKit 이 문서로 밝히지 않는다 — Enter 는
 * 「`compositionend` → `isComposing=false` keydown」 순으로 온다는 것이 알려져 있고(WebKit 165004), 50ms 창으로 그
 * 순서만 막은 고침은 실제 앱에서 실패했다(판단 기록 「결함 1 다시 재현」). 그래서 두 순서를 다 본다.
 *
 * - 조합 끝이 먼저: 끝난 뒤 아직 어느 keydown 도 가져가지 않은 조합 끝은 [`COMPOSITION_END_GRACE_MS`] 안의 첫 keydown
 *   하나가 가져가 조합 키가 된다(그 키가 조합을 끝낸 키다). 두 이벤트 사이가 IPC 로 벌어져도 견디게 창을 넉넉히 두고,
 *   한 번만 쓰게 해 조합을 끝낸 뒤 사람이 누르는 다음 키는 막지 않는다.
 * - `Esc` 가 먼저: 에디터의 `Esc` 는 [`ESCAPE_SETTLE_MS`] 미뤘다가 [`escapeSettled`] 로 그사이 조합 이벤트
 *   (`compositionstart`·`compositionupdate`·`compositionend`, 조합 `beforeinput`)가 없었을 때만 조작으로 쓴다.
 *
 * - 조합 이벤트가 없는 웹뷰(앱 확인 결함 2): 실제 패널은 compositionstart/update/end 와 `insertCompositionText` 를 한 번도
 *   보내지 않았다. 조합은 `insertText`(첫 자모) → `insertReplacementText`(바뀐 글자)와 keyCode 229 keydown 으로만 보이고,
 *   조합을 끝낸 키는 확정용 `insertReplacementText` 1~2ms 뒤 `isComposing=false` 로 온다. 그래서 편집 칸에서 229 keydown 을
 *   보면 「입력기가 글자를 쥐고 있음」으로 두고, 그 상태에서 글자 입력 [`IME_COMMIT_WINDOW_MS`] 안에 온 첫 조합 밖
 *   keydown 을 조합을 끝낸 키로 본다. 수정 키 keydown 은 상태를 건드리지 않고, 그 밖의 keydown·blur·편집 칸 바뀜은 푼다.
 *
 * 조합 중에 에디터가 사라지거나 포커스를 잃으면(묻는 안내, 잠그며 조합을 끝냄, 패널이 닫힘) `compositionend` 가 오지
 * 않을 수 있다. 그래서 조합 상태는 에디터 하나([`editTarget`])에만 묶고, 그것이 바뀌거나 포커스를 잃거나 패널을 다시
 * 열면([`reset`]) 버린다 — 안 그러면 갇힌 조합이 뒤의 `Esc` 를 계속 삼킨다.
 */
export const COMPOSITION_END_GRACE_MS = 300;

/** 에디터의 `Esc` 를 이만큼 미뤄 그 뒤에 오는 조합 이벤트를 기다린다. 사람이 느끼지 못할 만큼 짧다. */
export const ESCAPE_SETTLE_MS = 100;

/**
 * 입력기가 글자를 쥐고 있을 때(229 keydown 뒤) 글자 입력에서 이 안에 온 keydown 은 그 입력을 확정한 키다. 실제 앱에서
 * 1~2ms 였다. 사람이 글자를 넣고 이 안에 다음 키를 누르기는 어렵고, 그렇게 돼도 `Esc` 한 번이 조합 키로 먹힐 뿐이다.
 */
export const IME_COMMIT_WINDOW_MS = 100;

/** 입력기가 글자를 넣거나 바꾸는 `beforeinput` 의 `inputType`(조합 이벤트가 없는 웹뷰, 결함 2). */
function isImeTextInput(inputType: string): boolean {
  return inputType === "insertText" || inputType === "insertReplacementText";
}

/** 조합 상태를 건드리지 않는 수정 키(Shift·Control·Alt·CapsLock·Meta). 쌍자음의 Shift 가 조합을 풀지 않게. */
const MODIFIER_KEY_CODES = new Set([16, 17, 18, 20, 91, 92, 93]);

/** 조합으로 보는 `beforeinput`·`input` 의 `inputType`. */
export function isCompositionInput(inputType: string): boolean {
  return inputType === "insertCompositionText" || inputType === "deleteCompositionText" || inputType === "insertFromComposition";
}

export class CompositionTracker {
  private active = false;
  private endedAt = Number.NEGATIVE_INFINITY;
  /** 조합 끝을 아직 어느 keydown 도 가져가지 않았다. */
  private endUnclaimed = false;
  private activityAt = Number.NEGATIVE_INFINITY;
  private target: string | null = null;
  /** 편집 칸에서 229 keydown 을 봤고 아직 조합 밖 keydown 이 오지 않았다(결함 2). */
  private imeHolding = false;
  private imeInputAt = Number.NEGATIVE_INFINITY;

  start(now = Number.NEGATIVE_INFINITY) {
    this.active = true;
    this.touch(now);
  }

  end(now: number) {
    this.active = false;
    this.endedAt = now;
    this.endUnclaimed = true;
    this.touch(now);
  }

  /** 조합이 아직 도는 것을 알리는 이벤트(`compositionupdate`, 조합 `beforeinput`). */
  activity(now: number) {
    this.touch(now);
  }

  /** `beforeinput`. 조합 입력은 조합이 도는 것을, 글자 입력은 입력기가 글자를 넣은 시각을 적는다. */
  input(inputType: string, now: number) {
    if (isCompositionInput(inputType)) this.activity(now);
    if (isImeTextInput(inputType)) this.imeInputAt = now;
  }

  /** 에디터가 포커스를 잃었다. 입력기가 쥔 글자는 그때 확정되거나 버려진다. */
  blur() {
    this.imeHolding = false;
    this.active = false;
  }

  /** 지금 열린 편집 칸([`editTarget`]). 바뀌면 그 전 편집 칸의 조합은 버린다. */
  editing(target: string | null) {
    if (target === this.target) return;
    this.target = target;
    this.forget();
  }

  /** 패널을 새로 열었다. 앞 패널에서 끝나지 않은 조합을 버린다. */
  reset() {
    this.target = null;
    this.forget();
  }

  /**
   * 이 키를 조합 키로 볼지. 조합 이벤트로 아는 것은 편집 칸이 열려 있을 때만 본다. keydown 은 `claim` 으로 조합 끝을
   * 가져간다. keyup 은 가져가지 않는다(`claim = false`).
   */
  composing(event: { isComposing: boolean; keyCode: number }, now: number, claim = true): boolean {
    const unclaimed = this.endUnclaimed && now - this.endedAt < COMPOSITION_END_GRACE_MS;
    if (claim) this.endUnclaimed = false;
    if (event.isComposing || event.keyCode === 229) {
      if (claim && this.target !== null) this.imeHolding = true;
      return true;
    }
    if (this.target === null) return false;
    // 조합 이벤트가 없는 웹뷰: 입력기가 쥔 글자를 방금 확정한 keydown 이면 조합 키다(결함 2).
    const committed = this.imeHolding && now - this.imeInputAt < IME_COMMIT_WINDOW_MS;
    if (claim && !MODIFIER_KEY_CODES.has(event.keyCode)) this.imeHolding = false;
    return this.active || unclaimed || committed;
  }

  /**
   * `pressedAt` 에 누른 `Esc` 로 편집 칸 `target` 을 닫아도 되는가. 그 뒤 조합 이벤트가 왔거나, 조합이 도는 중이거나,
   * 편집 칸이 바뀌었으면 아니다.
   */
  escapeSettled(pressedAt: number, target: string | null): boolean {
    return target !== null && target === this.target && !this.active && this.activityAt < pressedAt;
  }

  private touch(now: number) {
    if (now > this.activityAt) this.activityAt = now;
  }

  private forget() {
    this.active = false;
    this.endedAt = Number.NEGATIVE_INFINITY;
    this.endUnclaimed = false;
    this.activityAt = Number.NEGATIVE_INFINITY;
    this.imeHolding = false;
    this.imeInputAt = Number.NEGATIVE_INFINITY;
  }
}

/** 진단 로그 한 줄(판단 기록 「결함 1 다시 재현」). 글자를 남기지 않는다 — 글자 키의 `key`·`code`·`key_code` 는 가린다(규칙 3). */
export type KeyTrace = {
  event: string;
  key: string;
  code: string;
  is_composing: boolean;
  key_code: number;
  input_type: string | null;
  t_ms: number;
  mode: string;
  decision: string | null;
};

const MASK = "<char>";
/** 이름 있는 키(`Escape`·`Process`·`Enter`·`ArrowUp`·`Unidentified` 등). 글자 키의 `key` 는 글자 자체다. */
const NAMED_KEY = /^[A-Z][A-Za-z0-9]+$/;
/** 글자를 드러내지 않는 물리 키. 나머지(글자·숫자·기호·`Space`)는 가린다. */
const CONTROL_CODE =
  /^(Escape|Enter|NumpadEnter|Tab|Backspace|Delete|Arrow(Up|Down|Left|Right)|(Shift|Meta|Control|Alt)(Left|Right)|CapsLock|Lang\d)$/;

/**
 * 이름 있는 키의 keyCode. 글자 키의 keyCode 는 글자를 되살리므로(영문 g 는 71) 이 밖의 것은 0 으로 가린다.
 * `CONTROL_CODE` 의 물리 키(Backspace 8, Tab 9, Enter 13, Shift·Control·Alt 16~18, CapsLock 20, 한/영·한자 21·25,
 * Escape 27, 화살표 37~40, Delete 46, Meta 91~93)와 조합 중 229 다. Rust 의 `control_key_code` 와 같은 목록이다.
 */
const CONTROL_KEY_CODES = new Set([8, 9, 13, 16, 17, 18, 20, 21, 25, 27, 37, 38, 39, 40, 46, 91, 92, 93, 229]);

/** 이벤트에서 진단 한 줄을 만든다. `key`·`code` 는 위 두 목록에 든 것만 남기고 가린다. */
export function keyTrace(
  event: { type: string; key?: string; code?: string; isComposing?: boolean; keyCode?: number; inputType?: string },
  now: number,
  mode: string,
  decision: string | null = null,
): KeyTrace {
  const key = event.key ?? "";
  const code = event.code ?? "";
  return {
    event: event.type,
    key: key === "" || NAMED_KEY.test(key) ? key : MASK,
    code: code === "" || CONTROL_CODE.test(code) ? code : MASK,
    is_composing: event.isComposing ?? false,
    key_code: CONTROL_KEY_CODES.has(event.keyCode ?? 0) ? (event.keyCode ?? 0) : 0,
    input_type: event.inputType ?? null,
    t_ms: Math.round(now * 10) / 10,
    mode,
    decision,
  };
}

/** 지금 키를 받는 에디터의 이름. 묻는 안내가 떠 있으면 `null`. 발화마다 다른 에디터다. */
export function editTarget(mode: PanelMode, utteranceId: string): string | null {
  return mode === "edit" ? utteranceId : null;
}

/** 키캡 하나: 키(「⌘↵」「Esc」)와 하는 일. */
export type KeyCap = { keys: string; label: string };

/** 키캡을 고르는 데 쓰는 것. `replaceable` 이 아니면 명령 방식의 선택을 바꿀 수 없는 곳이다(D-66). */
export type CapContext = {
  mac: boolean;
  mode: PanelMode;
  busy: boolean;
  command: { replaceable: boolean } | null;
  keys: PreviewKeys;
};

/** 아래 키캡 줄(D-68). 나머지 키는 [`allKeys`] 겹침에만 있다. 작업 중에는 멈추기만 보인다. */
export function keyCaps(context: CapContext): KeyCap[] {
  const k = t().preview.keys;
  if (context.busy) return [cap("Esc", k.stop)];
  if (context.mode === "ask_target") return [cap("←→", k.choose), cap("↵", k.insertChoice), cap("Esc", k.back)];
  return [...insertCaps(context), cap(`${modKey(context.mac)}Z`, k.undo), cap("Esc", k.cancel)];
}

/** 「모든 키」 겹침: 지금 상태에 맞는 모든 키. */
export function allKeys(context: CapContext): KeyCap[] {
  const k = t().preview.keys;
  if (context.busy) return keyCaps(context);
  if (context.mode === "ask_target") {
    return [cap("←→ · Tab", k.choose), cap("↵ · Space", k.insertChoice), cap("Esc", k.back)];
  }
  const mod = modKey(context.mac);
  const redo = context.mac ? "⌘⇧Z" : "Ctrl+Shift+Z";
  const { purposes } = t().preview;
  const voice = (["edit_all", "edit_selection", "respeak"] as const).flatMap((purpose) => {
    const keys = shortcutLabel(context.keys[purpose], context.mac);
    return keys ? [cap(keys, purposes[purpose])] : [];
  });
  return [
    ...insertCaps(context),
    cap("↵", k.newline),
    cap(`${mod}Z`, k.undo),
    cap(redo, k.redo),
    ...(context.command ? [] : [cap(`${mod}1~9`, k.reclean)]),
    ...voice,
    cap(k.recordKey, k.append),
    cap(k.recordKeySelected, k.respeak),
    cap("Esc", k.cancel),
  ];
}

/** 키캡과 칩에 쓰는 `⌘`·`Ctrl` 의 표기. 뒤에 글자를 바로 잇는다. */
export function modKey(mac: boolean): string {
  return mac ? "⌘" : "Ctrl+";
}

function cap(keys: string, label: string): KeyCap {
  return { keys, label };
}

function insertCaps({ mac, command }: CapContext): KeyCap[] {
  const k = t().preview.keys;
  const insert = `${modKey(mac)}↵`;
  const send = mac ? "⌘⇧↵" : "Ctrl+Shift+↵";
  if (command && !command.replaceable) return [cap(insert, k.keepOnClipboard)];
  if (command) return [cap(insert, k.replaceSelection), cap(send, k.replaceAndEnter)];
  return [cap(insert, k.insert), cap(send, k.insertAndSend)];
}

/** 번들 ID 를 사람이 읽을 이름으로. 설치된 앱 목록에 있으면 그 이름, 없으면 번들 ID 그대로. */
export function appName(bundleId: string | null, names: ReadonlyMap<string, string>): string | null {
  if (!bundleId) return null;
  return names.get(bundleId) ?? bundleId;
}

/** 명령 방식 패널(D-20)의 두 칸 제목: 원래 선택 · 새 텍스트. */
export function commandColumns(): { original: string; rewritten: string } {
  return t().preview.columns;
}

/** 명령 방식 패널에서 선택을 바꿀 수 없을 때(편집할 수 없는 곳, D-66) 미리 보일 한 줄. 바꿀 수 있으면 `null`. */
export function commandNote(command: { replaceable: boolean } | null): string | null {
  return command && !command.replaceable ? t().preview.commandNotEditable : null;
}

/**
 * 위쪽 줄(D-68): 「→ <붙여넣을 앱> 에 넣어요」. `target` 은 굵게 그리는 앱 이름이다. LLM 제공자는 정보 요약([`summaryLines`])에
 * 둔다. 정리 체인이 모두 실패해 원문을 보이면 `warning` 으로 알린다.
 *
 * 명령 방식은 「→ <앱> 의 선택을 바꿔요」, 편집할 수 없는 곳이면 「→ 클립보드에 남겨요」(D-66).
 */
export function headLine(
  header: PreviewHeader,
  names: ReadonlyMap<string, string>,
  command: PreviewCommand | null,
): { before: string; target: string | null; rest: string; warning: string | null } {
  const text = t().preview.head;
  const target = appName(header.app_id, names) ?? text.originalApp;
  if (command) {
    return command.replaceable
      ? { before: text.replaceBefore, target, rest: text.replaceSelection, warning: null }
      : { before: "", target: null, rest: text.keepOnClipboard, warning: null };
  }
  return {
    before: text.insertBefore,
    target,
    rest: text.insert,
    warning: cleanupFailed(header.llm_note) ? text.cleanupFailed : null,
  };
}

/**
 * 정리 체인이 돌다 실패해 원문으로 끝났는가. 체인이 비어(`fallback_no_provider`) 원문인 것은 실패가 아니다 — core 의
 * `fell_back` 과 evaluation.md 「폴백으로 세지 않는다」와 같은 판정이다.
 */
function cleanupFailed(note: string | null): boolean {
  return note != null && note.startsWith("fallback_") && note !== "fallback_no_provider";
}

function llmNote(note: string | null): string {
  const text = t().preview.summary;
  if (!note) return text.noCleanup;
  if (note === "fallback_no_provider") return text.noChain;
  if (cleanupFailed(note)) return text.cleanupFailed;
  if (note === "short_utterance") return text.tooShort;
  if (note === "disabled") return text.cleanupOff;
  return note;
}

/** 정보 요약 줄들(LLM 제공자, STT 모델, 사전 치환, 프롬프트 버전, D-17·D-68). */
export function summaryLines(summary: TraceSummary, header: PreviewHeader): string[] {
  const text = t().preview.summary;
  const stt = [summary.stt_provider, summary.stt_model].filter(Boolean).join(" · ");
  const replaced =
    summary.replacements.length > 0 ? summary.replacements.map((r) => `${r.from} → ${r.to}`).join(", ") : text.none;
  const prompt = summary.prompt_version
    ? text.prompt(summary.prompt_version.slice(0, 12), summary.base_prompt_version ?? "?")
    : text.noLlm;
  return [
    text.cleanup(header.llm_provider ?? llmNote(header.llm_note)),
    text.stt(stt || text.unknown),
    text.replacements(replaced),
    text.promptLine(prompt),
  ];
}

/** 다른 앱으로 갔을 때 묻는 문구. 앱은 위쪽 줄과 같게 설치된 앱 이름으로 보이고, 목록에 없으면 번들 ID 그대로다. */
export function askTargetText(
  original: string | null,
  current: string | null,
  names: ReadonlyMap<string, string>,
): string {
  const from = appName(original, names) ?? t().preview.head.originalApp;
  const now = appName(current, names) ?? t().preview.ask.currentApp;
  return t().preview.ask.text(from, now);
}

/**
 * 패널 뒤에 기다리는 받아쓰기 한 줄. 패널이 뜨기 전에 녹음한 발화는 패널이 닫힐 때까지 입력하지 않으므로 알린다.
 * 없으면 `null`.
 */
export function waitingText(waiting: number): string | null {
  return waiting > 0 ? t().preview.waiting(waiting) : null;
}

/** 위쪽 줄에 보일 프로필 칩 수. 넘치면 「+N」이다(D-68). 패널 폭(560)에서 머리 문구와 정보 단추를 밀지 않는 수다. */
export const VISIBLE_CHIPS = 3;

/**
 * 위쪽 줄의 번호 키 프로필 칩(「⌘1 기본」 「⌘2 Slack」 「+2」, D-61·D-68). 앞 `max` 개를 보이되 지금 프로필이 그 밖이면
 * 마지막 칸을 지금 프로필로 바꾼다 — 지금 결과를 낸 프로필이 늘 보이게. 숨은 칩의 번호 키도 그대로 동작한다.
 */
export function chipRow(
  profiles: PreviewProfile[],
  max = VISIBLE_CHIPS,
): { chips: { number: number; name: string; current: boolean }[]; more: number } {
  // 이름은 기본 이름 그대로면 화면 언어의 이름이다(D-70 「기본 프로필 이름」).
  let shown = profiles.slice(0, max);
  const current = profiles.find((p) => p.current);
  if (current && !shown.includes(current) && shown.length > 0) shown = [...shown.slice(0, -1), current];
  return {
    chips: shown.map((p) => ({ number: p.number, name: profileName(p), current: p.current })),
    more: profiles.length - shown.length,
  };
}

/** 다시 정리 중 표시. 음성 수정은 [`voiceText`] 가 따로 보인다. */
export function recleanText(busy: PreviewBusy | null): string | null {
  if (busy?.kind !== "recleaning") return null;
  const text = t().preview.busy;
  const name = profileName({ id: busy.profile_id, name: busy.profile, name_is_default: busy.name_is_default });
  return busy.loading_model ? text.loadingModel(name) : text.recleaning(name);
}

/** 음성 수정이 무엇을 하는 중인지. 녹음 중이면 목적만, 그 뒤에는 단계도 보인다. */
export function voiceText(purpose: EditPurpose, stage: VoiceStage): string {
  const name = t().preview.purposes[purpose];
  const stages = t().pill.stage;
  switch (stage.kind) {
    case "recording":
      return name;
    case "transcribing":
      return `${name} · ${stages.transcribing}`;
    case "cleaning":
      return `${name} · ${stage.loading_model ? stages.loadingModel : stages.cleaning}`;
  }
}

/** 화면만 아는 알림: 정리가 실패한 말을 넣었다, 글이 바뀌어 결과를 넣지 않았다. */
export type LocalNote = "voice_raw" | "stale";
export type NoteView = { text: string; tone: Tone };

/** 한 번 보일 알림. */
export function noteView(note: PreviewNote | null): NoteView | null {
  if (!note) return null;
  const text = t().preview.notes;
  switch (note.kind) {
    case "notice":
      return { text: noticeText(note.notice), tone: noticeTone(note.notice) };
    case "discarded_edits":
      return { text: text.discarded_edits(note.count), tone: "info" };
    case "nothing_heard":
      return { text: text.nothing_heard, tone: "info" };
    case "needs_selection":
    case "nothing_to_edit":
    case "llm_off":
      return { text: text[note.kind], tone: "warn" };
    case "reclean_failed":
      return { text: text.reclean_failed, tone: "error" };
    case "voice_failed":
      return note.heard ? null : { text: failureText(note.reason), tone: "error" };
  }
}

export type VoiceFailed = Extract<PreviewNote, { kind: "voice_failed" }>;

/** 알아들은 말로 다시 실행할 수 있는 실패. 말이 없으면 알림 한 줄([`noteView`])이다. */
export function retryable(note: PreviewNote | null): VoiceFailed | null {
  return note?.kind === "voice_failed" && note.heard ? note : null;
}

/** 글을 바꾸지 못한 까닭. */
export function failureText(reason: VoiceFailure): string {
  const text = t().preview.failed;
  return text.unchanged(text.reasons[reason]);
}

/**
 * 다시 실행할 수 있는 목적들. 같은 목적이 앞에 온다. 다시 녹음과 커서에 추가는 알아들은 말을 글에 넣으므로 그렇게 부른다 —
 * 「다시 녹음」이라 하면 새로 말하려고 눌렀다가 지시가 글에 들어간다.
 */
export function retryPurposes({ purpose, purposes }: VoiceFailed): { purpose: EditPurpose; label: string }[] {
  const text = t().preview;
  const rest = purposes.filter((p) => p !== purpose).map((p) => ({ purpose: p, label: text.failed.retryAs[p] }));
  return purposes.includes(purpose) ? [{ purpose, label: text.failed.retry }, ...rest] : rest;
}

/** 목적이 선택한 부분을 바꾸는 것인지. 그 상태와 결과는 선택한 글 옆에 보인다. */
export function onSelection(purpose: EditPurpose): boolean {
  return purpose === "edit_selection" || purpose === "respeak";
}

/** 음성 수정에 관해 지금 보일 것. `bar` 는 선택한 글 옆의 단추, `status` 는 그 밖의 하나다. `beside` 면 글 옆에 띄운다. */
export type Floats<F> = {
  status:
    | { kind: "voice"; purpose: EditPurpose; stage: VoiceStage; beside: boolean }
    | { kind: "failed"; note: F; beside: boolean }
    | { kind: "applied"; purpose: EditPurpose; beside: boolean }
    | null;
  bar: boolean;
};

/**
 * 선택 옆에는 한 번에 하나만 둔다. 작업이 돌면 그 상태뿐이고, 실패는 결과보다, 둘 다 선택 단추보다 먼저다. 새로 고른 글이
 * 있으면 앞 결과는 아래로 내려 단추에 자리를 준다.
 */
export function floats<F extends VoiceFailed>(now: {
  busy: PreviewBusy | null;
  asking: boolean;
  failed: F | null;
  applied: EditPurpose | null;
  selected: boolean;
  barClosed: boolean;
}): Floats<F> {
  const { busy, failed, applied, selected } = now;
  if (busy) {
    const voice = busy.kind === "voice" ? busy : null;
    return { status: voice && { ...voice, beside: onSelection(voice.purpose) }, bar: false };
  }
  if (now.asking) return { status: null, bar: false };
  const status: Floats<F>["status"] = failed
    ? { kind: "failed", note: failed, beside: selected && onSelection(failed.purpose) }
    : applied && { kind: "applied", purpose: applied, beside: !selected && onSelection(applied) };
  return { status, bar: selected && !now.barClosed && !status?.beside };
}

export function localNoteView(note: LocalNote | null): NoteView | null {
  return note ? { text: t().preview.notes[note], tone: "warn" } : null;
}

/** 패널이 열린 동안 끝난 다른 받아쓰기의 알림. 이 패널의 글 이야기가 아니라고 앞에 밝힌다. */
export function behindView(notice: Notice): NoteView {
  return { text: t().preview.behind(noticeText(notice)), tone: noticeTone(notice) };
}
