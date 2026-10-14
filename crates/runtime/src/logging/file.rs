//! 날짜별 로그 파일 쓰기. `tracing-appender` 의 비차단 쓰기 스레드 안에서 돈다.
//!
//! `tracing-appender` 의 `RollingFileAppender` 를 쓰지 않는 이유: 파일 이름이 `cli.2026-10-14.log` 꼴로
//! 고정이라 설계의 `cli-20261014.log` 를 만들 수 없고, 날짜를 UTC 로만 나누며, 시계를 바꿔 넣을 수 없어
//! 교체·보존을 시험할 수 없다.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use jiff::civil::Date;

use super::Clock;

/// 날짜가 바뀌어 새 파일을 연 뒤 부른다: (로그 폴더, 새 파일, 오늘).
pub(crate) type OnRotate = Box<dyn FnMut(&Path, &Path, Date) + Send>;

pub(crate) struct DailyFile {
    dir: PathBuf,
    prefix: &'static str,
    clock: Arc<dyn Clock>,
    on_rotate: OnRotate,
    date: Date,
    path: PathBuf,
    file: File,
}

impl DailyFile {
    /// 오늘 파일을 바로 연다. 폴더를 못 만들거나 파일을 못 열면 여기서 오류를 낸다 — 쓰기 스레드로 넘어간
    /// 뒤의 오류는 아무도 보지 못한다.
    pub(crate) fn open(
        dir: &Path,
        prefix: &'static str,
        clock: Arc<dyn Clock>,
        on_rotate: OnRotate,
    ) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let date = clock.now().date();
        let path = dir.join(file_name(prefix, date));
        let file = append(&path)?;
        Ok(Self {
            dir: dir.to_owned(),
            prefix,
            clock,
            on_rotate,
            date,
            path,
            file,
        })
    }

    fn roll_if_needed(&mut self) -> io::Result<()> {
        let today = self.clock.now().date();
        if today == self.date {
            return Ok(());
        }
        let path = self.dir.join(file_name(self.prefix, today));
        self.file.flush()?;
        self.file = append(&path)?;
        self.date = today;
        self.path = path;
        (self.on_rotate)(&self.dir, &self.path, today);
        Ok(())
    }
}

impl Write for DailyFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.roll_if_needed()?;
        self.file.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// `<prefix>-YYYYMMDD.log`
pub(crate) fn file_name(prefix: &str, date: Date) -> String {
    format!("{prefix}-{}.log", date.strftime("%Y%m%d"))
}

fn append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}
