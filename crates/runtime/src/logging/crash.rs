//! 충돌 기록 (logging.md 「충돌 기록과 진단 정보 내보내기」).
//!
//! 패닉이 나면 `crash-YYYYMMDD-HHMMSS.log` 에 패닉 메시지·위치·백트레이스·직전 일반 로그 200줄을 쓴다.
//! 어디에도 보내지 않는다.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use tracing_appender::non_blocking::NonBlocking;
use tracing_subscriber::fmt::MakeWriter;

use super::{Clock, LogKind};

/// 충돌 기록에 싣는 직전 로그 줄 수.
pub const RECENT_LINES: usize = 200;

/// 일반 로그의 최근 줄. 파일에 쓰는 줄과 같은 것이다(이미 내용이 가려진 줄).
#[derive(Clone, Default)]
pub struct RecentLines(Arc<Mutex<VecDeque<String>>>);

impl RecentLines {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn push(&self, chunk: &[u8]) {
        let text = String::from_utf8_lossy(chunk);
        let mut lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for line in text.lines().filter(|l| !l.is_empty()) {
            if lines.len() == RECENT_LINES {
                lines.pop_front();
            }
            lines.push_back(line.to_owned());
        }
    }

    /// 오래된 것부터.
    pub fn snapshot(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .cloned()
            .collect()
    }
}

/// 일반 로그를 비차단 쓰기로 넘기면서 최근 줄에도 담는다. 최근 줄은 이벤트를 남긴 스레드에서 바로 담으므로,
/// 쓰기 스레드가 아직 파일에 쓰지 못한 줄도 충돌 기록에 들어간다.
pub(crate) struct Tee {
    writer: NonBlocking,
    recent: RecentLines,
}

impl Tee {
    pub(crate) fn new(writer: NonBlocking, recent: RecentLines) -> Self {
        Self { writer, recent }
    }
}

pub(crate) struct TeeWriter {
    writer: NonBlocking,
    recent: RecentLines,
}

impl Write for TeeWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.recent.push(buf);
        self.writer.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

impl<'a> MakeWriter<'a> for Tee {
    type Writer = TeeWriter;

    fn make_writer(&'a self) -> Self::Writer {
        TeeWriter {
            writer: self.writer.clone(),
            recent: self.recent.clone(),
        }
    }
}

/// 원래 훅(표준 오류에 패닉 문구를 쓰는 것)은 그대로 이어 부른다.
pub(crate) fn install_panic_hook(
    kind: LogKind,
    logs_dir: PathBuf,
    recent: RecentLines,
    clock: Arc<dyn Clock>,
) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // 충돌 기록을 못 써도 원래 훅은 부른다. 여기서 다시 패닉하면 프로세스가 바로 끝난다.
        let _ = write_crash_file(kind, &logs_dir, &recent, clock.as_ref(), info);
        previous(info);
    }));
}

fn write_crash_file(
    kind: LogKind,
    dir: &Path,
    recent: &RecentLines,
    clock: &dyn Clock,
    info: &PanicHookInfo<'_>,
) -> io::Result<PathBuf> {
    let now = clock.now();
    let mut report = String::new();
    let _ = writeln!(report, "talkloft {} 충돌 기록", kind.file_prefix());
    let _ = writeln!(report, "time: {now}");
    let _ = writeln!(report, "version: {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(
        report,
        "thread: {}",
        std::thread::current().name().unwrap_or("<unnamed>")
    );
    let _ = writeln!(report, "message: {}", panic_message(info));
    if let Some(location) = info.location() {
        let _ = writeln!(report, "location: {location}");
    }
    let _ = writeln!(report, "\nbacktrace:");
    let _ = writeln!(report, "{}", std::backtrace::Backtrace::force_capture());
    let lines = recent.snapshot();
    let _ = writeln!(report, "recent log lines ({}):", lines.len());
    for line in lines {
        let _ = writeln!(report, "{line}");
    }

    std::fs::create_dir_all(dir)?;
    let stem = format!("crash-{}", now.strftime("%Y%m%d-%H%M%S"));
    // 같은 초에 여러 스레드가 패닉하면 뒤의 것에 -N 을 붙인다. 앞의 기록을 덮지 않는다.
    for n in 0..100 {
        let name = if n == 0 {
            format!("{stem}.log")
        } else {
            format!("{stem}-{n}.log")
        };
        let path = dir.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(report.as_bytes())?;
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "같은 초의 충돌 기록이 너무 많습니다",
    ))
}

fn panic_message(info: &PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "<문자열이 아닌 패닉 값>".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_lines_keep_last_200() {
        let recent = RecentLines::new();
        for i in 0..250 {
            recent.push(format!("line {i}\n").as_bytes());
        }
        recent.push(b"a\nb\n\n");
        let lines = recent.snapshot();
        assert_eq!(lines.len(), RECENT_LINES);
        assert_eq!(lines[0], "line 52");
        assert_eq!(lines[RECENT_LINES - 1], "b");
    }
}
