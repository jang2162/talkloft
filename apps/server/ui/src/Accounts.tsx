import {
  Alert,
  Button,
  Card,
  CardBody,
  CardHeader,
  Checkbox,
  EmptyState,
  Field,
  Heading,
  List,
  ListItem,
  NativeSelect,
  Stack,
  Text,
  TextInput,
} from "@develma/ui";
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import {
  afterChangeNotice,
  blockedReason,
  canMove,
  confirmBlocked,
  type DialogState,
  expiryText,
  type Input,
  inviteTitle,
  lastSeen,
  noticeAfterLink,
  relayDeviceNeedsRelay,
  requestFor,
  revokeNotice,
} from "./accountsLogic";
import { api, type ApiError } from "./api";
import { ConfirmDialog, FormDialog } from "./ConfirmDialog";
import { errorText } from "./format";
import { t } from "./i18n/index.ts";
import { LinkDialog } from "./LinkDialog";
import { Hint, Loading, PageHead } from "./Page";
import { AccountUsage, LimitDialog } from "./Usage";
import { monthText } from "./usageLogic";
import type {
  Account,
  Accounts as Data,
  InviteReply,
  LinkReply,
  Overview,
  RelayDeviceReply,
  RevokeReply,
} from "./types";

/** 한도 창은 입력이 여섯이라 다른 창과 따로 둔다. */
type Open = DialogState | { kind: "limits"; account: Account };

type Link = { title: string; reply: LinkReply; note: string | null };

/** 열 때, 「새로 고침」을 누를 때, 바꾼 뒤에만 읽는다. */
export function Accounts() {
  const [list, setList] = useState<Data | null>(null);
  const [overview, setOverview] = useState<Overview | null>(null);
  const [busy, setBusy] = useState(true);
  const [failed, setFailed] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [open, setOpen] = useState<Open | null>(null);
  const [link, setLink] = useState<Link | null>(null);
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
        api.get<Data>("/api/accounts"),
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
    if (notice && !open && !link) document.getElementById("accounts-notice")?.focus();
  }, [notice, open, link]);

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
        onOpen={(next) => {
          setNotice(null);
          setOpen(next);
        }}
      />
      {open?.kind === "limits" && list && (
        <LimitDialog
          account={open.account}
          resetsAt={list.resets_at}
          onClose={() => setOpen(null)}
          onDone={async () => {
            setNotice(afterChangeNotice(await load(true)));
            setOpen(null);
          }}
        />
      )}
      {open && open.kind !== "limits" && list && (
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
  list: Data | null;
  overview: Overview | null;
  busy: boolean;
  failed: string | null;
  notice: string | null;
  onRefresh: () => void;
  onOpen: (dialog: Open) => void;
};

export function AccountsView(props: ViewProps) {
  const { list, overview, busy, failed, notice, onRefresh, onOpen } = props;
  const now = Date.now();
  const noInvite = blockedReason(overview, "sync");
  const noDevice = blockedReason(overview, "relay");
  const reasons = [...new Set([noInvite, noDevice].filter((r) => r !== null))];

  // 쓴 적이 없으면 「마지막 접속」을 앞에 붙이지 않는다.
  const seen = (at: number | null) =>
    at === null ? lastSeen(now, at) : t("accounts.lastSeen", { when: lastSeen(now, at) });

  /** `of` 는 같은 이름의 단추가 여럿일 때 화면 낭독기가 가르는 대상이다. */
  const button = (
    label: string,
    dialog: Open,
    { of, blocked, danger }: { of?: string; blocked?: string | null; danger?: boolean } = {},
  ) => (
    <Button
      size={of === undefined ? "md" : "sm"}
      color={danger ? "danger" : "neutral"}
      // 목록이 없으면 창이 뜨지 않는다.
      disabled={!list || !!blocked}
      aria-label={of === undefined ? undefined : `${label}: ${of}`}
      aria-describedby={blocked ? "blocked" : undefined}
      onClick={() => onOpen(dialog)}
    >
      {label}
    </Button>
  );

  return (
    <Stack>
      <PageHead title={t("nav.accounts")}>
        {button(t("accounts.createInvite"), { kind: "invite" }, { blocked: noInvite })}
        {button(t("accounts.createAccount"), { kind: "account" })}
        <Button color="neutral" onClick={onRefresh} disabled={busy} disabledMode="aria">
          {t("overview.refresh")}
        </Button>
      </PageHead>
      {failed && (
        <Alert color="danger" live="assertive">
          {errorText(failed)}
        </Alert>
      )}
      {notice && (
        <Alert id="accounts-notice" tabIndex={-1} color="warn" live="polite">
          {notice}
        </Alert>
      )}
      {reasons.length > 0 && (
        <Alert color="info" id="blocked">
          {reasons.map((reason) => (
            <Text as="p" key={reason} color="inherit">
              {reason}
            </Text>
          ))}
        </Alert>
      )}
      {!list && busy && <Loading />}
      {list && (
        <>
          {list.accounts.length === 0 && <EmptyState size="sm" variant="outlined" title={t("accounts.empty")} />}
          {list.accounts.map((account) => (
            <Card key={account.id}>
              <CardHeader>
                <Heading level={2} size="title">
                  <bdi>{account.name}</bdi>
                </Heading>
              </CardHeader>
              <CardBody>
                <Stack gap="sm">
                  <ul className="facts">
                    <li>{seen(account.last_seen_at)}</li>
                    {!account.relay_enabled && <li>{t("accounts.relayBlocked")}</li>}
                    {!account.has_recovery_key && <li>{t("accounts.noRecovery")}</li>}
                  </ul>
                  <AccountUsage account={account} resetsAt={list.resets_at} />
                  {account.devices.length === 0 ? (
                    <Hint>{t("accounts.noDevices")}</Hint>
                  ) : (
                    <List wrap divider flush>
                      {account.devices.map((device) => (
                        <ListItem
                          key={device.id}
                          title={<bdi>{device.name}</bdi>}
                          action={
                            <>
                              {canMove(device, list.accounts) &&
                                button(t("accounts.move"), { kind: "move", account, device }, { of: device.name })}
                              {button(
                                t("accounts.revoke"),
                                { kind: "revoke", account, device },
                                { of: device.name, danger: true },
                              )}
                            </>
                          }
                        >
                          {t(device.access === "full" ? "accounts.full" : "accounts.relayOnly")} ·{" "}
                          {seen(device.last_seen_at)}
                          {monthText(device.usage) && <span className="used">{monthText(device.usage)}</span>}
                        </ListItem>
                      ))}
                    </List>
                  )}
                  {monthText(account.usage.gone) && (
                    <Hint>{t("usage.goneDevices", { used: monthText(account.usage.gone)! })}</Hint>
                  )}
                  <Stack direction="row" gap="sm" wrap>
                    {button(t("accounts.rename"), { kind: "rename", account }, { of: account.name })}
                    {button(t("limits.title"), { kind: "limits", account }, { of: account.name })}
                    {account.relay_enabled
                      ? button(t("accounts.relayOff"), { kind: "relayOff", account }, { of: account.name })
                      : button(t("accounts.relayOn"), { kind: "relayOn", account }, { of: account.name })}
                    {button(
                      t("accounts.relayDevice"),
                      { kind: "relayDevice", account },
                      { of: account.name, blocked: noDevice },
                    )}
                    {account.has_recovery_key &&
                      button(
                        t("accounts.recovery"),
                        { kind: "recovery", account },
                        { of: account.name, blocked: noInvite },
                      )}
                    {button(t("accounts.delete"), { kind: "delete", account }, { of: account.name, danger: true })}
                  </Stack>
                </Stack>
              </CardBody>
            </Card>
          ))}
          {list.invites.length > 0 && (
            <Card>
              <CardHeader>
                <Heading level={2} size="title">
                  {t("accounts.invites")}
                </Heading>
              </CardHeader>
              <CardBody>
                <List wrap divider flush>
                  {list.invites.map((invite) => {
                    const title = inviteTitle(invite, list.accounts);
                    return (
                      <ListItem
                        key={invite.id}
                        title={<bdi>{title}</bdi>}
                        action={button(
                          t("accounts.delete"),
                          { kind: "deleteInvite", invite },
                          { of: title, danger: true },
                        )}
                      >
                        {expiryText(now, invite)}
                      </ListItem>
                    );
                  })}
                </List>
              </CardBody>
            </Card>
          )}
        </>
      )}
    </Stack>
  );
}

type DialogProps = {
  open: DialogState;
  list: Data;
  onClose: () => void;
  /** 바꾼 것을 다시 읽고 창을 닫는다. */
  onDone: (notice?: string) => Promise<void>;
  onLink: (link: Link) => void;
};

/** 창 하나의 입력과 요청. 입력은 창과 함께 사라진다. */
export function AccountDialog({ open, list, onClose, onDone, onLink }: DialogProps) {
  const [input, setInput] = useState<Input>(() => ({
    name: open.kind === "rename" ? open.account.name : "",
    relay: true,
    days: "7",
    target: othersOf(open, list)[0]?.id ?? "",
  }));

  const send = <T,>() => {
    const { path, body } = requestFor(open, input);
    return api.post<T>(path, body);
  };
  const linked = async (of: string, note: string | null = null) => {
    const reply = await send<InviteReply | RelayDeviceReply | LinkReply>();
    onLink({ title: `${t("link.title")} · ${of}`, reply, note });
  };
  const onConfirm = async () => {
    switch (open.kind) {
      case "invite":
        return linked(input.name.trim());
      case "recovery":
        return linked(open.account.name);
      case "relayDevice":
        return linked(input.name.trim(), relayDeviceNeedsRelay(open.account));
      case "revoke":
        return onDone(revokeNotice(open.device.name, await send<RevokeReply>()));
      default:
        await send();
        return onDone();
    }
  };

  const { description, danger, fields, ...ask } = askOf(open, list, input, (next) =>
    setInput((now) => ({ ...now, ...next })),
  );
  const shared = { ...ask, onConfirm, onClose };
  return description === undefined ? (
    <FormDialog {...shared}>{fields}</FormDialog>
  ) : (
    <ConfirmDialog {...shared} description={description} danger={danger}>
      {fields}
    </ConfirmDialog>
  );
}

const othersOf = (open: DialogState, list: Data) =>
  list.accounts.filter((a) => !("account" in open) || a.id !== open.account.id);

/** `description` 이 있으면 묻는 창(`ConfirmDialog`), 없으면 입력 창(`FormDialog`)이다. */
type Ask = {
  title: string;
  confirmLabel: string;
  blocked?: boolean;
  description?: string;
  danger?: boolean;
  fields?: ReactNode;
};

/** 창의 문구와 입력 칸. 창은 서버에서 그려지지 않아 시험은 이것을 본다. */
export function askOf(open: DialogState, list: Data, input: Input, set: (next: Partial<Input>) => void): Ask {
  const nameField = (label: string) => (
    <Field label={label}>
      <TextInput value={input.name} onChange={(e) => set({ name: e.target.value })} required autoComplete="off" autoFocus />
    </Field>
  );
  const relayField = (
    <Checkbox isSelected={input.relay} onChange={(relay) => set({ relay })}>
      {t("accounts.allowRelay")}
    </Checkbox>
  );
  const daysField = (autoFocus = false) => (
    <Field label={t("accounts.days")}>
      <TextInput
        type="number"
        min={1}
        max={90}
        value={input.days}
        onChange={(e) => set({ days: e.target.value })}
        required
        autoFocus={autoFocus}
      />
    </Field>
  );
  const create = t("accounts.create");

  switch (open.kind) {
    case "invite":
      return {
        title: t("accounts.createInvite"),
        confirmLabel: create,
        fields: (
          <>
            {nameField(t("accounts.name"))}
            {relayField}
            {daysField()}
          </>
        ),
      };
    case "account":
      return {
        title: t("accounts.createAccount"),
        confirmLabel: create,
        fields: (
          <>
            {nameField(t("accounts.name"))}
            {relayField}
          </>
        ),
      };
    case "rename":
      return {
        title: t("accounts.rename"),
        confirmLabel: t("accounts.save"),
        fields: nameField(t("accounts.name")),
      };
    case "relayOn":
      return {
        title: t("accounts.relayOnTitle", { name: open.account.name }),
        confirmLabel: t("accounts.relayOn"),
        description: t("accounts.relayOnBody"),
      };
    case "relayOff":
      return {
        title: t("accounts.relayOffTitle", { name: open.account.name }),
        confirmLabel: t("accounts.relayOff"),
        description: t("accounts.relayOffBody", { count: open.account.devices.length }),
        danger: true,
      };
    case "recovery":
      return {
        title: t("accounts.recovery"),
        confirmLabel: create,
        fields: (
          <>
            <Text as="p">{t("accounts.recoveryBody", { name: open.account.name })}</Text>
            {daysField(true)}
          </>
        ),
      };
    case "relayDevice": {
      const note = relayDeviceNeedsRelay(open.account);
      return {
        title: t("accounts.relayDevice"),
        confirmLabel: create,
        fields: (
          <>
            {note && <Alert color="warn">{note}</Alert>}
            {nameField(t("accounts.deviceName"))}
          </>
        ),
      };
    }
    case "delete":
      return {
        title: t("accounts.deleteTitle", { name: open.account.name }),
        confirmLabel: t("accounts.delete"),
        description: t("accounts.deleteBody", { count: open.account.devices.length, rows: open.account.rows }),
        danger: true,
        blocked: confirmBlocked(open, input),
        fields: (
          <>
            {/* 이름의 이어진 공백까지 그대로 보여야 똑같이 넣는다. */}
            <Text as="p" weight="bold">
              <bdi className="exact">{open.account.name}</bdi>
            </Text>
            {nameField(t("accounts.deleteConfirm"))}
          </>
        ),
      };
    case "move":
      return {
        title: `${t("accounts.move")} · ${open.device.name}`,
        confirmLabel: t("accounts.move"),
        blocked: confirmBlocked(open, input),
        fields: (
          <Field label={t("accounts.moveTo")}>
            <NativeSelect value={input.target} onChange={(e) => set({ target: e.target.value })} autoFocus>
              {othersOf(open, list).map((a) => (
                <option key={a.id} value={a.id}>
                  {a.name}
                </option>
              ))}
            </NativeSelect>
          </Field>
        ),
      };
    case "revoke":
      return {
        title: t("accounts.revokeTitle", { name: open.device.name }),
        confirmLabel: t("accounts.revoke"),
        description: t(open.device.access === "full" ? "accounts.revokeFull" : "accounts.revokeRelay"),
        danger: true,
      };
    case "deleteInvite":
      return {
        title: t("accounts.inviteDeleteTitle", { name: inviteTitle(open.invite, list.accounts) }),
        confirmLabel: t("accounts.delete"),
        description: t("accounts.inviteDeleteBody"),
        danger: true,
      };
  }
}
