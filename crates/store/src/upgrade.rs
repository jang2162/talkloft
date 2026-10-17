//! 두 DB(기록 DB [`Store`](crate::Store), 설정 DB [`SettingsStore`](crate::SettingsStore))가 함께 쓰는 판 확인과
//! 판을 올리기 전 백업. 규칙은 distribution.md 「버전과 호환」.

use std::io;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::error::{Error, Result};

/// `PRAGMA user_version`.
pub(crate) fn user_version(conn: &Connection) -> Result<u32> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

/// 판을 올리기 전 `<파일>.bak-<이전 판>` 으로 복사한다. 같은 이름이 이미 있으면(올리기가 실패한 뒤 다시 여는
/// 경우 등) 덮지 않고 `-2`, `-3`… 을 붙인다. 이 복사가 실패하면 부르는 쪽은 판을 올리지 않는다.
pub(crate) fn backup_before_upgrade(conn: &Connection, path: &Path, found: u32) -> Result<PathBuf> {
    let target = (1..)
        .map(|n| {
            let suffix = if n == 1 {
                format!(".bak-{found}")
            } else {
                format!(".bak-{found}-{n}")
            };
            with_suffix(path, &suffix)
        })
        .find(|t| !t.exists())
        .expect("an unused name exists");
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

/// 파일 이름 끝에 `suffix` 를 붙인다(`settings.db` → `settings.db-wal`).
pub(crate) fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}
