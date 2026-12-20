import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { type ReactNode, type Ref, useImperativeHandle, useLayoutEffect, useRef } from "react";
import { t } from "../../i18n";
import { compositionSettled, createState, lockIsWaiting, locksNow, type Meta, metaOf, type Range, waitForComposition } from "./state";

export type TextEditorHandle = {
  view(): EditorView;
  focus(): void;
  /** 선택한 글의 화면 좌표. 여러 줄이면 가로는 글 칸 전체다. 선택이 없거나 보이지 않으면 `null`. */
  selectionRect(): DOMRect | null;
};

type Props = {
  /** 처음 글. 나중에 바꿔도 에디터에 닿지 않는다(다른 글은 `key` 를 바꿔 새로 연다). */
  initial: string;
  onChange(text: string, selection: Range & { head: number }, meta: Meta): void;
  /** 고른 자리가 정해졌을 때의 범위, 풀렸으면 `null`. 드래그하는 동안에는 범위를 알리지 않는다. */
  onSelectionDone(range: Range | null): void;
  ref: Ref<TextEditorHandle>;
};

/**
 * `index.html` 의 `#style-nonce` 에서 읽는다. 에디터는 `<style>` 을 만들어 넣으므로 이것이 없으면 앱의 CSP
 * (`default-src 'self'`)가 모양을 통째로 막는다. Tauri 는 CSP 헤더를 줄 때만 nonce 를 넣고, 개발 서버에는 둘 다 없다.
 */
function styleNonce(): string {
  return document.querySelector<HTMLElement>("#style-nonce")?.nonce ?? "";
}

function selectionRect(view: EditorView): DOMRect | null {
  const { from, to, empty } = view.state.selection.main;
  if (empty) return null;
  // 세 번 눌러 고른 줄은 줄바꿈까지 든다. 그대로 재면 아래 끝이 고르지 않은 다음 줄에 있다.
  const last = view.state.doc.lineAt(to).from === to ? to - 1 : to;
  // 화면에서 먼 글은 그려져 있지 않아 좌표가 없다.
  const start = view.coordsAtPos(from, 1);
  const end = view.coordsAtPos(last, -1);
  const oneLine = start !== null && end !== null && (end.top + end.bottom) / 2 < start.bottom;
  const content = view.contentDOM.getBoundingClientRect();
  const box = view.scrollDOM.getBoundingClientRect();

  const left = Math.max(box.left, oneLine ? Math.min(start.left, end.left) : content.left);
  const right = Math.min(box.right, oneLine ? Math.max(start.right, end.right) : content.right);
  const top = Math.max(box.top, start ? start.top : from < view.viewport.from ? box.top : box.bottom);
  const bottom = Math.min(box.bottom, end ? end.bottom : last > view.viewport.to ? box.bottom : box.top);
  return bottom > top ? new DOMRect(left, top, Math.max(0, right - left), bottom - top) : null;
}

/**
 * 미리보기 패널의 글 칸. 글·선택·되돌리기는 에디터가 쥐고, 밖에서 넣는 변경은 `view().dispatch(applyResult(…))` 로 한다
 * (`state.ts`).
 */
export function TextEditor({ initial, onChange, onSelectionDone, ref }: Props): ReactNode {
  const parent = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const callbacks = useRef({ onChange, onSelectionDone });
  useLayoutEffect(() => {
    callbacks.current = { onChange, onSelectionDone };
  });

  useImperativeHandle(ref, () => {
    const view = () => {
      if (!viewRef.current) throw new Error("the text editor is not mounted");
      return viewRef.current;
    };
    return { view, focus: () => view().focus(), selectionRect: () => selectionRect(view()) };
  }, []);

  useLayoutEffect(() => {
    if (!parent.current) return;
    let dragging = false;
    let reported: Range | null = null;

    const report = (range: Range | null) => {
      if (!range && !reported) return;
      reported = range;
      callbacks.current.onSelectionDone(range);
    };
    const reportSelection = () => {
      const { from, to, empty } = view.state.selection.main;
      report(empty ? null : { from, to });
    };
    // 에디터는 마우스를 뗄 때 선택을 한 번 더 고친다. 그 뒤에 읽는다.
    const endDrag = () => {
      if (!dragging) return;
      setTimeout(() => {
        dragging = false;
        if (viewRef.current === view) reportSelection();
      });
    };
    // 조합 끝 이벤트 뒤에도 마지막 글자가 에디터에 들어가고, 이어 치면 다음 글자의 조합이 곧바로 시작된다.
    const settle = (giveUp: boolean) => {
      if (!lockIsWaiting(view.state)) return;
      setTimeout(() => {
        if (viewRef.current === view && (giveUp || !view.compositionStarted)) {
          view.dispatch({ effects: compositionSettled.of(null) });
        }
      });
    };

    const text = t().preview.ui;
    const view: EditorView = new EditorView({
      parent: parent.current,
      state: createState(initial, text.editorLocked, [
        EditorView.cspNonce.of(styleNonce()),
        EditorView.contentAttributes.of({ "aria-label": text.editor }),
        EditorState.transactionExtender.of((tr) =>
          locksNow(tr) && view.compositionStarted ? { effects: waitForComposition.of(null) } : null,
        ),
        EditorView.domEventObservers({
          mousedown: (e) => {
            dragging = e.button === 0;
          },
          compositionend: () => settle(false),
          // 포커스를 잃으면 입력기가 조합을 끝내거나 버린다. 끝 이벤트가 오지 않아도 잠금이 남아 기다리지 않게 한다.
          blur: () => settle(true),
        }),
        EditorView.updateListener.of((update) => {
          const { state, startState } = update;
          const moved = update.docChanged || update.selectionSet;
          if (moved || metaOf(state) !== metaOf(startState)) {
            const { from, to, head } = state.selection.main;
            callbacks.current.onChange(state.doc.toString(), { from, to, head }, metaOf(state));
          }
          if (moved && dragging) report(null);
          else if (moved) reportSelection();
        }),
      ]),
    });
    viewRef.current = view;
    // 글을 끌어 옮기면 `mouseup` 대신 `dragend` 가 온다.
    document.addEventListener("mouseup", endDrag);
    document.addEventListener("dragend", endDrag);
    return () => {
      document.removeEventListener("mouseup", endDrag);
      document.removeEventListener("dragend", endDrag);
      viewRef.current = null;
      view.destroy();
    };
    // `initial` 은 처음 한 번만 쓴다. 넣으면 부르는 쪽이 글을 바꿔 줄 때마다 되돌리기 기록이 사라진다.
  }, []);

  return <div className="text-editor" ref={parent} />;
}
