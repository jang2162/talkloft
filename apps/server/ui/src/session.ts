// 로그인 상태와 그에 딸린 판단(순수 함수).
import type { ApiError } from "./api.ts";
import type { Route } from "./format.ts";
import { type Key, t } from "./i18n/index.ts";

export type Session = "checking" | "out" | "in" | { error: string };

/** `failed` 는 로그아웃 실패의 코드, `lost` 는 로그인이 만료되어 저장하지 않은 편집이 사라진 것이다. */
export type State = { session: Session; failed: string | null; lost?: true };

export type Event =
  | { type: "session"; session: Session }
  | { type: "expired"; lost: boolean }
  | { type: "logoutFailed"; error: ApiError };

export function reduce(state: State, event: Event): State {
  // 화면이 바뀌면 앞 화면의 오류는 버린다.
  if (event.type === "session") {
    const next: State = { session: event.session, failed: null };
    return state.lost && event.session !== "in" ? { ...next, lost: true } : next;
  }
  // 요청 여럿의 401 이 이어 와도 처음의 `lost` 가 남는다.
  if (event.type === "expired") {
    const next: State = { session: "out", failed: null };
    return state.lost || event.lost ? { ...next, lost: true } : next;
  }
  // 401 은 이미 로그아웃된 것이다. `api` 가 로그인 화면으로 보냈다.
  if (event.error.status === 401) return state;
  return { ...state, failed: event.error.code };
}

const SCREEN: Record<Route, Key> = { overview: "nav.overview", accounts: "nav.accounts", relay: "nav.relay" };

export function titleOf(session: Session, route: Route): string {
  const screen = session === "in" ? SCREEN[route] : session === "out" ? "login.title" : null;
  return screen ? `${t(screen)} · ${t("app.title")}` : t("app.title");
}

/** 저장하지 않은 편집이 있으면 다른 화면을 바라도 지금 화면을 두고 묻는다. */
export function routeToShow(shown: Route, wanted: Route, dirty: boolean): { route: Route; asking: boolean } {
  const asking = dirty && wanted !== shown;
  return { route: asking ? shown : wanted, asking };
}
