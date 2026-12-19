import { useCallback, useEffect, useRef, useState } from "react";
import {
  blockedReason,
  canDelete,
  canMove,
  type DialogState,
  expiryText,
  inviteTitle,
  lastSeen,
  oneAtATime,
  relayDeviceNeedsRelay,
  revokeNotice,
} from "./accountsLogic";
import { api, type ApiError } from "./api";
import { ConfirmDialog } from "./ConfirmDialog";
import { errorText } from "./format";
import { lang, t } from "./i18n/index.ts";
import { LinkDialog } from "./LinkDialog";
import type {
  Account,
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
  const [once] = useState(oneAtATime);
  const opener = useRef<HTMLElement | null>(null);
  const latest = useRef(0);

  /** 늦게 온 앞 답이 새 목록을 덮지 않는다. */
  const load = useCallback(async () => {
    const turn = ++latest.current;
    setBusy(true);
    try {
      const [accounts, server] = await Promise.all([
        api.get<List>("/api/accounts"),
        api.get<Overview>("/api/overview"),
      ]);
      if (turn !== latest.current) return;
      setList(accounts);
      setOverview(server);
      setFailed(null);
    } catch (error) {
      if (turn === latest.current) setFailed((error as ApiError).code);
    }
    if (turn === latest.current) setBusy(false);
  }, []);

  useEffect(() => void load(), [load]);

  // 창이 다 닫히면 누른 것으로 초점을 돌린다. 그것이 목록에서 사라졌으면 화면 제목이다.
  useEffect(() => {
    if (open || link || !opener.current) return;
    const to = opener.current.isConnected ? opener.current : document.querySelector<HTMLElement>("main h1");
    opener.current = null;
    to?.focus();
  }, [open, link]);

  return (
    <>
      <AccountsView
        list={list}
        overview={overview}
        busy={busy}
        failed={failed}
        notice={notice}
        onRefresh={() => {
          if (busy) return;
          setNotice(null);
          void load();
        }}
        onOpen={(next, from) => {
          opener.current = from;
          setNotice(null);
          setOpen(next);
        }}
        onRelayOn={(account) =>
          void once(async () => {
            setNotice(null);
            try {
              await api.post(`/api/accounts/${encodeURIComponent(account.id)}/update`, { relay_enabled: true });
              await load();
            } catch (error) {
              setFailed((error as ApiError).code);
            }
          })
        }
      />
      {open && list && (
        <AccountDialog
          open={open}
          list={list}
          onClose={() => setOpen(null)}
          onDone={async (message) => {
            await load();
            setNotice(message ?? null);
            setOpen(null);
          }}
          onLink={(next) => {
            setOpen(null);
            setLink(next);
            void load();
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
  onRefresh: () => void;
  onOpen: (dialog: DialogState, from: HTMLElement) => void;
  onRelayOn: (account: Account) => void;
};

export function AccountsView({ list, overview, busy, failed, notice, onRefresh, onOpen, onRelayOn }: ViewProps) {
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
      disabled={!!blocked}
      aria-label={of === undefined ? undefined : `${label}: ${of}`}
      aria-describedby={blocked ? "blocked" : undefined}
      onClick={(e) => onOpen(dialog, e.currentTarget)}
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
        <p className="callout tone-warn" role="status">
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
                  {account.relay_enabled ? (
                    button(t("accounts.relayOff"), { kind: "relayOff", account }, account.name)
                  ) : (
                    <button
                      type="button"
                      className="secondary"
                      aria-label={`${t("accounts.relayOn")}: ${account.name}`}
                      onClick={() => onRelayOn(account)}
                    >
                      {t("accounts.relayOn")}
                    </button>
                  )}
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
  const account = "account" in open ? open.account : null;
  const device = "device" in open ? open.device : null;
  const others = list.accounts.filter((a) => a.id !== account?.id);
  const [name, setName] = useState(open.kind === "rename" ? open.account.name : "");
  const [relay, setRelay] = useState(true);
  const [days, setDays] = useState("7");
  const [target, setTarget] = useState(others[0]?.id ?? "");

  const at = (path: string) => `/api/accounts/${encodeURIComponent(account?.id ?? "")}${path}`;
  const linkTitle = (of: string) => `${t("link.title")} · ${of}`;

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

  switch (open.kind) {
    case "invite":
      return (
        <ConfirmDialog
          title={t("accounts.createInvite")}
          confirmLabel={t("accounts.create")}
          onClose={onClose}
          onConfirm={async () => {
            const reply = await api.post<InviteReply>("/api/invites", {
              account_name: name,
              relay_enabled: relay,
              expires_in_days: Number(days),
            });
            onLink({ title: linkTitle(name.trim()), reply, note: null });
          }}
        >
          {textField(t("accounts.name"))}
          {relayField}
          {daysField}
        </ConfirmDialog>
      );
    case "account":
      return (
        <ConfirmDialog
          title={t("accounts.createAccount")}
          confirmLabel={t("accounts.create")}
          onClose={onClose}
          onConfirm={async () => {
            await api.post("/api/accounts", { name, relay_enabled: relay });
            await onDone();
          }}
        >
          {textField(t("accounts.name"))}
          {relayField}
        </ConfirmDialog>
      );
    case "rename":
      return (
        <ConfirmDialog
          title={t("accounts.rename")}
          confirmLabel={t("accounts.save")}
          onClose={onClose}
          onConfirm={async () => {
            await api.post(at("/update"), { name });
            await onDone();
          }}
        >
          {textField(t("accounts.name"))}
        </ConfirmDialog>
      );
    case "relayOff":
      return (
        <ConfirmDialog
          title={t("accounts.relayOffTitle", { name: open.account.name })}
          confirmLabel={t("accounts.relayOff")}
          danger
          onClose={onClose}
          onConfirm={async () => {
            await api.post(at("/update"), { relay_enabled: false });
            await onDone();
          }}
        >
          <p>{t("accounts.relayOffBody", { count: open.account.devices.length })}</p>
        </ConfirmDialog>
      );
    case "recovery":
      return (
        <ConfirmDialog
          title={t("accounts.recovery")}
          confirmLabel={t("accounts.create")}
          onClose={onClose}
          onConfirm={async () => {
            const reply = await api.post<LinkReply>(at("/recovery-invite"), { expires_in_days: Number(days) });
            onLink({ title: linkTitle(open.account.name), reply, note: null });
          }}
        >
          <p>{t("accounts.recoveryBody", { name: open.account.name })}</p>
          {daysField}
        </ConfirmDialog>
      );
    case "relayDevice": {
      const note = relayDeviceNeedsRelay(open.account);
      return (
        <ConfirmDialog
          title={t("accounts.relayDevice")}
          confirmLabel={t("accounts.create")}
          onClose={onClose}
          onConfirm={async () => {
            const reply = await api.post<RelayDeviceReply>(at("/relay-devices"), { name });
            onLink({ title: linkTitle(name.trim()), reply, note });
          }}
        >
          {note && <p className="callout tone-warn">{note}</p>}
          {textField(t("accounts.deviceName"))}
        </ConfirmDialog>
      );
    }
    case "delete":
      return (
        <ConfirmDialog
          title={t("accounts.deleteTitle", { name: open.account.name })}
          confirmLabel={t("accounts.delete")}
          danger
          blocked={!canDelete(name, open.account.name)}
          onClose={onClose}
          onConfirm={async () => {
            await api.post(at("/delete"), { confirm_name: name });
            await onDone();
          }}
        >
          <p>{t("accounts.deleteBody", { count: open.account.devices.length, rows: open.account.rows })}</p>
          {/* 이름의 이어진 공백까지 그대로 보여야 똑같이 넣는다. */}
          <p className="exact">
            <bdi>{open.account.name}</bdi>
          </p>
          {textField(t("accounts.deleteConfirm"))}
        </ConfirmDialog>
      );
    case "move":
      return (
        <ConfirmDialog
          title={`${t("accounts.move")} · ${device?.name}`}
          confirmLabel={t("accounts.move")}
          blocked={!target}
          onClose={onClose}
          onConfirm={async () => {
            await api.post(at(`/devices/${encodeURIComponent(device?.id ?? "")}/move`), { to_account: target });
            await onDone();
          }}
        >
          <label className="field">
            {t("accounts.moveTo")}
            <select value={target} onChange={(e) => setTarget(e.target.value)}>
              {others.map((a) => (
                <option key={a.id} value={a.id}>
                  {a.name}
                </option>
              ))}
            </select>
          </label>
        </ConfirmDialog>
      );
    case "revoke":
      return (
        <ConfirmDialog
          title={t("accounts.revokeTitle", { name: open.device.name })}
          confirmLabel={t("accounts.revoke")}
          danger
          onClose={onClose}
          onConfirm={async () => {
            const path = at(`/devices/${encodeURIComponent(open.device.id)}/revoke`);
            await onDone(revokeNotice(open.device.name, await api.post<RevokeReply>(path, {})));
          }}
        >
          <p>{t(open.device.access === "full" ? "accounts.revokeFull" : "accounts.revokeRelay")}</p>
        </ConfirmDialog>
      );
    case "deleteInvite":
      return (
        <ConfirmDialog
          title={t("accounts.inviteDeleteTitle", { name: inviteTitle(open.invite, list.accounts) })}
          confirmLabel={t("accounts.delete")}
          danger
          onClose={onClose}
          onConfirm={async () => {
            await api.post(`/api/invites/${encodeURIComponent(open.invite.id)}/delete`, {});
            await onDone();
          }}
        >
          <p>{t("accounts.inviteDeleteBody")}</p>
        </ConfirmDialog>
      );
  }
}
