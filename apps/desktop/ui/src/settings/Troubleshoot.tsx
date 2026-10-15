import { useEffect, useState } from "react";
import {
  commands,
  events,
  type ContentDebugStatus,
  type DiagnosticsExported,
  type DiagnosticsPreview,
} from "../bindings";

/** 「일반 → 문제 해결」(logging.md): 내용 디버그 모드 상태와 진단 정보 내보내기. */
export function Troubleshoot() {
  return (
    <>
      <h2>문제 해결</h2>
      <ContentDebug />
      <Diagnostics />
    </>
  );
}

function ContentDebug() {
  const [status, setStatus] = useState<ContentDebugStatus | null>(null);
  useEffect(() => {
    void commands.contentDebugStatus().then((r) => {
      if (r.status === "ok") setStatus(r.data);
    });
    const off = events.contentDebugStatus.listen((e) => setStatus(e.payload));
    return () => void off.then((f) => f());
  }, []);

  if (!status) return null;
  return (
    <>
      <h3>내용 디버그 모드</h3>
      {status.unavailable ? (
        <p className="warn">로그를 걸지 못해 쓸 수 없어요.</p>
      ) : status.active ? (
        <p className="warn">
          켜져 있어요. {status.until_local}까지 받아쓴 내용을 별도 로그 파일에 남겨요.
        </p>
      ) : (
        <p>꺼져 있어요.</p>
      )}
      {/* 켜고 끄는 버튼은 아직 없다: 앱이 설정 파일에 시각을 써 넣는 것은 규칙 6 의 예외로 정해지지 않았다. */}
      <p className="meta">
        켜려면 <code>config.yaml</code> 의 <code>{status.key}</code> 에 끝나는 시각을 적고 저장하세요
        (예: <code>"2026-10-14T15:00:00+09:00"</code>, 1시간이나 24시간 뒤). 끄려면 <code>null</code> 로
        되돌려요. 시각이 지나면 저절로 꺼지고, 내용 로그는 꺼진 뒤 24시간이 지나면 지워져요.
      </p>
    </>
  );
}

function Diagnostics() {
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
      <h3>진단 정보 내보내기</h3>
      <p>로그·설정 파일·시스템 정보를 zip 파일 하나로 만들어요. 어디에도 보내지 않아요.</p>
      {!preview ? (
        <button onClick={() => showPreview(includeContent)}>포함할 파일 보기</button>
      ) : (
        <>
          <ul>
            {preview.entries.map((e) => (
              <li key={e.path}>
                <code>{e.path}</code>
                {e.withheld ? " (평문 키가 있을 수 있어 이유만 넣어요)" : ""}
              </li>
            ))}
          </ul>
          <p className="meta">넣지 않는 것: {preview.excluded.join(", ")}</p>
          {preview.content_logs > 0 && (
            <label>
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
          <div className="row">
            <button disabled={busy} onClick={exportZip}>
              저장할 곳 골라 만들기
            </button>
          </div>
        </>
      )}
      {result && (
        <p className="ok">
          만들었어요: <code>{result.path}</code>
          {result.skipped.length > 0 && ` (그사이 지워진 파일 ${result.skipped.length}개는 빠졌어요)`}
        </p>
      )}
      {error && <pre className="error">{error}</pre>}
    </>
  );
}
