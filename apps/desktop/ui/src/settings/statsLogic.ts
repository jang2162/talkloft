import { ROUTES, type StatsRange } from "../bindings.ts";
import type { Tone } from "../format.ts";

// 「통계」 탭의 순수 함수: 보고서 타입, 기간 선택, 증감 문구, 차트 칸 계산, 말투 안내, 기록 화면 경로.
// `statsLogic.test.ts` 가 시험한다. 보고서는 core `stats::StatsReport` 의 JSON(`talkloft stats --json` 과 같다)이다.

export type Money = { currency: string | null; amount: number };
export type Summary = {
  dictations: number;
  chars: number;
  words: number;
  spoken_ms: number;
  saved_ms: number;
  cost: Money[];
};
export type Spread = { n: number; p50: number | null; p90: number | null };
export type Share = { key: string | null; dictations: number; chars: number; share: number };
export type Count = { key: string; count: number };
export type Price = { input_per_mtok: number; output_per_mtok: number; currency?: string | null };
export type Day = {
  date: string;
  dictations: number;
  chars: number;
  by_profile: { profile_id: string | null; chars: number }[];
  latency_p50_ms: number | null;
  latency_p90_ms: number | null;
  correction_rate: number | null;
  tone_change_rate: number | null;
  fallback_rate: number | null;
};
export type AppProfileRow = {
  app_id: string | null;
  profile_id: string | null;
  dictations: number;
  chars: number;
  corrected: number;
  correction_rate: number | null;
  latency_avg_ms: number | null;
};
export type StatsReport = {
  period: { since_ms: number | null; until_ms: number; since: string | null; until: string; timezone: string };
  filters: { profile: string | null; app: string | null };
  settings: { typing_cpm: number; priced_providers: string[] };
  summary: Summary;
  previous: { since_ms: number; until_ms: number; summary: Summary } | null;
  saved: {
    saved_ms: number;
    typing_ms: number;
    spoken_ms: number;
    wait_ms: number;
    preview_ms: number;
    typing_cpm: number;
    formula: string;
  };
  pattern: { heatmap: { weekday: number; hour: number; dictations: number }[]; profiles: Share[]; apps: Share[] };
  quality: {
    dictations: number;
    corrected: number;
    correction_rate: number | null;
    preview: number;
    preview_edited: number;
    preview_edit_rate: number | null;
    tone_checked: number;
    tone_changed: number;
    tone_change_rate: number | null;
    guard_checked: number;
    guard_failed: number;
    guard_fail_rate: number | null;
    profiles: ProfileTone[];
  };
  speed: { target_ms: number; latency_ms: Spread; stt_tail_ms: Spread; llm_ms: Spread };
  stability: {
    utterances: number;
    statuses: Count[];
    llm_called: number;
    fallback: number;
    fallback_rate: number | null;
    reasons: Count[];
    provider_failures: number;
    insert_unconfirmed: number;
  };
  cost: {
    providers: {
      provider: string;
      model: string | null;
      utterances: number;
      input_tokens: number;
      output_tokens: number;
      missing_tokens: number;
      price: Price | null;
      cost: number | null;
      currency: string | null;
    }[];
    total: Money[];
  };
  dictionary: { rules: number; top: { match: string; hits: number }[]; unused: string[] };
  daily: Day[];
  by_app_profile: AppProfileRow[];
};

/** 화면의 기간 선택. */
export type RangeChoice = "today" | "7d" | "30d" | "all" | "custom";

export const RANGE_CHOICES: { value: RangeChoice; label: string }[] = [
  { value: "today", label: "오늘" },
  { value: "7d", label: "7일" },
  { value: "30d", label: "30일" },
  { value: "all", label: "전체" },
  { value: "custom", label: "직접 지정" },
];

/** 선택 → 명령 인자. 직접 지정인데 날짜가 비었거나 끝일이 시작일보다 앞이면 `null`(보내지 않는다). */
export function rangeOf(choice: RangeChoice, from: string, to: string): StatsRange | null {
  switch (choice) {
    case "today":
      return { kind: "today" };
    case "7d":
      return { kind: "days", days: 7 };
    case "30d":
      return { kind: "days", days: 30 };
    case "all":
      return { kind: "all" };
    case "custom":
      if (!/^\d{4}-\d{2}-\d{2}$/.test(from) || !/^\d{4}-\d{2}-\d{2}$/.test(to) || to < from) return null;
      return { kind: "custom", from, to };
  }
}

/** `1시간 5분`, `3분 20초`, `12초`. 음수면 앞에 `-`. */
export function durationText(ms: number): string {
  const sign = ms < 0 ? "-" : "";
  const total = Math.floor(Math.abs(ms) / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor(total / 60) % 60;
  const s = total % 60;
  if (h > 0) return `${sign}${h}시간 ${m}분`;
  if (m > 0) return `${sign}${m}분 ${s}초`;
  return `${sign}${s}초`;
}

export function percentText(rate: number | null): string {
  return rate == null ? "–" : `${(rate * 100).toFixed(1)}%`;
}

export function msText(ms: number | null): string {
  if (ms == null) return "–";
  return ms >= 1000 ? `${(ms / 1000).toFixed(2)}초` : `${ms}ms`;
}

export function moneyText(money: Money[]): string {
  if (money.length === 0) return "–";
  return money.map((m) => `${m.amount.toFixed(m.amount < 1 ? 4 : 2)} ${m.currency ?? ""}`.trim()).join(" + ");
}

/** 지난 기간 대비 증감 문구. 지난 기간이 없으면(전체) `null`, 지난 기간이 0 이면 퍼센트 없이 수만. */
export function deltaText(current: number, previous: number | null | undefined, format: (n: number) => string = String): {
  text: string;
  tone: Tone;
} | null {
  if (previous == null) return null;
  const diff = current - previous;
  if (diff === 0) return { text: "지난 기간과 같아요", tone: "info" };
  const sign = diff > 0 ? "+" : "-";
  const amount = format(Math.abs(diff));
  const pct = previous !== 0 ? ` (${sign}${Math.round((Math.abs(diff) / Math.abs(previous)) * 100)}%)` : "";
  return { text: `지난 기간보다 ${sign}${amount}${pct}`, tone: diff > 0 ? "ok" : "warn" };
}

/** 같은 통화끼리 더한 지난 기간 비용(통화가 하나일 때만 비교한다). */
export function singleCurrency(money: Money[]): number | null {
  return money.length === 1 ? money[0].amount : money.length === 0 ? 0 : null;
}

// --- 차트 칸 ------------------------------------------------------------------------------

export type StackSegment = { profile: string | null; y: number; height: number };
export type Bar = { date: string; x: number; width: number; total: number; segments: StackSegment[] };

/** 일별 글자 수 막대(프로필별로 쌓음). 높이는 가장 큰 날을 `height` 에 맞춘다. */
export function stackedBars(days: Day[], width: number, height: number): Bar[] {
  const max = Math.max(1, ...days.map((d) => d.chars));
  const slot = days.length > 0 ? width / days.length : width;
  const barWidth = Math.max(1, slot * 0.7);
  return days.map((day, i) => {
    let top = height;
    const segments = day.by_profile.map((p) => {
      const h = (p.chars / max) * height;
      top -= h;
      return { profile: p.profile_id, y: top, height: h };
    });
    return { date: day.date, x: i * slot + (slot - barWidth) / 2, width: barWidth, total: day.chars, segments };
  });
}

/** 선 하나의 점(`null` 은 끊는다). `max` 가 세로 끝값. */
export function linePath(values: (number | null)[], width: number, height: number, max: number): string {
  const step = values.length > 1 ? width / (values.length - 1) : 0;
  let path = "";
  let open = false;
  values.forEach((v, i) => {
    if (v == null) {
      open = false;
      return;
    }
    const x = values.length > 1 ? i * step : width / 2;
    const y = height - (Math.min(v, max) / (max || 1)) * height;
    path += `${open ? "L" : "M"}${x.toFixed(1)},${y.toFixed(1)} `;
    open = true;
  });
  return path.trim();
}

/** 요일(1=월 … 7=일) × 시간(0–23) 7×24 칸의 횟수. */
export function heatGrid(cells: { weekday: number; hour: number; dictations: number }[]): number[][] {
  const grid = Array.from({ length: 7 }, () => Array.from({ length: 24 }, () => 0));
  for (const c of cells) {
    if (c.weekday >= 1 && c.weekday <= 7 && c.hour >= 0 && c.hour < 24) grid[c.weekday - 1][c.hour] += c.dictations;
  }
  return grid;
}

export const WEEKDAYS = ["월", "화", "수", "목", "금", "토", "일"];

/** 프로필마다 같은 색(막대 쌓기·범례). */
export function profileColor(profile: string | null, profiles: (string | null)[]): string {
  const i = Math.max(0, profiles.indexOf(profile));
  return `var(--chart-${(i % 6) + 1})`;
}

// --- 안내 ---------------------------------------------------------------------------------

/** 말투 변화 안내를 띄울 문턱: 입력한 발화 5건 이상, 말투가 바뀐 비율 20% 이상(판단값). */
export const TONE_HINT_MIN = 5;
export const TONE_HINT_RATE = 0.2;

/** 프로필별 말투 변화(보고서 `quality.profiles`). */
export type ProfileTone = {
  profile_id: string | null;
  dictations: number;
  tone_checked: number;
  tone_changed: number;
  tone_change_rate: number | null;
};

/** 플레이그라운드로 안내할 프로필(프로필이 있는 것만). 많이 바뀐 순. */
export function toneHints(profiles: ProfileTone[]): (ProfileTone & { profile_id: string })[] {
  return profiles
    .filter(
      (p): p is ProfileTone & { profile_id: string } =>
        p.profile_id != null &&
        p.dictations >= TONE_HINT_MIN &&
        p.tone_checked > 0 &&
        p.tone_changed / p.tone_checked >= TONE_HINT_RATE,
    )
    .sort((a, b) => b.tone_changed / b.tone_checked - a.tone_changed / a.tone_checked);
}

/** 그 프로필의 말투 변화 발화를 보는 CLI 명령(플레이그라운드, D-17). */
export function toneCommand(profile: string): string {
  return `talkloft traces list --profile ${shellQuote(profile)} --tone-changed`;
}

function shellQuote(text: string): string {
  return /^[A-Za-z0-9_.-]+$/.test(text) ? text : `'${text.replace(/'/g, `'\\''`)}'`;
}

/** 타이핑 속도를 아직 정하지 않았다(기본값). */
export function typingHint(origin: "default" | "stored"): boolean {
  return origin === "default";
}

// --- 기록 화면 경로 -----------------------------------------------------------------------

/** 빈 칸(`null`)을 경로에 적는 표시. */
const NONE = "-";

/** 「앱·프로필별」 표 한 줄 → 그 앱·프로필의 기록. */
export function historyFilterRoute(app: string | null, profile: string | null): string {
  const seg = (v: string | null) => (v == null ? NONE : encodeURIComponent(v));
  return `${ROUTES.history}/filter/${seg(app)}/${seg(profile)}`;
}

/** `historyFilterRoute` 의 꼬리(`filter/<app>/<profile>`)를 푼다. 아니면 `null`. */
export function parseHistoryFilter(rest: string[]): { app: string | null; profile: string | null } | null {
  if (rest[0] !== "filter" || rest.length < 3) return null;
  const val = (v: string) => (v === NONE ? null : decodeURIComponent(v));
  try {
    return { app: val(rest[1]), profile: val(rest[2]) };
  } catch {
    return null;
  }
}

export function keyText(key: string | null): string {
  return key ?? "(없음)";
}
