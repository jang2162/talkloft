import type { PillProfile, PillSelection, PillState, ProfilePick } from "../bindings";
import { noticeTone, pillNoticeText, type Tone } from "../format.ts";

// 알약 상태 → 화면에 보일 것(floating-ui.md 「상태와 화면」의 1단계 범위). 순수 함수라 `view.test.ts` 가 시험한다.

/** 프로필에 `display.color` 가 없을 때. 설정 파일 예시(config.md 「profiles.yaml」)의 색과 같다. */
export const DEFAULT_COLOR = "#7c5cff";
/** 알약 바탕(styles.css 의 `--pill-bg`). 프로필 색이 글자로 읽히는지 이 바탕에 대고 잰다. */
export const PILL_BG = { light: "#f4f4f7", dark: "#1f1f24" } as const;
export const PILL_FG = { light: "#1d1d22", dark: "#f3f3f6" } as const;
export type Theme = keyof typeof PILL_BG;

/** 녹음 줄에 보일 조각 텍스트의 최대 글자 수. 화면은 넘친 앞쪽을 잘라 보이므로 이만큼이면 한 줄을 넘는다. */
export const PARTIAL_MAX_CHARS = 120;

export type PillHead = {
  name: string;
  icon: string | null;
  /** 점·테두리 색. */
  accent: string;
  /** 음량 막대 색. 프로필 색이 바탕과 비텍스트 대비(3:1)가 모자라면 기본 글자색이다. */
  barColor: string;
  /** 이름 글자색. 프로필 색이 바탕과 대비가 모자라면 기본 글자색이다. */
  nameColor: string;
  /** 전용 단축키·앱 매칭으로 고른 프로필의 작은 표시. 기본 프로필이면 `null`. */
  pick: { mark: string; label: string } | null;
};

export type PillView =
  | { kind: "hidden" }
  | { kind: "recording"; head: PillHead; startedAt: number | null; selection: PillSelectionView | null }
  // `llmProvider` 는 지금 정리를 맡은 LLM 제공자 이름이다. STT 꼬리를 처리하는 동안과 LLM 을 부르지 않는 발화는 `null`.
  // `working` 은 「정리 중」, 그 제공자의 준비 운전(모델 올리기)이 끝나기를 기다리면 「모델을 올리는 중」이다(D-60).
  | { kind: "processing"; head: PillHead; llmProvider: string | null; working: string }
  | { kind: "notice"; text: string; tone: Tone; earlier: boolean };

/** 녹음 줄의 「선택 텍스트 N자 포함」(D-20 「표시와 제어」). */
export type PillSelectionView = {
  /** 알약 줄의 짧은 표시. */
  mark: string;
  /** 마우스를 올렸을 때·화면 읽기 프로그램의 설명. */
  label: string;
  /** 이 프로필에서 처음으로 기기 밖 LLM 제공자에게 보낼 때 한 번 보이는 알림. 아니면 `null`. */
  notice: string | null;
};

export function selectionView(selection: PillSelection | null | undefined): PillSelectionView | null {
  if (!selection) return null;
  const chars = selection.chars.toLocaleString("ko-KR");
  const provider = selection.shared_with?.trim();
  if (selection.command) {
    // 명령 방식(D-20): 말은 지시이고 이 선택을 다시 쓴다. `Backspace` 로 뺄 수 없다.
    return {
      mark: `고칠 선택 ${chars}자`,
      label: `선택 텍스트 ${chars}자를 말한 대로 고쳐요`,
      notice: provider ? `선택 텍스트를 고칠 때 ${provider}에 보내요` : null,
    };
  }
  return {
    mark: `선택 ${chars}자`,
    label: `선택 텍스트 ${chars}자 포함 — Backspace 로 이번 발화에서 빼요`,
    notice: provider ? `선택 텍스트를 정리할 때 ${provider}에 보내요 · Backspace 로 빼기` : null,
  };
}

export function pillView(state: PillState, theme: Theme): PillView {
  switch (state.state) {
    case "hidden":
      return { kind: "hidden" };
    case "recording":
      return {
        kind: "recording",
        head: pillHead(state.profile, theme),
        startedAt: state.started_at_ms,
        selection: selectionView(state.selection),
      };
    case "processing":
      return {
        kind: "processing",
        head: pillHead(state.profile, theme),
        llmProvider: state.llm_provider?.trim() || null,
        working: state.loading_model ? "모델을 올리는 중" : "정리 중",
      };
    case "notice":
      return {
        kind: "notice",
        text: pillNoticeText(state.notice, state.earlier),
        tone: noticeTone(state.notice),
        earlier: state.earlier,
      };
  }
}

export function pillHead(profile: PillProfile | null, theme: Theme): PillHead {
  const accent = normalizeColor(profile?.color) ?? DEFAULT_COLOR;
  return {
    // 이름은 프로필 `name`, 없으면 `id`(src-tauri 가 채운다). 프로필 없이 녹음하면 「받아쓰기」.
    name: profile?.name || "받아쓰기",
    icon: profile?.icon?.trim() || null,
    accent,
    barColor: contrast(accent, PILL_BG[theme]) >= 3 ? accent : PILL_FG[theme],
    nameColor: contrast(accent, PILL_BG[theme]) >= 4.5 ? accent : PILL_FG[theme],
    pick: pickMark(profile?.source),
  };
}

function pickMark(source: ProfilePick | undefined): PillHead["pick"] {
  switch (source) {
    case "hotkey":
      return { mark: "단축키", label: "전용 단축키로 고른 프로필" };
    case "app_match":
      return { mark: "앱", label: "지금 앱에 맞춰 고른 프로필" };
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
