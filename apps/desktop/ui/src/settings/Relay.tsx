import { useCallback, useEffect, useRef, useState } from "react";
import {
  commands,
  events,
  type PipelineDisclosureView,
  type RelayCheckView,
  type RelayScreenView,
  type SyncRelayOfferView,
} from "../bindings";
import { commandErrorText } from "../format";
import { t } from "../i18n/index.ts";
import { fromResult, type Load } from "./logic";
import {
  askSyncRelay,
  checkLine,
  connectInputOk,
  disclosureLines,
  disconnectNotes,
  gatewayReplaceText,
  gatewayUsersLine,
  integratedProfilesLine,
  linkFailureLines,
  offerNoneText,
  relayConnectedLines,
  showSyncRelayButton,
} from "./relayLogic";
import { ErrorState, Header, Loading } from "./shared";
import { type SaveResult, SaveNote } from "./useScreen";
import { ConfirmStep, Group, type Notice, NoticeLine, Row, StatusDot, Switch } from "./ui";

/**
 * 「릴레이」(D-74 「기기 쪽 설정과 화면」). 연결 전에는 「릴레이에 연결」 카드(연결 링크 붙여넣기), 연결 뒤에는 연결 상태와
 * 「연결 확인」, 「통합 처리로 받아쓰기」, 전송 표시, 다른 링크로 다시 연결, 연결 끊기와 해제 안내다. 화면 값은 설정 DB 만 읽고
 * (`relay_screen`), 릴레이에 묻는 것은 화면을 연 때 한 번과 「연결 확인」을 누를 때뿐이다(규칙 11). 동기화에 연결했으면
 * 「동기화 서버의 릴레이 쓰기」가 더 있고, 동기화 서버에는 그 단추를 누를 때만 묻는다(D-91).
 */
export function Relay() {
  const [load, setLoad] = useState<Load<RelayScreenView>>({ state: "loading" });
  const [check, setCheck] = useState<RelayCheckView | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  // 동기화와 같은 기기 토큰을 쓰는 릴레이. 읽기 전이나 읽지 못했으면 `null`.
  const [shared, setShared] = useState<string[] | null>(null);
  // 동기화 서버의 릴레이를 쓰는 중인가. 묻기 전에는 `null`. 네트워크를 쓰지 않는다.
  const [inUse, setInUse] = useState<boolean | null>(null);
  const read = useCallback(() => void commands.relayScreen().then((r) => setLoad(fromResult(r))), []);
  useEffect(() => {
    read();
    const off = events.configReloaded.listen(() => read());
    return () => void off.then((f) => f());
  }, [read]);
  const connected = load.state === "ready" && load.data.relay != null;
  // 화면을 연 때 한 번 묻는다(D-74 「업스트림 상태(그 화면을 연 때의 /v1/info 한 번)」).
  useEffect(() => {
    if (connected) void commands.relayCheck().then((r) => r.status === "ok" && setCheck(r.data));
  }, [connected]);
  const data = load.state === "ready" ? load.data : null;
  useEffect(() => {
    if (!data) return;
    if (!data.sync_connected) {
      setShared(null);
      setInUse(null);
      return;
    }
    return askSyncRelay(
      { shared: commands.syncSharedRelays, inUse: commands.syncRelayInUse },
      { shared: setShared, inUse: setInUse },
    );
  }, [data]);
  if (load.state === "loading") return <Loading />;
  if (load.state === "error") return <ErrorState message={load.message} onRetry={read} />;
  return (
    <RelayScreen
      view={load.data}
      check={check}
      notice={notice}
      shared={shared}
      inUse={inUse}
      onView={(data) => setLoad({ state: "ready", data })}
      onCheck={setCheck}
      onNotice={setNotice}
    />
  );
}

/**
 * 「릴레이」 화면의 몸. 처음 연결하면 「릴레이에 연결」 카드가 연결 뒤 카드들로 통째로 바뀌므로, 그 카드의 결과 문구는
 * 카드가 아니라 여기(`notice`)에 둔다 — 카드 안에 두면 카드와 함께 지워진다. 「다른 링크로 다시 연결」 카드는 남으므로
 * 그 결과는 카드에 둔다.
 */
export function RelayScreen({
  view,
  check,
  notice,
  shared,
  inUse,
  onView,
  onCheck,
  onNotice,
}: {
  view: RelayScreenView;
  check: RelayCheckView | null;
  notice: Notice | null;
  shared: string[] | null;
  inUse: boolean | null;
  onView: (view: RelayScreenView) => void;
  onCheck: (check: RelayCheckView | null) => void;
  onNotice: (notice: Notice | null) => void;
}) {
  const text = t().relay;
  // 설정이 이미 바뀐 뒤의 실패. 카드가 갈릴 수 있어 화면 머리에 알린다.
  const changed = (data: RelayScreenView, message: string) => {
    onCheck(null);
    onView(data);
    onNotice({ tone: "error", text: message });
  };
  return (
    <section>
      <Header title={text.title}>{text.intro}</Header>
      <NoticeLine notice={notice} />
      {showSyncRelayButton(view, inUse) && (
        <SyncRelayCard
          onConnected={(data, done) => {
            onCheck(null);
            onView(data);
            onNotice(done);
          }}
          onChanged={changed}
        />
      )}
      {!view.relay ? (
        <ConnectCard
          title={text.connect.title}
          hint={text.connect.hint}
          note={text.integrated.profilesBeforeConnect}
          onChanged={changed}
          onConnected={(data, done) => {
            onCheck(null);
            onView(data);
            onNotice({ tone: "ok", text: done });
          }}
        />
      ) : (
        <>
          <Status view={view} check={check} synced={!!view.relay && !!shared?.includes(view.relay.id)} onCheck={onCheck} />
          <Integrated view={view} onView={onView} />
          <Disclosure view={view} check={check} />
          <ConnectCard
            title={text.connect.replaceTitle}
            hint={text.connect.replaceHint}
            note={null}
            onChanged={changed}
            onConnected={(data) => {
              onCheck(null);
              onView(data);
              onNotice(null);
            }}
          />
          <Disconnect
            view={view}
            shared={shared}
            onDone={(data) => {
              onCheck(null);
              onView(data);
              onNotice(null);
            }}
          />
        </>
      )}
    </section>
  );
}

/** 연결 링크를 붙여 넣는다. 꼴·주소 검사(https, 사설망의 http)는 셸이 하고 거절은 칸 옆 오류다. */
function ConnectCard({
  title,
  hint,
  note,
  onConnected,
  onChanged,
}: {
  title: string;
  hint: string;
  note: string | null;
  /** 연결하지 못했지만 설정은 바뀌었다. */
  onChanged: (view: RelayScreenView, message: string) => void;
  /** `done` 은 결과 문구. 처음 연결이면 이 카드가 사라지므로 부르는 쪽이 보인다. */
  onConnected: (view: RelayScreenView, done: string) => void;
}) {
  const text = t().relay.connect;
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string[] | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const submit = () => {
    setBusy(true);
    setError(null);
    setDone(null);
    void commands.relayConnect(input).then((r) => {
      setBusy(false);
      if (r.status === "error") {
        setError([commandErrorText(r.error)]);
        return;
      }
      if (r.data.status === "rejected" || r.data.status === "key_required") {
        setError(linkFailureLines(r.data));
        return;
      }
      if (r.data.status !== "connected") {
        onChanged(r.data.view, linkFailureLines(r.data).join(" "));
        return;
      }
      // 링크에는 토큰이 있다 — 연결했으면 칸을 비운다.
      setInput("");
      const done = relayConnectedLines(r.data).join(" ");
      setDone(done);
      onConnected(r.data.view, done);
    });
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
          type="password"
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
      {note && <p className="hint">{note}</p>}
      {done && (
        <p className="callout tone-ok" role="status">
          {done}
        </p>
      )}
      {error && (
        <div className="callout tone-error" role="alert">
          <pre>{error.join("\n")}</pre>
        </div>
      )}
    </Group>
  );
}

/** 연결 상태와 「연결 확인」(누를 때만 릴레이에 묻는다). */
function Status({
  view,
  check,
  synced,
  onCheck,
}: {
  view: RelayScreenView;
  check: RelayCheckView | null;
  synced: boolean;
  onCheck: (check: RelayCheckView) => void;
}) {
  const text = t().relay.status;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const relay = view.relay;
  if (!relay) return null;
  const run = () => {
    setBusy(true);
    setError(null);
    void commands.relayCheck().then((r) => {
      setBusy(false);
      if (r.status === "ok") onCheck(r.data);
      else setError(commandErrorText(r.error));
    });
  };
  const line = check ? checkLine(check, synced) : null;
  return (
    <Group title={text.title}>
      <Row label={text.address} hint={relay.base_url}>
        <button type="button" className="secondary" disabled={busy} onClick={run}>
          {busy ? text.checking : text.check}
        </button>
      </Row>
      {line && (
        <p className={`tone-text tone-${line.tone}`} role="status">
          <StatusDot tone={line.tone} /> {line.text}
        </p>
      )}
      {line?.warning && (
        <p className="callout tone-warn" role="status">
          {line.warning}
        </p>
      )}
      {!relay.in_use && <p className="callout tone-warn">{text.notInUse}</p>}
      {error && <ErrorState message={error} />}
    </Group>
  );
}

/** 「통합 처리로 받아쓰기」(`pipeline.mode`). 켜기는 사람이 누를 때만이다(규칙 6). 셸이 쓰는 릴레이 없이는 거절한다. */
export function Integrated({ view, onView }: { view: RelayScreenView; onView: (view: RelayScreenView) => void }) {
  const text = t().relay.integrated;
  const [result, setResult] = useState<SaveResult | null>(null);
  const toggle = (on: boolean) => {
    void commands.saveSetting({ kind: "set_integrated", on }).then((r) => {
      const saved: SaveResult = r.status === "ok" ? r.data : r;
      setResult(saved);
      if (saved.status === "saved") void commands.relayScreen().then((s) => s.status === "ok" && onView(s.data));
    });
  };
  const profiles = integratedProfilesLine(view);
  return (
    <Group title={text.title} hint={text.hint}>
      <Row label={text.label}>
        <Switch checked={view.integrated} onChange={toggle} label={text.label} />
      </Row>
      <SaveNote result={result} />
      {profiles && <p className="callout tone-warn">{profiles}</p>}
    </Group>
  );
}

/** 전송 표시: 무엇이 어느 릴레이로 가는가와, 연결 확인 뒤면 업스트림(릴레이의 자기 신고). */
export function Disclosure({ view, check }: { view: RelayScreenView; check: RelayCheckView | null }) {
  const disclosure = check?.status === "ok" && check.disclosure ? check.disclosure : view.disclosure;
  if (!disclosure) return null;
  return (
    <Group title={t().relay.disclosure.title}>
      <DisclosureBody disclosure={disclosure} />
    </Group>
  );
}

/** 전송 표시의 내용. 동기화 서버의 릴레이를 고르는 자리도 같은 것을 보인다. */
export function DisclosureBody({ disclosure }: { disclosure: PipelineDisclosureView }) {
  const text = t().relay.disclosure;
  return (
    <>
      {disclosureLines(disclosure).map((line) => (
        <p key={line}>{line}</p>
      ))}
      {disclosure.upstreams?.map((u) => (
        <Row key={`${u.role}-${u.id}`} label={`${text.roles[u.role]} · ${u.id}`} hint={u.host}>
          <span className="tone-text">
            <StatusDot tone={u.status === "up" ? "ok" : u.status === "down" ? "error" : "info"} /> {text.statuses[u.status]}
          </span>
        </Row>
      ))}
    </>
  );
}

/**
 * 「동기화 서버의 릴레이 쓰기」(D-91). 누르면 서버에 한 번 물어 전송 표시를 보이고, 「쓰기」를 눌러야 잇는다.
 */
function SyncRelayCard({
  onConnected,
  onChanged,
}: {
  onConnected: (view: RelayScreenView, done: Notice) => void;
  onChanged: (view: RelayScreenView, message: string) => void;
}) {
  const text = t().relay.syncRelay;
  const [offer, setOffer] = useState<SyncRelayOfferView | null>(null);
  const [busy, setBusy] = useState<"asking" | "using" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const ask = () => {
    setBusy("asking");
    setError(null);
    void commands.syncRelayOffer().then((r) => {
      setBusy(null);
      if (r.status === "ok") setOffer(r.data);
      else setError(commandErrorText(r.error));
    });
  };
  const use = () => {
    setBusy("using");
    setError(null);
    void commands.syncUseRelay().then((r) => {
      setBusy(null);
      if (r.status === "error") {
        setError(commandErrorText(r.error));
        return;
      }
      const data = r.data;
      if (data.status === "rejected" || data.status === "key_required") {
        setError(linkFailureLines(data).join(" "));
        return;
      }
      setOffer(null);
      if (data.status !== "connected") {
        onChanged(data.view, linkFailureLines(data).join(" "));
        return;
      }
      const [, ...rest] = relayConnectedLines(data);
      onConnected(data.view, { tone: rest.length > 0 ? "warn" : "ok", text: [text.connected, ...rest].join(" ") });
    });
  };
  return (
    <Group title={text.title} hint={text.hint}>
      {offer?.status === "offer" && !offer.already_used ? (
        <>
          <DisclosureBody disclosure={offer.disclosure} />
          <div className="actions">
            <button type="button" disabled={busy !== null} onClick={use}>
              {busy === "using" ? text.using : text.use}
            </button>
            <button type="button" className="secondary" disabled={busy !== null} onClick={() => setOffer(null)}>
              {text.cancel}
            </button>
          </div>
        </>
      ) : (
        <div className="actions">
          <button type="button" disabled={busy !== null} onClick={ask}>
            {busy === "asking" ? text.asking : text.ask}
          </button>
        </div>
      )}
      {offer && (offer.status === "none" || offer.already_used) && (
        <p className="callout tone-warn" role="status">
          {offer.status === "none" ? offerNoneText(offer.code) : text.alreadyUsed}
        </p>
      )}
      {error && <ErrorState message={error} />}
    </Group>
  );
}

/** 연결 끊기와 해제 안내(D-74 「대가」: 기기 목록이 둘 — 두 화면의 해제 안내에 서로를 적는다). 화면 안에서 한 번 더 묻는다. */
function Disconnect({
  view,
  shared,
  onDone,
}: {
  view: RelayScreenView;
  shared: string[] | null;
  onDone: (view: RelayScreenView) => void;
}) {
  const text = t().relay.disconnect;
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const disconnect = () => {
    setBusy(true);
    setError(null);
    void commands.relayDisconnect().then((r) => {
      setBusy(false);
      setConfirming(false);
      if (r.status === "ok") onDone(r.data);
      else setError(commandErrorText(r.error));
    });
  };
  const gateway = gatewayUsersLine(view.gateway_users);
  return (
    <Group title={text.title} hint={text.hint}>
      {disconnectNotes(view, shared).map((note) => (
        <p className="hint" key={note}>
          {note}
        </p>
      ))}
      {gateway && <p className="callout tone-warn">{gateway}</p>}
      {confirming ? (
        <ConfirmStep
          message={text.confirm}
          confirm={text.yes}
          cancel={text.no}
          busy={busy}
          returnFocus={button}
          onConfirm={disconnect}
          onCancel={() => setConfirming(false)}
        />
      ) : (
        <div className="actions">
          <button ref={button} type="button" className="secondary" onClick={() => setConfirming(true)}>
            {text.button}
          </button>
        </div>
      )}
      {error && <ErrorState message={error} />}
    </Group>
  );
}

/**
 * 「릴레이 주소 쓰기」 단추(음성 인식 「내 서버」·정리 자체 서버 칸). 이미 다른 주소가 있으면 무엇을 덮는지 보이고 한 번 더
 * 묻는다(`gatewayReplaceText`) — 앞 주소는 되돌릴 길이 없다. 쓰기는 `write` 가 한다(셸의 한 쓰기).
 */
export function GatewayButton({ label, current, gateway, write }: { label: string; current: string | null | undefined; gateway: string; write: () => void }) {
  const text = t().relay.gateway;
  const [confirming, setConfirming] = useState(false);
  const replace = gatewayReplaceText(current, gateway);
  if (confirming && replace) {
    return (
      <span className="actions">
        <span>{replace}</span>
        <button
          type="button"
          className="danger"
          onClick={() => {
            setConfirming(false);
            write();
          }}
        >
          {text.yes}
        </button>
        <button type="button" className="secondary" onClick={() => setConfirming(false)}>
          {text.no}
        </button>
      </span>
    );
  }
  return (
    <button type="button" className="secondary" onClick={() => (replace ? setConfirming(true) : write())}>
      {label}
    </button>
  );
}
