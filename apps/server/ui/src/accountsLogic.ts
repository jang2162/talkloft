// 계정 화면의 판단과 문구(순수 함수).
import { errorText } from "./format.ts";
import { lang, t } from "./i18n/index.ts";
import type { Account, Device, Invite, Overview, RevokeReply } from "./types.ts";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

const relative = (value: number, unit: Intl.RelativeTimeFormatUnit) =>
  new Intl.RelativeTimeFormat(lang(), { numeric: "auto" }).format(value, unit);

const midnight = (at: number) => new Date(at).setHours(0, 0, 0, 0);

/** 하루가 지나면 달력의 날짜로 센다. 서버 시계가 앞선 시각은 「방금」이다. */
export function lastSeen(now: number, at: number | null): string {
  if (at === null) return t("time.never");
  const ago = now - at;
  if (ago < MINUTE) return t("time.justNow");
  if (ago < HOUR) return relative(-Math.floor(ago / MINUTE), "minute");
  if (ago < DAY) return relative(-Math.floor(ago / HOUR), "hour");
  return relative(-Math.round((midnight(now) - midnight(at)) / DAY), "day");
}

export function expiryText(now: number, invite: Invite): string {
  const left = invite.expires_at - now;
  if (invite.expired || left <= 0) return t("time.expired");
  if (left < HOUR) return t("time.expiresSoon");
  // `Intl` 의 한국어는 「후」라 D-91 의 「7일 뒤 만료」가 되지 않아 문구를 직접 둔다.
  if (left < DAY) return t("time.expiresHours", { count: Math.ceil(left / HOUR) });
  return t("time.expiresDays", { count: Math.ceil(left / DAY) });
}

/** 복구 초대는 `account_name` 이 비어 있어 `recover_account_id` 로 계정 이름을 찾는다. */
export function inviteTitle(invite: Invite, accounts: Account[]): string {
  if (invite.kind !== "recover") return invite.account_name;
  const name = accounts.find((a) => a.id === invite.recover_account_id)?.name ?? invite.recover_account_id ?? "";
  return t("accounts.recoverInvite", { name });
}

/** 서버가 앞뒤 공백을 뺀 값을 이름과 견준다. */
export function canDelete(typed: string, name: string): boolean {
  return typed.trim() === name;
}

/** 동기화 기기는 옮기지 못한다(동기화 키가 계정의 것이다). */
export function canMove(device: Device, accounts: Account[]): boolean {
  return device.access === "relay" && accounts.length > 1;
}

export function revokeNotice(name: string, reply: RevokeReply): string {
  return t(reply.key_rotation_advised ? "accounts.revokedRotate" : "accounts.revoked", { name });
}

/** 링크를 못 만드는 까닭. 서버의 409 `role_off`·`no_public_url` 과 같은 문구다. */
export function blockedReason(overview: Overview | null, role: "sync" | "relay"): string | null {
  if (!overview) return null;
  if (!overview.roles[role]) return errorText("role_off");
  return overview.public_url?.trim() ? null : errorText("no_public_url");
}

export function relayDeviceNeedsRelay(account: Account): string | null {
  return account.relay_enabled ? null : t("accounts.relayOffNote");
}

/** 앞 일이 끝나기 전에 부른 것은 버린다. */
export function oneAtATime() {
  let busy = false;
  return async (work: () => Promise<void>) => {
    if (busy) return;
    busy = true;
    try {
      await work();
    } finally {
      busy = false;
    }
  };
}

/** 계정 화면에서 연 창. 링크 창은 값이 비밀이라 따로 둔다(`Accounts.tsx`). */
export type DialogState =
  | { kind: "invite" }
  | { kind: "account" }
  | { kind: "rename" | "relayOff" | "recovery" | "relayDevice" | "delete"; account: Account }
  | { kind: "move" | "revoke"; account: Account; device: Device }
  | { kind: "deleteInvite"; invite: Invite };
