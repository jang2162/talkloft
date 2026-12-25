import { Button, Checkbox, Code, CodeBlock, List, ListItem, Radio, RadioGroup } from "@develma/ui";
import { useCallback, useEffect, useState } from "react";
import { type ChangeView, commands, events, type ExportPlan, type PartView, type UndoPreview } from "../bindings";
import { commandErrorText } from "../format";
import { t } from "../i18n/index.ts";
import { fromResult, type Load } from "./logic";
import { changeSourceLabel, exportConflicts, fieldErrorMessage, partLabel, previewSummary } from "./screen";
import { Actions, Ask, Callout, Empty, ErrorState, Group, Header, Loading } from "./uikit";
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
              {summary.title} <span className="kit-hint">{summary.counts}</span>
            </p>
            {summary.lines.map((line) => (
              <p key={line.label} className="preview-line">
                <span className="preview-label">{line.label}</span>
                {line.items.length > 0 && <Code>{line.items.join(", ")}</Code>}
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
    <Group bare title={text.title}>
      <RadioGroup aria-label={text.mode} value={state.merge ? "merge" : "replace"} onChange={(mode) => setMode(mode === "merge")}>
        <Radio value="replace">{text.replace}</Radio>
        <Radio value="merge">{text.merge}</Radio>
      </RadioGroup>
      <Actions>
        <Button disabled={busy} onClick={() => pick(false)}>
          {text.pickFile}
        </Button>
        <Button color="neutral" disabled={busy} onClick={() => pick(true)}>
          {text.pickFolder}
        </Button>
      </Actions>
      {problem && (
        <Callout tone="error" live details={problem}>
          {text.rejected}
        </Callout>
      )}
      {state.repick && (
        <Callout
          tone="warn"
          live
          action={
            <Button disabled={busy} onClick={() => pick(state.repick?.folder ?? false)}>
              {state.repick.folder ? text.repickFolder : text.repickFile}
            </Button>
          }
        >
          {text.modeChanged}
        </Callout>
      )}
      {preview && token != null && (
        <div className="kit-panel">
          <p className="kit-line">{text.preview}</p>
          <PreviewList parts={preview.data.parts} />
          {preview.data.warnings.length > 0 && <Callout tone="warn" details={preview.data.warnings} />}
          <Actions>
            <Button disabled={busy} onClick={() => confirm(token)}>
              {text.confirm}
            </Button>
            <Button color="neutral" disabled={busy} onClick={() => setState(importCleared)}>
              {text.cancel}
            </Button>
          </Actions>
        </div>
      )}
      <SaveNote result={result} />
    </Group>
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
    <Group bare title={text.title} hint={text.hint}>
      <div className="part-checks">
        {PART_NAMES.map((name) => (
          <Checkbox key={name} isSelected={parts.includes(name)} onChange={(on) => toggle(name, on)}>
            {partLabel(name)}
          </Checkbox>
        ))}
      </div>
      <Actions>
        <Button disabled={busy || parts.length === 0} onClick={pick}>
          {text.pick}
        </Button>
      </Actions>
      <Ask
        isOpen={plan != null}
        message={text.overwriteConfirm}
        confirm={text.overwrite}
        busy={busy}
        onConfirm={() => plan && write(plan, exportConflicts(plan))}
        onClose={() => setPlan(null)}
      >
        {plan && (
          <>
            <Code>{plan.folder}</Code>
            <CodeBlock>{exportConflicts(plan).join("\n")}</CodeBlock>
          </>
        )}
      </Ask>
      {done && (
        <Callout tone="ok" live>
          {done.files.length ? (
            <>
              <Code>{done.folder}</Code>
              {text.wrote(done.files.join(", "))}
            </>
          ) : (
            text.nothing
          )}
        </Callout>
      )}
      {error && <ErrorState message={error} />}
    </Group>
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
    <Group bare title={text.title} hint={text.hint}>
      {history.state === "loading" && <Loading label={text.loading} />}
      {history.state === "error" && <ErrorState message={history.message} onRetry={onRetry} />}
      {history.state === "ready" &&
        (history.data.length === 0 ? (
          <Empty title={text.empty} />
        ) : (
          <List divider className="kit-box">
            {history.data.map((change) => (
              <ListItem
                key={change.id}
                title={changeSourceLabel(change.source)}
                action={
                  <Button
                    size="sm"
                    color="neutral"
                    aria-label={`${text.undo}: ${change.at_local}`}
                    onClick={() => show(change.id)}
                  >
                    {text.undo}
                  </Button>
                }
              >
                {change.at_local} · {change.kinds.map(partLabel).join(", ")}
              </ListItem>
            ))}
          </List>
        ))}
      {undo && (
        <div className="kit-panel" role="alert">
          <p className="kit-line">{text.undoPreview(undo.change.at_local, changeSourceLabel(undo.change.source))}</p>
          <PreviewList parts={undo.parts} />
          {undo.errors.length > 0 ? (
            <Callout tone="error" details={undo.errors}>
              {text.undoBlocked}
            </Callout>
          ) : (
            undo.warnings.length > 0 && <Callout tone="warn" details={undo.warnings} />
          )}
          <Actions>
            {undo.errors.length === 0 && (
              <Button disabled={busy} onClick={() => confirm(undo.token)}>
                {text.undo}
              </Button>
            )}
            <Button color="neutral" disabled={busy} onClick={() => setUndo(null)}>
              {text.close}
            </Button>
          </Actions>
        </div>
      )}
      <SaveNote result={result} />
      {error && <ErrorState message={error} />}
    </Group>
  );
}
