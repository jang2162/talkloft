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
const { LimitFields } = await import("./Usage.tsx");
const { inputOf } = await import("./usageLogic.ts");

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
  for (const text of ["버전", "9.8.7", "https://talk.example", "1,234", "추론 서버 2개 중 1개 실행 중"])
    assert.ok(ko.includes(text), text);
  const en = render("en", overview({}));
  for (const text of ["Version", "1 of 2 inference servers running"])
    assert.ok(en.includes(text), text);
  // 정상이면 배지를 달지 않는다.
  assert.ok(!ko.includes("정상") && !en.includes("Ready"));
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
  assert.match(html, /<dt[^>]*>릴레이<\/dt><dd[^>]*>꺼짐<\/dd>/);
  assert.match(html, /<dt[^>]*>동기화<\/dt><dd[^>]*>켜짐<\/dd>/);
  assert.ok(html.includes(t("relay.hint.off")));
});

test("개요: 주소가 없으면 넣을 값을 알리고, 실패는 alert 로 보인다", () => {
  const html = render("ko", overview({ data: { ...data, public_url: null }, failed: "network" }));
  assert.ok(html.includes(t("overview.noPublicUrl")));
  assert.match(html.slice(html.indexOf('role="alert"'), html.indexOf("<dl")), /서버에 연결하지 못했습니다\./);
});

test("개요: 읽는 동안 새로 고침은 초점을 잃지 않게 aria-disabled 다", () => {
  const html = render("ko", overview({ busy: true }));
  assert.match(html, /<button[^>]*aria-disabled="true"[^>]*><span[^>]*>새로고침/);
  assert.doesNotMatch(html, /<button[^>]* disabled=""/);
});

test("로그인: 키 칸은 저장을 권하지 않게 하고 값을 들고 있지 않는다", () => {
  const html = render("ko", createElement(Login, { onLogin: () => {} }));
  assert.match(html, /<input[^>]*type="password"[^>]*autoComplete="new-password"/i);
  assert.doesNotMatch(html, /<input[^>]* (value|name)=/);
});

const { AccountsView, askOf } = await import("./Accounts.tsx");
const { LinkBody } = await import("./LinkDialog.tsx");
const { Failure, failureOf } = await import("./ConfirmDialog.tsx");
const { ApiError } = await import("./api.ts");

const longName = `<img src=x onerror=alert(1)>${"가".repeat(30)}`;
const device = { connected_at: 0, last_seen_at: null, usage: { audio_ms: 0, tokens: 0, estimated_tokens: 0 } };
const home: Account = {
  id: "a1",
  name: longName,
  created_at: 0,
  relay_enabled: true,
  has_recovery_key: true,
  rows: 12,
  storage_bytes: 0,
  usage: { audio_ms: 0, tokens: 0, estimated_tokens: 0, gone: { audio_ms: 0, tokens: 0, estimated_tokens: 0 } },
  limits: {},
  last_seen_at: null,
  devices: [
    { ...device, id: "d1", name: "맥북", access: "full" },
    { ...device, id: "d2", name: "라우터", access: "relay" },
  ],
};
const other: Account = { ...home, id: "a2", name: "동생", relay_enabled: false, has_recovery_key: false, devices: [] };
const list: Accounts = {
  resets_at: Date.UTC(2027, 0, 1),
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

const accountsView = (props: { list?: Accounts; overview?: Overview; notice?: string | null } = {}) =>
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
  for (const text of ["초대 만들기", "계정 만들기", "동생 복구", "7일 후 만료", "복구본 없음", "릴레이 꺼짐"])
    assert.ok(html.includes(text), text);
  assert.ok(html.includes("&lt;img src=x"));
  assert.doesNotMatch(html, /<img/);
  assert.ok(html.includes("<li>접속 기록 없음</li>"));
});

test("계정: full 기기에는 「옮기기」가 없고, 복구본이 없으면 복구 초대 단추가 없다", () => {
  const html = render("ko", accountsView());
  assert.equal(count(html, ">해제</span></button>"), 2);
  assert.equal(count(html, ">이동</span></button>"), 1);
  assert.equal(count(html, ">복구 초대</span></button>"), 1);
});

test("계정: 꺼진 역할과 없는 공개 주소는 링크 단추를 막고 까닭을 보인다", () => {
  const sync = render("ko", accountsView({ overview: { ...data, roles: { sync: false, relay: true } } }));
  assert.match(sync, /<button[^>]* disabled=""[^>]*><span[^>]*>초대 만들기/);
  assert.match(sync, /<button[^>]* disabled=""[^>]*><span[^>]*>복구 초대/);
  assert.doesNotMatch(sync, /<button[^>]* disabled=""[^>]*><span[^>]*>릴레이 기기 만들기/);
  assert.ok(sync.includes(t("error.role_off")));
  const noUrl = render("ko", accountsView({ overview: { ...data, public_url: null } }));
  for (const label of ["초대 만들기", "복구 초대", "릴레이 기기 만들기"])
    assert.match(noUrl, new RegExp(`<button[^>]* disabled=""[^>]*><span[^>]*>${label}`));
  assert.ok(noUrl.includes("PUBLIC_URL"));
  assert.doesNotMatch(noUrl, /<button[^>]* disabled=""[^>]*><span[^>]*>계정 만들기/);
});

const blank = { name: "", relay: true, days: "7", target: "a2" };

/** 창은 `document` 가 있어야 그려진다. 창에 들어가는 글과 입력 칸을 본다. */
const dialog = (open: DialogState, lang: "ko" | "en" = "ko", input = blank) => {
  setLang(lang);
  const { title, confirmLabel, description, danger, blocked, fields } = askOf(open, list, input, () => {});
  return { description, danger, blocked, html: render(lang, createElement("div", null, title, description, fields, confirmLabel)) };
};

test("확인 창: 무엇이 끊기는지 적고, 계정 삭제는 이름을 넣기 전에 꺼져 있다", () => {
  const remove: DialogState = { kind: "delete", account: home };
  assert.ok(dialog(remove).html.includes("되돌릴 수 없습니다"));
  assert.ok(dialog(remove).html.includes("동기화 데이터 12개"));
  assert.equal(dialog(remove).blocked, true);
  assert.equal(dialog(remove, "ko", { ...blank, name: longName }).blocked, false);
  const revoke = (at: number) => dialog({ kind: "revoke", account: home, device: home.devices[at] });
  assert.ok(revoke(0).html.includes(t("accounts.revokeFull")));
  assert.ok(revoke(1).html.includes(t("accounts.revokeRelay")));
  const off = dialog({ kind: "relayOff", account: home });
  assert.ok(off.html.includes("기기 2대가 릴레이를 사용할 수 없게 됩니다"));
  const invite = dialog({ kind: "deleteInvite", invite: list.invites[0] });
  assert.ok(invite.html.includes("동생 복구"));
  for (const { danger } of [dialog(remove), revoke(0), off, invite]) assert.equal(danger, true);
});

test("창: 릴레이가 꺼진 계정의 기기 만들기는 알리고, 옮기기는 다른 계정만 고른다", () => {
  assert.ok(dialog({ kind: "relayDevice", account: other }).html.includes(t("accounts.relayOffNote")));
  assert.ok(!dialog({ kind: "relayDevice", account: home }).html.includes(t("accounts.relayOffNote")));
  const move = dialog({ kind: "move", account: home, device: home.devices[1] }).html;
  assert.match(move, /<option value="a2"[^>]*>동생/);
  assert.doesNotMatch(move, /<option value="a1"/);
});

const linkBody = (note: string | null = null) =>
  createElement(LinkBody, {
    reply: { link: "talkloft://x?token=secret", qr: { size: 21, path: "M0 0h1v1h-1z" } },
    note,
  });

test("링크 창: 지금만 보인다는 것, 고를 수 있는 링크, 여백 있는 QR", () => {
  const html = render("ko", linkBody("알림"));
  assert.ok(html.indexOf(t("link.once")) >= 0 && html.indexOf(t("link.once")) < html.indexOf(t("link.copy")));
  assert.match(html, /<textarea[^>]*readOnly=""[^>]*>talkloft:\/\/x\?token=secret<\/textarea>/i);
  assert.match(html, /<svg[^>]*viewBox="-4 -4 29 29"/);
  assert.match(html, /<rect[^>]*fill="#ffffff"/);
  assert.match(html, /<path d="M0 0h1v1h-1z" fill="#000000"/);
  assert.ok(html.includes("알림"));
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
    assert.match(html, new RegExp(`<button[^>]* disabled=""[^>]*><span[^>]*>${label}`));
});

test("계정: 알림은 초점을 받을 수 있는 status 다", () => {
  const html = render("ko", accountsView({ notice: "알림" }));
  assert.match(html, /<div id="accounts-notice" tabindex="-1" role="status".*알림/i);
});

test("릴레이 켜기도 확인 창을 거치고 요금을 알린다", () => {
  const { html, description } = dialog({ kind: "relayOn", account: other });
  assert.ok(description, "description 이 있어야 확인 창이다");
  assert.ok(html.includes("추론 서버를 사용합니다"));
  assert.ok(html.includes("요금이 발생할 수 있습니다"));
});

test("창의 실패: problems 를 보이고, ApiError 가 아니어도 문구가 나온다", () => {
  const problems = render(
    "ko",
    createElement(Failure, { failure: failureOf(new ApiError(422, "bad_name", ["stt[0]: <x>"])) }),
  );
  assert.ok(problems.includes(t("error.bad_name")));
  assert.ok(problems.includes("stt[0]: &lt;x&gt;"));
  const other = render("ko", createElement(Failure, { failure: failureOf(new TypeError("boom")), live: "assertive" }));
  assert.match(other, /role="alert"/);
  assert.ok(other.includes(t("error.unexpected")));
  assert.ok(!other.includes("boom") && !other.includes("undefined"));
});

const month = (audio_ms: number, tokens: number, estimated_tokens = 0) => ({ audio_ms, tokens, estimated_tokens });
const HOUR = 3_600_000;
const withAccount = (more: Partial<Account>): Accounts => ({ ...list, invites: [], accounts: [{ ...home, name: "가", ...more }] });

test("계정: 한도도 쓴 것도 없으면 사용량을 말하지 않는다", () => {
  const html = render("ko", accountsView());
  for (const text of ["이번 달", "저장량", "한도 초과"]) assert.ok(!html.includes(text), text);
  assert.ok(html.includes(`한도 설정: ${other.name}`));
});

test("계정: 쓴 것은 계정과 기기의 줄에, 지금 없는 기기의 몫은 따로 보인다", () => {
  const devices = [{ ...home.devices[0], usage: month(HOUR, 1200, 5) }, home.devices[1]];
  const usage = { ...month(1.5 * HOUR, 1200, 5), gone: month(HOUR / 2, 0) };
  const html = render("ko", accountsView({ list: withAccount({ devices, usage, storage_bytes: 1_240_000 }) }));
  for (const text of [
    "이번 달 음성 1시간 30분, 토큰 1,200(추정 포함)",
    "저장량 1.2 MB",
    "이번 달 음성 1시간, 토큰 1,200(추정 포함)",
    "해제하거나 이동한 기기: 이번 달 음성 30분",
  ])
    assert.ok(html.includes(text), text);
  assert.equal(html.split("이번 달").length - 1, 3, "쓰지 않은 기기에는 적지 않는다");
});

test("계정: 가까운 한도와 넘은 한도, 넘으면 생기는 일", () => {
  const limited = {
    usage: { ...month(27 * HOUR, 0), gone: month(0, 0) },
    storage_bytes: 200_000_000,
    limits: { audio_ms: 30 * HOUR, storage_bytes: 200_000_000, devices: 2 },
  };
  const html = render("ko", accountsView({ list: withAccount(limited) }));
  assert.ok(html.includes("이번 달 음성 27시간 / 30시간, 3시간 남음"));
  assert.ok(html.includes("90% 사용"));
  assert.equal(html.split("한도 초과").length - 1, 1, "기기 수는 한도와 같으면 정상이다");
  assert.ok(html.includes(t("usage.result.storage_bytes")));
  setLang("en");
  const text = t("usage.result.storage_bytes");
  setLang("ko");
  const en = render("en", accountsView({ list: withAccount(limited) }));
  assert.ok(en.includes("90% used") && en.includes("Over limit") && en.includes(text));
});

test("한도 창: 빈 칸은 제한 없음이고, 이미 넘은 값은 저장하기 전에 알린다", () => {
  const account = { ...home, usage: { ...month(27 * HOUR, 0), gone: month(0, 0) }, limits: { audio_ms: 30 * HOUR } };
  const fields = (hours: string) =>
    render(
      "ko",
      createElement(LimitFields, {
        account,
        resetsAt: list.resets_at,
        input: { ...inputOf(account.limits), audio_ms: hours },
        onChange: () => {},
      }),
    );
  const html = fields("30");
  for (const key of ["audio_ms", "tokens", "storage_bytes", "devices", "concurrent", "requests_per_minute"] as const)
    assert.ok(html.includes(t(`limits.${key}`)), key);
  assert.equal(html.split('placeholder="제한 없음"').length - 1, 6);
  assert.ok(html.includes("현재 27시간"));
  assert.ok(html.includes(t("limits.oldApp")));
  assert.ok(!html.includes(t("limits.already")));
  assert.ok(fields("20").includes(t("limits.already")));
});
