import { useCallback, useEffect, useRef, useState } from "react";
import {
  type ApiKeyView,
  commands,
  events,
  type LlmMethod,
  type LlmView,
  type LocalServerInstall,
  type LocalServerProbe,
  type ModelList,
  ROUTES,
  type ScreenEdit,
} from "../bindings";
import { commandErrorText } from "../format";
import { KeyRow } from "./ApiKeys";
import { commandGate, hrefOf } from "./logic";
import type { Store } from "./Preferences";
import { commitText } from "./prefsLogic";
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
import { CommitInput, Group, Row } from "./ui";
import type { RowResults } from "./useScreen";

/** 「기본 모델로」가 쓰는 값(D-07). 백엔드 `settings_screen::llm::DEFAULT_API_MODEL` 과 같다. */
const DEFAULT_API_MODEL = "claude-haiku-5-5";

/** 저장된 체인이 넷과 다를 때(`method` 가 `null`)의 고르기 값. 고르기 전까지 바꾸지 않는다. */
const CUSTOM = "custom";

/**
 * 「정리」 탭(config.md 「설정 화면: 정리 방식(LLM)」, D-48·D-68). 방식 넷 중 하나를 `llm.chain` 으로 고르고, API 모델·키와
 * 로컬 서버 주소·모델을 고친다. 칸마다 쓰기 경로로 저장한다. 방식이 쓰지 않는 칸은 흐리게 둔다(값은 남는다).
 *
 * 네트워크는 「찾기」, 주소를 저장한 뒤, 이 탭을 열 때(지금 주소의 모델 목록)만 쓴다(규칙 11).
 */
export function CleanupTab({ llm, store, results }: { llm: LlmView; store: Store<ScreenEdit>; results: RowResults }) {
  const [below, setBelow] = useState<boolean | null>(null);
  useEffect(() => {
    void commands.llmMemoryBelowRecommended().then((r) => r.status === "ok" && setBelow(r.data));
  }, []);
  const method = llm.method;
  const localTransmission = localTransmissionText(method, llm);
  return (
    <>
      <Group title="방식">
        <Row
          label="정리 방식"
          hint={method == null ? "가져오기로 넣은 체인이에요. 고르기 전까지 그대로 둬요." : undefined}
          saved={results.saved("llm_method")}
          note={results.note("llm_method")}
          below={
            <>
              {lowMemoryWarning(method, below, localOnThisDevice(llm)) && <p className="callout tone-warn">{LOW_MEMORY_TEXT}</p>}
              {apiTransmissionNotice(method) && <p className="hint">{API_TRANSMISSION_TEXT}</p>}
              {localTransmission && <p className="hint">{localTransmission}</p>}
            </>
          }
        >
          <select
            aria-label="정리 방식"
            value={method ?? CUSTOM}
            onChange={(e) => {
              if (e.target.value === CUSTOM) return;
              void store("llm_method", { kind: "set_llm_method", method: e.target.value as LlmMethod });
            }}
          >
            {LLM_METHODS.map((m) => (
              <option key={m.value} value={m.value}>
                {m.label}
              </option>
            ))}
            {method == null && <option value={CUSTOM}>{llmMethodLabel(null, llm.chain)}</option>}
          </select>
        </Row>
      </Group>

      <div className={llmFieldDimmed(method, "api") ? "dimmed" : undefined}>
        <Group title="API (Anthropic)">
          <ApiModelRow llm={llm} store={store} results={results} />
          <ApiKeyRow llm={llm} />
        </Group>
      </div>

      <div className={llmFieldDimmed(method, "local") ? "dimmed" : undefined}>
        <Group title="자체 서버 (이 기기나 내 서버)">
          <LocalRows llm={llm} method={method} store={store} results={results} />
        </Group>
      </div>

      {llm.profiles.length > 0 && (
        <div className="group-note">
          <p className="hint">
            이 프로필은 위 방식을 따르지 않아요. 프로필의 정리 방식은 <a href={hrefOf(ROUTES.profiles)}>프로필</a>에서 고쳐요.
          </p>
          <ul className="choices" aria-label="자기 체인을 가진 프로필">
            {llm.profiles.map((p) => (
              <li key={p.id}>{profileLlmText(p)}</li>
            ))}
          </ul>
        </div>
      )}
      <p className="hint">프롬프트·시간 제한·추론 정도·다른 제공자는 「가져오기·내보내기」에서 내보내 고친 뒤 가져와요.</p>
      <details className="hint">
        <summary>자세히</summary>
        지금 체인: <code>{chainText(llm.chain)}</code>
      </details>
    </>
  );
}

/**
 * API 모델 글칸. 내장 기본값이 없는 칸이라 바뀜 점을 붙이지 않고, 「기본 모델로」가 값을 써 넣는다(D-48, config.md 「설정 창의
 * 틀」).
 */
function ApiModelRow({ llm, store, results }: { llm: LlmView; store: Store<ScreenEdit>; results: RowResults }) {
  return (
    <Row label="모델" saved={results.saved("api_model")} note={results.note("api_model")}>
      <CommitInput
        aria-label="API 모델"
        value={llm.api_model}
        onCommit={(draft) => {
          const model = commitText(draft, llm.api_model);
          if (model) void store("api_model", { kind: "set_api_model", model });
        }}
      />
      {llm.api_model !== DEFAULT_API_MODEL && (
        <button type="button" className="secondary" onClick={() => void store("api_model", { kind: "reset", field: "api_model" })}>
          기본 모델로
        </button>
      )}
    </Row>
  );
}

/** API 키 칸: 「API 키」 화면과 같은 줄(`KeyRow`). 키 상태는 이 칸을 열 때와 다른 곳에서 설정이 바뀐 뒤 읽는다. */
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
    <Row
      label="API 키"
      below={
        llm.api_key &&
        keys != null &&
        key && (
          <ul className="key-list">
            <KeyRow apiKey={key} gate={gate} onChanged={setKeys} />
          </ul>
        )
      }
    >
      {!llm.api_key ? (
        <span className="hint">anthropic-fast 제공자가 키를 참조하지 않아요.</span>
      ) : keys == null ? (
        <Loading label="키를 확인하는 중이에요" />
      ) : (
        !key && <span className="hint">키 상태를 찾지 못했어요. 「API 키」 화면에서 확인해 주세요.</span>
      )}
    </Row>
  );
}

function LocalRows({
  llm,
  method,
  store,
  results,
}: {
  llm: LlmView;
  method: LlmView["method"];
  store: Store<ScreenEdit>;
  results: RowResults;
}) {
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
  // 탭을 열 때·다른 곳에서 바뀌어 다시 읽을 때: 방식이 로컬을 쓸 때만(`listModelsOnOpen`).
  const url = llm.local_base_url;
  useEffect(() => {
    if (url !== latest.current) setModels(null);
    if (listModelsOnOpen(method, url, listedFor.current) && url) list(url);
  }, [method, url, list]);
  // 주소를 저장한 뒤에는 방식과 상관없이 그 주소를 읽는다(사용자가 시킨 일).
  const saveUrl = (base_url: string) =>
    void store("local_base_url", { kind: "set_local_base_url", base_url }).then((r) => {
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
      <Row
        label="서버 주소"
        hint="「찾기」는 이 기기의 Ollama·LM Studio 만 찾아요. 내 서버(같은 망·Tailscale 의 GPU 서버)는 주소를 직접 적어요."
        saved={results.saved("local_base_url")}
        note={results.note("local_base_url")}
        below={
          <>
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
                      <button type="button" className="secondary" onClick={() => saveUrl(s.baseUrl)}>
                        이 서버 쓰기
                      </button>
                    )}
                  </li>
                ))}
              </ul>
            )}
            {found?.none && <NotFound />}
          </>
        }
      >
        <CommitInput
          aria-label="자체 서버 주소"
          placeholder="http://localhost:11434/v1"
          value={llm.local_base_url}
          onCommit={(draft) => {
            const base_url = commitText(draft, llm.local_base_url);
            if (base_url) saveUrl(base_url);
          }}
        />
        <button type="button" className="secondary" disabled={finding} onClick={() => void find()}>
          {finding ? "찾는 중" : "찾기"}
        </button>
      </Row>
      <Row
        label="모델"
        hint={choices.kind === "list" ? undefined : choices.reason ? `모델 목록을 받지 못해 직접 적어요: ${choices.reason}` : undefined}
        saved={results.saved("local_model")}
        note={results.note("local_model")}
      >
        {choices.kind === "list" ? (
          <select
            aria-label="로컬 모델"
            value={llm.local_model ?? ""}
            onChange={(e) => void store("local_model", { kind: "set_local_model", model: e.target.value })}
          >
            {llm.local_model == null && <option value="">고르세요</option>}
            {choices.models.map((m) => (
              <option key={m} value={m}>
                {m}
              </option>
            ))}
          </select>
        ) : (
          <CommitInput
            aria-label="로컬 모델"
            value={llm.local_model}
            onCommit={(draft) => {
              const model = commitText(draft, llm.local_model);
              if (model) void store("local_model", { kind: "set_local_model", model });
            }}
          />
        )}
      </Row>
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
