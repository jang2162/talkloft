//! 로그 설정 (logging.md, D-24). 앱·CLI·MCP 가 같은 함수로 로그를 건다.
//!
//! - 일반 로그: `<로그 폴더>/<종류>-YYYYMMDD.log`. 날짜(사용자 시간대)가 바뀌면 새 파일로 넘어가고, 그때와
//!   시작할 때 보존 기간·전체 크기를 넘는 오래된 파일을 지운다([`retention`]). 쓰기는 `tracing-appender` 의
//!   비차단 쓰기라 받아쓰기 경로를 막지 않는다.
//! - 내용은 일반 로그에 나가지 않는다. 막는 것은 core 의 `Sensitive` 타입이고, 이 모듈은 내용을 쓰는 길을
//!   [`ContentLog`] 하나로 따로 둔다 — `tracing` 매크로로는 내용 디버그 로그에 닿지 않는다.
//! - 충돌 기록([`crash`]), 진단 정보 zip([`diagnostics`])과 그 `system.txt`([`SystemInfo`]). 엔진 워커 표준 오류의 내용 가림은 engine 크레이트의
//!   감독기가 한다(`talkloft_engine` supervisor 의 `forward_worker_log`).
//!
//! 로그 폴더 위치는 모른다. 데이터 폴더를 정하는 쪽(runtime 조립)이 넘긴다.

mod clock;
mod content;
mod crash;
pub mod diagnostics;
mod file;
pub mod retention;
pub mod secrets;
mod system_info;

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use jiff::Timestamp;
use talkloft_config::config_file::{LogLevel, LoggingConfig};
use tracing::Dispatch;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::{EnvFilter, Layer, Registry};

pub use clock::{Clock, SystemClock};
pub use content::ContentLog;
pub use crash::RecentLines;
pub use diagnostics::{
    DiagnosticsError, DiagnosticsInput, DiagnosticsPlan, ExportSummary, PlanEntry, SettingsCopy,
    plan_diagnostics, replace_diagnostics, write_diagnostics,
};
pub use retention::Retention;
pub use system_info::SystemInfo;

/// 로그 수준을 바꾸는 환경 변수. 값은 `tracing-subscriber` 의 `EnvFilter` 문법(예: `talkloft_core=debug`)이고,
/// 있으면 설정의 `logging.level` 보다 앞선다.
pub const LOG_ENV: &str = "TALKLOFT_LOG";

/// 로그를 쓰는 실행 파일. 파일 이름 앞부분이 된다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    /// `talkloft-app`
    App,
    /// `talkloft` CLI
    Cli,
    /// `talkloft mcp`. 표준 출력은 MCP 메시지 전용이라 파일에만 쓴다(규칙 13).
    Mcp,
}

impl LogKind {
    pub fn file_prefix(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Cli => "cli",
            Self::Mcp => "mcp",
        }
    }
}

/// [`build`]·[`init`] 의 입력.
#[derive(Debug, Clone)]
pub struct LogOptions {
    pub kind: LogKind,
    pub logs_dir: PathBuf,
    pub level: LogLevel,
    pub retention: Retention,
    /// 설정의 `content_debug_until` 원문. RFC 3339 시각으로 읽고, 못 읽으면 꺼진 것으로 본다.
    pub content_debug_until: Option<String>,
    /// 표준 오류에도 쓴다(CLI `--verbose`). [`LogKind::Mcp`] 는 무시한다.
    pub stderr: bool,
    /// `EnvFilter` 지시문. 보통 [`LOG_ENV`] 값이고, 있으면 `level` 대신 쓴다.
    pub directives: Option<String>,
}

impl LogOptions {
    pub fn new(kind: LogKind, logs_dir: impl Into<PathBuf>, config: &LoggingConfig) -> Self {
        Self {
            kind,
            logs_dir: logs_dir.into(),
            level: config.level,
            retention: Retention::from_config(config),
            content_debug_until: config.content_debug_until.clone(),
            stderr: false,
            directives: None,
        }
    }

    pub fn with_stderr(mut self, stderr: bool) -> Self {
        self.stderr = stderr;
        self
    }

    pub fn with_directives(mut self, directives: Option<String>) -> Self {
        self.directives = directives;
        self
    }

    /// [`LOG_ENV`] 가 있으면 그 값을 지시문으로 쓴다.
    pub fn with_env(self) -> Self {
        let directives = std::env::var(LOG_ENV).ok().filter(|v| !v.trim().is_empty());
        self.with_directives(directives)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LoggingError {
    #[error("로그 파일을 열 수 없습니다: {path}")]
    Open {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("전역 로그 구독자가 이미 걸려 있습니다")]
    AlreadySet(#[from] tracing::subscriber::SetGlobalDefaultError),
}

/// 걸어 둔 로그. 버리면 남은 줄을 파일에 다 쓰고 닫는다 — `main` 이 끝날 때까지 들고 있는다.
pub struct Logging {
    content: ContentLog,
    recent: RecentLines,
    warnings: Vec<String>,
    _guard: WorkerGuard,
}

impl Logging {
    /// 내용 디버그 로그. 꺼져 있으면 기록을 버린다.
    pub fn content(&self) -> ContentLog {
        self.content.clone()
    }

    /// 일반 로그의 최근 줄(충돌 기록용).
    pub fn recent_lines(&self) -> RecentLines {
        self.recent.clone()
    }

    /// 설정을 읽다 무시한 값의 경고. 값은 싣지 않는다(설정 값에 무엇이 들었는지 모른다).
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// 설정을 다시 읽은 뒤 부른다. 내용 디버그 모드의 끝 시각(`content_debug_until`)을 새 값으로 바꾸고, 바뀐
    /// 끝 시각으로 내용 로그 정리를 한 번 돌린다. 설정 창이 모드를 켜거나 끈 것도 이 길로 들어온다.
    ///
    /// 끝 시각을 읽을 수 없으면 시작할 때와 같이 모드를 끄고, 값 없이 경고를 남기고 돌려준다. 수준·보존 기준은
    /// 다시 반영하지 않는다(로그를 다시 걸 때, 곧 다음 실행부터).
    pub fn apply_config(&self, config: &LoggingConfig) -> Vec<String> {
        let mut warnings = Vec::new();
        let until = parse_until(config.content_debug_until.as_deref(), &mut warnings);
        for warning in &warnings {
            tracing::warn!(target: "talkloft_runtime::logging", "{warning}");
        }
        self.content.set_until(until);
        self.content.prune();
        warnings
    }

    /// [`Self::warnings`] 를 현재 구독자로 남긴다. [`init`] 은 걸자마자 부른다.
    pub fn emit_warnings(&self) {
        for warning in &self.warnings {
            tracing::warn!(target: "talkloft_runtime::logging", "{warning}");
        }
    }
}

impl fmt::Debug for Logging {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Logging")
            .field("warnings", &self.warnings)
            .finish_non_exhaustive()
    }
}

/// 전역 구독자와 패닉 훅을 건다. 프로세스에서 한 번만 부른다.
pub fn init(options: LogOptions) -> Result<Logging, LoggingError> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let kind = options.kind;
    let logs_dir = options.logs_dir.clone();
    let (dispatch, logging) = build(options, clock.clone())?;
    tracing::dispatcher::set_global_default(dispatch)?;
    crash::install_panic_hook(kind, logs_dir, logging.recent.clone(), clock);
    logging.emit_warnings();
    Ok(logging)
}

/// 구독자를 만들기만 한다. 전역으로 걸지 않으므로 시험이 `tracing::dispatcher::with_default` 로 쓴다.
pub fn build(
    options: LogOptions,
    clock: Arc<dyn Clock>,
) -> Result<(Dispatch, Logging), LoggingError> {
    let mut warnings = Vec::new();
    let until = parse_until(options.content_debug_until.as_deref(), &mut warnings);
    let content = ContentLog::new(&options.logs_dir, clock.clone(), until);

    let now = clock.now();
    let _ = retention::prune_logs(&options.logs_dir, now.date(), &options.retention, &[]);
    content.prune();

    let rotate = {
        let retention = options.retention;
        let prune_content = content.pruner();
        move |dir: &Path, active: &Path, today| {
            let _ = retention::prune_logs(dir, today, &retention, &[active]);
            prune_content();
        }
    };
    let daily = file::DailyFile::open(
        &options.logs_dir,
        options.kind.file_prefix(),
        clock,
        Box::new(rotate),
    )
    .map_err(|source| LoggingError::Open {
        path: options.logs_dir.clone(),
        source,
    })?;
    let (writer, guard) = tracing_appender::non_blocking::NonBlockingBuilder::default()
        .thread_name("talkloft-log")
        .finish(daily);
    let recent = RecentLines::new();

    let filter = filter(options.level, options.directives.as_deref(), &mut warnings);
    let file_layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(crash::Tee::new(writer, recent.clone()));
    let stderr_layer = (options.stderr && options.kind != LogKind::Mcp).then(|| {
        use std::io::IsTerminal;
        tracing_subscriber::fmt::layer()
            .with_ansi(std::io::stderr().is_terminal())
            .with_writer(std::io::stderr)
    });
    let subscriber =
        Registry::default().with(file_layer.and_then(stderr_layer).with_filter(filter));

    Ok((
        Dispatch::new(subscriber),
        Logging {
            content,
            recent,
            warnings,
            _guard: guard,
        },
    ))
}

/// 기본 수준보다 낮춰 두는 대상. ONNX 런타임(`ort`, Silero VAD)은 세션을 만들고 메모리를 잡을 때마다 `info` 를
/// 남겨 앱을 1분 켠 로그 5100줄 중 5002줄을 차지했다. 지시문이 이 대상을 직접 고르면 그 값을 따른다.
const QUIET_TARGETS: &[(&str, LogLevel)] = &[("ort", LogLevel::Warn)];

fn filter(level: LogLevel, directives: Option<&str>, warnings: &mut Vec<String>) -> EnvFilter {
    if let Some(directives) = directives {
        match EnvFilter::try_new(with_quiet_targets(directives, global_level(directives))) {
            Ok(filter) => return filter,
            // 값을 싣지 않는다: 지시문에 무엇을 붙여 넣었는지 모른다.
            Err(_) => warnings.push(format!(
                "{LOG_ENV}를 읽을 수 없어 설정의 수준({})을 사용합니다",
                level_name(level)
            )),
        }
    }
    let level = level_name(level);
    EnvFilter::new(with_quiet_targets(level, Some(level)))
}

/// `EnvFilter` 의 수준 이름을 남기는 정도로. `off` 가 가장 적다. `tracing` 처럼 숫자 0(`off`)~5(`trace`)도 읽는다.
fn level_rank(name: &str) -> Option<u8> {
    if let Ok(rank) = name.parse::<usize>() {
        return u8::try_from(rank).ok().filter(|rank| *rank <= 5);
    }
    ["off", "error", "warn", "info", "debug", "trace"]
        .iter()
        .position(|l| l.eq_ignore_ascii_case(name))
        .map(|i| i as u8)
}

/// 지시문의 전역 수준: 대상 없이 수준만 쓴 지시 중 마지막 것(`EnvFilter` 도 마지막 것이 이긴다).
fn global_level(directives: &str) -> Option<&str> {
    directives
        .split(',')
        .map(str::trim)
        .rfind(|d| level_rank(d).is_some())
}

/// `directives` 뒤에 [`QUIET_TARGETS`] 를 붙인다. 붙이는 수준은 전역 수준 `ceiling` 보다 많이 남기지 않는다 —
/// 전역이 `error`·`off` 인데 `ort=warn` 을 붙이면 `ort` 만 더 남게 된다. 전역 수준이 없으면 붙이지 않는다(그 대상은
/// 이미 어느 지시에도 안 걸려 꺼져 있다). 지시문이 그 대상을 이름 그대로 고르면 붙이지 않는다. 하위 대상
/// (`ort::logging`)만 고른 것은 고른 것으로 보지 않는다 — `EnvFilter` 는 긴 대상이 이기므로 그 하위 대상만 풀린다.
fn with_quiet_targets(directives: &str, ceiling: Option<&str>) -> String {
    let mut out = directives.to_owned();
    let Some(ceiling) = ceiling.and_then(|c| level_rank(c).map(|rank| (c, rank))) else {
        return out;
    };
    for &(target, quiet) in QUIET_TARGETS {
        let named = directives
            .split(',')
            .any(|d| d.trim().split(['=', '[']).next() == Some(target));
        if !named {
            let quiet = level_name(quiet);
            let level = if level_rank(quiet) <= Some(ceiling.1) {
                quiet
            } else {
                ceiling.0
            };
            out.push_str(&format!(",{target}={level}"));
        }
    }
    out
}

fn level_name(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Error => "error",
        LogLevel::Warn => "warn",
        LogLevel::Info => "info",
        LogLevel::Debug => "debug",
        LogLevel::Trace => "trace",
    }
}

fn parse_until(raw: Option<&str>, warnings: &mut Vec<String>) -> Option<Timestamp> {
    let raw = raw?.trim();
    match raw.parse::<Timestamp>() {
        Ok(until) => Some(until),
        Err(_) => {
            warnings.push(
                "logging.content_debug_until을 RFC 3339 시각으로 읽을 수 없어 내용 디버그 모드를 끕니다"
                    .to_owned(),
            );
            None
        }
    }
}
