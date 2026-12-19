import { type ReactNode, type Ref, useCallback, useEffect, useRef, useState } from "react";
import {
  afterChangeNotice,
  blockedReason,
  canMove,
  confirmBlocked,
  type DialogState,
  expiryText,
  inviteTitle,
  lastSeen,
  noticeAfterLink,
  relayDeviceNeedsRelay,
  requestFor,
  revokeNotice,
} from "./accountsLogic";
import { api, type ApiError } from "./api";
import { ConfirmDialog } from "./ConfirmDialog";
import { errorText } from "./format";
import { lang, t } from "./i18n/index.ts";
import { LinkDialog } from "./LinkDialog";
import type {
  Accounts as List,
  InviteReply,
  LinkReply,
  Overview,
  RelayDeviceReply,
  RevokeReply,
} from "./types";

type Link = { title: string; reply: LinkReply; note: string | null };

/** 열 때, 「새로 고침」을 누를 때, 바꾼 뒤에만 읽는다. */
export function Accounts() {
  const [list, setList] = useState<List | null>(null);
  const [overview, setOverview] = useState<Overview | null>(null);
  const [busy, setBusy] = useState(true);
  const [failed, setFailed] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [open, setOpen] = useState<DialogState | null>(null);
  const [link, setLink] = useState<Link | null>(null);
  const noticeRef = useRef<HTMLParagraphElement>(null);
  const latest = useRef(0);

  /**
   * 늦게 온 앞 답이 새 목록을 덮지 않는다. 읽지 못하면 거짓이다. 바꾼 뒤의 읽기(`changed`)는 실패를 오류로 보이지 않고
   * 부른 쪽이 알림으로 말한다.
   */
  const load = useCallback(async (changed = false) => {
    const turn = ++latest.current;
    setBusy(true);
    let read = true;
    try {
      const [accounts, server] = await Promise.all([
        api.get<List>("/api/accounts"),
        api.get<Overview>("/api/overview"),
      ]);
      if (turn !== latest.current) return true;
      setList(accounts);
      setOverview(server);
      setFailed(null);
    } catch (error) {
      read = false;
      if (turn === latest.current && !changed) setFailed((error as ApiError).code);
    }
    if (turn === latest.current) setBusy(false);
    return read;
  }, []);

  useEffect(() => void load(), [load]);

  // 긴 목록 아래에서 누른 뒤에도 알림이 보인다. 창이 초점을 돌려준 뒤에 옮긴다.
  useEffect(() => {
    if (notice && !open && !link) noticeRef.current?.focus();
  }, [notice, open, link]);

  return (
    <>
      <AccountsView
        list={list}
        overview={overview}
        busy={busy}
        failed={failed}
        notice={notice}
        noticeRef={noticeRef}
        onRefresh={() => {
          if (busy) return;
          setNotice(null);
          void load();
        }}
        onOpen={(next) => {
          setNotice(null);
          setOpen(next);
        }}
      />
      {open && list && (
        <AccountDialog
          open={open}
          list={list}
          onClose={() => setOpen(null)}
          onDone={async (message) => {
            setNotice(afterChangeNotice(await load(true), message));
            setOpen(null);
          }}
          onLink={async (next) => {
            setOpen(null);
            setLink(next);
            const reloaded = await load(true);
            setNotice((shown) => noticeAfterLink(shown, reloaded));
          }}
        />
      )}
      {link && <LinkDialog {...link} onClose={() => setLink(null)} />}
    </>
  );
}

type ViewProps = {
  list: List | null;
  overview: Overview | null;
  busy: boolean;
  failed: string | null;
  notice: string | null;
  noticeRef?: Ref<HTMLParagraphElement>;
  onRefresh: () => void;
  onOpen: (dialog: DialogState) => void;
};

export function AccountsView(props: ViewProps) {
  const { list, overview, busy, failed, notice, noticeRef, onRefresh, onOpen } = props;
  const number = new Intl.NumberFormat(lang());
  const now = Date.now();
  const noInvite = blockedReason(overview, "sync");
  const noDevice = blockedReason(overview, "relay");
  const reasons = [...new Set([noInvite, noDevice].filter((r) => r !== null))];

  // 쓴 적이 없으면 「마지막 접속」을 앞에 붙이지 않는다.
  const seen = (at: number | null) =>
    at === null ? lastSeen(now, at) : t("accounts.lastSeen", { when: lastSeen(now, at) });

  /** `of` 는 같은 이름의 단추가 여럿일 때 화면 낭독기가 가르는 대상이다. */
  const button = (label: string, dialog: DialogState, of?: string, blocked?: string | null) => (
    <button
      type="button"
      className="secondary"
      // 목록이 없으면 창이 뜨지 않는다.
      disabled={!list || !!blocked}
      aria-label={of === undefined ? undefined : `${label}: ${of}`}
      aria-describedby={blocked ? "blocked" : undefined}
      onClick={(e) => {
        // Safari 는 눌러도 단추에 초점을 주지 않는다. 창이 닫힐 때 돌아올 곳이다.
        e.currentTarget.focus();
        onOpen(dialog);
      }}
    >
      {label}
    </button>
  );

  return (
    <>
      <div className="page-head">
        <h1 tabIndex={-1}>{t("nav.accounts")}</h1>
        <div className="actions">
          {button(t("accounts.createInvite"), { kind: "invite" }, undefined, noInvite)}
          {button(t("accounts.createAccount"), { kind: "account" })}
          <button type="button" className="secondary" onClick={onRefresh} aria-disabled={busy}>
            {t("overview.refresh")}
          </button>
        </div>
      </div>
      {failed && (
        <p className="callout tone-error" role="alert">
          {errorText(failed)}
        </p>
      )}
      {notice && (
        <p ref={noticeRef} tabIndex={-1} className="callout tone-warn" role="status">
          {notice}
        </p>
      )}
      {reasons.length > 0 && (
        <div className="callout tone-info" id="blocked">
          {reasons.map((reason) => (
            <p key={reason}>{reason}</p>
          ))}
        </div>
      )}
      {!list && busy && <p className="hint">{t("app.loading")}</p>}
      {list && (
        <>
          {list.accounts.length === 0 && <p className="hint">{t("accounts.empty")}</p>}
          <div className="stack">
            {list.accounts.map((account) => (
              <section className="card" key={account.id}>
                <h2>
                  <bdi>{account.name}</bdi>
                </h2>
                <ul className="facts">
                  <li>{t("accounts.devices", { count: number.format(account.devices.length) })}</li>
                  <li>{t(account.relay_enabled ? "accounts.relayAllowed" : "accounts.relayBlocked")}</li>
                  <li>{seen(account.last_seen_at)}</li>
                  <li>{t(account.has_recovery_key ? "accounts.hasRecovery" : "accounts.noRecovery")}</li>
                  <li>{t("accounts.rows", { count: number.format(account.rows) })}</li>
                </ul>
                {account.devices.length === 0 ? (
                  <p className="hint">{t("accounts.noDevices")}</p>
                ) : (
                  <ul className="rows">
                    {account.devices.map((device) => (
                      <li key={device.id}>
                        <div className="what">
                          <bdi>{device.name}</bdi>
                          <span className="hint">
                            {t(device.access === "full" ? "accounts.full" : "accounts.relayOnly")} ·{" "}
                            {seen(device.last_seen_at)}
                          </span>
                        </div>
                        <div className="actions">
                          {canMove(device, list.accounts) &&
                            button(t("accounts.move"), { kind: "move", account, device }, device.name)}
                          {button(t("accounts.revoke"), { kind: "revoke", account, device }, device.name)}
                        </div>
                      </li>
                    ))}
                  </ul>
                )}
                <div className="actions">
                  {button(t("accounts.rename"), { kind: "rename", account }, account.name)}
                  {account.relay_enabled
                    ? button(t("accounts.relayOff"), { kind: "relayOff", account }, account.name)
                    : button(t("accounts.relayOn"), { kind: "relayOn", account }, account.name)}
                  {button(t("accounts.relayDevice"), { kind: "relayDevice", account }, account.name, noDevice)}
                  {account.has_recovery_key &&
                    button(t("accounts.recovery"), { kind: "recovery", account }, account.name, noInvite)}
                  {button(t("accounts.delete"), { kind: "delete", account }, account.name)}
                </div>
              </section>
            ))}
          </div>
          <section className="card invites">
            <h2>{t("accounts.invites")}</h2>
            {list.invites.length === 0 ? (
              <p className="hint">{t("accounts.noInvites")}</p>
            ) : (
              <ul className="rows">
                {list.invites.map((invite) => {
                  const title = inviteTitle(invite, list.accounts);
                  return (
                    <li key={invite.id}>
                      <div className="what">
                        <bdi>{title}</bdi>
                        <span className="hint">{expiryText(now, invite)}</span>
                      </div>
                      <div className="actions">
                        {button(t("accounts.delete"), { kind: "deleteInvite", invite }, title)}
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}
          </section>
        </>
      )}
    </>
  );
}

type DialogProps = {
  open: DialogState;
  list: List;
  onClose: () => void;
  /** 바꾼 것을 다시 읽고 창을 닫는다. */
  onDone: (notice?: string) => Promise<void>;
  onLink: (link: Link) => void;
};

/** 창 하나의 입력과 요청. 입력은 창과 함께 사라진다. */
export function AccountDialog({ open, list, onClose, onDone, onLink }: DialogProps) {
  const others = list.accounts.filter((a) => !("account" in open) || a.id !== open.account.id);
  const [name, setName] = useState(open.kind === "rename" ? open.account.name : "");
  const [relay, setRelay] = useState(true);
  const [days, setDays] = useState("7");
  const [target, setTarget] = useState(others[0]?.id ?? "");
  const input = { name, relay, days, target };

  const send = <T,>() => {
    const { path, body } = requestFor(open, input);
    return api.post<T>(path, body);
  };
  const done = async () => {
    await send();
    await onDone();
  };
  const linked = async (of: string, note: string | null = null) => {
    const reply = await send<InviteReply | RelayDeviceReply | LinkReply>();
    onLink({ title: `${t("link.title")} · ${of}`, reply, note });
  };

  const textField = (label: string) => (
    <label className="field">
      {label}
      <input type="text" value={name} onChange={(e) => setName(e.target.value)} required autoComplete="off" />
    </label>
  );
  const relayField = (
    <label className="check">
      <input type="checkbox" checked={relay} onChange={(e) => setRelay(e.target.checked)} />
      {t("accounts.allowRelay")}
    </label>
  );
  const daysField = (
    <label className="field">
      {t("accounts.days")}
      <input type="number" min={1} max={90} value={days} onChange={(e) => setDays(e.target.value)} required />
    </label>
  );

  const shell = (
    title: string,
    confirmLabel: string,
    onConfirm: () => Promise<void>,
    children: ReactNode,
    danger = false,
  ) => (
    <ConfirmDialog
      title={title}
      confirmLabel={confirmLabel}
      danger={danger}
      blocked={confirmBlocked(open, input)}
      onClose={onClose}
      onConfirm={onConfirm}
    >
      {children}
    </ConfirmDialog>
  );
  const create = t("accounts.create");

  switch (open.kind) {
    case "invite":
      return shell(
        t("accounts.createInvite"),
        create,
        () => linked(name.trim()),
        <>
          {textField(t("accounts.name"))}
          {relayField}
          {daysField}
        </>,
      );
    case "account":
      return shell(
        t("accounts.createAccount"),
        create,
        done,
        <>
          {textField(t("accounts.name"))}
          {relayField}
        </>,
      );
    case "rename":
      return shell(t("accounts.rename"), t("accounts.save"), done, textField(t("accounts.name")));
    case "relayOn":
      return shell(
        t("accounts.relayOnTitle", { name: open.account.name }),
        t("accounts.relayOn"),
        done,
        <p>{t("accounts.relayOnBody")}</p>,
      );
    case "relayOff":
      return shell(
        t("accounts.relayOffTitle", { name: open.account.name }),
        t("accounts.relayOff"),
        done,
        <p>{t("accounts.relayOffBody", { count: open.account.devices.length })}</p>,
        true,
      );
    case "recovery":
      return shell(
        t("accounts.recovery"),
        create,
        () => linked(open.account.name),
        <>
          <p>{t("accounts.recoveryBody", { name: open.account.name })}</p>
          {daysField}
        </>,
      );
    case "relayDevice": {
      const note = relayDeviceNeedsRelay(open.account);
      return shell(
        t("accounts.relayDevice"),
        create,
        () => linked(name.trim(), note),
        <>
          {note && <p className="callout tone-warn">{note}</p>}
          {textField(t("accounts.deviceName"))}
        </>,
      );
    }
    case "delete":
      return shell(
        t("accounts.deleteTitle", { name: open.account.name }),
        t("accounts.delete"),
        done,
        <>
          <p>{t("accounts.deleteBody", { count: open.account.devices.length, rows: open.account.rows })}</p>
          {/* 이름의 이어진 공백까지 그대로 보여야 똑같이 넣는다. */}
          <p className="exact">
            <bdi>{open.account.name}</bdi>
          </p>
          {textField(t("accounts.deleteConfirm"))}
        </>,
        true,
      );
    case "move":
      return shell(
        `${t("accounts.move")} · ${open.device.name}`,
        t("accounts.move"),
        done,
        <label className="field">
          {t("accounts.moveTo")}
          <select value={target} onChange={(e) => setTarget(e.target.value)}>
            {others.map((a) => (
              <option key={a.id} value={a.id}>
                {a.name}
              </option>
            ))}
          </select>
        </label>,
      );
    case "revoke":
      return shell(
        t("accounts.revokeTitle", { name: open.device.name }),
        t("accounts.revoke"),
        async () => onDone(revokeNotice(open.device.name, await send<RevokeReply>())),
        <p>{t(open.device.access === "full" ? "accounts.revokeFull" : "accounts.revokeRelay")}</p>,
        true,
      );
    case "deleteInvite":
      return shell(
        t("accounts.inviteDeleteTitle", { name: inviteTitle(open.invite, list.accounts) }),
        t("accounts.delete"),
        done,
        <p>{t("accounts.inviteDeleteBody")}</p>,
        true,
      );
  }
}
