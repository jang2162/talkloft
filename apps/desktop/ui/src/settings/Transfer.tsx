import { useCallback, useEffect, useState } from "react";
import {
  type ChangeView,
  commands,
  events,
  type ExportPlan,
  type ImportPreview,
  type PartView,
  type UndoPreview,
} from "../bindings";
import { commandErrorText } from "../format";
import { fromResult, type Load } from "./logic";
import { changeSourceLabel, exportConflicts, partLabel, previewSummary } from "./screen";
import { Empty, ErrorState, Header, Loading } from "./shared";
import { SaveNote, type SaveResult } from "./useScreen";

const PART_NAMES = ["config", "profiles", "dictionary", "prompt_rules", "prompt_styles", "prompt_examples"];

/**
 * 「가져오기·내보내기」(config.md 「YAML 가져오기·내보내기」): 가져오기(미리보기 → 확인), 내보내기, 변경 기록과
 * 되돌리기(미리보기 → 확인). 화면이 없는 설정은 여기서 내보내 고친 뒤 가져온다.
 */
export function Transfer() {
  const [history, setHistory] = useState<Load<ChangeView[]>>({ state: "loading" });
  const readHistory = useCallback(() => void commands.settingsHistory().then((r) => setHistory(fromResult(r))), []);
  useEffect(() => {
    readHistory();
    const off = events.configReloaded.listen(() => readHistory());
    return () => void off.then((f) => f());
  }, [readHistory]);

  return (
    <section>
      <Header title="가져오기·내보내기">
        설정을 YAML 파일로 꺼내 고치고 다시 넣어요. 화면이 없는 설정(LLM 제공자, 프롬프트, 프로필 등)도 이렇게 바꿔요.
      </Header>
      <ImportPanel onWritten={readHistory} />
      <ExportPanel />
      <HistoryPanel history={history} onRetry={readHistory} onWritten={readHistory} />
    </section>
  );
}

function PreviewList({ parts }: { parts: PartView[] }) {
  return (
    <ul className="preview">
      {parts.map((part) => {
        const summary = previewSummary(part);
        return (
          <li key={part.part}>
            <p className="preview-title">
              {summary.title} <span className="hint">{summary.counts}</span>
            </p>
            {summary.lines.map((line) => (
              <p key={line.label} className="preview-line">
                <span className="preview-label">{line.label}</span>
                {line.items.length > 0 && <code>{line.items.join(", ")}</code>}
              </p>
            ))}
          </li>
        );
      })}
    </ul>
  );
}

function ImportPanel({ onWritten }: { onWritten: () => void }) {
  const [merge, setMerge] = useState(false);
  const [preview, setPreview] = useState<ImportPreview | null>(null);
  const [problem, setProblem] = useState<string[] | null>(null);
  const [result, setResult] = useState<SaveResult | null>(null);
  const [busy, setBusy] = useState(false);

  const pick = (folder: boolean) => {
    setBusy(true);
    setProblem(null);
    setResult(null);
    setPreview(null);
    void commands.prepareSettingsImport(folder, merge).then((r) => {
      setBusy(false);
      if (r.status === "error") setProblem([commandErrorText(r.error)]);
      else if (r.data?.status === "ready") setPreview(r.data);
      else if (r.data?.status === "rejected") setProblem(r.data.messages);
    });
  };
  const confirm = (token: number) => {
    setBusy(true);
    void commands.applySettingsImport(token).then((r) => {
      setBusy(false);
      setPreview(null);
      setResult(r.status === "ok" ? r.data : r);
      onWritten();
    });
  };

  return (
    <>
      <h2>가져오기</h2>
      <div className="segmented" role="radiogroup" aria-label="가져오는 방식">
        <label className="check">
          <input type="radio" name="import-mode" checked={!merge} onChange={() => setMerge(false)} />
          바꾸기: 고른 몫 전체를 파일 내용으로
        </label>
        <label className="check">
          <input type="radio" name="import-mode" checked={merge} onChange={() => setMerge(true)} />
          합치기: 프로필·사전만. 같은 항목은 바꾸고 새 항목은 끝에 더해요
        </label>
      </div>
      <div className="actions">
        <button type="button" disabled={busy} onClick={() => pick(false)}>
          파일 고르기
        </button>
        <button type="button" className="secondary" disabled={busy} onClick={() => pick(true)}>
          폴더 고르기
        </button>
      </div>
      {problem && (
        <div className="callout tone-error" role="alert">
          <p>가져오지 않았어요. 아무것도 바꾸지 않았어요.</p>
          <pre>{problem.join("\n")}</pre>
        </div>
      )}
      {preview && (
        <div className="callout tone-info">
          <p>이렇게 바뀌어요. 확인하면 한 번에 저장하고 변경 기록에 남겨요.</p>
          <PreviewList parts={preview.parts} />
          {preview.warnings.length > 0 && <pre className="tone-text tone-warn">{preview.warnings.join("\n")}</pre>}
          <div className="actions">
            <button type="button" disabled={busy} onClick={() => confirm(preview.token)}>
              가져오기
            </button>
            <button type="button" className="secondary" disabled={busy} onClick={() => setPreview(null)}>
              취소
            </button>
          </div>
        </div>
      )}
      <SaveNote result={result} />
    </>
  );
}

function ExportPanel() {
  const [parts, setParts] = useState<string[]>(PART_NAMES);
  const [plan, setPlan] = useState<ExportPlan | null>(null);
  const [done, setDone] = useState<{ folder: string; files: string[] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const write = (target: ExportPlan, overwrite: string[]) => {
    setBusy(true);
    void commands.applySettingsExport(target.token, overwrite).then((r) => {
      setBusy(false);
      setPlan(null);
      if (r.status === "ok") setDone({ folder: target.folder, files: r.data });
      else setError(commandErrorText(r.error));
    });
  };
  const pick = () => {
    setBusy(true);
    setError(null);
    setDone(null);
    void commands.prepareSettingsExport(parts).then((r) => {
      setBusy(false);
      if (r.status === "error") return setError(commandErrorText(r.error));
      if (!r.data) return;
      // 같은 이름 파일이 없으면 바로 쓴다. 있으면 그 목록을 보이고 덮어쓸지 묻는다.
      if (exportConflicts(r.data).length === 0) write(r.data, []);
      else setPlan(r.data);
    });
  };
  const toggle = (name: string, on: boolean) =>
    setParts((list) => PART_NAMES.filter((p) => (p === name ? on : list.includes(p))));

  return (
    <>
      <h2>내보내기</h2>
      <p className="hint">저장된 값만 써요. 정하지 않은 기기 설정 키는 기본값을 주석으로 함께 적어요.</p>
      <div className="part-checks">
        {PART_NAMES.map((name) => (
          <label key={name} className="check">
            <input type="checkbox" checked={parts.includes(name)} onChange={(e) => toggle(name, e.target.checked)} />
            {partLabel(name)}
          </label>
        ))}
      </div>
      <div className="actions">
        <button type="button" disabled={busy || parts.length === 0} onClick={pick}>
          폴더 골라 내보내기
        </button>
      </div>
      {plan && (
        <div className="callout tone-warn" role="alert">
          <p>
            <code>{plan.folder}</code> 에 같은 이름 파일이 있어요. 덮어쓸까요?
          </p>
          <pre>{exportConflicts(plan).join("\n")}</pre>
          <div className="actions">
            <button type="button" disabled={busy} onClick={() => write(plan, exportConflicts(plan))}>
              덮어쓰기
            </button>
            <button type="button" className="secondary" disabled={busy} onClick={() => setPlan(null)}>
              취소
            </button>
          </div>
        </div>
      )}
      {done && (
        <p className="callout tone-ok" role="status">
          {done.files.length ? (
            <>
              <code>{done.folder}</code> 에 썼어요: {done.files.join(", ")}
            </>
          ) : (
            "고른 몫에 저장된 값이 없어 쓸 것이 없었어요."
          )}
        </p>
      )}
      {error && <ErrorState message={error} />}
    </>
  );
}

function HistoryPanel({
  history,
  onRetry,
  onWritten,
}: {
  history: Load<ChangeView[]>;
  onRetry: () => void;
  onWritten: () => void;
}) {
  const [undo, setUndo] = useState<UndoPreview | null>(null);
  const [result, setResult] = useState<SaveResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const show = (id: string) => {
    setError(null);
    setResult(null);
    void commands.prepareSettingsUndo(id).then((r) => {
      if (r.status === "ok") setUndo(r.data);
      else setError(commandErrorText(r.error));
    });
  };
  const confirm = (token: number) => {
    setBusy(true);
    void commands.applySettingsUndo(token).then((r) => {
      setBusy(false);
      setUndo(null);
      setResult(r.status === "ok" ? r.data : r);
      onWritten();
    });
  };

  return (
    <>
      <h2>변경 기록</h2>
      <p className="hint">가져오기·에이전트 제안 적용·플레이그라운드 저장·되돌리기를 최근 50개까지 남겨요. 화면에서 바꾼 값은 남기지 않아요.</p>
      {history.state === "loading" && <Loading label="기록을 읽는 중이에요" />}
      {history.state === "error" && <ErrorState message={history.message} onRetry={onRetry} />}
      {history.state === "ready" &&
        (history.data.length === 0 ? (
          <Empty title="아직 변경 기록이 없어요" />
        ) : (
          <ul className="changes">
            {history.data.map((change) => (
              <li key={change.id}>
                <span className="change-when">{change.at_local}</span>
                <span>{changeSourceLabel(change.source)}</span>
                <span className="hint">{change.kinds.map(partLabel).join(", ")}</span>
                <button type="button" className="secondary" onClick={() => show(change.id)}>
                  되돌리기
                </button>
              </li>
            ))}
          </ul>
        ))}
      {undo && (
        <div className={`callout ${undo.errors.length ? "tone-error" : "tone-info"}`} role="alert">
          <p>
            {undo.change.at_local} {changeSourceLabel(undo.change.source)} 전으로 되돌리면 이렇게 바뀌어요. 그 뒤 화면에서 바꾼 같은
            몫의 값도 함께 되돌아가요.
          </p>
          <PreviewList parts={undo.parts} />
          {undo.errors.length > 0 ? (
            <>
              <p>되돌리면 설정 검사에 실패해 되돌릴 수 없어요(그 뒤 다른 몫이 바뀌었어요).</p>
              <pre>{undo.errors.join("\n")}</pre>
            </>
          ) : (
            undo.warnings.length > 0 && <pre className="tone-text tone-warn">{undo.warnings.join("\n")}</pre>
          )}
          <div className="actions">
            {undo.errors.length === 0 && (
              <button type="button" disabled={busy} onClick={() => confirm(undo.token)}>
                되돌리기
              </button>
            )}
            <button type="button" className="secondary" disabled={busy} onClick={() => setUndo(null)}>
              닫기
            </button>
          </div>
        </div>
      )}
      <SaveNote result={result} />
      {error && <ErrorState message={error} />}
    </>
  );
}
