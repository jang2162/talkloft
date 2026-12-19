import assert from "node:assert/strict";
import { test } from "node:test";
import {
  blockedReason,
  canDelete,
  canMove,
  expiryText,
  inviteTitle,
  lastSeen,
  oneAtATime,
  relayDeviceNeedsRelay,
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
  assert.equal(lastSeen(now, null), "쓴 적 없음");
  inLang("en", () => {
    assert.equal(lastSeen(now, now - 2 * MIN), "2 minutes ago");
    assert.equal(lastSeen(now, now - DAY), "yesterday");
    assert.equal(lastSeen(now, null), "never used");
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
  assert.equal(expiryText(now, invite), "7일 뒤 만료");
  assert.equal(expiryText(now, { ...invite, expires_at: now + 7 * DAY - 3000 }), "7일 뒤 만료");
  assert.equal(expiryText(now, { ...invite, expires_at: now + 5 * HOUR }), "5시간 뒤 만료");
  assert.equal(expiryText(now, { ...invite, expires_at: now + 10 * MIN }), "1시간 안에 만료");
  assert.equal(expiryText(now, { ...invite, expired: true }), "만료됨");
  assert.equal(expiryText(now, { ...invite, expires_at: now }), "만료됨");
  inLang("en", () => assert.equal(expiryText(now, invite), "Expires in 7 day(s)"));
});

const account: Account = {
  id: "a1",
  name: "우리 집",
  created_at: 0,
  relay_enabled: true,
  has_recovery_key: true,
  rows: 3,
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
  const device: Device = { id: "d", name: "n", access: "relay", connected_at: 0, last_seen_at: null };
  const two = [account, { ...account, id: "a2" }];
  assert.equal(canMove(device, two), true);
  assert.equal(canMove({ ...device, access: "full" }, two), false);
  assert.equal(canMove(device, [account]), false);
});

test("해제 뒤 key_rotation_advised 면 키 교체를 안내한다", () => {
  assert.match(revokeNotice("폰", { key_rotation_advised: true }), /폰.*동기화 키도 바꿉니다/s);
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
    assert.match(blockedReason({ ...overview, public_url }, "relay") ?? "", /TALKLOFT_PUBLIC_URL/);
  assert.match(errorText("no_public_url"), /TALKLOFT_PUBLIC_URL/);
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
