// 화면 컴포넌트를 `react-dom/server` 로 그려 글자를 본다(데스크톱 `settings/render.test.ts` 와 같은 방식). 효과는 돌지
// 않으므로 받은 값으로 그리는 컴포넌트를 본다. `.tsx` 는 `test/tsx-hooks.mjs` 가 바꿔 읽는다.
import assert from "node:assert/strict";
import { register } from "node:module";
import { test } from "node:test";
import type { Overview } from "./types.ts";

register("./test/tsx-hooks.mjs", import.meta.url);

const { createElement } = await import("react");
const { renderToStaticMarkup } = await import("react-dom/server");
const { setLang, t } = await import("./i18n/index.ts");
const { OverviewView } = await import("./Overview.tsx");
const { Login } = await import("./Login.tsx");

function render(lang: "ko" | "en", element: unknown): string {
  setLang(lang);
  try {
    return renderToStaticMarkup(element as Parameters<typeof renderToStaticMarkup>[0]);
  } finally {
    setLang("ko");
  }
}

const data: Overview = {
  version: "9.8.7",
  roles: { sync: true, relay: true },
  public_url: "https://talk.example",
  accounts: 1234,
  devices: 5,
  relay: { state: "ready", problems: [], configured: 2, running: 1 },
};

const overview = (props: { data?: Overview | null; busy?: boolean; failed?: string | null }) =>
  createElement(OverviewView, { data, busy: false, failed: null, onRefresh: () => {}, ...props });

test("개요: 값과 무엇의 수인지를 보인다", () => {
  const ko = render("ko", overview({}));
  for (const text of ["버전", "9.8.7", "https://talk.example", "1,234", "추론 서버: 설정 2개, 동작 1개", "정상"])
    assert.ok(ko.includes(text), text);
  const en = render("en", overview({}));
  for (const text of ["Version", "Inference servers: configured 2, running 1", "Ready"])
    assert.ok(en.includes(text), text);
});

test("개요: 설정 오류면 안내와 서버의 까닭을 보인다", () => {
  const problems = ["relay.yaml:2:1: error: <bad>"];
  const html = render(
    "ko",
    overview({ data: { ...data, relay: { state: "invalid", problems, configured: 0, running: 0 } } }),
  );
  assert.ok(html.includes("설정 오류"));
  assert.ok(html.includes(t("relay.hint.invalid")));
  assert.ok(html.includes("relay.yaml:2:1: error: &lt;bad&gt;"));
  assert.ok(html.indexOf(t("relay.hint.invalid")) < html.indexOf("relay.yaml:2:1"));
});

test("개요: 꺼진 역할은 꺼졌다고 보이고 릴레이 상태도 함께 보인다", () => {
  const off = {
    ...data,
    roles: { sync: true, relay: false },
    relay: { state: "off" as const, problems: [], configured: 0, running: 0 },
  };
  const html = render("ko", overview({ data: off }));
  assert.match(html, /<dt>릴레이<\/dt><dd><span class="badge tone-info">꺼짐<\/span>/);
  assert.match(html, /<dt>동기화<\/dt><dd><span class="badge tone-ok">켜짐<\/span>/);
  assert.ok(html.includes(t("relay.hint.off")));
});

test("개요: 주소가 없으면 넣을 값을 알리고, 실패는 alert 로 보인다", () => {
  const html = render("ko", overview({ data: { ...data, public_url: null }, failed: "network" }));
  assert.ok(html.includes(t("overview.noPublicUrl")));
  assert.match(html, /role="alert"[^>]*>서버에 닿지 못했습니다\./);
});

test("개요: 읽는 동안 새로 고침은 초점을 잃지 않게 aria-disabled 다", () => {
  const html = render("ko", overview({ busy: true }));
  assert.match(html, /<button[^>]*aria-disabled="true"[^>]*>새로 고침/);
  assert.doesNotMatch(html, /<button[^>]* disabled=""/);
});

test("로그인: 키 칸은 저장을 권하지 않게 하고 값을 들고 있지 않는다", () => {
  const html = render("ko", createElement(Login, { onLogin: () => {} }));
  assert.match(html, /<input[^>]*type="password"[^>]*autoComplete="new-password"/i);
  assert.doesNotMatch(html, /<input[^>]* (value|name)=/);
});
