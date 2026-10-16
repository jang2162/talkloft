import { useEffect, useState } from "react";
import {
  commands,
  events,
  type ContentDebugStatus,
  type DiagnosticsExported,
  type DiagnosticsPreview,
} from "../bindings";
import { fromResult, type Load } from "./logic";
import { ErrorState, Header, Loading } from "./shared";

/** 「문제 해결」(logging.md): 내용 디버그 모드 상태와 진단 정보 내보내기. */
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

function ContentDebugBody({ status }: { status: ContentDebugStatus }) {
  return (
    <>
      {status.unavailable ? (
        <p className="callout tone-warn">로그를 걸지 못해 쓸 수 없어요.</p>
      ) : status.active ? (
        <p className="callout tone-warn">
          켜져 있어요. {status.until_local}까지 받아쓴 내용을 별도 로그 파일에 남겨요.
        </p>
      ) : (
        <p>꺼져 있어요. 받아쓴 내용은 로그에 남지 않아요.</p>
      )}
      {/* 켜기·끄기 버튼은 구현 안내 작업 14 가 쓰기 경로(`Edit::ContentDebug`)로 만든다. 그때까지는 내보내 고친 뒤 가져온다. */}
      <p className="meta">
        켜려면 <code>talkloft settings export</code> 로 내보낸 <code>config.yaml</code> 의 <code>{status.key}</code> 에 끝나는
        시각을 적고(예: <code>"2026-10-14T15:00:00+09:00"</code>, 1시간이나 24시간 뒤) <code>talkloft settings import</code> 로
        넣으세요. 끄려면 <code>null</code> 로 되돌려 넣어요. 시각이 지나면 저절로 꺼지고, 내용 로그는 꺼진 뒤 24시간이 지나면
        지워져요.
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
      else setError(r.error);
    });
  };

  const exportZip = () => {
    setBusy(true);
    setError(null);
    void commands.exportDiagnostics(includeContent).then((r) => {
      setBusy(false);
      if (r.status === "error") setError(r.error);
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
