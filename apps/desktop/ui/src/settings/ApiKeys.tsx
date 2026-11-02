import { useCallback, useEffect, useRef, useState } from "react";
import { type ApiKeyView, commands, events } from "../bindings";
import { commandErrorText } from "../format";
import { commandGate, fromResult, type Load } from "./logic";
import { apiKeyText } from "./screen";
import { Badge, Empty, ErrorState, Header, Loading } from "./shared";

/**
 * 「API 키」(config.md 「1단계 설정 화면」): LLM 제공자가 참조하는 `keychain:<이름>` 키를 OS 보안 저장소에 넣고 지운다.
 * 넣은 키는 다시 보이지 않는다. 설정 값은 바꾸지 않으므로 쓰기 경로를 지나지 않는다. 키 상태는 보안 저장소를 읽으므로
 * 설정 화면 값과 따로 읽는다(`api_keys`). 다른 곳에서 설정이 바뀌면 참조가 바뀌었을 수 있어 다시 읽되, 키를 넣고 지우는
 * 명령이 도는 동안 온 알림은 건너뛴다(`commandGate`).
 */
export function ApiKeys() {
  const [load, setLoad] = useState<Load<ApiKeyView[]>>({ state: "loading" });
  const gate = useRef(commandGate()).current;
  const read = useCallback(() => void commands.apiKeys().then((r) => setLoad(fromResult(r))), []);
  useEffect(() => {
    read();
    const off = events.configReloaded.listen(() => {
      if (gate.shouldReload()) read();
    });
    return () => void off.then((f) => f());
  }, [read, gate]);
  if (load.state === "loading") return <Loading label="키를 확인하는 중이에요" />;
  if (load.state === "error") return <ErrorState message={load.message} onRetry={read} />;
  const keys = load.data;
  const setKeys = (data: ApiKeyView[]) => setLoad({ state: "ready", data });
  return (
    <section>
      <Header title="API 키">LLM 정리와 원격 STT 서버에 쓰는 키예요. OS 보안 저장소에만 넣고, 화면·로그·설정 파일에는 남기지 않아요.</Header>
      {keys.length === 0 ? (
        <Empty title="키를 쓰는 LLM 제공자가 없어요">
          <p className="hint">제공자 설정에 <code>api_key: keychain:이름</code> 을 적으면 여기에 나와요.</p>
        </Empty>
      ) : (
        <ul className="key-list">
          {keys.map((key) => (
            <KeyRow key={`${key.source}:${key.name}`} apiKey={key} gate={gate} onChanged={setKeys} />
          ))}
        </ul>
      )}
    </section>
  );
}

/** 키 하나의 줄. 「정리 방식」의 API 키 칸도 이 줄을 그대로 쓴다(config.md 「설정 화면: 정리 방식(LLM)」). */
export function KeyRow({
  apiKey,
  gate,
  onChanged,
}: {
  apiKey: ApiKeyView;
  gate: ReturnType<typeof commandGate>;
  onChanged: (keys: ApiKeyView[]) => void;
}) {
  const [value, setValue] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const status = apiKeyText(apiKey);
  const present = apiKey.state.kind === "present";
  const run = (action: () => ReturnType<typeof commands.deleteApiKey>) => {
    setBusy(true);
    setError(null);
    void gate.run(action).then((r) => {
      setBusy(false);
      if (r.status === "ok") {
        onChanged(r.data);
        setValue("");
      } else setError(commandErrorText(r.error));
    });
  };
  return (
    <li>
      <p className="key-name">
        <code>
          {apiKey.source === "keychain" ? "keychain" : "env"}:{apiKey.name}
        </code>{" "}
        <Badge tone={status.tone}>{status.label}</Badge>
      </p>
      {status.reason && (
        <p className="tone-text tone-error" role="alert">
          이유: {status.reason}
        </p>
      )}
      <p className="hint">쓰는 제공자: {apiKey.providers.join(", ")}</p>
      {apiKey.source === "keychain" && (
        <form
          className="inline-form"
          onSubmit={(e) => {
            e.preventDefault();
            run(() => commands.setApiKey(apiKey.name, value));
          }}
        >
          <input
            type="password"
            autoComplete="off"
            spellCheck={false}
            aria-label={`${apiKey.name} 키`}
            placeholder={present ? "새 키로 바꾸기" : "키 붙여넣기"}
            value={value}
            onChange={(e) => setValue(e.target.value)}
          />
          <button type="submit" disabled={busy || !value.trim()}>
            저장
          </button>
          {present && (
            <button type="button" className="secondary" disabled={busy} onClick={() => run(() => commands.deleteApiKey(apiKey.name))}>
              지우기
            </button>
          )}
        </form>
      )}
      {error && <ErrorState message={error} />}
    </li>
  );
}
