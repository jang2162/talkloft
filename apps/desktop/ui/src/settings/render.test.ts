// 화면 컴포넌트를 두 언어로 그려 본다(D-70). 실제 앱 대신 `react-dom/server` 로 HTML 을 만들어 글자를 본다 — 효과(`useEffect`)는
// 돌지 않으므로 처음 그림만 확인한다. `.tsx` 는 `../test/tsx-hooks.mjs` 가 바꿔 읽는다.
import assert from "node:assert/strict";
import { register } from "node:module";
import { test } from "node:test";

register("../test/tsx-hooks.mjs", import.meta.url);

const { createElement } = await import("react");
const { renderToStaticMarkup } = await import("react-dom/server");
const { setLang } = await import("../i18n/index.ts");
const { Sidebar } = await import("./Settings.tsx");
const { UiLanguageGroup } = await import("./Home.tsx");
const { CleanupTab } = await import("./Cleanup.tsx");
const { Toast } = await import("./ui.tsx");
const { reloadToast } = await import("./frame.ts");

/** 언어를 바꿔 그리고, 끝나면 원문(한국어)으로 되돌린다. */
function render(lang: "ko" | "en", element: unknown): string {
  setLang(lang);
  try {
    return renderToStaticMarkup(element as Parameters<typeof renderToStaticMarkup>[0]);
  } finally {
    setLang("ko");
  }
}

const notReady = { ready: false, todos: [{ item: { kind: "accessibility_missing" }, step: "permissions" }] };

test("내비: 한국어와 영어로 묶음 이름·준비 상태·녹음 단축키를 그린다", () => {
  const sidebar = createElement(Sidebar, { section: "settings", readiness: notReady, attention: 3, recordKeys: "right_option" });
  const ko = render("ko", sidebar);
  for (const text of ["기본 설정", "가져오기·내보내기", "할 일 1개", "녹음", "오른쪽", "주의 필요 3개"]) assert.ok(ko.includes(text), text);
  const en = render("en", sidebar);
  for (const text of ["General", "Import &amp; Export", "1 thing to do", "Record", "Right", "Needs attention: 3"]) {
    assert.ok(en.includes(text), text);
  }
  assert.doesNotMatch(en, /\p{Script=Hangul}/u);
});

test("홈의 화면 언어 칸: 시스템·한국어·English, 언어 이름은 그 언어로 쓴다", () => {
  const group = createElement(UiLanguageGroup, { view: { ui_language: { value: "en", origin: "stored" } }, save: async () => null });
  const ko = render("ko", group);
  for (const text of ["화면 언어", "시스템 언어", "한국어", "English"]) assert.ok(ko.includes(text), text);
  const en = render("en", group);
  for (const text of ["App language", "System", "한국어", "English"]) assert.ok(en.includes(text), text);
  assert.match(en, /aria-checked="true" tabindex="0">English</, "고른 값");
});

test("기본 설정 「정리」 탭을 두 언어로 그린다", () => {
  const llm = {
    method: "api_then_local",
    chain: ["anthropic-fast", "local"],
    profiles: [{ id: "messenger", name: "메신저", cleanup: false, chain: null }],
    api_model: "claude-haiku-5-5",
    api_key: null,
    api_key_env: false,
    local_base_url: null,
    local_loopback: true,
    local_host: null,
    local_model: null,
  };
  const tab = createElement(CleanupTab, { llm, store: async () => null, results: { saved: () => null, note: () => null } });
  const ko = render("ko", tab);
  for (const text of ["정리 방식", "API 먼저, 실패하면 로컬", "받아쓴 텍스트가 Anthropic으로 전송돼요.", "메신저: 정리 안 함"]) {
    assert.ok(ko.includes(text), text);
  }
  const en = render("en", tab);
  for (const text of ["Cleanup method", "API first, local on failure", "sent to Anthropic", "메신저: no cleanup"]) {
    assert.ok(en.includes(text), text);
  }
  // 사용자가 쓴 값(프로필 이름)만 한글로 남는다.
  assert.doesNotMatch(en.replaceAll("메신저", ""), /\p{Script=Hangul}/u);
});

test("창 밖 변경 토스트를 두 언어로", () => {
  const toast = (lang: "ko" | "en") => {
    setLang(lang);
    const value = reloadToast({ applied: true, messages: [], source: "outside" });
    setLang("ko");
    return render(lang, createElement(Toast, { toast: value, onClose: () => undefined }));
  };
  assert.ok(toast("ko").includes("바뀐 설정을 적용했어요."));
  assert.ok(toast("en").includes("Applied the changed settings."));
  assert.ok(toast("en").includes('aria-label="Dismiss"'));
});
