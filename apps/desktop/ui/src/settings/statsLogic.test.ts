// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import { ROUTES } from "../bindings.ts";
import { commandErrorText } from "../format.ts";
import { hrefOf, parseRoute } from "./logic.ts";
import {
  afterTypingSave,
  type Day,
  deltaText,
  durationText,
  heatGrid,
  historyFilterRoute,
  latestOnly,
  lineDescription,
  lineFrame,
  linePath,
  linePoints,
  listenForStatsRefresh,
  type Listenable,
  MARK_R,
  moneyText,
  msText,
  parseHistoryFilter,
  percentText,
  previousLabel,
  rangeOf,
  singleCurrency,
  stackedBars,
  toneCommand,
  toneHints,
  TARGET_LABEL_W,
  TYPING_INVALID,
  typingHint,
  typingSubmit,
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
  assert.equal(deltaText(2, 1, String, "down")?.tone, "warn", "비용은 늘면 경고 색");
  assert.equal(deltaText(1, 2, String, "down")?.tone, "ok", "비용은 줄면 좋은 색");
});

test("the previous period is named under the summary", () => {
  assert.match(previousLabel("today") ?? "", /어제 0시부터 어제의 지금 시각까지/);
  assert.match(previousLabel("7d") ?? "", /7일 전의 지금 시각까지/);
  assert.match(previousLabel("custom") ?? "", /바로 앞의 같은 일수/);
  assert.equal(previousLabel("all"), null, "전체는 비교하지 않는다");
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

test("every value gets a visible mark, so a lone point still shows", () => {
  // 점 하나(「오늘」)와 앞뒤가 빈 외딴 점은 경로가 이동(M)만이라 보이지 않는다 — 표식이 있어야 한다.
  assert.deepEqual(linePoints([500], 100, 100, 100), [{ index: 0, x: 50, y: 0, value: 500 }]);
  assert.deepEqual(
    linePoints([10, null, 5], 100, 100, 10).map((p) => [p.index, p.x, p.y]),
    [
      [0, 0, 0],
      [2, 100, 50],
    ],
  );
  assert.deepEqual(linePoints([null, null], 100, 100, 10), []);
});

test("line charts describe their values in text", () => {
  assert.equal(
    lineDescription(
      ["2026-11-01", "2026-11-02"],
      [
        { label: "p50", values: [1200, null] },
        { label: "p90", values: [2000, 900] },
      ],
      (v) => `${v}ms`,
    ),
    "2026-11-01: p50 1200ms, p90 2000ms; 2026-11-02: p90 900ms",
  );
  assert.equal(lineDescription(["2026-11-01"], [{ label: "p50", values: [null] }], String), "값이 없어요");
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

test("typing speed saves only what the user changed", () => {
  // 손대지 않고 포커스를 옮기면 기본값을 굳히지 않는다(규칙 6).
  assert.deepEqual(typingSubmit(null, 300), { kind: "skip" });
  assert.deepEqual(typingSubmit("300", 300), { kind: "skip" }, "지금 값과 같으면 쓰지 않는다");
  assert.deepEqual(typingSubmit(" 420 ", 300), { kind: "save", cpm: 420 });
  assert.deepEqual(typingSubmit("300", 420), { kind: "save", cpm: 300 }, "저장된 값에서 기본값으로 바꾸는 것은 보낸다");
  for (const bad of ["0", "", "-5", "12.5", "abc"]) {
    assert.deepEqual(typingSubmit(bad, 300), { kind: "invalid", message: TYPING_INVALID }, bad);
  }
});

test("only the latest stats request is applied", () => {
  const requests = latestOnly();
  const first = requests.next();
  const second = requests.next();
  assert.equal(requests.isLatest(first), false, "늦게 온 옛 응답은 버린다");
  assert.equal(requests.isLatest(second), true);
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
  // 빈 문자열과 글자 그대로의 `-`·`_` 도 빈 칸(null)과 갈린다.
  for (const [app, profile] of [
    ["", "chat"],
    ["-", "_"],
    ["com.foo-bar_baz", null],
  ] as [string, string | null][]) {
    assert.deepEqual(parseRoute(hrefOf(historyFilterRoute(app, profile))), {
      section: "history",
      filter: { app, profile },
    });
  }
});

test("a bad custom period has its own message", () => {
  assert.match(commandErrorText({ kind: "stats_period" }), /기간/);
});

/** 손으로 울리는 앱 이벤트. */
function fakeEvent() {
  const callbacks = new Set<() => void>();
  const event: Listenable & { fire: () => void; listeners: () => number } = {
    listen: (callback) => {
      callbacks.add(callback);
      return Promise.resolve(() => void callbacks.delete(callback));
    },
    fire: () => callbacks.forEach((c) => c()),
    listeners: () => callbacks.size,
  };
  return event;
}

test("the report is read again when dictation finishes and when settings change elsewhere", async () => {
  const dictationFinished = fakeEvent();
  const configReloaded = fakeEvent();
  let reads = 0;
  const off = listenForStatsRefresh({ dictationFinished, configReloaded }, () => reads++);
  dictationFinished.fire();
  assert.equal(reads, 1);
  // YAML 가져오기·CLI 로 `stats.prices`·`stats.typing_cpm` 을 바꿔도 `config-reloaded` 가 온다.
  configReloaded.fire();
  assert.equal(reads, 2);
  off();
  await Promise.resolve();
  assert.equal(dictationFinished.listeners() + configReloaded.listeners(), 0, "화면을 떠나면 모두 끊는다");
});

test("saving the typing speed reads the report again only when it was saved", () => {
  let reads = 0;
  const read = () => reads++;
  afterTypingSave({ status: "saved" }, read);
  assert.equal(reads, 1);
  afterTypingSave({ status: "rejected" }, read);
  afterTypingSave({ status: "error" }, read);
  assert.equal(reads, 1, "거절·오류면 값이 그대로다");
});

test("line chart marks stay inside the chart and clear of the target label", () => {
  const W = 640;
  const H = 140;
  for (const hasTarget of [true, false]) {
    const frame = lineFrame(W, H, hasTarget);
    // 첫날·마지막 날, 0 과 최댓값 — 네 귀퉁이의 점.
    const points = linePoints([1, null, 0, 1], frame.width, frame.height, 1).map((p) => ({
      x: frame.x + p.x,
      y: frame.y + p.y,
    }));
    for (const p of points) {
      assert.ok(p.x - MARK_R >= 0 && p.x + MARK_R <= W, `x ${p.x} (target ${hasTarget})`);
      assert.ok(p.y - MARK_R >= 0 && p.y + MARK_R <= H, `y ${p.y} (target ${hasTarget})`);
    }
    if (hasTarget) {
      const right = Math.max(...points.map((p) => p.x + MARK_R));
      assert.ok(frame.labelX > right, "라벨은 마지막 점 오른쪽에서 시작한다");
      assert.ok(frame.labelX + TARGET_LABEL_W - MARK_R - 1 <= W, "라벨 자리가 그림 안에 있다");
    }
  }
});
