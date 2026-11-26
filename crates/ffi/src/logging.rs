//! Rust 의 `tracing` 을 Kotlin 의 [`LogSink`] 로 보낸다(D-72 「로그」).
//!
//! 내용은 core 에서 이미 `Sensitive` 라 `<redacted len=N>` 만 나간다. 데스크톱의 내용 디버그 모드(logging.md)는
//! 여기에 없다 — 이 출구는 `logging.content_debug_until` 을 읽지 않고, 그 키는 ffi 의 쓰기에서 거절한다(첫 판).
//! 파일 로그도 없다(파일 appender 는 runtime 몫이다).

use std::fmt::Write as _;
use std::sync::{Arc, OnceLock};

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};

use crate::callbacks::{LogLevel, LogSink};
use crate::error::TalkloftError;

static INSTALLED: OnceLock<()> = OnceLock::new();

/// 프로세스의 Rust 로그를 `sink` 로 보낸다. 한 프로세스에 한 번만 걸 수 있다 — 두 번째는 `Internal { code:
/// "log_sink_installed" }`. `max_level` 보다 자세한 줄은 버린다(릴리스 기본은 `Info`).
#[uniffi::export]
pub fn install_log_sink(sink: Box<dyn LogSink>, max_level: LogLevel) -> Result<(), TalkloftError> {
    let mut first = false;
    INSTALLED.get_or_init(|| first = true);
    if !first {
        return Err(TalkloftError::internal("log_sink_installed"));
    }
    let subscriber = tracing_subscriber::registry()
        .with(SinkLayer(Arc::from(sink)))
        .with(level_filter(max_level));
    tracing::subscriber::set_global_default(subscriber)
        .map_err(|_| TalkloftError::internal("log_sink_installed"))
}

fn level_filter(level: LogLevel) -> LevelFilter {
    match level {
        LogLevel::Error => LevelFilter::ERROR,
        LogLevel::Warn => LevelFilter::WARN,
        LogLevel::Info => LevelFilter::INFO,
        LogLevel::Debug => LevelFilter::DEBUG,
        LogLevel::Trace => LevelFilter::TRACE,
    }
}

pub(crate) struct SinkLayer(pub(crate) Arc<dyn LogSink>);

impl<S: Subscriber> Layer<S> for SinkLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let metadata = event.metadata();
        let mut line = Line::default();
        event.record(&mut line);
        // 출구가 실패하면(Kotlin 예외) 그 줄을 버린다. 다시 로그로 내면 같은 출구로 돌아온다.
        let _ = self.0.log(
            log_level(*metadata.level()),
            metadata.target().to_owned(),
            line.finish(),
        );
    }
}

fn log_level(level: Level) -> LogLevel {
    match level {
        Level::ERROR => LogLevel::Error,
        Level::WARN => LogLevel::Warn,
        Level::INFO => LogLevel::Info,
        Level::DEBUG => LogLevel::Debug,
        Level::TRACE => LogLevel::Trace,
    }
}

/// `message` 를 앞에, 나머지 필드를 `이름=값` 으로 뒤에 붙인다. 값은 각 타입의 `Debug` 그대로다 — `Sensitive` 는
/// 거기서 이미 가려진다.
#[derive(Default)]
struct Line {
    message: String,
    fields: String,
}

impl Line {
    fn finish(self) -> String {
        match (self.message.is_empty(), self.fields.is_empty()) {
            (_, true) => self.message,
            (true, false) => self.fields,
            (false, false) => format!("{} {}", self.message, self.fields),
        }
    }
}

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.message, "{value:?}");
        } else {
            if !self.fields.is_empty() {
                self.fields.push(' ');
            }
            let _ = write!(self.fields, "{}={value:?}", field.name());
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        } else {
            self.record_debug(field, &value);
        }
    }
}
