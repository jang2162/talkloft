import { Button, Code, Link, List, ListItem, NativeSelect, Text } from "@develma/ui";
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
import { t } from "../i18n/index.ts";
import { KeyRow } from "./ApiKeys";
import { commandGate, hrefOf } from "./logic";
import type { Store } from "./Preferences";
import { commitText } from "./prefsLogic";
import {
  apiTransmissionText,
  apiTransmissionNotice,
  chainText,
  foundServers,
  listModelsOnOpen,
  llmMethods,
  llmFieldDimmed,
  llmMethodLabel,
  localServerInstall,
  localModelChoices,
  localOnThisDevice,
  localTransmissionText,
  lowMemoryText,
  lowMemoryWarning,
  profileLlmText,
} from "./screen";
import type { RowResults } from "./useScreen";
import { GatewayButton } from "./Relay";
import { Actions, Below, Callout, CommitInput, Group, Hint, Loading, OwnMethodProfiles, Row } from "./uikit";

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
  const msg = t().prefs.cleanup;
  return (
    <>
      <Group title={msg.method}>
        <Row
          label={msg.cleanupMethod}
          hint={method == null ? msg.customHint : method === "no_llm" ? msg.noLlmHint : undefined}
          saved={results.saved("llm_method")}
          note={results.note("llm_method")}
          below={
            <Below>
              {lowMemoryWarning(method, below, localOnThisDevice(llm)) && <Callout tone="warn">{lowMemoryText()}</Callout>}
              {apiTransmissionNotice(method) && <Hint>{apiTransmissionText()}</Hint>}
              {localTransmission && <Hint>{localTransmission}</Hint>}
            </Below>
          }
        >
          <NativeSelect
            aria-label={msg.cleanupMethod}
            value={method ?? CUSTOM}
            onChange={(e) => {
              if (e.target.value === CUSTOM) return;
              void store("llm_method", { kind: "set_llm_method", method: e.target.value as LlmMethod });
            }}
          >
            {llmMethods().map((m) => (
              <option key={m.value} value={m.value}>
                {m.label}
              </option>
            ))}
            {method == null && <option value={CUSTOM}>{llmMethodLabel(null, llm.chain)}</option>}
          </NativeSelect>
        </Row>
      </Group>

      <div className={llmFieldDimmed(method, "api") ? "dimmed" : undefined}>
        <Group title={msg.api}>
          <ApiModelRow llm={llm} store={store} results={results} />
          <ApiKeyRow llm={llm} />
        </Group>
      </div>

      <div className={llmFieldDimmed(method, "local") ? "dimmed" : undefined}>
        <Group title={msg.local}>
          <LocalRows llm={llm} method={method} store={store} results={results} />
        </Group>
      </div>

      {llm.profiles.length > 0 && (
        <OwnMethodProfiles label={msg.profilesLabel} lines={llm.profiles.map((p) => ({ id: p.id, text: profileLlmText(p) }))}>
          {msg.profilesBefore}
          <Link href={hrefOf(ROUTES.profiles)}>{msg.profilesLink}</Link>
          {msg.profilesAfter}
        </OwnMethodProfiles>
      )}
      <Text as="p" size="sm" color="muted" className="kit-foot-note">
        {msg.footer}
      </Text>
      <details className="kit-hint">
        <summary>{msg.details}</summary>
        {msg.currentChain}
        <Code>{chainText(llm.chain)}</Code>
      </details>
    </>
  );
}

/**
 * API 모델 글칸. 내장 기본값이 없는 칸이라 바뀜 점을 붙이지 않고, 「기본 모델로」가 값을 써 넣는다(D-48, config.md 「설정 창의
 * 틀」).
 */
function ApiModelRow({ llm, store, results }: { llm: LlmView; store: Store<ScreenEdit>; results: RowResults }) {
  const msg = t().prefs.cleanup;
  return (
    <Row label={msg.model} saved={results.saved("api_model")} note={results.note("api_model")}>
      <CommitInput
        aria-label={msg.apiModelLabel}
        value={llm.api_model}
        onCommit={(draft) => {
          const model = commitText(draft, llm.api_model);
          if (model) void store("api_model", { kind: "set_api_model", model });
        }}
      />
      {llm.api_model !== DEFAULT_API_MODEL && (
        <Button color="neutral" onClick={() => void store("api_model", { kind: "reset", field: "api_model" })}>
          {msg.defaultModel}
        </Button>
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
      label={t().prefs.cleanup.apiKey}
      below={
        llm.api_key &&
        keys != null &&
        key && (
          <ul className="kit-keys">
            <KeyRow apiKey={key} gate={gate} onChanged={setKeys} />
          </ul>
        )
      }
    >
      {!llm.api_key ? (
        <Text color="muted">{t().prefs.cleanup.noKeyRef}</Text>
      ) : keys == null ? (
        <Loading label={t().common.keysChecking} />
      ) : (
        !key && <Text color="muted">{t().common.keyStateMissing}</Text>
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
  const msg = t().prefs.cleanup;
  return (
    <>
      <Row
        label={msg.serverUrl}
        hint={msg.serverUrlHint}
        saved={results.saved("local_base_url")}
        note={results.note("local_base_url")}
        below={
          <>
            {found && !found.none && (
              <List divider aria-label={msg.foundLabel}>
                {found.found.map((s) => (
                  <ListItem
                    key={s.baseUrl}
                    title={s.name}
                    action={
                      s.baseUrl === llm.local_base_url ? (
                        <Text color="muted">{t().common.inUse}</Text>
                      ) : (
                        <Button size="sm" color="neutral" onClick={() => saveUrl(s.baseUrl)}>
                          {msg.useServer}
                        </Button>
                      )
                    }
                  >
                    <Code>{s.baseUrl}</Code> · {msg.modelCount(s.models.length)}
                  </ListItem>
                ))}
              </List>
            )}
            {found?.none && (
              <Below>
                <NotFound />
              </Below>
            )}
          </>
        }
      >
        <CommitInput
          aria-label={msg.localUrlLabel}
          placeholder="http://localhost:11434/v1"
          value={llm.local_base_url}
          onCommit={(draft) => {
            const base_url = commitText(draft, llm.local_base_url);
            if (base_url) saveUrl(base_url);
          }}
        />
        <Button color="neutral" disabled={finding} onClick={() => void find()}>
          {finding ? msg.finding : msg.find}
        </Button>
        {/* 「릴레이 주소 쓰기」(D-74 「게이트웨이로 쓰기」): 쓰는 릴레이가 있을 때만. 주소·키를 한 쓰기에 바꾼다(셸). */}
        {llm.gateway && llm.local_base_url !== llm.gateway.base_url && (
          <GatewayButton
            label={msg.useRelay}
            current={llm.local_base_url}
            gateway={llm.gateway.base_url}
            write={() => void store("local_base_url", { kind: "use_relay_for_llm" })}
          />
        )}
      </Row>
      {llm.gateway && llm.local_base_url === llm.gateway.base_url && (
        <Below>
          <Hint>{msg.relayNoWarmUp}</Hint>
        </Below>
      )}
      <Row
        label={msg.model}
        hint={choices.kind === "list" ? undefined : choices.reason ? msg.listFailed(choices.reason) : undefined}
        saved={results.saved("local_model")}
        note={results.note("local_model")}
      >
        {choices.kind === "list" ? (
          <NativeSelect
            aria-label={msg.localModelLabel}
            value={llm.local_model ?? ""}
            onChange={(e) => void store("local_model", { kind: "set_local_model", model: e.target.value })}
          >
            {llm.local_model == null && <option value="">{msg.choose}</option>}
            {choices.models.map((m) => (
              <option key={m} value={m}>
                {m}
              </option>
            ))}
          </NativeSelect>
        ) : (
          <CommitInput
            aria-label={msg.localModelLabel}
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
    <Callout tone="warn" live>
      <p className="kit-line">{t().prefs.cleanup.notFound}</p>
      <Actions>
        {localServerInstall().map((i) => (
          <Button key={i.server} size="sm" color="neutral" onClick={() => open(i.server)}>
            {i.name}
          </Button>
        ))}
      </Actions>
      {error && <p className="error-text">{error}</p>}
    </Callout>
  );
}
