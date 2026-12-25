import assert from "node:assert/strict";
import { test } from "node:test";
import {
  afterChangeNotice,
  blockedReason,
  canDelete,
  canMove,
  confirmBlocked,
  expiryText,
  inviteTitle,
  lastSeen,
  noticeAfterLink,
  oneAtATime,
  relayDeviceNeedsRelay,
  requestFor,
  revokeNotice,
} from "./accountsLogic.ts";
import { errorText } from "./format.ts";
import { setLang, t } from "./i18n/index.ts";
import type { Account, Device, Invite, Overview } from "./types.ts";

const now = new Date(2026, 5, 15, 12, 0, 0).getTime();
const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;

function inLang(lang: "ko" | "en", run: () => void) {
  setLang(lang);
  try {
    run();
  } finally {
    setLang("ko");
  }
}

test("마지막 접속 문구", () => {
  assert.equal(lastSeen(now, now - 2 * MIN), "2분 전");
  assert.equal(lastSeen(now, now - 3 * HOUR), "3시간 전");
  assert.equal(lastSeen(now, now - DAY), "어제");
  assert.equal(lastSeen(now, now - 45 * DAY), "45일 전");
  assert.equal(lastSeen(now, now - 10_000), "방금");
  // 서버 시계가 앞서도 「뒤」라고 하지 않는다.
  assert.equal(lastSeen(now, now + 5 * MIN), "방금");
  assert.equal(lastSeen(now, null), "접속 기록 없음");
  inLang("en", () => {
    assert.equal(lastSeen(now, now - 2 * MIN), "2 minutes ago");
    assert.equal(lastSeen(now, now - DAY), "yesterday");
    assert.equal(lastSeen(now, null), "Never connected");
  });
});

const invite: Invite = {
  id: "i1",
  kind: "new",
  account_name: "회사 노트북",
  note: "",
  relay_enabled: true,
  recover_account_id: null,
  expires_at: now + 7 * DAY,
  expired: false,
};

test("초대 만료 문구", () => {
  assert.equal(expiryText(now, invite), "7일 후 만료");
  assert.equal(expiryText(now, { ...invite, expires_at: now + 7 * DAY - 3000 }), "7일 후 만료");
  assert.equal(expiryText(now, { ...invite, expires_at: now + 5 * HOUR }), "5시간 후 만료");
  assert.equal(expiryText(now, { ...invite, expires_at: now + 10 * MIN }), "1시간 안에 만료");
  assert.equal(expiryText(now, { ...invite, expired: true }), "만료");
  assert.equal(expiryText(now, { ...invite, expires_at: now }), "만료");
  inLang("en", () => assert.equal(expiryText(now, invite), "Expires in 7 day(s)"));
});

const account: Account = {
  id: "a1",
  name: "우리 집",
  created_at: 0,
  relay_enabled: true,
  has_recovery_key: true,
  rows: 3,
  storage_bytes: 0,
  usage: { audio_ms: 0, tokens: 0, estimated_tokens: 0, gone: { audio_ms: 0, tokens: 0, estimated_tokens: 0 } },
  limits: {},
  last_seen_at: null,
  devices: [],
};

test("복구 초대는 계정 이름으로 「<이름> 복구」다", () => {
  const recover: Invite = { ...invite, kind: "recover", account_name: "", recover_account_id: "a1" };
  assert.equal(inviteTitle(recover, [account]), "우리 집 복구");
  assert.equal(inviteTitle(invite, [account]), "회사 노트북");
  // 계정을 못 찾아도 빈 이름이 아니다.
  assert.equal(inviteTitle({ ...recover, recover_account_id: "gone" }, [account]), "gone 복구");
});

test("삭제는 이름이 똑같을 때만 켜진다", () => {
  assert.equal(canDelete("우리 집", "우리 집"), true);
  // 서버가 앞뒤 공백을 빼고 견준다.
  assert.equal(canDelete(" 우리 집 ", "우리 집"), true);
  for (const typed of ["", "우리", "우리 집1", "우리집"]) assert.equal(canDelete(typed, "우리 집"), false, typed);
  assert.equal(canDelete("Home", "home"), false);
});

test("full 기기와 갈 곳이 없는 릴레이 기기에는 「옮기기」가 없다", () => {
  const device: Device = { id: "d", name: "n", access: "relay", connected_at: 0, last_seen_at: null, usage: { audio_ms: 0, tokens: 0, estimated_tokens: 0 } };
  const two = [account, { ...account, id: "a2" }];
  assert.equal(canMove(device, two), true);
  assert.equal(canMove({ ...device, access: "full" }, two), false);
  assert.equal(canMove(device, [account]), false);
});

test("해제 뒤 key_rotation_advised 면 키 교체를 안내한다", () => {
  assert.match(revokeNotice("폰", { key_rotation_advised: true }), /폰.*동기화 키도 변경하세요/s);
  assert.doesNotMatch(revokeNotice("폰", { key_rotation_advised: false }), /동기화 키/);
});

const overview: Overview = {
  version: "1",
  roles: { sync: true, relay: true },
  public_url: "https://talk.example",
  accounts: 0,
  devices: 0,
  relay: { state: "ready", problems: [], configured: 0, running: 0 },
};

test("링크를 못 만드는 까닭: 꺼진 역할, 없는 공개 주소", () => {
  assert.equal(blockedReason(overview, "sync"), null);
  assert.equal(blockedReason({ ...overview, roles: { sync: false, relay: true } }, "sync"), errorText("role_off"));
  assert.equal(blockedReason({ ...overview, roles: { sync: false, relay: true } }, "relay"), null);
  for (const public_url of [null, "", "  "])
    assert.match(blockedReason({ ...overview, public_url }, "relay") ?? "", /PUBLIC_URL/);
  assert.match(errorText("no_public_url"), /PUBLIC_URL/);
  // 개요를 아직 모르면 서버가 거른다.
  assert.equal(blockedReason(null, "sync"), null);
});

test("릴레이가 꺼진 계정의 릴레이 기기는 켜야 쓸 수 있다", () => {
  assert.equal(relayDeviceNeedsRelay({ ...account, relay_enabled: false }), t("accounts.relayOffNote"));
  assert.equal(relayDeviceNeedsRelay(account), null);
});

test("accounts.rs 의 오류 코드는 날것으로 보이지 않는다", () => {
  const codes = [
    "not_found",
    "bad_name",
    "not_relay_device",
    "bad_expiry",
    "no_public_url",
    "role_off",
    "no_recovery_key",
    "name_mismatch",
    "internal",
    "bad_request",
  ];
  for (const lang of ["ko", "en"] as const)
    inLang(lang, () => {
      for (const code of codes) assert.notEqual(errorText(code), t("error.other", { code }), code);
    });
});

test("처리 중에 다시 눌러도 일은 한 번이고, 끝나면 다시 할 수 있다", async () => {
  let calls = 0;
  const releases: (() => void)[] = [];
  const run = oneAtATime();
  const work = () => {
    calls += 1;
    return new Promise<void>((resolve) => releases.push(resolve));
  };
  const first = run(work);
  const second = run(work);
  // 둘 다 풀고 기다린다. 두 번째가 일을 시작했으면 멈추지 않고 아래 단언에서 실패한다.
  for (const release of releases) release();
  await Promise.all([first, second]);
  assert.equal(calls, 1);
  const failing = run(async () => {
    calls += 1;
    throw new Error("x");
  });
  await assert.rejects(failing);
  await run(async () => {
    calls += 1;
  });
  assert.equal(calls, 3);
});

const input = { name: "우리 집", relay: true, days: "7", target: "a2" };
const two = { ...account, devices: [] };
const phone: Device = { id: "d/1", name: "폰", access: "relay", connected_at: 0, last_seen_at: null, usage: { audio_ms: 0, tokens: 0, estimated_tokens: 0 } };

test("창마다의 요청: 경로와 본문", () => {
  const of = (open: Parameters<typeof requestFor>[0]) => requestFor(open, input);
  assert.deepEqual(of({ kind: "invite" }), {
    path: "/api/invites",
    body: { account_name: "우리 집", relay_enabled: true, expires_in_days: 7 },
  });
  assert.deepEqual(of({ kind: "account" }), { path: "/api/accounts", body: { name: "우리 집", relay_enabled: true } });
  const at = (path: string, body: unknown) => ({ path: `/api/accounts/a1${path}`, body });
  assert.deepEqual(of({ kind: "rename", account: two }), at("/update", { name: "우리 집" }));
  assert.deepEqual(of({ kind: "relayOn", account: two }), at("/update", { relay_enabled: true }));
  assert.deepEqual(of({ kind: "relayOff", account: two }), at("/update", { relay_enabled: false }));
  assert.deepEqual(of({ kind: "recovery", account: two }), at("/recovery-invite", { expires_in_days: 7 }));
  assert.deepEqual(of({ kind: "relayDevice", account: two }), at("/relay-devices", { name: "우리 집" }));
  // 계정 이름이 아니라 넣은 글자를 보낸다.
  assert.deepEqual(
    requestFor({ kind: "delete", account: two }, { ...input, name: " 우리 집 " }),
    at("/delete", { confirm_name: " 우리 집 " }),
  );
  assert.deepEqual(
    of({ kind: "revoke", account: two, device: phone }),
    at("/devices/d%2F1/revoke", {}),
  );
  assert.deepEqual(of({ kind: "move", account: two, device: phone }), at("/devices/d%2F1/move", { to_account: "a2" }));
  assert.deepEqual(of({ kind: "deleteInvite", invite: { ...invite, id: "i/9" } }), {
    path: "/api/invites/i%2F9/delete",
    body: {},
  });
});

test("확인 단추: 삭제는 이름이 맞을 때만, 옮기기는 갈 곳이 있을 때만 켜진다", () => {
  const remove = { kind: "delete", account: two } as const;
  assert.equal(confirmBlocked(remove, { ...input, name: "우리" }), true);
  assert.equal(confirmBlocked(remove, input), false);
  const move = { kind: "move", account: two, device: phone } as const;
  assert.equal(confirmBlocked(move, { ...input, target: "" }), true);
  assert.equal(confirmBlocked(move, input), false);
  assert.equal(confirmBlocked({ kind: "account" }, { ...input, name: "" }), false);
});

test("바꾼 뒤 다시 읽기가 실패하면 바꿨다는 것과 함께 앞 알림을 남긴다", () => {
  assert.equal(afterChangeNotice(true), null);
  assert.equal(afterChangeNotice(true, "알림"), "알림");
  const failed = "변경했지만 목록을 불러오지 못했습니다. 새로고침하세요.";
  assert.equal(afterChangeNotice(false), failed);
  const rotate = revokeNotice("폰", { key_rotation_advised: true });
  assert.equal(afterChangeNotice(false, rotate), `${rotate} ${failed}`);
  inLang("en", () => assert.match(afterChangeNotice(false) ?? "", /^Changed, but/));
});

test("창 안의 「대상이 없습니다」는 창을 닫으라고 한다", () => {
  assert.match(errorText("not_found"), /창을 닫고 새로고침/);
});

test("링크를 만든 뒤의 늦은 읽기는 그사이 뜬 알림을 지우지 않는다", () => {
  setLang("ko");
  assert.equal(noticeAfterLink("해제 안내", true), "해제 안내");
  assert.equal(noticeAfterLink(null, true), null);
  assert.equal(noticeAfterLink(null, false), t("accounts.reloadFailed"));
  assert.equal(noticeAfterLink("해제 안내", false), `해제 안내 ${t("accounts.reloadFailed")}`);
});
