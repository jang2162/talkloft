import { undo } from "@codemirror/commands";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { type CommandError, commands, type EditPurpose, events, type HeldRecordKey, type PreviewTarget, type PreviewView } from "../bindings";
import { commandErrorText } from "../format";
import { useT } from "../i18n/react";
import { Icon } from "../Icon";
import { highlighted, type Range } from "./editor/state";
import { TextEditor, type TextEditorHandle } from "./editor/TextEditor";
import { chordOf, ModifierSides } from "./panelKeys";
import { placeBar } from "./place";
import { type Place, SelectionBar, VoiceButton } from "./SelectionBar";
import { EditorSession } from "./session";
import {
  afterChord,
  allKeys,
  type AskChoice,
  askChoiceAfter,
  askTargetText,
  behindView,
  CompositionTracker,
  chipRow,
  commandColumns,
  commandNote,
  ESCAPE_SETTLE_MS,
  editTarget,
  escapeAction,
  floats,
  headLine,
  type KeyCap,
  keyCaps,
  keyHeld,
  keyTrace,
  type LocalNote,
  localNoteView,
  locksText,
  modKey,
  type NoteView,
  noteView,
  type PanelAction,
  type PanelMode,
  type PanelState,
  panelKey,
  recleanText,
  retryable,
  summaryLines,
  waitingText,
} from "./view";
import { VoiceApplied, VoiceFailure } from "./VoiceResult";
import { VoiceStatus } from "./VoiceStatus";

const MAC = navigator.platform.toLowerCase().includes("mac");

/** 조합의 답을 기다리는 상한. Rust 가 스스로 답하는 상한(3초, `CHORD_LIMIT`)보다 길다. */
const CHORD_WAIT_MS = 4000;

type Ask = { originalApp: string | null; currentApp: string | null; enter: boolean };

/**
 * 미리보기 패널(floating-ui.md 「미리보기 패널」). 열림·닫힘은 `preview-panel-state` 이벤트로 오고, 글은 이벤트에 싣지
 * 않으므로 `preview_view` 명령으로 읽는다. 글은 에디터가 쥐고 [`EditorSession`] 이 Rust 와 맞춘다. 패널은 앱을 활성화하지
 * 않는 키 패널이라 키 입력은 받지만 대상 앱은 앞에 그대로 있다.
 *
 * 키는 `window` 에서 듣는다. 패널을 다시 열면 그 전의 포커스가 남지 않아 키가 `body` 로 갈 수 있다.
 */
export function Preview() {
  const [view, setView] = useState<PreviewView | null>(null);
  const [info, setInfo] = useState(false);
  const [help, setHelp] = useState(false);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [askChoice, setAskChoice] = useState<AskChoice>("original");
  const [localNote, setLocalNote] = useState<LocalNote | null>(null);
  /** 마지막으로 적용한 음성 수정. 글이 바뀌거나 다음 작업을 시작하면 지운다. */
  const [applied, setApplied] = useState<EditPurpose | null>(null);
  /** 에디터가 알린 고른 자리. 드래그하는 동안에는 없다. */
  const [selected, setSelected] = useState<Range | null>(null);
  const [barClosed, setBarClosed] = useState(false);
  /** `Esc` 로 닫은 실패 알림의 `turn`. */
  const [closedTurn, setClosedTurn] = useState<number | null>(null);
  // 문장이 아니라 오류 코드를 쥔다 — 화면 언어가 바뀌면 그 언어로 다시 그린다(D-70).
  const [error, setError] = useState<CommandError | null>(null);
  const messages = useT().preview;
  const text = messages.ui;
  const [names, setNames] = useState<ReadonlyMap<string, string>>(new Map());
  const root = useRef<HTMLDivElement>(null);
  const editor = useRef<TextEditorHandle>(null);
  const askButtons = useRef<Partial<Record<AskChoice, HTMLButtonElement | null>>>({});
  const composition = useRef(new CompositionTracker());
  const sides = useRef(new ModifierSides());
  const session = useRef<EditorSession | null>(null);
  // 입력이나 다시 정리를 보내는 중이다. 잠기기를 기다리는 사이 한 번 더 누른 키가 두 번 보내지 않게 한다.
  const commanding = useRef(false);
  const asked = useRef(0);
  const shown = useRef(0);
  /** 마지막으로 읽은 작업. 조합을 되돌린 바로 뒤에는 화면이 아직 다시 그려지지 않았다. */
  const busyNow = useRef<PreviewView["busy"]>(null);
  /** 조합으로 온 키들은 온 차례대로 하나씩 한다. */
  const chords = useRef<Promise<void>>(Promise.resolve());
  /** 끝나지 않은 조합의 수와, 그 가운데 글을 잠근 수. */
  const pending = useRef({ chords: 0, locks: 0 });
  /** 조합이 버린 녹음의 수. 누를 때 돌던 작업이 버려졌는지 본다. */
  const discarded = useRef(0);
  /** 조합의 답을 기다리느라 떠 있던 것을 지우기를 미뤘다. */
  const clearLater = useRef(false);

  const close = useCallback(() => {
    session.current = null;
    setView(null);
  }, []);

  // 새 발화면 세션을 새로 만들고, 같은 발화면 에디터를 둔 채 나머지만 다시 그린다.
  const load = useCallback(async () => {
    asked.current += 1;
    const turn = asked.current;
    const r = await commands.previewView();
    // 먼저 물은 것의 답이 늦게 오면 끝난 작업이 다시 도는 것으로 보인다.
    if (turn < shown.current) return;
    shown.current = turn;
    if (r.status !== "ok") return close();
    const next = r.data;
    if (session.current?.id !== next.utterance_id) {
      session.current = new EditorSession(next, (sync) => commands.previewSync(sync));
      session.current.receive(next);
      commanding.current = false;
      composition.current.reset();
      setApplied(null);
      setSelected(null);
      setBarClosed(false);
      setClosedTurn(null);
      setInfo(false);
      setHelp(false);
      setAsk(null);
      setError(null);
      setLocalNote(null);
    } else {
      const received = session.current.receive(next);
      if (received === "stale") setLocalNote("stale");
      else if (received === "applied") {
        const kind = next.outcome?.kind;
        setLocalNote(next.outcome?.raw ? "voice_raw" : null);
        setApplied(kind && kind !== "reclean" ? kind : null);
      }
      // 녹음 단축키를 누르고 있는 동안과 조합의 답을 기다리는 동안에는 없던 일이 될 수 있어 아무것도 지우지 않는다. 뗀 것이 조합의
      // 답보다 먼저 닿을 수 있다.
      const starting = next.busy !== null && !keyHeld(next.busy);
      clearLater.current = starting && pending.current.chords > 0;
      if (starting && !clearLater.current) {
        // 작업이 글을 바꾼다. 어디에 넣을지 묻던 것은 낡는다. 녹음 단축키의 작업은 묻는 중에도 시작된다.
        session.current.hold("command", false);
        setAsk(null);
        setHelp(false);
        setError(null);
        setLocalNote(null);
        setApplied(null);
      }
    }
    busyNow.current = next.busy;
    setView(next);
  }, [close]);

  useEffect(() => {
    const off = events.previewPanelState.listen((e) => {
      if (e.payload.state === "open") void load();
      else {
        // 닫히기 전에 물은 것의 답이 패널을 되살리지 않게 한다.
        asked.current += 1;
        shown.current = asked.current;
        close();
      }
    });
    const offChanged = events.previewPanelChanged.listen(() => void load());
    void commands.previewPanelState().then((r) => {
      if (r.status === "ok" && r.data.state === "open") void load();
    });
    void commands.installedApps().then((r) => {
      if (r.status === "ok") setNames(new Map(r.data.map((app) => [app.bundle_id, app.name])));
    });
    return () => {
      void off.then((unlisten) => unlisten());
      void offChanged.then((unlisten) => unlisten());
    };
  }, [load, close]);

  const id = view?.utterance_id ?? null;
  const mode: PanelMode = ask ? "ask_target" : "edit";
  const voice = view?.busy?.kind === "voice" ? view.busy : null;
  const failed = retryable(view?.note ?? null);
  const { status, bar } = floats({
    busy: view?.busy ?? null,
    asking: ask !== null,
    failed: failed?.turn === closedTurn ? null : failed,
    applied,
    selected: selected !== null,
    barClosed,
  });
  const [place, setPlace] = useState<Place | null>(null);
  const panel: PanelState = {
    mode,
    busy: view?.busy != null,
    command: view?.command != null,
    help,
    popup: status?.kind === "failed" || (bar && place !== null),
    recording: voice?.stage.kind === "recording" ? voice.purpose : null,
    keys: view?.keys ?? { edit_all: null, edit_selection: null, respeak: null, record: [] },
  };
  const panelRef = useRef(panel);
  panelRef.current = panel;

  useEffect(() => {
    if (id === null) return;
    composition.current.editing(editTarget(mode, id));
    window.focus();
    if (mode === "ask_target") {
      askButtons.current[askChoice]?.focus();
      return;
    }
    editor.current?.focus();
    // 에디터에 포커스가 간 뒤 네이티브가 웹뷰의 입력 문맥을 활성화한다(입력기 조합, 실제 앱 확인 4회차).
    const timer = setTimeout(() => void commands.previewEditorFocused(), 0);
    return () => clearTimeout(timer);
  }, [id, mode, askChoice]);

  /**
   * 에디터를 잠그고 `work` 를 한다. 돌려준 값이 `unlock` 이면 풀고, `ask` 면 잠근 채 다음 명령을 받고, `closing` 이면 패널이
   * 닫힐 때까지 아무 명령도 받지 않는다.
   */
  const command = async (work: (current: EditorSession) => Promise<"unlock" | "ask" | "closing">) => {
    const current = session.current;
    if (!current || commanding.current) return;
    commanding.current = true;
    setError(null);
    let next: "unlock" | "ask" | "closing" = "unlock";
    try {
      if (await current.freeze()) next = await work(current);
    } finally {
      if (session.current === current && next !== "closing") commanding.current = false;
      if (next === "unlock") current.hold("command", false);
    }
  };

  const submit = (enter: boolean, target: PreviewTarget | null) =>
    void command(async (current) => {
      const sync = current.submission();
      if (!sync) return "unlock";
      const r = await commands.previewSubmit(sync, enter, target);
      if (session.current !== current) return "unlock";
      if (r.status !== "ok") {
        setAsk(null);
        setError(r.error);
        return "unlock";
      }
      if (r.data.kind === "ask_target") {
        setAsk({ originalApp: r.data.original_app, currentApp: r.data.current_app, enter });
        setAskChoice("original");
        return "ask";
      }
      return "closing";
    });

  const reclean = (number: number) =>
    void command(async (current) => {
      // 다시 정리를 시작할 때 Rust 가 잠긴 글을 이미 쥐고 있게 한다.
      await current.sent();
      const r = await commands.previewReclean(number);
      if (session.current !== current) return "unlock";
      if (r.status !== "ok") setError(r.error);
      // 잠금은 이 답이 「정리 중」을 이어받은 뒤에 푼다.
      await load();
      return "unlock";
    });

  // 잠기기를 기다리지 않고 시작한다. 조합 중이면 잠기기까지 0.5초가 걸려 첫말을 놓친다. Rust 는 잠긴 글이 올 때까지 바꿀
  // 자리를 정하지 않는다.
  const edit = async (start: () => ReturnType<typeof commands.previewVoiceStart>) => {
    const current = session.current;
    if (!current || commanding.current) return;
    commanding.current = true;
    setError(null);
    try {
      current.hold("command", true);
      await current.sent();
      const r = await start();
      if (session.current !== current) return;
      if (r.status !== "ok") setError(r.error);
      await load();
    } finally {
      if (session.current === current) commanding.current = false;
      current.hold("command", false);
    }
  };
  const speak = (purpose: EditPurpose) => void edit(() => commands.previewVoiceStart(purpose));
  const retry = (purpose: EditPurpose) => void edit(() => commands.previewVoiceRetry(purpose));

  const act = (action: PanelAction) => {
    switch (action.kind) {
      case "voice":
        speak(action.purpose);
        break;
      case "voice_stop":
        void commands.previewVoiceStop();
        break;
      case "close_popup":
        setBarClosed(true);
        setClosedTurn(failed?.turn ?? null);
        break;
      case "insert":
        submit(action.enter, null);
        break;
      case "reclean":
        reclean(action.number);
        break;
      case "stop":
        void commands.previewStop().then((r) => r.status !== "ok" && setError(r.error));
        break;
      case "cancel":
        void commands.previewCancel().then((r) => r.status !== "ok" && setError(r.error));
        break;
      case "close_help":
        setHelp(false);
        break;
      case "back":
        setAsk(null);
        session.current?.hold("command", false);
        break;
      case "ask_move":
        setAskChoice((choice) => askChoiceAfter(choice, action.by));
        break;
      case "ask_confirm":
        if (ask) submit(ask.enter, askChoice);
        break;
      case "ignore":
        break;
    }
  };
  const actRef = useRef(act);
  actRef.current = act;

  // 진단: 키·조합 이벤트마다 종류·키 이름·조합 여부·시각을 debug 로그로 보낸다. 글자는 가린다(`keyTrace`).
  const trace = (e: Event, decision: string | null = null) =>
    void commands.previewKeyTrace(
      keyTrace(e as Event & Partial<KeyboardEvent & InputEvent>, performance.now(), panelRef.current.mode, decision),
    );

  // 수정 키만 쓴 녹음 단축키를 누른 채 온 키다. 그 누름이 시작한 녹음을 Rust 가 버린 뒤에 `wanted` 를 한다. 글을 쓰는 명령이면
  // 기다리는 동안 친 글이 섞이지 않게 바로 잠근다. 에디터의 키는 기다리지 않고 에디터가 바로 받는다(`wanted` 가 `null`).
  const chord = (held: HeldRecordKey[], wanted: PanelAction | null) => {
    const current = session.current;
    const locks = locksText(wanted);
    const running = busyNow.current !== null && !keyHeld(busyNow.current);
    const before = discarded.current;
    pending.current.chords += 1;
    if (locks) {
      pending.current.locks += 1;
      current?.hold("chord", true);
    }
    const turn = async () => {
      const r = await Promise.race([
        commands.previewChord(held),
        new Promise<null>((done) => setTimeout(() => done(null), CHORD_WAIT_MS)),
      ]);
      if (r?.status === "ok" && r.data === "discarded") {
        discarded.current += 1;
        busyNow.current = null;
      }
      // 답이 없으면 녹음을 버렸는지 모른다. 그 누름이 녹음을 끝냈으면 그것으로 할 일을 다 했다.
      if (!wanted || !r || (r.status === "ok" && r.data === "ended")) return;
      // 도는 작업이 있는지는 지금 상태로 본다. 앞 조합이 버린 녹음을 화면이 아직 모를 수 있다.
      await load();
      if (session.current !== current) return;
      const wasBusy = (r.status === "ok" && r.data === "busy") || (running && discarded.current === before);
      const action = afterChord(wanted, busyNow.current, wasBusy);
      if (!action) return;
      setHelp(false);
      actRef.current(action);
    };
    const done = () => {
      pending.current.chords -= 1;
      if (locks) pending.current.locks -= 1;
      // 한 조작은 이미 제 잠금을 걸었다.
      if (pending.current.locks === 0) current?.hold("chord", false);
      if (pending.current.chords === 0 && clearLater.current) void load();
    };
    chords.current = chords.current
      .then(turn)
      .catch(() => {})
      .then(done);
  };

  const onKeyDown = (e: KeyboardEvent) => {
    const input = {
      key: e.key,
      code: e.code,
      mod: MAC ? e.metaKey : e.ctrlKey,
      meta: e.metaKey,
      ctrl: e.ctrlKey,
      shift: e.shiftKey,
      alt: e.altKey,
      sides: sides.current,
      repeat: e.repeat,
      composing: composition.current.composing(e, performance.now()),
    };
    // `Esc` 는 조합이어도 도는 녹음을 멈추는 키다.
    const combined =
      e.repeat || input.key === "Escape"
        ? []
        : chordOf({ code: e.code, cmd: e.metaKey, ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey, sides: sides.current }, panel.keys.record);
    if (combined.length > 0) {
      const wanted = panelKey(input, { ...panelRef.current, busy: false, recording: null });
      trace(e, wanted ? `chord_${wanted.kind}` : "chord");
      if (wanted) {
        e.preventDefault();
        e.stopPropagation();
      }
      chord(combined, wanted);
      return;
    }
    const action = panelKey(input, panelRef.current);
    trace(e, action?.kind ?? (input.composing ? "composing" : null));
    if (!action) return;
    if (input.key === "Escape" && mode === "edit" && action.kind !== "ignore") {
      // 조합을 끝낸 `Esc` 면 그 뒤에 조합 이벤트가 올 수 있다. 기본 동작은 막지 않아 입력기가 조합을 끝내게 둔다. 그사이
      // 닫을 것이 바뀌었으면(작업이 끝났으면) 하지 않는다 — 작업을 멈추려던 키가 패널을 닫지 않게.
      const pressedAt = performance.now();
      const target = editTarget(mode, id ?? "");
      setTimeout(() => {
        const settled = composition.current.escapeSettled(pressedAt, target);
        const same = escapeAction(panelRef.current).kind === action.kind;
        trace(new Event("escape_settle"), settled && same ? action.kind : "kept");
        if (settled && same) actRef.current(action);
      }, ESCAPE_SETTLE_MS);
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    if (action.kind !== "ignore" && action.kind !== "close_help") setHelp(false);
    act(action);
  };
  // `window` 리스너는 한 번만 달고, 그때그때의 상태를 보는 최신 처리기를 ref 로 부른다.
  const handlers = useRef({ onKeyDown, trace });
  handlers.current = { onKeyDown, trace };
  const open = view !== null;
  useEffect(() => {
    if (!open) return;
    const tracker = composition.current;
    const held = sides.current;
    const down = (e: KeyboardEvent) => {
      held.note(e.type, e.code);
      handlers.current.onKeyDown(e);
    };
    const up = (e: KeyboardEvent) => held.note(e.type, e.code);
    const traced = (note?: (e: Event) => void) => (e: Event) => {
      note?.(e);
      handlers.current.trace(e);
    };
    const start = traced(() => tracker.start(performance.now()));
    const update = traced(() => tracker.activity(performance.now()));
    const end = traced(() => tracker.end(performance.now()));
    const beforeInput = traced((e) => tracker.input((e as InputEvent).inputType, performance.now()));
    const input = traced();
    const blur = () => {
      tracker.blur();
      if (!document.hasFocus()) held.clear();
    };
    // 캡처 단계에서 받는다. 에디터가 먼저 받으면 패널 단축키로 정한 키(`⌃K` 등)가 글도 고친다.
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    // 조합 끝은 keydown 보다 먼저 온다. 캡처 단계에서 받아 에디터의 처리보다 앞서 적는다.
    window.addEventListener("compositionstart", start, true);
    window.addEventListener("compositionupdate", update, true);
    window.addEventListener("compositionend", end, true);
    window.addEventListener("beforeinput", beforeInput, true);
    window.addEventListener("input", input, true);
    // 창과 에디터 어느 쪽이 포커스를 잃어도 온다.
    window.addEventListener("blur", blur, true);
    return () => {
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
      window.removeEventListener("compositionstart", start, true);
      window.removeEventListener("compositionupdate", update, true);
      window.removeEventListener("compositionend", end, true);
      window.removeEventListener("beforeinput", beforeInput, true);
      window.removeEventListener("input", input, true);
      window.removeEventListener("blur", blur, true);
    };
  }, [open]);

  // --- 글 옆에 띄우는 것의 자리 ---

  // 한 번에 하나만 뜬다(`floats`).
  const floating = useRef<HTMLDivElement>(null);
  const beside = status?.beside ? status.kind : bar ? "bar" : null;
  useLayoutEffect(() => {
    const handle = editor.current;
    if (!beside || !handle) {
      setPlace(null);
      return;
    }
    const scroller = handle.view().scrollDOM;
    const measure = () => {
      const [panelBox, size] = [root.current?.getBoundingClientRect(), floating.current?.getBoundingClientRect()];
      // 적용한 뒤에는 선택이 없다. 바뀐 부분 옆에 둔다.
      const changed = beside === "applied" ? highlighted(handle.view().state) : null;
      const target = changed ? handle.rangeRect(changed) : handle.selectionRect();
      const lines = scroller.getBoundingClientRect();
      // 가로는 패널 전체를 쓴다. 명령 방식의 에디터는 폭이 반이라 안에 들어가지 않는다.
      const area = panelBox && { left: panelBox.left, right: panelBox.right, top: lines.top, bottom: lines.bottom };
      const at = area && size && target && placeBar(target, area, size);
      setPlace(at && panelBox ? { left: at.left - panelBox.left, top: at.top - panelBox.top } : null);
    };
    measure();
    // 아래쪽 줄에서 뜬 상자로 바뀌면 폭이 달라진다. 그 폭으로 다시 재야 선택의 가운데에 온다.
    const resized = new ResizeObserver(measure);
    if (floating.current) resized.observe(floating.current);
    // 알림이 뜨거나 사라져 글 칸의 높이가 바뀌어도 다시 잰다.
    resized.observe(scroller);
    scroller.addEventListener("scroll", measure);
    return () => {
      resized.disconnect();
      scroller.removeEventListener("scroll", measure);
    };
  }, [beside, selected, id]);

  if (!view) return null;
  const current = session.current;
  if (!current || current.id !== view.utterance_id) return null;

  // 선택 단추가 함께 떠 있으면 자리를 재는 것은 그쪽이다.
  const besideRef = (on: boolean) => (on ? floating : null);
  const head = headLine(view.header, names, view.command);
  const chips = chipRow(view.profiles);
  const columns = commandColumns();
  const caps = { mac: MAC, mode, busy: panel.busy, command: view.command, keys: view.keys };
  const recleaning = recleanText(view.busy);
  const keepOnly = commandNote(view.command);
  const waiting = waitingText(view.waiting);
  const notes = [localNoteView(localNote), noteView(view.note), ...view.behind.map(behindView)].filter((n) => n !== null);
  const textEditor = (
    <TextEditor
      key={current.id}
      ref={editor}
      initial={current.initial.text}
      initialMeta={current.initial.meta}
      onMount={(mounted) => {
        current.attach(mounted);
        return () => current.detach();
      }}
      onChange={() => {
        if (!current.changed()) return;
        setLocalNote(null);
        setError(null);
        setApplied(null);
      }}
      onLocked={() => current.locked()}
      onSelectionDone={(range) => {
        setSelected(range);
        setBarClosed(false);
      }}
    />
  );
  return (
    <div
      className="preview"
      ref={root}
      // 단추나 빈 곳을 눌러도 에디터가 포커스를 잃지 않는다. 잃으면 그 뒤에 친 글자가 아무 데도 가지 않는다.
      onMouseDown={(e) => {
        if (!(e.target as Element).closest(".text-editor")) e.preventDefault();
      }}
    >
      <header className="preview-head">
        <Icon name="chev" className="preview-head-mark" />
        <span className="preview-head-text">
          {head.target && head.before}
          {head.target && <b>{head.target}</b>}
          <span className="preview-head-rest">{head.target ? ` ${head.rest}` : head.rest}</span>
        </span>
        {head.warning && <span className="preview-head-warning">{head.warning}</span>}
        {chips.chips.length > 0 && (
          <span className="preview-profiles" role="group" aria-label={text.chips}>
            {chips.chips.map((chip) => (
              <button
                key={chip.number}
                type="button"
                tabIndex={-1}
                className={`preview-profile${chip.current ? " current" : ""}`}
                aria-pressed={chip.current}
                disabled={panel.busy || mode === "ask_target"}
                onClick={() => act({ kind: "reclean", number: chip.number })}
              >
                <b>
                  {modKey(MAC)}
                  {chip.number}
                </b>{" "}
                {chip.name}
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
          onClick={() => setInfo((on) => !on)}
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
            {textEditor}
          </section>
        </div>
      ) : (
        textEditor
      )}
      {ask && !panel.busy && (
        <div className="preview-ask" role="alertdialog" aria-label={askTargetText(ask.originalApp, ask.currentApp, names)}>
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
      {bar && <SelectionBar ref={floating} keys={view.keys} mac={MAC} llmOff={view.llm_off} place={place} onStart={speak} />}
      {status?.kind === "voice" && (
        <VoiceStatus ref={floating} purpose={status.purpose} stage={status.stage} mac={MAC} place={status.beside ? place : null} />
      )}
      {status?.kind === "failed" && (
        <VoiceFailure ref={besideRef(status.beside)} note={status.note} place={status.beside ? place : null} onRetry={retry} />
      )}
      {/* 아래에 음성 수정의 상태가 있으면 그 줄이 이 자리를 쓴다. */}
      {!ask && !(status?.kind === "voice" && !(status.beside && place)) && (
        <div className="preview-actions">
          <VoiceButton
            purpose="edit_all"
            label={messages.purposes.edit_all}
            keys={view.keys.edit_all}
            mac={MAC}
            disabled={panel.busy || view.llm_off}
            reason={view.llm_off ? messages.notes.llm_off : null}
            onStart={speak}
          />
          {view.llm_off && view.note?.kind !== "llm_off" && <small>{messages.notes.llm_off}</small>}
          {status?.kind === "applied" && (
            <VoiceApplied
              ref={besideRef(status.beside)}
              purpose={status.purpose}
              place={status.beside ? place : null}
              onUndo={() => editor.current && undo(editor.current.view())}
            />
          )}
        </div>
      )}
      <div className="preview-notes" role="status">
        {recleaning && (
          <p className="preview-busy">
            <span className="pill-spinner" aria-hidden /> {recleaning}
          </p>
        )}
        {notes.map((note, i) => (
          <Note key={i} note={note} />
        ))}
        {keepOnly && <p className="preview-note">{keepOnly}</p>}
        {waiting && <p className="preview-note">{waiting}</p>}
        {error && <p className="preview-note tone-error">{commandErrorText(error)}</p>}
      </div>
      <footer className="preview-keys">
        {keyCaps(caps).map((c) => (
          <Cap key={c.keys} cap={c} />
        ))}
        <button
          type="button"
          tabIndex={-1}
          className="preview-help-toggle"
          aria-expanded={help}
          onClick={() => setHelp((on) => !on)}
        >
          {text.allKeys}
        </button>
      </footer>
      {/* 겹침이 열린 것을 화면 낭독기에 알린다(겹침은 포커스를 받지 않는다). */}
      <span className="visually-hidden" aria-live="polite">
        {help ? text.allKeysOpened : ""}
      </span>
      {help && (
        // 포커스를 옮기지 않는 겹침이라(키는 에디터가 받는다) dialog 가 아니라 region 이다.
        <div className="preview-help" role="region" aria-label={text.allKeys}>
          <div className="preview-help-head">
            <b>{text.allKeys}</b>
            <span>
              <kbd>Esc</kbd> {text.closeHelp}
            </span>
          </div>
          <ul>
            {allKeys(caps).map((c) => (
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

function Note({ note }: { note: NoteView }) {
  return <p className={`preview-note tone-${note.tone}`}>{note.text}</p>;
}

function Cap({ cap }: { cap: KeyCap }) {
  return (
    <span className="preview-cap">
      <kbd>{cap.keys}</kbd> {cap.label}
    </span>
  );
}
