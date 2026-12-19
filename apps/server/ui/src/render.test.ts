// 화면 컴포넌트를 `react-dom/server` 로 그려 글자를 본다(데스크톱 `settings/render.test.ts` 와 같은 방식). 효과는 돌지
// 않으므로 받은 값으로 그리는 컴포넌트를 본다. `.tsx` 는 `test/tsx-hooks.mjs` 가 바꿔 읽는다.
import assert from "node:assert/strict";
import { register } from "node:module";
import { test } from "node:test";
import type { DialogState } from "./accountsLogic.ts";
import type { Account, Accounts, Overview } from "./types.ts";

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

const { AccountsView, AccountDialog } = await import("./Accounts.tsx");
const { LinkDialog, copyLink } = await import("./LinkDialog.tsx");
const { ConfirmDialog, Failure, failureOf, returnFocus } = await import("./ConfirmDialog.tsx");
const { ApiError } = await import("./api.ts");

const longName = `<img src=x onerror=alert(1)>${"가".repeat(30)}`;
const device = { connected_at: 0, last_seen_at: null };
const home: Account = {
  id: "a1",
  name: longName,
  created_at: 0,
  relay_enabled: true,
  has_recovery_key: true,
  rows: 12,
  last_seen_at: null,
  devices: [
    { ...device, id: "d1", name: "맥북", access: "full" },
    { ...device, id: "d2", name: "라우터", access: "relay" },
  ],
};
const other: Account = { ...home, id: "a2", name: "동생", relay_enabled: false, has_recovery_key: false, devices: [] };
const list: Accounts = {
  accounts: [home, other],
  invites: [
    {
      id: "i1",
      kind: "recover",
      account_name: "",
      note: "",
      relay_enabled: false,
      recover_account_id: "a2",
      expires_at: Date.now() + 7 * 86_400_000,
      expired: false,
    },
  ],
};

const accountsView = (props: { overview?: Overview; notice?: string | null } = {}) =>
  createElement(AccountsView, {
    list,
    overview: data,
    busy: false,
    failed: null,
    notice: null,
    onRefresh: () => {},
    onOpen: () => {},
    ...props,
  });

const count = (html: string, text: string) => html.split(text).length - 1;

test("계정: 목록, 복구 초대 이름, 태그처럼 생긴 이름", () => {
  const html = render("ko", accountsView());
  for (const text of ["초대 만들기", "계정 만들기", "동생 복구", "7일 뒤 만료", "복구본 있음", "릴레이 끔"])
    assert.ok(html.includes(text), text);
  assert.ok(html.includes("&lt;img src=x"));
  assert.doesNotMatch(html, /<img/);
  assert.ok(html.includes("<li>쓴 적 없음</li>"));
});

test("계정: full 기기에는 「옮기기」가 없고, 복구본이 없으면 복구 초대 단추가 없다", () => {
  const html = render("ko", accountsView());
  assert.equal(count(html, ">해제</button>"), 2);
  assert.equal(count(html, ">옮기기</button>"), 1);
  assert.equal(count(html, ">복구 초대</button>"), 1);
});

test("계정: 꺼진 역할과 없는 공개 주소는 링크 단추를 막고 까닭을 보인다", () => {
  const sync = render("ko", accountsView({ overview: { ...data, roles: { sync: false, relay: true } } }));
  assert.match(sync, /<button[^>]* disabled=""[^>]*>초대 만들기/);
  assert.match(sync, /<button[^>]* disabled=""[^>]*>복구 초대/);
  assert.doesNotMatch(sync, /<button[^>]* disabled=""[^>]*>릴레이 기기 만들기/);
  assert.ok(sync.includes(t("error.role_off")));
  const noUrl = render("ko", accountsView({ overview: { ...data, public_url: null } }));
  for (const label of ["초대 만들기", "복구 초대", "릴레이 기기 만들기"])
    assert.match(noUrl, new RegExp(`<button[^>]* disabled=""[^>]*>${label}`));
  assert.ok(noUrl.includes("TALKLOFT_PUBLIC_URL"));
  assert.doesNotMatch(noUrl, /<button[^>]* disabled=""[^>]*>계정 만들기/);
});

const dialog = (open: DialogState, lang: "ko" | "en" = "ko") =>
  render(lang, createElement(AccountDialog, { open, list, onClose: () => {}, onDone: async () => {}, onLink: () => {} }));

test("확인 창: 무엇이 끊기는지 적고, 계정 삭제는 이름을 넣기 전에 꺼져 있다", () => {
  const remove = dialog({ kind: "delete", account: home });
  assert.ok(remove.includes("되돌릴 수 없습니다"));
  assert.ok(remove.includes("저장한 행 12개"));
  assert.match(remove, /<button type="submit"[^>]*aria-disabled="true"[^>]*>삭제/);
  assert.ok(dialog({ kind: "revoke", account: home, device: home.devices[0] }).includes(t("accounts.revokeFull")));
  assert.ok(dialog({ kind: "revoke", account: home, device: home.devices[1] }).includes(t("accounts.revokeRelay")));
  assert.ok(dialog({ kind: "relayOff", account: home }).includes("기기 2대가 릴레이를 쓰지 못합니다"));
  assert.ok(dialog({ kind: "deleteInvite", invite: list.invites[0] }).includes("동생 복구"));
});

test("창: 릴레이가 꺼진 계정의 기기 만들기는 알리고, 옮기기는 다른 계정만 고른다", () => {
  assert.ok(dialog({ kind: "relayDevice", account: other }).includes(t("accounts.relayOffNote")));
  assert.ok(!dialog({ kind: "relayDevice", account: home }).includes(t("accounts.relayOffNote")));
  const move = dialog({ kind: "move", account: home, device: home.devices[1] });
  assert.match(move, /<option value="a2"[^>]*>동생/);
  assert.doesNotMatch(move, /<option value="a1"/);
});

test("확인 창: 취소가 앞이라 처음 초점을 받고 window.confirm 이 아니다", () => {
  const html = render(
    "ko",
    createElement(ConfirmDialog, { title: "t", confirmLabel: "삭제", onConfirm: async () => {}, onClose: () => {} }),
  );
  assert.match(html, /^<dialog/);
  assert.ok(html.indexOf("취소") < html.indexOf("삭제"));
});

const linkDialog = (note: string | null = null) =>
  createElement(LinkDialog, {
    title: "t",
    reply: { link: "talkloft://x?token=secret", qr: { size: 21, path: "M0 0h1v1h-1z" } },
    note,
    onClose: () => {},
  });

test("링크 창: 지금만 보인다는 것, 고를 수 있는 링크, 여백 있는 QR", () => {
  const html = render("ko", linkDialog("알림"));
  assert.ok(html.indexOf(t("link.once")) >= 0 && html.indexOf(t("link.once")) < html.indexOf("닫기"));
  assert.match(html, /<textarea[^>]*readOnly=""[^>]*>talkloft:\/\/x\?token=secret<\/textarea>/i);
  assert.match(html, /<svg[^>]*viewBox="-4 -4 29 29"/);
  assert.match(html, /<rect[^>]*fill="#ffffff"/);
  assert.match(html, /<path d="M0 0h1v1h-1z" fill="#000000"/);
  assert.ok(html.includes("알림"));
});

test("복사: clipboard 가 없거나 거절하면 직접 복사하게 한다", async () => {
  assert.equal(await copyLink(undefined, "x"), false);
  assert.equal(await copyLink({ writeText: async () => Promise.reject(new Error("no")) }, "x"), false);
  let got = "";
  assert.equal(await copyLink({ writeText: async (text: string) => void (got = text) }, "x"), true);
  assert.equal(got, "x");
});

test("계정: 목록이 없으면 「초대 만들기」·「계정 만들기」가 꺼져 있다", () => {
  const html = render(
    "ko",
    createElement(AccountsView, {
      list: null,
      overview: null,
      busy: true,
      failed: null,
      notice: null,
      onRefresh: () => {},
      onOpen: () => {},
    }),
  );
  for (const label of ["초대 만들기", "계정 만들기"])
    assert.match(html, new RegExp(`<button[^>]* disabled=""[^>]*>${label}`));
});

test("계정: 알림은 초점을 받을 수 있는 status 다", () => {
  const html = render("ko", accountsView({ notice: "알림" }));
  assert.match(html, /<p[^>]*tabindex="-1"[^>]*role="status"[^>]*>알림|<p[^>]*role="status"[^>]*tabindex="-1"[^>]*>알림/i);
});

test("릴레이 켜기도 확인 창을 거치고 요금을 알린다", () => {
  const html = dialog({ kind: "relayOn", account: other });
  assert.match(html, /^<dialog/);
  assert.ok(html.includes("추론 서버를 쓰게 됩니다"));
  assert.ok(html.includes("요금이 들 수 있습니다"));
});

test("창의 실패: problems 를 보이고, ApiError 가 아니어도 문구가 나온다", () => {
  const problems = render(
    "ko",
    createElement(Failure, { failure: failureOf(new ApiError(422, "bad_name", ["stt[0]: <x>"])) }),
  );
  assert.ok(problems.includes(t("error.bad_name")));
  assert.ok(problems.includes("stt[0]: &lt;x&gt;"));
  const other = render("ko", createElement(Failure, { failure: failureOf(new TypeError("boom")) }));
  assert.match(other, /role="alert"/);
  assert.ok(other.includes(t("error.unexpected")));
  assert.ok(!other.includes("boom") && !other.includes("undefined"));
});

test("초점: 누른 것이 남았으면 거기로, 사라졌으면 화면 제목으로", () => {
  const seen: string[] = [];
  const to = (name: string, isConnected: boolean) => ({ isConnected, focus: () => void seen.push(name) });
  returnFocus(to("button", true), to("title", true));
  returnFocus(to("button", false), to("title", true));
  returnFocus(null, to("title", true));
  assert.deepEqual(seen, ["button", "title", "title"]);
});
