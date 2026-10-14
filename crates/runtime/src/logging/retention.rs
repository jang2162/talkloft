//! 로그 파일 보존 (logging.md 「파일과 보존」, 「내용 디버그 모드」).
//!
//! 이 모듈이 지우는 것은 이름 꼴이 맞는 파일뿐이다: 일반 로그 `<app|cli|mcp>-YYYYMMDD.log`, 충돌 기록
//! `crash-YYYYMMDD-HHMMSS[-N].log`, 내용 로그 `content-YYYYMMDD.log`. 로그 폴더에 사람이 둔 다른 파일은
//! 건드리지 않는다.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use jiff::civil::Date;
use jiff::{SignedDuration, Span, Timestamp};
use talkloft_config::config_file::LoggingConfig;

/// 내용 디버그 모드가 꺼진 뒤 내용 로그를 남겨 두는 시간.
pub const CONTENT_GRACE: SignedDuration = SignedDuration::from_hours(24);

/// 일반 로그·충돌 기록의 보존 기준.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retention {
    /// 오늘을 포함해 이만큼의 날짜를 남긴다. 7이면 오늘과 앞 6일.
    pub days: u32,
    /// 일반 로그·충돌 기록을 합친 크기 상한. 넘으면 오래된 것부터 지운다.
    pub max_total_bytes: u64,
}

impl Retention {
    /// `max_total_mb` 는 MiB(1024²)로 센다.
    pub fn from_config(config: &LoggingConfig) -> Self {
        Self {
            days: config.retention_days,
            max_total_bytes: u64::from(config.max_total_mb) * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileClass {
    General,
    Crash,
    Content,
}

/// 이 모듈이 다루는 파일이면 종류와 날짜.
pub(crate) fn classify(name: &str) -> Option<(FileClass, Date)> {
    let stem = name.strip_suffix(".log")?;
    let (prefix, rest) = stem.split_once('-')?;
    let class = match prefix {
        "app" | "cli" | "mcp" => FileClass::General,
        "crash" => FileClass::Crash,
        "content" => FileClass::Content,
        _ => return None,
    };
    let (date, rest) = rest.split_at_checked(8)?;
    let date = parse_date(date)?;
    let tail_ok = match class {
        FileClass::General | FileClass::Content => rest.is_empty(),
        // -HHMMSS 뒤에 같은 초의 두 번째 파일이면 -N 이 붙는다.
        FileClass::Crash => rest.strip_prefix('-').is_some_and(|rest| {
            let (time, n) = rest.split_at_checked(6).unwrap_or(("", ""));
            digits(time)
                && (n.is_empty()
                    || n.strip_prefix('-')
                        .is_some_and(|n| !n.is_empty() && digits(n)))
        }),
    };
    tail_ok.then_some((class, date))
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn parse_date(s: &str) -> Option<Date> {
    if s.len() != 8 || !digits(s) {
        return None;
    }
    Date::strptime("%Y%m%d", s).ok()
}

struct Found {
    path: PathBuf,
    name: String,
    class: FileClass,
    date: Date,
}

fn scan(dir: &Path) -> io::Result<Vec<Found>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((class, date)) = classify(&name) else {
            continue;
        };
        if entry.file_type().is_ok_and(|t| t.is_file()) {
            found.push(Found {
                path: entry.path(),
                name,
                class,
                date,
            });
        }
    }
    found.sort_by(|a, b| (a.date, &a.name).cmp(&(b.date, &b.name)));
    Ok(found)
}

/// 일반 로그·충돌 기록 중 보존 기간이 지난 것을 지우고, 남은 것의 합이 상한을 넘으면 오래된 것부터 지운다.
/// `keep` 은 지우지 않는다(지금 쓰고 있는 파일). 지운 파일을 돌려준다.
///
/// 한 파일을 못 지우면(Windows 에서 다른 프로세스가 열고 있는 등) 건너뛰고 계속한다 — 다음 교체 때 다시 본다.
pub fn prune_logs(
    dir: &Path,
    today: Date,
    retention: &Retention,
    keep: &[&Path],
) -> io::Result<Vec<PathBuf>> {
    // 이 날짜 이하는 기간이 지났다. 계산할 수 없을 만큼 큰 일수면 기간으로는 지우지 않는다.
    let cutoff = Span::new()
        .try_days(i64::from(retention.days))
        .ok()
        .and_then(|span| today.checked_sub(span).ok());
    let kept = |path: &Path| keep.contains(&path);

    let mut deleted = Vec::new();
    let mut survivors = Vec::new();
    for file in scan(dir)?
        .into_iter()
        .filter(|f| f.class != FileClass::Content)
    {
        let expired = cutoff.is_some_and(|cutoff| file.date <= cutoff);
        if expired && !kept(&file.path) && fs::remove_file(&file.path).is_ok() {
            deleted.push(file.path);
        } else {
            let size = fs::metadata(&file.path).map_or(0, |m| m.len());
            survivors.push((file.path, size));
        }
    }

    let mut total: u64 = survivors.iter().map(|(_, size)| size).sum();
    for (path, size) in survivors {
        if total <= retention.max_total_bytes {
            break;
        }
        if kept(&path) || fs::remove_file(&path).is_err() {
            continue;
        }
        total -= size;
        deleted.push(path);
    }
    Ok(deleted)
}

/// 내용 디버그 모드가 꺼지고 [`CONTENT_GRACE`] 가 지난 내용 로그를 지운다. 켜져 있으면(`until` 이 미래) 아무것도
/// 지우지 않는다.
///
/// 꺼진 시각은 `until` 이다. `until` 이 없으면(설정에서 지웠거나 읽을 수 없으면) 언제 꺼졌는지 모르므로
/// 파일을 마지막으로 쓴 시각을 꺼진 시각으로 본다 — 켜져 있던 동안의 마지막 기록 뒤로는 쓰지 않았다.
pub fn prune_content_logs(
    dir: &Path,
    now: Timestamp,
    until: Option<Timestamp>,
) -> io::Result<Vec<PathBuf>> {
    if until.is_some_and(|until| until > now) {
        return Ok(Vec::new());
    }
    let mut deleted = Vec::new();
    for file in scan(dir)?
        .into_iter()
        .filter(|f| f.class == FileClass::Content)
    {
        let off_at = match until {
            Some(until) => Some(until),
            None => fs::metadata(&file.path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| Timestamp::try_from(t).ok()),
        };
        let Some(expires) = off_at.and_then(|t| t.checked_add(CONTENT_GRACE).ok()) else {
            continue;
        };
        if now >= expires && fs::remove_file(&file.path).is_ok() {
            deleted.push(file.path);
        }
    }
    Ok(deleted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use std::collections::BTreeSet;

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn write(dir: &Path, name: &str, bytes: usize) {
        fs::write(dir.join(name), vec![b'x'; bytes]).unwrap();
    }

    fn names(dir: &Path) -> BTreeSet<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    }

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|s| (*s).to_owned()).collect()
    }

    const WEEK: Retention = Retention {
        days: 7,
        max_total_bytes: 1 << 30,
    };

    #[test]
    fn classifies_only_known_names() {
        let d = date(2026, 10, 14);
        assert_eq!(classify("app-20261014.log"), Some((FileClass::General, d)));
        assert_eq!(classify("cli-20261014.log"), Some((FileClass::General, d)));
        assert_eq!(classify("mcp-20261014.log"), Some((FileClass::General, d)));
        assert_eq!(
            classify("content-20261014.log"),
            Some((FileClass::Content, d))
        );
        assert_eq!(
            classify("crash-20261014-093000.log"),
            Some((FileClass::Crash, d))
        );
        assert_eq!(
            classify("crash-20261014-093000-2.log"),
            Some((FileClass::Crash, d))
        );
        for name in [
            "app-2026101.log",
            "app-20261014.txt",
            "app-20261314.log",
            "app-20261014-1.log",
            "other-20261014.log",
            "crash-20261014.log",
            "crash-20261014-0930.log",
            "crash-20261014-093000-.log",
            "crash-20261014-093000-x.log",
            "app.2026-10-14.log",
            "notes.txt",
        ] {
            assert_eq!(classify(name), None, "{name}");
        }
    }

    #[test]
    fn removes_files_older_than_retention_days() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        for name in [
            "app-20261014.log",
            "cli-20261008.log",
            "mcp-20261007.log",
            "crash-20261008-000000.log",
            "crash-20261007-235959.log",
            "content-20261001.log",
            "notes.txt",
        ] {
            write(dir, name, 1);
        }
        let deleted = prune_logs(dir, date(2026, 10, 14), &WEEK, &[]).unwrap();
        assert_eq!(deleted.len(), 2);
        assert_eq!(
            names(dir),
            set(&[
                "app-20261014.log",
                "cli-20261008.log",
                "crash-20261008-000000.log",
                "content-20261001.log",
                "notes.txt",
            ])
        );
    }

    #[test]
    fn removes_oldest_until_total_fits_but_keeps_active_file() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(dir, "app-20261010.log", 40);
        write(dir, "crash-20261011-120000.log", 40);
        write(dir, "cli-20261012.log", 40);
        write(dir, "app-20261014.log", 40);
        // 내용 로그는 크기 합에 넣지 않는다(지우는 규칙이 따로 있다).
        write(dir, "content-20261009.log", 1000);
        let retention = Retention {
            days: 7,
            max_total_bytes: 80,
        };
        let active = dir.join("app-20261014.log");
        prune_logs(dir, date(2026, 10, 14), &retention, &[&active]).unwrap();
        assert_eq!(
            names(dir),
            set(&[
                "cli-20261012.log",
                "app-20261014.log",
                "content-20261009.log"
            ])
        );

        // 지금 쓰는 파일 하나가 상한보다 커도 그 파일은 지우지 않는다.
        write(dir, "app-20261014.log", 500);
        prune_logs(dir, date(2026, 10, 14), &retention, &[&active]).unwrap();
        assert_eq!(
            names(dir),
            set(&["app-20261014.log", "content-20261009.log"])
        );
    }

    #[test]
    fn retention_reads_config_in_mebibytes() {
        let r = Retention::from_config(&LoggingConfig::default());
        assert_eq!(r.days, 7);
        assert_eq!(r.max_total_bytes, 50 * 1024 * 1024);
    }

    #[test]
    fn missing_folder_is_not_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("nope");
        assert!(
            prune_logs(&dir, date(2026, 10, 14), &WEEK, &[])
                .unwrap()
                .is_empty()
        );
        assert!(
            prune_content_logs(&dir, ts("2026-10-14T00:00:00Z"), None)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn content_logs_live_until_24h_after_mode_ends() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(dir, "content-20261013.log", 1);
        write(dir, "app-20261001.log", 1);
        let until = ts("2026-10-13T12:00:00Z");

        // 켜져 있는 동안은 지우지 않는다.
        let now = ts("2026-10-13T11:00:00Z");
        assert!(
            prune_content_logs(dir, now, Some(until))
                .unwrap()
                .is_empty()
        );
        // 꺼지고 24시간이 안 됐다.
        let now = ts("2026-10-14T11:59:59Z");
        assert!(
            prune_content_logs(dir, now, Some(until))
                .unwrap()
                .is_empty()
        );
        // 24시간이 지났다. 일반 로그는 이 함수가 건드리지 않는다.
        let now = ts("2026-10-14T12:00:00Z");
        assert_eq!(prune_content_logs(dir, now, Some(until)).unwrap().len(), 1);
        assert_eq!(names(dir), set(&["app-20261001.log"]));
    }

    #[test]
    fn content_logs_without_until_use_last_write_time() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(dir, "content-20261013.log", 1);
        let written = ts("2026-10-13T08:00:00Z");
        fs::File::options()
            .write(true)
            .open(dir.join("content-20261013.log"))
            .unwrap()
            .set_modified(written.into())
            .unwrap();

        let now = ts("2026-10-14T07:59:59Z");
        assert!(prune_content_logs(dir, now, None).unwrap().is_empty());
        let now = ts("2026-10-14T08:00:00Z");
        assert_eq!(prune_content_logs(dir, now, None).unwrap().len(), 1);
    }
}
