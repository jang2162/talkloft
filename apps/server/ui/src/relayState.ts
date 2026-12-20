// 릴레이 화면의 상태. 시험 결과와 거절은 그것을 낳은 항목 객체에 묶는다 — 항목을 고치면 새 객체가 되어 저절로 사라지고,
// 늦게 온 답이 바뀐 초안에 붙지 않는다.
import { type Draft, type Item, type Role, toDraft } from "./relayLogic.ts";
import type { RelayTestReply, RelayView } from "./types.ts";

/** 서버의 `problems` 한 줄(`llm[0].api_key: …`)과 그 자리. */
export type Located = {
  line: string;
  role: Role | null;
  index: number;
  id: string | null;
  field: string | null;
  /** 보낸 목록의 항목. 직전 판의 자리거나 그 뒤에 고쳤으면 `null`. */
  item: Item | null;
  /** 「이 항목으로」가 가는 곳. 항목을 고쳐도 남는다. */
  uid: string | null;
};

export function locate(problems: string[], lists: Record<Role, readonly (Item | string)[]>): Located[] {
  return problems.map((line) => {
    const found = /^(stt|llm)\[(\d+)\](?:\.([A-Za-z0-9_-]+))?/.exec(line);
    if (!found) return { line, role: null, index: 0, id: null, field: null, item: null, uid: null };
    const role = found[1] as Role;
    const index = Number(found[2]);
    const at = lists[role][index];
    const item = typeof at === "object" ? at : null;
    // 빠진 칸은 자리에 없고 문장에만 있다.
    const field = found[3] ?? /missing field `([A-Za-z0-9_]+)`/.exec(line)?.[1] ?? null;
    return { line, role, index, id: item ? item.id : ((at as string) ?? null), field, item, uid: item?.uid ?? null };
  });
}

export type Failure = { code: string; places: Located[] };

export type Tested = { item: Item; reply?: RelayTestReply; failure?: Failure };

export type Notice = "saved" | "restored";

export type State = {
  view: RelayView | null;
  draft: Draft | null;
  loading: boolean;
  loadFailed: string | null;
  saving: boolean;
  /** 저장의 거절. */
  failure: Failure | null;
  tests: Record<string, Tested>;
  notice: Notice | null;
  /** 거절이나 저장 결과가 새로 온 횟수. 화면은 이 값이 바뀔 때만 알림으로 초점을 옮긴다. */
  announced: number;
};

export const initial: State = {
  view: null,
  draft: null,
  loading: true,
  loadFailed: null,
  saving: false,
  failure: null,
  tests: {},
  notice: null,
  announced: 0,
};

export type Event =
  | { type: "loading" }
  | { type: "loaded"; view: RelayView }
  | { type: "loadFailed"; code: string }
  | { type: "edit"; draft: Draft }
  | { type: "saving" }
  | { type: "saved"; view: RelayView; notice: Notice }
  | { type: "saveFailed"; failure: Failure }
  | { type: "testing"; item: Item }
  | { type: "tested"; item: Item; reply?: RelayTestReply; failure?: Failure };

/** 새로 읽은 판. 앞 초안(새 키 포함)과 시험 결과를 버린다. */
const fresh = (view: RelayView): State => ({ ...initial, view, draft: toDraft(view), loading: false });

/** 초안에서 빠진 항목 객체를 놓는다. 그 안에는 버린 새 키가 있을 수 있다. */
function forget(state: State, draft: Draft): State {
  const live = new Set<Item>([...draft.stt, ...draft.llm]);
  const tests = Object.fromEntries(Object.entries(state.tests).filter(([, tested]) => live.has(tested.item)));
  const places = state.failure?.places.map((p) => (p.item && !live.has(p.item) ? { ...p, item: null } : p));
  return { ...state, tests, failure: state.failure && { code: state.failure.code, places: places! } };
}

export function reduceRelay(state: State, event: Event): State {
  switch (event.type) {
    case "loading":
      return { ...state, loading: true, notice: null };
    case "loaded":
      return fresh(event.view);
    case "loadFailed":
      return { ...state, loading: false, loadFailed: event.code };
    case "edit":
      // 저장하는 동안의 편집은 답이 덮는다.
      return state.saving ? state : { ...forget(state, event.draft), draft: event.draft, notice: null };
    case "saving":
      return { ...state, saving: true, failure: null, notice: null };
    case "saved":
      return { ...fresh(event.view), notice: event.notice, announced: state.announced + 1 };
    case "saveFailed":
      return { ...state, saving: false, failure: event.failure, announced: state.announced + 1 };
    case "testing":
      return { ...state, tests: { ...state.tests, [event.item.uid]: { item: event.item } } };
    case "tested": {
      const { item, reply, failure } = event;
      if (state.tests[item.uid]?.item !== item) return state;
      return { ...state, tests: { ...state.tests, [item.uid]: { item, reply, failure } } };
    }
  }
}

export function testOf(state: State, item: Item): Tested | undefined {
  const tested = state.tests[item.uid];
  return tested?.item === item ? tested : undefined;
}

export function problemsAt(state: State, item: Item): Located[] {
  return state.failure?.places.filter((place) => place.item === item) ?? [];
}
