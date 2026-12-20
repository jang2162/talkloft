import { type RefObject, useCallback, useEffect, useId, useRef, useState } from "react";
import {
  commands,
  events,
  type FirstSyncView,
  type LinkCodeView,
  type SyncDevicesView,
  type SharedRelaysView,
  type SyncRelayOfferView,
  type SyncScope,
  type SyncView,
} from "../bindings";
import { commandErrorText } from "../format";
import { formatDateTime, t } from "../i18n/index.ts";
import { fromResult, type Load } from "./logic";
import { DisclosureBody } from "./Relay";
import {
  leaveScopes,
  offerStatusLine,
  offerVisible,
  relayWanted,
  settleDisconnect,
  sharedRelayLine,
} from "./relayLogic";
import { ErrorState, Header, Loading } from "./shared";
import {
  type ConnectOrigin,
  connectInputOk,
  connectOrigin,
  firstSyncLine,
  flowAfterUnlock,
  keyTrouble,
  MIN_PASSPHRASE_CHARS,
  overwrittenText,
  passphraseOk,
  recoveryLinkOk,
  rotateReady,
  scopeName,
  scopeNote,
  statusSummary,
  stepAfterScopes,
} from "./syncLogic";
import { ConfirmButton, ConfirmStep, Group, type Notice, NoticeLine, Row, StatusDot, Switch } from "./ui";

/**
 * 「동기화」(D-71 「데스크톱에서 보이는 것」). 연결 전에는 「서버에 연결」 카드와 「복구 초대로 되찾기」(D-79), 붙은 뒤 연결
 * 흐름(② 몫 → ③ 복구 암호문구 → ④ 첫 동기화), 그 뒤에는 상태·몫·기기·새 기기 연결·키 바꾸기·연결 끊기다. 이 기기에 맞는
 * 동기화 키가 없으면(다른 기기가 키를 바꿈, 복구 암호문구가 틀림) 맨 위에 「동기화 키 되찾기」를 보인다. 상태는 설정 DB 만 읽는다(`sync_status`). 서버에
 * 묻는 것은 누를 때(지금 동기화, 기기 목록, 연결 코드)와 셸의 타이머뿐이다(규칙 11).
 */
export function Sync() {
  const [load, setLoad] = useState<Load<SyncView>>({ state: "loading" });
  const [flow, setFlow] = useState<Flow | null>(null);
  const [origin, setOrigin] = useState<ConnectOrigin>("invite");
  const [notice, setNotice] = useState<Notice | null>(null);
  // 연결 흐름에서 릴레이를 쓴 결과. 흐름의 다음 단계가 `notice` 를 갈아도 남는다.
  const [relayNotice, setRelayNotice] = useState<Notice | null>(null);
  const read = useCallback(() => void commands.syncStatus().then((r) => setLoad(fromResult(r))), []);
  useEffect(() => {
    read();
    const off = events.syncChanged.listen(() => read());
    return () => void off.then((f) => f());
  }, [read]);
  if (load.state === "loading") return <Loading />;
  if (load.state === "error") return <ErrorState message={load.message} onRetry={read} />;
  return (
    <SyncScreen
      view={load.data}
      flow={flow}
      origin={origin}
      notice={notice}
      relayNotice={relayNotice}
      onRelayNotice={setRelayNotice}
      onView={(data) => setLoad({ state: "ready", data })}
      onFlow={(next, how) => {
        if (how) setOrigin(how);
        setFlow(next);
      }}
      onNotice={setNotice}
    />
  );
}

/** 화면 위의 알림. 누른 단추(끊기)는 아래일 수 있어 새 알림이 오면 보이는 자리까지 스크롤한다. */
function Notices({ notice, relayNotice }: { notice: Notice | null; relayNotice: Notice | null }) {
  const area = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (notice || relayNotice) area.current?.scrollIntoView({ block: "nearest" });
  }, [notice, relayNotice]);
  return (
    <div ref={area}>
      <NoticeLine notice={notice} />
      <NoticeLine notice={relayNotice} />
    </div>
  );
}

/**
 * 「동기화」 화면의 몸. 카드는 연결 상태·흐름 단계에 따라 통째로 갈리므로, 결과를 낸 카드가 곧바로 사라지는 결과 문구(복구
 * 암호문구 건너뜀의 D-71 경고, 복구 초대의 암호문구 오류, 키 되찾음, 연결 끊음)는 카드가 아니라 여기(`notice`)에 둔다 — 카드
 * 안에 두면 카드와 함께 지워져 사람이 보지 못한다. 카드가 그대로 남는 결과(지금 동기화, 키 바꾸기, 칸 오류)는 카드에 둔다.
 */
export function SyncScreen({
  view,
  flow,
  origin,
  notice,
  relayNotice,
  onView,
  onFlow,
  onNotice,
  onRelayNotice,
}: {
  view: SyncView;
  flow: Flow | null;
  origin: ConnectOrigin;
  notice: Notice | null;
  relayNotice: Notice | null;
  onView: (view: SyncView) => void;
  onFlow: (flow: Flow | null, origin?: ConnectOrigin) => void;
  onNotice: (notice: Notice | null) => void;
  onRelayNotice: (notice: Notice | null) => void;
}) {
  const text = t().sync;
  const unlocked = (data: SyncView, fresh: boolean | null) => {
    onView(data);
    onNotice({ tone: "ok", text: text.unlock.done });
    // 키가 아예 없던 새 기기(복구 초대 뒤 암호문구를 틀렸다)는 연결 코드로 붙을 때처럼 ②~④를 밟는다.
    const next = fresh == null ? null : flowAfterUnlock(fresh);
    if (next) onFlow(next, "link");
  };
  const disconnected = (data: SyncView, done: string) => {
    onView(data);
    onFlow(null);
    onRelayNotice(null);
    onNotice({ tone: "ok", text: done });
  };
  const failed = (data: SyncView, message: string) => {
    onView(data);
    if (!data.connection) {
      onFlow(null);
      onRelayNotice(null);
    }
    onNotice({ tone: "error", text: message });
  };
  return (
    <section>
      <Header title={text.title}>{text.intro}</Header>
      <Notices notice={notice} relayNotice={relayNotice} />
      {!view.connection ? (
        <>
          <ConnectCard
            onConnected={(data, how) => {
              onView(data);
              onNotice(null);
              onRelayNotice(null);
              onFlow("scopes", how);
            }}
          />
          <RecoverCard
            onRecovered={(data) => {
              onView(data);
              onNotice(null);
              onRelayNotice(null);
              // 복구본은 이미 서버에 있다 — ③(복구 암호문구 정하기)을 지나지 않는다.
              onFlow("scopes", "link");
            }}
            onWrongPassphrase={(data, message) => {
              onView(data);
              onNotice({ tone: "error", text: message });
            }}
          />
        </>
      ) : keyTrouble(view) === "missing" ? (
        <>
          <UnlockCard trouble="missing" onUnlocked={unlocked} />
          <Disconnect onView={onView} onDone={disconnected} onFailed={failed} />
        </>
      ) : flow ? (
        <ConnectFlow
          step={flow}
          origin={origin}
          view={view}
          onView={onView}
          onRelayNotice={onRelayNotice}
          onStep={(next, note) => {
            if (note) onNotice(note);
            onFlow(next);
          }}
        />
      ) : (
        <Connected
          view={view}
          onView={onView}
          onUnlocked={unlocked}
          onDisconnected={disconnected}
          onDisconnectFailed={failed}
          onRecoverySaved={() => onNotice(null)}
        />
      )}
      <p className="hint">{text.notBackup}</p>
    </section>
  );
}

type Flow = "scopes" | "recovery" | "first";

/** 연결 흐름 ①: 초대 링크나 연결 코드를 붙여 넣는다. 서버 주소 검사(https, 사설망의 http)는 셸이 한다. */
function ConnectCard({ onConnected }: { onConnected: (view: SyncView, origin: ConnectOrigin) => void }) {
  const text = t().sync.connect;
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = () => {
    setBusy(true);
    setError(null);
    void commands.syncConnect(input).then((r) => {
      setBusy(false);
      if (r.status === "ok") onConnected(r.data, connectOrigin(input));
      else setError(commandErrorText(r.error));
    });
  };
  return (
    <Group title={text.title} hint={text.hint}>
      <form
        className="inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <input
          type="text"
          autoComplete="off"
          spellCheck={false}
          aria-label={text.label}
          placeholder={text.placeholder}
          value={input}
          onChange={(e) => setInput(e.target.value)}
        />
        <button type="submit" disabled={busy || !connectInputOk(input)}>
          {busy ? text.connecting : text.submit}
        </button>
      </form>
      {error && <ErrorState message={error} />}
    </Group>
  );
}

/**
 * 「복구 초대로 되찾기」(D-79): 관리자의 복구 초대 링크와 복구 암호문구로 기존 계정에 붙어 키를 되찾는다. 암호문구가
 * 틀리면 이 기기는 키 없이 연결된 채로 남고(초대는 이미 썼다), 화면은 「동기화 키 되찾기」 카드로 다시 넣게 한다.
 */
function RecoverCard({
  onRecovered,
  onWrongPassphrase,
}: {
  onRecovered: (view: SyncView) => void;
  /** 붙었는데 암호문구가 틀렸다. 화면이 「동기화 키 되찾기」로 바뀌어 이 카드는 사라진다. */
  onWrongPassphrase: (view: SyncView, message: string) => void;
}) {
  const text = t().sync.recover;
  const [link, setLink] = useState("");
  const [passphrase, setPassphrase] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = () => {
    setBusy(true);
    setError(null);
    void commands.syncConnectRecovery(link, passphrase).then((r) => {
      setBusy(false);
      setPassphrase("");
      if (r.status === "ok") {
        onRecovered(r.data);
        return;
      }
      const message = commandErrorText(r.error);
      // 붙었는데 암호문구가 틀렸으면 연결된 상태다. 화면을 다시 읽어 「동기화 키 되찾기」로 간다.
      void commands.syncStatus().then((s) => {
        if (s.status === "ok" && s.data.connection) onWrongPassphrase(s.data, message);
        else setError(message);
      });
    });
  };
  return (
    <Group title={text.title} hint={text.hint}>
      <form
        className="inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <input
          type="text"
          autoComplete="off"
          spellCheck={false}
          aria-label={text.linkLabel}
          placeholder={text.linkPlaceholder}
          value={link}
          onChange={(e) => setLink(e.target.value)}
        />
        <input
          type="password"
          autoComplete="current-password"
          spellCheck={false}
          aria-label={text.passphraseLabel}
          value={passphrase}
          onChange={(e) => setPassphrase(e.target.value)}
        />
        <button type="submit" disabled={busy || !recoveryLinkOk(link) || !passphraseOk(passphrase)}>
          {busy ? text.working : text.submit}
        </button>
      </form>
      {error && <ErrorState message={error} />}
    </Group>
  );
}

/** 「동기화 키 되찾기」(D-79): 복구 암호문구로 서버의 복구본을 열어 이 기기의 키를 새로 둔다. */
function UnlockCard({
  trouble,
  onUnlocked,
}: {
  trouble: "changed" | "missing";
  /** 되찾음. 키 문제가 풀려 이 카드는 사라진다. `fresh` 는 키가 아예 없던 기기인가(「missing」일 때만 쓴다). */
  onUnlocked: (view: SyncView, fresh: boolean | null) => void;
}) {
  const text = t().sync.unlock;
  const [passphrase, setPassphrase] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = () => {
    setBusy(true);
    setError(null);
    void commands.syncRecoverKey(passphrase).then((r) => {
      setBusy(false);
      setPassphrase("");
      if (r.status === "ok") onUnlocked(r.data.status, trouble === "missing" ? r.data.fresh : null);
      else setError(commandErrorText(r.error));
    });
  };
  return (
    <Group title={text.title} hint={trouble === "changed" ? text.hintChanged : text.hintMissing}>
      <form
        className="inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <input
          type="password"
          autoComplete="current-password"
          spellCheck={false}
          aria-label={t().sync.recover.passphraseLabel}
          value={passphrase}
          onChange={(e) => setPassphrase(e.target.value)}
        />
        <button type="submit" disabled={busy || !passphraseOk(passphrase)}>
          {busy ? text.working : text.submit}
        </button>
      </form>
      {error && <ErrorState message={error} />}
    </Group>
  );
}

/**
 * 연결 흐름 ②~④. ③은 초대로 붙은 첫 기기만이다(`stepAfterScopes`). 흐름을 떠나면(화면을 옮김) 셸에 알려 기다리던
 * 타이머를 다시 켠다 — 첫 동기화는 기본(합치기)으로 돈다. ④를 마친 뒤의 알림은 아무것도 하지 않는다.
 */
function ConnectFlow({
  step,
  origin,
  view,
  onView,
  onStep,
  onRelayNotice,
}: {
  step: Flow;
  origin: ConnectOrigin;
  view: SyncView;
  onView: (view: SyncView) => void;
  /** 다음 단계로. ③의 결과 문구는 ③ 카드가 사라지므로 함께 넘긴다. */
  onStep: (step: Flow | null, notice?: Notice) => void;
  onRelayNotice: (notice: Notice | null) => void;
}) {
  const text = t().sync.steps;
  useEffect(() => () => void commands.syncLeaveFlow(), []);
  // 「이 서버의 릴레이도 쓰기」의 제안. 묻는 중에는 `null` 이고, 묻지 못해도 동기화 연결은 잇는다.
  const [offer, setOffer] = useState<SyncRelayOfferView | null>(null);
  const [choice, setChoice] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (step !== "scopes") return;
    void commands.syncRelayOffer().then((r) => setOffer(r.status === "ok" ? r.data : { status: "none", code: "command" }));
  }, [step]);
  const next = () => {
    setBusy(true);
    // 「다음」을 눌러야 릴레이를 쓴다(규칙 6).
    void leaveScopes(relayWanted(offer, choice), commands.syncUseRelay).then((notice) => {
      setBusy(false);
      onRelayNotice(notice);
      onStep(stepAfterScopes(origin));
    });
  };
  if (step === "scopes") {
    return (
      <>
        <ScopeList view={view} onView={onView} title={text.scopes} hint={text.scopesHint} />
        <RelayOfferChoice offer={offer} checked={relayWanted(offer, choice)} onChange={setChoice} />
        <div className="actions">
          <button type="button" disabled={busy} onClick={next}>
            {busy ? t().relay.syncRelay.using : text.next}
          </button>
        </div>
      </>
    );
  }
  if (step === "recovery") {
    return (
      <RecoveryForm title={text.recovery} hint={text.recoveryHint} onDone={(notice) => onStep("first", notice)} skippable />
    );
  }
  return <FirstSync onDone={(data) => { onView(data); onStep(null); }} />;
}

/** 연결 흐름의 「이 서버의 릴레이도 쓰기」와 전송 표시. 제안이 없으면 묻는 중이나 실패의 한 줄만 보인다. */
export function RelayOfferChoice({
  offer,
  checked,
  onChange,
}: {
  offer: SyncRelayOfferView | null;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  if (!offerVisible(offer)) {
    const line = offerStatusLine(offer);
    return line ? (
      <p className="hint" role="status">
        {line}
      </p>
    ) : null;
  }
  const text = t().relay.syncRelay;
  return (
    <Group title={text.title}>
      <label className="check">
        <input type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} />
        <span>{text.choose}</span>
      </label>
      <p className="hint">{t().relay.integrated.profilesBeforeConnect}</p>
      <DisclosureBody disclosure={offer.disclosure} />
    </Group>
  );
}

/** 연결 흐름 ④: 서버 값과 이 기기 값을 견준 수를 보이고 합치기·바꾸기를 고른다. 기본은 합치기다. */
function FirstSync({ onDone }: { onDone: (view: SyncView) => void }) {
  const text = t().sync.steps;
  const [preview, setPreview] = useState<Load<FirstSyncView>>({ state: "loading" });
  const [mode, setMode] = useState<"merge" | "replace">("merge");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const readPreview = useCallback(() => void commands.syncPreviewFirst().then((r) => setPreview(fromResult(r))), []);
  useEffect(() => readPreview(), [readPreview]);
  const start = () => {
    setBusy(true);
    setError(null);
    void commands.syncFirst(preview.state === "ready" && preview.data.server_rows === 0 ? "merge" : mode).then((r) => {
      setBusy(false);
      if (r.status === "ok") onDone(r.data.status);
      else setError(commandErrorText(r.error));
    });
  };
  if (preview.state === "loading") return <Loading />;
  if (preview.state === "error") return <ErrorState message={preview.message} onRetry={readPreview} />;
  const data = preview.data;
  const empty = data.server_rows === 0;
  return (
    <Group title={text.first} hint={empty ? text.firstEmpty : text.firstHint}>
      {!empty && (
        <fieldset className="sync-choices">
          {(["merge", "replace"] as const).map((choice) => (
            <label key={choice} className="check">
              <input type="radio" name="first-sync" checked={mode === choice} onChange={() => setMode(choice)} />
              <span>
                {choice === "merge" ? text.merge : text.replace}
                <ul className="hint">
                  <li>{choice === "merge" ? text.mergeHint : text.replaceHint}</li>
                  {(choice === "merge" ? data.merge : data.replace).map((scope) => (
                    <li key={scope.scope}>{firstSyncLine(scope)}</li>
                  ))}
                  {choice === "replace" && <li>{text.replaceKeepsLanguage}</li>}
                </ul>
                {choice === "merge" && data.language_hide_at_risk && (
                  <p className="callout tone-warn">{text.languageHideAtRisk}</p>
                )}
              </span>
            </label>
          ))}
        </fieldset>
      )}
      <div className="actions">
        <button type="button" disabled={busy} onClick={start}>
          {text.start}
        </button>
      </div>
      {error && <ErrorState message={error} />}
    </Group>
  );
}

/** 몫별 켜짐·꺼짐과 보류 사유. 켜면 다음 동기화가 그 몫의 서버 값을 처음부터 받는다. */
function ScopeList({
  view,
  onView,
  title,
  hint,
}: {
  view: SyncView;
  onView: (view: SyncView) => void;
  title: string;
  hint?: string;
}) {
  const text = t().sync;
  const [error, setError] = useState<string | null>(null);
  const toggle = (scope: SyncScope, enabled: boolean) => {
    setError(null);
    void commands.syncSetScope(scope, enabled).then((r) => {
      if (r.status === "ok") onView(r.data);
      else setError(commandErrorText(r.error));
    });
  };
  return (
    <Group title={title} hint={hint}>
      {view.scopes.map((scope) => {
        return (
          <Row
            key={scope.scope}
            label={scopeName(scope.scope)}
            hint={text.scopeHints[scope.scope]}
            note={scopeNote(scope)}
          >
            <Switch checked={scope.enabled} onChange={(next) => toggle(scope.scope, next)} label={scopeName(scope.scope)} />
          </Row>
        );
      })}
      <p className="hint">{text.notSynced}</p>
      {error && <ErrorState message={error} />}
    </Group>
  );
}

/**
 * 연결 흐름 ③과 「복구 암호문구 바꾸기」. 암호문구는 이 칸에만 있고 명령으로 바로 넘긴다. 흐름 안(`onDone` 이 있음)에서는
 * 정하거나 건너뛰면 이 카드가 ④로 바뀌므로 결과 문구를 부르는 쪽에 넘긴다. 「바꾸기」(`onDone` 없음)는 서버의 복구본을
 * 덮어 앞 암호문구를 못 쓰게 하므로 한 번 더 묻는다.
 */
function RecoveryForm({
  title,
  hint,
  onDone,
  onSaved,
  skippable,
}: {
  title: string;
  hint: string;
  onDone?: (notice: Notice) => void;
  /** 「바꾸기」로 저장함. 흐름 ③에서 건너뛴 경고가 화면 머리에 남아 있으면 이제 맞지 않으므로 부르는 쪽이 지운다. */
  onSaved?: () => void;
  skippable?: boolean;
}) {
  const text = t().sync.steps;
  const [value, setValue] = useState("");
  const [busy, setBusy] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<Notice | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const ok = passphraseOk(value);
  const finish = (notice: Notice) => {
    if (onDone) onDone(notice);
    else setDone(notice);
  };
  const save = () => {
    setBusy(true);
    setError(null);
    setDone(null);
    void commands.syncSetRecovery(value).then((r) => {
      setBusy(false);
      setConfirming(false);
      if (r.status === "ok") {
        setValue("");
        onSaved?.();
        finish({ tone: "ok", text: text.recoverySaved });
      } else setError(commandErrorText(r.error));
    });
  };
  const submit = () => {
    if (!ok || busy) return;
    if (onDone) save();
    else setConfirming(true);
  };
  return (
    <Group title={title} hint={hint}>
      <form
        className="inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <input
          ref={input}
          type="password"
          autoComplete="new-password"
          spellCheck={false}
          aria-label={text.recoveryLabel}
          disabled={confirming}
          value={value}
          onChange={(e) => setValue(e.target.value)}
        />
        {!confirming && (
          <button type="submit" disabled={busy || !ok}>
            {text.recoverySave}
          </button>
        )}
        {skippable && (
          <button
            type="button"
            className="secondary"
            disabled={busy}
            onClick={() => finish({ tone: "warn", text: text.recoverySkipped })}
          >
            {text.recoverySkip}
          </button>
        )}
      </form>
      {confirming && (
        <ConfirmStep
          message={t().sync.recovery.confirm}
          confirm={t().sync.recovery.yes}
          busy={busy}
          returnFocus={input}
          onConfirm={save}
          onCancel={() => setConfirming(false)}
        />
      )}
      {value && !ok && <p className="hint">{text.recoveryTooShort(MIN_PASSPHRASE_CHARS)}</p>}
      <NoticeLine notice={done} />
      {error && <ErrorState message={error} />}
    </Group>
  );
}

/** 연결 뒤: 상태 줄과 「지금 동기화」, 몫, 기기, 새 기기 연결, 복구 암호문구, 연결 끊기. */
function Connected({
  view,
  onView,
  onUnlocked,
  onDisconnected,
  onDisconnectFailed,
  onRecoverySaved,
}: {
  view: SyncView;
  onView: (view: SyncView) => void;
  onUnlocked: (view: SyncView, fresh: boolean | null) => void;
  onDisconnected: (view: SyncView, done: string) => void;
  onDisconnectFailed: (view: SyncView, message: string) => void;
  onRecoverySaved: () => void;
}) {
  const text = t().sync;
  const summary = statusSummary(view);
  const overwritten = overwrittenText(view.overwritten);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ tone: "ok" | "error"; text: string } | null>(null);
  const syncNow = () => {
    setBusy(true);
    setMessage(null);
    void commands.syncNow().then((r) => {
      setBusy(false);
      if (r.status === "ok") {
        onView(r.data.status);
        setMessage({ tone: "ok", text: text.status.done });
      } else setMessage({ tone: "error", text: commandErrorText(r.error) });
    });
  };
  const trouble = keyTrouble(view);
  return (
    <>
      {trouble && <UnlockCard trouble={trouble} onUnlocked={onUnlocked} />}
      <Group title={text.status.title}>
        <Row label={text.status.server}>
          <code>{view.connection?.server_url}</code>
        </Row>
        <Row label={text.status.lastSynced}>
          <StatusDot tone={summary.tone} /> {summary.lastSynced}
        </Row>
        <Row label={text.status.pending}>{summary.pending}</Row>
        {summary.held > 0 && <Row label={text.status.held}>{summary.held}</Row>}
        {overwritten && <p className="callout tone-info">{overwritten}</p>}
        {view.rotating && <p className="callout tone-warn">{text.rotate.rotating}</p>}
        {view.last_error && (
          <p className="callout tone-error" role="alert">
            {text.lastError(commandErrorText({ kind: "sync", problem: view.last_error.problem }))}
          </p>
        )}
        <div className="actions">
          <button type="button" disabled={busy || view.running} onClick={syncNow}>
            {busy || view.running ? text.status.running : text.status.syncNow}
          </button>
        </div>
        {message && (
          <p className={`callout tone-${message.tone}`} role="status">
            {message.text}
          </p>
        )}
      </Group>
      <ScopeList view={view} onView={onView} title={text.steps.scopes} />
      <Devices />
      <LinkDevice />
      <RecoveryForm title={text.recovery.title} hint={text.recovery.hint} onSaved={onRecoverySaved} />
      <RotateKey onView={onView} />
      <Disconnect onView={onView} onDone={onDisconnected} onFailed={onDisconnectFailed} />
    </>
  );
}

/** 기기 목록. 서버에 묻는 일이라 누를 때만 읽는다. */
function Devices() {
  const text = t().sync.devices;
  const [devices, setDevices] = useState<Load<SyncDevicesView> | null>(null);
  const [error, setError] = useState<string | null>(null);
  const read = () => {
    setDevices({ state: "loading" });
    void commands.syncDevices().then((r) => setDevices(fromResult(r)));
  };
  const revoke = (id: string) => {
    setError(null);
    void commands.syncRevoke(id).then((r) => {
      if (r.status === "ok") read();
      else setError(commandErrorText(r.error));
    });
  };
  return (
    <Group title={text.title} hint={text.revokeHint}>
      {devices === null ? (
        <div className="actions">
          <button type="button" className="secondary" onClick={read}>
            {text.load}
          </button>
        </div>
      ) : devices.state === "loading" ? (
        <Loading />
      ) : devices.state === "error" ? (
        <ErrorState message={devices.message} onRetry={read} />
      ) : devices.data.devices.length === 0 ? (
        <p className="hint">{text.empty}</p>
      ) : (
        devices.data.devices.map((device) => (
          <Row
            key={device.device_id}
            label={device.this_device ? `${device.name} (${text.thisDevice})` : device.name}
            hint={device.last_seen_at == null ? undefined : text.lastSeen(formatDateTime(device.last_seen_at, { dateStyle: "medium", timeStyle: "short" }))}
          >
            {!device.this_device && (
              <ConfirmButton
                label={text.revoke}
                message={text.revokeConfirm(device.name)}
                confirm={text.revoke}
                onConfirm={() => revoke(device.device_id)}
              />
            )}
          </Row>
        ))
      )}
      <p className="hint">{text.relayNote}</p>
      {devices?.state === "ready" && devices.data.revoked_since_key_change > 0 && (
        <p className="callout tone-warn" role="status">
          {text.rotateAdvice(devices.data.revoked_since_key_change)}
        </p>
      )}
      {error && <ErrorState message={error} />}
    </Group>
  );
}

/**
 * 「동기화 키 바꾸기」(D-79). 복구 암호문구를 넣으면 새 키의 복구본도 둔다. 넣지 않고 바꾸려면 「없이 바꾸기」를 골라야
 * 한다 — 서버의 옛 복구본이 지워진다는 것을 사람이 알고 고르게. 화면 안에서 한 번 더 묻는다.
 */
function RotateKey({ onView }: { onView: (view: SyncView) => void }) {
  const text = t().sync.rotate;
  const [passphrase, setPassphrase] = useState("");
  const [noRecovery, setNoRecovery] = useState(false);
  const noRecoveryHint = useId();
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<string[] | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const ready = rotateReady(noRecovery, passphrase);
  const rotate = () => {
    setBusy(true);
    setError(null);
    void commands.syncRotateKey(noRecovery ? null : passphrase).then((r) => {
      setBusy(false);
      setConfirming(false);
      setPassphrase("");
      if (r.status !== "ok") {
        setError(commandErrorText(r.error));
        return;
      }
      onView(r.data.status);
      setDone(
        [
          text.done(r.data.key_version),
          r.data.recovery_set ? null : text.doneNoRecovery,
          r.data.sync_problem ? text.syncFailed : null,
        ].filter((line): line is string => line !== null),
      );
    });
  };
  return (
    <Group title={text.title} hint={text.hint}>
      <p className="callout tone-warn">{text.warn}</p>
      <form
        className="inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          // 칸의 Enter 도 단추와 같은 검사를 거친다. 이 폼에는 제출 단추가 없어 Enter 가 늘 여기로 온다.
          if (ready) setConfirming(true);
        }}
      >
        <input
          type="password"
          autoComplete="new-password"
          spellCheck={false}
          aria-label={text.passphraseLabel}
          disabled={noRecovery || confirming}
          value={passphrase}
          onChange={(e) => setPassphrase(e.target.value)}
        />
      </form>
      <p className="hint">{text.passphraseHint}</p>
      {!noRecovery && passphrase && !passphraseOk(passphrase) && (
        <p className="hint">{t().sync.steps.recoveryTooShort(MIN_PASSPHRASE_CHARS)}</p>
      )}
      <label className="check">
        <input
          type="checkbox"
          checked={noRecovery}
          disabled={confirming}
          aria-describedby={noRecoveryHint}
          onChange={(e) => setNoRecovery(e.target.checked)}
        />
        <span>{text.noRecovery}</span>
      </label>
      <p className="hint" id={noRecoveryHint}>
        {text.noRecoveryHint}
      </p>
      {confirming ? (
        <ConfirmStep
          message={text.confirm}
          confirm={busy ? text.working : text.yes}
          cancel={text.no}
          busy={busy}
          returnFocus={button}
          onConfirm={rotate}
          onCancel={() => setConfirming(false)}
        />
      ) : (
        <div className="actions">
          <button ref={button} type="button" className="secondary" disabled={!ready} onClick={() => setConfirming(true)}>
            {text.button}
          </button>
        </div>
      )}
      {done?.map((line) => (
        <p key={line} className="callout tone-ok" role="status">
          {line}
        </p>
      ))}
      {error && <ErrorState message={error} />}
    </Group>
  );
}

/** 「새 기기 연결」: 연결 코드(10분, 한 번)와 같은 내용의 QR. 화면을 떠나면 버린다. */
function LinkDevice() {
  const text = t().sync.link;
  const [code, setCode] = useState<LinkCodeView | null>(null);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const create = () => {
    setBusy(true);
    setError(null);
    setCopied(false);
    void commands.syncLinkCode().then((r) => {
      setBusy(false);
      if (r.status === "ok") setCode(r.data);
      else setError(commandErrorText(r.error));
    });
  };
  return (
    <Group title={text.title} hint={text.hint}>
      {code && (
        <div className="link-code">
          <svg
            className="link-qr"
            role="img"
            aria-label={text.qrLabel}
            viewBox={`-4 -4 ${code.size + 8} ${code.size + 8}`}
            shapeRendering="crispEdges"
          >
            <rect x={-4} y={-4} width={code.size + 8} height={code.size + 8} fill="#fff" />
            <path d={code.path} fill="#000" />
          </svg>
          <code className="link-text">{code.text}</code>
          <p className="hint">
            {code.expires_at != null && text.expires(formatDateTime(code.expires_at, { timeStyle: "short" }))}
          </p>
        </div>
      )}
      <div className="actions">
        <button type="button" disabled={busy} onClick={create}>
          {text.create}
        </button>
        {code && (
          <button
            type="button"
            className="secondary"
            onClick={() =>
              void commands.syncCopyLinkCode(code.text).then((r) => {
                if (r.status === "ok") setCopied(true);
                else setError(commandErrorText(r.error));
              })
            }
          >
            {copied ? text.copied : text.copy}
          </button>
        )}
      </div>
      {error && <ErrorState message={error} />}
    </Group>
  );
}

/**
 * 「연결 끊기」. 브라우저 확인 창 대신 화면 안에서 한 번 더 묻는다. 끊으면 화면이 「서버에 연결」 카드로 바뀌어 이 카드가
 * 사라지므로 결과 문구(서버에서 해제하지 못함 포함)는 부르는 쪽이 보인다. 실패해도 연결이 지워졌을 수 있어 같다. 같은 기기 토큰의 릴레이는 함께 끊기고, 못 끊으면
 * 까닭을 보이고 「그래도 끊기」를 받는다.
 */
function Disconnect({
  onView,
  onDone,
  onFailed,
}: {
  onView: (view: SyncView) => void;
  onDone: (view: SyncView, done: string) => void;
  onFailed: (view: SyncView, message: string) => void;
}) {
  const text = t().sync.disconnect;
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [shared, setShared] = useState<SharedRelaysView | null>(null);
  const [sharedError, setSharedError] = useState<string | null>(null);
  const [blocked, setBlocked] = useState<{ text: string; keys?: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const ask = () => {
    setConfirming(true);
    setShared(null);
    setSharedError(null);
    void commands.syncSharedRelays().then((r) => {
      if (r.status === "ok") setShared(r.data);
      else setSharedError(commandErrorText(r.error));
    });
  };
  const disconnect = (force: boolean) => {
    setBusy(true);
    setError(null);
    void commands.syncDisconnect(force).then(async (r) => {
      const settled = await settleDisconnect(r, force, commands.syncStatus);
      setBusy(false);
      setConfirming(false);
      setBlocked(null);
      if (settled.kind === "blocked") {
        setBlocked(settled);
        if (settled.view) onView(settled.view);
        return;
      }
      // 상태를 다시 읽지 못하면 화면이 바뀌지 않아 이 카드가 남는다. 그때는 카드에 결과를 둔다.
      if (!settled.view) {
        if (settled.kind === "done") setDone(settled.text);
        else setError(settled.text);
        return;
      }
      if (settled.kind === "done") onDone(settled.view, settled.text);
      else onFailed(settled.view, settled.text);
    });
  };
  return (
    <Group title={text.title} hint={text.hint}>
      {blocked !== null ? (
        <DisconnectBlocked reason={blocked.text} keys={blocked.keys} busy={busy} onForce={() => disconnect(true)} onCancel={() => setBlocked(null)} />
      ) : confirming ? (
        <DisconnectConfirm
          shared={shared}
          error={sharedError}
          busy={busy}
          returnFocus={button}
          onConfirm={() => disconnect(false)}
          onCancel={() => setConfirming(false)}
        />
      ) : (
        <div className="actions">
          <button ref={button} type="button" className="secondary" onClick={ask}>
            {text.button}
          </button>
        </div>
      )}
      {done && (
        <p className="callout tone-ok" role="status">
          {done}
        </p>
      )}
      {error && <ErrorState message={error} />}
    </Group>
  );
}

/** 끊기 확인. 함께 끊기는 릴레이의 목록이나 그 오류가 올 때까지 「끊기」를 잠근다. */
export function DisconnectConfirm({
  shared,
  error,
  busy,
  returnFocus,
  onConfirm,
  onCancel,
}: {
  shared: SharedRelaysView | null;
  error: string | null;
  busy: boolean;
  returnFocus?: RefObject<HTMLElement | null>;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const text = t().sync.disconnect;
  return (
    <>
      <SharedRelayNote shared={shared} error={error} />
      <ConfirmStep
        message={text.confirm}
        confirm={text.yes}
        cancel={text.no}
        busy={busy}
        waiting={shared === null && error === null}
        returnFocus={returnFocus}
        onConfirm={onConfirm}
        onCancel={onCancel}
      />
    </>
  );
}

/** 끊기 확인 앞의 「함께 끊기는 릴레이」. */
export function SharedRelayNote({ shared, error }: { shared: SharedRelaysView | null; error: string | null }) {
  const line = error ? t().sync.disconnect.sharedUnknown(error) : shared && sharedRelayLine(shared);
  return line ? <p className="callout tone-warn">{line}</p> : null;
}

/** 릴레이를 끊지 못해 동기화를 두었다. */
export function DisconnectBlocked({
  reason,
  keys,
  busy,
  onForce,
  onCancel,
}: {
  reason: string;
  /** 막히기 전에 끊은 릴레이로 키를 잃은 제공자의 안내. */
  keys?: string;
  busy: boolean;
  onForce: () => void;
  onCancel: () => void;
}) {
  const text = t().sync.disconnect;
  return (
    <>
      <p className="callout tone-error" role="alert">
        {text.blocked(reason)}
      </p>
      {keys && <p className="callout tone-warn">{keys}</p>}
      <p className="hint">{text.blockedHint}</p>
      <div className="actions">
        <button type="button" className="danger" disabled={busy} onClick={onForce}>
          {text.force}
        </button>
        <button type="button" className="secondary" disabled={busy} onClick={onCancel}>
          {text.no}
        </button>
      </div>
    </>
  );
}
