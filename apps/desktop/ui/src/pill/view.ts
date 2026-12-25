import type { Notice, PillLlm, PillOutput, PillProfile, PillSelection, PillStage, PillState, ProfilePick } from "../bindings";
import { keyLabel, noticeTone, pillNoticeText, type Tone } from "../format.ts";
import { formatDateTime, t } from "../i18n/index.ts";
import { profileName } from "../i18n/profileName.ts";
import type { IconName } from "../iconPaths.ts";

// 알약 상태 → 화면에 보일 것(floating-ui.md 「상태와 화면」의 1단계 범위). 순수 함수라 `view.test.ts` 가 시험한다.

/**
 * 프로필에 `display.color` 가 없을 때의 색: 로고 기본색(D-90). 알약·프로필 화면·기록 줄이 함께 쓰고, 설정 파일 예시
 * (config.md 「profiles.yaml」)의 색과 같다. 색 고르기 칸(`<input type="color">`)이 `#rrggbb` 만 받아 CSS 토큰으로 두지 못한다.
 */
export const DEFAULT_COLOR = "#0083a3";
/** 알약 바탕(styles.css 의 `--pill-bg`). 프로필 색이 글자로 읽히는지 이 바탕에 대고 잰다. */
export const PILL_BG = { light: "#fbfdfe", dark: "#192124" } as const;
/** 알약 글자색(styles.css 의 `--fg`). */
export const PILL_FG = { light: "#141a1d", dark: "#eaf0f2" } as const;
export type Theme = keyof typeof PILL_BG;

/** 녹음 줄에 보일 조각 텍스트의 최대 글자 수. 화면은 넘친 앞쪽을 잘라 보이므로 이만큼이면 한 줄을 넘는다. */
export const PARTIAL_MAX_CHARS = 120;

// 프로필 아이콘(`display.icon`)은 알약에 쓰지 않는다 — 프로필은 색 점과 이름으로 보인다(D-68).
export type PillHead = {
  name: string;
  /** 이름 옆 작은 점의 색. 녹음 점(늘 빨강)과 뜻을 나눈다. */
  accent: string;
  /** 이름 글자색. 프로필 색이 바탕과 대비가 모자라면 기본 글자색이다. */
  nameColor: string;
  /** 전용 단축키·앱 매칭으로 고른 프로필의 작은 표시. 기본 프로필이면 `null`. */
  pick: { mark: string; label: string } | null;
};

export type PillView =
  | { kind: "hidden" }
  // `warming` 은 통합 처리 녹음에서 릴레이가 정리 모델을 올리는 중이다(D-74). 조각 줄이 「듣고 있어요」 대신 그것을 보인다.
  | {
      kind: "recording";
      head: PillHead;
      startedAt: number | null;
      selection: PillSelectionView | null;
      warming: boolean;
      /** 단추가 명령에 싣는 발화 ID. 이 녹음이 끝난 뒤 닿은 클릭이 다음 녹음을 바꾸지 않게 한다. */
      utteranceId: string;
      preview: PillPreview | null;
      /** 앞 글의 미리보기가 이 녹음이 끝나기를 기다린다. */
      previewWaiting: boolean;
      /** 「완료」 옆 키. 없거나 다른 단축키에 진 키면 `null`. */
      finishKeys: string | null;
    }
  // `stage` 는 단계 이름(「받아쓰는 중」·「정리 중」·「모델을 올리는 중」), `model` 은 지금 부르는 LLM 칸의 표시 이름
  // (부르기 전과 부르지 않는 발화는 `null`). `progress` 는 진행선: 단계 수 중 지금 단계(1부터).
  | { kind: "processing"; head: PillHead; stage: string; model: string | null; progress: PillProgress }
  | ({ kind: "notice"; earlier: boolean } & PillNoticeView);

/** 「미리보기」 자리. 켜고 끄는 단추이거나, 프로필·명령 방식이 정해 바꿀 수 없으면 글이다. */
export type PillPreview = { kind: "toggle"; on: boolean; keys: string | null } | { kind: "always" };

export type PillProgress = { step: number; steps: number };

/** 알림은 아이콘 + 글 + 할 일 힌트다(색 띠 없음, D-68). */
export type PillNoticeView = {
  icon: IconName;
  text: string;
  /** 사용자가 할 수 있는 일. `keys` 가 있으면 키캡으로 그리고 `text` 를 잇는다(「⌘V 로 넣기」). 할 일이 없으면 `null`. */
  hint: { keys: string | null; text: string } | null;
  tone: Tone;
};

/** 녹음 줄의 「선택 텍스트 N자 포함」(D-20 「표시와 제어」). 아이콘을 붙인 칩이라 프로필 표시와 구별된다(D-68). */
export type PillSelectionView = {
  /** 맥락은 복사 아이콘, 명령 방식(고칠 대상)은 연필. */
  icon: IconName;
  /** 알약 줄의 짧은 표시(아이콘 곁). */
  mark: string;
  /** 마우스를 올렸을 때·화면 읽기 프로그램의 설명. */
  label: string;
  /** 이 프로필에서 처음으로 기기 밖 LLM 제공자에게 보낼 때 한 번 보이는 알림. 아니면 `null`. */
  notice: string | null;
};

export function selectionView(selection: PillSelection | null | undefined): PillSelectionView | null {
  if (!selection) return null;
  const text = t().pill.selection;
  const chars = selection.chars;
  const provider = selection.shared_with?.trim();
  if (selection.command) {
    // 명령 방식(D-20): 말은 지시이고 이 선택을 다시 쓴다. `Backspace` 로 뺄 수 없다.
    return {
      icon: "pen",
      mark: text.commandMark(chars),
      label: text.commandLabel(chars),
      notice: provider ? text.commandNotice(provider) : null,
    };
  }
  return {
    icon: "copy",
    mark: text.contextMark(chars),
    label: text.contextLabel(chars),
    // 통합 처리(D-74)면 맥락은 정리 때가 아니라 받아쓰는 동안 릴레이로 간다.
    notice: provider ? (selection.relay ? text.contextRelayNotice(provider) : text.contextNotice(provider)) : null,
  };
}

/** `mac` 은 키 힌트(⌘·Ctrl)와 트레이 이름(메뉴 막대·트레이)을 고른다. */
export function pillView(state: PillState, theme: Theme, mac: boolean): PillView {
  switch (state.state) {
    case "hidden":
      return { kind: "hidden" };
    case "recording":
      return {
        kind: "recording",
        head: pillHead(state.profile, theme),
        startedAt: state.started_at_ms,
        selection: selectionView(state.selection),
        warming: state.warming,
        utteranceId: state.utterance_id,
        preview: previewView(state.output, pillKeys(state.keys.preview, mac)),
        previewWaiting: state.preview_waiting,
        finishKeys: pillKeys(state.keys.finish, mac),
      };
    case "processing":
      return {
        kind: "processing",
        head: pillHead(state.profile, theme),
        ...stageView(state.stage),
        progress: progress(state.stage, state.stages),
      };
    case "notice":
      return { kind: "notice", ...noticeView(state.notice, state.earlier, mac), earlier: state.earlier };
  }
}

function previewView(output: PillOutput | null, keys: string | null): PillPreview | null {
  if (!output) return null;
  return output === "always" ? { kind: "always" } : { kind: "toggle", on: output === "this_time", keys };
}

/** 단추 옆 키. 자리가 좁아 수정 키 없는 `enter` 는 이름 대신 기호로 보인다. */
export function pillKeys(keys: string | null, mac: boolean): string | null {
  if (!keys) return null;
  return keys === "enter" ? "↵" : keyLabel(keys, mac);
}

function stageView(stage: PillStage): { stage: string; model: string | null } {
  const text = t().pill.stage;
  switch (stage.kind) {
    case "transcribing":
      return { stage: text.transcribing, model: null };
    case "relay":
      return { stage: stage.loading_model ? text.loadingModel : text.relay, model: null };
    case "cleaning":
      return { stage: stage.loading_model ? text.loadingModel : text.cleaning, model: modelLabel(stage.llm) };
  }
}

/** 지금 단계의 차례(받아쓰기 꼬리 1, 정리 2)를 단계 수 안으로 둔다 — src-tauri 가 단계 수를 바꿔도 선이 넘치지 않게. */
function progress(stage: PillStage, stages: number): PillProgress {
  const steps = Math.max(1, Math.floor(stages));
  // 릴레이 단계는 받아쓰기 꼬리와 같은 1단계다(폴백하면 기기 정리가 2단계로 잇는다).
  const step = stage.kind === "cleaning" ? 2 : 1;
  return { step: Math.min(step, steps), steps };
}

/**
 * 정리 중 알약의 모델 표시 이름(「정리 중 · Claude Haiku」). 설정의 모델 이름은 API 의 ID(`claude-haiku-5-5`)라 알려진
 * 계열만 사람이 읽는 이름으로 바꾸고, 나머지(로컬 서버의 `gemma4:e4b` 등)는 그대로 보인다 — 모르는 이름을 지어 보이면
 * 설정과 맞춰 볼 수 없다. 모델을 모르거나 자리표시자(`<…>`)면 제공자 이름이다.
 */
export function modelLabel(llm: PillLlm | null | undefined): string | null {
  if (!llm) return null;
  const raw = llm.model?.trim() ?? "";
  if (!raw || raw.includes("<")) return llm.provider;
  // 로컬 모델 파일 경로는 파일 이름만.
  const model = raw.split(/[\\/]/).pop()?.replace(/\.gguf$/i, "") || raw;
  const lower = model.toLowerCase();
  if (lower.startsWith("claude")) {
    const family = /(haiku|sonnet|opus)/.exec(lower)?.[1];
    return family ? `Claude ${capitalize(family)}` : "Claude";
  }
  // 끝의 날짜 판(`-2025-04-14`, `-20250414`)은 뺀다.
  const parts = lower.replace(/-(\d{4}-\d{2}-\d{2}|\d{8})$/, "").split("-");
  if (parts[0] === "gpt" && parts.length > 1) return `GPT-${parts.slice(1).join(" ")}`;
  if (parts[0] === "gemini") return parts.map(capitalize).join(" ");
  return model;
}

function capitalize(word: string): string {
  return word.charAt(0).toUpperCase() + word.slice(1);
}

/** 알림 한 장: 문구는 `format.ts` 와 같고, 아이콘과 할 일 힌트를 붙인다. */
export function noticeView(notice: Notice, earlier: boolean, mac: boolean): PillNoticeView {
  const tone = noticeTone(notice);
  return {
    icon: notice.kind === "clipboard_only" ? "clip" : tone === "info" ? "info" : "alert",
    text: pillNoticeText(notice, earlier),
    hint: noticeHint(notice, mac),
    tone,
  };
}

function noticeHint(notice: Notice, mac: boolean): PillNoticeView["hint"] {
  const text = t().pill.hint;
  switch (notice.kind) {
    case "clipboard_only":
      return { keys: mac ? "⌘V" : "Ctrl+V", text: text.paste };
    case "not_ready":
      // 준비 상태의 할 일은 트레이 메뉴 맨 위에 있다(onboarding.md 「준비 상태와 다시 실행」).
      return { keys: null, text: text.todos(mac) };
    case "limit_exceeded": {
      if (notice.resets_at === null) return null;
      const date = formatDateTime(notice.resets_at * 1000, { month: "long", day: "numeric" });
      return { keys: null, text: t().notice.limit.resets(date) };
    }
    default:
      return null;
  }
}

export function pillHead(profile: PillProfile | null, theme: Theme): PillHead {
  const accent = normalizeColor(profile?.color) ?? DEFAULT_COLOR;
  return {
    // 이름은 프로필 `name`, 없으면 `id`(src-tauri 가 채운다). 기본 이름 그대로면 화면 언어의 이름이다(D-70). 프로필 없이
    // 녹음하면 「받아쓰기」.
    name: (profile && profileName(profile)) || t().pill.noProfile,
    accent,
    nameColor: contrast(accent, PILL_BG[theme]) >= 4.5 ? accent : PILL_FG[theme],
    pick: pickMark(profile?.source),
  };
}

function pickMark(source: ProfilePick | undefined): PillHead["pick"] {
  switch (source) {
    case "hotkey":
    case "app_match":
      return { ...t().pill.pick[source] };
    default:
      return null;
  }
}

/** `#rgb`·`#rrggbb` 를 `#rrggbb` 로. 설정 검증이 막지만 화면은 그 밖의 값이면 `null`(기본 색)로 둔다. */
export function normalizeColor(color: string | null | undefined): string | null {
  const value = color?.trim().toLowerCase();
  if (!value) return null;
  if (/^#[0-9a-f]{6}$/.test(value)) return value;
  if (/^#[0-9a-f]{3}$/.test(value)) return `#${value.slice(1).split("").map((c) => c + c).join("")}`;
  return null;
}

/** WCAG 대비. 두 색 모두 `#rrggbb`. */
export function contrast(a: string, b: string): number {
  const [la, lb] = [luminance(a), luminance(b)];
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** 조각 텍스트의 뒤쪽 `max` 글자. 앞을 잘랐으면 「…」로 시작한다(한 줄, 넘치면 앞을 자른다). */
export function tailText(text: string | null | undefined, max = PARTIAL_MAX_CHARS): string {
  const line = (text ?? "").replace(/\s+/g, " ").trim();
  const chars = [...line];
  return chars.length <= max ? line : `…${chars.slice(chars.length - max).join("")}`;
}

/** 음량 막대 높이(%). 값은 0~1 대역 음량이고, 말하지 않을 때도 막대가 보이게 바닥을 둔다. */
export function levelBars(levels: number[], count: number): number[] {
  return Array.from({ length: count }, (_, i) => {
    const v = levels[i] ?? 0;
    return Math.round(Math.max(12, Math.min(100, Math.sqrt(Math.max(0, v)) * 100)));
  });
}
