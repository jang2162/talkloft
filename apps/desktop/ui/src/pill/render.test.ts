// 녹음 알약의 단추를 두 언어로 그려 본다(D-70). 방식은 `settings/render.test.ts` 와 같다 — 처음 그림만 본다.
import assert from "node:assert/strict";
import { register } from "node:module";
import { test } from "node:test";

register("../test/tsx-hooks.mjs", import.meta.url);

const { createElement } = await import("react");
const { renderToStaticMarkup } = await import("react-dom/server");
const { setLang } = await import("../i18n/index.ts");
const { PillActions, PillWaiting } = await import("./Pill.tsx");

const actions = (over = {}) =>
  createElement(PillActions, {
    preview: { kind: "toggle", on: false, keys: "Tab" },
    finishKeys: "↵",
    onTogglePreview: () => {},
    onFinish: () => {},
    ...over,
  });

function render(lang, element) {
  setLang(lang);
  try {
    return renderToStaticMarkup(element);
  } finally {
    setLang("ko");
  }
}

test("알약 단추: 「미리보기」는 켜고 끄는 단추이고 「완료」가 뒤에 온다", () => {
  const off = render("ko", actions());
  assert.match(off, /<button[^>]*aria-pressed="false"[^>]*>미리보기 <kbd>Tab<\/kbd><\/button><button[^>]*>완료 <kbd>↵<\/kbd><\/button>/);
  const on = render("ko", actions({ preview: { kind: "toggle", on: true, keys: "Tab" } }));
  assert.match(on, /<button[^>]*aria-pressed="true"[^>]*>미리보기/);
  const en = render("en", actions());
  assert.match(en, />Preview <kbd>Tab<\/kbd>/);
  assert.match(en, />Done <kbd>↵<\/kbd>/);
});

test("알약 단추: 늘 미리보기면 누를 수 없는 글이고, 다시 말하기면 「완료」만 있다", () => {
  const always = render("ko", actions({ preview: { kind: "always" } }));
  assert.match(always, /<span[^>]*>미리보기로 열립니다<\/span>/);
  assert.equal(always.match(/<button/g)?.length, 1);
  assert.doesNotMatch(always, /aria-pressed/);
  assert.match(render("en", actions({ preview: { kind: "always" } })), /Opens in preview/);
  const respeak = render("ko", actions({ preview: null }));
  assert.equal(respeak.match(/<button/g)?.length, 1);
  assert.match(respeak, /완료/);
});

test("알약 단추: 키가 없으면 키캡이 없고 단추는 그대로 있다", () => {
  const html = render("ko", actions({ preview: { kind: "toggle", on: false, keys: null }, finishKeys: null }));
  assert.doesNotMatch(html, /<kbd/);
  assert.equal(html.match(/<button/g)?.length, 2);
});

test("기다리는 앞 글을 두 언어로 알린다", () => {
  assert.match(render("ko", createElement(PillWaiting)), />이전 글이 확인을 기다립니다</);
  assert.match(render("en", createElement(PillWaiting)), />Earlier text is waiting</);
});
