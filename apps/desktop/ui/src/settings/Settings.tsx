import { useEffect, useState } from "react";
import { commands, events, type ConfigReloaded, type Readiness, ROUTES } from "../bindings";
import { commandErrorText } from "../format";
import { ApiKeys } from "./ApiKeys";
import { Dictionary } from "./Dictionary";
import { Editor } from "./Editor";
import { History } from "./History";
import { hrefOf, onboardingRoute, parseRoute, readinessSummary, type Route, type Section, sectionOf } from "./logic";
import { Onboarding } from "./Onboarding";
import { Preferences } from "./Preferences";
import { Profiles } from "./Profiles";
import { Stats } from "./Stats";
import { Badge, go, Header, ReadinessList, useReadiness } from "./shared";
import { Transfer } from "./Transfer";
import { Diagnostics, Troubleshoot } from "./Troubleshoot";

type Unreadable = NonNullable<Awaited<ReturnType<typeof commands.settingsUnreadable>>>;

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
  { section: "settings", href: hrefOf(ROUTES.settings), label: "기본 설정" },
  { section: "dictionary", href: hrefOf(ROUTES.dictionary), label: "사전" },
  { section: "profiles", href: hrefOf(ROUTES.profiles), label: "프로필" },
  { section: "api_keys", href: hrefOf(ROUTES.api_keys), label: "API 키" },
  { section: "transfer", href: hrefOf(ROUTES.transfer), label: "가져오기·내보내기" },
  { section: "history", href: hrefOf(ROUTES.history), label: "기록" },
  { section: "stats", href: hrefOf(ROUTES.stats), label: "통계" },
  { section: "troubleshoot", href: hrefOf(ROUTES.troubleshoot), label: "문제 해결" },
  { section: "onboarding", href: hrefOf(ROUTES.onboarding), label: "설정 도우미" },
];

export function Settings() {
  const route = useRoute();
  const readiness = useReadiness();
  const [startupError, setStartupError] = useState<string | null>(null);
  const [unreadable, setUnreadable] = useState<Unreadable | null>(null);

  useEffect(() => {
    void commands.startupError().then(setStartupError);
    void commands.settingsUnreadable().then(setUnreadable);
  }, []);

  if (unreadable) {
    return <SettingsUnreadable info={unreadable} />;
  }

  if (startupError) {
    return (
      <main className="startup-error">
        <Header title="Talkloft 를 시작하지 못했어요">아래 이유를 해결한 뒤 앱을 다시 시작하세요.</Header>
        <pre className="error-text">{startupError}</pre>
        <div className="actions">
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
          <History filter={route.filter} />
        ) : route.section === "stats" ? (
          <Stats />
        ) : route.section === "edit" ? (
          <Editor id={route.id} source={route.source} />
        ) : route.section === "troubleshoot" ? (
          <Troubleshoot />
        ) : route.section === "settings" ? (
          <Preferences />
        ) : route.section === "dictionary" ? (
          <Dictionary />
        ) : route.section === "profiles" ? (
          <Profiles />
        ) : route.section === "api_keys" ? (
          <ApiKeys />
        ) : route.section === "transfer" ? (
          <Transfer />
        ) : (
          <Home readiness={readiness} />
        )}
      </main>
    </div>
  );
}

/**
 * 시작할 때 설정 DB를 읽지 못해 받아쓰기를 시작하지 않은 화면(config.md 「시작할 때 설정 DB를 읽지 못하면」). 사유의 종류와
 * 선택지 셋을 보인다. 앱이 스스로 초기화하지 않는다.
 */
function SettingsUnreadable({ info }: { info: Unreadable }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string[] | null>(null);
  const run = (action: () => Promise<string[] | null>) => {
    setBusy(true);
    setError(null);
    void action().then((messages) => {
      setBusy(false);
      setError(messages);
    });
  };
  const reset = () =>
    run(() => commands.resetSettings().then((r) => (r.status === "ok" ? null : [commandErrorText(r.error)])));
  const importFrom = (folder: boolean) =>
    run(() =>
      commands.importSettings(folder).then((r) => (r.status === "error" ? [commandErrorText(r.error)] : (r.data?.messages ?? null))),
    );
  return (
    <main className="startup-error">
      <Header title="설정을 읽지 못해 받아쓰기를 시작하지 않았어요">
        사유: {info.label}. 기록·모델·로그는 그대로 있어요. 아래 셋 중 하나를 고르세요.
      </Header>
      {info.messages.length > 0 && <pre className="error-text">{info.messages.join("\n")}</pre>}
      <h2>기본값으로 초기화</h2>
      <p>
        지금 설정 파일은 지우지 않고 <code>settings.db.unreadable-날짜-시각</code> 으로 옮겨 남긴 뒤, 기본 설정으로 새로 만들고
        앱을 다시 시작해요. 저장된 값은 <code>talkloft settings export --db &lt;옮긴 파일&gt;</code> 로 꺼낼 수 있어요.
      </p>
      <div className="actions">
        <button type="button" disabled={busy} onClick={reset}>
          기본값으로 초기화
        </button>
      </div>
      <h2>YAML 가져오기</h2>
      <p>
        내보낸 설정 파일(<code>config.yaml</code> 등)을 고르면 먼저 검사해요. 통과하면 지금 설정 파일을 옮겨 남기고 고른 설정으로
        새로 만들어요. 고르지 않은 몫은 기본 설정이에요. 검사에 실패하면 아무것도 바꾸지 않아요.
      </p>
      <div className="actions">
        <button type="button" disabled={busy} onClick={() => importFrom(false)}>
          파일 고르기
        </button>
        <button type="button" className="secondary" disabled={busy} onClick={() => importFrom(true)}>
          폴더 고르기
        </button>
      </div>
      {error && (
        <div className="callout tone-error" role="alert">
          <p>바꾸지 않았어요.</p>
          <pre>{error.join("\n")}</pre>
        </div>
      )}
      <Diagnostics />
    </main>
  );
}

function Home({ readiness }: { readiness: Readiness | null }) {
  const [changed, setChanged] = useState<ConfigReloaded | null>(null);
  useEffect(() => {
    const off = events.configReloaded.listen((e) => setChanged(e.payload));
    return () => void off.then((f) => f());
  }, []);
  return (
    <section>
      <Header title="일반" />
      <h2>준비 상태</h2>
      <ReadinessList readiness={readiness} />

      <h2>설정</h2>
      <p>
        설정은 앱 안에 저장돼요. 단축키·장치·모델·언어는 <a href={hrefOf(ROUTES.settings)}>기본 설정</a>, 용어와 치환 규칙은{" "}
        <a href={hrefOf(ROUTES.dictionary)}>사전</a>에서 바꿔요. 화면이 없는 설정은{" "}
        <a href={hrefOf(ROUTES.transfer)}>가져오기·내보내기</a>에서 내보내 고친 뒤 가져와요. <code>talkloft settings</code> 로 바꿔도
        앱이 2초 안에 반영해요.
      </p>
      {changed && (
        <div className={`callout tone-${changed.applied ? (changed.messages.length ? "warn" : "ok") : "error"}`} role="status">
          <p>{changed.applied ? "바뀐 설정을 적용했어요." : "바뀐 설정에 오류가 있어 적용하지 않았어요. 마지막으로 정상이던 설정을 계속 써요."}</p>
          {changed.messages.length > 0 && <pre>{changed.messages.join("\n")}</pre>}
        </div>
      )}

      <h2>설정 도우미</h2>
      <p>권한·마이크·모델·단축키를 처음 켰을 때처럼 차례로 확인해요. 설정은 바꾸지 않아요.</p>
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
