import { useCallback, useEffect, useRef, useState } from "react";
import { commands, events, ROUTES, type StatsRange } from "../bindings";
import { commandErrorText } from "../format";
import { hrefOf } from "./logic";
import {
  afterTypingSave,
  type Day,
  deltaText,
  durationText,
  heatGrid,
  historyFilterRoute,
  keyText,
  latestOnly,
  listenForStatsRefresh,
  lineDescription,
  lineFrame,
  linePath,
  linePoints,
  MARK_R,
  moneyText,
  msText,
  percentText,
  previousLabel,
  profileColor,
  RANGE_CHOICES,
  type RangeChoice,
  rangeOf,
  singleCurrency,
  stackedBars,
  type StatsReport,
  toneCommand,
  toneHints,
  typingHint,
  typingSubmit,
  WEEKDAYS,
} from "./statsLogic";
import { Badge, Empty, ErrorState, Header, Loading } from "./shared";
import { DefaultBadge, SaveNote, useFieldResults, useScreen } from "./useScreen";

type Load = { state: "loading" } | { state: "error"; message: string } | { state: "ready"; report: StatsReport };

/**
 * 「통계」(stats-dashboard.md 「화면」, D-18): 기간·프로필·앱을 고르면 그 범위의 보고서를 읽어 영역 8개로 보인다.
 * 보고서는 `talkloft stats --json`·MCP `get_stats` 와 같은 값이다. 모든 수치는 이 기기의 기록에서 계산하고 밖으로 보내지 않는다.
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
      <Header title="통계">이 기기의 받아쓰기 기록에서 계산해요. 밖으로 보내지 않아요.</Header>
      <TypingSpeed onSaved={() => readRef.current()} />

      <div className="stats-filters" role="group" aria-label="기간과 필터">
        <div className="segmented" role="radiogroup" aria-label="기간">
          {RANGE_CHOICES.map((c) => (
            <button
              key={c.value}
              type="button"
              role="radio"
              aria-checked={choice === c.value}
              className={choice === c.value ? "selected" : "secondary"}
              onClick={() => setChoice(c.value)}
            >
              {c.label}
            </button>
          ))}
        </div>
        {choice === "custom" && (
          <span className="date-range">
            <input type="date" aria-label="시작일" value={from} onChange={(e) => setFrom(e.target.value)} />
            ~
            <input type="date" aria-label="끝일" value={to} onChange={(e) => setTo(e.target.value)} />
          </span>
        )}
        <select aria-label="프로필" value={profile} onChange={(e) => setProfile(e.target.value)}>
          <option value="">모든 프로필</option>
          {options.profiles
            .filter((p): p is string => p != null)
            .map((p) => (
              <option key={p} value={p}>
                {p}
              </option>
            ))}
        </select>
        <select aria-label="앱" value={app} onChange={(e) => setApp(e.target.value)}>
          <option value="">모든 앱</option>
          {options.apps
            .filter((a): a is string => a != null)
            .map((a) => (
              <option key={a} value={a}>
                {a}
              </option>
            ))}
        </select>
      </div>

      {!range && <p className="callout tone-info">시작일과 끝일을 고르세요(끝일은 시작일과 같거나 뒤).</p>}
      {range && load.state === "loading" && <Loading label="통계를 계산하는 중이에요" />}
      {range && load.state === "error" && <ErrorState message={load.message} onRetry={read} />}
      {range && load.state === "ready" && <Report report={load.report} choice={choice} />}
    </section>
  );
}

/**
 * 「내 타이핑 속도」 칸(`stats.typing_cpm`). 기본값이면 재 보라는 안내를 띄운다(onboarding.md 「선택 단계」).
 * 저장하면 `onSaved` 로 보고서를 다시 읽어 절약 시간을 새 속도로 바꾼다.
 */
function TypingSpeed({ onSaved }: { onSaved: () => void }) {
  const { load, save } = useScreen();
  const results = useFieldResults();
  const [draft, setDraft] = useState<string | null>(null);
  const [invalid, setInvalid] = useState<string | null>(null);
  if (load.state !== "ready") return null;
  const setting = load.data.typing_cpm;
  const value = draft ?? String(setting.value);
  const submit = () => {
    const next = typingSubmit(draft, setting.value);
    if (next.kind === "invalid") {
      setInvalid(next.message);
      return;
    }
    setInvalid(null);
    if (next.kind === "skip") {
      setDraft(null);
      return;
    }
    void save({ kind: "set_typing_cpm", cpm: next.cpm }).then((r) => {
      results.set("typing_cpm", r);
      setDraft(null);
      afterTypingSave(r, onSaved);
    });
  };
  return (
    <div className="form">
      {typingHint(setting.origin) && (
        <p className="callout tone-info">
          절약한 시간은 타이핑 속도로 추정해요. 지금은 기본값(분당 {setting.value}자)이에요. 타자 연습 사이트 등에서 재 본 값으로
          바꾸면 더 맞아요.
        </p>
      )}
      <div className="form-row">
        <label className="form-label" htmlFor="typing-cpm">
          내 타이핑 속도
        </label>
        <div className="form-control">
          <input
            id="typing-cpm"
            type="number"
            min={1}
            step={10}
            inputMode="numeric"
            value={value}
            onChange={(e) => setDraft(e.target.value)}
            onBlur={submit}
            onKeyDown={(e) => e.key === "Enter" && submit()}
          />
          <span className="unit">자/분</span>
          <DefaultBadge origin={setting.origin} />
          {setting.origin === "stored" && (
            <button
              type="button"
              className="secondary"
              onClick={() => {
                setInvalid(null);
                setDraft(null);
                void save({ kind: "reset", field: "typing_cpm" }).then((r) => {
                  results.set("typing_cpm", r);
                  afterTypingSave(r, onSaved);
                });
              }}
            >
              기본값으로
            </button>
          )}
          {invalid ? (
            <div className="save-note tone-text tone-error" role="alert">
              <span>{invalid}</span>
            </div>
          ) : (
            <SaveNote result={results.of("typing_cpm")} />
          )}
        </div>
      </div>
    </div>
  );
}

function Report({ report, choice }: { report: StatsReport; choice: RangeChoice }) {
  const s = report.summary;
  const p = report.previous?.summary;
  if (report.stability.utterances === 0) {
    return (
      <Empty title="이 기간에는 기록이 없어요">
        <p>단축키를 누르고 말하면 여기에 쌓여요.</p>
      </Empty>
    );
  }
  const profiles = Array.from(new Set(report.daily.flatMap((d) => d.by_profile.map((x) => x.profile_id))));
  return (
    <>
      <h2>요약</h2>
      <div className="stat-cards">
        <Card label="받아쓰기" value={`${s.dictations.toLocaleString()}회`} delta={deltaText(s.dictations, p?.dictations, (n) => `${n}회`)} />
        <Card label="입력한 글자" value={`${s.chars.toLocaleString()}자`} delta={deltaText(s.chars, p?.chars, (n) => `${n.toLocaleString()}자`)} />
        <Card label="절약한 시간(추정)" value={durationText(s.saved_ms)} delta={deltaText(s.saved_ms, p?.saved_ms, durationText)} />
        <Card
          label="예상 비용"
          value={report.settings.priced_providers.length === 0 ? "단가 없음" : moneyText(s.cost)}
          delta={(() => {
            const now = singleCurrency(s.cost);
            const before = p ? singleCurrency(p.cost) : null;
            // 비용은 줄어드는 쪽이 좋은 변화다.
            return now != null && before != null ? deltaText(now, before, (n) => n.toFixed(4), "down") : null;
          })()}
        />
      </div>
      {p && previousLabel(choice) && <p className="hint">{previousLabel(choice)}</p>}
      <p className="formula">
        절약한 시간 = {report.saved.formula}. 타이핑 {durationText(report.saved.typing_ms)} − (말한 시간{" "}
        {durationText(report.saved.spoken_ms)} + 처리 대기 {durationText(report.saved.wait_ms)} + 미리보기{" "}
        {durationText(report.saved.preview_ms)}), 타이핑 속도 분당 {report.saved.typing_cpm}자.
      </p>

      <h2>일별 사용량</h2>
      <DailyBars days={report.daily} profiles={profiles} />

      <h2>사용 시간대</h2>
      <Heatmap cells={report.pattern.heatmap} />

      <h2>속도 추이</h2>
      <p className="lede">
        키를 뗀 뒤 입력(미리보기면 미리보기가 뜰 때)까지. 전체 p50 {msText(report.speed.latency_ms.p50)} · p90{" "}
        {msText(report.speed.latency_ms.p90)}, STT 꼬리 p50 {msText(report.speed.stt_tail_ms.p50)}, LLM p50{" "}
        {msText(report.speed.llm_ms.p50)}.
      </p>
      <Lines
        title="날짜별 지연 p50·p90"
        days={report.daily}
        series={[
          { label: "p50", values: report.daily.map((d) => d.latency_p50_ms), color: "var(--chart-1)" },
          { label: "p90", values: report.daily.map((d) => d.latency_p90_ms), color: "var(--chart-2)" },
        ]}
        target={report.speed.target_ms}
        format={(v) => msText(v)}
      />

      <h2>품질 추이</h2>
      <p className="lede">
        수정 {percentText(report.quality.correction_rate)} · 미리보기에서 고침 {percentText(report.quality.preview_edit_rate)} · 말투
        변화 {percentText(report.quality.tone_change_rate)} · 출력 검사 실패 {percentText(report.quality.guard_fail_rate)} · 폴백{" "}
        {percentText(report.stability.fallback_rate)}(사유:{" "}
        {report.stability.reasons.map((r) => `${r.key} ${r.count}`).join(", ") || "없음"}) · 붙여넣기 미확인{" "}
        {report.stability.insert_unconfirmed}건
      </p>
      <Lines
        title="날짜별 수정·말투 변화·폴백 비율"
        days={report.daily}
        series={[
          { label: "수정", values: report.daily.map((d) => d.correction_rate), color: "var(--chart-1)" },
          { label: "말투 변화", values: report.daily.map((d) => d.tone_change_rate), color: "var(--chart-3)" },
          { label: "폴백", values: report.daily.map((d) => d.fallback_rate), color: "var(--chart-4)" },
        ]}
        max={1}
        format={(v) => percentText(v)}
      />
      <ToneHints report={report} />

      <h2>앱·프로필별</h2>
      <p className="lede">줄을 누르면 그 앱·프로필의 기록으로 가요.</p>
      <table className="rules stats-table">
        <thead>
          <tr>
            <th>앱</th>
            <th>프로필</th>
            <th>횟수</th>
            <th>글자 수</th>
            <th>수정 비율</th>
            <th>평균 지연</th>
          </tr>
        </thead>
        <tbody>
          {report.by_app_profile.map((row) => (
            <tr key={`${row.app_id}/${row.profile_id}`}>
              <td>
                <a href={hrefOf(historyFilterRoute(row.app_id, row.profile_id))}>{keyText(row.app_id)}</a>
              </td>
              <td>{keyText(row.profile_id)}</td>
              <td>{row.dictations}</td>
              <td>{row.chars.toLocaleString()}</td>
              <td>{percentText(row.correction_rate)}</td>
              <td>{msText(row.latency_avg_ms)}</td>
            </tr>
          ))}
        </tbody>
      </table>

      <h2>비용</h2>
      {report.cost.providers.length === 0 ? (
        <p className="lede">이 기간에는 LLM 정리를 쓴 기록이 없어요.</p>
      ) : (
        <table className="rules stats-table">
          <thead>
            <tr>
              <th>제공자</th>
              <th>모델</th>
              <th>입력 토큰</th>
              <th>출력 토큰</th>
              <th>예상 비용</th>
            </tr>
          </thead>
          <tbody>
            {report.cost.providers.map((c) => (
              <tr key={`${c.provider}/${c.model}`}>
                <td>{c.provider}</td>
                <td>{c.model ?? "–"}</td>
                <td>{c.input_tokens.toLocaleString()}</td>
                <td>{c.output_tokens.toLocaleString()}</td>
                <td>
                  {c.cost == null ? <Badge tone="info">단가 없음</Badge> : moneyText([{ currency: c.currency, amount: c.cost }])}
                  {c.missing_tokens > 0 && <span className="hint"> 토큰 기록 없음 {c.missing_tokens}건</span>}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <p className="hint">
        단가는 앱에 넣지 않아요(자주 바뀌어요). <a href={hrefOf(ROUTES.transfer)}>가져오기·내보내기</a>에서 설정을 내보내{" "}
        <code>stats.prices</code> 에 제공자별 <code>input_per_mtok</code>·<code>output_per_mtok</code>(100만 토큰당)를 적고 다시 가져오세요.
        단가가 없으면 토큰만 보여요. 실패한 시도의 토큰은 기록되지 않아 실제보다 적게 나올 수 있어요.
      </p>

      <h2>사전</h2>
      <div className="stats-columns">
        <div>
          <h3>많이 쓰인 치환 규칙</h3>
          {report.dictionary.top.length === 0 ? (
            <p className="hint">이 기간에 맞은 규칙이 없어요.</p>
          ) : (
            <ol>
              {report.dictionary.top.map((r) => (
                <li key={r.match}>
                  <code>{r.match}</code> {r.hits}회
                </li>
              ))}
            </ol>
          )}
        </div>
        <div>
          <h3>안 쓰인 규칙</h3>
          {report.dictionary.unused.length === 0 ? (
            <p className="hint">모든 규칙이 한 번 이상 맞았어요.</p>
          ) : (
            <p>
              {report.dictionary.unused.map((u) => (
                <code key={u} className="chip">
                  {u}
                </code>
              ))}
            </p>
          )}
          <p className="hint">
            <a href={hrefOf(ROUTES.dictionary)}>사전</a>에서 정리할 수 있어요.
          </p>
        </div>
      </div>
      <p className="hint">시간대 {report.period.timezone} 기준.</p>
    </>
  );
}

function Card({ label, value, delta }: { label: string; value: string; delta: ReturnType<typeof deltaText> }) {
  return (
    <div className="stat-card">
      <span className="stat-label">{label}</span>
      <span className="stat-value">{value}</span>
      {delta && <span className={`stat-delta tone-text tone-${delta.tone}`}>{delta.text}</span>}
    </div>
  );
}

const CHART_W = 640;
const CHART_H = 140;

function DailyBars({ days, profiles }: { days: Day[]; profiles: (string | null)[] }) {
  const bars = stackedBars(days, CHART_W, CHART_H);
  return (
    <figure className="chart">
      <svg viewBox={`0 0 ${CHART_W} ${CHART_H + 18}`} role="img" aria-label="날짜별 입력한 글자 수, 프로필별로 쌓음">
        {bars.map((bar, i) => (
          <g key={bar.date}>
            <title>{`${bar.date}: ${bar.total.toLocaleString()}자`}</title>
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
            {(i === 0 || i === bars.length - 1 || bars.length <= 10) && (
              <text x={bar.x + bar.width / 2} y={CHART_H + 14} textAnchor="middle" className="axis">
                {bar.date.slice(5)}
              </text>
            )}
          </g>
        ))}
      </svg>
      <figcaption className="legend">
        {profiles.map((p) => (
          <span key={String(p)}>
            <i style={{ background: profileColor(p, profiles) }} />
            {keyText(p)}
          </span>
        ))}
      </figcaption>
    </figure>
  );
}

function Heatmap({ cells }: { cells: { weekday: number; hour: number; dictations: number }[] }) {
  const grid = heatGrid(cells);
  const max = Math.max(1, ...grid.flat());
  const cw = 22;
  const ch = 16;
  return (
    <figure className="chart">
      <svg viewBox={`0 0 ${24 * cw + 24} ${7 * ch + 16}`} role="img" aria-label="요일과 시간대별 받아쓰기 횟수">
        {grid.map((row, d) => (
          <g key={d}>
            <text x={0} y={d * ch + 12} className="axis">
              {WEEKDAYS[d]}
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
                <title>{`${WEEKDAYS[d]} ${h}시: ${n}회`}</title>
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
  max,
  format,
}: {
  title: string;
  days: Day[];
  series: { label: string; values: (number | null)[]; color: string }[];
  target?: number;
  max?: number;
  format: (v: number) => string;
}) {
  const top =
    max ?? Math.max(target ?? 0, ...series.flatMap((s) => s.values.filter((v): v is number => v != null))) * 1.1;
  // 끝 점 표식이 잘리지 않고 목표선 라벨이 점과 겹치지 않게, 선과 표식은 안쪽 칸에 그린다(`lineFrame`).
  const frame = lineFrame(CHART_W, CHART_H, target != null);
  const targetY = target != null ? frame.y + frame.height - (target / (top || 1)) * frame.height : null;
  return (
    <figure className="chart">
      <svg viewBox={`0 0 ${CHART_W} ${CHART_H + 18}`} role="img" aria-label={title}>
        <desc>
          {lineDescription(
            days.map((d) => d.date),
            series,
            format,
          )}
        </desc>
        {targetY != null && (
          <>
            <line x1={frame.x} x2={frame.x + frame.width} y1={targetY} y2={targetY} className="target" />
            <text x={frame.labelX} y={targetY} dominantBaseline="middle" className="axis">
              목표 {format(target!)}
            </text>
          </>
        )}
        {series.map((s) => (
          <g key={s.label} transform={`translate(${frame.x} ${frame.y})`}>
            <path d={linePath(s.values, frame.width, frame.height, top)} stroke={s.color} fill="none" strokeWidth={2} />
            {/* 점마다 표식: 점 하나뿐인 선(「오늘」)이나 외딴 날도 보이게 한다. */}
            {linePoints(s.values, frame.width, frame.height, top).map((pt) => (
              <circle key={pt.index} cx={pt.x} cy={pt.y} r={MARK_R} fill={s.color}>
                <title>{`${days[pt.index]?.date ?? ""} ${s.label}: ${format(pt.value)}`}</title>
              </circle>
            ))}
          </g>
        ))}
        {days.length > 0 && (
          <>
            <text x={frame.x} y={CHART_H + 14} className="axis">
              {days[0].date.slice(5)}
            </text>
            <text x={frame.x + frame.width} y={CHART_H + 14} textAnchor="end" className="axis">
              {days[days.length - 1].date.slice(5)}
            </text>
          </>
        )}
      </svg>
      <figcaption className="legend">
        {series.map((s) => (
          <span key={s.label}>
            <i style={{ background: s.color }} />
            {s.label}
          </span>
        ))}
      </figcaption>
    </figure>
  );
}

/** 말투 변화가 많은 프로필 → 플레이그라운드(CLI·MCP) 안내. */
function ToneHints({ report }: { report: StatsReport }) {
  const hints = toneHints(report.quality.profiles);
  if (hints.length === 0) return null;
  return (
    <div className="callout tone-warn" role="status">
      <p>말투가 자주 바뀐 프로필이 있어요. 플레이그라운드에서 어떤 발화가 왜 바뀌었는지 볼 수 있어요.</p>
      <ul>
        {hints.map((h) => (
          <li key={h.profile_id}>
            <strong>{h.profile_id}</strong>: {h.tone_changed}/{h.tone_checked}건({percentText(h.tone_change_rate)}) —{" "}
            <code>{toneCommand(h.profile_id)}</code>
          </li>
        ))}
      </ul>
      <p>에이전트에 talkloft MCP 를 연결했다면 「이 프로필에서 말투가 바뀐 받아쓰기 보여 줘」라고 물어도 돼요(<code>list_traces</code>).</p>
    </div>
  );
}
