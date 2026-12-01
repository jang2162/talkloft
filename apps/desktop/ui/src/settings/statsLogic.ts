import type { StatsRange } from "../bindings.ts";
import type { Tone } from "../format.ts";
import { formatNumber, lookup, t } from "../i18n/index.ts";

// 「통계」 탭의 순수 함수: 보고서 타입, 기간 선택, 증감 문구, 차트 칸·눈금 계산, 품질 타일, 말투 안내.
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
    unmeasured: number;
  };
  pattern: { heatmap: { weekday: number; hour: number; dictations: number }[]; profiles: Share[]; apps: Share[] };
  quality: {
    dictations: number;
    corrected: number;
    correction_rate: number | null;
    preview: number;
    preview_edited: number;
    preview_edit_rate: number | null;
    preview_unmeasured: number;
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
    insert_failed: number;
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
  daily: Day[];
  by_app_profile: AppProfileRow[];
};

/** 화면의 기간 선택. */
export type RangeChoice = "today" | "7d" | "30d" | "all" | "custom";

export function rangeChoices(): { value: RangeChoice; label: string }[] {
  const text = t().stats.ranges;
  return (["today", "7d", "30d", "all", "custom"] as const).map((value) => ({ value, label: text[value] }));
}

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
    case "all":
      return null;
    default:
      return t().stats.previous[choice];
  }
}

/** `1시간 5분`, `3분 20초`, `12초`. 음수면 앞에 `-`. */
export function durationText(ms: number): string {
  const sign = ms < 0 ? "-" : "";
  const total = Math.floor(Math.abs(ms) / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor(total / 60) % 60;
  const s = total % 60;
  const text = t().stats;
  if (h > 0) return text.hoursMinutes(sign, h, m);
  if (m > 0) return text.minutesSeconds(sign, m, s);
  return text.seconds(sign, s);
}

export function percentText(rate: number | null): string {
  return rate == null ? "–" : `${(rate * 100).toFixed(1)}%`;
}

export function msText(ms: number | null): string {
  if (ms == null) return "–";
  return ms >= 1000 ? t().stats.secondsDecimal((ms / 1000).toFixed(2)) : `${ms}ms`;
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
  if (diff === 0) return { text: t().stats.same, tone: "info" };
  const sign = diff > 0 ? "+" : "-";
  const amount = format(Math.abs(diff));
  const pct = previous !== 0 ? ` (${sign}${Math.round((Math.abs(diff) / Math.abs(previous)) * 100)}%)` : "";
  const good = better === "up" ? diff > 0 : diff < 0;
  return { text: t().stats.delta(`${sign}${amount}${pct}`), tone: good ? "ok" : "warn" };
}

/** 같은 통화끼리 더한 지난 기간 비용(통화가 하나일 때만 비교한다). */
export function singleCurrency(money: Money[]): number | null {
  return money.length === 1 ? money[0].amount : money.length === 0 ? 0 : null;
}

// --- 차트 칸 ------------------------------------------------------------------------------

export type StackSegment = { profile: string | null; y: number; height: number };
export type Bar = { date: string; x: number; width: number; total: number; segments: StackSegment[] };

/** 일별 글자 수 막대(프로필별로 쌓음). 높이는 `max`(없으면 가장 큰 날)를 `height` 에 맞춘다 — 눈금이 있으면 그 꼭대기. */
export function stackedBars(days: Day[], width: number, height: number, max = Math.max(1, ...days.map((d) => d.chars))): Bar[] {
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

/**
 * 세로축 눈금: 0 부터 1·2·5×10ⁿ 간격으로 `max` 이상까지(칸 2~3개). `integer` 면 간격이 1 보다 작아지지 않는다(글자 수·횟수·ms).
 * 값이 없으면(0) 꼭대기 1 로 축만 세운다.
 */
export function niceTicks(max: number, integer = true): { top: number; ticks: number[] } {
  if (!(max > 0)) return { top: 1, ticks: [0, 1] };
  const raw = max / 3;
  const exp = 10 ** Math.floor(Math.log10(raw));
  const f = raw / exp;
  let step = (f <= 1 ? 1 : f <= 2 ? 2 : f <= 5 ? 5 : 10) * exp;
  if (integer) step = Math.max(1, step);
  // 부동소수 오차(0.15000000000000002)로 칸이 하나 더 생기지 않게 조금 깎아 올린다.
  const n = Math.max(1, Math.ceil(max / step - 1e-9));
  // 0.05 × 3 이 0.15000000000000002 가 되지 않게 유효숫자로 끊는다(눈금 글자에 그대로 나온다).
  const at = (i: number) => Number((i * step).toPrecision(12));
  return { top: at(n), ticks: Array.from({ length: n + 1 }, (_, i) => at(i)) };
}

/**
 * 비율(0~1) 축의 눈금: % 단위 정수 눈금(1% 아래 간격이 없다). 눈금 글자를 정수 %로 찍으므로, 0.5% 간격을 허용하면
 * 「0% 1% 1% 2%」처럼 글자가 겹치고 눈금 값과 달라진다.
 */
export function rateTicks(max: number): { top: number; ticks: number[] } {
  const percent = niceTicks(max * 100);
  const at = (v: number) => Number((v / 100).toPrecision(12));
  return { top: at(percent.top), ticks: percent.ticks.map(at) };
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
  return lines.length === 0 ? t().stats.charts.noValues : lines.join("; ");
}

/** 요일(1=월 … 7=일) × 시간(0–23) 7×24 칸의 횟수. */
export function heatGrid(cells: { weekday: number; hour: number; dictations: number }[]): number[][] {
  const grid = Array.from({ length: 7 }, () => Array.from({ length: 24 }, () => 0));
  for (const c of cells) {
    if (c.weekday >= 1 && c.weekday <= 7 && c.hour >= 0 && c.hour < 24) grid[c.weekday - 1][c.hour] += c.dictations;
  }
  return grid;
}

/** 요일 이름(월요일부터). */
export function weekdays(): string[] {
  return t().stats.charts.weekdays;
}

/**
 * 막대 차트의 값을 글로(`<desc>`): 날짜마다 글자 수와 프로필별 몫. `role="img"` 안의 `<title>` 은 보조 기술이 읽지 않아
 * 선 차트(`lineDescription`)처럼 값을 따로 싣는다.
 */
export function barsDescription(days: Day[], profileName: (id: string | null) => string): string {
  if (days.length === 0) return t().stats.charts.noValues;
  return days
    .map((d) => {
      const parts = d.by_profile.map((p) => `${profileName(p.profile_id)} ${formatNumber(p.chars)}`);
      return `${t().stats.charts.dayChars(d.date, formatNumber(d.chars))}${parts.length ? t().stats.charts.dayParts(parts.join(", ")) : ""}`;
    })
    .join("; ");
}

/** 히트맵의 값을 글로(`<desc>`): 횟수가 있는 칸만 「월 9시 3회」. */
export function heatDescription(cells: { weekday: number; hour: number; dictations: number }[]): string {
  const lines = cells
    .filter((c) => c.dictations > 0 && c.weekday >= 1 && c.weekday <= 7)
    .map((c) => t().stats.charts.heatLine(weekdays()[c.weekday - 1], c.hour, c.dictations));
  return lines.length === 0 ? t().stats.charts.noValues : lines.join("; ");
}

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

export function typingInvalid(): string {
  return t().stats.typing.invalid;
}

/**
 * 칸을 손대지 않았거나(`draft == null`) 지금 값과 같으면 저장하지 않는다 — 기본값을 사용자 값으로 굳히지 않는다(규칙 6,
 * config.md 「기본 설정」). 1 이상의 정수가 아니면 보내지 않고 칸 옆에 알린다(config.md 「설정 화면: 통계의 타이핑 속도」).
 */
export function typingSubmit(draft: string | null, current: number): TypingSubmit {
  if (draft == null) return { kind: "skip" };
  const text = draft.trim();
  const cpm = Number(text);
  if (text === "" || !Number.isInteger(cpm) || cpm < 1) return { kind: "invalid", message: typingInvalid() };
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

// --- 품질 타일 ----------------------------------------------------------------------------

/** 폴백 사유(`utterance.llm_skipped_reason` 의 `fallback_*`, core `FallbackReason`)를 말로. 모르는 값은 그대로. */
export function fallbackReasonText(key: string): string {
  return lookup(t().stats.quality.reasons, key) ?? key;
}

/**
 * 재는 값이 없어 지표에서 뺀 받은 기록(다른 기기에서 동기화한 발화, D-82)의 안내 한 줄. 0건이면 보이지 않는다(`null`).
 */
export function unmeasuredNote(n: number): string | null {
  return n > 0 ? t().stats.unmeasured(n) : null;
}

export type QualityTile = { key: string; label: string; value: string; detail: string | null; warn: boolean; title: string };

/**
 * 품질 묶음의 지표 타일(stats-dashboard.md 「화면」 품질 추이). 보고서에 지난 기간의 품질 수치가 없어 「나빠짐」을 지난 기간과
 * 견줄 수 없다 — 그래서 실패(정리 실패·붙여넣기 미확인·출력 검사 실패)는 한 건이라도 있으면, 말투 변화는 비율이
 * 플레이그라운드 안내와 같은 문턱(`TONE_HINT_RATE`)을 넘고 기간 전체에서 말투를 본 건수가 `TONE_HINT_MIN` 이상이면 색을
 * 입힌다(작성자 판단). 안내(`toneHints`)는 프로필마다 입력한 발화 수로 세므로 건수 쪽은 같은 값이 아니다. 직접 고침·미리보기
 * 수정은 사용자가 고친 신호라 색을 입히지 않는다.
 */
export function qualityTiles(report: Pick<StatsReport, "quality" | "stability">): QualityTile[] {
  const q = report.quality;
  const st = report.stability;
  const text = t().stats.quality;
  const fallbackReasons = st.reasons
    .filter((r) => r.key.startsWith("fallback_"))
    .map((r) => `${fallbackReasonText(r.key)} ${r.count}`)
    .join(", ");
  return [
    {
      key: "corrected",
      label: text.corrected,
      value: percentText(q.correction_rate),
      detail: null,
      warn: false,
      title: text.correctedTitle(q.dictations, q.corrected),
    },
    {
      key: "preview_edited",
      label: text.previewEdited,
      value: percentText(q.preview_edit_rate),
      detail: unmeasuredNote(q.preview_unmeasured),
      warn: false,
      title: text.previewEditedTitle(q.preview, q.preview_edited),
    },
    {
      key: "tone_changed",
      label: text.toneChanged,
      value: percentText(q.tone_change_rate),
      detail: null,
      warn: q.tone_checked >= TONE_HINT_MIN && q.tone_checked > 0 && q.tone_changed / q.tone_checked >= TONE_HINT_RATE,
      title: text.toneChangedTitle(q.tone_checked, q.tone_changed),
    },
    {
      key: "fallback",
      label: text.fallback,
      value: percentText(st.fallback_rate),
      detail: fallbackReasons || null,
      warn: st.fallback > 0,
      title: text.fallbackTitle(st.llm_called, st.fallback),
    },
    {
      key: "insert_unconfirmed",
      label: text.unconfirmed,
      value: text.unconfirmedValue(st.insert_unconfirmed),
      detail: null,
      warn: st.insert_unconfirmed > 0,
      title: text.unconfirmedTitle,
    },
    {
      key: "insert_failed",
      label: text.insertFailed,
      value: text.insertFailedValue(st.insert_failed),
      detail: null,
      warn: st.insert_failed > 0,
      title: text.insertFailedTitle,
    },
    {
      key: "guard_failed",
      label: text.guardFailed,
      value: percentText(q.guard_fail_rate),
      detail: null,
      warn: q.guard_failed > 0,
      title: text.guardFailedTitle(q.guard_checked, q.guard_failed),
    },
  ];
}

/** 응답 속도 선의 이름. 화면은 쉬운 이름, 정확한 이름은 마우스를 올리면(`title`) 보인다(D-68 「통계」). */
export function speedLabel(kind: "p50" | "p90"): { label: string; title: string } {
  return kind === "p50"
    ? { label: t().stats.charts.p50, title: t().stats.charts.p50Title }
    : { label: t().stats.charts.p90, title: t().stats.charts.p90Title };
}
