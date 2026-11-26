//! 토큰 저장소: SQLite 파일 하나(`relay.db`, D-74 「릴레이는 무엇인가」). 서버와 관리 하위 명령(`token create`·
//! `list`·`revoke`)이 같은 파일을 함께 연다(WAL).

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::{Connection, OptionalExtension, params};
use rusqlite_migration::{M, Migrations};

use crate::token;

const MIGRATION_SLICE: &[M<'static>] = &[M::up(include_str!("migrations/0001_init.sql"))];
const MIGRATIONS: Migrations<'static> = Migrations::from_slice(MIGRATION_SLICE);

/// `last_used_at` 을 이보다 잦게 고쳐 쓰지 않는다. 조각 요청마다 쓰기가 하나 더 생기지 않게 한다.
const LAST_USED_GRANULARITY_MS: i64 = 60_000;

/// DB 파일 이름. 데이터 폴더 안에 둔다.
pub const DB_FILE: &str = "relay.db";

/// 토큰 이름(기기 이름)의 글자 수 상한.
pub const MAX_NAME_CHARS: usize = 64;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("a token named `{0}` already exists")]
    NameTaken(String),
    #[error("no token named `{0}`")]
    NotFound(String),
    #[error("token name must be 1 to {MAX_NAME_CHARS} characters without control characters")]
    BadName,
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Migration(#[from] rusqlite_migration::Error),
    #[error("cannot create the data directory: {0}")]
    Io(#[from] std::io::Error),
    #[error("secure random source is unavailable: {0}")]
    Random(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// 관리 명령의 토큰 목록 한 줄. 토큰 값은 없다(해시만 있으므로 다시 보일 수 없다).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenInfo {
    pub name: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

/// 만든 토큰. 값은 이때 한 번만 평문으로 있다.
#[derive(Clone, PartialEq, Eq)]
pub struct Created {
    pub name: String,
    pub token: String,
}

impl std::fmt::Debug for Created {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Created")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    /// 데이터 폴더의 DB 를 연다(없으면 만든다).
    pub fn open_in(data_dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(data_dir)?;
        Self::open(&data_dir.join(DB_FILE))
    }

    pub fn open(path: &Path) -> Result<Self> {
        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        MIGRATIONS.to_latest(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// 새 토큰. 같은 이름이 있으면 거절한다(다시 만들려면 먼저 해제한다).
    pub fn create(&self, name: &str, now: i64) -> Result<Created> {
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > MAX_NAME_CHARS
            || name.chars().any(char::is_control)
        {
            return Err(Error::BadName);
        }
        let token = token::generate()?;
        let inserted = self.conn().execute(
            "INSERT INTO token (name, token_hash, created_at) VALUES (?1, ?2, ?3) ON CONFLICT (name) DO NOTHING",
            params![name, token::hash(&token), now],
        )?;
        if inserted == 0 {
            return Err(Error::NameTaken(name.to_owned()));
        }
        Ok(Created {
            name: name.to_owned(),
            token,
        })
    }

    pub fn list(&self) -> Result<Vec<TokenInfo>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT name, created_at, last_used_at FROM token ORDER BY created_at, name",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TokenInfo {
                name: r.get(0)?,
                created_at: r.get(1)?,
                last_used_at: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 토큰을 해제한다: 줄을 지워 해시가 남지 않는다. 그 토큰으로 이미 열린 세션은 다음 요청에서 401 이다(세션의
    /// 요청마다 토큰을 다시 본다).
    pub fn revoke(&self, name: &str) -> Result<()> {
        let deleted = self
            .conn()
            .execute("DELETE FROM token WHERE name = ?1", params![name.trim()])?;
        if deleted == 0 {
            return Err(Error::NotFound(name.trim().to_owned()));
        }
        Ok(())
    }

    /// 토큰이 맞으면 그 이름. 해제한 토큰은 줄이 없으므로 맞지 않는다.
    pub fn authenticate(&self, token: &str, now: i64) -> Result<Option<String>> {
        let hash = token::hash(token);
        let conn = self.conn();
        let found: Option<(String, Option<i64>)> = conn
            .query_row(
                "SELECT name, last_used_at FROM token WHERE token_hash = ?1",
                params![hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((name, last_used)) = found else {
            return Ok(None);
        };
        if last_used.is_none_or(|t| now - t >= LAST_USED_GRANULARITY_MS) {
            conn.execute(
                "UPDATE token SET last_used_at = ?1 WHERE name = ?2",
                params![now, name],
            )?;
        }
        Ok(Some(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> (tempfile::TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open_in(dir.path()).unwrap();
        (dir, db)
    }

    #[test]
    fn tokens_are_stored_as_hashes_and_revoking_deletes_the_hash() {
        let (dir, db) = db();
        let created = db.create("pixel", 1_000).unwrap();
        assert!(talkloft_relay_proto::is_token(&created.token));
        assert_eq!(
            db.authenticate(&created.token, 2_000).unwrap().as_deref(),
            Some("pixel")
        );
        assert_eq!(
            db.authenticate("not-the-token-at-all", 2_000).unwrap(),
            None
        );

        // 파일에는 토큰 글자가 없다.
        drop(db);
        let bytes = std::fs::read(dir.path().join(DB_FILE)).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let wal = std::fs::read(dir.path().join(format!("{DB_FILE}-wal"))).unwrap_or_default();
        assert!(!text.contains(&created.token));
        assert!(!String::from_utf8_lossy(&wal).contains(&created.token));

        let db = Db::open_in(dir.path()).unwrap();
        db.revoke("pixel").unwrap();
        assert_eq!(db.authenticate(&created.token, 3_000).unwrap(), None);
        let rows: i64 = db
            .conn()
            .query_row("SELECT count(*) FROM token", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 0);
        assert!(matches!(db.revoke("pixel"), Err(Error::NotFound(_))));
    }

    #[test]
    fn names_are_unique_and_checked() {
        let (_dir, db) = db();
        db.create("laptop", 1).unwrap();
        assert!(matches!(db.create("laptop", 2), Err(Error::NameTaken(_))));
        assert!(matches!(db.create("  ", 2), Err(Error::BadName)));
        assert!(matches!(db.create("a\nb", 2), Err(Error::BadName)));
        assert!(matches!(db.create(&"x".repeat(65), 2), Err(Error::BadName)));
        let list = db.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "laptop");
        assert_eq!(list[0].last_used_at, None);
    }

    #[test]
    fn last_use_is_written_at_most_once_a_minute() {
        let (_dir, db) = db();
        let created = db.create("phone", 0).unwrap();
        db.authenticate(&created.token, 100).unwrap();
        db.authenticate(&created.token, 30_000).unwrap();
        assert_eq!(db.list().unwrap()[0].last_used_at, Some(100));
        db.authenticate(&created.token, 70_000).unwrap();
        assert_eq!(db.list().unwrap()[0].last_used_at, Some(70_000));
    }
}
