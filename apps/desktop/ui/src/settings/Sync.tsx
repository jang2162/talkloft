import { useCallback, useEffect, useState } from "react";
import {
  commands,
  events,
  type FirstSyncView,
  type LinkCodeView,
  type SyncDevicesView,
  type SyncScope,
  type SyncView,
} from "../bindings";
import { commandErrorText } from "../format";
import { formatDateTime, t } from "../i18n/index.ts";
import { fromResult, type Load } from "./logic";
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
  scopeName,
  scopeNote,
  statusSummary,
  stepAfterScopes,
} from "./syncLogic";
import { Group, Row, StatusDot, Switch } from "./ui";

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
  const read = useCallback(() => void commands.syncStatus().then((r) => setLoad(fromResult(r))), []);
  useEffect(() => {
    read();
    const off = events.syncChanged.listen(() => read());
    return () => void off.then((f) => f());
  }, [read]);
  const text = t().sync;
  if (load.state === "loading") return <Loading />;
  if (load.state === "error") return <ErrorState message={load.message} onRetry={read} />;
  const view = load.data;
  const ready = (data: SyncView) => setLoad({ state: "ready", data });
  return (
    <section>
      <Header title={text.title}>{text.intro}</Header>
      {!view.connection ? (
        <>
          <ConnectCard
            onConnected={(data, how) => {
              ready(data);
              setOrigin(how);
              setFlow("scopes");
            }}
          />
          <RecoverCard
            onRecovered={(data) => {
              ready(data);
              // 복구본은 이미 서버에 있다 — ③(복구 암호문구 정하기)을 지나지 않는다.
              setOrigin("link");
              setFlow("scopes");
            }}
            onView={ready}
          />
        </>
      ) : keyTrouble(view) === "missing" ? (
        <>
          <UnlockCard
            trouble="missing"
            onView={ready}
            onUnlocked={(fresh) => {
              // 키가 아예 없던 새 기기(복구 초대 뒤 암호문구를 틀렸다)는 연결 코드로 붙을 때처럼 ②~④를 밟는다.
              const next = flowAfterUnlock(fresh);
              if (next) {
                setOrigin("link");
                setFlow(next);
              }
            }}
          />
          <Disconnect onDone={ready} />
        </>
      ) : flow ? (
        <ConnectFlow step={flow} origin={origin} view={view} onView={ready} onStep={setFlow} />
      ) : (
        <Connected view={view} onView={ready} />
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
  onView,
}: {
  onRecovered: (view: SyncView) => void;
  onView: (view: SyncView) => void;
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
      setError(commandErrorText(r.error));
      // 붙었는데 암호문구가 틀렸으면 연결된 상태다. 화면을 다시 읽어 「동기화 키 되찾기」로 간다.
      void commands.syncStatus().then((s) => {
        if (s.status === "ok" && s.data.connection) onView(s.data);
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
  onView,
  onUnlocked,
}: {
  trouble: "changed" | "missing";
  onView: (view: SyncView) => void;
  onUnlocked?: (fresh: boolean) => void;
}) {
  const text = t().sync.unlock;
  const [passphrase, setPassphrase] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState(false);
  const submit = () => {
    setBusy(true);
    setError(null);
    void commands.syncRecoverKey(passphrase).then((r) => {
      setBusy(false);
      setPassphrase("");
      if (r.status === "ok") {
        setDone(true);
        onView(r.data.status);
        onUnlocked?.(r.data.fresh);
      } else setError(commandErrorText(r.error));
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
      {done && (
        <p className="callout tone-ok" role="status">
          {text.done}
        </p>
      )}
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
}: {
  step: Flow;
  origin: ConnectOrigin;
  view: SyncView;
  onView: (view: SyncView) => void;
  onStep: (step: Flow | null) => void;
}) {
  const text = t().sync.steps;
  useEffect(() => () => void commands.syncLeaveFlow(), []);
  if (step === "scopes") {
    return (
      <>
        <ScopeList view={view} onView={onView} title={text.scopes} hint={text.scopesHint} />
        <div className="actions">
          <button type="button" onClick={() => onStep(stepAfterScopes(origin))}>
            {text.next}
          </button>
        </div>
      </>
    );
  }
  if (step === "recovery") {
    return <RecoveryForm title={text.recovery} hint={text.recoveryHint} onDone={() => onStep("first")} skippable />;
  }
  return <FirstSync onDone={(data) => { onView(data); onStep(null); }} />;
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

/** 연결 흐름 ③과 「복구 암호문구 바꾸기」. 암호문구는 이 칸에만 있고 명령으로 바로 넘긴다. */
function RecoveryForm({
  title,
  hint,
  onDone,
  skippable,
}: {
  title: string;
  hint: string;
  onDone: () => void;
  skippable?: boolean;
}) {
  const text = t().sync.steps;
  const [value, setValue] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<"saved" | "skipped" | null>(null);
  const ok = passphraseOk(value);
  const save = () => {
    setBusy(true);
    setError(null);
    void commands.syncSetRecovery(value).then((r) => {
      setBusy(false);
      if (r.status === "ok") {
        setValue("");
        setDone("saved");
        onDone();
      } else setError(commandErrorText(r.error));
    });
  };
  return (
    <Group title={title} hint={hint}>
      <form
        className="inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
      >
        <input
          type="password"
          autoComplete="new-password"
          spellCheck={false}
          aria-label={text.recoveryLabel}
          value={value}
          onChange={(e) => setValue(e.target.value)}
        />
        <button type="submit" disabled={busy || !ok}>
          {text.recoverySave}
        </button>
        {skippable && (
          <button
            type="button"
            className="secondary"
            disabled={busy}
            onClick={() => {
              setDone("skipped");
              onDone();
            }}
          >
            {text.recoverySkip}
          </button>
        )}
      </form>
      {value && !ok && <p className="hint">{text.recoveryTooShort(MIN_PASSPHRASE_CHARS)}</p>}
      {done === "saved" && (
        <p className="callout tone-ok" role="status">
          {text.recoverySaved}
        </p>
      )}
      {done === "skipped" && (
        <p className="callout tone-warn" role="status">
          {text.recoverySkipped}
        </p>
      )}
      {error && <ErrorState message={error} />}
    </Group>
  );
}

/** 연결 뒤: 상태 줄과 「지금 동기화」, 몫, 기기, 새 기기 연결, 복구 암호문구, 연결 끊기. */
function Connected({ view, onView }: { view: SyncView; onView: (view: SyncView) => void }) {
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
      {trouble && <UnlockCard trouble={trouble} onView={onView} />}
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
      <RecoveryForm title={text.recovery.title} hint={text.recovery.hint} onDone={() => {}} />
      <RotateKey onView={onView} />
      <Disconnect onDone={(data) => onView(data)} />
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
              <button type="button" className="secondary" onClick={() => revoke(device.device_id)}>
                {text.revoke}
              </button>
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
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<string[] | null>(null);
  const ready = noRecovery || passphraseOk(passphrase);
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
          setConfirming(true);
        }}
      >
        <input
          type="password"
          autoComplete="new-password"
          spellCheck={false}
          aria-label={text.passphraseLabel}
          disabled={noRecovery}
          value={passphrase}
          onChange={(e) => setPassphrase(e.target.value)}
        />
      </form>
      <p className="hint">{text.passphraseHint}</p>
      {!noRecovery && passphrase && !passphraseOk(passphrase) && (
        <p className="hint">{t().sync.steps.recoveryTooShort(MIN_PASSPHRASE_CHARS)}</p>
      )}
      <label className="check">
        <input type="checkbox" checked={noRecovery} onChange={(e) => setNoRecovery(e.target.checked)} />
        <span>{text.noRecovery}</span>
      </label>
      <div className="actions">
        {confirming ? (
          <>
            <span>{text.confirm}</span>
            <button type="button" className="danger" disabled={busy} onClick={rotate}>
              {busy ? text.working : text.yes}
            </button>
            <button type="button" className="secondary" disabled={busy} onClick={() => setConfirming(false)}>
              {text.no}
            </button>
          </>
        ) : (
          <button type="button" className="secondary" disabled={!ready} onClick={() => setConfirming(true)}>
            {text.button}
          </button>
        )}
      </div>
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

/** 「연결 끊기」. 브라우저 확인 창 대신 화면 안에서 한 번 더 묻는다. */
function Disconnect({ onDone }: { onDone: (view: SyncView) => void }) {
  const text = t().sync.disconnect;
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const disconnect = () => {
    setBusy(true);
    setError(null);
    void commands.syncDisconnect().then((r) => {
      setBusy(false);
      setConfirming(false);
      if (r.status !== "ok") {
        setError(commandErrorText(r.error));
        return;
      }
      setDone(r.data ? text.done : text.doneNotRevoked);
      void commands.syncStatus().then((s) => {
        if (s.status === "ok") onDone(s.data);
      });
    });
  };
  return (
    <Group title={text.title} hint={text.hint}>
      <div className="actions">
        {confirming ? (
          <>
            <span>{text.confirm}</span>
            <button type="button" className="danger" disabled={busy} onClick={disconnect}>
              {text.yes}
            </button>
            <button type="button" className="secondary" disabled={busy} onClick={() => setConfirming(false)}>
              {text.no}
            </button>
          </>
        ) : (
          <button type="button" className="secondary" onClick={() => setConfirming(true)}>
            {text.button}
          </button>
        )}
      </div>
      {done && (
        <p className="callout tone-ok" role="status">
          {done}
        </p>
      )}
      {error && <ErrorState message={error} />}
    </Group>
  );
}
