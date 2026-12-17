import { useCallback, useEffect, useRef, useState } from "react";
import {
  type CommandError,
  commands,
  events,
  type PreviewOp,
  type PreviewTarget,
  type PreviewView,
} from "../bindings";
import { commandErrorText } from "../format";
import { useT } from "../i18n/react";
import { Icon } from "../Icon";
import {
  allKeys,
  type AskChoice,
  askChoiceAfter,
  askTargetText,
  busyText,
  CompositionTracker,
  changeMark,
  chipRow,
  commandColumns,
  commandNote,
  clampIndex,
  ESCAPE_SETTLE_MS,
  editTarget,
  type EditState,
  headLine,
  type KeyCap,
  keyCaps,
  keyTrace,
  noteText,
  opLabel,
  type PanelAction,
  type PanelMode,
  keepsDefault,
  panelKey,
  panelKeyUp,
  SpaceHold,
  segmentBusyText,
  segmentClick,
  selectedAfterChange,
  startEdit,
  summaryLines,
  waitingText,
  wordDiff,
} from "./view";

const MAC = navigator.platform.toLowerCase().includes("mac");

type Ask = { originalApp: string | null; currentApp: string | null; enter: boolean };

/**
 * 미리보기 패널(floating-ui.md 「미리보기 패널」). 열림·닫힘은 `preview-panel-state` 이벤트로 오고, 조각은 이벤트에
 * 싣지 않으므로 `preview_view` 명령으로 읽는다. 조작은 명령으로 보내고 돌아온 상태를 그린다 — 조각 나누기·되돌리기는
 * src-tauri(core)가 한다. 패널은 앱을 활성화하지 않는 키 패널이라 키 입력은 받지만 대상 앱은 앞에 그대로 있다.
 *
 * 키는 `window` 에서 듣는다. 루트 요소에 달면 포커스가 루트 안에 있을 때만 받는데, 패널을 다시 열면 루트가 새로
 * 그려지므로 그 전의 포커스는 남지 않고 키는 `body` 로 간다(실제 앱 확인 3회차).
 */
export function Preview() {
  const [view, setView] = useState<PreviewView | null>(null);
  const [selected, setSelected] = useState(0);
  const [mode, setMode] = useState<PanelMode>("browse");
  const [draft, setDraft] = useState("");
  // 편집 칸을 열 때 채운 글. 다른 조각을 누를 때 고쳤는지 가른다(`segmentClick`).
  const [editedFrom, setEditedFrom] = useState("");
  const [info, setInfo] = useState(false);
  // `?` 모든 키 겹침(D-68). 다른 조작을 하면 닫는다 — 그 조작으로 상태가 바뀌면 겹친 목록이 낡는다.
  const [help, setHelp] = useState(false);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [askChoice, setAskChoice] = useState<AskChoice>("original");
  // 문장이 아니라 오류 코드를 쥔다 — 화면 언어가 바뀌면 그 언어로 다시 그린다(D-70).
  const [error, setError] = useState<CommandError | null>(null);
  // 화면 언어가 바뀌면 다시 그린다(D-70).
  const messages = useT().preview;
  const text = messages.ui;
  const [names, setNames] = useState<ReadonlyMap<string, string>>(new Map());
  const root = useRef<HTMLDivElement>(null);
  const editor = useRef<HTMLTextAreaElement>(null);
  const askButtons = useRef<Partial<Record<AskChoice, HTMLButtonElement | null>>>({});
  const composition = useRef(new CompositionTracker());

  const reset = useCallback(() => {
    // 앞 패널에서 끝나지 않은 조합(예: 조합 중 전역 `cancel` 로 닫힘)이 이 패널의 키를 삼키지 않게.
    composition.current.reset();
    setSelected(0);
    setMode("browse");
    setInfo(false);
    setHelp(false);
    setAsk(null);
    setError(null);
  }, []);

  // 다시 정리·다시 말하기가 패널을 바꿨다(`preview-panel-changed`). 선택·모드는 둔 채 다시 읽고, 조각이 줄었으면
  // 선택을 마지막 조각으로 줄인다(D-61).
  const reload = useCallback(() => {
    void commands.previewView().then((r) => {
      if (r.status !== "ok") return;
      setView(r.data);
      setSelected((i) => selectedAfterChange(i, r.data.segments.length));
    });
  }, []);

  const load = useCallback(() => {
    void commands.previewView().then((r) => {
      if (r.status === "ok") {
        setView(r.data);
        reset();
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
    const offChanged = events.previewPanelChanged.listen(() => reload());
    void commands.previewPanelState().then((r) => {
      if (r.status === "ok" && r.data.state === "open") load();
    });
    void commands.installedApps().then((r) => {
      if (r.status === "ok") setNames(new Map(r.data.map((app) => [app.bundle_id, app.name])));
    });
    return () => {
      void off.then((unlisten) => unlisten());
      void offChanged.then((unlisten) => unlisten());
    };
  }, [load, reload]);

  // 패널 안의 작업이 시작되면(녹음 단축키의 다시 말하기는 편집 중에도 시작된다) 편집·묻기를 접는다 — 그 작업이 조각을
  // 바꾸므로 열린 편집 칸의 글은 낡는다.
  const busy = view?.busy ?? null;
  useEffect(() => {
    if (busy) {
      setMode("browse");
      setAsk(null);
    }
  }, [busy]);

  // 루트는 `view` 가 있을 때만 그려진다. 그래서 포커스는 연 뒤 그려진 다음(이 effect)에 준다 — `load` 안에서
  // `root.current` 는 아직 `null` 이다.
  const open = view !== null;
  // 열린 편집 칸. 아래 포커스와 조합 추적이 이것을 따른다.
  const editing = editTarget(mode, selected);
  useEffect(() => {
    if (!open) return;
    if (mode === "edit_segment" || mode === "edit_all") {
      editor.current?.focus();
      // 편집 칸에 포커스가 간 뒤 네이티브가 웹뷰의 입력 문맥을 활성화한다(입력기 조합, 실제 앱 확인 4회차).
      const timer = setTimeout(() => void commands.previewEditorFocused(), 0);
      return () => clearTimeout(timer);
    }
    window.focus();
    // 안내가 뜨면 고른 단추에 포커스를 준다. 루트에 주면 단추의 `autoFocus` 를 덮어 화면에 고른 단추가 안 보였다
    // (실제 앱 확인 2회차). 키 처리는 포커스에 기대지 않는다(`panelKey` 의 `ask_target`).
    if (mode === "ask_target") askButtons.current[askChoice]?.focus();
    else root.current?.focus();
    // `editing`: 고치는 중 다른 조각을 클릭하면 `mode` 는 그대로이고 편집 칸만 새 조각에 새로 그려진다. 이것이 없으면 새
    // 편집 칸이 포커스도 입력 문맥(`previewEditorFocused`)도 받지 못한다. `selected` 가 아닌 것은 보기 중 `↑↓` 로 고른
    // 조각이 바뀔 때마다 루트에 포커스를 다시 주지 않으려는 것이다(보기·묻기에서 `editing` 은 늘 `null`).
  }, [open, mode, askChoice, editing]);

  const fail = (e: CommandError) => setError(e);

  // 진단 한 줄을 보내는 최신 함수(아래 `trace`). 렌더 앞쪽에서 만든 콜백도 부를 수 있게 ref 로 둔다.
  const traceRef = useRef<(e: Event, decision?: string | null) => void>(() => {});

  // `Space` 길게(0.3초) → 다시 말하기 시작, 떼면 끝(D-61). 타이머가 돈 것(`hold_fired`)과 시작 명령의 결과
  // (`respeak_start`: `ok`·오류 종류·`ipc_error`)를 진단으로 남긴다(앱 확인 결함 3).
  const spaceHold = useRef<SpaceHold | null>(null);
  if (spaceHold.current === null) {
    spaceHold.current = new SpaceHold(
      () => {
        traceRef.current(new Event("hold_fired"));
        commands.previewRespeakStart().then(
          (r) => {
            traceRef.current(new Event("respeak_start"), r.status === "ok" ? "ok" : r.error.kind);
            if (r.status !== "ok") fail(r.error);
          },
          () => traceRef.current(new Event("respeak_start"), "ipc_error"),
        );
      },
      () => void commands.previewRespeakStop(),
    );
  }
  // 편집 칸이 바뀌면(접힘·다른 줄·전체 편집) 그 전 편집 칸의 조합을 버린다. 조합 중 편집 칸이 사라지면
  // `compositionend` 가 오지 않을 수 있다.
  useEffect(() => composition.current.editing(editing), [editing]);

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

  const setEdit = (next: EditState) => {
    setSelected(next.selected);
    setMode(next.mode);
    setDraft(next.draft);
    setEditedFrom(next.editedFrom);
  };

  // 조각 클릭. 다른 조각을 고치는 중이면 그 글을 먼저 확정하고, 확정이 실패하면 고치던 조각에 남는다.
  const clickSegment = (index: number) => {
    if (!view || view.busy) return;
    const { next, commit } = segmentClick({ mode, selected, draft, editedFrom }, index, view.segments, view.whole);
    const go = () => {
      setEdit(next);
      void commands.previewApply({ op: "select", index: next.selected });
    };
    if (commit) apply({ op: "edit", ...commit }, go);
    else go();
  };

  const submit = (enter: boolean, target: PreviewTarget | null) => {
    void commands.previewSubmit(enter, target).then((r) => {
      if (r.status !== "ok") return fail(r.error);
      if (r.data.kind === "ask_target") {
        setAsk({ originalApp: r.data.original_app, currentApp: r.data.current_app, enter });
        setAskChoice("original");
        setMode("ask_target");
      }
    });
  };

  const act = (action: PanelAction) => {
    if (!view) return;
    const segment = view.segments[selected];
    if (action.kind !== "help") setHelp(false);
    switch (action.kind) {
      case "help":
        setHelp((on) => !on);
        break;
      case "close_help":
        // 위에서 겹침을 닫았다. 그 밖에는 아무것도 하지 않는다(D-87).
        break;
      case "move": {
        const next = clampIndex(selected + action.by, view.segments.length);
        setSelected(next);
        // 녹음 단축키의 다시 말하기가 이 조각을 바꾸므로 고른 것을 알린다.
        void commands.previewApply({ op: "select", index: next });
        break;
      }
      case "reclean":
        void commands.previewReclean(action.number).then((r) => {
          if (r.status === "ok") setView(r.data);
          else fail(r.error);
        });
        break;
      case "hold_space":
        if (view.busy) break;
        try {
          spaceHold.current?.press();
        } catch {
          // 타이머를 걸지 못했다(결함 3 의 꼴). 조용히 넘어가지 않게 진단에 남긴다.
          traceRef.current(new Event("hold_failed"));
        }
        break;
      case "release_space":
        spaceHold.current?.release();
        break;
      case "edit":
        if (!segment) return;
        setEdit(startEdit(view.segments, selected, view.whole));
        break;
      case "edit_all":
        setEdit({ mode: "edit_all", selected, draft: view.text, editedFrom: view.text });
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
      case "ask_move":
        setAskChoice((choice) => askChoiceAfter(choice, action.by));
        break;
      case "ask_confirm":
        if (ask) submit(ask.enter, askChoice);
        break;
      case "cancel_edit":
      case "back":
        setMode("browse");
        setAsk(null);
        break;
    }
  };

  // 진단(판단 기록 「결함 1 다시 재현」): 키·조합 이벤트마다 종류·키 이름·조합 여부·시각을 debug 로그로 보낸다. 글자는 가린다.
  const modeRef = useRef(mode);
  modeRef.current = mode;
  const trace = (e: Event, decision: string | null = null) =>
    void commands.previewKeyTrace(keyTrace(e as Event & Partial<KeyboardEvent & InputEvent>, performance.now(), modeRef.current, decision));
  const actRef = useRef(act);
  actRef.current = act;

  const keyInput = (e: KeyboardEvent, claim: boolean) => ({
    key: e.key,
    code: e.code,
    meta: e.metaKey,
    ctrl: e.ctrlKey,
    shift: e.shiftKey,
    composing: composition.current.composing(e, performance.now(), claim),
  });
  const onKeyDown = (e: KeyboardEvent) => {
    const input = keyInput(e, true);
    const busyNow = view?.busy != null;
    const action = panelKey(input, mode, busyNow, view?.command != null, help);
    // 작업 중의 `Space` 도 `hold_space` 라 진단에서 갈라 둔다(작업 중이면 길게 누르기를 재지 않는다, 결함 3).
    const decision = action?.kind === "hold_space" && busyNow ? "hold_space_busy" : (action?.kind ?? null);
    trace(e, input.composing ? "composing" : decision);
    if (!action) return;
    if (action.kind === "cancel_edit" && e.key === "Escape") {
      // 편집 칸의 Esc 는 미룬다 — 조합을 끝낸 Esc 면 그 뒤에 조합 이벤트가 온다(결함 1). 기본 동작은 막지 않는다
      // (입력기가 조합을 끝내게 둔다).
      const pressedAt = performance.now();
      const target = editing;
      setTimeout(() => {
        const settled = composition.current.escapeSettled(pressedAt, target);
        trace(new Event("escape_settle"), settled ? "cancel_edit" : "kept");
        if (settled) actRef.current({ kind: "cancel_edit" });
      }, ESCAPE_SETTLE_MS);
      return;
    }
    if (keepsDefault(action, mode)) {
      // 편집 칸에서 겹침을 닫는 Esc 도 기본 동작은 막지 않는다(위 편집 취소와 같다, D-87).
      act(action);
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    act(action);
  };
  const onKeyUp = (e: KeyboardEvent) => {
    const action = panelKeyUp(keyInput(e, false), mode);
    trace(e, action?.kind ?? null);
    if (!action) return;
    e.preventDefault();
    act(action);
  };
  // `window` 리스너는 한 번만 달고, 그때그때의 상태를 보는 최신 처리기를 ref 로 부른다.
  const keyHandler = useRef(onKeyDown);
  keyHandler.current = onKeyDown;
  const keyUpHandler = useRef(onKeyUp);
  keyUpHandler.current = onKeyUp;
  traceRef.current = trace;
  useEffect(() => {
    if (!open) return;
    const down = (e: KeyboardEvent) => keyHandler.current(e);
    const up = (e: KeyboardEvent) => keyUpHandler.current(e);
    // 조합 끝은 keydown 보다 먼저 온다 — 캡처 단계에서 받아 편집 칸의 처리보다 앞서 적는다(결함 1).
    const start = (e: Event) => {
      composition.current.start(performance.now());
      traceRef.current(e);
    };
    const update = (e: Event) => {
      composition.current.activity(performance.now());
      traceRef.current(e);
    };
    const end = (e: Event) => {
      composition.current.end(performance.now());
      traceRef.current(e);
    };
    const beforeInput = (e: Event) => {
      composition.current.input((e as InputEvent).inputType, performance.now());
      traceRef.current(e);
    };
    const input = (e: Event) => traceRef.current(e);
    // 패널이 키를 잃으면 keyup 이 오지 않는다 — 누르고 있던 `Space` 를 뗀 것으로 본다.
    // 입력기가 쥔 글자도 그때 확정되거나 버려진다(결함 2).
    const blur = () => {
      spaceHold.current?.release();
      composition.current.blur();
    };
    window.addEventListener("keydown", down);
    window.addEventListener("keyup", up);
    window.addEventListener("compositionstart", start, true);
    window.addEventListener("compositionupdate", update, true);
    window.addEventListener("compositionend", end, true);
    window.addEventListener("beforeinput", beforeInput, true);
    window.addEventListener("input", input, true);
    window.addEventListener("blur", blur);
    return () => {
      window.removeEventListener("keydown", down);
      window.removeEventListener("keyup", up);
      window.removeEventListener("compositionstart", start, true);
      window.removeEventListener("compositionupdate", update, true);
      window.removeEventListener("compositionend", end, true);
      window.removeEventListener("beforeinput", beforeInput, true);
      window.removeEventListener("input", input, true);
      window.removeEventListener("blur", blur);
    };
  }, [open]);

  if (!view) return null;
  const segmentList = (
    <ol className="preview-segments">
      {mode === "edit_all" ? (
        <li className="preview-segment selected">
          <textarea
            ref={editor}
            className="preview-editor preview-editor-all"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            aria-label={text.editAll}
          />
        </li>
      ) : (
        view.segments.map((segment, i) => {
          const isSelected = i === selected;
          const mark = changeMark(segment);
          const op = opLabel(segment.op);
          const deleted = segment.op === "delete";
          // 차이 표시와 「말한 그대로:」는 고른 조각에만(D-68). 명령 방식은 조각의 원문이 조각 자신이라 없다.
          const showDiff =
            !view.command &&
            isSelected &&
            mode !== "edit_segment" &&
            !deleted &&
            segment.original !== "" &&
            segment.original !== segment.text;
          return (
            <li
              key={i}
              className={`preview-segment${isSelected ? " selected" : ""}${deleted ? " deleted" : ""}`}
              onClick={() => clickSegment(i)}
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
                    aria-label={text.editSegment(i + 1)}
                  />
                ) : showDiff ? (
                  <span className="preview-text">
                    {wordDiff(segment.original, segment.text).map((part, k) =>
                      part.kind === "same" ? (
                        part.text
                      ) : (
                        <span key={k} className={`preview-${part.kind}`}>
                          <span className="visually-hidden">{part.kind === "del" ? text.deleted : text.inserted}</span>
                          {part.text}
                        </span>
                      ),
                    )}
                  </span>
                ) : (
                  <span className="preview-text">{deleted ? segment.original : segment.text}</span>
                )}
                {showDiff && <span className="preview-original">
                    {text.spoken}
                    {segment.original}
                  </span>}
              </div>
              {segmentBusyText(view.busy, i) && (
                <span className="preview-busy">{segmentBusyText(view.busy, i)}</span>
              )}
              {(mark || op) && (
                <span className="preview-marks">
                  {op && <span className="preview-op">{op}</span>}
                  {mark && <span className="preview-mark">{mark}</span>}
                </span>
              )}
            </li>
          );
        })
      )}
    </ol>
  );
  const head = headLine(view.header, view.segments, names, view.command);
  const chips = chipRow(view.profiles);
  const columns = commandColumns();
  const capArgs = [mode, MAC, view.busy !== null, view.command !== null, view.command?.replaceable ?? true] as const;
  return (
    <div className="preview" ref={root} tabIndex={-1}>
      <header className="preview-head">
        <Icon name="chev" className="preview-head-mark" />
        <span className="preview-head-text">
          {head.target && head.before}
          {head.target && <b>{head.target}</b>}
          <span className="preview-head-rest">{head.target ? ` ${head.rest}` : head.rest}</span>
        </span>
        {head.warning && <span className="preview-head-warning">{head.warning}</span>}
        {chips.chips.length > 0 && (
          <span className="preview-profiles" aria-label={text.chips}>
            {chips.chips.map((chip) => (
              <button
                key={chip.number}
                type="button"
                tabIndex={-1}
                className={`preview-profile${chip.current ? " current" : ""}`}
                aria-pressed={chip.current}
                disabled={view.busy !== null}
                onClick={() => act({ kind: "reclean", number: chip.number })}
              >
                <b>{chip.number}</b> {chip.name}
              </button>
            ))}
            {chips.more > 0 && (
              <span className="preview-profile more" aria-label={text.moreChips(chips.more)}>
                +{chips.more}
              </span>
            )}
          </span>
        )}
        <button
          type="button"
          tabIndex={-1}
          className="preview-info"
          aria-pressed={info}
          aria-label={text.info}
          onClick={() => act({ kind: "info" })}
        >
          <Icon name="info" />
        </button>
      </header>
      {info && (
        <ul className="preview-summary">
          {summaryLines(view.summary, view.header).map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      )}
      {view.command ? (
        <div className="preview-compare">
          <section className="preview-compare-original" aria-label={columns.original}>
            <h2>{columns.original}</h2>
            <p>{view.command.selected_text}</p>
          </section>
          <section className="preview-compare-rewritten" aria-label={columns.rewritten}>
            <h2>{columns.rewritten}</h2>
            {segmentList}
          </section>
        </div>
      ) : (
        segmentList
      )}
      {mode === "ask_target" && ask && (
        <div className="preview-ask" role="alertdialog">
          <p>{askTargetText(ask.originalApp, ask.currentApp, names)}</p>
          <div className="preview-ask-buttons">
            {(["original", "current"] as const).map((choice) => (
              <button
                key={choice}
                type="button"
                ref={(el) => {
                  askButtons.current[choice] = el;
                }}
                tabIndex={-1}
                aria-pressed={askChoice === choice}
                // 포커스 고리가 안 보일 때도(WebKit 은 프로그램 포커스에 `:focus-visible` 을 안 줄 수 있다) 고른 단추를 보인다.
                style={askChoice === choice ? { outline: "2px solid var(--focus)", outlineOffset: 2 } : undefined}
                onClick={() => {
                  setAskChoice(choice);
                  submit(ask.enter, choice);
                }}
              >
                {messages.ask[choice]}
              </button>
            ))}
          </div>
        </div>
      )}
      {view.busy?.kind === "recleaning" && <p className="preview-busy">{busyText(view.busy)}</p>}
      {commandNote(view.command) && <p className="preview-note">{commandNote(view.command)}</p>}
      {noteText(view.note) && <p className="preview-note">{noteText(view.note)}</p>}
      {waitingText(view.waiting) && <p className="preview-waiting">{waitingText(view.waiting)}</p>}
      {error && (
        <p className="preview-error" role="alert">
          {commandErrorText(error)}
        </p>
      )}
      <footer className="preview-keys">
        {keyCaps(...capArgs).map((c) => (
          <Cap key={c.keys} cap={c} />
        ))}
        <button
          type="button"
          tabIndex={-1}
          className="preview-help-toggle"
          aria-expanded={help}
          // 편집 칸의 포커스를 뺏지 않는다(편집 중에는 `?` 가 글자라 이 단추로 연다).
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => setHelp((on) => !on)}
        >
          <kbd>?</kbd> {text.allKeys}
        </button>
      </footer>
      {/* 겹침이 열린 것을 화면 읽기 프로그램에 알린다(겹침은 포커스를 받지 않는다). */}
      <span className="visually-hidden" aria-live="polite">
        {help ? text.allKeysOpened : ""}
      </span>
      {help && (
        // 포커스를 옮기지 않는 겹침이라(키는 패널 루트·편집 칸이 받는다) dialog 가 아니라 region 이다. 클릭해도 편집 칸
        // 포커스를 뺏지 않는다.
        <div className="preview-help" role="region" aria-label={text.allKeys} onMouseDown={(e) => e.preventDefault()}>
          <div className="preview-help-head">
            <b>{text.allKeys}</b>
            <span>
              <kbd>?</kbd> · <kbd>Esc</kbd> {text.closeHelp}
            </span>
          </div>
          <ul>
            {allKeys(...capArgs).map((c) => (
              <li key={c.keys}>
                <kbd>{c.keys}</kbd>
                <span>{c.label}</span>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}

function Cap({ cap }: { cap: KeyCap }) {
  return (
    <span className="preview-cap">
      <kbd>{cap.keys}</kbd> {cap.label}
    </span>
  );
}
