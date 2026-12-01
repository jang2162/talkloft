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
const { Disclosure, GatewayButton, Integrated } = await import("./Relay.tsx");
const { PipelineModeRow } = await import("./Profiles.tsx");
const { SavedBreakdown } = await import("./Stats.tsx");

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

// D-74 작업 E: 데스크톱 받아쓰기가 통합 처리를 쓴다(음성 트랙 작업, 2026-12-01). 「아직 단계별」 경고는 걷었고 전송 표시는
// 현재형이다 — 그려서 경고가 다시 생기지 않는지와 무엇이 릴레이로 가는지를 본다.
const relayView = {
  relay: { id: "home", base_url: "https://relay.home.ts.net", host: "relay.home.ts.net", in_use: true },
  integrated: true,
  integrated_profiles: [],
  disclosure: {
    relay: "home",
    relay_host: "relay.home.ts.net",
    audio: true,
    dictionary: true,
    style_and_instructions: true,
    selected_text: false,
    upstreams: null,
    cloud_vendors: [],
  },
  gateway_users: [],
  sync_connected: false,
};
const noop = () => undefined;

test("릴레이 화면: 경고 없이 통합 처리 카드와 현재형 전송 표시를 두 언어로", () => {
  const parts = createElement("div", null, [
    createElement(Integrated, { key: "i", view: relayView, onView: noop }),
    createElement(Disclosure, { key: "d", view: relayView, check: null }),
  ]);
  const ko = render("ko", parts);
  assert.ok(ko.includes("켜면 받아쓰기 방식의 발화를 릴레이가 STT부터 정리까지 처리해요."));
  assert.ok(ko.includes("<p>말한 오디오, 사전과 말투·지시문이 릴레이(relay.home.ts.net)로 전송돼요.</p>"), ko);
  assert.doesNotMatch(ko, /아직 단계별|통합 처리를 쓰는|통합 처리를 쓰면/u);
  const en = render("en", parts);
  assert.ok(en.includes("<p>Your spoken audio, the dictionary and style and instructions are sent to the relay (relay.home.ts.net).</p>"), en);
  assert.doesNotMatch(en, /still processes step by step|nothing goes to the relay|With integrated processing,|devices that use/u);
  assert.doesNotMatch(en, /\p{Script=Hangul}/u);
});

test("프로필 「처리 방식」 칸: 경고 없이 이 기기의 릴레이가 처리한다는 힌트", () => {
  const row = createElement(PipelineModeRow, {
    profile: { id: "chat", pipeline: "integrated", pipeline_steps_here: false },
    save: async () => null,
    results: { saved: () => null, note: () => null },
  });
  const ko = render("ko", row);
  assert.ok(ko.includes("통합 처리면 「릴레이」 화면에서 연결한 릴레이가 이 프로필의 받아쓰기를 한 번에 처리해요."));
  assert.doesNotMatch(ko, /아직 단계별|Android/u);
  assert.doesNotMatch(render("en", row), /still processes step by step|Android/u);
});

test("릴레이 주소 쓰기: 처음 그림은 단추이고 덮을 주소가 있어도 누르기 전에는 묻지 않는다", () => {
  const button = createElement(GatewayButton, {
    label: "릴레이 주소 쓰기",
    current: "http://100.64.0.9:8080/v1",
    gateway: "https://relay.home.ts.net/v1",
    write: noop,
  });
  const ko = render("ko", button);
  assert.ok(ko.includes("릴레이 주소 쓰기"));
  assert.ok(!ko.includes("앞 주소는 되돌릴 수 없어요"));
});

test("절약한 시간 설명: 받은 기록이 있으면 뺀 수를 한 줄로, 없으면 숨긴다(D-82)", () => {
  const saved = {
    saved_ms: 60_000,
    typing_ms: 120_000,
    spoken_ms: 50_000,
    wait_ms: 10_000,
    preview_ms: 0,
    typing_cpm: 300,
    formula: "f",
    unmeasured: 2,
  };
  assert.ok(render("ko", createElement(SavedBreakdown, { saved })).includes("다른 기기에서 받은 기록 2건은 이 값에 들지 않아요"));
  assert.ok(render("en", createElement(SavedBreakdown, { saved })).includes("2 dictations received from other devices aren&#x27;t counted here"));
  const none = render("ko", createElement(SavedBreakdown, { saved: { ...saved, unmeasured: 0 } }));
  assert.ok(none.includes("절약한 시간 = f"), "식은 그대로");
  assert.doesNotMatch(none, /다른 기기/);
});
