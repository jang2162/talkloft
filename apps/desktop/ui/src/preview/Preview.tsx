import { type KeyboardEvent as ReactKeyboardEvent, useCallback, useEffect, useRef, useState } from "react";
import {
  type CommandError,
  commands,
  events,
  type PreviewOp,
  type PreviewTarget,
  type PreviewView,
} from "../bindings";
import { commandErrorText } from "../format";
import {
  askTargetText,
  changeMark,
  clampIndex,
  headerParts,
  keyHints,
  opLabel,
  type PanelAction,
  type PanelMode,
  panelKey,
  summaryLines,
  waitingText,
} from "./view";

const MAC = navigator.platform.toLowerCase().includes("mac");

type Ask = { originalApp: string | null; currentApp: string | null; enter: boolean };

/**
 * 미리보기 패널(floating-ui.md 「미리보기 패널」). 열림·닫힘은 `preview-panel-state` 이벤트로 오고, 조각은 이벤트에
 * 싣지 않으므로 `preview_view` 명령으로 읽는다. 조작은 명령으로 보내고 돌아온 상태를 그린다 — 조각 나누기·되돌리기는
 * src-tauri(core)가 한다. 패널은 앱을 활성화하지 않는 키 패널이라 키 입력은 받지만 대상 앱은 앞에 그대로 있다.
 */
export function Preview() {
  const [view, setView] = useState<PreviewView | null>(null);
  const [selected, setSelected] = useState(0);
  const [mode, setMode] = useState<PanelMode>("browse");
  const [draft, setDraft] = useState("");
  const [info, setInfo] = useState(false);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [names, setNames] = useState<ReadonlyMap<string, string>>(new Map());
  const root = useRef<HTMLDivElement>(null);
  const editor = useRef<HTMLTextAreaElement>(null);

  const reset = useCallback(() => {
    setSelected(0);
    setMode("browse");
    setInfo(false);
    setAsk(null);
    setError(null);
  }, []);

  const load = useCallback(() => {
    void commands.previewView().then((r) => {
      if (r.status === "ok") {
        setView(r.data);
        reset();
        root.current?.focus();
      } else {
        setView(null);
      }
    });
  }, [reset]);

  useEffect(() => {
    const off = events.previewPanelState.listen((e) => {
      if (e.payload.state === "open") load();
      else setView(null);
    });
    void commands.previewPanelState().then((r) => {
      if (r.status === "ok" && r.data.state === "open") load();
    });
    void commands.installedApps().then((r) => {
      if (r.status === "ok") setNames(new Map(r.data.map((app) => [app.bundle_id, app.name])));
    });
    return () => void off.then((unlisten) => unlisten());
  }, [load]);

  useEffect(() => {
    if (mode === "edit_segment" || mode === "edit_all") editor.current?.focus();
    else root.current?.focus();
  }, [mode]);

  const fail = (e: CommandError) => setError(commandErrorText(e));

  const apply = (op: PreviewOp, after?: () => void) => {
    void commands.previewApply(op).then((r) => {
      if (r.status === "ok") {
        setView(r.data);
        setSelected((i) => clampIndex(i, r.data.segments.length));
        setError(null);
        after?.();
      } else fail(r.error);
    });
  };

  const submit = (enter: boolean, target: PreviewTarget | null) => {
    void commands.previewSubmit(enter, target).then((r) => {
      if (r.status !== "ok") return fail(r.error);
      if (r.data.kind === "ask_target") {
        setAsk({ originalApp: r.data.original_app, currentApp: r.data.current_app, enter });
        setMode("ask_target");
      }
    });
  };

  const act = (action: PanelAction) => {
    if (!view) return;
    const segment = view.segments[selected];
    switch (action.kind) {
      case "move":
        setSelected((i) => clampIndex(i + action.by, view.segments.length));
        break;
      case "edit":
        if (!segment) return;
        setDraft(segment.text || segment.original);
        setMode(view.whole ? "edit_all" : "edit_segment");
        break;
      case "edit_all":
        setDraft(view.text);
        setMode("edit_all");
        break;
      case "revert":
        apply({ op: "revert", index: selected });
        break;
      case "delete":
        apply({ op: "delete", index: selected });
        break;
      case "insert":
        submit(action.enter, null);
        break;
      case "cancel":
        void commands.previewCancel().then((r) => r.status !== "ok" && fail(r.error));
        break;
      case "info":
        setInfo((on) => !on);
        break;
      case "commit_edit":
        if (mode === "edit_all") apply({ op: "edit_all", text: draft }, () => setMode("browse"));
        else apply({ op: "edit", index: selected, text: draft }, () => setMode("browse"));
        break;
      case "cancel_edit":
      case "back":
        setMode("browse");
        setAsk(null);
        break;
    }
  };

  const onKeyDown = (e: ReactKeyboardEvent) => {
    const action = panelKey(
      {
        key: e.key,
        code: e.code,
        meta: e.metaKey,
        ctrl: e.ctrlKey,
        shift: e.shiftKey,
        composing: e.nativeEvent.isComposing || e.keyCode === 229,
      },
      mode,
    );
    if (!action) return;
    e.preventDefault();
    e.stopPropagation();
    act(action);
  };

  if (!view) return null;
  return (
    <div className="preview" ref={root} tabIndex={-1} onKeyDown={onKeyDown}>
      <header className="preview-head">
        <span
          className="preview-dot"
          style={{ background: view.header.profile?.color ?? undefined }}
          aria-hidden
        />
        <span className="preview-head-text">{headerParts(view.header, names).join("  ·  ")}</span>
        <button
          type="button"
          className="preview-info"
          aria-pressed={info}
          aria-label="이 발화의 트레이스 요약"
          onClick={() => setInfo((on) => !on)}
        >
          ⓘ
        </button>
      </header>
      {info && (
        <ul className="preview-summary">
          {summaryLines(view.summary).map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      )}
      <ol className="preview-segments">
        {mode === "edit_all" ? (
          <li className="preview-segment selected">
            <textarea
              ref={editor}
              className="preview-editor preview-editor-all"
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              aria-label="전체 편집"
            />
          </li>
        ) : (
          view.segments.map((segment, i) => {
            const isSelected = i === selected;
            const mark = changeMark(segment);
            const op = opLabel(segment.op);
            const deleted = segment.op === "delete";
            return (
              <li
                key={i}
                className={`preview-segment${isSelected ? " selected" : ""}${deleted ? " deleted" : ""}`}
                onClick={() => {
                  setSelected(i);
                  if (mode === "browse") {
                    setDraft(segment.text || segment.original);
                    setMode(view.whole ? "edit_all" : "edit_segment");
                  }
                }}
              >
                <span className="preview-index">{i + 1}</span>
                <div className="preview-body">
                  {isSelected && mode === "edit_segment" ? (
                    <textarea
                      ref={editor}
                      className="preview-editor"
                      rows={1}
                      value={draft}
                      onChange={(e) => setDraft(e.target.value)}
                      aria-label={`${i + 1}번 문장 고치기`}
                    />
                  ) : (
                    <span className="preview-text">{deleted ? segment.original : segment.text}</span>
                  )}
                  {isSelected && segment.original && segment.original !== segment.text && (
                    <span className="preview-original">원문: {segment.original}</span>
                  )}
                </div>
                {(mark || op) && (
                  <span className="preview-marks">
                    {op && <span className="preview-op">{op}</span>}
                    {mark && <span className="preview-mark">⚠ {mark}</span>}
                  </span>
                )}
              </li>
            );
          })
        )}
      </ol>
      {mode === "ask_target" && ask && (
        <div className="preview-ask" role="alertdialog">
          <p>{askTargetText(ask.originalApp, ask.currentApp)}</p>
          <div className="preview-ask-buttons">
            <button type="button" autoFocus onClick={() => submit(ask.enter, "original")}>
              원래 앱에 넣기
            </button>
            <button type="button" onClick={() => submit(ask.enter, "current")}>
              지금 앱에 넣기
            </button>
          </div>
        </div>
      )}
      {waitingText(view.waiting) && <p className="preview-waiting">{waitingText(view.waiting)}</p>}
      {error && (
        <p className="preview-error" role="alert">
          {error}
        </p>
      )}
      <footer className="preview-keys">
        {keyHints(mode, MAC).map((line) => (
          <span key={line}>{line}</span>
        ))}
      </footer>
    </div>
  );
}
