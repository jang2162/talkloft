import { useEffect, useId, useState } from "react";
import {
  commands,
  events,
  type ContentDebugStatus,
  type DiagnosticsExported,
  type DiagnosticsPreview,
} from "../bindings";
import { commandErrorText } from "../format";
import { t } from "../i18n/index.ts";
import { fromResult, type Load } from "./logic";
import { contentDebugView } from "./screen";
import { ErrorState, Header, Loading } from "./shared";
import { SaveNote, type SaveResult } from "./useScreen";

/** 「문제 해결」(logging.md, 1단계 설정 화면의 「로그·진단」): 내용 디버그 켜기·끄기와 진단 정보 내보내기. */
export function Troubleshoot() {
  const text = t().troubleshoot;
  return (
    <section>
      <Header title={text.title}>{text.intro}</Header>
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
    <>
      <h2>{t().troubleshoot.contentDebug.title}</h2>
      {load.state === "loading" && <Loading />}
      {load.state === "error" && <ErrorState message={load.message} onRetry={read} />}
      {load.state === "ready" && <ContentDebugBody status={load.data} />}
    </>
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
      <p className={`callout tone-${view.tone}`} role="status">
        {view.text}
      </p>
      <div className="actions">
        <button type="button" disabled={busy || !view.canTurnOn} onClick={() => press(1)}>
          {text.oneHour}
        </button>
        <button type="button" className="secondary" disabled={busy || !view.canTurnOn} onClick={() => press(24)}>
          {text.oneDay}
        </button>
        {view.canTurnOff && (
          <button type="button" className="secondary" disabled={busy} onClick={() => press(null)}>
            {text.turnOff}
          </button>
        )}
      </div>
      <SaveNote result={result} />
      <p className="meta">
        {text.aboutBefore}
        <code>{text.aboutFile}</code>
        {text.aboutAfter}
      </p>
    </>
  );
}

export function Diagnostics() {
  const [includeContent, setIncludeContent] = useState(false);
  const includeContentHint = useId();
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
    <>
      <h2>{text.title}</h2>
      <p>{text.intro}</p>
      {!preview ? (
        <div className="actions">
          <button type="button" className="secondary" onClick={() => showPreview(includeContent)}>
            {text.showFiles}
          </button>
        </div>
      ) : (
        <>
          <ul className="files">
            {preview.entries.map((e) => (
              <li key={e.path}>
                <code>{e.path}</code>
                {e.withheld ? text.withheld : ""}
              </li>
            ))}
          </ul>
          <p className="meta">{text.excluded(preview.excluded.join(", "))}</p>
          {preview.content_logs > 0 && (
            <>
              <label className="check">
                <input
                  type="checkbox"
                  checked={includeContent}
                  aria-describedby={includeContentHint}
                  onChange={(e) => {
                    setIncludeContent(e.target.checked);
                    showPreview(e.target.checked);
                  }}
                />
                {text.includeContent}
              </label>
              <p className="hint" id={includeContentHint}>
                {text.includeContentHint}
              </p>
            </>
          )}
          <div className="actions">
            <button type="button" disabled={busy} onClick={exportZip}>
              {busy ? text.making : text.make}
            </button>
          </div>
        </>
      )}
      {result && (
        <p className="callout tone-ok" role="status">
          {text.made}
          <code>{result.path}</code>
          {result.skipped.length > 0 && text.skipped(result.skipped.length)}

        </p>
      )}
      {error && <ErrorState message={error} />}
    </>
  );
}
