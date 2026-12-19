// 로그인 상태와 그에 딸린 판단(순수 함수).
import type { ApiError } from "./api.ts";
import type { Route } from "./format.ts";
import { type Key, t } from "./i18n/index.ts";

export type Session = "checking" | "out" | "in" | { error: string };

/** `failed` 는 로그아웃 실패의 코드다. */
export type State = { session: Session; failed: string | null };

export type Event = { type: "session"; session: Session } | { type: "logoutFailed"; error: ApiError };

export function reduce(state: State, event: Event): State {
  // 화면이 바뀌면 앞 화면의 오류는 버린다.
  if (event.type === "session") return { session: event.session, failed: null };
  // 401 은 이미 로그아웃된 것이다. `api` 가 로그인 화면으로 보냈다.
  if (event.error.status === 401) return state;
  return { ...state, failed: event.error.code };
}

const SCREEN: Record<Route, Key> = { overview: "nav.overview", accounts: "nav.accounts", relay: "nav.relay" };

export function titleOf(session: Session, route: Route): string {
  const screen = session === "in" ? SCREEN[route] : session === "out" ? "login.title" : null;
  return screen ? `${t(screen)} · ${t("app.title")}` : t("app.title");
}
