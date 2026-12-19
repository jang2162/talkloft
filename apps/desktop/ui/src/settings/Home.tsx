import { useCallback, useEffect, useState } from "react";
import { commands, events, type HistoryItem, type Readiness, ROUTES, type ScreenView } from "../bindings";
import { t } from "../i18n/index.ts";
import { appNameMap, commandErrorText, keyLabel } from "../format";
import { homeSummaryLine, recentChip, recentMeta, relativeWhen, statusCard, todayCards, uiLanguageOptions } from "./homeLogic";
import { editRoute, fromResult, hrefOf, type Load, onboardingRoute } from "./logic";
import { Empty, ErrorState, go, Header, isMac, Loading, ReadinessList } from "./shared";
import { listenForStatsRefresh, type Summary } from "./statsLogic";
import { Group, Icon, Row, Split, StatusDot } from "./ui";
import { type SaveResult, useRowResults } from "./useScreen";
import { useUpdateView } from "./About";
import { homeUpdateNotice } from "./updateLogic";

/** 홈에 보이는 최근 기록 수(D-68 「홈」). */
const RECENT_COUNT = 3;

/**
 * 홈(D-68 「홈」): 상태 카드, 오늘 요약, 최근 기록, 바로가기. 다른 화면의 위치를 설명하는 문단은 두지 않는다(내비가 한다).
 * 판단은 `homeLogic.ts`.
 */
export function Home({ readiness, recordKeys }: { readiness: Readiness | null; recordKeys: string | null }) {
  const screen = useScreenView();
  const appNames = useAppNames();
  const now = useMinuteClock();
  const today = useToday();
  const recent = useRecent();
  const view = screen.state === "ready" ? screen.data : null;
  const text = t().home;
  return (
    <section className="home">
      <Header title={text.title} />
      <StatusCardView readiness={readiness} screen={screen} recordKeys={recordKeys} />
      <UpdateNotice />

      <Group title={text.today} action={<MoreLink href={hrefOf(ROUTES.stats)}>{text.seeStats}</MoreLink>}>
        {today.state === "loading" && <Loading label={text.countingToday} />}
        {today.state === "error" && <ErrorState message={today.message} />}
        {today.state === "ready" && (
          <div className="home-today">
            {todayCards(today.data).map((card) => (
              <div className="home-stat" key={card.label}>
                <small>{card.label}</small>
                <span className="home-stat-value">
                  {card.value}
                  <span className="home-stat-unit">{card.unit}</span>
                </span>
              </div>
            ))}
          </div>
        )}
      </Group>

      <Group title={text.recent} action={<MoreLink href={hrefOf(ROUTES.history)}>{text.seeAll}</MoreLink>}>
        {recent.state === "loading" && <Loading label={text.readingHistory} />}
        {recent.state === "error" && <ErrorState message={recent.message} />}
        {recent.state === "ready" && recent.data.length === 0 && (
          <Empty title={text.noHistory}>
            <p>{text.noHistoryHint}</p>
          </Empty>
        )}
        {recent.state === "ready" && recent.data.length > 0 && (
          <ul className="home-recent">
            {recent.data.map((item) => (
              <RecentRow key={item.id} item={item} screen={view} appNames={appNames} now={now} />
            ))}
          </ul>
        )}
      </Group>

      <Group title={text.shortcuts} bare>
        <div className="home-shortcuts">
          <button
            type="button"
            className="secondary"
            onClick={() => void commands.restartOnboarding().then(() => go(onboardingRoute("intro")))}
          >
            <Icon name="spark" />
            {text.rerunWizard}
          </button>
          {/* 내보내기는 몫 고르기와 덮어쓰기 확인이 있는 「가져오기·내보내기」 화면에서 한다(작성자 판단). 줄임표는 다음
              화면이 있다는 표시다. */}
          <a className="button-link" href={hrefOf(ROUTES.transfer)}>
            <Icon name="swap" />
            {text.exportSettings}
          </a>
        </div>
      </Group>

      {view && (
        <UiLanguageGroup
          view={view}
          save={(language) =>
            commands.saveSetting({ kind: "set_ui_language", language }).then((r) => (r.status === "ok" ? r.data : r))
          }
        />
      )}
    </section>
  );
}

/**
 * 「화면 언어」(D-70 「언어 고르기」). 홈 아래쪽 묶음에 둔다 — 기본 설정 「입력」의 받아쓰기 언어와 붙어 있으면 둘을 헷갈린다.
 * 고르면 바로 저장하고, 셸이 언어를 다시 정해 열린 창에 알린다(다시 시작하지 않는다).
 */
export function UiLanguageGroup({
  view,
  save,
}: {
  view: Pick<ScreenView, "ui_language">;
  save: (language: string) => Promise<SaveResult>;
}) {
  const results = useRowResults();
  const text = t().home;
  const pick = (language: string) => void save(language).then((r) => results.set("ui_language", r));
  return (
    <Group title={text.display}>
      <Row
        label={text.uiLanguage}
        hint={text.uiLanguageHint}
        saved={results.saved("ui_language")}
        note={results.note("ui_language")}
      >
        <Split label={text.uiLanguage} options={uiLanguageOptions()} value={view.ui_language.value as "system"} onChange={pick} />
      </Row>
    </Group>
  );
}

function MoreLink({ href, children }: { href: string; children: string }) {
  return (
    <a className="home-more" href={href}>
      {children}
      <Icon name="chev" />
    </a>
  );
}

/** 맨 위 상태 카드. 준비됐으면 녹음 단축키를 크게와 요약 줄, 아니면 남은 할 일 단추(누르면 첫 할 일의 안내 단계). */
function StatusCardView({
  readiness,
  screen,
  recordKeys,
}: {
  readiness: Readiness | null;
  screen: Load<ScreenView>;
  recordKeys: string | null;
}) {
  const card = statusCard(readiness);
  if (card.kind === "checking") {
    return (
      <div className="group home-status">
        <Loading label={t().common.readinessChecking} />
      </div>
    );
  }
  if (card.kind === "todos") {
    return (
      <div className="group home-status">
        <p className="home-status-chip tone-warn">
          <StatusDot tone="warn" />
          {t().home.notReady}
        </p>
        <div className="actions">
          <button type="button" onClick={() => go(card.route ?? onboardingRoute(card.step))}>
            {card.text}
            <Icon name="chev" />
          </button>
        </div>
        {/* 단추는 짧은 이름만 싣는다. 받는 중 진행률·실패 까닭 같은 원문은 할 일마다 여기 있다. */}
        <ReadinessList readiness={readiness} />
      </div>
    );
  }
  // 녹음 키는 내비 아래와 같은 값을 `Settings` 에서 받는다(같은 화면 값 읽기를 둘로 두지 않는다).
  const text = t().home;
  return (
    <div className="group home-status">
      <p className="home-status-chip tone-ok">
        <StatusDot tone="ok" />
        {text.ready}
      </p>
      {recordKeys && (
        <p className="home-status-line">
          {text.pressBefore}
          <kbd className="big">{keyLabel(recordKeys, isMac)}</kbd>
          {text.pressAfter}
        </p>
      )}
      {screen.state === "ready" && <p className="home-status-summary">{homeSummaryLine(screen.data)}</p>}
      {screen.state === "error" && (
        <p className="home-status-summary tone-text tone-error" role="alert">
          {text.summaryUnreadable(screen.message)}
        </p>
      )}
    </div>
  );
}

/** 최근 기록 한 줄. 누르면 그 기록의 편집 화면. 받아쓴 내용은 글자로만 보이고 다른 속성에 싣지 않는다. */
function RecentRow({
  item,
  screen,
  appNames,
  now,
}: {
  item: HistoryItem;
  screen: ScreenView | null;
  appNames: ReadonlyMap<string, string>;
  now: number;
}) {
  const chip = recentChip(item.status);
  const meta = recentMeta(item, screen?.profiles.profiles ?? [], appNames);
  return (
    <li>
      <a href={hrefOf(editRoute(item.id, "history_edit"))}>
        <time
          className="home-recent-when"
          dateTime={item.created_at_ms == null ? undefined : new Date(item.created_at_ms).toISOString()}
        >
          {relativeWhen(item.created_at_ms, now)}
        </time>
        <span className="home-recent-main">
          <span className={item.text ? "home-recent-text" : "home-recent-text none"}>
            {item.text ?? t().home.noText}
          </span>
          {meta && <small>{meta}</small>}
        </span>
        {chip ? (
          <span className={`home-chip tone-${chip.tone}`}>
            <Icon name={chip.icon} />
            {chip.label}
          </span>
        ) : (
          <Icon name="chev" className="home-recent-chev" />
        )}
      </a>
    </li>
  );
}

/** 요약 줄·프로필 이름이 읽는 화면 값. 창 안·밖에서 설정이 바뀌면 다시 읽는다. */
function useScreenView(): Load<ScreenView> {
  const [screen, setScreen] = useState<Load<ScreenView>>({ state: "loading" });
  const read = useCallback(() => {
    void commands.settingsScreen().then((r) => setScreen(fromResult(r)));
  }, []);
  useEffect(() => {
    read();
    const off = events.configReloaded.listen(read);
    return () => void off.then((f) => f());
  }, [read]);
  return screen;
}

/** 오늘의 통계 보고서 요약. 통계 화면과 같이 받아쓰기가 끝났을 때와 설정이 바뀌었을 때(`stats.typing_cpm`) 다시 읽는다. */
function useToday(): Load<Summary> {
  const [load, setLoad] = useState<Load<Summary>>({ state: "loading" });
  const read = useCallback(() => {
    void commands.statsReport({ kind: "today" }, null, null).then((r) => {
      if (r.status === "error") return setLoad({ state: "error", message: commandErrorText(r.error) });
      setLoad({ state: "ready", data: (JSON.parse(r.data) as { summary: Summary }).summary });
    });
  }, []);
  useEffect(() => {
    read();
    return listenForStatsRefresh(events, read);
  }, [read]);
  return load;
}

function useRecent(): Load<HistoryItem[]> {
  const [load, setLoad] = useState<Load<HistoryItem[]>>({ state: "loading" });
  const read = useCallback(() => {
    void commands.recentHistory(RECENT_COUNT).then((r) => setLoad(fromResult(r)));
  }, []);
  useEffect(() => {
    read();
    const off = events.dictationFinished.listen(read);
    return () => void off.then((f) => f());
  }, [read]);
  return load;
}

/** 최근 기록의 앱 표시 이름(번들 id → 이름). 못 읽으면 빈 목록이라 번들 id 그대로 보인다. */
function useAppNames(): ReadonlyMap<string, string> {
  const [names, setNames] = useState<ReadonlyMap<string, string>>(() => new Map());
  useEffect(() => {
    void commands.installedApps().then((r) => {
      if (r.status === "ok") setNames(appNameMap(r.data));
    });
  }, []);
  return names;
}

/** 「방금」·「N분 전」이 창을 열어 둔 동안 낡지 않게 1분마다 지금 시각을 새로 준다. */
function useMinuteClock(): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 60_000);
    return () => window.clearInterval(timer);
  }, []);
  return now;
}

/** 받아 둔 새 판과 설치하지 못한 새 판 알림(distribution.md 「자동 업데이트」). 재시작은 「정보」에서 — 거기서 바쁜 동안은 묻지 않는다. */
function UpdateNotice() {
  const [view] = useUpdateView();
  const notice = homeUpdateNotice(view);
  if (!notice) return null;
  return (
    <p className={`callout tone-${notice.tone}`} role="status">
      {notice.text}{" "}
      <a href={hrefOf(ROUTES.about)}>{t().home.updateOpen}</a>
    </p>
  );
}
