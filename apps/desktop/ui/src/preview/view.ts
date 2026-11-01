import type { PreviewHeader, PreviewSegment, TraceSummary } from "../bindings";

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
  | { kind: "back" };

/**
 * 키 하나를 조작으로. `null` 이면 패널이 가로채지 않는다(편집 칸이 그대로 받는다). `⌘` 와 `Ctrl` 은 같게 본다
 * (floating-ui.md 의 `⌘Enter` / `Ctrl+Enter`).
 */
export function panelKey(input: KeyInput, mode: PanelMode): PanelAction | null {
  if (input.composing) return null;
  const command = input.meta || input.ctrl;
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
      if (input.key === "Escape") return { kind: "back" };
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
  return null;
}

/** 키 안내 줄. 다른 프로필로 다시 정리(`1`~`9`)와 다시 말하기(`Space`)는 아직 없어 넣지 않는다(D-51 의 B). */
export function keyHints(mode: PanelMode, mac: boolean): string[] {
  const cmd = mac ? "⌘" : "Ctrl+";
  switch (mode) {
    case "edit_segment":
      return ["Enter 고치기 끝", "Esc 고치기 취소"];
    case "edit_all":
      return [`${cmd}Enter 전체 편집 끝`, "Esc 전체 편집 취소"];
    case "ask_target":
      return ["Esc 돌아가기"];
    case "browse":
      return [
        `Enter 입력 · ${cmd}Enter 입력+전송 · ↑↓ 문장 이동 · E 고치기`,
        `R 원문으로 · Delete 지우기 · ${cmd}E 전체 편집 · I 정보 · Esc 취소`,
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

/** 다른 앱으로 갔을 때 묻는 문구. */
export function askTargetText(original: string | null, current: string | null): string {
  const from = original ?? "녹음을 시작한 앱";
  const now = current ?? "지금 앱";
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
