import { useCallback, useEffect, useRef, useState } from "react";
import { commands, events, type Readiness, ROUTES } from "../bindings";
import { commandErrorText, keyLabel } from "../format";
import { About } from "./About";
import { ApiKeys } from "./ApiKeys";
import { Relay } from "./Relay";
import { Sync } from "./Sync";
import { Dictionary } from "./Dictionary";
import { Editor } from "./Editor";
import { useT } from "../i18n/react";
import { contentWidth, frameOf, navGroups, RELOAD_TOAST_MS, recordHotkey, type ReloadToast, reloadToast } from "./frame";
import { History } from "./History";
import { holdLeave, setLeaveGuard, undoStep } from "./leave";
import { Home } from "./Home";
import { hrefOf, parseRoute, readinessSummary, type Route, type Section, sectionOf } from "./logic";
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
  // 화면 언어가 바뀌면 창 전체를 다시 그린다(D-70). 아래 화면과 순수 함수는 지금 언어의 사전을 읽는다.
  const text = useT();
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
        <Header title={text.frame.startupError.title}>{text.frame.startupError.lede}</Header>
        <pre className="error-text">{startupError}</pre>
        <div className="actions">
          <button type="button" onClick={() => void commands.restartApp()}>
            {text.frame.startupError.restart}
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

  return (
    <div className="shell">
      <Sidebar section={sectionOf(route)} readiness={readiness} attention={attention} recordKeys={recordKeys} />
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
        ) : route.section === "sync" ? (
          <Sync />
        ) : route.section === "relay" ? (
          <Relay />
        ) : route.section === "transfer" ? (
          <Transfer />
        ) : route.section === "about" ? (
          <About />
        ) : (
          <Home readiness={readiness} recordKeys={recordKeys} />
        )}
      </main>
      <Toast toast={toast} onClose={closeToast} />
    </div>
  );
}

/** 내비와 그 아래 준비 상태·녹음 단축키. 이름은 지금 화면 언어다. */
export function Sidebar({
  section,
  readiness,
  attention,
  recordKeys,
}: {
  section: Section;
  readiness: Readiness | null;
  attention: number | null;
  recordKeys: string | null;
}) {
  const text = useT().frame;
  const summary = readinessSummary(readiness);
  return (
    <nav className="sidebar" aria-label={text.navLabel}>
      <p className="brand">
        <span className="brand-mark">
          <Icon name="mic" />
        </span>
        talkloft
      </p>
      {navGroups().map((group, i) => (
        <div className="nav-group" key={i}>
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
                  {item.section === "history" && <NavCount count={attention} label={text.attention} />}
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
            {text.record} <kbd>{keyLabel(recordKeys, isMac)}</kbd>
          </small>
        )}
      </a>
    </nav>
  );
}

/**
 * 시작할 때 설정 DB를 읽지 못해 받아쓰기를 시작하지 않은 화면(config.md 「시작할 때 설정 DB를 읽지 못하면」). 사유의 종류와
 * 선택지 셋을 보인다. 앱이 스스로 초기화하지 않는다.
 */
function SettingsUnreadable({ info }: { info: Unreadable }) {
  const text = useT().frame.unreadable;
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
      <Header title={text.title}>{text.lede(info.label)}</Header>
      {info.messages.length > 0 && <pre className="error-text">{info.messages.join("\n")}</pre>}
      <h2>{text.resetTitle}</h2>
      <p>
        {text.resetBefore}
        <code>{text.resetFileName}</code>
        {text.resetMiddle}
        <code>{text.resetCommand}</code>
        {text.resetAfter}
      </p>
      <div className="actions">
        <button type="button" disabled={busy} onClick={reset}>
          {text.reset}
        </button>
      </div>
      <h2>{text.importTitle}</h2>
      <p>
        {text.importBefore}
        <code>config.yaml</code>
        {text.importAfter}
      </p>
      <div className="actions">
        <button type="button" disabled={busy} onClick={() => importFrom(false)}>
          {text.pickFile}
        </button>
        <button type="button" className="secondary" disabled={busy} onClick={() => importFrom(true)}>
          {text.pickFolder}
        </button>
      </div>
      {error && (
        <div className="callout tone-error" role="alert">
          <p>{text.unchanged}</p>
          <pre>{error.join("\n")}</pre>
        </div>
      )}
      <Diagnostics />
    </main>
  );
}
