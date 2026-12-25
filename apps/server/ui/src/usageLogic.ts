// 사용량과 한도의 판단과 문구(순수 함수). 값의 단위는 서버의 것 그대로다(밀리초, 바이트).
import { type Key, lang, t } from "./i18n/index.ts";
import type { Account, LimitKind, Limits, MonthUsage, UpstreamUsage } from "./types.ts";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const MB = 1_000_000;

/** 이만큼 쓰면 한도에 가깝다고 알린다. 판단값이다. */
export const NEAR = 0.8;

const number = (value: number, digits = 0) =>
  new Intl.NumberFormat(lang(), { maximumFractionDigits: digits }).format(value);

/** 쓴 것이 1분이 안 돼도 0으로 보이지 않는다. */
export function durationText(ms: number): string {
  if (ms > 0 && ms < MINUTE) return t("usage.underMinute");
  const minutes = Math.floor(ms / MINUTE);
  const [h, m] = [Math.floor(minutes / 60), minutes % 60];
  if (h === 0) return t("usage.minutes", { m });
  return m === 0 ? t("usage.hours", { h: number(h) }) : t("usage.hoursMinutes", { h: number(h), m });
}

export function bytesText(bytes: number): string {
  if (bytes < MB) return `${number(Math.ceil(bytes / 1000))} KB`;
  return bytes < 1000 * MB ? `${number(bytes / MB, 1)} MB` : `${number(bytes / MB / 1000, 1)} GB`;
}

/** 초기화되는 때를 보는 사람의 시간대로 적는다. 달은 UTC 로 바뀐다. */
export const resetText = (at: number) =>
  new Intl.DateTimeFormat(lang(), { month: "long", day: "numeric", hour: "numeric", minute: "2-digit" }).format(at);

/** 계정 줄에 지금 값을 보일 수 있는 한도. */
export type Metric = "audio_ms" | "tokens" | "storage_bytes" | "devices";
export type Level = "ok" | "near" | "over";

const usedOf = (account: Account): Record<Metric, number> => ({
  audio_ms: account.usage.audio_ms,
  tokens: account.usage.tokens,
  storage_bytes: account.storage_bytes,
  devices: account.devices.length,
});

/** 기기 수는 한도와 같으면 정상이다. 나머지는 같아진 때부터 서버가 거절한다. */
export function levelOf(metric: Metric, used: number, limit: number): Level {
  if (metric === "devices") return used > limit ? "over" : "ok";
  if (used >= limit) return "over";
  return used >= limit * NEAR ? "near" : "ok";
}

export function valueText(metric: Metric, value: number): string {
  if (metric === "audio_ms") return durationText(value);
  if (metric === "storage_bytes") return bytesText(value);
  return metric === "devices" ? t("usage.deviceCount", { count: number(value) }) : number(value);
}

export type Fact = { key: string; text: string; level: Level; badge: string | null };

/** 카드의 둘째 줄. 한도가 없으면 쓴 것만, 있으면 남은 양까지 적는다. 0이고 한도도 없으면 적지 않는다. */
export function usageFacts(account: Account): Fact[] {
  const used = usedOf(account);
  const facts: Fact[] = [];
  const monthly: string[] = [];
  for (const metric of ["audio_ms", "tokens", "storage_bytes", "devices"] as const) {
    const limit = account.limits[metric];
    const value = used[metric];
    const month = metric === "audio_ms" || metric === "tokens";
    const estimated = metric === "tokens" && account.usage.estimated_tokens > 0 ? t("usage.estimated") : "";
    const text = `${t(`usage.${metric}`)} ${valueText(metric, value)}${estimated}`;
    if (limit === undefined) {
      if (value === 0 || metric === "devices") continue;
      if (month) monthly.push(text);
      else facts.push({ key: metric, text, level: "ok", badge: null });
      continue;
    }
    const prefix = month ? `${t("usage.month")} ` : "";
    if (limit === 0 && value === 0) {
      facts.push({ key: metric, text: `${prefix}${t("usage.blocked", { what: t(`usage.${metric}`) })}`, level: "ok", badge: null });
      continue;
    }
    const level = levelOf(metric, value, limit);
    const left = value > 0 && level !== "over" && metric !== "devices" ? t("usage.left", { left: valueText(metric, limit - value) }) : "";
    facts.push({
      key: metric,
      text: `${prefix}${text} / ${valueText(metric, limit)}${left}`,
      level,
      badge:
        level === "over"
          ? t("usage.over")
          : level === "near"
            ? t("usage.near", { percent: Math.floor((value / limit) * 100) })
            : null,
    });
  }
  if (monthly.length > 0)
    facts.unshift({ key: "month", text: `${t("usage.month")} ${monthly.join(", ")}`, level: "ok", badge: null });
  return facts;
}

const RESULT: Record<Metric, Key> = {
  audio_ms: "usage.result.audio_ms",
  tokens: "usage.result.tokens",
  storage_bytes: "usage.result.storage_bytes",
  devices: "usage.result.devices",
};

/** 한도를 넘으면 일어나는 일. 카드와 한도 창이 함께 쓴다. 저장 한도의 문장은 언어마다 `usage.result.storage_bytes` 하나다. */
export const resultText = (metric: Metric, resetsAt: number) => t(RESULT[metric], { when: resetText(resetsAt) });

/** 한도를 넘은 계정에 지금 일어나는 일. 릴레이가 꺼진 계정은 릴레이의 한도를 말하지 않는다. */
export function overLines(account: Account, resetsAt: number): string[] {
  const used = usedOf(account);
  return (["audio_ms", "tokens", "storage_bytes", "devices"] as const)
    .filter((metric) => account.relay_enabled || (metric !== "audio_ms" && metric !== "tokens"))
    .filter((metric) => {
      const limit = account.limits[metric];
      // 0은 막아 둔 것이라 쓴 것이 있을 때만 넘었다고 말한다.
      return limit !== undefined && (limit > 0 || used[metric] > 0) && levelOf(metric, used[metric], limit) === "over";
    })
    .map((metric) => `${t(`usage.exceeded.${metric}`)} ${resultText(metric, resetsAt)}`);
}

/** 한도 창의 칸. `unit` 은 칸의 1이 서버의 값으로 얼마인지다. 명령줄 `account limit` 과 같다. */
export const FIELDS: { kind: LimitKind; unit: number; metric: Metric | null }[] = [
  { kind: "audio_ms", unit: HOUR, metric: "audio_ms" },
  { kind: "tokens", unit: 1, metric: "tokens" },
  { kind: "storage_bytes", unit: MB, metric: "storage_bytes" },
  { kind: "devices", unit: 1, metric: "devices" },
  { kind: "concurrent", unit: 1, metric: null },
  { kind: "requests_per_minute", unit: 1, metric: null },
];

export type LimitInput = Record<LimitKind, string>;

export const inputOf = (limits: Limits): LimitInput =>
  Object.fromEntries(
    FIELDS.map(({ kind, unit }) => [kind, limits[kind] === undefined ? "" : String(limits[kind] / unit)]),
  ) as LimitInput;

/** 빈 칸은 `null`(제한 없음)이다. */
export const limitsBody = (input: LimitInput): Record<LimitKind, number | null> =>
  Object.fromEntries(
    FIELDS.map(({ kind, unit }) => [kind, input[kind].trim() === "" ? null : Number(input[kind]) * unit]),
  ) as Record<LimitKind, number | null>;

/** 칸 아래의 현재 값과, 저장하면 이미 넘는 한도의 경고. */
export function fieldNotes(account: Account, input: LimitInput, resetsAt: number) {
  const used = usedOf(account);
  const limits = limitsBody(input);
  return FIELDS.map(({ kind, metric }) => {
    if (metric === null) return { kind, current: null, warning: null };
    const limit = limits[kind];
    const over = limit !== null && levelOf(metric, used[metric], limit) === "over";
    return {
      kind,
      current: used[metric] > 0 ? t("limits.current", { value: valueText(metric, used[metric]) }) : null,
      warning: over ? `${limit > 0 ? `${t("limits.already")} ` : ""}${resultText(metric, resetsAt)}` : null,
    };
  });
}

/** 기기 하나나 나머지가 이번 달에 쓴 것. 쓴 것이 없으면 `null`. */
export function monthText(used: MonthUsage): string | null {
  const parts = [];
  if (used.audio_ms > 0) parts.push(`${t("usage.audio_ms")} ${durationText(used.audio_ms)}`);
  if (used.tokens > 0)
    parts.push(`${t("usage.tokens")} ${number(used.tokens)}${used.estimated_tokens > 0 ? t("usage.estimated") : ""}`);
  return parts.length > 0 ? `${t("usage.month")} ${parts.join(", ")}` : null;
}

export function upstreamText(row: UpstreamUsage): string {
  const parts = [t("usage.calls", { count: number(row.calls) })];
  if (row.failed_calls > 0) parts.push(t("usage.failed", { count: number(row.failed_calls) }));
  if (row.role === "stt" && row.audio_ms > 0) parts.push(`${t("usage.audio_ms")} ${durationText(row.audio_ms)}`);
  if (row.input_tokens + row.output_tokens > 0)
    parts.push(
      t("usage.inOut", { input: number(row.input_tokens), output: number(row.output_tokens) }) +
        (row.estimated_tokens > 0 ? t("usage.estimated") : ""),
    );
  if (row.unknown_token_calls > 0) parts.push(t("usage.unknown", { count: number(row.unknown_token_calls) }));
  return `${t("usage.month")} ${parts.join(" · ")}`;
}
