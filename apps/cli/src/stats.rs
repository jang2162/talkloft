//! `talkloft stats` (stats-dashboard.md 「CLI와 MCP」, D-18). 읽기 전용이다.
//!
//! 기록 DB 는 `traces` 와 같은 읽기 전용 열기([`crate::traces::open`])로, 설정 DB 는 읽기 전용으로 읽는다(타이핑 속도·단가·
//! 치환 규칙). 계산은 core [`talkloft_core::stats`] 가 한다 — MCP `get_stats` 와 앱 「통계」 탭이 같은 값을 받는다.
//! 날짜 칸은 이 기기의 로컬 시간대로 나눈다. `--json` 이면 표준 출력에 JSON 값 하나만 쓴다(규칙 13). 실패하면 표준
//! 출력에 아무것도 쓰지 않는다.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Result, anyhow};
use clap::Args;
use jiff::tz::TimeZone;
use talkloft_core::stats::{self, GroupBy, StatsReport, StatsRequest, StatsSettings, parse_period};
use talkloft_store::UnixMillis;

use crate::output;

#[derive(Args)]
pub struct StatsArgs {
    /// 시작: 기간(30m, 12h, 7d, 2w. 현재부터 거꾸로 계산) 또는 날짜 YYYY-MM-DD(그날 로컬 0시). 생략하면 처음부터
    #[arg(long)]
    since: Option<String>,
    /// 끝: 기간(현재부터 거꾸로 계산) 또는 날짜 YYYY-MM-DD(그날 포함). 생략하면 현재
    #[arg(long)]
    until: Option<String>,
    /// 이 기준으로 묶은 표를 추가합니다: day, profile, app, provider
    #[arg(long, value_parser = ["day", "profile", "app", "provider"])]
    by: Option<String>,
    /// 이 프로필의 발화만
    #[arg(long)]
    profile: Option<String>,
    /// 이 앱(macOS 번들 ID, Windows 실행 파일 이름)의 발화만
    #[arg(long)]
    app: Option<String>,
    /// 데이터 폴더(기록 DB·설정 DB의 위치). 생략하면 이 OS의 기본 위치
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// 결과를 JSON으로 표준 출력에 출력합니다
    #[arg(long)]
    json: bool,
}

impl StatsArgs {
    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }
}

/// MCP `get_stats` 와 같은 인자.
pub(crate) struct StatsOptions<'a> {
    pub since: Option<&'a str>,
    pub until: Option<&'a str>,
    pub group_by: Option<&'a str>,
    pub profile: Option<&'a str>,
    pub app: Option<&'a str>,
}

pub fn run(args: StatsArgs) -> ExitCode {
    match dispatch(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("talkloft stats: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn dispatch(args: StatsArgs) -> Result<()> {
    let options = StatsOptions {
        since: args.since.as_deref(),
        until: args.until.as_deref(),
        group_by: args.by.as_deref(),
        profile: args.profile.as_deref(),
        app: args.app.as_deref(),
    };
    let report = stats_report(args.data_dir.clone(), &options)?;
    let text = if args.json {
        format!("{}\n", serde_json::to_string_pretty(&report.to_json())?)
    } else {
        render(&report)
    };
    output::print(&text)?;
    Ok(())
}

/// 값을 만드는 함수: `--json` 과 MCP 가 같이 부른다.
pub(crate) fn stats_report(
    data_dir: Option<PathBuf>,
    options: &StatsOptions<'_>,
) -> Result<StatsReport> {
    let tz = TimeZone::system();
    let period = parse_period(options.since, options.until, UnixMillis::now(), &tz)
        .map_err(|e| anyhow!(e))?;
    let group_by = options
        .group_by
        .map(GroupBy::parse)
        .transpose()
        .map_err(|e| anyhow!(e))?;
    let data_dir = crate::settings::data_dir(data_dir)?;
    let history = crate::playground::open_history(&data_dir)?;
    let settings = crate::playground::read_settings(&data_dir)?;
    let request = StatsRequest {
        period,
        // 지속 시간·날짜 문법의 앞 구간은 같은 길이다(화면 범위만 달력으로 민다, stats-dashboard.md 「기간과 시간대」).
        previous: period.previous(),
        profile: options.profile.map(str::to_owned),
        app: options.app.map(str::to_owned),
        group_by,
    };
    Ok(stats::report(
        &history,
        &request,
        &StatsSettings::from_config(&settings),
        &tz,
    )?)
}

// --- 사람용 출력 ---

macro_rules! w {
    ($out:expr, $($arg:tt)*) => {{
        $out.push_str(&format!($($arg)*));
        $out.push('\n');
    }};
}

fn render(report: &StatsReport) -> String {
    let mut out = String::new();
    let p = &report.period;
    w!(
        out,
        "기간: {} ~ {} ({})",
        p.since.as_deref().unwrap_or("처음"),
        p.until,
        p.timezone
    );
    let s = &report.summary;
    w!(
        out,
        "받아쓰기 {}회, {}자 {}단어, 말한 시간 {}",
        s.dictations,
        s.chars,
        s.words,
        duration(s.spoken_ms)
    );
    w!(
        out,
        "절약한 시간(추정) {} — {} (typing_cpm {})",
        duration(report.saved.saved_ms),
        report.saved.formula,
        report.saved.typing_cpm
    );
    if let Some(previous) = &report.previous {
        w!(
            out,
            "지난 기간: 받아쓰기 {}회, {}자, 절약 {}",
            previous.summary.dictations,
            previous.summary.chars,
            duration(previous.summary.saved_ms)
        );
    }
    let q = &report.quality;
    w!(
        out,
        "품질: 수정 {} · 미리보기 수정 {} · 말투 변화 {} · 출력 검사 실패 {}",
        percent(q.correction_rate),
        percent(q.preview_edit_rate),
        percent(q.tone_change_rate),
        percent(q.guard_fail_rate)
    );
    // 다른 기기에서 받은 기록은 재는 값이 없어 절약 시간·미리보기 수정 비율에서 뺐다(D-82). 화면의 「N건은 이 값에 들지
    // 않아요」와 같은 뜻을, 뺀 것이 있을 때만 한 줄로 보인다.
    let skipped_saved = report.saved.unmeasured;
    let skipped_preview = q.preview_unmeasured;
    if skipped_saved > 0 || skipped_preview > 0 {
        w!(
            out,
            "다른 기기에서 받은 기록은 재는 값이 없어 뺐습니다: 절약한 시간 {skipped_saved}건, 미리보기 수정 {skipped_preview}건"
        );
    }
    let sp = &report.speed;
    w!(
        out,
        "지연 p50 {} · p90 {} (목표 {}), STT 꼬리 p50 {}, LLM p50 {}",
        ms(sp.latency_ms.p50),
        ms(sp.latency_ms.p90),
        duration(sp.target_ms),
        ms(sp.stt_tail_ms.p50),
        ms(sp.llm_ms.p50)
    );
    let st = &report.stability;
    w!(
        out,
        "안정성: 폴백 {}/{} ({}), 붙여넣기 미확인 {}, 입력하지 못함 {}",
        st.fallback,
        st.llm_called,
        percent(st.fallback_rate),
        st.insert_unconfirmed,
        st.insert_failed
    );
    if !report.cost.providers.is_empty() {
        w!(out, "비용:");
        for c in &report.cost.providers {
            let cost = match c.cost {
                Some(amount) => format!(
                    "{amount:.4} {}",
                    c.currency.as_deref().unwrap_or("(통화 없음)")
                ),
                None => "단가 없음".to_owned(),
            };
            w!(
                out,
                "  {} {}: 입력 {} · 출력 {} 토큰, {}",
                c.provider,
                c.model.as_deref().unwrap_or("-"),
                c.input_tokens,
                c.output_tokens,
                cost
            );
        }
    }
    if !report.dictionary.top.is_empty() {
        let top: Vec<String> = report
            .dictionary
            .top
            .iter()
            .map(|r| format!("{}({})", r.pattern, r.hits))
            .collect();
        w!(out, "많이 쓰인 치환 규칙: {}", top.join(", "));
    }
    if !report.dictionary.unused.is_empty() {
        w!(
            out,
            "안 쓰인 치환 규칙: {}",
            report.dictionary.unused.join(", ")
        );
    }
    if let Some(groups) = &report.groups {
        w!(out, "--by {}:", groups.by);
        for g in &groups.rows {
            w!(
                out,
                "  {}: {}회, {}자, 절약 {}, 수정 {}, 지연 p50 {}",
                g.key.as_deref().unwrap_or("(없음)"),
                g.dictations,
                g.chars,
                duration(g.saved_ms),
                percent(g.correction_rate),
                ms(g.latency_p50_ms)
            );
        }
    }
    out
}

fn percent(rate: Option<f64>) -> String {
    rate.map_or("-".to_owned(), |r| format!("{:.1}%", r * 100.0))
}

fn ms(value: Option<i64>) -> String {
    value.map_or("-".to_owned(), |v| format!("{v}ms"))
}

/// `1시간 2분 3초`, 음수면 앞에 `-`.
fn duration(ms: i64) -> String {
    let sign = if ms < 0 { "-" } else { "" };
    let total = ms.unsigned_abs() / 1000;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{sign}{h}시간 {m}분")
    } else if m > 0 {
        format!("{sign}{m}분 {s}초")
    } else {
        format!("{sign}{s}초")
    }
}
