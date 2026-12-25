import {
  Button,
  Code,
  CodeBlock,
  Kbd,
  Sidebar as UiSidebar,
  SidebarFooter,
  SidebarHeader,
  SidebarItem,
  SidebarNav,
  SidebarSection,
  toast,
  UIScope,
} from "@develma/ui";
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
import { contentWidth, frameOf, navGroups, RELOAD_TOAST_MS, recordHotkey, reloadToast } from "./frame";
import { History } from "./History";
import { holdLeave, setLeaveGuard, undoStep } from "./leave";
import { Home } from "./Home";
import { hrefOf, parseRoute, readinessSummary, type Route, type Section, sectionOf } from "./logic";
import { Onboarding } from "./Onboarding";
import { Playground } from "./Playground";
import { Preferences } from "./Preferences";
import { Profiles } from "./Profiles";
import { Stats } from "./Stats";
import { isMac, useAttentionCount, useReadiness } from "./shared";
import { Transfer } from "./Transfer";
import { Diagnostics, Troubleshoot } from "./Troubleshoot";
import { Actions, Callout, Group, Header, NavCount, StatusDot, TOAST_COLOR } from "./uikit";
import { Icon } from "../Icon";

/** 옆 메뉴만 「좁게」다. 기본 크기의 창(820×620)에 메뉴와 준비 상태가 다 들어온다. */
const NAV_DENSITY = "compact";

/** 창이 좁으면(최소 560px) 옆 메뉴를 아이콘만 남긴다. */
function useNarrow(): boolean {
  const query = "(max-width: 640px)";
  const [narrow, setNarrow] = useState(() => typeof window !== "undefined" && window.matchMedia(query).matches);
  useEffect(() => {
    const media = window.matchMedia(query);
    const onChange = () => setNarrow(media.matches);
    media.addEventListener("change", onChange);
    return () => media.removeEventListener("change", onChange);
  }, []);
  return narrow;
}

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

/** 창 밖에서 온 `config-reloaded` 를 토스트로(`reloadToast`). 진단 줄이 없는 것만 `RELOAD_TOAST_MS` 뒤 닫힌다. */
function useReloadToast() {
  useEffect(() => {
    const off = events.configReloaded.listen((e) => {
      const next = reloadToast(e.payload);
      // 창 안의 쓰기는 지금 떠 있는 토스트를 건드리지 않는다.
      if (!next) return;
      toast(
        {
          id: "config-reloaded",
          title: next.text,
          description: next.details.length > 0 ? <span className="kit-details">{next.details.join("\n")}</span> : undefined,
          color: TOAST_COLOR[next.tone],
        },
        { timeout: next.sticky ? undefined : RELOAD_TOAST_MS },
      );
    });
    return () => void off.then((f) => f());
  }, []);
}

export function Settings() {
  // 화면 언어가 바뀌면 창 전체를 다시 그린다(D-70). 아래 화면과 순수 함수는 지금 언어의 사전을 읽는다.
  const text = useT();
  const route = useRoute();
  const readiness = useReadiness();
  const recordKeys = useRecordHotkey(route);
  useReloadToast();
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
        <CodeBlock>{startupError}</CodeBlock>
        <Actions>
          <Button onClick={() => void commands.restartApp()}>{text.frame.startupError.restart}</Button>
        </Actions>
      </main>
    );
  }

  // 설정 도우미는 내비를 숨긴 전용 틀이다(`frameOf`). 창 밖 변경 토스트는 여기서도 보인다.
  if (frameOf(route) === "wizard" && route.section === "onboarding") {
    return <Onboarding step={route.step} readiness={readiness} />;
  }

  return (
    <div className="shell">
      <UIScope density={NAV_DENSITY}>
        <Sidebar section={sectionOf(route)} readiness={readiness} attention={attention} recordKeys={recordKeys} />
      </UIScope>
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
  const narrow = useNarrow();
  const summary = readinessSummary(readiness);
  return (
    <UiSidebar className="kit-sidebar" isCollapsed={narrow}>
      <SidebarHeader>
        <span className="brand">
          <img className="brand-mark" src="/favicon.svg" alt={narrow ? "talkloft" : ""} />
          {!narrow && "talkloft"}
        </span>
      </SidebarHeader>
      <SidebarNav aria-label={text.navLabel}>
        {navGroups().map((group, i) => {
          const items = group.items.map((item) => (
            <SidebarItem key={item.section} href={item.href} icon={<Icon name={item.icon} />} isActive={item.section === section}>
              <span className="kit-nav-label">
                {item.label}
                {item.section === "history" && <NavCount count={attention} label={text.attention} />}
              </span>
            </SidebarItem>
          ));
          return group.title ? (
            <SidebarSection key={i} title={group.title}>
              {items}
            </SidebarSection>
          ) : (
            items
          );
        })}
      </SidebarNav>
      <SidebarFooter>
        <a className="kit-foot" href={hrefOf(ROUTES.home)}>
          <span className="kit-foot-state">
            <StatusDot tone={summary.tone} />
            <span className={narrow ? "visually-hidden" : undefined}>{summary.text}</span>
          </span>
          {recordKeys && !narrow && (
            <>
              <span className="visually-hidden">{text.record}</span>
              <Kbd>{keyLabel(recordKeys, isMac)}</Kbd>
            </>
          )}
        </a>
      </SidebarFooter>
    </UiSidebar>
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
  const reset = () => run(() => commands.resetSettings().then((r) => (r.status === "ok" ? null : [commandErrorText(r.error)])));
  const importFrom = (folder: boolean) =>
    run(() =>
      commands
        .importSettings(folder)
        .then((r) => (r.status === "error" ? [commandErrorText(r.error)] : (r.data?.messages ?? null))),
    );
  return (
    <main className="startup-error">
      <Header title={text.title}>{text.lede(info.label)}</Header>
      {info.messages.length > 0 && <CodeBlock>{info.messages.join("\n")}</CodeBlock>}
      <Group bare title={text.resetTitle}>
        <p className="kit-line">
          {text.resetBefore}
          <Code>{text.resetFileName}</Code>
          {text.resetMiddle}
          <Code>{text.resetCommand}</Code>
          {text.resetAfter}
        </p>
        <Actions>
          <Button disabled={busy} onClick={reset}>
            {text.reset}
          </Button>
        </Actions>
      </Group>
      <Group bare title={text.importTitle}>
        <p className="kit-line">
          {text.importBefore}
          <Code>config.yaml</Code>
          {text.importAfter}
        </p>
        <Actions>
          <Button disabled={busy} onClick={() => importFrom(false)}>
            {text.pickFile}
          </Button>
          <Button color="neutral" disabled={busy} onClick={() => importFrom(true)}>
            {text.pickFolder}
          </Button>
        </Actions>
        {error && (
          <Callout tone="error" live details={error}>
            {text.unchanged}
          </Callout>
        )}
      </Group>
      <Diagnostics />
    </main>
  );
}
