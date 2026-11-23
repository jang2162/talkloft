import { useCallback, useEffect, useRef, useState } from "react";
import { commands, events, ROUTES } from "../bindings";
import { commandErrorText, keyLabel } from "../format";
import { ApiKeys } from "./ApiKeys";
import { Dictionary } from "./Dictionary";
import { Editor } from "./Editor";
import { contentWidth, frameOf, NAV_GROUPS, RELOAD_TOAST_MS, recordHotkey, type ReloadToast, reloadToast } from "./frame";
import { History } from "./History";
import { holdLeave, setLeaveGuard, undoStep } from "./leave";
import { Home } from "./Home";
import { hrefOf, parseRoute, readinessSummary, type Route, sectionOf } from "./logic";
import { Onboarding } from "./Onboarding";
import { Playground } from "./Playground";
import { Preferences } from "./Preferences";
import { Profiles } from "./Profiles";
import { Stats } from "./Stats";
import { Header, isMac, useAttentionCount, useReadiness } from "./shared";
import { Transfer } from "./Transfer";
import { Diagnostics, Troubleshoot } from "./Troubleshoot";
import { Icon, NavCount, StatusDot, Toast } from "./ui";

type Unreadable = NonNullable<Awaited<ReturnType<typeof commands.settingsUnreadable>>>;

/**
 * 설정 창 경로. src-tauri `events::route` 와 같은 모양이다. 떠나기 전에 물을 화면(`leave.ts`)이 이동을 멈추면 주소를 되돌리고
 * 그 화면이 묻는다 — 버리기로 하면 그 화면이 이동을 잇는다.
 */
function useRoute(): Route {
  const [route, setRoute] = useState(() => parseRoute(window.location.hash));
  const current = useRef(window.location.hash);
  // 지금 기록 항목의 순번(`undoStep`). 처음 항목에 0 을 찍는다.
  const index = useRef(0);
  useEffect(() => {
    const idxOf = (state: unknown): number | null => {
      const idx = (state as { idx?: unknown } | null)?.idx;
      return typeof idx === "number" ? idx : null;
    };
    const first = idxOf(window.history.state);
    if (first == null) window.history.replaceState({ idx: 0 }, "");
    index.current = first ?? 0;
    const onHash = () => {
      const target = window.location.hash;
      const targetIdx = idxOf(window.history.state);
      const go = () => {
        setLeaveGuard(null);
        window.location.hash = target;
      };
      if (target !== current.current && holdLeave(target, go)) {
        // 주소를 덮어쓰지 않고 기록에서 한 칸 되돌린다 — 같은 주소가 기록에 두 번 남지 않는다(S5). 되돌아온 항목의
        // `hashchange` 는 지금 주소와 같아 그대로 지난다.
        window.history.go(undoStep(index.current, targetIdx));
        return;
      }
      if (targetIdx == null) window.history.replaceState({ idx: index.current + 1 }, "");
      index.current = targetIdx ?? index.current + 1;
      current.current = target;
      setRoute(parseRoute(target));
    };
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
 * 내비 아래에 늘 보일 녹음 단축키. 화면 값(`settings_screen`)에서 읽고, 설정이 바뀔 때마다(`config-reloaded` 는 창 안의
 * 쓰기에도 온다) 절을 옮길 때 다시 읽는다.
 */
function useRecordHotkey(route: Route): string | null {
  const [keys, setKeys] = useState<string | null>(null);
  const read = useCallback(() => {
    void commands.settingsScreen().then((r) => {
      if (r.status === "ok") setKeys(recordHotkey(r.data.hotkeys));
    });
  }, []);
  useEffect(() => {
    const off = events.configReloaded.listen(read);
    return () => void off.then((f) => f());
  }, [read]);
  useEffect(read, [read, route.section]);
  return keys;
}

/** 창 밖에서 온 `config-reloaded` 를 창 아래 토스트로(`reloadToast`). 진단 줄이 없는 것만 `RELOAD_TOAST_MS` 뒤 닫힌다. */
function useReloadToast(): [ReloadToast | null, () => void] {
  const [toast, setToast] = useState<ReloadToast | null>(null);
  useEffect(() => {
    // 창 안의 쓰기는 지금 떠 있는 토스트를 건드리지 않는다(`null` 로 덮어 닫지 않게).
    const off = events.configReloaded.listen((e) => {
      const next = reloadToast(e.payload);
      if (next) setToast(next);
    });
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
  const attention = useAttentionCount(route.section);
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

  // 설정 도우미는 내비를 숨긴 전용 틀이다(`frameOf`). 창 밖 변경 토스트는 여기서도 보인다.
  if (frameOf(route) === "wizard" && route.section === "onboarding") {
    return (
      <>
        <Onboarding step={route.step} readiness={readiness} />
        <Toast toast={toast} onClose={closeToast} />
      </>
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
                    {item.section === "history" && <NavCount count={attention} label="주의 필요" />}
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
      <main className={`content content-${contentWidth(route)}`}>
        {route.section === "history" ? (
          // 통계에서 다른 앱·프로필로 넘어오면 머리의 거르기를 새로 잡는다.
          <History key={JSON.stringify(route.filter ?? null)} filter={route.filter} attention={attention} />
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
        ) : route.section === "playground" ? (
          <Playground />
        ) : route.section === "profiles" ? (
          <Profiles />
        ) : route.section === "api_keys" ? (
          <ApiKeys />
        ) : route.section === "transfer" ? (
          <Transfer />
        ) : (
          <Home readiness={readiness} recordKeys={recordKeys} />
        )}
      </main>
      <Toast toast={toast} onClose={closeToast} />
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
