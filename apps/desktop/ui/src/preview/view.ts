import type {
  PreviewBusy,
  PreviewCommand,
  PreviewHeader,
  PreviewNote,
  PreviewProfile,
  PreviewSegment,
  TraceSummary,
} from "../bindings";
import { t } from "../i18n/index.ts";
import { profileName } from "../i18n/profileName.ts";

// 미리보기 패널(floating-ui.md 「미리보기 패널」)의 키 → 조작, 표시 문구. 순수 함수라 `view.test.ts` 가 시험한다.

/** 키 이벤트에서 판단에 쓰는 것. `code` 는 물리 키라 한글 입력 소스에서도 `E` 키가 `KeyE` 다. */
export type KeyInput = {
  key: string;
  code: string;
  meta: boolean;
  ctrl: boolean;
  shift: boolean;
  /** 입력기 조합 중(`isComposing` 또는 keyCode 229). 이때의 Enter·화살표는 조합을 끝내는 키라 조작으로 쓰지 않는다. */
  composing: boolean;
};

/** 패널이 지금 받는 상태. */
export type PanelMode = "browse" | "edit_segment" | "edit_all" | "ask_target";

export type PanelAction =
  | { kind: "move"; by: -1 | 1 }
  | { kind: "edit" }
  | { kind: "edit_all" }
  | { kind: "revert" }
  | { kind: "delete" }
  | { kind: "insert"; enter: boolean }
  | { kind: "cancel" }
  | { kind: "info" }
  | { kind: "commit_edit" }
  | { kind: "cancel_edit" }
  | { kind: "back" }
  | { kind: "ask_move"; by: -1 | 1 }
  | { kind: "ask_confirm" }
  | { kind: "reclean"; number: number }
  | { kind: "hold_space" }
  | { kind: "release_space" }
  | { kind: "help" }
  | { kind: "close_help" };

/**
 * 이 키의 기본 동작을 막지 않는가. 편집 칸이 열려 있을 때 받은 `Esc`(편집 취소, 겹침 닫기 — D-87)는 입력기가 조합을
 * 끝내게 둔다. 나머지는 패널이 그 키를 다 쓰므로 막는다.
 */
export function keepsDefault(action: PanelAction, mode: PanelMode): boolean {
  const editing = mode === "edit_segment" || mode === "edit_all";
  return editing && (action.kind === "cancel_edit" || action.kind === "close_help");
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

/** `Space` 를 이만큼 누르고 있어야 다시 말하기를 시작한다(D-61). 짧게 누른 `Space` 는 아무것도 하지 않는다. */
export const RESPEAK_HOLD_MS = 300;

/**
 * 키 하나를 조작으로. `null` 이면 패널이 가로채지 않는다(편집 칸이 그대로 받는다). `⌘` 와 `Ctrl` 은 같게 본다
 * (floating-ui.md 의 `⌘Enter` / `Ctrl+Enter`).
 *
 * `busy` 면 패널 안에서 다시 정리·다시 말하기가 돈다(D-61). 그동안은 줄 이동과 `Esc`(그 작업만 멈춤) 말고는 받지 않는다.
 * 편집 칸은 작업 중에 열리지 않는다.
 *
 * `command` 면 선택 텍스트 명령 방식(D-20)의 패널이다. 조각은 다시 쓴 글이라 `R`(원문으로)·`Space`(다시 말하기)·`1`~`9`
 * (다시 정리)는 가로채지 않는다(src-tauri 도 거절한다).
 *
 * `helpOpen` 이면 「? 모든 키」 겹침이 떠 있다. 그때 `Esc` 는 상태와 상관없이 겹침만 닫는다(D-87) — 겹침을 닫으려던
 * `Esc` 가 패널 전체를 취소하거나 고치던 것·작업을 버리지 않게.
 */
export function panelKey(
  input: KeyInput,
  mode: PanelMode,
  busy = false,
  commandPanel = false,
  helpOpen = false,
): PanelAction | null {
  if (input.composing) return null;
  const command = input.meta || input.ctrl;
  if (helpOpen && input.key === "Escape") return { kind: "close_help" };
  // `?` 는 모든 키 겹침을 열고 닫는다(D-68). 편집 칸이 열려 있으면 글자라 가로채지 않는다(겹침 단추로 연다). `Esc` 밖의
  // 키 판정은 겹침과 상관없다 — 겹침이 떠 있어도 아래 그대로 동작하고, 화면이 겹침을 닫는다.
  if (input.key === "?" && !command && mode !== "edit_segment" && mode !== "edit_all") return { kind: "help" };
  if (busy) {
    if (input.key === "Escape") return { kind: "cancel" };
    if (input.key === "ArrowUp") return { kind: "move", by: -1 };
    if (input.key === "ArrowDown") return { kind: "move", by: 1 };
    // 다시 말하는 중 `Space` 를 누르고 있는 동안의 되풀이 keydown 이 페이지를 굴리지 않게 삼킨다.
    if (input.key === " ") return { kind: "hold_space" };
    return null;
  }
  switch (mode) {
    case "edit_segment":
      if (input.key === "Escape") return { kind: "cancel_edit" };
      if (input.key === "Enter" && !input.shift) return { kind: "commit_edit" };
      return null;
    case "edit_all":
      // 전체 편집은 여러 줄이라 Enter 는 줄바꿈이다. ⌘Enter 로 마친다.
      if (input.key === "Escape") return { kind: "cancel_edit" };
      if (input.key === "Enter" && command) return { kind: "commit_edit" };
      return null;
    case "ask_target":
      // 단추의 기본 동작(포커스된 단추가 Enter·Space 를 받음)에 기대지 않는다 — 패널 루트가 포커스를 가져가면
      // Enter 가 아무 데도 닿지 않았다(실제 앱 확인 2회차, 2026-11-11). 고른 단추는 상태로 들고 키로 누른다.
      if (input.key === "Escape") return { kind: "back" };
      if (command) return null;
      if (input.key === "Enter" || input.key === " ") return { kind: "ask_confirm" };
      if (input.key === "Tab") return { kind: "ask_move", by: input.shift ? -1 : 1 };
      if (input.key === "ArrowLeft" || input.key === "ArrowUp") return { kind: "ask_move", by: -1 };
      if (input.key === "ArrowRight" || input.key === "ArrowDown") return { kind: "ask_move", by: 1 };
      return null;
    case "browse":
      break;
  }
  if (input.key === "Enter") return { kind: "insert", enter: command };
  if (input.key === "Escape") return { kind: "cancel" };
  if (input.key === "ArrowUp") return { kind: "move", by: -1 };
  if (input.key === "ArrowDown") return { kind: "move", by: 1 };
  if (input.key === "Delete" || input.key === "Backspace") return command ? null : { kind: "delete" };
  if (input.code === "KeyE") return command ? { kind: "edit_all" } : { kind: "edit" };
  if (command) return null;
  if (input.code === "KeyI") return { kind: "info" };
  if (commandPanel) return null;
  if (input.code === "KeyR") return { kind: "revert" };
  // 보기 모드에서만 잰다 — 편집 칸이 열려 있으면 `Space` 는 글자다(위 `edit_*` 에서 `null`).
  if (input.key === " ") return { kind: "hold_space" };
  const digit = /^Digit([1-9])$/.exec(input.code);
  if (digit && !input.shift) return { kind: "reclean", number: Number(digit[1]) };
  return null;
}

/** 키를 뗐을 때. 보기 모드의 `Space` 만 본다(다시 말하기 끝, D-61). */
export function panelKeyUp(input: KeyInput, mode: PanelMode): PanelAction | null {
  if (mode !== "browse") return null;
  return input.key === " " ? { kind: "release_space" } : null;
}

/**
 * `Space` 를 길게 누르는 것을 잰다(D-61). 누르면 `press`, 0.3초가 지나면 `onHold`(다시 말하기 시작), 그 뒤 떼면
 * `onRelease`(끝). 그 전에 떼면 아무것도 하지 않는다. 시계와 타이머를 받아 시험에서 흉내 낸다.
 */
type Timer = ReturnType<typeof setTimeout>;

export class SpaceHold {
  private timer: Timer | null = null;
  private holding = false;
  private readonly onHold: () => void;
  private readonly onRelease: () => void;
  private readonly schedule: (f: () => void, ms: number) => Timer;
  private readonly unschedule: (t: Timer) => void;

  // 노드 시험(타입 지우기만 함)이 매개변수 속성을 읽지 못해 필드를 따로 둔다.
  // 기본 타이머는 화살표로 감싼다 — `this.schedule(...)` 로 부르면 수신자가 이 객체라 WebKit 이 `setTimeout` 을
  // `TypeError` 로 거절하고 다시 말하기가 소리 없이 시작되지 않았다(앱 확인 결함 3).
  constructor(
    onHold: () => void,
    onRelease: () => void,
    schedule: (f: () => void, ms: number) => Timer = (f, ms) => setTimeout(f, ms),
    unschedule: (t: Timer) => void = (t) => clearTimeout(t),
  ) {
    this.onHold = onHold;
    this.onRelease = onRelease;
    this.schedule = schedule;
    this.unschedule = unschedule;
  }

  /** keydown. 되풀이 keydown 은 무시한다. */
  press() {
    if (this.timer !== null || this.holding) return;
    this.timer = this.schedule(() => {
      this.timer = null;
      this.holding = true;
      this.onHold();
    }, RESPEAK_HOLD_MS);
  }

  /** keyup(또는 패널이 키를 잃음). */
  release() {
    if (this.timer !== null) {
      this.unschedule(this.timer);
      this.timer = null;
    }
    if (this.holding) {
      this.holding = false;
      this.onRelease();
    }
  }
}

/**
 * 입력기 조합을 따라간다(D-61, 결함 1). 조합 중 `Esc` 가 오는 순서를 WebKit 이 문서로 밝히지 않는다 — Enter 는
 * 「`compositionend` → `isComposing=false` keydown」 순으로 온다는 것이 알려져 있고(WebKit 165004), 50ms 창으로 그
 * 순서만 막은 고침은 실제 앱에서 실패했다(판단 기록 「결함 1 다시 재현」). 그래서 두 순서를 다 본다.
 *
 * - 조합 끝이 먼저: 끝난 뒤 아직 어느 keydown 도 가져가지 않은 조합 끝은 [`COMPOSITION_END_GRACE_MS`] 안의 첫 keydown
 *   하나가 가져가 조합 키가 된다(그 키가 조합을 끝낸 키다). 두 이벤트 사이가 IPC 로 벌어져도 견디게 창을 넉넉히 두고,
 *   한 번만 쓰게 해 조합을 끝낸 뒤 사람이 누르는 다음 키는 막지 않는다.
 * - `Esc` 가 먼저: 편집 칸의 `Esc` 는 [`ESCAPE_SETTLE_MS`] 미뤘다가 [`escapeSettled`] 로 그사이 조합 이벤트
 *   (`compositionstart`·`compositionupdate`·`compositionend`, 조합 `beforeinput`)가 없었을 때만 편집을 끝낸다.
 *
 * - 조합 이벤트가 없는 웹뷰(앱 확인 결함 2): 실제 패널은 compositionstart/update/end 와 `insertCompositionText` 를 한 번도
 *   보내지 않았다. 조합은 `insertText`(첫 자모) → `insertReplacementText`(바뀐 글자)와 keyCode 229 keydown 으로만 보이고,
 *   조합을 끝낸 키는 확정용 `insertReplacementText` 1~2ms 뒤 `isComposing=false` 로 온다. 그래서 편집 칸에서 229 keydown 을
 *   보면 「입력기가 글자를 쥐고 있음」으로 두고, 그 상태에서 글자 입력 [`IME_COMMIT_WINDOW_MS`] 안에 온 첫 조합 밖
 *   keydown 을 조합을 끝낸 키로 본다. 수정 키 keydown 은 상태를 건드리지 않고, 그 밖의 keydown·blur·편집 칸 바뀜은 푼다.
 *
 * 조합 중에 편집 칸이 사라지면(작업이 편집을 접음, 다른 줄을 눌러 편집 칸이 새로 그려짐, 패널이 닫힘)
 * `compositionend` 가 오지 않을 수 있다. 그래서 조합 상태는 편집 칸 하나([`editTarget`])에만 묶고, 편집 칸이 바뀌거나
 * 패널을 다시 열면([`reset`]) 버린다 — 안 그러면 갇힌 조합이 보기 모드의 `Enter`·`Esc` 까지 삼킨다(리뷰 반영 1회차).
 */
export const COMPOSITION_END_GRACE_MS = 300;

/** 편집 칸의 `Esc` 를 이만큼 미뤄 그 뒤에 오는 조합 이벤트를 기다린다. 사람이 느끼지 못할 만큼 짧다. */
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

  /** 패널이 키를 잃었다. 입력기가 쥔 글자는 그때 확정되거나 버려진다. */
  blur() {
    this.imeHolding = false;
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

/** 열린 편집 칸을 가리키는 이름. 편집 칸이 없으면(보기·묻기) `null`. 조각 편집은 조각마다 다른 편집 칸이다. */
export function editTarget(mode: PanelMode, selected: number): string | null {
  switch (mode) {
    case "edit_segment":
      return `segment:${selected}`;
    case "edit_all":
      return "all";
    default:
      return null;
  }
}

/**
 * 고르기·편집 칸 상태. `editedFrom` 은 편집 칸을 열 때 채운 글이다 — 다른 조각을 누를 때 고쳤는지 가른다.
 */
export type EditState = { mode: PanelMode; selected: number; draft: string; editedFrom: string };

/** 조각 `index` 의 고치기를 연다(`E`·클릭). 지운 조각은 원문으로 연다. 전체 편집 뒤라 조각이 하나면 전체 편집 칸이다. */
export function startEdit(segments: readonly Pick<PreviewSegment, "text" | "original">[], index: number, whole: boolean): EditState {
  const segment = segments[index];
  const draft = segment ? segment.text || segment.original : "";
  return { mode: whole ? "edit_all" : "edit_segment", selected: index, draft, editedFrom: draft };
}

/**
 * 조각 `index` 를 눌렀을 때(floating-ui.md 「미리보기 패널」). 보기에서는 그 조각을 고친다. 다른 조각을 고치는 중이면 고치던
 * 글을 그 조각에 확정하고(`commit`, 열 때 그대로면 보내지 않는다) 누른 조각의 글로 편집 칸을 다시 채운다. 고치던 조각
 * 자신(편집 칸 안의 클릭)은 아무것도 바꾸지 않는다. 대상 묻기 중에는 고르기만 한다.
 *
 * 열 때 그대로인 글을 확정하지 않는 것은 지운 조각 때문이다 — 지운 조각은 원문으로 열리므로 그대로 확정하면 되살아난다.
 * 앞뒤 공백만 다른 글도 그대로로 본다. core(`PreviewDraft::edit`)가 앞뒤 공백을 떼고 고치므로 공백만 더한 원문도 되살린다.
 */
export function segmentClick(
  state: EditState,
  index: number,
  segments: readonly Pick<PreviewSegment, "text" | "original">[],
  whole: boolean,
): { next: EditState; commit: { index: number; text: string } | null } {
  switch (state.mode) {
    case "browse":
      return { next: startEdit(segments, index, whole), commit: null };
    case "edit_segment": {
      if (index === state.selected) return { next: state, commit: null };
      const commit = state.draft.trim() === state.editedFrom.trim() ? null : { index: state.selected, text: state.draft };
      return { next: startEdit(segments, index, whole), commit };
    }
    case "ask_target":
      return { next: { ...state, selected: index }, commit: null };
    case "edit_all":
      // 전체 편집 칸은 조각 목록을 그리지 않아 누를 조각이 없다.
      return { next: state, commit: null };
  }
}

/** 키캡 하나: 키(「↵」「⌘↵」「E」)와 하는 일. */
export type KeyCap = { keys: string; label: string };

/**
 * 아래 키캡 줄(D-68): 보기 모드는 넷(↵ 입력, ⌘↵ 입력+전송, E 고치기, Esc 취소)이고 화면이 「? 모든 키」를 덧붙인다. 그
 * 밖의 키는 [`allKeys`] 겹침에만 있다. `busy` 면 패널 안의 작업 중이라 멈추기만 보인다. `command` 면 명령 방식 패널이다
 * (첫 키캡은 D-66 문구). 그 선택이 편집할 수 없는 곳이면(`replaceable` 이 아님) `Enter` 는 클립보드에만 남기고 `⌘↵`
 * 키캡은 두지 않는다.
 */
export function keyCaps(mode: PanelMode, mac: boolean, busy = false, command = false, replaceable = true): KeyCap[] {
  const cmd = mac ? "⌘" : "Ctrl+";
  const k = t().preview.keys;
  if (busy) return [cap("Esc", k.stop), cap("↑↓", k.move)];
  switch (mode) {
    case "edit_segment":
      return [cap("↵", k.editDone), cap("Esc", k.editCancel)];
    case "edit_all":
      return [cap(`${cmd}↵`, k.editAllDone), cap("Esc", k.editAllCancel)];
    case "ask_target":
      return [cap("←→", k.choose), cap("↵", k.insertChoice), cap("Esc", k.back)];
    case "browse":
      return [...insertCaps(cmd, command, replaceable), cap("E", k.edit), cap("Esc", k.cancel)];
  }
}

/**
 * `?` 겹침(D-68): 지금 상태에 맞는 모든 키. 표의 키(floating-ui.md 「미리보기 패널」)는 키캡 줄에 없어도 모두 동작한다.
 * 명령 방식은 `R`·`Space` 길게·`1`~`9` 를 받지 않으므로 뺀다(「명령 방식의 미리보기」).
 */
export function allKeys(mode: PanelMode, mac: boolean, busy = false, command = false, replaceable = true): KeyCap[] {
  const cmd = mac ? "⌘" : "Ctrl+";
  const k = t().preview.keys;
  if (busy) return keyCaps(mode, mac, busy);
  switch (mode) {
    case "edit_segment":
      return [cap("↵", k.editDone), cap("⇧↵", k.newline), cap("Esc", k.editCancel)];
    case "edit_all":
      return [cap(`${cmd}↵`, k.editAllDone), cap("↵", k.newline), cap("Esc", k.editAllCancel)];
    case "ask_target":
      return [cap("←→ · Tab", k.choose), cap("↵ · Space", k.insertChoice), cap("Esc", k.back)];
    case "browse":
      return [
        ...insertCaps(cmd, command, replaceable),
        cap("↑↓", k.move),
        cap("E", k.edit),
        ...(command ? [] : [cap("R", k.revert), cap(k.holdSpace, k.respeak), cap("1~9", k.reclean)]),
        cap("Delete", k.delete),
        cap(`${cmd}E`, k.editAll),
        cap("I", k.info),
        cap("Esc", k.cancel),
      ];
  }
}

function cap(keys: string, label: string): KeyCap {
  return { keys, label };
}

function insertCaps(cmd: string, command: boolean, replaceable: boolean): KeyCap[] {
  const k = t().preview.keys;
  if (command && !replaceable) return [cap("↵", k.keepOnClipboard)];
  if (command) return [cap("↵", k.replaceSelection), cap(`${cmd}↵`, k.replaceAndEnter)];
  return [cap("↵", k.insert), cap(`${cmd}↵`, k.insertAndSend)];
}

/** 크게 바뀐 조각의 표시 문구. 바뀐 것이 없으면 `null`. */
export function changeMark(segment: PreviewSegment): string | null {
  const text = t().preview.changes;
  const parts: string[] = [];
  if (segment.tone_changed) parts.push(text.tone);
  else if (segment.ending_changed) parts.push(text.ending);
  if (segment.words_changed) parts.push(text.words);
  return parts.length > 0 ? parts.join(" · ") : null;
}

/** 조각에 한 조작의 표시. */
export function opLabel(op: string | null): string | null {
  switch (op) {
    case "edit":
    case "revert":
    case "delete":
    case "respeak":
      return t().preview.ops[op];
    default:
      return null;
  }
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
 * 위쪽 줄(D-68): 「→ <붙여넣을 앱> 에 넣어요 · N곳 바뀜」. `target` 은 굵게 그리는 앱 이름이다. N 은 정리가 바꾼(또는 지운)
 * 조각 수. LLM 제공자는 여기 두지 않고 정보 요약([`summaryLines`])에 둔다. 체인이 모두 실패해 원문을 보이면 `warning`
 * 으로 알린다 — 제공자와 함께 머리에서 빠지면 실패가 보이지 않는다.
 *
 * 명령 방식은 「→ <앱> 의 선택을 바꿔요」, 편집할 수 없는 곳이면 「→ 클립보드에 남겨요」(D-66). 조각의 원문이 조각
 * 자신이라 바뀐 수는 세지 않는다.
 */
export function headLine(
  header: PreviewHeader,
  segments: PreviewSegment[],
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
  const changed = segments.filter((s) => s.op === "delete" || s.text !== s.original).length;
  return {
    before: text.insertBefore,
    target,
    rest: text.insert(changed),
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

/** 선택 칸을 조각 수 안으로. */
export function clampIndex(index: number, count: number): number {
  if (count <= 0) return 0;
  return Math.min(Math.max(index, 0), count - 1);
}

/** 위쪽 줄에 보일 프로필 칩 수. 넘치면 「+N」이다(D-68). 패널 폭(560)에서 머리 문구와 정보 단추를 밀지 않는 수다. */
export const VISIBLE_CHIPS = 3;

/**
 * 위쪽 줄의 번호 키 프로필 칩(「1 기본」 「2 Slack」 「+2」, D-61·D-68). 앞 `max` 개를 보이되 지금 프로필이 그 밖이면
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

/** 문장 안 차이의 한 토막(D-68): 그대로 둔 말, 지운 말(취소선), 넣은 말(초록 바탕). */
export type DiffPart = { kind: "same" | "del" | "ins"; text: string };

/** 낱말 비교를 이 칸 수(원문 단위 수 × 결과 단위 수)까지만 한다. 넘으면 앞뒤 공통 부분만 남기고 가운데를 통째로 바꾼다. */
const DIFF_MAX_CELLS = 160_000;

/**
 * 고른 조각의 문장 안 차이: 원문(`PreviewSegment::original`, LLM 입력)에서 정리 결과(`text`)로. 순수 함수다.
 *
 * 비교 단위는 영문·숫자 낱말 하나(「rebase」를 반으로 가르지 않게)와 그 밖의 글자 하나(한글 음절, 공백, 문장부호)다.
 * 한국어는 띄어쓰기가 낱말 경계가 아니라(「main 에」→「main에」, 「깃헙에」→「GitHub에」) 공백으로 낱말을 나누면 조사까지
 * 통째로 바뀐 것으로 보인다. 글자 단위로 맞춘 뒤, 바뀐 곳 사이에 낀 짧은 공통 조각(공백뿐이거나 한 글자)은 바뀐 곳에 합친다
 * — 그대로 두면 「부탁드~~릴게~~려요~~.~~」처럼 흩어져 읽기 어렵다.
 */
export function wordDiff(original: string, text: string): DiffPart[] {
  const a = diffUnits(original);
  const b = diffUnits(text);
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let end = 0;
  while (end < a.length - start && end < b.length - start && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
  const midA = a.slice(start, a.length - end);
  const midB = b.slice(start, b.length - end);
  const blocks: Block[] = [];
  push(blocks, { same: a.slice(0, start).join("") });
  for (const block of (midA.length + 1) * (midB.length + 1) > DIFF_MAX_CELLS ? replaceAll(midA, midB) : lcsBlocks(midA, midB)) {
    push(blocks, block);
  }
  push(blocks, { same: a.slice(a.length - end).join("") });
  return toParts(absorbShortSames(blocks));
}

type Block = { same: string } | { del: string; ins: string };

function diffUnits(text: string): string[] {
  return text.match(/[A-Za-z0-9]+|[\s\S]/gu) ?? [];
}

function replaceAll(a: string[], b: string[]): Block[] {
  return [{ del: a.join(""), ins: b.join("") }];
}

/** 최장 공통 부분열로 맞춘다. 같은 길이면 앞에서 맞추는 쪽을 고른다(「스테이징은 ~~그 ~~오늘」). */
function lcsBlocks(a: string[], b: string[]): Block[] {
  const w = b.length + 1;
  const table = new Uint32Array((a.length + 1) * w);
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      table[i * w + j] =
        a[i] === b[j] ? table[(i + 1) * w + j + 1] + 1 : Math.max(table[(i + 1) * w + j], table[i * w + j + 1]);
    }
  }
  const blocks: Block[] = [];
  let i = 0;
  let j = 0;
  while (i < a.length || j < b.length) {
    if (i < a.length && j < b.length && a[i] === b[j]) {
      push(blocks, { same: a[i] });
      i++;
      j++;
    } else if (j >= b.length || (i < a.length && table[(i + 1) * w + j] >= table[i * w + j + 1])) {
      push(blocks, { del: a[i], ins: "" });
      i++;
    } else {
      push(blocks, { del: "", ins: b[j] });
      j++;
    }
  }
  return blocks;
}

/** 같은 종류의 이웃 토막은 합친다. 빈 토막은 버린다. */
function push(blocks: Block[], block: Block) {
  if ("same" in block ? block.same === "" : block.del === "" && block.ins === "") return;
  const last = blocks[blocks.length - 1];
  if (last && "same" in last && "same" in block) last.same += block.same;
  else if (last && "del" in last && "del" in block) {
    last.del += block.del;
    last.ins += block.ins;
  } else blocks.push({ ...block });
}

function absorbShortSames(blocks: Block[]): Block[] {
  const out: Block[] = [];
  for (let k = 0; k < blocks.length; k++) {
    const block = blocks[k];
    const prev = out[out.length - 1];
    const next = blocks[k + 1];
    if ("same" in block && prev && "del" in prev && next && "del" in next && isShort(block.same)) {
      prev.del += block.same + next.del;
      prev.ins += block.same + next.ins;
      k++;
      continue;
    }
    push(out, block);
  }
  return out;
}

/**
 * 바뀐 곳 사이에 끼면 합칠 공통 조각: 공백뿐이거나 글자 하나. 영문 낱말은 비교 단위로는 하나지만 합치지 않는다 — 합치면
 * 정리가 손대지 않은 「rebase」가 지우고 다시 넣은 것으로 보인다.
 */
function isShort(same: string): boolean {
  return /^\s+$/u.test(same) || [...same].length === 1;
}

function toParts(blocks: Block[]): DiffPart[] {
  const parts: DiffPart[] = [];
  for (const block of blocks) {
    if ("same" in block) parts.push({ kind: "same", text: block.same });
    else {
      if (block.del) parts.push({ kind: "del", text: block.del });
      if (block.ins) parts.push({ kind: "ins", text: block.ins });
    }
  }
  return parts;
}

/** 패널 안의 작업 표시. 다시 말하기는 그 조각에, 다시 정리는 패널 전체에 보인다. */
export function busyText(busy: PreviewBusy | null): string | null {
  if (!busy) return null;
  const text = t().preview.busy;
  switch (busy.kind) {
    case "recleaning": {
      const name = profileName({ id: busy.profile_id, name: busy.profile, name_is_default: busy.name_is_default });
      return busy.loading_model ? text.loadingModel(name) : text.recleaning(name);
    }
    case "respeaking":
      return busy.recording ? text.respeaking : text.cleaning;
  }
}

/** 조각 `index` 에 붙일 다시 말하기 표시. 고른 줄이 아니라 다시 말하는 조각에 붙인다. */
export function segmentBusyText(busy: PreviewBusy | null, index: number): string | null {
  return busy?.kind === "respeaking" && busy.index === index ? busyText(busy) : null;
}

/** 한 번 보일 알림 문구. */
export function noteText(note: PreviewNote | null): string | null {
  if (!note) return null;
  const text = t().preview.notes;
  return note.kind === "discarded_edits" ? text.discarded_edits(note.count) : text[note.kind];
}

/**
 * 패널 내용이 바뀌었다는 알림(`preview-panel-changed`) 뒤 고른 조각. 선택·모드는 그대로 두고, 조각이 줄었으면(다시 정리)
 * 마지막 조각으로 줄인다.
 */
export function selectedAfterChange(selected: number, segments: number): number {
  return clampIndex(selected, segments);
}
