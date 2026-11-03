import { useCallback, useEffect, useRef, useState } from "react";
import {
  type ApiKeyView,
  commands,
  events,
  type RemoteCheck,
  ROUTES,
  type SpeechEdit,
  type SpeechView,
} from "../bindings";
import { commandErrorText } from "../format";
import { KeyRow } from "./ApiKeys";
import { commandGate, hrefOf } from "./logic";
import {
  profileSpeechText,
  REMOTE_FIRST_NO_MODEL_TEXT,
  remoteCheckText,
  remoteFieldsDimmed,
  remoteFirstWithoutModel,
  SPEECH_MODES,
  speechTransmissionText,
} from "./screen";
import { Loading } from "./shared";
import { type SaveResult, SaveNote } from "./useScreen";

/**
 * 「음성 인식(STT) 방식」(config.md 「설정 화면: 음성 인식(STT) 방식」, D-55). 기본 방식 셋 중 하나를 `stt.mode` 로 고르고,
 * 원격 서버 주소·모델·키 사용을 고치고, 연결을 확인한다. 체인 편집기가 아니다. 방식이 원격을 쓰지 않으면 원격 칸은
 * 흐리게 두고 값은 남긴다.
 *
 * 네트워크는 「연결 확인」을 누를 때만 쓴다(규칙 11).
 */
export function SpeechInputSection({
  speech,
  save,
  resultOf,
}: {
  speech: SpeechView;
  save: (field: string, edit: SpeechEdit) => Promise<SaveResult>;
  resultOf: (field: string) => SaveResult | null;
}) {
  const mode = speech.mode;
  const transmission = speechTransmissionText(mode, speech.remote);
  return (
    <>
      <div className="form">
        <div className="form-row">
          <span className="form-label">기본 방식</span>
          <div className="form-control">
            <ul className="choices" aria-label="음성 인식 방식">
              {SPEECH_MODES.map((m) => (
                <li key={m.value}>
                  <label className="check">
                    <input
                      type="radio"
                      name="speech-mode"
                      checked={mode === m.value}
                      onChange={() => void save("speech_mode", { kind: "set_mode", mode: m.value })}
                    />
                    <span>{m.label}</span>
                  </label>
                </li>
              ))}
            </ul>
            {transmission && <p className="hint">{transmission}</p>}
            {remoteFirstWithoutModel(mode, speech.default_model_ready) && <DefaultModelMissing />}
            <SaveNote result={resultOf("speech_mode")} />
          </div>
        </div>
      </div>

      <div className={remoteFieldsDimmed(mode) ? "form dimmed" : "form"}>
        <h3>원격 서버</h3>
        <ServerRows speech={speech} save={save} resultOf={resultOf} />
      </div>

      {speech.profiles.length > 0 && (
        <>
          <p className="hint">
            이 프로필은 위 방식을 따르지 않아요. 프로필의 방식은 <a href={hrefOf(ROUTES.profiles)}>프로필</a>에서 고쳐요.
          </p>
          <ul className="choices" aria-label="자기 방식을 가진 프로필">
            {speech.profiles.map((p) => (
              <li key={p.id}>{profileSpeechText(p)}</li>
            ))}
          </ul>
        </>
      )}
      <p className="hint">시간 제한·사전 용어 싣기·다른 원격 서버는 「가져오기·내보내기」에서 내보내 고친 뒤 가져와요.</p>
    </>
  );
}

/** 글칸 하나. 저장된 값이 바뀌면(저장·다른 곳에서 바뀜) 칸도 따라간다. */
function useDraft(value: string | null) {
  const [draft, setDraft] = useState(value ?? "");
  useEffect(() => setDraft(value ?? ""), [value]);
  return [draft, setDraft] as const;
}

function ServerRows({
  speech,
  save,
  resultOf,
}: {
  speech: SpeechView;
  save: (field: string, edit: SpeechEdit) => Promise<SaveResult>;
  resultOf: (field: string) => SaveResult | null;
}) {
  const remote = speech.remote;
  const [url, setUrl] = useDraft(remote?.base_url ?? null);
  const [model, setModel] = useDraft(remote?.model ?? null);
  if (!remote) {
    // 처음엔 주소와 모델을 함께 저장한다(원격 제공자를 만들고 `stt.remote` 를 쓴다).
    return (
      <div className="form-row">
        <span className="form-label">주소·모델</span>
        <div className="form-control">
          <form
            className="inline-form"
            onSubmit={(e) => {
              e.preventDefault();
              void save("remote_server", { kind: "set_server", base_url: url, model });
            }}
          >
            <input
              aria-label="원격 서버 주소"
              spellCheck={false}
              placeholder="http://100.64.0.10:8080/v1"
              value={url}
              onChange={(e) => setUrl(e.target.value)}
            />
            <input
              aria-label="원격 모델"
              spellCheck={false}
              placeholder="whisper-large-v3-turbo"
              value={model}
              onChange={(e) => setModel(e.target.value)}
            />
            <button type="submit" disabled={!url.trim() || !model.trim()}>
              저장
            </button>
          </form>
          <p className="hint">OpenAI 전사 API 형식의 서버예요(whisper.cpp 서버 등). 주소는 버전 경로(/v1)까지 적어요.</p>
          <SaveNote result={resultOf("remote_server")} />
        </div>
      </div>
    );
  }
  return (
    <>
      <div className="form-row">
        <span className="form-label">서버 주소</span>
        <div className="form-control">
          <form
            className="inline-form"
            onSubmit={(e) => {
              e.preventDefault();
              void save("remote_url", { kind: "set_base_url", base_url: url });
            }}
          >
            <input aria-label="원격 서버 주소" spellCheck={false} value={url} onChange={(e) => setUrl(e.target.value)} />
            <button type="submit" disabled={!url.trim() || url.trim() === remote.base_url}>
              저장
            </button>
          </form>
          <SaveNote result={resultOf("remote_url")} />
        </div>
      </div>
      <div className="form-row">
        <span className="form-label">모델</span>
        <div className="form-control">
          <form
            className="inline-form"
            onSubmit={(e) => {
              e.preventDefault();
              void save("remote_model", { kind: "set_model", model });
            }}
          >
            <input aria-label="원격 모델" spellCheck={false} value={model} onChange={(e) => setModel(e.target.value)} />
            <button type="submit" disabled={!model.trim() || model.trim() === remote.model}>
              저장
            </button>
          </form>
          <p className="hint">서버의 모델 이름이에요. whisper.cpp 서버는 무시하지만 비울 수 없어요.</p>
          <SaveNote result={resultOf("remote_model")} />
        </div>
      </div>
      <div className="form-row">
        <span className="form-label">인증 키</span>
        <div className="form-control">
          <label className="check">
            <input
              type="checkbox"
              checked={remote.key != null}
              disabled={remote.key_env}
              onChange={(e) => void save("remote_key", { kind: "set_use_key", on: e.target.checked })}
            />
            <span>키 사용</span>
          </label>
          {remote.key != null && <RemoteKeyRow name={remote.key} env={remote.key_env} />}
          <SaveNote result={resultOf("remote_key")} />
        </div>
      </div>
      <div className="form-row">
        <span className="form-label">연결 확인</span>
        <div className="form-control">
          <ConnectionCheck />
        </div>
      </div>
    </>
  );
}

/** 「키 사용」을 켰을 때의 키 줄: 「API 키」 절과 같은 줄(`KeyRow`). 키 상태는 이 칸을 열 때와 설정이 바뀐 뒤 읽는다. */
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
  if (keys == null) return <Loading label="키를 확인하는 중이에요" />;
  return key ? (
    <ul className="key-list">
      <KeyRow apiKey={key} gate={gate} onChanged={setKeys} />
    </ul>
  ) : (
    <p className="hint">키 상태를 찾지 못했어요. 「API 키」 절에서 확인해 주세요.</p>
  );
}

/** 저장된 설정으로 1초짜리 무음을 한 번 보낸다. 응답 텍스트는 보이지 않는다. */
function ConnectionCheck() {
  const [running, setRunning] = useState(false);
  const [result, setResult] = useState<RemoteCheck | null>(null);
  const [error, setError] = useState<string | null>(null);
  const run = async () => {
    setRunning(true);
    setError(null);
    const r = await commands.checkRemoteStt();
    if (r.status === "ok") setResult(r.data);
    else setError(commandErrorText(r.error));
    setRunning(false);
  };
  const shown = result ? remoteCheckText(result) : null;
  return (
    <>
      <button type="button" className="secondary" disabled={running} onClick={() => void run()}>
        {running ? "확인하는 중" : "연결 확인"}
      </button>
      {shown && (
        <p className={`tone-text tone-${shown.tone}`} role="status">
          {shown.text}
        </p>
      )}
      {error && <p className="tone-text tone-error">{error}</p>}
      <p className="hint">저장된 주소·모델·키로 1초짜리 무음을 한 번 보내요. 받아쓴 내용과 사전은 싣지 않아요.</p>
    </>
  );
}

/** 「원격 먼저」인데 이 기기 모델을 받지 않았다: 안내와 받기 단추(`stt.default` 모델). */
function DefaultModelMissing() {
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="callout tone-warn" role="status">
      <p>
        {REMOTE_FIRST_NO_MODEL_TEXT}{" "}
        <button
          type="button"
          className="secondary"
          onClick={() =>
            void commands.startModelDownload().then((r) => setError(r.status === "error" ? commandErrorText(r.error) : null))
          }
        >
          받기
        </button>
      </p>
      {error && <p className="error-text">{error}</p>}
    </div>
  );
}
