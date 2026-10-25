//! 두 DB(기록 DB [`Store`](crate::Store), 설정 DB [`SettingsStore`](crate::SettingsStore))가 함께 쓰는 판 확인과
//! 판을 올리기 전 백업. 규칙은 distribution.md 「버전과 호환」.

use std::io;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::error::{Error, Result};

/// `PRAGMA user_version`.
pub(crate) fn user_version(conn: &Connection) -> Result<u32> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

/// 판을 올리기 전 `<파일>.bak-<이전 판>` 으로 복사한다. 같은 이름이 이미 있으면(올리기가 실패한 뒤 다시 여는
/// 경우 등) 덮지 않고 `-2`, `-3`… 을 붙인다. 이 복사가 실패하면 부르는 쪽은 판을 올리지 않는다.
///
/// 같은 판의 마지막 백업이 지금 원본과 내용이 같으면 새로 만들지 않고 그 백업을 돌려준다(D-41). 판 올리기가
/// 계속 실패해 열 때마다 같은 내용의 백업이 쌓이는 것을 막는다. 같은지는 [`same_content`] 로 본다.
pub(crate) fn backup_before_upgrade(conn: &Connection, path: &Path, found: u32) -> Result<PathBuf> {
    let names = (1..).map(|n| {
        let suffix = if n == 1 {
            format!(".bak-{found}")
        } else {
            format!(".bak-{found}-{n}")
        };
        with_suffix(path, &suffix)
    });
    let mut last = None;
    let mut target = None;
    for name in names {
        if name.exists() {
            last = Some(name);
        } else {
            target = Some(name);
            break;
        }
    }
    let target = target.expect("an unused name exists");
    if let Some(last) = last
        && backup_matches(conn, &last)
    {
        return Ok(last);
    }
    // 파일 복사는 WAL 에만 있는 커밋을 빠뜨린다. `VACUUM INTO` 는 WAL 까지 합친 한 시점의 DB를 새 파일에 쓴다.
    let target_str = target.to_str().ok_or_else(|| {
        Error::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "database path is not UTF-8",
        ))
    })?;
    conn.execute("VACUUM INTO ?1", [target_str])?;
    Ok(target)
}

/// 백업 파일이 `conn` 과 내용이 같은가. 열거나 읽다 실패하면(손상된 백업, 사람이 둔 다른 파일) 다르다고 본다 —
/// 그러면 새 백업을 만들므로 틀려도 백업이 하나 더 생길 뿐이다.
fn backup_matches(conn: &Connection, backup: &Path) -> bool {
    // 백업은 아무도 쓰지 않는 파일이라 `immutable` 로 잠금 없이 읽는다. `VACUUM INTO` 가 만든 파일은 WAL 이 아니라
    // 어느 쪽이든 옆에 `-wal`·`-shm` 이 생기지 않는다.
    let Some(uri) = backup
        .to_str()
        .map(|p| format!("file:{}?immutable=1", uri_path(p)))
    else {
        return false;
    };
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    Connection::open_with_flags(uri, flags)
        .and_then(|old| same_content(conn, &old))
        .unwrap_or(false)
}

/// URI 의 경로 자리에 넣을 수 있게 `%`·`?`·`#` 을 이스케이프한다(sqlite.org/uri.html).
fn uri_path(path: &str) -> String {
    path.replace('%', "%25")
        .replace('?', "%3f")
        .replace('#', "%23")
}

/// 두 DB의 내용이 같은가: `user_version`, 스키마(`sqlite_schema` 의 종류·이름·SQL), 모든 테이블의 행을 값으로
/// 비교한다. 행은 모든 열로 정렬해 차례로 맞춘다 — `VACUUM INTO` 는 정수 기본 키가 없는 테이블의 rowid 를 바꿀
/// 수 있어 rowid 로는 맞출 수 없다. 백업은 VACUUM 한 사본이라 파일 바이트·크기가 원본과 달라 파일로는 비교하지
/// 않는다. 쓰지 않고 읽기만 한다.
pub(crate) fn same_content(a: &Connection, b: &Connection) -> rusqlite::Result<bool> {
    let version = |c: &Connection| c.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0));
    if version(a)? != version(b)? {
        return Ok(false);
    }
    let schema = |c: &Connection| -> rusqlite::Result<Vec<(String, String, Option<String>)>> {
        c.prepare("SELECT type, name, sql FROM sqlite_schema ORDER BY type, name")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect()
    };
    let tables = schema(a)?;
    if tables != schema(b)? {
        return Ok(false);
    }
    for (_, name, _) in tables.iter().filter(|(kind, _, _)| kind == "table") {
        let quoted = format!("\"{}\"", name.replace('"', "\"\""));
        let columns = a
            .prepare(&format!("SELECT * FROM {quoted}"))?
            .column_count();
        let order = (1..=columns)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!("SELECT * FROM {quoted} ORDER BY {order}");
        let (mut sa, mut sb) = (a.prepare(&sql)?, b.prepare(&sql)?);
        let (mut ra, mut rb) = (sa.query([])?, sb.query([])?);
        loop {
            match (ra.next()?, rb.next()?) {
                (None, None) => break,
                (Some(x), Some(y)) => {
                    for i in 0..columns {
                        if x.get_ref(i)? != y.get_ref(i)? {
                            return Ok(false);
                        }
                    }
                }
                _ => return Ok(false),
            }
        }
    }
    Ok(true)
}

/// 파일 이름 끝에 `suffix` 를 붙인다(`settings.db` → `settings.db-wal`).
pub(crate) fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}
