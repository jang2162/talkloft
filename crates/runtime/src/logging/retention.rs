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
/// `keep`(지금 쓰고 있는 파일)과 오늘 날짜 파일은 어느 기준으로도 지우지 않는다 — `retention_days: 0` 이나
/// 작은 크기 상한이어도 시작할 때 정리가 이제 막 쓰기 시작할 오늘 파일을 지우지 않게 한다. 지운 파일을 돌려준다.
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
    let protected = |file: &Found| file.date == today || keep.contains(&file.path.as_path());

    let mut deleted = Vec::new();
    let mut survivors = Vec::new();
    for file in scan(dir)?
        .into_iter()
        .filter(|f| f.class != FileClass::Content)
    {
        let expired = cutoff.is_some_and(|cutoff| file.date <= cutoff);
        if expired && !protected(&file) && fs::remove_file(&file.path).is_ok() {
            deleted.push(file.path);
        } else {
            let size = fs::metadata(&file.path).map_or(0, |m| m.len());
            survivors.push((file, size));
        }
    }

    let mut total: u64 = survivors.iter().map(|(_, size)| size).sum();
    for (file, size) in survivors {
        if total <= retention.max_total_bytes {
            break;
        }
        if protected(&file) || fs::remove_file(&file.path).is_err() {
            continue;
        }
        total -= size;
        deleted.push(file.path);
    }
    Ok(deleted)
}

/// 꺼진 지 [`CONTENT_GRACE`] 가 지난 내용 로그를 지운다.
///
/// 꺼진 시각은 `until` 과 파일을 마지막으로 쓴 시각 중 늦은 쪽이다. 마지막 기록보다 먼저 꺼졌을 수는 없으므로,
/// 사람이 끝 시각을 지난 기록보다 더 과거로 고쳐 껐어도 마지막 기록 뒤 24시간은 남긴다. `until` 이 없으면(설정에서
/// 지웠거나 읽을 수 없으면) 마지막으로 쓴 시각을 꺼진 시각으로 본다.
///
/// 켜져 있는 동안(`until` 이 미래)에도 마지막으로 쓴 지 [`CONTENT_GRACE`] 가 지난 파일은 지운다. 모드를 다시
/// 켰을 때 이전 세션의 파일이 새 세션이 끝날 때까지 남지 않게 하려는 것이다.
///
/// 오늘(`today`) 날짜 파일은 지우지 않는다. 내용 로그 쓰기는 오늘 파일에만 쓰고 그 파일을 열어 둔 채로 있어, 지우면
/// 같은 날 남은 기록이 지워진 파일로 가서 조용히 사라진다. 오늘 파일은 다음 날 정리 때 같은 규칙으로 본다.
pub fn prune_content_logs(
    dir: &Path,
    now: Timestamp,
    today: Date,
    until: Option<Timestamp>,
) -> io::Result<Vec<PathBuf>> {
    let mut deleted = Vec::new();
    for file in scan(dir)?
        .into_iter()
        .filter(|f| f.class == FileClass::Content && f.date != today)
    {
        let written = fs::metadata(&file.path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| Timestamp::try_from(t).ok());
        let off_at = match until {
            Some(until) if until <= now => Some(written.map_or(until, |w| w.max(until))),
            _ => written,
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
    fn todays_files_survive_zero_retention_and_a_tiny_cap() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(dir, "app-20261013.log", 40);
        write(dir, "crash-20261014-080000.log", 40);
        write(dir, "app-20261014.log", 40);
        let retention = Retention {
            days: 0,
            max_total_bytes: 10,
        };
        // 시작할 때 정리는 쓰기 시작할 파일을 아직 열지 않아 `keep` 이 비어 있다.
        let deleted = prune_logs(dir, date(2026, 10, 14), &retention, &[]).unwrap();
        assert_eq!(deleted, vec![dir.join("app-20261013.log")]);
        assert_eq!(
            names(dir),
            set(&["crash-20261014-080000.log", "app-20261014.log"])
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
            prune_content_logs(&dir, ts("2026-10-14T00:00:00Z"), date(2026, 10, 14), None)
                .unwrap()
                .is_empty()
        );
    }

    /// 시험의 시각은 UTC 라 오늘 날짜도 UTC 로 잡는다.
    fn prune_content(dir: &Path, now: &str, until: Option<&str>) -> Vec<PathBuf> {
        let now = ts(now);
        let today = now.to_zoned(jiff::tz::TimeZone::UTC).date();
        prune_content_logs(dir, now, today, until.map(ts)).unwrap()
    }

    fn written_at(dir: &Path, name: &str, at: &str) {
        write(dir, name, 1);
        fs::File::options()
            .write(true)
            .open(dir.join(name))
            .unwrap()
            .set_modified(ts(at).into())
            .unwrap();
    }

    #[test]
    fn content_logs_live_until_24h_after_mode_ends() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        written_at(dir, "content-20261013.log", "2026-10-13T11:30:00Z");
        write(dir, "app-20261001.log", 1);
        let until = Some("2026-10-13T12:00:00Z");

        // 켜져 있는 동안은 지우지 않는다.
        assert!(prune_content(dir, "2026-10-13T11:45:00Z", until).is_empty());
        // 꺼지고 24시간이 안 됐다.
        assert!(prune_content(dir, "2026-10-14T11:59:59Z", until).is_empty());
        // 24시간이 지났다. 일반 로그는 이 함수가 건드리지 않는다.
        assert_eq!(prune_content(dir, "2026-10-14T12:00:00Z", until).len(), 1);
        assert_eq!(names(dir), set(&["app-20261001.log"]));
    }

    #[test]
    fn a_past_end_time_does_not_predate_the_last_write() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        written_at(dir, "content-20261012.log", "2026-10-12T10:00:00Z");
        // 끝 시각을 마지막 기록보다 훨씬 과거로 고쳐 껐다. 꺼진 시각은 마지막 기록으로 본다.
        let until = Some("2026-10-01T00:00:00Z");
        assert!(prune_content(dir, "2026-10-13T09:59:59Z", until).is_empty());
        assert_eq!(prune_content(dir, "2026-10-13T10:00:00Z", until).len(), 1);
    }

    #[test]
    fn todays_content_log_is_never_pruned() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        // 파일 이름의 날짜(사용자 시간대)와 마지막으로 쓴 시각(UTC)이 하루 넘게 벌어질 수 있다(서머타임·시간대 이동).
        written_at(dir, "content-20261014.log", "2026-10-13T08:00:00Z");
        assert!(prune_content(dir, "2026-10-14T09:00:00Z", None).is_empty());
        assert_eq!(prune_content(dir, "2026-10-15T00:00:00Z", None).len(), 1);
    }

    #[test]
    fn earlier_session_logs_go_while_the_mode_is_on_again() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        // 앞 세션(10-12 09:00~10:00)의 파일과, 10-13 19:00 에 24시간으로 다시 켠 지금 세션의 파일.
        written_at(dir, "content-20261012.log", "2026-10-12T10:00:00Z");
        written_at(dir, "content-20261013.log", "2026-10-13T19:05:00Z");
        let until = Some("2026-10-14T19:00:00Z");

        // 앞 세션 파일은 마지막으로 쓴 지 24시간이 지나 다시 켠 동안에도 지운다.
        assert_eq!(
            prune_content(dir, "2026-10-13T19:30:00Z", until),
            vec![dir.join("content-20261012.log")]
        );
        // 지금 세션의 파일은 세션이 끝나기 직전에도 남는다.
        assert!(prune_content(dir, "2026-10-14T18:59:59Z", until).is_empty());
        assert_eq!(names(dir), set(&["content-20261013.log"]));
    }

    #[test]
    fn content_logs_without_until_use_last_write_time() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        written_at(dir, "content-20261013.log", "2026-10-13T08:00:00Z");
        assert!(prune_content(dir, "2026-10-14T07:59:59Z", None).is_empty());
        assert_eq!(prune_content(dir, "2026-10-14T08:00:00Z", None).len(), 1);
    }
}
