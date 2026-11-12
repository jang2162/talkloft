import type {
  PreviewBusy,
  PreviewHeader,
  PreviewNote,
  PreviewProfile,
  PreviewSegment,
  TraceSummary,
} from "../bindings";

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
  | { kind: "release_space" };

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
 */
export function panelKey(input: KeyInput, mode: PanelMode, busy = false): PanelAction | null {
  if (input.composing) return null;
  const command = input.meta || input.ctrl;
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
  if (input.code === "KeyR") return { kind: "revert" };
  if (input.code === "KeyI") return { kind: "info" };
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
  constructor(
    onHold: () => void,
    onRelease: () => void,
    schedule: (f: () => void, ms: number) => Timer = setTimeout,
    unschedule: (t: Timer) => void = clearTimeout,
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
 * 입력기 조합을 따라간다(D-61, 결함 1). WebKit 은 한글 조합 중의 `Esc` 를 「조합 끝(`compositionend`) → 조합이 아닌
 * `Escape` keydown」 순으로 보내는 것으로 본다 — 그 keydown 은 `isComposing` 도 `keyCode 229` 도 아니다. 그래서 편집
 * 칸에서 조합 중이거나 조합이 끝난 직후([`COMPOSITION_END_GRACE_MS`] 안)의 키도 조합 키로 본다.
 *
 * 조합 중에 편집 칸이 사라지면(작업이 편집을 접음, 다른 줄을 눌러 편집 칸이 새로 그려짐, 패널이 닫힘)
 * `compositionend` 가 오지 않을 수 있다. 그래서 조합 상태는 편집 칸 하나([`editTarget`])에만 묶고, 편집 칸이 바뀌거나
 * 패널을 다시 열면([`reset`]) 버린다 — 안 그러면 갇힌 조합이 보기 모드의 `Enter`·`Esc` 까지 삼킨다(리뷰 반영 1회차).
 */
export const COMPOSITION_END_GRACE_MS = 50;

export class CompositionTracker {
  private active = false;
  private endedAt = Number.NEGATIVE_INFINITY;
  private target: string | null = null;

  start() {
    this.active = true;
  }

  end(now: number) {
    this.active = false;
    this.endedAt = now;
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

  /** 이 keydown 을 조합 키로 볼지. 조합 이벤트로 아는 것은 편집 칸이 열려 있을 때만 본다. */
  composing(event: { isComposing: boolean; keyCode: number }, now: number): boolean {
    if (event.isComposing || event.keyCode === 229) return true;
    if (this.target === null) return false;
    return this.active || now - this.endedAt < COMPOSITION_END_GRACE_MS;
  }

  private forget() {
    this.active = false;
    this.endedAt = Number.NEGATIVE_INFINITY;
  }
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

/** 키 안내 줄. `busy` 면 패널 안의 작업 중이라 멈추기만 보인다. */
export function keyHints(mode: PanelMode, mac: boolean, busy = false): string[] {
  const cmd = mac ? "⌘" : "Ctrl+";
  if (busy) return ["Esc 멈추기 · ↑↓ 문장 이동"];
  switch (mode) {
    case "edit_segment":
      return ["Enter 고치기 끝", "Esc 고치기 취소"];
    case "edit_all":
      return [`${cmd}Enter 전체 편집 끝`, "Esc 전체 편집 취소"];
    case "ask_target":
      return ["←→ 또는 Tab 고르기 · Enter 넣기 · Esc 돌아가기"];
    case "browse":
      return [
        `Enter 입력 · ${cmd}Enter 입력+전송 · ↑↓ 문장 이동 · E 고치기 · R 원문으로`,
        `Space 길게 다시 말하기 · 1~9 다른 프로필 · Delete 지우기 · ${cmd}E 전체 편집 · I 정보 · Esc 취소`,
      ];
  }
}

/** 크게 바뀐 조각의 표시 문구. 바뀐 것이 없으면 `null`. */
export function changeMark(segment: PreviewSegment): string | null {
  const parts: string[] = [];
  if (segment.tone_changed) parts.push("말투 바뀜");
  else if (segment.ending_changed) parts.push("어미 바뀜");
  if (segment.words_changed) parts.push("많이 바뀜");
  return parts.length > 0 ? parts.join(" · ") : null;
}

/** 조각에 한 조작의 표시. */
export function opLabel(op: string | null): string | null {
  switch (op) {
    case "edit":
      return "고침";
    case "revert":
      return "원문";
    case "delete":
      return "지움";
    case "respeak":
      return "다시 말함";
    default:
      return null;
  }
}

/** 번들 ID 를 사람이 읽을 이름으로. 설치된 앱 목록에 있으면 그 이름, 없으면 번들 ID 그대로. */
export function appName(bundleId: string | null, names: ReadonlyMap<string, string>): string | null {
  if (!bundleId) return null;
  return names.get(bundleId) ?? bundleId;
}

/** 위쪽 줄: 프로필 · 붙여넣을 앱 · LLM 제공자. 정리하지 않았으면 까닭. */
export function headerParts(header: PreviewHeader, names: ReadonlyMap<string, string>): string[] {
  const parts: string[] = [];
  parts.push(header.profile?.name ?? "기본");
  const app = appName(header.app_id, names);
  if (app) parts.push(app);
  parts.push(header.llm_provider ?? llmNote(header.llm_note));
  return parts;
}

function llmNote(note: string | null): string {
  if (!note) return "정리 안 함";
  if (note.startsWith("fallback_")) return "정리 실패 — 원문";
  if (note === "short_utterance") return "짧아서 정리 안 함";
  if (note === "disabled") return "정리 끔";
  return note;
}

/** `ⓘ` 트레이스 요약 줄들(STT 모델, 사전 치환, 프롬프트 버전). */
export function summaryLines(summary: TraceSummary): string[] {
  const stt = [summary.stt_provider, summary.stt_model].filter(Boolean).join(" · ");
  const replaced =
    summary.replacements.length > 0
      ? summary.replacements.map((r) => `${r.from} → ${r.to}`).join(", ")
      : "없음";
  const prompt = summary.prompt_version
    ? `${summary.prompt_version.slice(0, 12)} (기본 ${summary.base_prompt_version ?? "?"})`
    : "LLM 을 부르지 않음";
  return [`STT: ${stt || "알 수 없음"}`, `사전 치환: ${replaced}`, `프롬프트: ${prompt}`];
}

/** 다른 앱으로 갔을 때 묻는 문구. 앱은 위쪽 줄과 같게 설치된 앱 이름으로 보이고, 목록에 없으면 번들 ID 그대로다. */
export function askTargetText(
  original: string | null,
  current: string | null,
  names: ReadonlyMap<string, string>,
): string {
  const from = appName(original, names) ?? "녹음을 시작한 앱";
  const now = appName(current, names) ?? "지금 앱";
  return `${from}이(가) 더 이상 앞에 없어요. ${from}으로 돌아가 넣을까요, ${now}에 넣을까요?`;
}

/**
 * 패널 뒤에 기다리는 받아쓰기 한 줄. 패널이 뜨기 전에 녹음한 발화는 패널이 닫힐 때까지 입력하지 않으므로 알린다.
 * 없으면 `null`.
 */
export function waitingText(waiting: number): string | null {
  return waiting > 0 ? `뒤에 기다리는 받아쓰기 ${waiting}개 — 이 미리보기를 끝내면 이어서 입력해요` : null;
}

/** 선택 칸을 조각 수 안으로. */
export function clampIndex(index: number, count: number): number {
  if (count <= 0) return 0;
  return Math.min(Math.max(index, 0), count - 1);
}

/** 위쪽 줄의 `[번호 이름]` 칸들(D-61). */
export function profileChips(profiles: PreviewProfile[]): { label: string; current: boolean; number: number }[] {
  return profiles.map((p) => ({ label: `${p.number} ${p.name}`, current: p.current, number: p.number }));
}

/** 패널 안의 작업 표시. 다시 말하기는 그 조각에, 다시 정리는 패널 전체에 보인다. */
export function busyText(busy: PreviewBusy | null): string | null {
  if (!busy) return null;
  switch (busy.kind) {
    case "recleaning":
      return busy.loading_model ? `모델을 올리는 중 · ${busy.profile}` : `정리 중 · ${busy.profile}`;
    case "respeaking":
      return busy.recording ? "다시 말하는 중" : "정리 중";
  }
}

/** 조각 `index` 에 붙일 다시 말하기 표시. 고른 줄이 아니라 다시 말하는 조각에 붙인다. */
export function segmentBusyText(busy: PreviewBusy | null, index: number): string | null {
  return busy?.kind === "respeaking" && busy.index === index ? busyText(busy) : null;
}

/** 한 번 보일 알림 문구. */
export function noteText(note: PreviewNote | null): string | null {
  if (!note) return null;
  switch (note.kind) {
    case "discarded_edits":
      return `고친 것 ${note.count}개를 버리고 다시 정리했어요`;
    case "reclean_failed":
      return "다시 정리하지 못했어요";
    case "nothing_heard":
      return "들리지 않았어요";
    case "respeak_failed":
      return "다시 말한 것을 받아쓰지 못했어요";
    case "segment_gone":
      return "다시 말한 문장을 찾지 못했어요";
  }
}

/**
 * 패널 내용이 바뀌었다는 알림(`preview-panel-changed`) 뒤 고른 조각. 선택·모드는 그대로 두고, 조각이 줄었으면(다시 정리)
 * 마지막 조각으로 줄인다.
 */
export function selectedAfterChange(selected: number, segments: number): number {
  return clampIndex(selected, segments);
}
