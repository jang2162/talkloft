import { Button, Code, List, ListItem } from "@develma/ui";
import { useEffect, useState } from "react";
import { commands, events, type ContentDebugStatus, type DiagnosticsExported, type DiagnosticsPreview } from "../bindings";
import { commandErrorText } from "../format";
import { t } from "../i18n/index.ts";
import { fromResult, type Load } from "./logic";
import { contentDebugView } from "./screen";
import { Actions, Callout, Check, ErrorState, Group, Header, Hint, Loading } from "./uikit";
import { SaveNote, type SaveResult } from "./useScreen";

/** 「문제 해결」(logging.md, 1단계 설정 화면의 「로그·진단」): 내용 디버그 켜기·끄기와 진단 정보 내보내기. */
export function Troubleshoot() {
  const text = t().troubleshoot;
  return (
    <section>
      <Header title={text.title} />
      <ContentDebug />
      <Diagnostics />
    </section>
  );
}

function ContentDebug() {
  const [load, setLoad] = useState<Load<ContentDebugStatus>>({ state: "loading" });
  const read = () => void commands.contentDebugStatus().then((r) => setLoad(fromResult(r)));
  useEffect(() => {
    read();
    const off = events.contentDebugStatus.listen((e) => setLoad({ state: "ready", data: e.payload }));
    return () => void off.then((f) => f());
  }, []);

  return (
    <Group bare title={t().troubleshoot.contentDebug.title}>
      {load.state === "loading" && <Loading />}
      {load.state === "error" && <ErrorState message={load.message} onRetry={read} />}
      {load.state === "ready" && <ContentDebugBody status={load.data} />}
    </Group>
  );
}

/**
 * 켜기(1시간·24시간)는 지금 시각에 고른 시간을 더한 끝 시각을, 끄기는 지금 시각을 `logging.content_debug_until` 에
 * 쓰기 경로로 저장한다. 바뀐 상태는 `content-debug-status` 이벤트로 오고 트레이도 같은 때 바뀐다.
 */
function ContentDebugBody({ status }: { status: ContentDebugStatus }) {
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<SaveResult | null>(null);
  const text = t().troubleshoot.contentDebug;
  const view = contentDebugView(status);
  const press = (hours: number | null) => {
    setBusy(true);
    void commands.setContentDebug(hours).then((r) => {
      setBusy(false);
      const saved = r.status === "ok" ? r.data : r;
      // 저장했으면 상태 문구가 알린다. 저장하지 못했을 때만 그 이유를 버튼 옆에 둔다.
      setResult(saved.status === "saved" && saved.warnings.length === 0 ? null : saved);
    });
  };
  return (
    <>
      <Callout tone={view.tone} live>
        {view.text}
      </Callout>
      <Actions>
        <Button disabled={busy || !view.canTurnOn} onClick={() => press(1)}>
          {text.oneHour}
        </Button>
        <Button color="neutral" disabled={busy || !view.canTurnOn} onClick={() => press(24)}>
          {text.oneDay}
        </Button>
        {view.canTurnOff && (
          <Button color="neutral" disabled={busy} onClick={() => press(null)}>
            {text.turnOff}
          </Button>
        )}
      </Actions>
      <SaveNote result={result} />
      <Hint>
        {text.aboutBefore}
        <Code size="sm">{text.aboutFile}</Code>
        {text.aboutAfter}
      </Hint>
    </>
  );
}

export function Diagnostics() {
  const [includeContent, setIncludeContent] = useState(false);
  const [preview, setPreview] = useState<DiagnosticsPreview | null>(null);
  const [result, setResult] = useState<DiagnosticsExported | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const showPreview = (include: boolean) => {
    setError(null);
    void commands.diagnosticsPreview(include).then((r) => {
      if (r.status === "ok") setPreview(r.data);
      else setError(commandErrorText(r.error));
    });
  };

  const exportZip = () => {
    setBusy(true);
    setError(null);
    void commands.exportDiagnostics(includeContent).then((r) => {
      setBusy(false);
      if (r.status === "error") setError(commandErrorText(r.error));
      else if (r.data) setResult(r.data);
    });
  };

  const text = t().troubleshoot.diagnostics;
  return (
    <Group bare title={text.title} hint={text.intro}>
      {!preview ? (
        <Actions>
          <Button color="neutral" onClick={() => showPreview(includeContent)}>
            {text.showFiles}
          </Button>
        </Actions>
      ) : (
        <>
          <List size="sm" className="kit-box">
            {preview.entries.map((e) => (
              <ListItem key={e.path} title={<Code>{e.path}</Code>}>
                {e.withheld ? text.withheld : undefined}
              </ListItem>
            ))}
          </List>
          <Hint>{text.excluded(preview.excluded.join(", "))}</Hint>
          {preview.content_logs > 0 && (
            <Check
              checked={includeContent}
              hint={text.includeContentHint}
              onChange={(on) => {
                setIncludeContent(on);
                showPreview(on);
              }}
            >
              {text.includeContent}
            </Check>
          )}
          <Actions>
            <Button disabled={busy} onClick={exportZip}>
              {busy ? text.making : text.make}
            </Button>
          </Actions>
        </>
      )}
      {result && (
        <Callout tone="ok" live>
          {text.made}
          <Code>{result.path}</Code>
          {result.skipped.length > 0 && text.skipped(result.skipped.length)}
        </Callout>
      )}
      {error && <ErrorState message={error} />}
    </Group>
  );
}
