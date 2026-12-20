import { useCallback, useEffect, useState } from "react";
import {
  type ChangeView,
  commands,
  events,
  type ExportPlan,
  type PartView,
  type UndoPreview,
} from "../bindings";
import { commandErrorText } from "../format";
import { t } from "../i18n/index.ts";
import { fromResult, type Load } from "./logic";
import { changeSourceLabel, exportConflicts, fieldErrorMessage, partLabel, previewSummary } from "./screen";
import { Empty, ErrorState, Header, Loading } from "./shared";
import { importCleared, importModeChanged, importPrepared, importStart, type ImportState, importToken } from "./transferLogic";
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

  const text = t().transfer;
  return (
    <section>
      <Header title={text.title}>{text.intro}</Header>
      <ImportPanel onWritten={readHistory} />
      <ExportPanel />
      <HistoryPanel history={history} onRetry={readHistory} onWritten={readHistory} />
    </section>
  );
}

function PreviewList({ parts }: { parts: PartView[] }) {
  return (
    <ul className="transfer-preview">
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
  const [state, setState] = useState<ImportState>(importStart);
  const [problem, setProblem] = useState<string[] | null>(null);
  const [result, setResult] = useState<SaveResult | null>(null);
  const [busy, setBusy] = useState(false);

  const pick = (folder: boolean) => {
    // 고를 때의 방식으로 미리보기를 만든다. 돌아왔을 때 방식이 달라졌으면 `importPrepared` 가 버린다.
    const merge = state.merge;
    setBusy(true);
    setProblem(null);
    setResult(null);
    setState(importCleared);
    void commands.prepareSettingsImport(folder, merge).then((r) => {
      setBusy(false);
      if (r.status === "error") setProblem([commandErrorText(r.error)]);
      else if (r.data?.status === "ready") {
        const data = r.data;
        setState((s) => importPrepared(s, data, merge, folder));
      }
      // 코드가 있는 거절(새 꼴 밖 릴레이 ID 등)은 지금 화면 언어로, 나머지는 진단 줄 그대로.
      else if (r.data?.status === "rejected") setProblem([...r.data.errors.map((e) => fieldErrorMessage(e)), ...r.data.messages]);
    });
  };
  const confirm = (token: number) => {
    setBusy(true);
    void commands.applySettingsImport(token).then((r) => {
      setBusy(false);
      setState(importCleared);
      setResult(r.status === "ok" ? r.data : r);
      onWritten();
    });
  };
  const setMode = (merge: boolean) => {
    setState((s) => importModeChanged(s, merge));
    setResult(null);
  };

  const text = t().transfer.import;
  const preview = state.preview;
  const token = importToken(state);
  return (
    <>
      <h2>{text.title}</h2>
      <div className="segmented" role="radiogroup" aria-label={text.mode}>
        <label className="check">
          <input type="radio" name="import-mode" checked={!state.merge} onChange={() => setMode(false)} />
          {text.replace}
        </label>
        <label className="check">
          <input type="radio" name="import-mode" checked={state.merge} onChange={() => setMode(true)} />
          {text.merge}
        </label>
      </div>
      <div className="actions">
        <button type="button" disabled={busy} onClick={() => pick(false)}>
          {text.pickFile}
        </button>
        <button type="button" className="secondary" disabled={busy} onClick={() => pick(true)}>
          {text.pickFolder}
        </button>
      </div>
      {problem && (
        <div className="callout tone-error" role="alert">
          <p>{text.rejected}</p>
          <pre>{problem.join("\n")}</pre>
        </div>
      )}
      {state.repick && (
        <div className="callout tone-warn" role="status">
          <p>{text.modeChanged}</p>
          <div className="actions">
            <button type="button" disabled={busy} onClick={() => pick(state.repick?.folder ?? false)}>
              {state.repick.folder ? text.repickFolder : text.repickFile}
            </button>
          </div>
        </div>
      )}
      {preview && token != null && (
        <div className="callout tone-info">
          <p>{text.preview}</p>
          <PreviewList parts={preview.data.parts} />
          {preview.data.warnings.length > 0 && <pre className="tone-text tone-warn">{preview.data.warnings.join("\n")}</pre>}
          <div className="actions">
            <button type="button" disabled={busy} onClick={() => confirm(token)}>
              {text.confirm}
            </button>
            <button type="button" className="secondary" disabled={busy} onClick={() => setState(importCleared)}>
              {text.cancel}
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

  const text = t().transfer.export;
  return (
    <>
      <h2>{text.title}</h2>
      <p className="hint">{text.hint}</p>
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
          {text.pick}
        </button>
      </div>
      {plan && (
        <div className="callout tone-warn" role="alert">
          <p>
            <code>{plan.folder}</code>
            {text.conflict}
          </p>
          <pre>{exportConflicts(plan).join("\n")}</pre>
          <div className="actions">
            <button type="button" disabled={busy} onClick={() => write(plan, exportConflicts(plan))}>
              {text.overwrite}
            </button>
            <button type="button" className="secondary" disabled={busy} onClick={() => setPlan(null)}>
              {text.cancel}
            </button>
          </div>
        </div>
      )}
      {done && (
        <p className="callout tone-ok" role="status">
          {done.files.length ? (
            <>
              <code>{done.folder}</code>
              {text.wrote(done.files.join(", "))}
            </>
          ) : (
            text.nothing
          )}
        </p>
      )}
      {error && <ErrorState message={error} />}
    </>
  );
}

export function HistoryPanel({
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

  const text = t().transfer.changes;
  return (
    <>
      <h2>{text.title}</h2>
      <p className="hint">{text.hint}</p>
      {history.state === "loading" && <Loading label={text.loading} />}
      {history.state === "error" && <ErrorState message={history.message} onRetry={onRetry} />}
      {history.state === "ready" &&
        (history.data.length === 0 ? (
          <Empty title={text.empty} />
        ) : (
          <ul className="changes">
            {history.data.map((change) => (
              <li key={change.id}>
                <span className="change-when">{change.at_local}</span>
                <span>{changeSourceLabel(change.source)}</span>
                <span className="hint">{change.kinds.map(partLabel).join(", ")}</span>
                <button type="button" className="secondary" onClick={() => show(change.id)}>
                  {text.undo}
                </button>
              </li>
            ))}
          </ul>
        ))}
      {undo && (
        <div className={`callout ${undo.errors.length ? "tone-error" : "tone-info"}`} role="alert">
          <p>{text.undoPreview(undo.change.at_local, changeSourceLabel(undo.change.source))}</p>
          <PreviewList parts={undo.parts} />
          {undo.errors.length > 0 ? (
            <>
              <p>{text.undoBlocked}</p>
              <pre>{undo.errors.join("\n")}</pre>
            </>
          ) : (
            undo.warnings.length > 0 && <pre className="tone-text tone-warn">{undo.warnings.join("\n")}</pre>
          )}
          <div className="actions">
            {undo.errors.length === 0 && (
              <button type="button" disabled={busy} onClick={() => confirm(undo.token)}>
                {text.undo}
              </button>
            )}
            <button type="button" className="secondary" disabled={busy} onClick={() => setUndo(null)}>
              {text.close}

            </button>
          </div>
        </div>
      )}
      <SaveNote result={result} />
      {error && <ErrorState message={error} />}
    </>
  );
}
