import { Alert, AppHeader, Button, NativeSelect, Stack } from "@develma/ui";
import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import { Accounts } from "./Accounts";
import { api, ApiError } from "./api";
import { ConfirmDialog } from "./ConfirmDialog";
import { errorText, type Route, routeOf } from "./format";
import { type Key, type Lang, t } from "./i18n/index.ts";
import { chooseLang, useLang } from "./i18n/react";
import { Login } from "./Login";
import { Overview } from "./Overview";
import { Loading, pageTitle } from "./Page";
import { Relay } from "./Relay";
import { reduce, routeToShow, type Session, titleOf } from "./session";

const NAV: [Route, Key][] = [
  ["overview", "nav.overview"],
  ["accounts", "nav.accounts"],
  ["relay", "nav.relay"],
];

const hrefOf = (route: Route) => `#/${route === "overview" ? "" : route}`;

/** 로그인 여부를 열 때 한 번 묻는다. 되풀이해 묻지 않는다 — 묻는 것이 30분 만료를 미룬다. */
export function App() {
  const lang = useLang();
  const [wanted, setWanted] = useState(() => routeOf(window.location.hash));
  const [shown, setShown] = useState(wanted);
  const [{ session, failed, lost }, dispatch] = useReducer(reduce, { session: "checking", failed: null });
  // 릴레이 화면의 저장하지 않은 편집. 401 을 받을 때는 그리기 밖이라 ref 로도 둔다.
  const [dirty, setDirtyState] = useState(false);
  const dirtyRef = useRef(false);
  const setDirty = useCallback((next: boolean) => {
    dirtyRef.current = next;
    setDirtyState(next);
  }, []);
  const [leaving, setLeaving] = useState(false);
  const { route, asking } = routeToShow(shown, wanted, session === "in" && dirty);
  if (route !== shown) setShown(route);
  const setSession = useCallback((next: Session) => dispatch({ type: "session", session: next }), []);

  const check = useCallback(() => {
    setSession("checking");
    api.get("/api/session").then(
      () => setSession("in"),
      (error: ApiError) => {
        if (error.status !== 401) setSession({ error: error.code });
      },
    );
  }, [setSession]);

  useEffect(() => {
    api.onUnauthorized(() => dispatch({ type: "expired", lost: dirtyRef.current }));
    check();
  }, [check, setSession]);

  useEffect(() => {
    const changed = () => setWanted(routeOf(window.location.hash));
    changed();
    window.addEventListener("hashchange", changed);
    return () => window.removeEventListener("hashchange", changed);
  }, []);

  useEffect(() => {
    if (!dirty) return;
    // 탭을 닫거나 브라우저의 새로 고침.
    const warn = (event: BeforeUnloadEvent) => {
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [dirty]);

  useEffect(() => {
    document.title = titleOf(session, route);
  }, [session, route, lang]);

  // 화면이 바뀌면 제목으로 초점을 옮긴다. 누른 것이 사라져 초점이 `body` 로 떨어지지 않게 한다.
  useEffect(() => {
    if (session === "in") pageTitle()?.focus();
  }, [session, route]);

  /** 해시는 이미 바뀌었다(뒤로 가기 포함). 지금 화면의 주소를 다시 쌓는다. */
  const stay = () => {
    // 나가기로 정한 뒤에 오는 창의 `close` 는 되돌리지 않는다.
    if (!dirtyRef.current) return;
    window.history.pushState(null, "", hrefOf(route));
    setWanted(route);
  };

  const logout = () => {
    api.post("/api/logout", {}).then(
      () => setSession("out"),
      (error: ApiError) => dispatch({ type: "logoutFailed", error }),
    );
  };

  return (
    <>
      <AppHeader
        brand={
          <>
            <img src="/favicon.svg" alt="" width="22" height="22" />
            {t("app.title")}
          </>
        }
        end={
          <>
            <NativeSelect
              size="sm"
              aria-label={t("app.language")}
              value={lang}
              onChange={(e) => chooseLang(e.target.value as Lang)}
            >
              <option value="ko">한국어</option>
              <option value="en">English</option>
            </NativeSelect>
            {session === "in" && (
              <Button
                size="sm"
                color="neutral"
                onClick={(e) => {
                  e.currentTarget.focus();
                  if (dirty) setLeaving(true);
                  else logout();
                }}
              >
                {t("app.logout")}
              </Button>
            )}
          </>
        }
      >
        {session === "in" && (
          <nav className="nav" aria-label={t("app.nav")}>
            {NAV.map(([to, label]) => (
              <a key={to} href={hrefOf(to)} aria-current={route === to ? "page" : undefined}>
                {t(label)}
              </a>
            ))}
          </nav>
        )}
      </AppHeader>
      <main className="page">
        <Stack>
          {failed && (
            <Alert color="danger" live="assertive">
              {errorText(failed)}
            </Alert>
          )}
          {session === "checking" && <Loading />}
          {session === "out" && <Login lost={lost} onLogin={() => setSession("in")} />}
          {typeof session === "object" && (
            <Alert
              color="danger"
              live="assertive"
              action={
                <Button size="sm" color="neutral" onClick={check}>
                  {t("app.retry")}
                </Button>
              }
            >
              {errorText(session.error)}
            </Alert>
          )}
          {session === "in" &&
            (route === "overview" ? (
              <Overview />
            ) : route === "accounts" ? (
              <Accounts />
            ) : (
              <Relay onDirty={setDirty} />
            ))}
        </Stack>
        {session === "in" && (asking || leaving) && (
          <ConfirmDialog
            title={t("leave.title")}
            description={t("leave.body")}
            confirmLabel={t("leave.go")}
            danger
            onClose={() => {
              if (leaving) setLeaving(false);
              else stay();
            }}
            onConfirm={async () => {
              if (leaving) {
                setLeaving(false);
                logout();
              } else setDirty(false);
            }}
          />
        )}
      </main>
    </>
  );
}
