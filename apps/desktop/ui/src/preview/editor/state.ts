import { history, insertNewline, invertedEffects, isolateHistory, redo, standardKeymap, undo } from "@codemirror/commands";
import {
  Annotation,
  EditorSelection,
  EditorState,
  type Extension,
  StateEffect,
  StateField,
  Text,
  type Transaction,
  type TransactionSpec,
} from "@codemirror/state";
import { Decoration, drawSelection, EditorView, keymap } from "@codemirror/view";

/** UTF-16 위치. `from <= to` */
export type Range = { from: number; to: number };
export type EditKind = "edit" | "edit_all" | "edit_selection" | "respeak" | "append" | "reclean";
/** 글과 함께 되돌아가는 것. `result` 는 Rust 가 쥔 정리 결과의 번호다. */
export type Meta = { result: number; ops: Exclude<EditKind, "reclean">[] };

/** 앱이 넣은 변경. 잠긴 동안에도 받는다. */
const fromApp = Annotation.define<boolean>();

// --- 조작과 결과 번호 ---

const setMeta = StateEffect.define<Meta>();

function withOp(meta: Meta, kind: EditKind, result: number): Meta {
  if (kind === "reclean") return { result, ops: [] };
  // 직접 고친 것은 이어지는 동안 하나다. 같은 객체를 돌려줘야 되돌리기에 빈 항목이 쌓이지 않는다.
  if (kind === "edit" && meta.ops.at(-1) === "edit") return meta;
  return { result: meta.result, ops: [...meta.ops, kind] };
}

function nextMeta(meta: Meta, tr: Transaction): Meta {
  // 이어 친 글자는 되돌리기 한 번으로 합쳐지고 그 효과가 새것부터 이어진다. 마지막(가장 오래된) 값이 되돌아갈 값이다.
  let set: Meta | null = null;
  for (const e of tr.effects) if (e.is(setMeta)) set = e.value;
  return set ?? (tr.docChanged ? withOp(meta, "edit", meta.result) : meta);
}

const metaField = StateField.define<Meta>({
  create: () => ({ result: 0, ops: [] }),
  update: nextMeta,
});

const undoMeta = invertedEffects.of((tr) => {
  const before = tr.startState.field(metaField);
  return nextMeta(before, tr) === before ? [] : [setMeta.of(before)];
});

export function metaOf(state: EditorState): Meta {
  return state.field(metaField);
}

// --- 바뀐 부분 표시 ---

const setHighlight = StateEffect.define<Range | null>();

const highlightField = StateField.define<Range | null>({
  create: () => null,
  update(range, tr) {
    if (tr.docChanged) range = null;
    for (const e of tr.effects) if (e.is(setHighlight)) range = e.value;
    return range;
  },
  provide: (field) =>
    EditorView.decorations.from(field, (range) =>
      range ? Decoration.set(Decoration.mark({ class: "text-editor-changed" }).range(range.from, range.to)) : Decoration.none,
    ),
});

/** 앱이 마지막으로 바꾼 자리. 다음에 글이 바뀌면 사라진다. */
export function highlighted(state: EditorState): Range | null {
  return state.field(highlightField);
}

// --- 잠금 ---

type Lock = "open" | "waiting" | "locked";

const setLock = StateEffect.define<boolean>();
/**
 * `setLocked(true)` 와 같은 거래에 실으면 조합이 끝날 때까지 잠그지 않는다. 조합하는 중에 읽기만 되게 하면 에디터가 DOM 을
 * 앞 글로 되돌려 조합하던 글자가 빠진다. 조합 중인지는 화면만 알므로 `TextEditor` 가 싣는다.
 */
export const waitForComposition = StateEffect.define<null>();
/** 기다리던 조합이 끝났다. 기다리고 있지 않았으면 아무 일도 없다. */
export const compositionSettled = StateEffect.define<null>();

const lockField = StateField.define<Lock>({
  create: () => "open",
  update(lock, tr) {
    const wasOpen = lock === "open";
    for (const e of tr.effects) {
      if (e.is(setLock)) lock = !e.value ? "open" : lock === "open" ? "locked" : lock;
      else if (e.is(waitForComposition) && wasOpen && lock === "locked") lock = "waiting";
      else if (e.is(compositionSettled) && lock === "waiting") lock = "locked";
    }
    return lock;
  },
  provide: (field) => EditorState.readOnly.from(field, (lock) => lock === "locked"),
});

/**
 * 읽기만 되게 잠근다. 선택은 남고 옮길 수 있다. 조합 중이면 조합이 끝난 뒤에 잠기므로 실제로 잠겼는지는
 * `state.readOnly` 로 본다.
 */
export function setLocked(locked: boolean): TransactionSpec {
  return { effects: setLock.of(locked) };
}

/** 잠금이 조합을 기다리고 있는지. */
export function lockIsWaiting(state: EditorState): boolean {
  return state.field(lockField) === "waiting";
}

/** 거래가 새로 잠그는 것인지. */
export function locksNow(tr: Transaction): boolean {
  return tr.effects.some((e) => e.is(setLock) && e.value);
}

// `readOnly` 는 명령이 스스로 지키는 약속이라 보지 않는 명령이 있다(`insertNewline`). 거래를 통째로 버려야 선택도 그대로다.
// `changeFilter` 는 글만 막고 커서는 옮긴다.
const rejectWhenLocked = EditorState.transactionFilter.of((tr) =>
  tr.docChanged && tr.startState.readOnly && !tr.annotation(fromApp) ? [] : tr,
);

// --- 만들기와 바꾸기 ---

/**
 * `defaultKeymap` 은 쓰지 않는다. 코드 편집용 키(줄 옮기기, 주석)가 들어 있고 `Escape`·`Mod-Enter`·`Shift-Mod-k` 를 가져가
 * 패널의 키와 겹친다. `Enter` 는 들여쓰기를 따라 하지 않고 줄만 바꾼다.
 */
const keys = keymap.of([
  { key: "Enter", run: insertNewline, shift: insertNewline },
  { key: "Mod-z", run: undo, shift: redo, preventDefault: true },
  { win: "Ctrl-y", run: redo, preventDefault: true },
  ...standardKeymap,
]);

/**
 * `readOnlyLabel` 은 잠긴 동안 화면 낭독기가 읽을 설명이다. 처음 글은 되돌리기 기록에 들지 않는다. `meta` 는 그 글이 나온
 * 결과와 조작이다(화면을 다시 읽었을 때 이어서 센다).
 */
export function createState(
  doc: string,
  readOnlyLabel: string,
  extra: Extension = [],
  meta: Meta = { result: 0, ops: [] },
): EditorState {
  const text = Text.of(doc.split(/\r\n?|\n/));
  return EditorState.create({
    doc: text,
    selection: EditorSelection.cursor(text.length),
    extensions: [
      history(),
      undoMeta,
      metaField.init(() => meta),
      highlightField,
      lockField,
      rejectWhenLocked,
      keys,
      // 포커스가 없어도 선택이 보이게 에디터가 직접 그린다.
      drawSelection(),
      EditorView.lineWrapping,
      EditorView.contentAttributes.compute([lockField], (state): Record<string, string> =>
        state.readOnly ? { "aria-description": readOnlyLabel } : {},
      ),
      extra,
    ],
  });
}

/**
 * 앱이 넣은 변경 하나. 되돌리기 한 번에 통째로 돌아간다. 커서는 넣은 글 뒤로 간다. `result` 는 `reclean` 일 때만 쓴다.
 * 다시 정리는 글을 통째로 바꾸므로 바뀐 부분을 표시하지 않는다.
 */
export function applyResult(
  state: EditorState,
  change: Range & { insert: string },
  kind: EditKind,
  result: number,
): TransactionSpec {
  // `\r\n` 은 한 글자로 들어가므로 길이는 나눈 뒤에 잰다.
  const insert = state.toText(change.insert);
  const end = change.from + insert.length;
  const mark = insert.length > 0 && kind !== "reclean" ? { from: change.from, to: end } : null;
  return {
    changes: { from: change.from, to: change.to, insert },
    selection: EditorSelection.cursor(end),
    effects: [setMeta.of(withOp(metaOf(state), kind, result)), setHighlight.of(mark)],
    annotations: [fromApp.of(true), isolateHistory.of("full")],
    scrollIntoView: true,
  };
}
