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

/** 요약 카드 아래에 적는 비교 구간(core `Range::previous` 와 같은 뜻). 전체는 비교하지 않는다. */
export function previousLabel(choice: RangeChoice): string | null {
  switch (choice) {
    case "today":
      return "지난 기간은 어제 0시부터 어제의 지금 시각까지예요.";
    case "7d":
      return "지난 기간은 그 앞 7일, 7일 전의 지금 시각까지예요.";
    case "30d":
      return "지난 기간은 그 앞 30일, 30일 전의 지금 시각까지예요.";
    case "custom":
      return "지난 기간은 바로 앞의 같은 일수예요.";
    case "all":
      return null;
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

/**
 * 지난 기간 대비 증감 문구. 지난 기간이 없으면(전체) `null`, 지난 기간이 0 이면 퍼센트 없이 수만.
 * 지난 기간은 한 기간 앞의 같은 시점까지다(core `Range::previous`). `better` 는 어느 쪽이 좋은 변화인지(비용은 `"down"`).
 */
export function deltaText(
  current: number,
  previous: number | null | undefined,
  format: (n: number) => string = String,
  better: "up" | "down" = "up",
): {
  text: string;
  tone: Tone;
} | null {
  if (previous == null) return null;
  const diff = current - previous;
  if (diff === 0) return { text: "지난 기간과 같아요", tone: "info" };
  const sign = diff > 0 ? "+" : "-";
  const amount = format(Math.abs(diff));
  const pct = previous !== 0 ? ` (${sign}${Math.round((Math.abs(diff) / Math.abs(previous)) * 100)}%)` : "";
  const good = better === "up" ? diff > 0 : diff < 0;
  return { text: `지난 기간보다 ${sign}${amount}${pct}`, tone: good ? "ok" : "warn" };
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

export type LinePoint = { index: number; x: number; y: number; value: number };

/**
 * 선의 점마다 표식(원)을 그릴 자리. 점 하나뿐인 선이나 앞뒤가 빈 외딴 점은 `linePath` 가 이동(`M`)만 남겨 SVG 에
 * 보이지 않으므로, 값이 있는 칸마다 표식을 그린다(값은 표식의 `<title>`).
 */
export function linePoints(values: (number | null)[], width: number, height: number, max: number): LinePoint[] {
  const step = values.length > 1 ? width / (values.length - 1) : 0;
  return values.flatMap((v, i) => {
    if (v == null) return [];
    const x = values.length > 1 ? i * step : width / 2;
    const y = height - (Math.min(v, max) / (max || 1)) * height;
    return [{ index: i, x, y, value: v }];
  });
}

/** 선 차트 점 표식(원)의 반지름. */
export const MARK_R = 3;
/** 목표선 라벨(「목표 2.00초」, 글자 10px) 자리의 너비. */
export const TARGET_LABEL_W = 64;

/** 선 차트에서 선과 표식을 그리는 칸(SVG 좌표). `labelX` 는 목표선 라벨이 시작하는 x 다. */
export type LineFrame = { x: number; y: number; width: number; height: number; labelX: number };

/**
 * 선 차트의 그림 칸. 양 끝·위아래 끝 점의 표식이 SVG 밖으로 반쯤 잘리지 않게 사방에 표식만큼 띄운다. 목표선이 있으면
 * 라벨을 그림 칸 오른쪽 바깥에 둔다 — 칸 안 오른쪽 끝에 두면 마지막 날의 점과 겹친다.
 */
export function lineFrame(width: number, height: number, hasTarget: boolean): LineFrame {
  const pad = MARK_R + 1;
  const right = hasTarget ? TARGET_LABEL_W : pad;
  const plotWidth = width - pad - right;
  return { x: pad, y: pad, width: plotWidth, height: height - 2 * pad, labelX: pad + plotWidth + pad };
}

/** 선 하나의 경로(`null` 은 끊는다). `max` 가 세로 끝값. 외딴 점은 이동만 남아 보이지 않는다 — 표식은 `linePoints`. */
export function linePath(values: (number | null)[], width: number, height: number, max: number): string {
  return linePoints(values, width, height, max)
    .map((p, i, all) => `${i > 0 && all[i - 1].index === p.index - 1 ? "L" : "M"}${p.x.toFixed(1)},${p.y.toFixed(1)}`)
    .join(" ");
}

/** 선 차트의 값을 글로(스크린 리더용 `<desc>`): 날짜마다 계열 값. 값이 없는 날은 뺀다. */
export function lineDescription(
  dates: string[],
  series: { label: string; values: (number | null)[] }[],
  format: (v: number) => string,
): string {
  const lines = dates.flatMap((date, i) => {
    const parts = series.flatMap((s) => {
      const v = s.values[i];
      return v == null ? [] : [`${s.label} ${format(v)}`];
    });
    return parts.length === 0 ? [] : [`${date}: ${parts.join(", ")}`];
  });
  return lines.length === 0 ? "값이 없어요" : lines.join("; ");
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

/** 「내 타이핑 속도」 칸에서 Enter·포커스 이동 때 할 일. */
export type TypingSubmit = { kind: "skip" } | { kind: "save"; cpm: number } | { kind: "invalid"; message: string };

export const TYPING_INVALID = "타이핑 속도는 1 이상의 정수로 적어요(분당 글자 수).";

/**
 * 칸을 손대지 않았거나(`draft == null`) 지금 값과 같으면 저장하지 않는다 — 기본값을 사용자 값으로 굳히지 않는다(규칙 6,
 * config.md 「기본 설정」). 1 이상의 정수가 아니면 보내지 않고 칸 옆에 알린다(config.md 「설정 화면: 통계의 타이핑 속도」).
 */
export function typingSubmit(draft: string | null, current: number): TypingSubmit {
  if (draft == null) return { kind: "skip" };
  const text = draft.trim();
  const cpm = Number(text);
  if (text === "" || !Number.isInteger(cpm) || cpm < 1) return { kind: "invalid", message: TYPING_INVALID };
  if (cpm === current) return { kind: "skip" };
  return { kind: "save", cpm };
}

/** 범위를 빠르게 바꿀 때 늦게 온 옛 응답이 새 결과를 덮지 않게: 요청마다 번호를 받고, 가장 최근 번호만 반영한다. */
export function latestOnly() {
  let latest = 0;
  return {
    next: () => ++latest,
    isLatest: (ticket: number) => ticket === latest,
  };
}

/** 앱 이벤트 하나(`bindings.ts` 의 `events.*`). */
export type Listenable = { listen: (callback: () => void) => Promise<() => void> };

/**
 * 보고서를 다시 읽을 때: 받아쓰기가 끝났을 때와 설정이 바뀌었을 때(`config-reloaded`). 설정 알림은 쓰기 경로(이 화면·
 * YAML 가져오기)와 다른 프로세스(CLI)의 변경 모두에서 오므로, 화면 밖에서 바꾼 `stats.typing_cpm`·`stats.prices` 도
 * 절약 시간·비용에 바로 반영된다. 돌려주는 함수로 모두 끊는다.
 */
export function listenForStatsRefresh(
  sources: { dictationFinished: Listenable; configReloaded: Listenable },
  read: () => void,
): () => void {
  const offs = [sources.dictationFinished.listen(() => read()), sources.configReloaded.listen(() => read())];
  return () => {
    for (const off of offs) void off.then((f) => f());
  };
}

/**
 * 「내 타이핑 속도」 저장·「기본값으로」 결과를 받은 뒤: 저장했으면 보고서를 다시 읽어 절약 시간을 새 속도로 바꾼다.
 * 거절·오류면 값이 그대로라 읽지 않는다. 저장은 `config-reloaded` 도 내지만, 그 알림에 기대지 않고 결과로 직접 읽는다.
 */
export function afterTypingSave(result: { status: string }, read: () => void): void {
  if (result.status === "saved") read();
}

/** 타이핑 속도를 아직 정하지 않았다(기본값). */
export function typingHint(origin: "default" | "stored"): boolean {
  return origin === "default";
}

// --- 기록 화면 경로 -----------------------------------------------------------------------

/** 빈 칸(`null`)을 경로에 적는 표시. */
const NONE = "-";
/** 빈 문자열을 경로에 적는 표시(빈 경로 칸은 `parseRoute` 가 버린다). */
const EMPTY = "_";

/**
 * 「앱·프로필별」 표 한 줄 → 그 앱·프로필의 기록. 값 안의 `-`·`_` 는 이스케이프해 두 표시와 겹치지 않게 한다
 * (`encodeURIComponent` 는 둘을 그대로 둔다).
 */
export function historyFilterRoute(app: string | null, profile: string | null): string {
  const seg = (v: string | null) =>
    v == null ? NONE : v === "" ? EMPTY : encodeURIComponent(v).replace(/-/g, "%2D").replace(/_/g, "%5F");
  return `${ROUTES.history}/filter/${seg(app)}/${seg(profile)}`;
}

/** `historyFilterRoute` 의 꼬리(`filter/<app>/<profile>`)를 푼다. 아니면 `null`. */
export function parseHistoryFilter(rest: string[]): { app: string | null; profile: string | null } | null {
  if (rest[0] !== "filter" || rest.length < 3) return null;
  const val = (v: string) => (v === NONE ? null : v === EMPTY ? "" : decodeURIComponent(v));
  try {
    return { app: val(rest[1]), profile: val(rest[2]) };
  } catch {
    return null;
  }
}

export function keyText(key: string | null): string {
  return key ?? "(없음)";
}
