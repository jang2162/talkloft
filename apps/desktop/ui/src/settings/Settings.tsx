import { useCallback, useEffect, useState } from "react";
import { commands, events, type Readiness, ROUTES, type ScreenView } from "../bindings";
import { commandErrorText, keyLabel } from "../format";
import { ApiKeys } from "./ApiKeys";
import { Dictionary } from "./Dictionary";
import { Editor } from "./Editor";
import { isWideRoute, NAV_GROUPS, RELOAD_TOAST_MS, recordHotkey, type ReloadToast, reloadToast } from "./frame";
import { History } from "./History";
import { hrefOf, onboardingRoute, parseRoute, readinessSummary, type Route, sectionOf } from "./logic";
import { Onboarding } from "./Onboarding";
import { Preferences } from "./Preferences";
import { Profiles } from "./Profiles";
import { Stats } from "./Stats";
import { go, Header, isMac, ReadinessList, useReadiness } from "./shared";
import { Transfer } from "./Transfer";
import { Diagnostics, Troubleshoot } from "./Troubleshoot";
import { Icon, NavCount, StatusDot, Toast } from "./ui";
import { SCREEN_SAVED } from "./useScreen";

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

/**
 * 내비 아래에 늘 보일 녹음 단축키. 화면 값(`settings_screen`)에서 읽고, 다른 곳에서 바뀌면(`config-reloaded`), 칸을 저장하면
 * (`SCREEN_SAVED`), 준비 상태가 바뀌거나(첫 실행 안내의 연습 단계) 절을 옮기면 다시 읽는다.
 */
function useRecordHotkey(route: Route): string | null {
  const [keys, setKeys] = useState<string | null>(null);
  const read = useCallback(() => {
    void commands.settingsScreen().then((r) => {
      if (r.status === "ok") setKeys(recordHotkey(r.data.hotkeys));
    });
  }, []);
  useEffect(() => {
    const onSaved = (e: Event) => setKeys(recordHotkey((e as CustomEvent<ScreenView>).detail.hotkeys));
    window.addEventListener(SCREEN_SAVED, onSaved);
    const offs = [events.configReloaded.listen(read), events.readinessChanged.listen(read)];
    return () => {
      window.removeEventListener(SCREEN_SAVED, onSaved);
      for (const off of offs) void off.then((f) => f());
    };
  }, [read]);
  useEffect(read, [read, route.section]);
  return keys;
}

/** `config-reloaded` 를 창 아래 토스트로. 진단 줄이 없는 것만 `RELOAD_TOAST_MS` 뒤 저절로 닫힌다. */
function useReloadToast(): [ReloadToast | null, () => void] {
  const [toast, setToast] = useState<ReloadToast | null>(null);
  useEffect(() => {
    const off = events.configReloaded.listen((e) => setToast(reloadToast(e.payload)));
    return () => void off.then((f) => f());
  }, []);
  useEffect(() => {
    if (!toast || toast.sticky) return;
    const timer = window.setTimeout(() => setToast(null), RELOAD_TOAST_MS);
    return () => window.clearTimeout(timer);
  }, [toast]);
  return [toast, () => setToast(null)];
}

export function Settings() {
  const route = useRoute();
  const readiness = useReadiness();
  const recordKeys = useRecordHotkey(route);
  const [toast, closeToast] = useReloadToast();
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
        <p className="brand">
          <span className="brand-mark">
            <Icon name="mic" />
          </span>
          talkloft
        </p>
        {NAV_GROUPS.map((group, i) => (
          <div className="nav-group" key={group.title ?? i}>
            {group.title && (
              <p className="nav-group-title" id={`nav-group-${i}`}>
                {group.title}
              </p>
            )}
            <ul aria-labelledby={group.title ? `nav-group-${i}` : undefined}>
              {group.items.map((item) => (
                <li key={item.section}>
                  <a href={item.href} aria-current={item.section === section ? "page" : undefined}>
                    <Icon name={item.icon} />
                    <span className="nav-label">{item.label}</span>
                    {/* 「주의 필요」 수를 세는 명령은 기록 묶음 몫이다(D-68 「백엔드 변경이 필요한 자리」). 그때까지 값이 없어 숨는다. */}
                    {item.section === "history" && <NavCount count={null} label="주의 필요" />}
                  </a>
                </li>
              ))}
            </ul>
          </div>
        ))}
        <a className="sidebar-foot" href={hrefOf(ROUTES.home)}>
          <span className="sidebar-status">
            <StatusDot tone={summary.tone} />
            {summary.text}
          </span>
          {recordKeys && (
            <small>
              녹음 <kbd>{keyLabel(recordKeys, isMac)}</kbd>
            </small>
          )}
        </a>
      </nav>
      <main className={isWideRoute(route) ? "content wide" : "content"}>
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
      {toast && <Toast toast={toast} onClose={closeToast} />}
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
  return (
    <section>
      <Header title="홈" />
      <h2>준비 상태</h2>
      <ReadinessList readiness={readiness} />

      <h2>설정</h2>
      <p>
        설정은 앱 안에 저장돼요. 단축키·장치·모델·언어는 <a href={hrefOf(ROUTES.settings)}>기본 설정</a>, 용어와 치환 규칙은{" "}
        <a href={hrefOf(ROUTES.dictionary)}>사전</a>에서 바꿔요. 화면이 없는 설정은{" "}
        <a href={hrefOf(ROUTES.transfer)}>가져오기·내보내기</a>에서 내보내 고친 뒤 가져와요. <code>talkloft settings</code> 로 바꿔도
        앱이 2초 안에 반영해요.
      </p>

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
