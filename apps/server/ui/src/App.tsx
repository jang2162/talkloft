import { useCallback, useEffect, useState, useSyncExternalStore } from "react";
import { api, ApiError } from "./api";
import { errorText, type Route, routeOf } from "./format";
import { type Key, type Lang, t } from "./i18n/index.ts";
import { chooseLang, useLang } from "./i18n/react";
import { Login } from "./Login";
import { Overview } from "./Overview";

type Session = "checking" | "out" | "in" | { error: string };

const NAV: [Route, Key][] = [
  ["overview", "nav.overview"],
  ["accounts", "nav.accounts"],
  ["relay", "nav.relay"],
];

function subscribeHash(listener: () => void) {
  window.addEventListener("hashchange", listener);
  return () => window.removeEventListener("hashchange", listener);
}

/** 로그인 여부를 열 때 한 번 묻는다. 되풀이해 묻지 않는다 — 묻는 것이 30분 만료를 미룬다. */
export function App() {
  const lang = useLang();
  const route = routeOf(useSyncExternalStore(subscribeHash, () => window.location.hash));
  const [session, setSession] = useState<Session>("checking");
  const [failed, setFailed] = useState<string | null>(null);

  const check = useCallback(() => {
    setSession("checking");
    api.get("/api/session").then(
      () => setSession("in"),
      (error: ApiError) => {
        if (error.status !== 401) setSession({ error: error.code });
      },
    );
  }, []);

  useEffect(() => {
    api.onUnauthorized(() => setSession("out"));
    check();
  }, [check]);

  useEffect(() => {
    document.title = t("app.title");
  }, [lang]);

  const logout = () => {
    setFailed(null);
    api.post("/api/logout", {}).then(
      () => setSession("out"),
      (error: ApiError) => setFailed(error.code),
    );
  };

  return (
    <>
      <header className="top">
        <span className="brand">
          <img src="/favicon.svg" alt="" width="22" height="22" />
          {t("app.title")}
        </span>
        {session === "in" && (
          <nav aria-label={t("app.nav")}>
            {NAV.map(([to, label]) => (
              <a key={to} href={`#/${to === "overview" ? "" : to}`} aria-current={route === to ? "page" : undefined}>
                {t(label)}
              </a>
            ))}
          </nav>
        )}
        <div className="top-tools">
          <select
            aria-label={t("app.language")}
            value={lang}
            onChange={(e) => chooseLang(e.target.value as Lang)}
          >
            <option value="ko">한국어</option>
            <option value="en">English</option>
          </select>
          {session === "in" && (
            <button type="button" className="secondary" onClick={logout}>
              {t("app.logout")}
            </button>
          )}
        </div>
      </header>
      <main>
        {failed && (
          <p className="callout tone-error" role="alert">
            {errorText(failed)}
          </p>
        )}
        {session === "checking" && <p className="hint">{t("app.loading")}</p>}
        {session === "out" && <Login onLogin={() => setSession("in")} />}
        {typeof session === "object" && (
          <>
            <p className="callout tone-error" role="alert">
              {errorText(session.error)}
            </p>
            <button type="button" onClick={check}>
              {t("app.retry")}
            </button>
          </>
        )}
        {session === "in" &&
          (route === "overview" ? (
            <Overview />
          ) : (
            <>
              <h1>{t(route === "accounts" ? "nav.accounts" : "nav.relay")}</h1>
              <p className="hint">{t("soon.body")}</p>
            </>
          ))}
      </main>
    </>
  );
}
