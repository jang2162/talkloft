import { useEffect, useState } from "react";
import { commands, events, type ConfigReloaded, type Readiness, ROUTES } from "../bindings";
import { Editor } from "./Editor";
import { History } from "./History";
import { hrefOf, onboardingRoute, parseRoute, readinessSummary, type Route, type Section, sectionOf } from "./logic";
import { Onboarding } from "./Onboarding";
import { Badge, go, Header, ReadinessList, useReadiness } from "./shared";
import { Troubleshoot } from "./Troubleshoot";

/** 설정 창 경로. src-tauri `events::route` 와 같은 모양이다. */
function useRoute(): Route {
  const [route, setRoute] = useState(() => parseRoute(window.location.hash));
  useEffect(() => {
    const onHash = () => setRoute(parseRoute(window.location.hash));
    window.addEventListener("hashchange", onHash);
    const off = events.navigate.listen((e) => {
      window.location.hash = e.payload.route;
    });
    return () => {
      window.removeEventListener("hashchange", onHash);
      void off.then((f) => f());
    };
  }, []);
  return route;
}

const NAV: { section: Section; href: string; label: string }[] = [
  { section: "home", href: hrefOf(ROUTES.home), label: "일반" },
  { section: "history", href: hrefOf(ROUTES.history), label: "기록" },
  { section: "troubleshoot", href: hrefOf(ROUTES.troubleshoot), label: "문제 해결" },
  { section: "onboarding", href: hrefOf(ROUTES.onboarding), label: "설정 도우미" },
];

export function Settings() {
  const route = useRoute();
  const readiness = useReadiness();
  const [startupError, setStartupError] = useState<string | null>(null);

  useEffect(() => {
    void commands.startupError().then(setStartupError);
  }, []);

  if (startupError) {
    return (
      <main className="startup-error">
        <Header title="Talkloft 를 시작하지 못했어요">설정 파일을 고친 뒤 앱을 다시 시작하세요.</Header>
        <pre className="error-text">{startupError}</pre>
        <div className="actions">
          {/* 설정 폴더 열기는 시작한 앱(서비스)이 있어야 해서 여기 두지 않는다. */}
          <button type="button" onClick={() => void commands.restartApp()}>
            앱 다시 시작
          </button>
        </div>
      </main>
    );
  }

  const section = sectionOf(route);
  const summary = readinessSummary(readiness);
  return (
    <div className="shell">
      <nav className="sidebar" aria-label="설정">
        <p className="brand">talkloft</p>
        <ul>
          {NAV.map((item) => (
            <li key={item.section}>
              <a href={item.href} aria-current={item.section === section ? "page" : undefined}>
                {item.label}
              </a>
            </li>
          ))}
        </ul>
        <a className="sidebar-status" href={hrefOf(ROUTES.home)}>
          <Badge tone={summary.tone}>{summary.text}</Badge>
        </a>
      </nav>
      <main className="content">
        {route.section === "onboarding" ? (
          <Onboarding step={route.step} readiness={readiness} />
        ) : route.section === "history" ? (
          <History />
        ) : route.section === "edit" ? (
          <Editor id={route.id} source={route.source} />
        ) : route.section === "troubleshoot" ? (
          <Troubleshoot />
        ) : (
          <Home readiness={readiness} />
        )}
      </main>
    </div>
  );
}

function Home({ readiness }: { readiness: Readiness | null }) {
  const [reload, setReload] = useState<ConfigReloaded | { error: string } | null>(null);
  const [busy, setBusy] = useState(false);
  return (
    <section>
      <Header title="일반" />
      <h2>준비 상태</h2>
      <ReadinessList readiness={readiness} />

      <h2>설정 파일</h2>
      <p>설정은 파일로 고쳐요. 저장하면 2초 안에 다시 읽어요.</p>
      <div className="actions">
        <button type="button" onClick={() => void commands.openConfigFolder()}>
          설정 폴더 열기
        </button>
        <button
          type="button"
          className="secondary"
          disabled={busy}
          onClick={() => {
            setBusy(true);
            void commands.reloadConfig().then((r) => {
              setBusy(false);
              setReload(r.status === "ok" ? r.data : { error: r.error });
            });
          }}
        >
          {busy ? "읽는 중…" : "다시 읽기"}
        </button>
      </div>
      {reload && "error" in reload && <p className="callout tone-error">{reload.error}</p>}
      {reload && "applied" in reload && (
        <div className={`callout tone-${reload.applied ? (reload.messages.length ? "warn" : "ok") : "error"}`} role="status">
          <p>{reload.applied ? "다시 읽어 적용했어요." : "설정에 오류가 있어 적용하지 않았어요. 마지막으로 정상이던 설정을 계속 써요."}</p>
          {reload.messages.length > 0 && <pre>{reload.messages.join("\n")}</pre>}
        </div>
      )}

      <h2>설정 도우미</h2>
      <p>권한·마이크·모델·단축키를 처음 켰을 때처럼 차례로 확인해요. 설정 파일은 바꾸지 않아요.</p>
      <div className="actions">
        <button
          type="button"
          className="secondary"
          onClick={() => void commands.restartOnboarding().then(() => go(onboardingRoute("intro")))}
        >
          설정 도우미 다시 실행
        </button>
      </div>
    </section>
  );
}
