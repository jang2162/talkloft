import type { EditorState, Text, TransactionSpec } from "@codemirror/state";
import type { PreviewOutcome, PreviewSync, PreviewView } from "../bindings";
import { keyHeld } from "./view.ts";
import { applyResult, type Meta, metaOf, setLocked } from "./editor/state.ts";

/** 세션이 쓰는 에디터의 겉면. CodeMirror 의 `EditorView` 가 그대로 맞는다. */
export type Editor = { readonly state: EditorState; dispatch(spec: TransactionSpec): void };

/**
 * 에디터를 잠그는 까닭. 하나라도 있으면 잠긴다. `task` 는 Rust 의 작업, `command` 는 화면이 명령을 보내고 답을 받는 동안, `chord` 는
 * 녹음 단축키와 함께 누른 명령이 녹음을 버리기를 기다리는 동안이다.
 */
type Hold = "task" | "command" | "chord";

/**
 * 열린 패널 하나의 글을 Rust 와 맞춘다(D-92). 글의 주인은 에디터다. 바뀔 때마다 사본을 보내고, 작업이 도는 동안 잠그고,
 * 끝난 작업의 결과를 한 번 적용한다.
 *
 * 사본은 한 번에 하나만 보낸다. 보내는 사이 바뀐 것은 마지막 것만 남긴다 — 글 전체라 중간 것이 필요 없고, 글이 길어도
 * 밀리지 않는다.
 */
export class EditorSession {
  readonly id: string;
  /** 에디터를 처음 그릴 글. 화면을 다시 읽었으면 그때까지 고친 글이다. */
  readonly initial: { text: string; meta: Meta };
  private readonly send: (sync: PreviewSync) => Promise<unknown>;
  private editor: Editor | null = null;
  private doc: Text | null = null;
  private revision: number;
  /** 글이 마지막으로 바뀐 `revision`. 커서만 옮긴 것은 세지 않는다. */
  private textRevision: number;
  /** 에디터에 들어 있거나 버리기로 한 마지막 [`PreviewOutcome.seq`]. */
  private seen: number;
  /** 마지막으로 받은 결과. 에디터가 붙기 전에 왔으면 붙을 때 넣는다. */
  private latest: PreviewOutcome | null = null;
  private sending = false;
  private queued: PreviewSync | null = null;
  private readonly holds = new Set<Hold>();
  private lockWaiters: ((locked: boolean) => void)[] = [];
  private sentWaiters: (() => void)[] = [];

  constructor(view: PreviewView, send: (sync: PreviewSync) => Promise<unknown>) {
    this.id = view.utterance_id;
    this.initial = { text: view.text, meta: { result: view.result, ops: view.ops } };
    this.revision = view.revision;
    this.textRevision = view.revision;
    // 처음 읽은 글에는 그때까지의 결과가 이미 들어 있다.
    this.seen = view.outcome?.seq ?? 0;
    this.send = send;
  }

  attach(editor: Editor) {
    this.editor = editor;
    this.doc = editor.state.doc;
    this.apply(this.latest);
    if (this.holds.size > 0) this.lock();
  }

  detach() {
    this.editor = null;
    this.settleLock(false);
  }

  /** 에디터의 글·선택·조작이 바뀌었다. 글이 바뀌었으면 `true`. */
  changed(): boolean {
    if (!this.editor) return false;
    const before = this.textRevision;
    const sync = this.snapshot(this.editor.state);
    if (this.sending) this.queued = sync;
    else void this.drain(sync);
    return this.textRevision !== before;
  }

  /** 에디터가 실제로 잠겼다. 조합 중에 잠그라고 했으면 조합이 끝난 뒤다. 그 글을 보내야 Rust 가 바꿀 자리를 정한다. */
  locked() {
    this.changed();
    this.settleLock(true);
  }

  hold(reason: Hold, on: boolean) {
    const was = this.holds.size > 0;
    // 이미 잠겨 있으면 잠기는 순간이 다시 오지 않는다. 앞서 보낸 잠긴 글은 버린 녹음이 가져갔을 수 있다.
    if (on && reason === "command" && !this.holds.has(reason) && this.editor?.state.readOnly) this.changed();
    if (on) this.holds.add(reason);
    else this.holds.delete(reason);
    const now = this.holds.size > 0;
    if (was === now || !this.editor) return;
    if (now) this.lock();
    else {
      this.editor.dispatch(setLocked(false));
      // 안 보내면 Rust 가 아직 잠긴 글로 알고, 곧 시작한 녹음이 그 뒤에 친 글을 받지 않는다.
      this.changed();
    }
  }

  /** 명령을 보내려고 잠근다. 잠기면 `true`, 그 전에 에디터가 사라지면 `false`. 다 쓰면 `hold("command", false)` 로 푼다. */
  freeze(): Promise<boolean> {
    if (!this.editor) return Promise.resolve(false);
    const done = new Promise<boolean>((resolve) => this.lockWaiters.push(resolve));
    this.hold("command", true);
    if (this.editor.state.readOnly) this.settleLock(true);
    return done;
  }

  /** 보내던 사본이 모두 닿을 때까지. */
  sent(): Promise<void> {
    return this.sending ? new Promise((resolve) => this.sentWaiters.push(resolve)) : Promise.resolve();
  }

  /** 입력과 함께 보낼 지금 글. 기다리던 사본보다 새것이라 그것은 버린다. */
  submission(): PreviewSync | null {
    this.queued = null;
    return this.editor && this.snapshot(this.editor.state);
  }

  /**
   * Rust 의 새 상태를 받는다. 결과를 넣은 뒤에 잠금을 푼다 — 그 사이 친 글자가 자리를 어긋나게 하지 않는다. 결과를 넣었으면
   * `applied`, 자리를 잰 뒤에 글이 바뀌어 버렸으면 `stale`.
   */
  receive(view: Pick<PreviewView, "outcome" | "busy">): "applied" | "stale" | null {
    this.latest = view.outcome;
    const result = this.apply(view.outcome);
    // 녹음 단축키를 아직 누르고 있으면 다음 키가 조합일 수 있다. 잠그면 그 편집 키가 듣지 않는다.
    const busy = view.busy !== null && !keyHeld(view.busy);
    // 잠긴 채 다음 작업이 시작됐으면 잠기는 순간이 다시 오지 않는다. 그 작업이 글을 기다리지 않게 한 번 더 보낸다.
    if (busy && this.holds.has("task") && this.editor?.state.readOnly) this.changed();
    this.hold("task", busy);
    return result;
  }

  private apply(outcome: PreviewOutcome | null): "applied" | "stale" | null {
    if (!outcome || !this.editor || outcome.seq <= this.seen) return null;
    this.seen = outcome.seq;
    const { state } = this.editor;
    const fits = outcome.revision >= this.textRevision && outcome.from <= outcome.to && outcome.to <= state.doc.length;
    if (!fits) {
      // Rust 의 사본에는 결과가 들어 있다. 화면의 글로 되돌린다.
      this.changed();
      return "stale";
    }
    this.editor.dispatch(applyResult(state, outcome, outcome.kind, outcome.result));
    return "applied";
  }

  private lock() {
    this.editor?.dispatch(setLocked(true));
  }

  private settleLock(locked: boolean) {
    const waiters = this.lockWaiters;
    this.lockWaiters = [];
    for (const resolve of waiters) resolve(locked);
  }

  private snapshot(state: EditorState): PreviewSync {
    this.revision += 1;
    if (!this.doc?.eq(state.doc)) {
      this.doc = state.doc;
      this.textRevision = this.revision;
    }
    const { from, to, head } = state.selection.main;
    const { result, ops } = metaOf(state);
    return {
      utterance_id: this.id,
      revision: this.revision,
      text: state.doc.toString(),
      from,
      to,
      head,
      result,
      ops,
      locked: state.readOnly,
      seq: this.seen,
    };
  }

  private async drain(sync: PreviewSync) {
    this.sending = true;
    for (let next: PreviewSync | null = sync; next; ) {
      // 실패는 패널이 닫힌 뒤이거나 낡은 것이다. 다음 사본이 글 전체를 다시 싣는다.
      await this.send(next).catch(() => {});
      next = this.queued;
      this.queued = null;
    }
    this.sending = false;
    const waiters = this.sentWaiters;
    this.sentWaiters = [];
    for (const resolve of waiters) resolve();
  }
}
