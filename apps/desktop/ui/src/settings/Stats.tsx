import {
  Button,
  Card,
  CardBody,
  Cell,
  Code,
  Column,
  Heading,
  IconButton as UiIconButton,
  Link,
  NativeSelect,
  Popover,
  PopoverContent,
  PopoverTrigger,
  Row as TableRow,
  Stat,
  Table,
  TableBody,
  TableHeader,
  Text,
  TextInput,
} from "@develma/ui";
import { type ReactNode, type RefObject, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { commands, events, ROUTES, type StatsRange } from "../bindings";
import { appLabel, appNameMap, commandErrorText } from "../format";
import { formatNumber, t } from "../i18n/index.ts";
import { profileName } from "../i18n/profileName.ts";
import { historyRowRoute, statsToHistoryRoute } from "./historyLogic";
import { hrefOf } from "./logic";
import {
  afterTypingSave,
  barsDescription,
  type Day,
  deltaText,
  durationText,
  heatDescription,
  heatGrid,
  latestOnly,
  listenForStatsRefresh,
  lineDescription,
  lineFrame,
  linePath,
  linePoints,
  MARK_R,
  moneyText,
  msText,
  niceTicks,
  percentText,
  previousLabel,
  profileColor,
  qualityTiles,
  rateTicks,
  rangeChoices,
  type RangeChoice,
  rangeOf,
  singleCurrency,
  speedLabel,
  stackedBars,
  type StatsReport,
  toneCommand,
  toneHints,
  typingHint,
  typingSubmit,
  unmeasuredNote,
  weekdays,
} from "./statsLogic";
import { Icon } from "../Icon";
import { Badge, Callout, CommitInput, Empty, ErrorState, Group, Header, Hint, IconButton, Loading, Row, Rows, Split } from "./uikit";
import { useRowResults, useScreen } from "./useScreen";

const tx = () => t().stats;

type Load = { state: "loading" } | { state: "error"; message: string } | { state: "ready"; report: StatsReport };

/** 앱·프로필의 표시 이름. 못 읽으면 id 그대로다. */
type Names = { app: (id: string | null) => string; profile: (id: string | null) => string };

/**
 * 「통계」(stats-dashboard.md 「화면」, D-18·D-68): 창 폭 대시보드. 머리 오른쪽의 기간·프로필·앱으로 그 범위의 보고서를
 * 읽는다. 보고서는 `talkloft stats --json`·MCP `get_stats` 와 같은 값이다. 모든 수치는 이 기기의 기록에서 계산하고 밖으로
 * 보내지 않는다.
 */
export function Stats() {
  const [choice, setChoice] = useState<RangeChoice>("30d");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [profile, setProfile] = useState("");
  const [app, setApp] = useState("");
  const [load, setLoad] = useState<Load>({ state: "loading" });
  // 필터 목록은 필터 없이 읽은 보고서의 프로필·앱으로 만든다(필터를 걸어도 목록이 줄지 않게).
  const [options, setOptions] = useState<{ profiles: (string | null)[]; apps: (string | null)[] }>({
    profiles: [],
    apps: [],
  });
  const names = useNames();
  const range = rangeOf(choice, from, to);
  // 범위는 매번 새 객체라 값으로 비교한다.
  const rangeKey = range ? JSON.stringify(range) : null;
  const requests = useRef(latestOnly());

  const read = useCallback(() => {
    if (!rangeKey) return;
    const ticket = requests.current.next();
    setLoad({ state: "loading" });
    void commands.statsReport(JSON.parse(rangeKey) as StatsRange, profile || null, app || null).then((r) => {
      // 범위를 빠르게 바꾸면 옛 응답이 늦게 올 수 있다. 가장 최근 요청의 응답만 반영한다.
      if (!requests.current.isLatest(ticket)) return;
      if (r.status === "error") {
        setLoad({ state: "error", message: commandErrorText(r.error) });
        return;
      }
      const report = JSON.parse(r.data) as StatsReport;
      setLoad({ state: "ready", report });
      if (!profile && !app) {
        setOptions({
          profiles: report.pattern.profiles.map((p) => p.key),
          apps: report.pattern.apps.map((a) => a.key),
        });
      }
    });
  }, [rangeKey, profile, app]);
  // 저장 결과를 받을 때는 지금 범위·필터의 `read` 를 부른다. 저장 중에 기간을 바꾸면 저장을 시작한 렌더의 `read`(옛
  // 범위)가 가장 최근 요청이 되어 옛 기간 보고서가 새 기간 위에 뜬다.
  const readRef = useRef(read);
  readRef.current = read;

  useEffect(() => {
    read();
    // 받아쓰기가 끝났을 때와 설정이 바뀌었을 때(가져오기·CLI 로 바꾼 `stats.*` 포함) 다시 읽는다.
    return listenForStatsRefresh(events, read);
  }, [read]);

  return (
    <section className="stats">
      <Header title={tx().title} />
      <div className="kit-filters" role="group" aria-label={tx().tools}>
        <Split label={tx().period} value={choice} onChange={setChoice} options={rangeChoices()} />
        <NativeSelect aria-label={tx().profile} value={profile} onChange={(e) => setProfile(e.target.value)}>
          <option value="">{tx().anyProfile}</option>
          {options.profiles
            .filter((p): p is string => p != null)
            .map((p) => (
              <option key={p} value={p}>
                {names.profile(p)}
              </option>
            ))}
        </NativeSelect>
        <NativeSelect aria-label={tx().app} value={app} onChange={(e) => setApp(e.target.value)}>
          <option value="">{tx().anyApp}</option>
          {options.apps
            .filter((a): a is string => a != null)
            .map((a) => (
              <option key={a} value={a}>
                {names.app(a)}
              </option>
            ))}
        </NativeSelect>
      </div>
      {choice === "custom" && (
        <div className="kit-filters date-range">
          <TextInput type="date" aria-label={tx().from} value={from} onChange={(e) => setFrom(e.target.value)} />
          ~
          <TextInput type="date" aria-label={tx().to} value={to} onChange={(e) => setTo(e.target.value)} />
        </div>
      )}

      {!range && <Callout tone="info">{tx().pickRange}</Callout>}
      {range && load.state === "loading" && <Loading label={tx().loading} />}
      {range && load.state === "error" && <ErrorState message={load.message} onRetry={read} />}
      {range && load.state === "ready" && (
        <Report
          report={load.report}
          choice={choice}
          names={names}
          historyLink={statsToHistoryRoute(profile, app)}
          onTypingSaved={() => readRef.current()}
        />
      )}
    </section>
  );
}

function Report({
  report,
  choice,
  names,
  historyLink,
  onTypingSaved,
}: {
  report: StatsReport;
  choice: RangeChoice;
  names: Names;
  historyLink: string;
  onTypingSaved: () => void;
}) {
  const s = report.summary;
  const p = report.previous?.summary;
  if (report.stability.utterances === 0) {
    return (
<Empty title={tx().emptyTitle}>{tx().emptyBody}</Empty>
    );
  }
  const profiles = Array.from(new Set(report.daily.flatMap((d) => d.by_profile.map((x) => x.profile_id))));
  return (
    <>
      <div className="kpis">
        <Kpi
          label={tx().kpi.dictations}
          value={formatNumber(s.dictations)}
          unit={tx().kpi.dictationsUnit(s.dictations)}
          delta={deltaText(s.dictations, p?.dictations, (n) => tx().kpi.dictationsDelta(formatNumber(n)))}
        />
        <Kpi
          label={tx().kpi.chars}
          value={formatNumber(s.chars)}
          unit={tx().kpi.charsUnit(s.chars)}
          delta={deltaText(s.chars, p?.chars, (n) => tx().kpi.charsDelta(formatNumber(n)))}
        />
        <SavedKpi report={report} previous={p?.saved_ms} onSaved={onTypingSaved} />
        <Kpi
          label={tx().kpi.cost}
          value={report.settings.priced_providers.length === 0 ? tx().kpi.noPrice : moneyText(s.cost)}
          delta={(() => {
            const now = singleCurrency(s.cost);
            const before = p ? singleCurrency(p.cost) : null;
            // 비용은 줄어드는 쪽이 좋은 변화다.
            return now != null && before != null ? deltaText(now, before, (n) => n.toFixed(4), "down") : null;
          })()}
        />
      </div>
      {p && previousLabel(choice) && <Hint>{previousLabel(choice)}</Hint>}

      <div className="stats-charts">
        <ChartCard title={tx().charts.daily} hint={tx().charts.dailyHint}>
          <DailyBars days={report.daily} profiles={profiles} names={names} />
        </ChartCard>
        <ChartCard title={tx().charts.speed} hint={tx().charts.speedHint}>
          <SpeedLines report={report} />
        </ChartCard>
      </div>

      <Group title={tx().charts.hours}>
        <div className="chart-body">
          <Heatmap cells={report.pattern.heatmap} />
        </div>
      </Group>

      <Group
        title={tx().quality.title}
        bare
        action={
          <Link href={hrefOf(historyLink)}>
            {tx().quality.seeHistory}
          </Link>
        }
      >
        <div className="quality-tiles">
          {qualityTiles(report).map((tile) => (
            <Card key={tile.key} title={tile.title}>
              <CardBody>
                <Stat
                  size="sm"
                  label={
                    <span className={tile.warn ? "kpi-label quality-warn" : "kpi-label"}>
                      {tile.warn && <Icon name="alert" />}
                      {tile.label}
                    </span>
                  }
                  value={tile.value}
                >
                  {tile.detail}
                </Stat>
              </CardBody>
            </Card>
          ))}
        </div>
        <Card>
          <CardBody>
            <Lines
              title={tx().quality.rates}
            days={report.daily}
            series={[
              { label: tx().quality.rateCorrected, values: report.daily.map((d) => d.correction_rate), color: "var(--chart-1)" },
              { label: tx().quality.rateTone, values: report.daily.map((d) => d.tone_change_rate), color: "var(--chart-3)" },
              { label: tx().quality.rateFallback, values: report.daily.map((d) => d.fallback_rate), color: "var(--chart-4)" },
            ]}
            axisOf={rateTicks}
            format={(v) => percentText(v)}
            tick={(v) => `${Math.round(v * 100)}%`}
          />
          </CardBody>
        </Card>
        <ToneHints report={report} names={names} />
      </Group>

      <Group title={tx().table.title} hint={tx().table.hint} bare>
        <Table aria-label={tx().table.title}>
          <TableHeader>
            <Column isRowHeader>{tx().table.app}</Column>
            <Column>{tx().table.profile}</Column>
            <Column align="end">{tx().table.count}</Column>
            <Column align="end">{tx().table.chars}</Column>
            <Column align="end">{tx().table.corrected}</Column>
            <Column align="end">{tx().table.latency}</Column>
          </TableHeader>
          <TableBody>
            {report.by_app_profile.map((row) => (
              <TableRow key={`${row.app_id}/${row.profile_id}`} id={`${row.app_id}/${row.profile_id}`}>
                <Cell nowrap>
                  <Link href={hrefOf(historyRowRoute(row.app_id, row.profile_id))}>{names.app(row.app_id)}</Link>
                </Cell>
                <Cell nowrap>{names.profile(row.profile_id)}</Cell>
                <Cell align="end">{formatNumber(row.dictations)}</Cell>
                <Cell align="end">{formatNumber(row.chars)}</Cell>
                <Cell align="end">{percentText(row.correction_rate)}</Cell>
                <Cell align="end">{msText(row.latency_avg_ms)}</Cell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </Group>

      <Group title={tx().cost.title} bare>
        {report.cost.providers.length === 0 ? (
          <Hint>{tx().cost.none}</Hint>
        ) : (
          <Table aria-label={tx().cost.title}>
            <TableHeader>
              <Column isRowHeader>{tx().cost.provider}</Column>
              <Column>{tx().cost.model}</Column>
              <Column align="end">{tx().cost.input}</Column>
              <Column align="end">{tx().cost.output}</Column>
              <Column align="end">{tx().cost.cost}</Column>
            </TableHeader>
            <TableBody>
              {report.cost.providers.map((c) => (
                <TableRow key={`${c.provider}/${c.model}`} id={`${c.provider}/${c.model}`}>
                  <Cell nowrap>{c.provider}</Cell>
                  <Cell nowrap>{c.model ?? "–"}</Cell>
                  <Cell align="end">{formatNumber(c.input_tokens)}</Cell>
                  <Cell align="end">{formatNumber(c.output_tokens)}</Cell>
                  <Cell align="end" nowrap>
                    {c.cost == null ? <Badge tone="info">{tx().cost.noPrice}</Badge> : moneyText([{ currency: c.currency, amount: c.cost }])}
                    {c.missing_tokens > 0 && <Hint>{tx().cost.missingTokens(c.missing_tokens).trim()}</Hint>}
                  </Cell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}
      </Group>
      <Hint>
        {tx().cost.pricesBefore}
        <Link href={hrefOf(ROUTES.transfer)}>{tx().cost.pricesLink}</Link>
        {tx().cost.pricesMiddle}
        <Code size="sm">stats.prices</Code>
        {tx().cost.pricesKeysBefore}
        <Code size="sm">input_per_mtok</Code>
        {tx().cost.pricesKeysJoin}
        <Code size="sm">output_per_mtok</Code>
        {tx().cost.pricesKeysAfter}
      </Hint>

      <Hint>{tx().timezone(report.period.timezone)}</Hint>
    </>
  );
}

function Kpi({
  label,
  value,
  unit,
  delta,
  info,
  below,
}: {
  label: ReactNode;
  value: string;
  unit?: string;
  delta: ReturnType<typeof deltaText>;
  info?: ReactNode;
  below?: ReactNode;
}) {
  return (
    <Card className="kpi">
      <CardBody>
        <Stat
          label={
            <span className="kpi-label">
              {label}
              {info}
            </span>
          }
          value={
            <>
              {value}
              {unit && (
                <Text size="sm" color="muted" weight="regular">
                  {unit}
                </Text>
              )}
            </>
          }
          change={delta?.text}
          trendColor={delta?.tone === "ok" ? "success" : delta?.tone === "warn" ? "warn" : "default"}
        />
        {below}
      </CardBody>
    </Card>
  );
}

/**
 * 「절약한 시간」 카드. 정보 단추 안에 계산식·항목별 값과 「내 타이핑 속도」 칸(stats-dashboard.md 「화면」)이 있다. 속도를
 * 정한 적이 없으면(기본값) 카드에 「타이핑 속도 재기」를 띄우고, 누르면 그 칸을 연다.
 */
function SavedKpi({ report, previous, onSaved }: { report: StatsReport; previous: number | undefined; onSaved: () => void }) {
  const screen = useScreen();
  const [open, setOpen] = useState(false);
  const s = report.saved;
  const typing = screen.load.state === "ready" ? screen.load.data.typing_cpm : null;

  const openTyping = () => {
    setOpen(true);
    window.setTimeout(() => document.getElementById("typing-cpm")?.focus(), 0);
  };

  return (
    <Kpi
      label={tx().kpi.saved}
      value={durationText(report.summary.saved_ms)}
      delta={deltaText(report.summary.saved_ms, previous, durationText)}
      info={
        <Popover isOpen={open} onOpenChange={setOpen}>
          <PopoverTrigger>
            <UiIconButton size="sm" icon={<Icon name="info" />} label={tx().kpi.savedInfo} />
          </PopoverTrigger>
          <PopoverContent aria-label={tx().kpi.saved} className="kpi-pop">
            <div className="kit-group-head">
              <Heading level={2} size="title">
                {tx().kpi.savedTitle}
              </Heading>
              <IconButton icon="x" label={tx().kpi.close} onClick={() => setOpen(false)} />
            </div>
            <SavedBreakdown saved={s} />
            {typing && <TypingSpeedRow typing={typing} save={screen.save} onSaved={onSaved} />}
          </PopoverContent>
        </Popover>
      }
      below={
        typing && typingHint(typing.origin) ? (
          <Button size="sm" buttonStyle="plain" className="kpi-action" onClick={openTyping}>
            {tx().kpi.measureTyping}
          </Button>
        ) : null
      }
    />
  );
}

/** 절약한 시간 팝오버의 식과 항목별 값. 재는 값이 없어 뺀 받은 기록이 있으면 식 아래에 그 수를 한 줄로 적는다(D-82). */
export function SavedBreakdown({ saved: s }: { saved: StatsReport["saved"] }) {
  const note = unmeasuredNote(s.unmeasured);
  return (
    <>
      <Hint>{tx().kpi.formula(s.formula)}</Hint>
      {note && <Hint>{note}</Hint>}
      <dl className="saved-items">
        <dt>{tx().kpi.typed}</dt>
        <dd>{durationText(s.typing_ms)}</dd>
        <dt>{tx().kpi.spoken}</dt>
        <dd>− {durationText(s.spoken_ms)}</dd>
        <dt>{tx().kpi.wait}</dt>
        <dd>− {durationText(s.wait_ms)}</dd>
        <dt>{tx().kpi.preview}</dt>
        <dd>− {durationText(s.preview_ms)}</dd>
        <dt>{tx().kpi.savedRow}</dt>
        <dd>
          <b>{durationText(s.saved_ms)}</b>
        </dd>
      </dl>
    </>
  );
}

/**
 * 「내 타이핑 속도」 칸(`stats.typing_cpm`). Enter·칸을 떠날 때 값을 바꿨을 때만 저장한다(config.md 「설정 화면: 통계의 타이핑
 * 속도」). 저장하거나 되돌리면 `onSaved` 로 보고서를 다시 읽어 절약 시간을 새 속도로 바꾼다.
 */
function TypingSpeedRow({
  typing,
  save,
  onSaved,
}: {
  typing: { value: number; origin: "default" | "stored" };
  save: ReturnType<typeof useScreen>["save"];
  onSaved: () => void;
}) {
  const results = useRowResults();
  const [invalid, setInvalid] = useState<string | null>(null);
  const commit = (draft: string) => {
    const next = typingSubmit(draft, typing.value);
    if (next.kind === "invalid") {
      setInvalid(next.message);
      return;
    }
    setInvalid(null);
    if (next.kind === "skip") return;
    void save({ kind: "set_typing_cpm", cpm: next.cpm }).then((r) => {
      results.set("typing_cpm", r);
      afterTypingSave(r, onSaved);
    });
  };
  const reset = () => {
    setInvalid(null);
    void save({ kind: "reset", field: "typing_cpm" }).then((r) => {
      results.set("typing_cpm", r);
      afterTypingSave(r, onSaved);
    });
  };
  return (
    <Rows>
      <Row
        label={<label htmlFor="typing-cpm">{tx().typing.label}</label>}
        hint={typingHint(typing.origin) ? tx().typing.hint(typing.value) : undefined}
        saved={results.saved("typing_cpm")}
        changed={{ origin: typing.origin, onReset: reset, field: tx().typing.field }}
        error={invalid}
        note={results.note("typing_cpm")}
      >
        <CommitInput
          id="typing-cpm"
          className="num-input"
          inputMode="numeric"
          value={String(typing.value)}
          onCommit={commit}
        />
        <span className="unit">{tx().typing.unit}</span>
      </Row>
    </Rows>
  );
}

function ChartCard({ title, hint, children }: { title: string; hint: string; children: ReactNode }) {
  return (
    <Card>
      <CardBody>
        <div className="chart-head">
          <Heading level={2} size="title">
            {title}
          </Heading>
          <Hint>{hint}</Hint>
        </div>
        {children}
      </CardBody>
    </Card>
  );
}

const CHART_H = 150;
/** 세로축 눈금 글자 자리. */
const AXIS_W = 40;
/** 맨 위 눈금 글자가 잘리지 않게 그림 칸 위에 비우는 자리. */
const TOP_PAD = 8;
/** 가로축 날짜 줄. */
const X_AXIS_H = 18;

/**
 * 차트가 놓인 칸의 실제 폭(px). SVG 좌표 폭을 이 값으로 잡아 1:1 로 그린다 — 고정 좌표 폭을 늘려 그리면 칸이 넓을수록
 * 눈금 글자가 함께 커진다. 재기 전(첫 그리기)에는 `fallback` 이다.
 */
function useWidth(fallback: number): [RefObject<HTMLElement | null>, number] {
  const ref = useRef<HTMLElement | null>(null);
  const [width, setWidth] = useState(fallback);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const observer = new ResizeObserver(([entry]) => setWidth(Math.max(200, Math.round(entry.contentRect.width))));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  return [ref, width];
}

/** 첫·끝 날짜 글자가 SVG 밖으로 잘리지 않게 끝에 붙인다. */
function edgeAnchor(i: number, count: number): "start" | "middle" | "end" {
  if (count > 1 && i === 0) return "start";
  if (count > 1 && i === count - 1) return "end";
  return "middle";
}

function DailyBars({ days, profiles, names }: { days: Day[]; profiles: (string | null)[]; names: Names }) {
  const [ref, width] = useWidth(320);
  const axis = niceTicks(Math.max(0, ...days.map((d) => d.chars)));
  const plotW = width - AXIS_W;
  const plotH = CHART_H - TOP_PAD;
  const bars = stackedBars(days, plotW, plotH, axis.top);
  const y = (v: number) => TOP_PAD + plotH - (v / axis.top) * plotH;
  return (
    <figure className="chart" ref={ref as RefObject<HTMLElement>}>
      <svg viewBox={`0 0 ${width} ${CHART_H + X_AXIS_H}`} role="img" aria-label={tx().charts.dailyLabel}>
        <desc>{barsDescription(days, names.profile)}</desc>
        {axis.ticks.map((t) => (
          <g key={t}>
            <line x1={AXIS_W} x2={width} y1={y(t)} y2={y(t)} className="grid" />
            <text x={AXIS_W - 6} y={y(t)} textAnchor="end" dominantBaseline="middle" className="axis">
              {formatNumber(t)}
            </text>
          </g>
        ))}
        <g transform={`translate(${AXIS_W} ${TOP_PAD})`}>
          {bars.map((bar, i) => (
            <g key={bar.date}>
              <title>{tx().charts.dayChars(bar.date, formatNumber(bar.total))}</title>
              {bar.segments.map((seg) => (
                <rect
                  key={String(seg.profile)}
                  x={bar.x}
                  y={seg.y}
                  width={bar.width}
                  height={Math.max(0, seg.height)}
                  fill={profileColor(seg.profile, profiles)}
                />
              ))}
              {(i === 0 || i === bars.length - 1 || bars.length <= 8) && (
                <text
                  x={edgeAnchor(i, bars.length) === "start" ? bar.x : edgeAnchor(i, bars.length) === "end" ? bar.x + bar.width : bar.x + bar.width / 2}
                  y={plotH + 14}
                  textAnchor={edgeAnchor(i, bars.length)}
                  className="axis"
                >
                  {bar.date.slice(5)}
                </text>
              )}
            </g>
          ))}
        </g>
      </svg>
      <figcaption className="legend">
        {profiles.map((p) => (
          <span key={String(p)}>
            <i style={{ background: profileColor(p, profiles) }} />
            {names.profile(p)}
          </span>
        ))}
      </figcaption>
    </figure>
  );
}

/** 응답 속도: 일별 보통(p50)·느릴 때(p90)와 목표선(보고서 `speed.target_ms`, 2초). */
function SpeedLines({ report }: { report: StatsReport }) {
  const p50 = speedLabel("p50");
  const p90 = speedLabel("p90");
  return (
    <>
      <Lines
        title={tx().charts.speedLabel}
        days={report.daily}
        series={[
          { label: p50.label, values: report.daily.map((d) => d.latency_p50_ms), color: "var(--chart-1)", title: p50.title },
          { label: p90.label, values: report.daily.map((d) => d.latency_p90_ms), color: "var(--chart-2)", title: p90.title },
        ]}
        target={report.speed.target_ms}
        format={(v) => msText(v)}
        tick={(v) => (v === 0 ? "0" : v >= 1000 ? tx().charts.tickSeconds(v / 1000) : `${v}ms`)}
        legendValues={[report.speed.latency_ms.p50, report.speed.latency_ms.p90]}
      />
      <div title={tx().charts.speedTail}>
        <Hint>{tx().charts.speedSummary(msText(report.speed.stt_tail_ms.p50), msText(report.speed.llm_ms.p50))}</Hint>
      </div>
    </>
  );
}

function Heatmap({ cells }: { cells: { weekday: number; hour: number; dictations: number }[] }) {
  const grid = heatGrid(cells);
  const max = Math.max(1, ...grid.flat());
  const cw = 22;
  const ch = 16;
  return (
    <figure className="chart heatmap">
      <svg viewBox={`0 0 ${24 * cw + 24} ${7 * ch + 16}`} role="img" aria-label={tx().charts.heatLabel}>
        <desc>{heatDescription(cells)}</desc>
        {grid.map((row, d) => (
          <g key={d}>
            <text x={0} y={d * ch + 12} className="axis">
              {weekdays()[d]}
            </text>
            {row.map((n, h) => (
              <rect
                key={h}
                x={24 + h * cw}
                y={d * ch}
                width={cw - 2}
                height={ch - 2}
                rx={2}
                fill="var(--accent)"
                fillOpacity={n === 0 ? 0.06 : 0.2 + 0.8 * (n / max)}
              >
                <title>{tx().charts.heatCell(weekdays()[d], h, n)}</title>
              </rect>
            ))}
          </g>
        ))}
        {[0, 6, 12, 18, 23].map((h) => (
          <text key={h} x={24 + h * cw + cw / 2} y={7 * ch + 12} textAnchor="middle" className="axis">
            {h}
          </text>
        ))}
      </svg>
    </figure>
  );
}

function Lines({
  title,
  days,
  series,
  target,
  axisOf = niceTicks,
  format,
  tick,
  legendValues,
}: {
  title: string;
  days: Day[];
  series: { label: string; values: (number | null)[]; color: string; title?: string }[];
  target?: number;
  /** 세로축 눈금(최댓값 → 꼭대기·눈금). 비율 차트는 `rateTicks`. */
  axisOf?: (max: number) => { top: number; ticks: number[] };
  format: (v: number) => string;
  tick: (v: number) => string;
  /** 범례에 붙일 계열별 기간 전체 값. */
  legendValues?: (number | null)[];
}) {
  const axis = axisOf(Math.max(target ?? 0, ...series.flatMap((s) => s.values.filter((v): v is number => v != null))));
  const top = axis.top;
  const [ref, width] = useWidth(320);
  // 끝 점 표식이 잘리지 않고 목표선 라벨이 점과 겹치지 않게, 선과 표식은 안쪽 칸에 그린다(`lineFrame`).
  const frame = lineFrame(width - AXIS_W, CHART_H - TOP_PAD, target != null);
  const y = (v: number) => TOP_PAD + frame.y + frame.height - (v / top) * frame.height;
  return (
    <figure className="chart" ref={ref as RefObject<HTMLElement>}>
      <svg viewBox={`0 0 ${width} ${CHART_H + X_AXIS_H}`} role="img" aria-label={title}>
        <desc>
          {lineDescription(
            days.map((d) => d.date),
            series,
            format,
          )}
        </desc>
        {axis.ticks.map((t) => (
          <g key={t}>
            <line x1={AXIS_W + frame.x} x2={AXIS_W + frame.x + frame.width} y1={y(t)} y2={y(t)} className="grid" />
            <text x={AXIS_W - 6} y={y(t)} textAnchor="end" dominantBaseline="middle" className="axis">
              {tick(t)}
            </text>
          </g>
        ))}
        <g transform={`translate(${AXIS_W} 0)`}>
          {target != null && (
            <>
              <line x1={frame.x} x2={frame.x + frame.width} y1={y(target)} y2={y(target)} className="target" />
              <text x={frame.labelX} y={y(target)} dominantBaseline="middle" className="axis">
                {tx().charts.target(format(target))}
              </text>
            </>
          )}
          {series.map((s) => (
            <g key={s.label} transform={`translate(${frame.x} ${TOP_PAD + frame.y})`}>
              <path d={linePath(s.values, frame.width, frame.height, top)} stroke={s.color} fill="none" strokeWidth={2} />
              {/* 점마다 표식: 점 하나뿐인 선(「오늘」)이나 외딴 날도 보이게 한다. */}
              {linePoints(s.values, frame.width, frame.height, top).map((pt) => (
                <circle key={pt.index} cx={pt.x} cy={pt.y} r={MARK_R} fill={s.color}>
                  <title>{`${days[pt.index]?.date ?? ""} ${s.label}: ${format(pt.value)}`}</title>
                </circle>
              ))}
            </g>
          ))}
          {days.length === 1 && (
            // 하루뿐이면 점이 가운데 하나라(`linePoints`) 날짜도 가운데 한 번.
            <text x={frame.x + frame.width / 2} y={CHART_H + 14} textAnchor="middle" className="axis">
              {days[0].date.slice(5)}
            </text>
          )}
          {days.length > 1 && (
            <>
              <text x={frame.x} y={CHART_H + 14} className="axis">
                {days[0].date.slice(5)}
              </text>
              <text x={frame.x + frame.width} y={CHART_H + 14} textAnchor="end" className="axis">
                {days[days.length - 1].date.slice(5)}
              </text>
            </>
          )}
        </g>
      </svg>
      <figcaption className="legend">
        {series.map((s, i) => (
          <span key={s.label} title={s.title}>
            <i style={{ background: s.color }} />
            {s.label}
            {legendValues && ` ${msText(legendValues[i] ?? null)}`}
          </span>
        ))}
        {target != null && (
          <span>
            <i className="legend-dash" />
            {tx().charts.target(format(target))}
          </span>
        )}
      </figcaption>
    </figure>
  );
}

/** 말투 변화가 많은 프로필 → 플레이그라운드(CLI·MCP) 안내. */
function ToneHints({ report, names }: { report: StatsReport; names: Names }) {
  const hints = toneHints(report.quality.profiles);
  if (hints.length === 0) return null;
  return (
    <Callout tone="warn" live>
      <p className="kit-line">{tx().tone.intro}</p>
      <ul className="kit-bullets">
        {hints.map((h) => (
          <li key={h.profile_id}>
            <strong>{names.profile(h.profile_id)}</strong>: {tx().tone.count(h.tone_changed, h.tone_checked, percentText(h.tone_change_rate))}.{" "}
            <Code size="sm">{toneCommand(h.profile_id)}</Code>
          </li>
        ))}
      </ul>
      <p className="kit-line">
        {tx().tone.mcpBefore}
        <Code size="sm">list_traces</Code>
        {tx().tone.mcpAfter}
      </p>
    </Callout>
  );
}

/** 앱 표시 이름(설치된 앱 목록)과 프로필 이름(화면 값). 못 읽으면 id 그대로, 빈 칸은 「(없음)」이다. */
function useNames(): Names {
  const [apps, setApps] = useState<ReadonlyMap<string, string>>(() => new Map());
  const [profiles, setProfiles] = useState<{ id: string; name: string | null; name_is_default: boolean }[]>([]);
  useEffect(() => {
    void commands.installedApps().then((r) => {
      if (r.status === "ok") setApps(appNameMap(r.data));
    });
    const read = () =>
      void commands.settingsScreen().then((r) => {
        if (r.status === "ok") setProfiles(r.data.profiles.profiles);
      });
    read();
    const off = events.configReloaded.listen(read);
    return () => void off.then((f) => f());
  }, []);
  return {
    app: (id) => appLabel(id, apps) ?? tx().none,
    profile: (id) => {
      if (id == null) return tx().none;
      const p = profiles.find((x) => x.id === id);
      return p ? profileName(p) : id;
    },
  };
}
