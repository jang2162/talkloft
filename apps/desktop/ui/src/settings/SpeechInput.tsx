import { type KeyboardEvent, useCallback, useEffect, useRef, useState } from "react";
import {
  type ApiKeyView,
  type CatalogChoice,
  type CloudSttView,
  commands,
  events,
  type ModelDownload,
  type RemoteCheck,
  type RemoteKind,
  ROUTES,
  type Saved,
  type ScreenEdit,
  type ScreenView,
  type SpeechEdit,
  type SpeechView,
} from "../bindings";
import { commandErrorText, type Tone } from "../format";
import { t } from "../i18n/index.ts";
import { KeyRow } from "./ApiKeys";
import { commandGate, downloadView, hrefOf } from "./logic";
import type { Store } from "./Preferences";
import { commitText, modelCard, modelCardLine, speechModeSplit } from "./prefsLogic";
import {
  profileSpeechText,
  remoteFirstNoModelText,
  remoteOnlyModelText,
  remoteCheckText,
  remoteFieldsDimmed,
  remoteFirstWithoutModel,
  remoteKindSplit,
  remoteKindWrites,
  shownRemoteKind,
  speechModes,
  sttDisclosureText,
  vendorName,
} from "./screen";
import { Loading } from "./shared";
import { CommitInput, Group, Icon, Row, Split } from "./ui";
import type { RowResults } from "./useScreen";
import { GatewayButton } from "./Relay";

/**
 * 「음성 인식」 탭(config.md 「설정 화면: 음성 인식(STT) 방식」·「1단계 설정 화면」의 STT 모델, D-55·D-68·D-73). 기본 방식
 * 셋 중 하나를 `stt.mode` 로 고르고, 이 기기 모델을 카드에서 고르고 받고, 원격 종류(내 서버·Deepgram·ElevenLabs)를 고르고
 * 그 칸(내 서버: 주소·모델·키 사용, 클라우드: 모델·API 키·무보존)을 고치고, 연결을 확인한다. 체인 편집기가 아니다. 방식이
 * 원격을 쓰지 않으면 원격 칸은 흐리게 두고 값은 남긴다. 전송 표시는 host `SttDisclosure` 로 고른다.
 *
 * 네트워크는 「연결 확인」과 모델 「받기」를 누를 때만 쓴다(규칙 11).
 */
export function SpeechTab({
  view,
  store,
  saveSpeech,
  results,
  reread,
  applyPicked,
}: {
  view: ScreenView;
  store: Store<ScreenEdit>;
  saveSpeech: Store<SpeechEdit>;
  results: RowResults;
  reread: () => void;
  applyPicked: (saved: Saved) => void;
}) {
  const speech = view.speech;
  const mode = speech.mode;
  const transmission = sttDisclosureText(speech.disclosure);
  const msg = t().prefs.speech;
  return (
    <>
      <Group title={msg.method}>
        <Row
          label={msg.defaultMode}
          hint={speechModes().find((m) => m.value === mode)?.label}
          saved={results.saved("speech_mode")}
          note={results.note("speech_mode")}
          changed={{
            origin: speech.mode_stored ? "stored" : "default",
            // 「이 기기만」을 고르는 것이 키 지우기다(config.md 「설정 화면: 음성 인식(STT) 방식」).
            onReset: () => void saveSpeech("speech_mode", { kind: "set_mode", mode: "local" }),
            field: msg.defaultMode,
          }}
          below={
            <>
              {transmission && <p className="hint">{transmission}</p>}
              {remoteFirstWithoutModel(mode, speech.default_model_ready) && <DefaultModelMissing />}
            </>
          }
        >
          <Split
            label={msg.modeLabel}
            options={speechModeSplit()}
            value={mode}
            onChange={(value) => void saveSpeech("speech_mode", { kind: "set_mode", mode: value })}
          />
        </Row>
      </Group>
      {speech.profiles.length > 0 && (
        <div className="group-note">
          <p className="hint">
            {msg.profilesBefore}
            <a href={hrefOf(ROUTES.profiles)}>{msg.profilesLink}</a>
            {msg.profilesAfter}
          </p>
          <ul className="choices" aria-label={msg.profilesLabel}>
            {speech.profiles.map((p) => (
              <li key={p.id}>{profileSpeechText(p)}</li>
            ))}
          </ul>
        </div>
      )}

      <ModelCards view={view} store={store} results={results} reread={reread} applyPicked={applyPicked} />

      <div className={remoteFieldsDimmed(mode) ? "dimmed" : undefined}>
        <Group title={msg.remoteServer}>
          <RemoteRows speech={speech} save={saveSpeech} results={results} />
        </Group>
      </div>
      <p className="hint">{msg.footer}</p>
    </>
  );
}

/**
 * 이 기기 모델 카드 행(D-68): 이름, 크기·한 줄 설명, 언어 칩, 「쓰는 중」 또는 「쓰기」·「받기」. 쓰지 않는 모델의 받기는 그
 * 모델을 받아 검증한 뒤에 `stt.default` 제공자의 모델로 쓴다(D-86, `download_catalog_model`). 진행은 `model-download` 로 오고
 * 그 카드 아래에 보인다 — 이벤트에 모델 이름이 없어, 이 화면에서 받기를 누른 카드에만 보인다.
 */
function ModelCards({
  view,
  store,
  results,
  reread,
  applyPicked,
}: {
  view: ScreenView;
  store: Store<ScreenEdit>;
  results: RowResults;
  reread: () => void;
  applyPicked: (saved: Saved) => void;
}) {
  const stt = view.stt;
  const fileChosen = stt.model_path != null;
  // `switching`: 받고 나면 이 모델로 바뀐다(쓰는 모델이 아닌 카드의 받기, D-86).
  const [download, setDownload] = useState<{
    id: string;
    event: ModelDownload | null;
    error: string | null;
    switching: boolean;
  } | null>(null);
  const active = useRef<string | null>(null);
  useEffect(() => {
    const off = events.modelDownload.listen((e) => {
      const id = active.current;
      if (id == null) return;
      setDownload((d) => (d?.id === id ? { ...d, event: e.payload } : d));
      if (["finished", "cancelled", "failed"].includes(e.payload.phase)) {
        active.current = null;
        reread();
      }
    });
    return () => void off.then((f) => f());
  }, [reread]);
  const use = (choice: CatalogChoice) => store("stt", { kind: "set_catalog_model", id: choice.id });
  // 쓰는 모델이면 받기만, 아니면 받은 뒤에 그 모델로 바꾸는 받기를 백엔드 명령 하나로 한다(`download_catalog_model`,
  // D-86) — 받기가 실패하거나 멈추면 쓰던 모델이 그대로다. 진행 이벤트는 명령이 돌아오기 전에도 올 수 있어 이 카드를 먼저
  // 받는 카드로 둔다.
  const get = async (choice: CatalogChoice) => {
    const switching = !(choice.current && !fileChosen);
    active.current = choice.id;
    setDownload({ id: choice.id, event: null, error: null, switching });
    const failed = (text: string | null) => {
      active.current = null;
      setDownload(text == null ? null : { id: choice.id, event: null, error: text, switching });
    };
    if (!switching) {
      const r = await commands.startModelDownload(true);
      if (r.status === "error") failed(commandErrorText(r.error));
      return;
    }
    const r = await commands.downloadCatalogModel(choice.id);
    if (r.status === "error") {
      failed(commandErrorText(r.error));
      return;
    }
    // 그 모델로 바꿀 수 없으면 받지도 않았다. 이유는 묶음 끝 결과 줄에 보인다. 받기를 시작했으면 아직 아무것도 쓰지
    // 않았다 — 받기가 끝나면 `reread` 가 바뀐 설정을 읽는다.
    if (r.data.status === "rejected") {
      applyPicked(r.data);
      failed(null);
    }
  };
  const pickFile = () =>
    void commands.pickSttModelFile().then((r) => {
      if (r.status === "error") results.set("stt", r);
      else if (r.data) applyPicked(r.data);
    });
  const busy = download?.event != null && ["progress", "retrying", "verifying"].includes(download.event.phase);
  const msg = t().prefs.speech;
  const inUse = t().common.inUse;
  return (
    <Group title={msg.localModel}>
      {stt.catalog.map((choice) => {
        const card = modelCard(choice, fileChosen);
        const mine = download?.id === choice.id ? download : null;
        return (
          <Row
            key={choice.id}
            label={choice.name}
            hint={modelCardLine(choice)}
            below={mine && <DownloadProgress event={mine.event} error={mine.error} switching={mine.switching} />}
          >
            <span className={`chip tone-${card.language.tone}`}>{card.language.label}</span>
            {card.inUse && (
              <span className="chip tone-accent">
                <Icon name="check" />
                {inUse}
              </span>
            )}
            {card.action === "use" && (
              <>
                <span className="chip tone-muted">{msg.downloaded}</span>
                <button type="button" className="secondary" onClick={() => void use(choice)}>
                  {msg.use}
                </button>
              </>
            )}
            {card.action === "download" &&
              (mine && busy ? (
                <button type="button" className="secondary" onClick={() => void commands.cancelModelDownload()}>
                  {msg.stop}
                </button>
              ) : (
                <button type="button" onClick={() => void get(choice)} disabled={busy}>
                  {msg.download}
                </button>
              ))}
          </Row>
        );
      })}
      <Row
        label={msg.pickFileLabel}
        hint={
          stt.model_path ? (
            <code title={stt.model_path}>{stt.model_path}</code>
          ) : (
            <span title={msg.ggufTitle}>{msg.pickFileHint}</span>
          )
        }
      >
        {fileChosen && (
          <span className="chip tone-accent">
            <Icon name="check" />
            {inUse}
          </span>
        )}
        <button type="button" className="secondary" onClick={pickFile}>
          {fileChosen ? msg.pickAnother : msg.pickFile}
        </button>
      </Row>
      <ModelGroupNote view={view} results={results} />
    </Group>
  );
}

/** 모델 칸의 결과(고르기·파일 고르기)와 안내. 카드마다가 아니라 묶음 끝에 하나 둔다(고르는 칸이 하나라서). */
function ModelGroupNote({ view, results }: { view: ScreenView; results: RowResults }) {
  const note = results.note("stt");
  const saved = results.saved("stt");
  const remoteOnly = view.speech.mode === "remote_only";
  if (!note && saved == null && !remoteOnly) return null;
  return (
    <Row
      label={<span className="visually-hidden">{t().prefs.speech.pickResult}</span>}
      saved={saved}
      note={note}
      hint={remoteOnly ? remoteOnlyModelText() : undefined}
    />
  );
}

function DownloadProgress({
  event,
  error,
  switching,
}: {
  event: ModelDownload | null;
  error: string | null;
  switching: boolean;
}) {
  if (error) return <p className="row-error tone-text tone-error" role="alert">{error}</p>;
  const msg = t().prefs.speech;
  const shown = event ? downloadView(event) : { text: msg.starting, percent: null, tone: "info" as Tone };
  // 받는 동안만 순서를 알린다(D-86). 끝나면(성공·실패·멈춤) 그 결과 문구만 남는다.
  const running = event == null || ["progress", "retrying", "verifying"].includes(event.phase);
  return (
    <div className="model-progress">
      {shown.percent != null && (
        <div className="meter" role="progressbar" aria-label={msg.progressLabel} aria-valuemin={0} aria-valuemax={100} aria-valuenow={shown.percent}>
          <i style={{ width: `${shown.percent}%` }} />
        </div>
      )}
      <p className={`tone-text tone-${shown.tone}`} role="status">
        {shown.text}
      </p>
      {switching && running && <p className="hint">{msg.switchAfterDownload}</p>}
    </div>
  );
}

/**
 * 원격 음성 인식 묶음(D-73): 맨 위의 종류 칸과 그 종류의 칸. 종류를 고르면 그 종류의 제공자를 가리키거나 만든다(백엔드). 「내
 * 서버」가 아직 없으면 쓰지 않고 이 화면에서만 「내 서버」로 두어 주소·모델 칸을 보인다 — 그 칸이 제공자를 만든다.
 */
function RemoteRows({ speech, save, results }: { speech: SpeechView; save: Store<SpeechEdit>; results: RowResults }) {
  const [picked, setPicked] = useState<RemoteKind | null>(null);
  const kind = shownRemoteKind(speech.remote_kind, picked);
  const msg = t().prefs.speech;
  const pick = (next: RemoteKind) => {
    if (!remoteKindWrites(next, speech.remotes)) {
      setPicked(next);
      return;
    }
    setPicked(null);
    void save("remote_kind", { kind: "set_remote_kind", remote_kind: next });
  };
  const cloud = speech.cloud?.kind === kind ? speech.cloud : null;
  return (
    <>
      <Row
        label={msg.remoteKind}
        hint={kind === "own_server" ? msg.ownServerHint : msg.billing(vendorName(kind))}
        saved={results.saved("remote_kind")}
        note={results.note("remote_kind")}
      >
        <Split label={msg.remoteKindLabel} options={remoteKindSplit()} value={kind} onChange={pick} />
      </Row>
      {kind === "own_server" ? (
        <ServerRows speech={speech} save={save} results={results} />
      ) : (
        cloud && <CloudRows cloud={cloud} save={save} results={results} />
      )}
    </>
  );
}

/** 클라우드 칸(D-73): 모델(비우면 기본 모델), API 키 줄, ElevenLabs 무보존 모드, 연결 확인. 가격은 보이지 않는다. */
function CloudRows({ cloud, save, results }: { cloud: CloudSttView; save: Store<SpeechEdit>; results: RowResults }) {
  const msg = t().prefs.speech;
  return (
    <>
      <Row
        label={msg.model}
        hint={msg.cloudModelHint(cloud.default_model)}
        saved={results.saved("cloud_model")}
        note={results.note("cloud_model")}
      >
        <CommitInput
          aria-label={msg.cloudModelLabel}
          placeholder={cloud.default_model}
          value={cloud.model}
          onCommit={(draft) => {
            if (draft.trim() !== (cloud.model ?? "")) void save("cloud_model", { kind: "set_cloud_model", model: draft });
          }}
        />
      </Row>
      <Row label={msg.apiKey} below={cloud.key != null && <RemoteKeyRow name={cloud.key} env={cloud.key_env} />} />
      {cloud.kind === "elevenlabs" && (
        <Row
          label={msg.zeroRetention}
          hint={msg.zeroRetentionHint}
          saved={results.saved("zero_retention")}
          note={results.note("zero_retention")}
          below={!cloud.zero_retention && <p className="hint">{msg.retentionKept(vendorName(cloud.kind))}</p>}
        >
          <label className="check">
            <input
              type="checkbox"
              checked={cloud.zero_retention}
              onChange={(e) => void save("zero_retention", { kind: "set_zero_retention", on: e.target.checked })}
            />
            <span>{msg.zeroRetentionOn}</span>
          </label>
        </Row>
      )}
      <ConnectionCheck remote={null} keyName={cloud.key} cloud />
    </>
  );
}

/** 「릴레이 주소 쓰기」(D-74 「게이트웨이로 쓰기」): 쓰는 릴레이가 있을 때만 보인다. 주소·키를 한 쓰기에 바꾼다(셸). */
function RelayGatewayRow({ speech, save, results }: { speech: SpeechView; save: Store<SpeechEdit>; results: RowResults }) {
  const gateway = speech.gateway;
  if (!gateway) return null;
  const msg = t().prefs.speech;
  const using = speech.remote?.base_url === gateway.base_url;
  return (
    <Row
      label={msg.relay}
      hint={using ? msg.usingRelay : msg.useRelayHint(gateway.base_url)}
      saved={results.saved("remote_relay")}
      note={results.note("remote_relay")}
    >
      {!using && (
        <GatewayButton
          label={msg.useRelay}
          current={speech.remote?.base_url}
          gateway={gateway.base_url}
          write={() => void save("remote_relay", { kind: "use_relay" })}
        />
      )}
    </Row>
  );
}

function ServerRows({ speech, save, results }: { speech: SpeechView; save: Store<SpeechEdit>; results: RowResults }) {
  const remote = speech.remote;
  if (!remote)
    return (
      <>
        <RelayGatewayRow speech={speech} save={save} results={results} />
        <NewServerRow save={save} results={results} />
      </>
    );
  const msg = t().prefs.speech;
  return (
    <>
      <RelayGatewayRow speech={speech} save={save} results={results} />
      <Row label={msg.serverUrl} saved={results.saved("remote_url")} note={results.note("remote_url")}>
        <CommitInput
          aria-label={msg.remoteUrlLabel}
          value={remote.base_url}
          onCommit={(draft) => {
            const base_url = commitText(draft, remote.base_url);
            if (base_url) void save("remote_url", { kind: "set_base_url", base_url });
          }}
        />
      </Row>
      <Row
        label={msg.model}
        hint={msg.remoteModelHint}
        saved={results.saved("remote_model")}
        note={results.note("remote_model")}
      >
        <CommitInput
          aria-label={msg.remoteModelLabel}
          value={remote.model}
          onCommit={(draft) => {
            const model = commitText(draft, remote.model);
            if (model) void save("remote_model", { kind: "set_model", model });
          }}
        />
      </Row>
      <Row
        label={msg.authKey}
        saved={results.saved("remote_key")}
        note={results.note("remote_key")}
        below={remote.key != null && <RemoteKeyRow name={remote.key} env={remote.key_env} />}
      >
        <label className="check">
          <input
            type="checkbox"
            checked={remote.key != null}
            disabled={remote.key_env}
            onChange={(e) => void save("remote_key", { kind: "set_use_key", on: e.target.checked })}
          />
          <span>{msg.useKey}</span>
        </label>
      </Row>
      <ConnectionCheck remote={null} keyName={remote.key} cloud={false} />
    </>
  );
}

/**
 * 원격 제공자가 없을 때: 주소와 모델을 함께 저장한다(원격 제공자를 만들고 `stt.remote` 를 쓴다). 둘 다 적힌 뒤 어느 칸에서든
 * `Enter`·칸을 떠나면 저장한다. 한 칸만 적고 떠나면 쓰지 않는다(혼자서는 저장할 수 없다).
 */
function NewServerRow({ save, results }: { save: Store<SpeechEdit>; results: RowResults }) {
  const [url, setUrl] = useState("");
  const [model, setModel] = useState("");
  const sent = useRef<string | null>(null);
  const commit = () => {
    const pair = `${url.trim()}\n${model.trim()}`;
    if (!url.trim() || !model.trim() || sent.current === pair) return;
    sent.current = pair;
    void save("remote_server", { kind: "set_server", base_url: url.trim(), model: model.trim() });
  };
  const onKeyDown = (e: KeyboardEvent) => e.key === "Enter" && commit();
  const msg = t().prefs.speech;
  return (
    <Row
      label={msg.urlAndModel}
      hint={msg.urlAndModelHint}
      saved={results.saved("remote_server")}
      note={results.note("remote_server")}
    >
      <input
        type="text"
        aria-label={msg.remoteUrlLabel}
        spellCheck={false}
        placeholder="http://100.64.0.10:8080/v1"
        value={url}
        onChange={(e) => setUrl(e.target.value)}
        onBlur={commit}
        onKeyDown={onKeyDown}
      />
      <input
        type="text"
        aria-label={msg.remoteModelLabel}
        spellCheck={false}
        placeholder="whisper-large-v3-turbo"
        value={model}
        onChange={(e) => setModel(e.target.value)}
        onBlur={commit}
        onKeyDown={onKeyDown}
      />
    </Row>
  );
}

/** 「키 사용」을 켰을 때의 키 줄: 「API 키」 화면과 같은 줄(`KeyRow`). 키 상태는 이 칸을 열 때와 설정이 바뀐 뒤 읽는다. */
function RemoteKeyRow({ name, env }: { name: string; env: boolean }) {
  const [keys, setKeys] = useState<ApiKeyView[] | null>(null);
  const gate = useRef(commandGate()).current;
  const read = useCallback(() => void commands.apiKeys().then((r) => r.status === "ok" && setKeys(r.data)), []);
  useEffect(() => {
    read();
    const off = events.configReloaded.listen(() => {
      if (gate.shouldReload()) read();
    });
    return () => void off.then((f) => f());
  }, [read, gate]);
  const key = keys?.find((k) => k.name === name && (k.source === "env") === env);
  if (keys == null) return <Loading label={t().common.keysChecking} />;
  return key ? (
    <ul className="key-list">
      <KeyRow apiKey={key} gate={gate} onChanged={setKeys} />
    </ul>
  ) : (
    <p className="hint">{t().common.keyStateMissing}</p>
  );
}

/**
 * 저장된 설정으로 1초짜리 무음을 한 번 보낸다. 응답 텍스트는 보이지 않는다. `remote` 는 확인할 원격 제공자 ID(프로필의 원격
 * 서버)이고 `null` 이면 기기 `stt.remote` 다. `keyName`·`cloud` 는 결과 문구(「키가 없음」의 키 이름, 응답 모양)에만 쓴다.
 */
export function ConnectionCheck({ remote, keyName, cloud }: { remote: string | null; keyName: string | null; cloud: boolean }) {
  const [running, setRunning] = useState(false);
  const [result, setResult] = useState<RemoteCheck | null>(null);
  const [error, setError] = useState<string | null>(null);
  const run = async () => {
    setRunning(true);
    setError(null);
    const r = await commands.checkRemoteStt(remote);
    if (r.status === "ok") setResult(r.data);
    else setError(commandErrorText(r.error));
    setRunning(false);
  };
  const shown = result ? remoteCheckText(result, { key: keyName, cloud }) : null;
  const msg = t().prefs.speech;
  return (
    <Row
      label={msg.check}
      hint={msg.checkHint}
      note={error ? { text: error, tone: "error", details: [] } : shown ? { ...shown, details: [] } : null}
    >
      <button type="button" className="secondary" disabled={running} onClick={() => void run()}>
        {running ? msg.checking : msg.check}
      </button>
    </Row>
  );
}

/** 「원격 먼저」인데 이 기기 모델을 받지 않았다: 안내와 받기 단추(`stt.default` 모델). */
function DefaultModelMissing() {
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="callout tone-warn" role="status">
      <p>
        {remoteFirstNoModelText()}{" "}
        <button
          type="button"
          className="secondary"
          onClick={() =>
            void commands.startModelDownload(false).then((r) => setError(r.status === "error" ? commandErrorText(r.error) : null))
          }
        >
          {t().prefs.speech.download}
        </button>
      </p>
      {error && <p className="error-text">{error}</p>}
    </div>
  );
}
