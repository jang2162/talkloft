import { useEffect, useState } from "react";
import {
  commands,
  events,
  type ContentDebugStatus,
  type DiagnosticsExported,
  type DiagnosticsPreview,
} from "../bindings";
import { commandErrorText } from "../format";
import { fromResult, type Load } from "./logic";
import { contentDebugView } from "./screen";
import { ErrorState, Header, Loading } from "./shared";
import { SaveNote, type SaveResult } from "./useScreen";

/** 「문제 해결」(logging.md, 1단계 설정 화면의 「로그·진단」): 내용 디버그 켜기·끄기와 진단 정보 내보내기. */
export function Troubleshoot() {
  return (
    <section>
      <Header title="문제 해결">문제를 알릴 때 쓸 로그와 진단 정보예요. 앱은 이것을 어디에도 보내지 않아요.</Header>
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
      <h2>내용 디버그 모드</h2>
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
          1시간 켜기
        </button>
        <button type="button" className="secondary" disabled={busy || !view.canTurnOn} onClick={() => press(24)}>
          24시간 켜기
        </button>
        {view.canTurnOff && (
          <button type="button" className="secondary" disabled={busy} onClick={() => press(null)}>
            끄기
          </button>
        )}
      </div>
      <SaveNote result={result} />
      <p className="meta">
        켜져 있는 동안 받아쓴 내용을 <code>logs/content-날짜.log</code> 에만 따로 남기고, 트레이 아이콘에 빨간 점을 붙여요. 정한
        시간이 지나면 저절로 꺼지고, 내용 로그는 꺼진 뒤 24시간이 지나면 지워져요. 창 제목·클립보드·API 키는 켜져 있어도 남기지
        않아요.
      </p>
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

  return (
    <>
      <h2>진단 정보 내보내기</h2>
      <p>로그·설정 사본·시스템 정보를 zip 파일 하나로 만들어요. 어디에도 보내지 않아요.</p>
      {!preview ? (
        <div className="actions">
          <button type="button" className="secondary" onClick={() => showPreview(includeContent)}>
            포함할 파일 보기
          </button>
        </div>
      ) : (
        <>
          <ul className="files">
            {preview.entries.map((e) => (
              <li key={e.path}>
                <code>{e.path}</code>
                {e.withheld ? " (설정 사본 대신 이유만 넣어요)" : ""}
              </li>
            ))}
          </ul>
          <p className="meta">넣지 않는 것: {preview.excluded.join(", ")}</p>
          {preview.content_logs > 0 && (
            <label className="check">
              <input
                type="checkbox"
                checked={includeContent}
                onChange={(e) => {
                  setIncludeContent(e.target.checked);
                  showPreview(e.target.checked);
                }}
              />
              내용 디버그 로그도 넣기 (받아쓴 내용이 들어 있어요)
            </label>
          )}
          <div className="actions">
            <button type="button" disabled={busy} onClick={exportZip}>
              {busy ? "만드는 중…" : "저장할 곳 골라 만들기"}
            </button>
          </div>
        </>
      )}
      {result && (
        <p className="callout tone-ok" role="status">
          만들었어요: <code>{result.path}</code>
          {result.skipped.length > 0 && ` (그사이 지워진 파일 ${result.skipped.length}개는 빠졌어요)`}
        </p>
      )}
      {error && <ErrorState message={error} />}
    </>
  );
}
