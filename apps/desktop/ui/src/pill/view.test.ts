// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  contrast,
  DEFAULT_COLOR,
  levelBars,
  modelLabel,
  noticeView,
  normalizeColor,
  PILL_BG,
  PILL_FG,
  pillHead,
  pillView,
  selectionView,
  tailText,
} from "./view.ts";
import { setLang } from "../i18n/index.ts";

const profile = (over = {}) => ({
  id: "ai_coding",
  name: "AI 코딩",
  color: DEFAULT_COLOR,
  icon: "⌘",
  source: "app_match",
  ...over,
});

const recordingState = (over = {}) => ({
  state: "recording",
  utterance_id: "01JTEST",
  profile: null,
  started_at_ms: 1,
  selection: null,
  warming: false,
  output: "auto",
  preview_waiting: false,
  keys: { preview: "tab", finish: "enter" },
  ...over,
});

test("녹음: 프로필 이름·색과 고른 방식. 프로필 아이콘은 쓰지 않는다(D-68)", () => {
  const view = pillView(recordingState({ profile: profile(), started_at_ms: 1000 }), "dark", true);
  assert.equal(view.kind, "recording");
  assert.equal(view.startedAt, 1000);
  assert.equal(view.head.name, "AI 코딩");
  assert.equal("icon" in view.head, false);
  assert.equal(view.head.accent, DEFAULT_COLOR);
  assert.deepEqual(view.head.pick, { mark: "앱", label: "현재 앱에 맞춰 선택한 프로필" });
});

test("전용 단축키와 앱 매칭을 다른 표시로, 기본 프로필은 표시 없음", () => {
  assert.equal(pillHead(profile({ source: "hotkey" }), "dark").pick?.mark, "단축키");
  assert.equal(pillHead(profile({ source: "app_match" }), "dark").pick?.mark, "앱");
  assert.equal(pillHead(profile({ source: "default" }), "dark").pick, null);
});

test("프로필이 없거나 색이 없으면 기본값", () => {
  const head = pillHead(null, "light");
  assert.equal(head.name, "받아쓰기");
  assert.equal(head.accent, DEFAULT_COLOR);
  assert.equal(head.pick, null);
  assert.equal(pillHead(profile({ color: null }), "dark").accent, DEFAULT_COLOR);
});

test("#rgb 는 #rrggbb 로 펼치고, 그 밖의 값은 기본 색", () => {
  assert.equal(normalizeColor("#F80"), "#ff8800");
  assert.equal(normalizeColor("#12ab9F"), "#12ab9f");
  assert.equal(normalizeColor("red"), null);
  assert.equal(pillHead(profile({ color: "red" }), "dark").accent, DEFAULT_COLOR);
});

test("프로필 색이 바탕과 대비가 모자라면 이름은 기본 글자색", () => {
  // 짙은 남색은 어두운 알약 위에서 읽히지 않는다. 점 색으로는 그대로 쓴다.
  const dark = pillHead(profile({ color: "#1a237e" }), "dark");
  assert.equal(dark.nameColor, PILL_FG.dark);
  assert.equal(dark.accent, "#1a237e");
  // 기본 색은 어두운 알약에서 글자로는 모자라다(4.5:1 미만).
  const base = pillHead(profile(), "dark");
  assert.equal(base.nameColor, PILL_FG.dark);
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

const processing = (stage, over = {}) => ({ state: "processing", profile: null, stage, stages: 2, ...over });
const cleaning = (llm, loading_model = false) => ({ kind: "cleaning", llm, loading_model });

test("처리 중: 받아쓰기 꼬리는 「받아쓰는 중」, 진행선은 두 단계 중 첫째", () => {
  const view = pillView(processing({ kind: "transcribing" }, { profile: profile({ name: "메신저" }) }), "light", true);
  assert.equal(view.kind, "processing");
  if (view.kind !== "processing") return;
  assert.equal(view.head.name, "메신저");
  assert.equal(view.stage, "받아쓰는 중");
  assert.equal(view.model, null);
  assert.deepEqual(view.progress, { step: 1, steps: 2 });
});

test("처리 중: 정리 단계는 「정리 중 · <모델 표시 이름>」, 진행선은 둘째", () => {
  const view = pillView(
    processing(cleaning({ provider: "anthropic-fast", model: "claude-haiku-5-5" })),
    "light",
    true,
  );
  assert.equal(view.kind, "processing");
  if (view.kind !== "processing") return;
  assert.equal(view.stage, "정리 중");
  assert.equal(view.model, "Claude Haiku");
  assert.deepEqual(view.progress, { step: 2, steps: 2 });
});

test("처리 중: LLM 을 부르지 않는 발화는 모델 없이 「정리 중」", () => {
  const view = pillView(processing(cleaning(null)), "dark", true);
  assert.equal(view.kind === "processing" && view.stage, "정리 중");
  assert.equal(view.kind === "processing" && view.model, null);
  assert.deepEqual(view.kind === "processing" && view.progress, { step: 2, steps: 2 });
});

test("처리 중: 준비 운전을 기다리면 「모델을 올리는 중」과 그 모델(D-60)", () => {
  const view = pillView(processing(cleaning({ provider: "local", model: "gemma4:e4b" }, true)), "light", true);
  assert.equal(view.kind === "processing" && view.stage, "모델 불러오는 중");
  assert.equal(view.kind === "processing" && view.model, "gemma4:e4b");
});

test("진행선: 단계 수가 이상하면 지금 단계를 단계 수 안으로", () => {
  const one = pillView(processing(cleaning(null), { stages: 1 }), "light", true);
  assert.deepEqual(one.kind === "processing" && one.progress, { step: 1, steps: 1 });
  const none = pillView(processing({ kind: "transcribing" }, { stages: 0 }), "light", true);
  assert.deepEqual(none.kind === "processing" && none.progress, { step: 1, steps: 1 });
});

test("모델 표시 이름: 알려진 계열은 사람이 읽는 이름, 나머지는 모델 이름 그대로", () => {
  const label = (model, provider = "p") => modelLabel({ provider, model });
  assert.equal(label("claude-haiku-5-5"), "Claude Haiku");
  assert.equal(label("claude-sonnet-4-5-20250929"), "Claude Sonnet");
  assert.equal(label("claude-3-5-haiku-latest"), "Claude Haiku");
  assert.equal(label("claude-instant"), "Claude");
  assert.equal(label("gpt-4o-mini"), "GPT-4o mini");
  assert.equal(label("gpt-4.1-nano-2025-04-14"), "GPT-4.1 nano");
  assert.equal(label("gemini-2.5-flash-lite"), "Gemini 2.5 Flash Lite");
  assert.equal(label("gemma4:e4b"), "gemma4:e4b");
  assert.equal(label("/Users/me/models/qwen2.5-3b-instruct-q4_k_m.gguf"), "qwen2.5-3b-instruct-q4_k_m");
  // 모델을 모르거나 자리표시자면 제공자 이름.
  assert.equal(label(null, "anthropic-fast"), "anthropic-fast");
  assert.equal(label("  ", "local"), "local");
  assert.equal(label("<빠른 소형 등급 모델>", "openai-fast"), "openai-fast");
  assert.equal(modelLabel(null), null);
});

test("알림: 아이콘·문구·색, 앞 발화 표시. 클립보드에 남겼으면 붙여넣기 키 힌트", () => {
  const view = pillView(
    { state: "notice", notice: { kind: "clipboard_only", reason: "focus_changed" }, earlier: true },
    "dark",
    true,
  );
  assert.deepEqual(view, {
    kind: "notice",
    icon: "clip",
    text: "이전 받아쓰기: 앱이 바뀌어 클립보드에만 복사했습니다",
    hint: { keys: "⌘V", text: "로 붙여넣기" },
    tone: "warn",
    earlier: true,
  });
  assert.deepEqual(
    noticeView({ kind: "clipboard_only", reason: "paste_failed" }, false, false).hint,
    { keys: "Ctrl+V", text: "로 붙여넣기" },
  );
  assert.deepEqual(pillView({ state: "hidden" }, "dark", true), { kind: "hidden" });
});

test("알림: 오류는 경고 아이콘, 녹음할 수 없으면 할 일을 볼 곳, 할 일이 없으면 힌트 없음", () => {
  const failed = noticeView({ kind: "transcription_failed" }, false, true);
  assert.equal(failed.icon, "alert");
  assert.equal(failed.tone, "error");
  assert.equal(failed.hint, null);
  const notReady = noticeView({ kind: "not_ready", reason: { kind: "microphone_denied" } }, false, true);
  assert.equal(notReady.icon, "alert");
  assert.deepEqual(notReady.hint, { keys: null, text: "메뉴 막대 아이콘에서 할 일을 확인하세요" });
  assert.deepEqual(noticeView({ kind: "not_ready", reason: { kind: "microphone_denied" } }, false, false).hint, {
    keys: null,
    text: "트레이 아이콘에서 할 일을 확인하세요",
  });
  const info = noticeView({ kind: "nothing_heard" }, false, true);
  assert.equal(info.icon, "info");
  assert.equal(info.hint, null);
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
    recordingState({ selection: { chars: 1200, shared_with: null } }),
    "dark",
    true,
  );
  assert.equal(view.kind, "recording");
  assert.deepEqual(view.selection, {
    icon: "copy",
    mark: "1,200자",
    label: "선택 텍스트 1,200자 포함. Backspace로 이번 받아쓰기에서 제외",
    notice: null,
  });
  const none = pillView(recordingState(), "dark", true);
  assert.equal(none.kind === "recording" && none.selection, null);
});

test("처음 API 제공자에게 보낼 때만 알림을 붙인다", () => {
  assert.equal(
    selectionView({ chars: 12, shared_with: "anthropic-fast" })?.notice,
    "선택 텍스트를 anthropic-fast에 보내 정리합니다 · Backspace로 제외",
  );
  assert.equal(selectionView({ chars: 12, shared_with: " " })?.notice, null);
  assert.equal(selectionView(undefined), null);
});

test("명령 방식 녹음의 선택 표시는 고칠 대상이고 Backspace 를 말하지 않는다", () => {
  const view = selectionView({ chars: 1200, shared_with: null, command: true });
  // 아이콘이 다르고(연필), 글자도 고칠 대상임을 밝힌다. 프로필 표시(「앱」「단축키」)와는 칩 모양으로 나뉜다.
  assert.equal(view?.icon, "pen");
  assert.equal(view?.mark, "수정할 1,200자");
  assert.doesNotMatch(view?.label ?? "", /Backspace/);
  assert.equal(
    selectionView({ chars: 12, shared_with: "anthropic-fast", command: true })?.notice,
    "선택 텍스트를 anthropic-fast에 보내 수정합니다",
  );
});

/** 화면 언어를 `lang` 으로 두고 `body` 를 돈 뒤 원문(한국어)으로 되돌린다. */
function inLang(lang, body) {
  setLang(lang);
  try {
    body();
  } finally {
    setLang("ko");
  }
}

test("기본 프로필 이름 그대로면 화면 언어의 이름, 고친 이름이면 저장된 이름이다(D-70)", () => {
  const messenger = profile({ id: "messenger", name: "메신저", name_is_default: true });
  const renamed = profile({ id: "messenger", name: "메신저", name_is_default: false });
  assert.equal(pillHead(messenger, "dark").name, "메신저");
  inLang("en", () => {
    assert.equal(pillHead(messenger, "dark").name, "Messenger");
    assert.equal(pillHead(renamed, "dark").name, "메신저");
    assert.equal(pillHead(null, "dark").name, "Dictation");
  });
});

test("영어 화면: 단계·고른 방식·선택 칩·알림과 힌트", () => {
  inLang("en", () => {
    const processing = pillView(
      { state: "processing", profile: profile(), stage: { kind: "cleaning", llm: null, loading_model: true }, stages: 2 },
      "dark",
      true,
    );
    assert.equal(processing.stage, "Loading model");
    assert.deepEqual(processing.head.pick, { mark: "App", label: "Profile chosen for the current app" });
    assert.equal(selectionView({ chars: 1234, shared_with: null, command: false })?.mark, "1,234");
    assert.equal(selectionView({ chars: 1234, shared_with: null, command: true })?.mark, "1,234");
    assert.equal(selectionView({ chars: 1, shared_with: null, command: true })?.label, "Rewrites the 1 character of selected text as you say");
    assert.equal(selectionView({ chars: 1, shared_with: "Anthropic", command: true })?.notice, "Sends the selection to Anthropic to rewrite it");
    const clip = noticeView({ kind: "clipboard_only", reason: "focus_unknown" }, true, true);
    assert.equal(clip.text, "Previous dictation: No app to paste into, so it's on the clipboard only");
    assert.deepEqual(clip.hint, { keys: "⌘V", text: "to paste" });
    const notReady = noticeView({ kind: "not_ready", reason: { kind: "model_missing", model: "qwen3-asr" } }, false, false);
    assert.equal(notReady.text, "Can't record: The speech recognition model (qwen3-asr) isn't downloaded");
    assert.equal(notReady.hint?.text, "See the to-dos in the tray icon");
  });
});

test("통합 처리(D-74): 녹음 중 warming, 릴레이 단계와 그 준비 운전, 진행선은 첫째", () => {
  const recording = pillView(
    recordingState({ profile: profile(), warming: true }),
    "dark",
    true,
  );
  assert.equal(recording.kind === "recording" && recording.warming, true);
  const relay = pillView(processing({ kind: "relay", loading_model: false }), "light", true);
  assert.equal(relay.kind === "processing" && relay.stage, "릴레이에서 처리 중");
  assert.equal(relay.kind === "processing" && relay.model, null);
  assert.deepEqual(relay.kind === "processing" && relay.progress, { step: 1, steps: 2 });
  const loading = pillView(processing({ kind: "relay", loading_model: true }), "light", true);
  assert.equal(loading.kind === "processing" && loading.stage, "모델 불러오는 중");
});

test("릴레이 한도 알림: 무엇의 한도인지와 풀리는 날(ko/en)", () => {
  const at = new Date(2027, 0, 1, 9).getTime() / 1000;
  const inserted = noticeView({ kind: "limit_exceeded", limit: "audio", outcome: "inserted", resets_at: at }, false, true);
  assert.equal(inserted.text, "이번 달 음성 한도를 초과해 릴레이 없이 처리했습니다");
  assert.deepEqual(inserted.hint, { keys: null, text: "1월 1일부터 다시 사용할 수 있습니다" });
  assert.equal(inserted.tone, "warn");
  const failed = noticeView({ kind: "limit_exceeded", limit: "audio", outcome: "not_transcribed", resets_at: null }, false, true);
  assert.equal(failed.text, "받아쓰지 못했습니다. 이번 달 릴레이의 음성 한도를 초과했습니다");
  assert.equal(failed.hint, null);
  assert.equal(failed.tone, "error");
  inLang("en", () => {
    const rewrite = noticeView({ kind: "limit_exceeded", limit: "tokens", outcome: "not_rewritten", resets_at: at }, false, true);
    assert.equal(rewrite.text, "Couldn't rewrite the selection. This month's cleanup limit on the relay is used up");
    assert.deepEqual(rewrite.hint, { keys: null, text: "Available again from January 1" });
  });
});

test("릴레이 폴백 알림: 들어갔으면 경고, 받아쓰지 못했으면 오류, 사유마다 앞말(ko/en)", () => {
  const inserted = noticeView({ kind: "relay_fallback", reason: "unavailable", inserted: true }, false, true);
  assert.equal(inserted.text, "릴레이에 연결되지 않아 이 기기에서 처리했습니다");
  assert.equal(inserted.tone, "warn");
  assert.equal(inserted.icon, "alert");
  assert.equal(inserted.hint, null);
  const failed = noticeView({ kind: "relay_fallback", reason: "auth", inserted: false }, false, true);
  assert.equal(failed.text, "릴레이가 토큰을 거절해 이 기기에서 처리했지만 받아쓰지 못했습니다");
  assert.equal(failed.tone, "error");
  assert.equal(
    noticeView({ kind: "relay_fallback", reason: "timeout", inserted: true }, true, true).text,
    "이전 받아쓰기: 릴레이가 제때 응답하지 않아 이 기기에서 처리했습니다",
  );
  inLang("en", () => {
    assert.equal(
      noticeView({ kind: "relay_fallback", reason: "invalid_output", inserted: true }, false, true).text,
      "The relay's reply didn't fit, so this device processed it",
    );
    assert.equal(
      noticeView({ kind: "relay_fallback", reason: "unavailable", inserted: false }, false, true).text,
      "Couldn't reach the relay, and this device couldn't transcribe it either",
    );
    const relay = pillView(processing({ kind: "relay", loading_model: false }), "dark", true);
    assert.equal(relay.kind === "processing" && relay.stage, "Processing on the relay");
  });
});

test("통합 처리 녹음의 첫 공유 안내: 정리 때가 아니라 받아쓰는 동안 릴레이로, Backspace 는 결과에서(ko/en)", () => {
  const relay = { chars: 12, shared_with: "home", command: false, relay: true };
  assert.equal(selectionView(relay)?.notice, "선택 텍스트를 릴레이(home)에 보냅니다 · Backspace로 결과에서 제외");
  assert.equal(
    selectionView({ ...relay, relay: false })?.notice,
    "선택 텍스트를 home에 보내 정리합니다 · Backspace로 제외",
  );
  assert.equal(selectionView({ ...relay, shared_with: null })?.notice, null);
  inLang("en", () => {
    assert.equal(
      selectionView(relay)?.notice,
      "Sends the selection to the relay (home) as you speak · Backspace drops it from the result",
    );
  });
});

test("녹음: 「미리보기」는 바로 입력이면 꺼진 단추, 이번만이면 켜진 단추, 늘 미리보기면 글, 다시 말하기면 없다", () => {
  const preview = (output) => {
    const view = pillView(recordingState({ output }), "dark", true);
    return view.kind === "recording" && view.preview;
  };
  assert.deepEqual(preview("auto"), { kind: "toggle", on: false, keys: "Tab" });
  assert.deepEqual(preview("this_time"), { kind: "toggle", on: true, keys: "Tab" });
  assert.deepEqual(preview("always"), { kind: "always" });
  assert.equal(preview(null), null);
});

test("녹음: 단추 옆 키는 설정의 키이고 없으면 비운다. 수정 키 없는 Enter 만 ↵ 로 줄인다", () => {
  const keys = (preview, finish, mac = true) => {
    const view = pillView(recordingState({ keys: { preview, finish } }), "dark", mac);
    if (view.kind !== "recording" || view.preview?.kind !== "toggle") throw new Error("no toggle");
    return [view.preview.keys, view.finishKeys];
  };
  assert.deepEqual(keys("tab", "enter"), ["Tab", "↵"]);
  assert.deepEqual(keys("tab", "enter", false), ["Tab", "↵"]);
  assert.deepEqual(keys("f5", "cmd+enter"), ["f5", "⌘ Command + Return"]);
  assert.deepEqual(keys(null, null), [null, null]);
});

test("녹음: 단추가 명령에 실을 발화 ID 를 그대로 넘긴다", () => {
  const view = pillView(recordingState(), "dark", true);
  assert.equal(view.kind === "recording" && view.utteranceId, "01JTEST");
});

test("기다리는 앞 글: 녹음 중에만 알리고, 기다리는 글이 없으면 보이지 않는다", () => {
  const waiting = pillView(recordingState({ preview_waiting: true }), "light", true);
  assert.equal(waiting.kind === "recording" && waiting.previewWaiting, true);
  const none = pillView(recordingState(), "light", true);
  assert.equal(none.kind === "recording" && none.previewWaiting, false);
});
