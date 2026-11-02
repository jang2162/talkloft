import { useCallback, useEffect, useRef, useState } from "react";
import {
  type ApiKeyView,
  commands,
  events,
  type LlmView,
  type LocalServerInstall,
  type LocalServerProbe,
  type ModelList,
  ROUTES,
  type ScreenEdit,
} from "../bindings";
import { commandErrorText } from "../format";
import { commandGate, hrefOf } from "./logic";
import { KeyRow } from "./ApiKeys";
import {
  API_TRANSMISSION_TEXT,
  apiTransmissionNotice,
  chainText,
  foundServers,
  listModelsOnOpen,
  LLM_METHODS,
  llmFieldDimmed,
  llmMethodLabel,
  LOCAL_SERVER_INSTALL,
  localModelChoices,
  localOnThisDevice,
  localTransmissionText,
  LOW_MEMORY_TEXT,
  lowMemoryWarning,
  profileLlmText,
} from "./screen";
import { Loading } from "./shared";
import { type SaveResult, SaveNote } from "./useScreen";

/** 「기본 모델로」가 쓰는 값(D-07). 백엔드 `settings_screen::llm::DEFAULT_API_MODEL` 과 같다. */
const DEFAULT_API_MODEL = "claude-haiku-5-5";

/**
 * 「정리 방식」(config.md 「설정 화면: 정리 방식(LLM)」, D-48). 방식 넷 중 하나를 `llm.chain` 으로 고르고, API 모델·키와
 * 로컬 서버 주소·모델을 고친다. 칸마다 쓰기 경로로 저장한다. 방식이 쓰지 않는 칸은 흐리게 둔다.
 *
 * 네트워크는 「찾기」, 주소를 저장한 뒤, 이 묶음을 열 때(지금 주소의 모델 목록)만 쓴다(규칙 11).
 */
export function CleanupSection({
  llm,
  save,
  resultOf,
}: {
  llm: LlmView;
  save: (field: string, edit: ScreenEdit) => Promise<SaveResult>;
  resultOf: (field: string) => SaveResult | null;
}) {
  const [below, setBelow] = useState<boolean | null>(null);
  useEffect(() => {
    void commands.llmMemoryBelowRecommended().then((r) => r.status === "ok" && setBelow(r.data));
  }, []);
  const method = llm.method;
  const localTransmission = localTransmissionText(method, llm);
  return (
    <>
      <div className="form">
        <div className="form-row">
          <span className="form-label">방식</span>
          <div className="form-control">
            <ul className="choices" aria-label="정리 방식">
              {LLM_METHODS.map((m) => (
                <li key={m.value}>
                  <label className="check">
                    <input
                      type="radio"
                      name="llm-method"
                      checked={method === m.value}
                      onChange={() => void save("llm_method", { kind: "set_llm_method", method: m.value })}
                    />
                    <span>{m.label}</span>
                  </label>
                </li>
              ))}
              {method == null && (
                <li>
                  <label className="check">
                    <input type="radio" name="llm-method" checked readOnly />
                    <span>{llmMethodLabel(null, llm.chain)}</span>
                  </label>
                  <span className="hint">가져오기로 넣은 체인이에요. 위에서 고르기 전까지 그대로 둬요.</span>
                </li>
              )}
            </ul>
            {lowMemoryWarning(method, below, localOnThisDevice(llm)) && <p className="callout tone-warn">{LOW_MEMORY_TEXT}</p>}
            {apiTransmissionNotice(method) && <p className="hint">{API_TRANSMISSION_TEXT}</p>}
            {localTransmission && <p className="hint">{localTransmission}</p>}
            <SaveNote result={resultOf("llm_method")} />
          </div>
        </div>
      </div>

      <div className={llmFieldDimmed(method, "api") ? "form dimmed" : "form"}>
        <h3>API (Anthropic)</h3>
        <ApiModelRow llm={llm} save={save} result={resultOf("api_model")} />
        <ApiKeyRow llm={llm} />
      </div>

      <div className={llmFieldDimmed(method, "local") ? "form dimmed" : "form"}>
        <h3>자체 서버 (이 기기나 내 서버)</h3>
        <LocalRows llm={llm} method={method} save={save} resultOf={resultOf} />
      </div>

      {llm.profiles.length > 0 && (
        <>
          <p className="hint">
            이 프로필은 위 방식을 따르지 않아요. 프로필의 정리 방식은 <a href={hrefOf(ROUTES.profiles)}>프로필</a>에서 고쳐요.
          </p>
          <ul className="choices" aria-label="자기 체인을 가진 프로필">
            {llm.profiles.map((p) => (
              <li key={p.id}>{profileLlmText(p)}</li>
            ))}
          </ul>
        </>
      )}
      <p className="hint">
        시간 제한·추론 정도·다른 제공자는 「가져오기·내보내기」에서 내보내 고친 뒤 가져와요. 지금 체인: <code>{chainText(llm.chain)}</code>
      </p>
    </>
  );
}

/** 글칸 하나. 저장된 값이 바뀌면(저장·다른 곳에서 바뀜) 칸도 따라간다. */
function useDraft(value: string | null) {
  const [draft, setDraft] = useState(value ?? "");
  useEffect(() => setDraft(value ?? ""), [value]);
  return [draft, setDraft] as const;
}

function ApiModelRow({
  llm,
  save,
  result,
}: {
  llm: LlmView;
  save: (field: string, edit: ScreenEdit) => Promise<SaveResult>;
  result: SaveResult | null;
}) {
  const [draft, setDraft] = useDraft(llm.api_model);
  return (
    <div className="form-row">
      <span className="form-label">API 모델</span>
      <div className="form-control">
        <form
          className="inline-form"
          onSubmit={(e) => {
            e.preventDefault();
            void save("api_model", { kind: "set_api_model", model: draft });
          }}
        >
          <input aria-label="API 모델" spellCheck={false} value={draft} onChange={(e) => setDraft(e.target.value)} />
          <button type="submit" disabled={!draft.trim() || draft.trim() === llm.api_model}>
            저장
          </button>
          {llm.api_model !== DEFAULT_API_MODEL && (
            <button
              type="button"
              className="secondary"
              onClick={() => void save("api_model", { kind: "reset", field: "api_model" })}
            >
              기본 모델로
            </button>
          )}
        </form>
        <SaveNote result={result} />
      </div>
    </div>
  );
}

/** API 키 칸: 「API 키」 절과 같은 줄(`KeyRow`). 키 상태는 이 칸을 열 때와 다른 곳에서 설정이 바뀐 뒤 읽는다. */
function ApiKeyRow({ llm }: { llm: LlmView }) {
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
  const key = keys?.find((k) => k.name === llm.api_key && (k.source === "env") === llm.api_key_env);
  return (
    <div className="form-row">
      <span className="form-label">API 키</span>
      <div className="form-control">
        {!llm.api_key ? (
          <p className="hint">anthropic-fast 제공자가 키를 참조하지 않아요.</p>
        ) : keys == null ? (
          <Loading label="키를 확인하는 중이에요" />
        ) : key ? (
          <ul className="key-list">
            <KeyRow apiKey={key} gate={gate} onChanged={setKeys} />
          </ul>
        ) : (
          <p className="hint">키 상태를 찾지 못했어요. 「API 키」 절에서 확인해 주세요.</p>
        )}
      </div>
    </div>
  );
}

function LocalRows({
  llm,
  method,
  save,
  resultOf,
}: {
  llm: LlmView;
  method: LlmView["method"];
  save: (field: string, edit: ScreenEdit) => Promise<SaveResult>;
  resultOf: (field: string) => SaveResult | null;
}) {
  const [draft, setDraft] = useDraft(llm.local_base_url);
  const [models, setModels] = useState<ModelList | null>(null);
  const [probes, setProbes] = useState<LocalServerProbe[] | null>(null);
  const [finding, setFinding] = useState(false);
  // 모델 목록은 주소 하나에 한 번 읽는다. 늦게 온 다른 주소의 결과는 버린다(`latest`).
  const listedFor = useRef<string | null>(null);
  const latest = useRef<string | null>(null);
  const list = useCallback((target: string) => {
    listedFor.current = target;
    latest.current = target;
    setModels(null);
    void commands.localLlmModels(target).then((result) => latest.current === target && setModels(result));
  }, []);
  // 묶음을 열 때·다른 곳에서 바뀌어 다시 읽을 때: 방식이 로컬을 쓸 때만(`listModelsOnOpen`).
  const url = llm.local_base_url;
  useEffect(() => {
    if (url !== latest.current) setModels(null);
    if (listModelsOnOpen(method, url, listedFor.current) && url) list(url);
  }, [method, url, list]);
  // 주소를 저장한 뒤에는 방식과 상관없이 그 주소를 읽는다(사용자가 시킨 일).
  const saveUrl = (base_url: string) =>
    void save("local_base_url", { kind: "set_local_base_url", base_url }).then((r) => {
      const saved = r.status === "saved" ? r.view.llm.local_base_url : null;
      if (saved) list(saved);
    });
  const find = async () => {
    setFinding(true);
    setProbes(await commands.findLocalLlmServers());
    setFinding(false);
  };
  const found = probes ? foundServers(probes) : null;
  const choices = localModelChoices(models, llm.local_model);
  return (
    <>
      <div className="form-row">
        <span className="form-label">자체 서버 주소</span>
        <div className="form-control">
          <form
            className="inline-form"
            onSubmit={(e) => {
              e.preventDefault();
              saveUrl(draft);
            }}
          >
            <input
              aria-label="자체 서버 주소"
              spellCheck={false}
              placeholder="http://localhost:11434/v1"
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
            />
            <button type="submit" disabled={!draft.trim() || draft.trim() === llm.local_base_url}>
              저장
            </button>
            <button type="button" className="secondary" disabled={finding} onClick={() => void find()}>
              {finding ? "찾는 중" : "찾기"}
            </button>
          </form>
          {found && !found.none && (
            <ul className="server-list" aria-label="찾은 로컬 서버">
              {found.found.map((s) => (
                <li key={s.baseUrl}>
                  <span>
                    {s.name} <code>{s.baseUrl}</code> <span className="hint">모델 {s.models.length}개</span>
                  </span>
                  {s.baseUrl === llm.local_base_url ? (
                    <span className="hint">쓰는 중</span>
                  ) : (
                    <button
                      type="button"
                      className="secondary"
                      onClick={() => saveUrl(s.baseUrl)}
                    >
                      이 서버 쓰기
                    </button>
                  )}
                </li>
              ))}
            </ul>
          )}
          {found?.none && <NotFound />}
          <p className="hint">
            「찾기」는 이 기기의 Ollama·LM Studio 만 찾아요. 내 서버(같은 망·Tailscale 의 GPU 서버)는 주소를 직접 적어요.
          </p>
          <SaveNote result={resultOf("local_base_url")} />
        </div>
      </div>
      <div className="form-row">
        <span className="form-label">로컬 모델</span>
        <div className="form-control">
          {choices.kind === "list" ? (
            <select
              aria-label="로컬 모델"
              value={llm.local_model ?? ""}
              onChange={(e) => void save("local_model", { kind: "set_local_model", model: e.target.value })}
            >
              {llm.local_model == null && <option value="">고르세요</option>}
              {choices.models.map((m) => (
                <option key={m} value={m}>
                  {m}
                </option>
              ))}
            </select>
          ) : (
            <LocalModelText llm={llm} save={save} reason={choices.reason} />
          )}
          <SaveNote result={resultOf("local_model")} />
        </div>
      </div>
    </>
  );
}

function LocalModelText({
  llm,
  save,
  reason,
}: {
  llm: LlmView;
  save: (field: string, edit: ScreenEdit) => Promise<SaveResult>;
  reason: string | null;
}) {
  const [draft, setDraft] = useDraft(llm.local_model);
  return (
    <>
      <form
        className="inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          void save("local_model", { kind: "set_local_model", model: draft });
        }}
      >
        <input aria-label="로컬 모델" spellCheck={false} value={draft} onChange={(e) => setDraft(e.target.value)} />
        <button type="submit" disabled={!draft.trim() || draft.trim() === llm.local_model}>
          저장
        </button>
      </form>
      {reason && <p className="hint">모델 목록을 받지 못해 직접 적어요: {reason}</p>}
    </>
  );
}

/** 두 후보 모두 응답하지 않았다. 설치 안내 링크를 누르면 기본 브라우저로 연다(주소는 백엔드에 고정). */
export function NotFound() {
  const [error, setError] = useState<string | null>(null);
  const open = (server: LocalServerInstall) =>
    void commands.openLocalServerInstall(server).then((r) => setError(r.status === "error" ? commandErrorText(r.error) : null));
  return (
    <div className="callout tone-warn" role="status">
      <p>로컬 서버를 찾지 못했어요. Ollama 나 LM Studio 를 설치하고 켠 뒤 다시 찾아 보세요.</p>
      <ul>
        {LOCAL_SERVER_INSTALL.map((i) => (
          <li key={i.server}>
            <a
              href="#"
              onClick={(e) => {
                e.preventDefault();
                open(i.server);
              }}
            >
              {i.name}
            </a>
          </li>
        ))}
      </ul>
      {error && <p className="error-text">{error}</p>}
    </div>
  );
}
