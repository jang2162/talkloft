// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import { ROUTES } from "../bindings.ts";
import { DEFAULT_COLOR } from "../pill/view.ts";
import {
  attentionChipLabel,
  clockText,
  dayGroups,
  emptyText,
  historyFilter,
  historyFilterRoute,
  historyRowRoute,
  keyChoiceOf,
  keyChoiceValue,
  HISTORY_LIMIT,
  highlighted,
  keyOptions,
  limitText,
  listenForAttentionRefresh,
  parseHistoryFilter,
  profileDot,
  statsToHistoryRoute,
  statusChip,
} from "./historyLogic.ts";
import { hrefOf, parseRoute } from "./logic.ts";

const ANY = { kind: "any" } as const;
const MISSING = { kind: "missing" } as const;
const is = (value: string) => ({ kind: "is", value }) as const;

test("stats table rows lead to the history of that app and profile", () => {
  const route = historyRowRoute("com.tinyspeck.slackmacgap", "내 채팅/업무");
  assert.ok(route.startsWith(`${ROUTES.history}/filter/`));
  assert.deepEqual(parseRoute(hrefOf(route)), {
    section: "history",
    filter: { app: is("com.tinyspeck.slackmacgap"), profile: is("내 채팅/업무") },
  });
  assert.deepEqual(parseRoute(hrefOf(historyRowRoute(null, "chat"))), {
    section: "history",
    filter: { app: MISSING, profile: is("chat") },
  });
  assert.deepEqual(parseRoute(hrefOf(ROUTES.history)), { section: "history" });
  assert.equal(parseHistoryFilter(["filter", "%E0%A4%A", "-"]), null);
  // 빈 문자열과 글자 그대로의 `-`·`_`·`*` 도 표시(빈 칸·빈 문자열·모두)와 갈린다.
  for (const [app, profile] of [
    ["", "chat"],
    ["-", "_"],
    ["*", "com.foo-bar_baz*"],
  ] as [string, string][]) {
    assert.deepEqual(parseRoute(hrefOf(historyRowRoute(app, profile))), {
      section: "history",
      filter: { app: is(app), profile: is(profile) },
    });
  }
});

test("the stats quality link passes only the filters that are set", () => {
  assert.equal(statsToHistoryRoute("", ""), ROUTES.history);
  assert.deepEqual(parseRoute(hrefOf(statsToHistoryRoute("chat", ""))), {
    section: "history",
    filter: { app: ANY, profile: is("chat") },
  });
  assert.deepEqual(parseRoute(hrefOf(statsToHistoryRoute("", "com.slack"))), {
    section: "history",
    filter: { app: is("com.slack"), profile: ANY },
  });
  assert.equal(historyFilterRoute(ANY, ANY), ROUTES.history);
});

test("dropdown values round trip through a select", () => {
  for (const choice of [ANY, MISSING, is(""), is("-"), is("com.slack")]) {
    assert.deepEqual(keyChoiceOf(keyChoiceValue(choice)), choice);
  }
  assert.notEqual(keyChoiceValue(MISSING), keyChoiceValue(is("")));
});

test("dropdown options keep the current pick even when it is not in the list", () => {
  const options = keyOptions([null, "com.slack"], is("com.gone"), (v) => (v == null ? "앱 없음" : v.toUpperCase()), "모든 앱");
  assert.deepEqual(
    options.map((o) => [o.choice, o.label]),
    [
      [ANY, "모든 앱"],
      [MISSING, "앱 없음"],
      [is("com.slack"), "COM.SLACK"],
      [is("com.gone"), "COM.GONE"],
    ],
  );
  assert.equal(keyOptions([], MISSING, () => "없음", "모두").length, 2, "고른 빈 칸도 남긴다");
});

test("rows are grouped by today, yesterday and date", () => {
  const now = new Date(2026, 10, 23, 15, 0).getTime();
  const at = (d: number, h: number, m = 0, y = 2026) => new Date(y, 10, d, h, m).getTime();
  const items = [at(23, 14, 52), at(23, 9, 5), at(22, 18, 3), at(20, 8), at(20, 7), at(3, 1, 0, 2025)].map((ms, i) => ({
    id: String(i),
    created_at_ms: ms,
  }));
  const groups = dayGroups(items, now);
  assert.deepEqual(
    groups.map((g) => [g.title, g.items.map((i) => i.id)]),
    [
      ["오늘", ["0", "1"]],
      ["어제 · 11월 22일", ["2"]],
      ["11월 20일", ["3", "4"]],
      ["2025년 11월 3일", ["5"]],
    ],
  );
  assert.deepEqual(
    dayGroups([{ id: "a", created_at_ms: at(23, 1) }, { id: "b", created_at_ms: null }], now).map((g) => [g.title, g.items.length]),
    [
      ["오늘", 1],
      ["날짜 없음", 1],
    ],
    "시각이 없는 줄도 빠뜨리지 않는다",
  );
  assert.equal(clockText(at(23, 14, 52)), "14:52");
  assert.equal(clockText(at(23, 9, 5)), "09:05");
});

test("only exceptions get a chip, told by colour, icon and words", () => {
  assert.equal(statusChip("inserted", true), null);
  const clip = statusChip("clipboard_only", true);
  assert.deepEqual([clip?.tone, clip?.icon], ["warn", "clip"]);
  assert.match(clip!.text, /클립보드/);
  assert.match(clip!.text, /⌘V/);
  assert.match(statusChip("clipboard_only", false)!.text, /Ctrl\+V/);
  assert.deepEqual([statusChip("insert_unconfirmed", true)?.tone, statusChip("insert_unconfirmed", true)?.icon], ["warn", "alert"]);
  assert.deepEqual([statusChip("failed", true)?.tone, statusChip("failed", true)?.icon], ["error", "alert"]);
  assert.deepEqual(
    [statusChip("insert_failed", true)?.tone, statusChip("insert_failed", true)?.icon, statusChip("insert_failed", true)?.text],
    ["error", "alert", "키보드에서 입력하지 못함"],
  );
  for (const s of ["cancelled", "empty", "something_new"]) {
    const chip = statusChip(s, true);
    assert.equal(chip?.tone, "info", s);
    assert.ok(chip?.text, s);
  }
  // 주의 필요 넷만 줄 바탕에 색이 든다(내비 배지와 같은 넷, store `ATTENTION_STATUSES`).
  assert.deepEqual(
    ["clipboard_only", "insert_unconfirmed", "insert_failed", "failed", "cancelled", "empty"].map(
      (s) => statusChip(s, true)?.attention,
    ),
    [true, true, true, true, false, false],
  );
});

test("the attention chip shows the same count as the nav badge", () => {
  assert.equal(attentionChipLabel(2), "주의 필요 2");
  assert.equal(attentionChipLabel(0), "주의 필요");
  assert.equal(attentionChipLabel(null), "주의 필요");
  assert.equal(attentionChipLabel(1234), "주의 필요 1234", "칩은 줄이지 않는다");
});

test("the search box is trimmed before it is sent", () => {
  assert.deepEqual(historyFilter("  리뷰 ", "attention", ANY, MISSING), {
    search: "리뷰",
    show: "attention",
    app: ANY,
    profile: MISSING,
  });
});

test("an empty list says whether filters hid the rows", () => {
  assert.match(emptyText(historyFilter("", "all", ANY, ANY)).title, /^기록이 없습니다/);
  for (const f of [
    historyFilter("x", "all", ANY, ANY),
    historyFilter("", "corrected", ANY, ANY),
    historyFilter("", "all", MISSING, ANY),
    historyFilter("", "all", ANY, is("chat")),
  ]) {
    const empty = emptyText(f);
    assert.doesNotMatch(empty.title, /^기록이 없습니다/);
    assert.equal(empty.canClear, true);
  }
  assert.equal(emptyText(historyFilter("", "attention", ANY, ANY)).canClear, true);
  assert.match(emptyText(historyFilter("", "attention", ANY, ANY)).title, /주의/);
});

test("the profile dot uses the profile colour, a default, or none", () => {
  const profiles = [
    { id: "chat", name: "채팅", color: "#0f766e" },
    { id: "code", name: null, color: null },
  ];
  assert.deepEqual(profileDot("chat", profiles), { color: "#0f766e", name: "채팅" });
  assert.deepEqual(profileDot("code", profiles), { color: DEFAULT_COLOR, name: "code" });
  assert.deepEqual(profileDot("gone", profiles), { color: null, name: "gone" }, "지운 프로필은 색 없이 id");
  assert.equal(profileDot(null, profiles), null);
});

test("a full page says that only the newest rows are shown", () => {
  assert.equal(limitText(HISTORY_LIMIT - 1), null);
  assert.equal(limitText(0), null);
  assert.match(limitText(HISTORY_LIMIT) ?? "", new RegExp(`최근 ${HISTORY_LIMIT}개`));
});

test("the attention count is read again when dictation ends and when the window comes back", () => {
  const listeners: (() => void)[] = [];
  let unlistened = 0;
  const finished = {
    listen: (cb: () => void) => {
      listeners.push(cb);
      return Promise.resolve(() => void unlistened++);
    },
  };
  const focus: (() => void)[] = [];
  const win = {
    addEventListener: (name: string, cb: () => void) => name === "focus" && focus.push(cb),
    removeEventListener: (name: string, cb: () => void) => {
      if (name === "focus") focus.splice(focus.indexOf(cb), 1);
    },
  };
  let reads = 0;
  const off = listenForAttentionRefresh({ dictationFinished: finished }, win, () => reads++);
  listeners[0]();
  assert.equal(reads, 1, "받아쓰기가 끝나면");
  focus[0]();
  assert.equal(reads, 2, "7일이 지나 빠진 것은 이벤트가 없어 창으로 돌아올 때 다시 센다");
  off();
  assert.equal(focus.length, 0);
  return Promise.resolve().then(() => assert.equal(unlistened, 1));
});

test("only rows still counted as needing attention get the coloured background", () => {
  const now = new Date(2026, 10, 23, 15, 0).getTime();
  const hour = 3_600_000;
  assert.equal(highlighted({ status: "clipboard_only", created_at_ms: now - 167 * hour }, now), true);
  assert.equal(highlighted({ status: "failed", created_at_ms: now - 168 * hour }, now), true, "168시간 경계는 포함(store 와 같다)");
  assert.equal(
    highlighted({ status: "clipboard_only", created_at_ms: now - 169 * hour }, now),
    false,
    "7일이 지나면 칩은 남고 바탕색은 빠진다 — 칩 수와 같게",
  );
  assert.equal(highlighted({ status: "cancelled", created_at_ms: now }, now), false);
  assert.equal(highlighted({ status: "failed", created_at_ms: null }, now), false);
});
