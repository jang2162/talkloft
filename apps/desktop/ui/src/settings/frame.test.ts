// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import { ROUTES } from "../bindings.ts";
import {
  isChanged,
  contentWidth,
  frameOf,
  navGroups,
  navCountText,
  RELOAD_TOAST_MS,
  recordHotkey,
  reloadToast,
  SAVED_CHECK_MS,
  tabKeyTarget,
} from "./frame.ts";
import { ICONS } from "../iconPaths.ts";
import { hrefOf, parseRoute } from "./logic.ts";

test("내비는 홈 / 받아쓰기 / 활동 / 관리 네 묶음이다", () => {
  assert.deepEqual(
    navGroups().map((g) => [g.title, g.items.map((i) => i.label)]),
    [
      [null, ["홈"]],
      ["받아쓰기", ["기본 설정", "프로필", "사전", "플레이그라운드"]],
      ["활동", ["기록", "통계"]],
      ["관리", ["API 키", "동기화", "릴레이", "가져오기·내보내기", "문제 해결", "정보"]],
    ],
  );
});

test("내비에 설정 도우미가 없다", () => {
  const items = navGroups().flatMap((g) => g.items);
  assert.ok(items.every((i) => i.section !== "onboarding"));
  assert.ok(items.every((i) => i.href !== hrefOf(ROUTES.onboarding)));
});

test("내비 항목의 주소는 ROUTES 에서 오고, 그 주소를 읽으면 같은 절이다", () => {
  for (const item of navGroups().flatMap((g) => g.items)) {
    assert.equal(item.href, hrefOf(ROUTES[item.section]));
    assert.equal(parseRoute(item.href).section, item.section);
  }
});

test("항목마다 아이콘이 있고 서로 다르다", () => {
  const icons = navGroups().flatMap((g) => g.items.map((i) => i.icon));
  assert.equal(new Set(icons).size, icons.length);
  for (const icon of icons) assert.ok(ICONS[icon]?.length, icon);
});

test("주의 수 배지: 값이 없거나 0 이면 숨기고, 100 이상은 99+", () => {
  assert.equal(navCountText(null), null);
  assert.equal(navCountText(undefined), null);
  assert.equal(navCountText(0), null);
  assert.equal(navCountText(2), "2");
  assert.equal(navCountText(99), "99");
  assert.equal(navCountText(100), "99+");
});

test("기록·통계·플레이그라운드는 창 폭, 프로필은 목록 + 640px 편집, 나머지 편집·폼 화면은 640px", () => {
  assert.equal(contentWidth({ section: "history" }), "wide");
  assert.equal(contentWidth({ section: "history", filter: { app: { kind: "is", value: "a" }, profile: { kind: "missing" } } }), "wide");
  assert.equal(contentWidth({ section: "stats" }), "wide");
  assert.equal(contentWidth({ section: "playground" }), "wide");
  assert.equal(contentWidth({ section: "profiles" }), "split");
  assert.equal(contentWidth({ section: "edit", id: "x", source: "fix_last" }), "form");
  assert.equal(contentWidth({ section: "home" }), "form");
  assert.equal(contentWidth({ section: "settings" }), "form");
  assert.equal(contentWidth({ section: "onboarding", step: null }), "form");
});

test("바뀜은 설정 DB에 사용자 값이 있을 때만", () => {
  assert.equal(isChanged("stored"), true);
  assert.equal(isChanged("default"), false);
});

test("설정 반영 토스트: 깨끗한 성공만 저절로 사라진다", () => {
  assert.deepEqual(reloadToast({ applied: true, messages: [], source: "outside" }), {
    tone: "ok",
    text: "변경된 설정을 적용했습니다.",
    details: [],
    sticky: false,
  });
});

test("설정 반영 토스트: 경고가 붙으면 적용했어도 닫을 때까지 남는다", () => {
  const toast = reloadToast({
    applied: true,
    messages: ["config.yaml:3:1: warning: logging.content_debug_until: x"],
    source: "outside",
  });
  assert.ok(toast);
  assert.equal(toast.tone, "warn");
  assert.equal(toast.sticky, true);
  assert.deepEqual(toast.details, ["config.yaml:3:1: warning: logging.content_debug_until: x"]);
});

test("설정 반영 토스트: 적용하지 못했으면 오류로 남는다", () => {
  const toast = reloadToast({ applied: false, messages: ["m"], source: "outside" });
  assert.ok(toast);
  assert.equal(toast.tone, "error");
  assert.equal(toast.sticky, true);
  assert.match(toast.text, /적용하지 않았습니다/);
  assert.equal(reloadToast({ applied: false, messages: [], source: "outside" })?.sticky, true);
});

test("창 안에서 저장한 것은 토스트를 띄우지 않는다(결과는 칸 옆에), 경고·오류여도", () => {
  assert.equal(reloadToast({ applied: true, messages: [], source: "window" }), null);
  assert.equal(reloadToast({ applied: true, messages: ["w"], source: "window" }), null);
  assert.equal(reloadToast({ applied: false, messages: ["e"], source: "window" }), null);
});

test("시간 값: 저장 체크 1.5초, 토스트 4초", () => {
  assert.equal(SAVED_CHECK_MS, 1500);
  assert.equal(RELOAD_TOAST_MS, 4000);
});

test("탭 키보드: 좌우로 옮기고 끝에서 돈다, Home·End 는 처음·끝", () => {
  assert.equal(tabKeyTarget("ArrowRight", 0, 3), 1);
  assert.equal(tabKeyTarget("ArrowRight", 2, 3), 0);
  assert.equal(tabKeyTarget("ArrowLeft", 0, 3), 2);
  assert.equal(tabKeyTarget("ArrowLeft", 2, 3), 1);
  assert.equal(tabKeyTarget("Home", 2, 3), 0);
  assert.equal(tabKeyTarget("End", 0, 3), 2);
  assert.equal(tabKeyTarget("Enter", 1, 3), null);
  assert.equal(tabKeyTarget("ArrowRight", 0, 0), null);
});

test("녹음 단축키: record 칸의 키, 없으면 null", () => {
  assert.equal(
    recordHotkey([
      { action: "cancel", keys: "escape", origin: "default" },
      { action: "record", keys: "right_option", origin: "stored" },
    ]),
    "right_option",
  );
  assert.equal(recordHotkey([{ action: "record", keys: null, origin: "stored" }]), null);
  assert.equal(recordHotkey([]), null);
});

test("설정 도우미는 내비를 숨긴 전용 틀, 나머지는 내비 틀", () => {
  assert.equal(frameOf({ section: "onboarding", step: null }), "wizard");
  assert.equal(frameOf({ section: "onboarding", step: "permissions" }), "wizard");
  assert.equal(frameOf({ section: "home" }), "nav");
  assert.equal(frameOf({ section: "settings" }), "nav");
  assert.equal(frameOf({ section: "edit", id: "x", source: "fix_last" }), "nav");
});
