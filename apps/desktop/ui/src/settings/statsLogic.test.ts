// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import { ROUTES } from "../bindings.ts";
import { commandErrorText } from "../format.ts";
import { hrefOf, parseRoute } from "./logic.ts";
import {
  type Day,
  deltaText,
  durationText,
  heatGrid,
  historyFilterRoute,
  linePath,
  moneyText,
  msText,
  parseHistoryFilter,
  percentText,
  rangeOf,
  singleCurrency,
  stackedBars,
  toneCommand,
  toneHints,
  typingHint,
} from "./statsLogic.ts";

const day = (date: string, chars: number, by: [string | null, number][] = []): Day => ({
  date,
  dictations: 1,
  chars,
  by_profile: by.map(([profile_id, c]) => ({ profile_id, chars: c })),
  latency_p50_ms: null,
  latency_p90_ms: null,
  correction_rate: null,
  tone_change_rate: null,
  fallback_rate: null,
});

test("range choices become command ranges; a bad custom range is not sent", () => {
  assert.deepEqual(rangeOf("today", "", ""), { kind: "today" });
  assert.deepEqual(rangeOf("7d", "", ""), { kind: "days", days: 7 });
  assert.deepEqual(rangeOf("30d", "", ""), { kind: "days", days: 30 });
  assert.deepEqual(rangeOf("all", "", ""), { kind: "all" });
  assert.deepEqual(rangeOf("custom", "2026-11-01", "2026-11-01"), { kind: "custom", from: "2026-11-01", to: "2026-11-01" });
  assert.equal(rangeOf("custom", "2026-11-02", "2026-11-01"), null);
  assert.equal(rangeOf("custom", "", "2026-11-01"), null);
});

test("durations, percents, milliseconds and money read naturally", () => {
  assert.equal(durationText(3_725_000), "1시간 2분");
  assert.equal(durationText(200_000), "3분 20초");
  assert.equal(durationText(12_400), "12초");
  assert.equal(durationText(-65_000), "-1분 5초");
  assert.equal(percentText(0.1234), "12.3%");
  assert.equal(percentText(null), "–");
  assert.equal(msText(850), "850ms");
  assert.equal(msText(2_150), "2.15초");
  assert.equal(moneyText([{ currency: "USD", amount: 0.12345 }]), "0.1235 USD");
  assert.equal(moneyText([]), "–");
  assert.equal(singleCurrency([]), 0);
  assert.equal(singleCurrency([{ currency: "USD", amount: 2 }, { currency: "KRW", amount: 3 }]), null);
});

test("change against the previous period", () => {
  assert.equal(deltaText(10, null), null, "전체 기간은 비교하지 않는다");
  assert.deepEqual(deltaText(15, 10, (n) => `${n}회`), { text: "지난 기간보다 +5회 (+50%)", tone: "ok" });
  assert.deepEqual(deltaText(5, 10, (n) => `${n}회`), { text: "지난 기간보다 -5회 (-50%)", tone: "warn" });
  assert.deepEqual(deltaText(3, 0), { text: "지난 기간보다 +3", tone: "ok" }, "지난 기간이 0 이면 퍼센트 없이");
  assert.deepEqual(deltaText(7, 7), { text: "지난 기간과 같아요", tone: "info" });
});

test("stacked bars scale to the busiest day and stack profiles bottom up", () => {
  const bars = stackedBars([day("2026-11-01", 100, [["chat", 60], ["code", 40]]), day("2026-11-02", 50, [["chat", 50]])], 200, 100);
  assert.equal(bars.length, 2);
  assert.equal(bars[0].segments[0].y, 40);
  assert.equal(bars[0].segments[0].height, 60);
  assert.equal(bars[0].segments[1].y, 0);
  assert.equal(bars[1].segments[0].height, 50);
  assert.ok(bars[1].x > bars[0].x);
  assert.deepEqual(stackedBars([day("2026-11-01", 0)], 100, 100)[0].segments, [], "빈 날도 칸은 있다");
});

test("lines break at missing days and clamp to the top", () => {
  assert.equal(linePath([0, 50, 100], 100, 100, 100), "M0.0,100.0 L50.0,50.0 L100.0,0.0");
  assert.equal(linePath([10, null, 10], 100, 100, 10), "M0.0,0.0 M100.0,0.0");
  assert.equal(linePath([500], 100, 100, 100), "M50.0,0.0");
});

test("heatmap grid is weekday by hour", () => {
  const grid = heatGrid([
    { weekday: 1, hour: 9, dictations: 3 },
    { weekday: 7, hour: 23, dictations: 1 },
    { weekday: 8, hour: 0, dictations: 9 },
  ]);
  assert.equal(grid.length, 7);
  assert.equal(grid[0][9], 3);
  assert.equal(grid[6][23], 1);
  assert.equal(grid.flat().reduce((a, b) => a + b, 0), 4, "범위 밖 칸은 버린다");
});

test("tone hints need five dictations and a fifth of them changed", () => {
  const hints = toneHints([
    { profile_id: "chat", dictations: 10, tone_checked: 10, tone_changed: 2, tone_change_rate: 0.2 },
    { profile_id: "mail", dictations: 10, tone_checked: 10, tone_changed: 5, tone_change_rate: 0.5 },
    { profile_id: "few", dictations: 4, tone_checked: 4, tone_changed: 4, tone_change_rate: 1 },
    { profile_id: "calm", dictations: 30, tone_checked: 30, tone_changed: 5, tone_change_rate: 0.17 },
    { profile_id: null, dictations: 30, tone_checked: 30, tone_changed: 30, tone_change_rate: 1 },
  ]);
  assert.deepEqual(
    hints.map((h) => h.profile_id),
    ["mail", "chat"],
  );
  assert.equal(toneCommand("chat"), "talkloft traces list --profile chat --tone-changed");
  assert.equal(toneCommand("내 메일"), "talkloft traces list --profile '내 메일' --tone-changed");
});

test("typing speed hint shows until the user sets it", () => {
  assert.equal(typingHint("default"), true);
  assert.equal(typingHint("stored"), false);
});

test("table rows lead to the history of that app and profile", () => {
  const route = historyFilterRoute("com.tinyspeck.slackmacgap", "내 채팅/업무");
  assert.ok(route.startsWith(`${ROUTES.history}/filter/`));
  assert.deepEqual(parseRoute(hrefOf(route)), {
    section: "history",
    filter: { app: "com.tinyspeck.slackmacgap", profile: "내 채팅/업무" },
  });
  assert.deepEqual(parseRoute(hrefOf(historyFilterRoute(null, "chat"))), {
    section: "history",
    filter: { app: null, profile: "chat" },
  });
  assert.deepEqual(parseRoute(hrefOf(ROUTES.history)), { section: "history" });
  assert.deepEqual(parseRoute(hrefOf(ROUTES.stats)), { section: "stats" });
  assert.equal(parseHistoryFilter(["filter", "%E0%A4%A"]), null);
});

test("a bad custom period has its own message", () => {
  assert.match(commandErrorText({ kind: "stats_period" }), /기간/);
});
