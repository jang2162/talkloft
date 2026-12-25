import { Button, Code, Text, TextInput } from "@develma/ui";
import { useCallback, useEffect, useRef, useState } from "react";
import { type ApiKeyView, commands, events } from "../bindings";
import { commandErrorText } from "../format";
import { t } from "../i18n/index.ts";
import { commandGate, fromResult, type Load } from "./logic";
import { keysChangedNote, type RowNote } from "./prefsLogic";
import { apiKeyLabels, apiKeyText } from "./screen";
import {
  Badge,
  ConfirmButton,
  Empty,
  ErrorState,
  Header,
  Loading,
  RowNoteView,
  SavedCheck,
  ToneText,
  useSavedCheck,
} from "./uikit";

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
  const text = t().keys;
  if (load.state === "loading") return <Loading label={t().common.keysChecking} />;
  if (load.state === "error") return <ErrorState message={load.message} onRetry={read} />;
  const keys = load.data;
  const setKeys = (data: ApiKeyView[]) => setLoad({ state: "ready", data });
  return (
    <section>
      <Header title={text.title}>{text.intro}</Header>
      {keys.length === 0 ? (
        <Empty title={text.emptyTitle}>
          {text.emptyBefore}
          <Code>{text.emptyCode}</Code>
          {text.emptyAfter}
        </Empty>
      ) : (
        <ul className="kit-keys">
          {keys.map((key) => (
            <KeyRow key={`${key.source}:${key.name}`} apiKey={key} gate={gate} onChanged={setKeys} />
          ))}
        </ul>
      )}
    </section>
  );
}

/**
 * 키 하나의 줄. 「정리」 탭의 API 키 칸과 「음성 인식」 탭의 원격 키도 이 줄을 그대로 쓴다(config.md 「설정 화면: 정리 방식(LLM)」).
 * 주 줄은 키를 쓰는 제공자 이름이고, 참조(`keychain:<이름>`)는 「자세히」 아래에 둔다(`apiKeyLabels`, D-68).
 * 넣기·지우기 뒤의 반영 결과(키를 다시 읽어 구성을 다시 만든 것)는 창 안에서 한 일이라 토스트가 아니라 이 줄 옆에 보인다:
 * 깨끗하면 체크 표시, 경고·적용하지 못함은 줄 아래에 고정한다(`keysChangedNote`).
 */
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
  const [saved, markSaved] = useSavedCheck();
  const [note, setNote] = useState<RowNote | null>(null);
  const text = t().keys;
  const status = apiKeyText(apiKey);
  const labels = apiKeyLabels(apiKey);
  // 다른 서버의 토큰도 저장소에는 있다. 「붙여 넣기」로 새 키를 권하지 않는다(D-93).
  const present = apiKey.state.kind === "present" || apiKey.state.kind === "other_server";
  const run = (action: () => ReturnType<typeof commands.deleteApiKey>) => {
    setBusy(true);
    setError(null);
    setNote(null);
    void gate.run(action).then((r) => {
      setBusy(false);
      if (r.status === "ok") {
        const shown = keysChangedNote(r.data);
        if (shown.saved) markSaved();
        setNote(shown.note);
        onChanged(r.data.keys);
        setValue("");
      } else setError(commandErrorText(r.error));
    });
  };
  return (
    <li>
      <p className="kit-key-name">
        <strong>{labels.title}</strong>{" "}
        {status.tone === "ok" ? <Text color="muted">{status.label}</Text> : <Badge tone={status.tone}>{status.label}</Badge>}{" "}
        <SavedCheck at={saved} />
      </p>
      {status.reason && (
        <ToneText tone="error" live>
          {text.reason(status.reason)}
        </ToneText>
      )}
      <details className="kit-hint">
        <summary>{text.details}</summary>
        {text.reference}
        <Code>{labels.reference}</Code>
      </details>
      {apiKey.source === "keychain" && apiKey.state.kind !== "reserved" && (
        <form
          className="kit-form"
          onSubmit={(e) => {
            e.preventDefault();
            run(() => commands.setApiKey(apiKey.name, value));
          }}
        >
          <TextInput
            type="password"
            autoComplete="off"
            spellCheck={false}
            aria-label={labels.input}
            placeholder={present ? text.replace : text.paste}
            value={value}
            onChange={(e) => setValue(e.target.value)}
          />
          <Button type="submit" disabled={busy || !value.trim()}>
            {text.save}
          </Button>
          {present && (
            <ConfirmButton
              label={text.delete}
              message={text.deleteConfirm(labels.title)}
              confirm={text.delete}
              disabled={busy}
              onConfirm={() => run(() => commands.deleteApiKey(apiKey.name))}
            />
          )}
        </form>
      )}
      {note && <RowNoteView note={note} />}
      {error && <ErrorState message={error} />}
    </li>
  );
}
