// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  contrast,
  DEFAULT_COLOR,
  levelBars,
  normalizeColor,
  PILL_BG,
  PILL_FG,
  pillHead,
  pillView,
  selectionView,
  tailText,
} from "./view.ts";

const profile = (over = {}) => ({
  id: "ai_coding",
  name: "AI 코딩",
  color: "#7c5cff",
  icon: "⌘",
  source: "app_match",
  ...over,
});

test("녹음: 프로필 이름·아이콘·색과 고른 방식", () => {
  const view = pillView({ state: "recording", profile: profile(), started_at_ms: 1000 }, "dark");
  assert.equal(view.kind, "recording");
  assert.equal(view.startedAt, 1000);
  assert.equal(view.head.name, "AI 코딩");
  assert.equal(view.head.icon, "⌘");
  assert.equal(view.head.accent, "#7c5cff");
  assert.deepEqual(view.head.pick, { mark: "앱", label: "지금 앱에 맞춰 고른 프로필" });
});

test("전용 단축키와 앱 매칭을 다른 표시로, 기본 프로필은 표시 없음", () => {
  assert.equal(pillHead(profile({ source: "hotkey" }), "dark").pick?.mark, "단축키");
  assert.equal(pillHead(profile({ source: "app_match" }), "dark").pick?.mark, "앱");
  assert.equal(pillHead(profile({ source: "default" }), "dark").pick, null);
});

test("프로필이 없거나 색·아이콘이 없으면 기본값", () => {
  const head = pillHead(null, "light");
  assert.equal(head.name, "받아쓰기");
  assert.equal(head.icon, null);
  assert.equal(head.accent, DEFAULT_COLOR);
  assert.equal(head.pick, null);
  assert.equal(pillHead(profile({ color: null, icon: " " }), "dark").icon, null);
});

test("#rgb 는 #rrggbb 로 펼치고, 그 밖의 값은 기본 색", () => {
  assert.equal(normalizeColor("#F80"), "#ff8800");
  assert.equal(normalizeColor("#12ab9F"), "#12ab9f");
  assert.equal(normalizeColor("red"), null);
  assert.equal(pillHead(profile({ color: "red" }), "dark").accent, DEFAULT_COLOR);
});

test("프로필 색이 바탕과 대비가 모자라면 이름은 기본 글자색", () => {
  // 짙은 남색은 어두운 알약 위에서 읽히지 않는다. 점·막대 색으로는 그대로 쓴다.
  const dark = pillHead(profile({ color: "#1a237e" }), "dark");
  assert.equal(dark.nameColor, PILL_FG.dark);
  assert.equal(dark.accent, "#1a237e");
  assert.equal(dark.barColor, PILL_FG.dark);
  // 기본 보라는 어두운 알약에서 막대로는 보이지만(3:1 이상) 글자로는 모자라다(4.5:1 미만).
  const purple = pillHead(profile(), "dark");
  assert.equal(purple.barColor, DEFAULT_COLOR);
  assert.equal(purple.nameColor, PILL_FG.dark);
  assert.equal(pillHead(profile({ color: "#1a237e" }), "light").nameColor, "#1a237e");
  // 노랑은 밝은 알약 위에서 읽히지 않는다.
  assert.equal(pillHead(profile({ color: "#ffeb3b" }), "light").nameColor, PILL_FG.light);
  for (const theme of ["light", "dark"]) {
    assert.ok(contrast(PILL_FG[theme], PILL_BG[theme]) >= 4.5, theme);
  }
});

test("대비 계산은 WCAG 값과 맞는다", () => {
  assert.equal(Math.round(contrast("#000000", "#ffffff") * 10) / 10, 21);
  assert.equal(contrast("#777777", "#777777"), 1);
});

test("처리 중: 이름과 지금 정리를 맡은 LLM 제공자", () => {
  const view = pillView(
    { state: "processing", profile: profile({ name: "메신저" }), llm_provider: "anthropic-fast", loading_model: false },
    "light",
  );
  assert.equal(view.kind, "processing");
  if (view.kind !== "processing") return;
  assert.equal(view.head.name, "메신저");
  assert.equal(view.llmProvider, "anthropic-fast");
  assert.equal(view.working, "정리 중");
});

test("처리 중: 준비 운전을 기다리면 「모델을 올리는 중」과 그 제공자(D-60)", () => {
  const view = pillView({ state: "processing", profile: null, llm_provider: "local", loading_model: true }, "light");
  assert.equal(view.kind, "processing");
  if (view.kind !== "processing") return;
  assert.equal(view.working, "모델을 올리는 중");
  assert.equal(view.llmProvider, "local");
});

test("처리 중: LLM 을 부르기 전과 부르지 않는 발화는 제공자가 없다", () => {
  for (const llm_provider of [null, "", "  "]) {
    const view = pillView({ state: "processing", profile: null, llm_provider, loading_model: false }, "dark");
    assert.equal(view.kind, "processing");
    if (view.kind !== "processing") return;
    assert.equal(view.head.name, "받아쓰기");
    assert.equal(view.llmProvider, null, JSON.stringify(llm_provider));
  }
});

test("알림: 문구·색, 앞 발화 표시", () => {
  const view = pillView(
    { state: "notice", notice: { kind: "clipboard_only", reason: "focus_changed" }, earlier: true },
    "dark",
  );
  assert.deepEqual(view, {
    kind: "notice",
    text: "앞 받아쓰기: 다른 앱으로 옮겨 가서 클립보드에만 남겼어요",
    tone: "warn",
    earlier: true,
  });
  assert.deepEqual(pillView({ state: "hidden" }, "dark"), { kind: "hidden" });
});

test("조각 텍스트는 한 줄로, 넘치면 앞을 자른다", () => {
  assert.equal(tailText("  깃헙에\n올렸어  "), "깃헙에 올렸어");
  assert.equal(tailText("가나다라마바", 3), "…라마바");
  assert.equal(tailText("가나다", 3), "가나다");
  assert.equal(tailText(null), "");
  // 글자 단위로 자른다(이모지를 반으로 가르지 않는다).
  assert.equal(tailText("a😀b", 2), "…😀b");
});

test("음량 막대는 개수만큼, 바닥과 천장 안에서", () => {
  assert.deepEqual(levelBars([0, 1, 0.25, 4, -1], 6), [12, 100, 50, 100, 12, 12]);
});

test("녹음: 선택 텍스트를 넣었으면 글자 수를, 뺐거나 없으면 아무것도", () => {
  const view = pillView(
    { state: "recording", profile: null, started_at_ms: 1, selection: { chars: 1200, shared_with: null } },
    "dark",
  );
  assert.equal(view.kind, "recording");
  assert.deepEqual(view.selection, {
    mark: "선택 1,200자",
    label: "선택 텍스트 1,200자 포함 — Backspace 로 이번 발화에서 빼요",
    notice: null,
  });
  const none = pillView({ state: "recording", profile: null, started_at_ms: 1, selection: null }, "dark");
  assert.equal(none.kind === "recording" && none.selection, null);
});

test("처음 API 제공자에게 보낼 때만 알림을 붙인다", () => {
  assert.equal(
    selectionView({ chars: 12, shared_with: "anthropic-fast" })?.notice,
    "선택 텍스트를 정리할 때 anthropic-fast에 보내요 · Backspace 로 빼기",
  );
  assert.equal(selectionView({ chars: 12, shared_with: " " })?.notice, null);
  assert.equal(selectionView(undefined), null);
});

test("명령 방식 녹음의 선택 표시는 고칠 대상이고 Backspace 를 말하지 않는다", () => {
  const view = selectionView({ chars: 1200, shared_with: null, command: true });
  assert.equal(view?.mark, "고칠 선택 1,200자");
  assert.doesNotMatch(view?.label ?? "", /Backspace/);
  assert.equal(
    selectionView({ chars: 12, shared_with: "anthropic-fast", command: true })?.notice,
    "선택 텍스트를 고칠 때 anthropic-fast에 보내요",
  );
});
