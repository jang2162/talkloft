// 선택 옆 단추와 음성 수정의 결과를 두 언어로 그려 본다(`react-dom/server`). 자리와 포커스는 `webkit-check` 가 본다.
import assert from "node:assert/strict";
import { register } from "node:module";
import { test } from "node:test";

register("../test/tsx-hooks.mjs", import.meta.url);

const { createElement } = await import("react");
const { renderToStaticMarkup } = await import("react-dom/server");
const { setLang } = await import("../i18n/index.ts");
const { SelectionBar, VoiceButton } = await import("./SelectionBar.tsx");
const { VoiceApplied, VoiceFailure } = await import("./VoiceResult.tsx");

function render(lang: "ko" | "en", element: unknown): string {
  setLang(lang);
  try {
    return renderToStaticMarkup(element as Parameters<typeof renderToStaticMarkup>[0]);
  } finally {
    setLang("ko");
  }
}

const keys = { edit_all: "cmd+k", edit_selection: "cmd+j", respeak: null, record: [] };
const bar = (llmOff: boolean, place: unknown = { left: 10, top: 20 }) =>
  createElement(SelectionBar, { keys, mac: true, llmOff, place, onStart: () => {} } as never);

test("선택 옆의 단추는 「수정」과 「다시 녹음」 둘이고 정한 키만 보인다", () => {
  const ko = render("ko", bar(false));
  assert.equal(ko.split("<button").length - 1, 2);
  assert.match(ko, />수정 <kbd>⌘J<\/kbd><\/button>/);
  assert.match(ko, />다시 녹음 <\/button>/, "없앤 키는 보이지 않는다");
  assert.match(ko, /left:10px;top:20px/);
  assert.doesNotMatch(ko, /자동|disabled/);
  assert.match(render("ko", bar(false, null)), /visibility:hidden/, "자리를 잴 수 없으면 숨긴다");
  assert.doesNotMatch(render("en", bar(true)), /\p{Script=Hangul}/u);
});

test("llm_off_disables_two_buttons_with_a_reason", () => {
  const [edit, respeak] = render("ko", bar(true)).split("<button").slice(1);
  assert.match(edit, /disabled="" title="이 프로필은 LLM 정리가 꺼져 있어[^"]+"/);
  assert.doesNotMatch(respeak, /disabled|title/);
  const all = createElement(VoiceButton, {
    purpose: "edit_all",
    label: "전체 내용 수정",
    keys: "cmd+k",
    mac: true,
    disabled: true,
    reason: "이유",
    onStart: () => {},
  } as never);
  assert.match(render("ko", all), /disabled="" title="이유"/);
});

test("실패는 알아들은 말과 다시 실행할 목적을, 성공은 목적과 되돌리기를 보인다", () => {
  const note = {
    kind: "voice_failed",
    turn: 1,
    purpose: "edit_all",
    reason: "no_key",
    heard: "마크다운으로 <바꿔>",
    purposes: ["edit_all", "append"],
  };
  const failed = createElement(VoiceFailure, { note, place: null, onRetry: () => {} } as never);
  const ko = render("ko", failed);
  for (const text of ["API 키가 없거나 올바르지 않습니다. 글은 그대로입니다", "마크다운으로 &lt;바꿔&gt;", ">다시 시도<", ">이 말을 커서 위치에 삽입<"]) {
    assert.ok(ko.includes(text), text);
  }
  assert.ok(!ko.includes("floating"));
  const applied = (purpose: string) => createElement(VoiceApplied, { purpose, place: null, onUndo: () => {} } as never);
  assert.match(render("ko", applied("edit_selection")), /적용: 선택영역 수정.*실행 취소/);
  assert.match(render("ko", applied("append")), /적용: 커서 위치에 추가/);
  for (const element of [createElement(VoiceFailure, { note: { ...note, heard: "x" }, place: null, onRetry: () => {} } as never), applied("respeak")]) {
    assert.doesNotMatch(render("en", element), /\p{Script=Hangul}/u);
  }
});
