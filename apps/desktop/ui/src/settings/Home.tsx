import { useCallback, useEffect, useState } from "react";
import { commands, events, type HistoryItem, type Readiness, ROUTES, type ScreenView } from "../bindings";
import { commandErrorText, keyLabel } from "../format";
import { recordHotkey } from "./frame";
import { homeSummaryLine, recentChip, recentMeta, relativeWhen, statusCard, todayCards } from "./homeLogic";
import { editRoute, fromResult, hrefOf, type Load, onboardingRoute } from "./logic";
import { Empty, ErrorState, go, Header, isMac, Loading, ReadinessList } from "./shared";
import { listenForStatsRefresh, type Summary } from "./statsLogic";
import { Group, Icon, StatusDot } from "./ui";

/** 홈에 보이는 최근 기록 수(D-68 「홈」). */
const RECENT_COUNT = 3;

/**
 * 홈(D-68 「홈」): 상태 카드, 오늘 요약, 최근 기록, 바로가기. 다른 화면의 위치를 설명하는 문단은 두지 않는다(내비가 한다).
 * 판단은 `homeLogic.ts`.
 */
export function Home({ readiness }: { readiness: Readiness | null }) {
  const screen = useScreenView();
  const today = useToday();
  const recent = useRecent();
  return (
    <section className="home">
      <Header title="홈" />
      <StatusCardView readiness={readiness} screen={screen} />

      <Group title="오늘" action={<MoreLink href={hrefOf(ROUTES.stats)}>통계 보기</MoreLink>}>
        {today.state === "loading" && <Loading label="오늘 기록을 세는 중이에요" />}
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

      <Group title="최근 기록" action={<MoreLink href={hrefOf(ROUTES.history)}>모두 보기</MoreLink>}>
        {recent.state === "loading" && <Loading label="기록을 읽는 중이에요" />}
        {recent.state === "error" && <ErrorState message={recent.message} />}
        {recent.state === "ready" && recent.data.length === 0 && (
          <Empty title="아직 기록이 없어요">
            <p>단축키를 누르고 말하면 여기에 남아요.</p>
          </Empty>
        )}
        {recent.state === "ready" && recent.data.length > 0 && (
          <ul className="home-recent">
            {recent.data.map((item) => (
              <RecentRow key={item.id} item={item} screen={screen} />
            ))}
          </ul>
        )}
      </Group>

      <section className="group-block">
        <div className="group-title">
          <h2>바로가기</h2>
        </div>
        <div className="home-shortcuts">
          <button
            type="button"
            className="secondary"
            onClick={() => void commands.restartOnboarding().then(() => go(onboardingRoute("intro")))}
          >
            <Icon name="spark" />
            설정 도우미 다시 실행
          </button>
          {/* 내보내기는 몫 고르기와 덮어쓰기 확인이 있는 「가져오기·내보내기」 화면에서 한다(작성자 판단). */}
          <a className="button-link" href={hrefOf(ROUTES.transfer)}>
            <Icon name="swap" />
            설정 내보내기
          </a>
        </div>
      </section>
    </section>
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
function StatusCardView({ readiness, screen }: { readiness: Readiness | null; screen: ScreenView | null }) {
  const card = statusCard(readiness);
  if (card.kind === "checking") {
    return (
      <div className="group home-status">
        <Loading label="준비 상태를 확인하는 중이에요" />
      </div>
    );
  }
  if (card.kind === "todos") {
    return (
      <div className="group home-status">
        <p className="home-status-chip tone-warn">
          <StatusDot tone="warn" />
          아직 받아쓸 수 없어요
        </p>
        <div className="actions">
          <button type="button" onClick={() => go(onboardingRoute(card.step))}>
            {card.text}
            <Icon name="chev" />
          </button>
        </div>
        {/* 단추는 짧은 이름만 싣는다. 받는 중 진행률·실패 까닭 같은 원문은 할 일마다 여기 있다. */}
        <ReadinessList readiness={readiness} />
      </div>
    );
  }
  const keys = screen ? recordHotkey(screen.hotkeys) : null;
  return (
    <div className="group home-status">
      <p className="home-status-chip tone-ok">
        <StatusDot tone="ok" />
        받아쓸 준비가 됐어요
      </p>
      {keys && (
        <p className="home-status-line">
          아무 앱에서나 <kbd className="big">{keyLabel(keys, isMac)}</kbd> 를 누르고 말하세요
        </p>
      )}
      {screen && <p className="home-status-summary">{homeSummaryLine(screen)}</p>}
    </div>
  );
}

/** 최근 기록 한 줄. 누르면 그 기록의 편집 화면. 받아쓴 내용은 글자로만 보이고 다른 속성에 싣지 않는다. */
function RecentRow({ item, screen }: { item: HistoryItem; screen: ScreenView | null }) {
  const chip = recentChip(item.status);
  const meta = recentMeta(item, screen?.profiles.profiles ?? []);
  return (
    <li>
      <a href={hrefOf(editRoute(item.id, "history_edit"))}>
        <time className="home-recent-when">{relativeWhen(item.created_at_ms, Date.now())}</time>
        <span className="home-recent-main">
          <span className={item.text ? "home-recent-text" : "home-recent-text none"}>
            {item.text ?? "받아쓴 내용이 없어요"}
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

/** 요약 줄·녹음 키·프로필 이름이 읽는 화면 값. 창 안·밖에서 설정이 바뀌면 다시 읽는다. */
function useScreenView(): ScreenView | null {
  const [screen, setScreen] = useState<ScreenView | null>(null);
  const read = useCallback(() => {
    void commands.settingsScreen().then((r) => {
      if (r.status === "ok") setScreen(r.data);
    });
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
