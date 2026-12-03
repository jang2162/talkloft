//! 시험용: 로그를 보는 시험의 공용 도우미(logging.md 「시험」).
//!
//! tracing 은 로그 자리(콜사이트)마다 「받을 구독자가 있는가」를 처음 지날 때 한 번 계산해 둔다. 살아 있는 구독자가
//! 하나뿐이면 그 계산은 **그 자리를 처음 지난 스레드의** 기본 구독자만 본다. 그래서 범위 구독자(`with_default`·
//! `set_default`)로 로그를 모으는 동안 같은 바이너리의 다른 시험 스레드가 구독자 없이 같은 자리를 먼저 지나면, 그 자리는
//! 「받는 구독자 없음」으로 굳어 이 시험의 줄도 버려진다. 범위 구독자는 또 그 스레드의 줄만 받아, 블로킹·작업 스레드의 줄은
//! 처음부터 보지 못한다. 「로그에 X 가 없다」를 보는 시험은 어느 쪽이든 실패하지 않고 거짓으로 통과한다.
//!
//! 이 모듈은 그 대신 시험 바이너리를 자식 프로세스로 다시 띄워 그 시험 하나만 돌리고, 자식에서 **전역** 구독자로 모든
//! 스레드의 줄을 모은다(`crates/ffi/src/relay_tests.rs`, host `settings::tests` 와 같은 꼴).
//!
//! ```ignore
//! #[test]
//! fn the_secret_is_not_logged() {
//!     run_log_child("module::tests::the_secret_is_not_logged_child");
//! }
//!
//! #[test]
//! #[ignore = "자식 프로세스 전용: the_secret_is_not_logged 가 띄운다"]
//! fn the_secret_is_not_logged_child() {
//!     let Some(logs) = capture_logs() else { return };
//!     // … 시험할 길을 지난다 …
//!     let lines = logs.take();
//!     assert!(lines.iter().any(|l| l.contains("expected line")), "{lines:?}"); // 캡처가 실제로 돌았다
//!     assert!(lines.iter().all(|l| !l.contains(SECRET)), "{lines:?}");
//! }
//! ```
//!
//! 다른 크레이트의 시험은 dev-dependencies 에서 `talkloft-core` 의 `test-support` 기능을 켜서 쓴다.

use std::fmt::{self, Write as _};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

/// 자식 프로세스임을 알리는 환경 변수. 값은 돌릴 자식 시험의 경로다.
pub const LOG_CHILD_ENV: &str = "TALKLOFT_LOG_CAPTURE_CHILD";

/// 이 시험 바이너리를 자식 프로세스로 다시 띄워 `child`(`--exact` 로 고를 시험 경로, 보통 `#[ignore]`) 하나만 돌리고,
/// 그 시험이 실제로 돌아 통과했는지 본다. 이름이 틀려 0개가 돌면 「... ok」 줄이 없어 실패한다.
pub fn run_log_child(child: &str) {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            child,
            "--nocapture",
            "--test-threads=1",
        ])
        .env(LOG_CHILD_ENV, child)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains(&format!("test {child} ... ok")),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// 자식 프로세스에서 `TRACE` 까지 모든 줄을 받는 전역 구독자를 걸고, 모은 줄의 손잡이를 돌려준다. 자식이 아니면(그냥
/// `--ignored` 로 돈 것) 아무것도 걸지 않고 `None` 이다. 프로세스에서 한 번만 부른다(전역 구독자는 하나다).
pub fn capture_logs() -> Option<CapturedLogs> {
    std::env::var_os(LOG_CHILD_ENV)?;
    let logs = CapturedLogs::default();
    tracing::subscriber::set_global_default(Collector {
        lines: logs.clone(),
        next_span: AtomicU64::new(1),
    })
    .expect("전역 구독자는 자식 프로세스에서 한 번만 건다");
    Some(logs)
}

/// 전역 구독자가 모은 줄. 사건은 `LEVEL target: 칸…`, 스팬은 `span name: 칸…`, 스팬에 나중에 적은 값은 `record: 칸…`
/// 한 줄씩이다. 칸은 `이름=값`(값은 `Debug`, 문자열은 그대로)이고 `message` 는 값만 적는다.
#[derive(Clone, Default)]
pub struct CapturedLogs(Arc<Mutex<Vec<String>>>);

impl CapturedLogs {
    /// 지금까지 모은 줄을 꺼내고 비운다. 시험 안에서 단계마다 나눠 볼 때 쓴다.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }

    /// 지금까지 모은 줄의 사본.
    pub fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    /// 지금까지 모은 줄을 한 줄씩 이은 글. `contains`·`matches` 로 볼 때 쓴다.
    pub fn text(&self) -> String {
        self.lines().join("\n")
    }

    fn push(&self, line: String) {
        self.0.lock().unwrap().push(line);
    }
}

struct Collector {
    lines: CapturedLogs,
    next_span: AtomicU64,
}

impl Subscriber for Collector {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
        Some(tracing::level_filters::LevelFilter::TRACE)
    }

    fn new_span(&self, span: &Attributes<'_>) -> Id {
        let mut line = Line(format!("span {}:", span.metadata().name()));
        span.record(&mut line);
        self.lines.push(line.0);
        Id::from_u64(self.next_span.fetch_add(1, Ordering::Relaxed))
    }

    fn record(&self, _: &Id, values: &Record<'_>) {
        let mut line = Line("record:".to_owned());
        values.record(&mut line);
        self.lines.push(line.0);
    }

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let meta = event.metadata();
        let mut line = Line(format!("{} {}:", meta.level(), meta.target()));
        event.record(&mut line);
        self.lines.push(line.0);
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

struct Line(String);

impl Visit for Line {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.record_debug(field, &format_args!("{value}"));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.0, " {value:?}");
        } else {
            let _ = write!(self.0, " {}={value:?}", field.name());
        }
    }
}
