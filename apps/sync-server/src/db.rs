//! 서버 저장소: SQLite 파일 하나(D-71 「서버」). 푸시·풀의 규칙은 docs/guides/design/sync.md 「서버 규칙」이 원본이고,
//! `talkloft_sync::MemoryServer` 가 같은 규칙의 시험용 구현이다.

mod limits;
mod usage;

use std::fs::TryLockError;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use rusqlite_migration::{M, Migrations};
use talkloft_sync_proto::{
    Accepted, DeviceInfo, Envelope, LINK_TOKEN_TTL_MS, MAX_PAGE_CHARS, MAX_ROWS_PER_REQUEST,
    PROTOCOL_VERSION, PullResponse, PulledRow, PushResponse, PushRow, Rejected, Seq, WrappedKey,
};

use crate::token;

pub use limits::{AccountLimits, LimitKind};
pub use usage::{
    DayKey, TokenCounts, UpstreamCounts, UpstreamKey, UpstreamRow, UsageBatch, UsageCounts,
    UsageOwner, UsageRange,
};

const MIGRATION_SLICE: &[M<'static>] = &[
    M::up(include_str!("migrations/0001_init.sql")),
    M::up(include_str!("migrations/0002_key_rotation.sql")),
    M::up(include_str!("migrations/0003_unified_server.sql")),
    M::up(include_str!("migrations/0004_account_org.sql")),
    M::up(include_str!("migrations/0005_usage.sql")),
    M::up(include_str!("migrations/0006_account_limit.sql")),
    M::up(include_str!("migrations/0007_sync_limits.sql")),
];
const MIGRATIONS: Migrations<'static> = Migrations::from_slice(MIGRATION_SLICE);

/// 이 서버가 아는 DB 판(`user_version`).
pub const SCHEMA_VERSION: u32 = MIGRATION_SLICE.len() as u32;

/// 이 서버가 읽고 쓰는 테이블과 열. 더 새 판의 DB 를 열 때 이것이 모두 남아 있는지 본다([`check_newer`]).
/// 마이그레이션으로 열을 더하면 여기에도 더한다(시험이 견준다).
const USED_COLUMNS: &[(&str, &str)] = &[
    (
        "account",
        "id, created_at, last_seq, recovery_key, key_version, key_check, key_changed_at, name, relay_enabled, org_id, storage_bytes, storage_grace",
    ),
    (
        "device",
        "account_id, id, name, token_hash, connected_at, last_seen_at, revoked_at, access",
    ),
    (
        "invite",
        "id, code_hash, note, created_at, expires_at, used_at, account_id, recover_account_id, account_name, relay_enabled",
    ),
    (
        "link_token",
        "token_hash, account_id, created_by, expires_at",
    ),
    (
        "envelope",
        "account_id, row_id, seq, collection, key_version, nonce, ciphertext",
    ),
    ("admin_key", "id, key_hash, created_at"),
    ("account_limit", "account_id, kind, value"),
    (
        "usage_day",
        "account_id, device_id, day, utterances, gateway_requests, sync_requests, audio_ms, input_tokens, output_tokens, estimated_input_tokens, estimated_output_tokens",
    ),
    (
        "upstream_day",
        "account_id, device_id, day, role, upstream, model, calls, failed_calls, unknown_token_calls, audio_ms, input_tokens, output_tokens, estimated_input_tokens, estimated_output_tokens",
    ),
];

/// 조직 기능이 나오기 전의 하나뿐인 조직. 다른 서비스와 같은 값이다(D-99). 4판 마이그레이션의 기본값과 같다.
pub const DEFAULT_ORG_ID: &str = "00000000-0000-7000-8000-000000000001";

/// 계정마다 살아 있는 연결 토큰 수.
pub const MAX_LINK_TOKENS: u32 = 10;

/// 저장 한도를 넘은 계정이 지우기 표시와 다시 봉하기로 늘릴 수 있는 양(행마다). 지운 행은 본문을 품은 채 지운 때를 더해
/// 몇 글자 길어진다.
pub const STORAGE_GRACE_PER_ROW: u64 = 64;

/// 다른 프로세스의 쓰기(관리 명령)를 기다리는 시간.
const WRITE_WAIT: Duration = Duration::from_secs(5);

/// `last_seen_at` 을 이보다 잦게 고쳐 쓰지 않는다. 요청마다 쓰기가 하나 더 생기지 않게 한다.
const LAST_SEEN_GRANULARITY_MS: i64 = 60_000;

/// DB 파일 이름. 데이터 폴더 안에 둔다.
pub const DB_FILE: &str = "server.db";

/// 동기화 서버만 따로 띄우던 때의 DB 파일 이름. 옮길 때 원본으로 읽는다(D-91 「배포와 옮기기」).
pub const LEGACY_DB_FILE: &str = "sync.db";

/// 계정·릴레이 기기 이름의 글자 수 상한.
pub const MAX_NAME_CHARS: usize = 64;

/// 릴레이 기기를 앱의 기기 목록에 보낼 때 이름 뒤에 붙인다 — 와이어에 종류 칸이 없다(D-91).
const RELAY_NAME_SUFFIX: &str = " · relay";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// 초대 코드·연결 토큰이 없거나, 썼거나, 지났다.
    #[error("invite code or link token is unknown, used or expired")]
    InvalidCode,
    #[error("not found")]
    NotFound,
    /// 봉투·복구본의 키 판이 계정의 지금 키 판보다 낮다(다른 기기가 키를 바꿨다, D-79).
    #[error("the account's sync key has changed")]
    StaleKey,
    /// 봉투의 키 판이 계정의 지금 키 판보다 높다(키 판을 올리지 않고 새 키로 잠갔다).
    #[error("envelope key version is newer than the account's key version")]
    UnknownKeyVersion,
    /// 키 판 올리기가 지금 판에서 시작하지 않았다(다른 기기가 먼저 바꿨다).
    #[error("the account's sync key was changed by another device")]
    KeyConflict,
    /// 복구 초대의 계정에 복구본이 없다.
    #[error("the account has no recovery key")]
    NoRecoveryKey,
    #[error("name must be 1 to {MAX_NAME_CHARS} characters without control characters")]
    BadName,
    /// 동기화 기기는 다른 계정으로 옮기지 못한다 — 동기화 키가 계정의 것이다.
    #[error("only relay-only devices can be moved to another account")]
    NotRelayDevice,
    /// 저장 한도를 넘은 계정이 더 늘리려 했다.
    #[error("the account has used up its storage limit")]
    StorageLimit,
    /// 기기 수가 한도에 닿은 계정에 새 기기를 붙이려 했다. 코드는 쓰지 않는다.
    #[error("the account has reached its device limit")]
    DeviceLimit,
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Migration(#[from] rusqlite_migration::Error),
    /// 판을 올리지 않고 열려 했는데 DB 가 옛 판이다(없는 DB 는 0판).
    #[error(
        "the database is at version {current} and this server needs version {}; run `talkloft-server migrate`",
        SCHEMA_VERSION
    )]
    PendingMigrations { current: u32 },
    /// 더 새 서버가 판을 올린 DB 다. 여는 것은 되지만 판을 올리지는 않는다.
    #[error(
        "the database is at version {current}, newer than this server's version {}; use the newer server to migrate it",
        SCHEMA_VERSION
    )]
    NewerDatabase { current: u32 },
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("cannot create the data directory: {0}")]
    Io(#[from] std::io::Error),
    #[error("gave up waiting for another process to release the database lock file {}", lock.display())]
    OpenTimeout { lock: std::path::PathBuf },
    #[error("cannot lock the database lock file {}: {source}", lock.display())]
    Lock {
        lock: std::path::PathBuf,
        source: std::io::Error,
    },
    #[error("secure random source is unavailable: {0}")]
    Random(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// 인증된 기기 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Authed {
    pub account_id: String,
    pub device_id: String,
}

/// 기기가 쓸 수 있는 범위. DB 에는 `full`·`relay`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// 동기화와 릴레이(계정이 허용하면).
    Full,
    /// 릴레이만.
    Relay,
}

/// 새 계정 초대에 적는 값.
#[derive(Clone, Copy, Debug)]
pub struct NewInvite<'a> {
    /// 생길 계정의 이름. 비면 메모, 메모도 비면 계정 ID 앞 8자.
    pub account_name: &'a str,
    pub note: &'a str,
    pub relay_enabled: bool,
    pub ttl_ms: i64,
}

/// 기기를 붙인 결과. 토큰은 이때 한 번만 평문으로 있다.
#[derive(Clone, PartialEq, Eq)]
pub struct Connected {
    pub account_id: String,
    pub device_token: String,
}

impl std::fmt::Debug for Connected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connected")
            .field("account_id", &self.account_id)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteInfo {
    pub id: String,
    pub note: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub used_at: Option<i64>,
    pub account_id: Option<String>,
    /// 복구 초대면 되찾을 계정. 새 계정 초대는 `None`.
    pub recover_account_id: Option<String>,
    pub account_name: String,
    pub relay_enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountInfo {
    pub id: String,
    pub created_at: i64,
    pub devices: u64,
    pub rows: u64,
    pub last_seq: Seq,
    pub has_recovery_key: bool,
    pub key_version: u32,
    pub name: String,
    pub relay_enabled: bool,
    /// 해제하지 않은 기기 가운데 가장 늦게 접속한 때. 기기가 없으면 `None`.
    pub last_seen_at: Option<i64>,
    /// 저장 한도가 보는 바이트.
    pub storage_bytes: u64,
}

/// 관리 명령의 기기 목록 한 줄(해제한 기기 포함).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceRow {
    pub account_id: String,
    pub id: String,
    pub name: String,
    pub connected_at: i64,
    pub last_seen_at: i64,
    pub revoked_at: Option<i64>,
    pub access: Access,
}

/// 연결 하나를 잠가 쓴다. 서버는 계정이 소수라 쓰기를 한 줄로 세워도 충분하고, 그래야 한 계정의 순번 매기기가
/// 트랜잭션 하나 안에서 끝난다.
pub struct Db {
    /// 콘솔과 명령의 집계만 쓰는 읽기 연결. 한 달을 더하는 동안 푸시(`conn`)도 토큰 확인(`reader`)도 기다리지 않는다.
    reports: Mutex<Connection>,
    /// 읽기만 하는 연결. 토큰 확인과 [`readiness`](Self::readiness) 가 쓴다 — 큰 푸시나 사용량 쓰기가 `conn` 을 쥔 동안에도
    /// 받아쓰기의 조각과 상태 확인이 기다리지 않는다. `conn` 보다 먼저 닫혀야 마지막 연결이 WAL 을 정리한다(칸 순서대로
    /// 버려진다).
    reader: Mutex<Connection>,
    conn: Mutex<Connection>,
    /// `last_seen_at` 쓰기 실패를 마지막으로 경고한 때. 실패가 이어지면 요청마다 다시 쓰게 되므로 경고를 솎는다.
    seen_warned_at: AtomicI64,
}

impl Db {
    /// 데이터 폴더의 DB 를 연다(없으면 만든다). 서버와 관리 명령이 같은 파일을 함께 열 수 있다(WAL).
    pub fn open_in(data_dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(data_dir)?;
        Self::open(&data_dir.join(DB_FILE))
    }

    pub fn open(path: &Path) -> Result<Self> {
        Self::open_as(path, true)
    }

    /// 데이터 폴더의 DB 를 판을 올리지 않고 연다. 옛 판이거나 없으면 [`Error::PendingMigrations`] 이고 아무것도 만들지
    /// 않는다.
    pub fn open_migrated_in(data_dir: &Path) -> Result<Self> {
        let path = data_dir.join(DB_FILE);
        if !path.try_exists()? {
            return Err(Error::PendingMigrations { current: 0 });
        }
        Self::open_as(&path, false)
    }

    fn open_as(path: &Path, migrate: bool) -> Result<Self> {
        // WAL 전환과 판 올리기는 `busy_timeout` 으로 겹침을 견디지 못한다. 전환은 기다리지 않고 「database is locked」
        // 를 내고, `to_latest` 는 판 번호를 트랜잭션 밖에서 읽어 둘이 같은 마이그레이션을 돈다. 돌려줄 때 푼다.
        let _opening = lock_for_opening(path, OPEN_WAIT)?;
        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.busy_timeout(WRITE_WAIT)?;
        let current = user_version(&conn)?;
        if current > SCHEMA_VERSION {
            check_newer(&conn)?;
            tracing::warn!(
                database = current,
                server = SCHEMA_VERSION,
                "the database was migrated by a newer server; using it as it is"
            );
        } else if migrate {
            MIGRATIONS.to_latest(&mut conn)?;
        } else if current < SCHEMA_VERSION {
            return Err(Error::PendingMigrations { current });
        }
        let read_only = || -> Result<Mutex<Connection>> {
            let reader = Connection::open(path)?;
            reader.pragma_update(None, "query_only", true)?;
            reader.busy_timeout(Duration::from_secs(1))?;
            Ok(Mutex::new(reader))
        };
        Ok(Self {
            reports: read_only()?,
            reader: read_only()?,
            conn: Mutex::new(conn),
            seen_warned_at: AtomicI64::new(0),
        })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn reader(&self) -> MutexGuard<'_, Connection> {
        self.reader.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn reports(&self) -> MutexGuard<'_, Connection> {
        self.reports.lock().unwrap_or_else(|p| p.into_inner())
    }

    // ---- 판 ----

    /// 요청을 받을 수 있는가. 컨테이너의 `/ready` 가 되풀이해 묻는다.
    pub fn readiness(&self) -> Readiness {
        let conn = self.reader();
        let read = || -> rusqlite::Result<u32> {
            conn.query_row(
                "SELECT count(*) FROM (SELECT 1 FROM account LIMIT 1)",
                [],
                |_| Ok(()),
            )?;
            conn.query_row("PRAGMA user_version", [], |r| r.get(0))
        };
        let version = read();
        Readiness {
            database: version.is_ok(),
            migrations: version.is_ok_and(|v| v >= SCHEMA_VERSION),
        }
    }

    // ---- 초대 ----

    /// 새 계정 초대를 만든다. 돌려주는 코드는 이때만 평문으로 있다(DB 에는 해시).
    pub fn create_invite(&self, now: i64, new: &NewInvite<'_>) -> Result<(InviteInfo, String)> {
        let account_name = match new.account_name.trim() {
            "" => "",
            name => check_name(name)?,
        };
        let new = NewInvite {
            account_name,
            ..*new
        };
        self.insert_invite(now, &new, None)
    }

    /// 기존 계정의 복구 초대를 만든다(모든 기기를 잃었을 때, D-71 「복구본」). 새 기기가 이 초대로 그 계정에 붙고
    /// 복구 암호문구로 동기화 키를 연다. 계정이 없으면 [`Error::NotFound`]. 복구본이 없어도 만든다 — 붙을 때 거절한다.
    pub fn create_recovery_invite(
        &self,
        account_id: &str,
        now: i64,
        ttl_ms: i64,
        note: &str,
    ) -> Result<(InviteInfo, String)> {
        let exists: Option<i64> = self
            .conn()
            .query_row(
                "SELECT 1 FROM account WHERE id = ?1",
                params![account_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(Error::NotFound);
        }
        // 복구 초대는 계정을 만들지 않으므로 이름과 릴레이 허용을 싣지 않는다.
        let new = NewInvite {
            account_name: "",
            note,
            relay_enabled: false,
            ttl_ms,
        };
        self.insert_invite(now, &new, Some(account_id))
    }

    fn insert_invite(
        &self,
        now: i64,
        new: &NewInvite<'_>,
        recover: Option<&str>,
    ) -> Result<(InviteInfo, String)> {
        let code = token::generate()?;
        let info = InviteInfo {
            id: ulid::Ulid::generate().to_string(),
            note: new.note.to_owned(),
            created_at: now,
            expires_at: now.saturating_add(new.ttl_ms),
            used_at: None,
            account_id: None,
            recover_account_id: recover.map(str::to_owned),
            account_name: new.account_name.to_owned(),
            relay_enabled: new.relay_enabled,
        };
        self.conn().execute(
            "INSERT INTO invite
               (id, code_hash, note, created_at, expires_at, recover_account_id, account_name, relay_enabled)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                info.id,
                token::hash(&code),
                info.note,
                info.created_at,
                info.expires_at,
                info.recover_account_id,
                info.account_name,
                info.relay_enabled
            ],
        )?;
        Ok((info, code))
    }

    pub fn invites(&self) -> Result<Vec<InviteInfo>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, note, created_at, expires_at, used_at, account_id, recover_account_id,
               account_name, relay_enabled
             FROM invite ORDER BY created_at, id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(InviteInfo {
                id: r.get(0)?,
                note: r.get(1)?,
                created_at: r.get(2)?,
                expires_at: r.get(3)?,
                used_at: r.get(4)?,
                account_id: r.get(5)?,
                recover_account_id: r.get(6)?,
                account_name: r.get(7)?,
                relay_enabled: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// 초대를 지운다(쓰지 않은 것은 더 쓰지 못하게 된다). 이미 쓴 초대를 지워도 그 계정은 남는다.
    pub fn delete_invite(&self, id: &str) -> Result<()> {
        let n = self
            .conn()
            .execute("DELETE FROM invite WHERE id = ?1", params![id])?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// 초대 코드로 새 계정을 만들고 첫 기기를 붙인다. 초대는 한 번만 쓴다.
    pub fn redeem_invite(
        &self,
        code: &str,
        device_id: &str,
        device_name: &str,
        now: i64,
    ) -> Result<Connected> {
        self.look_up_code(
            "SELECT 1 FROM invite
             WHERE code_hash = ?1 AND used_at IS NULL AND expires_at > ?2 AND recover_account_id IS NULL",
            code,
            now,
        )?;
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let invite: Option<(String, String, String, bool)> = tx
            .query_row(
                "SELECT id, account_name, note, relay_enabled FROM invite
                 WHERE code_hash = ?1 AND used_at IS NULL AND expires_at > ?2 AND recover_account_id IS NULL",
                params![token::hash(code), now],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((invite, account_name, note, relay_enabled)) = invite else {
            return Err(Error::InvalidCode);
        };
        let account_id = ulid::Ulid::generate().to_string();
        let name = invited_name(&account_name, &note, &account_id);
        insert_account(&tx, DEFAULT_ORG_ID, &account_id, &name, relay_enabled, now)?;
        tx.execute(
            "UPDATE invite SET used_at = ?1, account_id = ?2 WHERE id = ?3",
            params![now, account_id, invite],
        )?;
        let device_token = attach_device(&tx, &account_id, device_id, device_name, now)?;
        tx.commit()?;
        Ok(Connected {
            account_id,
            device_token,
        })
    }

    /// 복구 초대 코드로 기기를 그 계정에 붙인다. 초대는 한 번만 쓴다. 그 계정에 복구본이 없으면 초대를 쓰지 않고
    /// [`Error::NoRecoveryKey`] — 붙어도 키를 되찾을 길이 없다.
    pub fn redeem_recovery(
        &self,
        code: &str,
        device_id: &str,
        device_name: &str,
        now: i64,
    ) -> Result<Connected> {
        self.look_up_code(
            "SELECT 1 FROM invite
             WHERE code_hash = ?1 AND used_at IS NULL AND expires_at > ?2 AND recover_account_id IS NOT NULL",
            code,
            now,
        )?;
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let found: Option<(String, String, bool)> = tx
            .query_row(
                "SELECT i.id, a.id, a.recovery_key IS NOT NULL FROM invite i
                 JOIN account a ON a.id = i.recover_account_id
                 WHERE i.code_hash = ?1 AND i.used_at IS NULL AND i.expires_at > ?2",
                params![token::hash(code), now],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((invite, account_id, has_recovery)) = found else {
            return Err(Error::InvalidCode);
        };
        if !has_recovery {
            return Err(Error::NoRecoveryKey);
        }
        tx.execute(
            "UPDATE invite SET used_at = ?1 WHERE id = ?2",
            params![now, invite],
        )?;
        let device_token = attach_device(&tx, &account_id, device_id, device_name, now)?;
        tx.commit()?;
        Ok(Connected {
            account_id,
            device_token,
        })
    }

    /// 쓸 수 없는 코드는 읽기만으로 거절한다. 쓸 수 있는 코드는 쓰는 트랜잭션이 다시 본다.
    fn look_up_code(&self, sql: &str, code: &str, now: i64) -> Result<()> {
        let found: Option<i64> = self
            .reader()
            .query_row(sql, params![token::hash(code), now], |r| r.get(0))
            .optional()?;
        found.map(|_| ()).ok_or(Error::InvalidCode)
    }

    // ---- 연결 토큰 ----

    /// 인증된 기기가 새 기기에 건넬 일회용 연결 토큰을 만든다. 돌려주는 값: (토큰, 만료 시각).
    pub fn create_link_token(&self, by: &Authed, now: i64) -> Result<(String, i64)> {
        let link = token::generate()?;
        let expires_at = now + LINK_TOKEN_TTL_MS;
        let conn = self.conn();
        conn.execute(
            "DELETE FROM link_token WHERE expires_at <= ?1",
            params![now],
        )?;
        conn.execute(
            "INSERT INTO link_token (token_hash, account_id, created_by, expires_at) VALUES (?1, ?2, ?3, ?4)",
            params![token::hash(&link), by.account_id, by.device_id, expires_at],
        )?;
        // 살아 있는 토큰은 계정마다 마지막 몇 개다. 앱은 연결 창을 열 때마다 하나를 만든다.
        conn.execute(
            "DELETE FROM link_token WHERE account_id = ?1 AND token_hash NOT IN (
               SELECT token_hash FROM link_token WHERE account_id = ?1
               ORDER BY expires_at DESC, rowid DESC LIMIT ?2)",
            params![by.account_id, MAX_LINK_TOKENS],
        )?;
        Ok((link, expires_at))
    }

    /// 연결 토큰으로 기기를 그 계정에 붙인다. 토큰은 쓰면 지운다.
    pub fn redeem_link(
        &self,
        code: &str,
        device_id: &str,
        device_name: &str,
        now: i64,
    ) -> Result<Connected> {
        self.look_up_code(
            "SELECT 1 FROM link_token WHERE token_hash = ?1 AND expires_at > ?2",
            code,
            now,
        )?;
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let hash = token::hash(code);
        let account_id: Option<String> = tx
            .query_row(
                "SELECT account_id FROM link_token WHERE token_hash = ?1 AND expires_at > ?2",
                params![hash, now],
                |r| r.get(0),
            )
            .optional()?;
        let Some(account_id) = account_id else {
            return Err(Error::InvalidCode);
        };
        check_device_room(&tx, &account_id, device_id)?;
        tx.execute(
            "DELETE FROM link_token WHERE token_hash = ?1",
            params![hash],
        )?;
        let device_token = attach_device(&tx, &account_id, device_id, device_name, now)?;
        tx.commit()?;
        Ok(Connected {
            account_id,
            device_token,
        })
    }

    // ---- 기기 ----

    /// 동기화 인증: 기기 토큰으로 `full` 기기를 찾는다. 해제한 기기·릴레이 기기·모르는 토큰은 `None`.
    pub fn authenticate(&self, device_token: &str, now: i64) -> Result<Option<Authed>> {
        self.find_device(
            "SELECT account_id, id, last_seen_at FROM device
             WHERE token_hash = ?1 AND revoked_at IS NULL AND access = 'full'",
            device_token,
            now,
        )
    }

    /// 릴레이 인증: 계정이 릴레이를 허용하면 두 종류의 기기를 모두 받는다.
    pub fn authenticate_relay(&self, device_token: &str, now: i64) -> Result<Option<Authed>> {
        self.find_device(
            "SELECT d.account_id, d.id, d.last_seen_at FROM device d JOIN account a ON a.id = d.account_id
             WHERE d.token_hash = ?1 AND d.revoked_at IS NULL AND a.relay_enabled",
            device_token,
            now,
        )
    }

    fn find_device(&self, sql: &str, device_token: &str, now: i64) -> Result<Option<Authed>> {
        let found: Option<(String, String, i64)> = self
            .reader()
            .query_row(sql, params![token::hash(device_token)], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        let Some((account_id, device_id, last_seen)) = found else {
            return Ok(None);
        };
        // 디스크가 차는 때처럼 쓰기만 안 되어도 받아쓰기와 동기화는 이어져야 한다.
        if now - last_seen >= LAST_SEEN_GRANULARITY_MS
            && let Err(e) = self.touch_device(&account_id, &device_id, now)
            && now - self.seen_warned_at.load(Ordering::Relaxed) >= LAST_SEEN_GRANULARITY_MS
        {
            self.seen_warned_at.store(now, Ordering::Relaxed);
            tracing::warn!(error = %e, "cannot record when a device was last seen");
        }
        Ok(Some(Authed {
            account_id,
            device_id,
        }))
    }

    /// 마지막 접속을 적는다. 다른 쓰기를 기다리지 않는다: 이 프로세스가 쓰는 중이면 건너뛰고(다음 요청이 다시 한다),
    /// 다른 프로세스가 쥐고 있으면 곧바로 실패한다.
    fn touch_device(&self, account_id: &str, device_id: &str, now: i64) -> rusqlite::Result<()> {
        let conn = match self.conn.try_lock() {
            Ok(conn) => conn,
            Err(std::sync::TryLockError::Poisoned(conn)) => conn.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return Ok(()),
        };
        conn.busy_timeout(Duration::ZERO)?;
        let written = conn.execute(
            "UPDATE device SET last_seen_at = ?1 WHERE account_id = ?2 AND id = ?3",
            params![now, account_id, device_id],
        );
        conn.busy_timeout(WRITE_WAIT)?;
        written.map(|_| ())
    }

    /// 계정의 해제하지 않은 기기(앱의 기기 목록). 릴레이 기기는 이름 뒤에 ` · relay` 를 붙인다.
    pub fn devices(&self, who: &Authed) -> Result<Vec<DeviceInfo>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, name, connected_at, last_seen_at, access FROM device
             WHERE account_id = ?1 AND revoked_at IS NULL ORDER BY connected_at, id",
        )?;
        let rows = stmt.query_map(params![who.account_id], |r| {
            let id: String = r.get(0)?;
            let mut name: String = r.get(1)?;
            if access(r, 4)? == Access::Relay {
                name.push_str(RELAY_NAME_SUFFIX);
            }
            Ok(DeviceInfo {
                this_device: id == who.device_id,
                device_id: id,
                name,
                connected_at: r.get(2)?,
                last_seen_at: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// 앱에서 같은 계정의 기기를 해제한다(자기 자신도 된다).
    pub fn revoke_device(&self, who: &Authed, device_id: &str, now: i64) -> Result<()> {
        self.revoke(&who.account_id, device_id, now)
    }

    /// 기기를 해제한다. 그 기기 토큰은 곧바로 무효이고, 그 기기가 만들어 둔 연결 토큰도 지운다 — 남겨 두면 해제된
    /// 쪽이 미리 만든 토큰으로 10분 안에 다시 붙는다(같은 ID 든 새 ID 든).
    pub fn revoke(&self, account_id: &str, device_id: &str, now: i64) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let n = tx.execute(
            "UPDATE device SET token_hash = NULL, revoked_at = ?1
             WHERE account_id = ?2 AND id = ?3 AND revoked_at IS NULL",
            params![now, account_id, device_id],
        )?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        tx.execute(
            "DELETE FROM link_token WHERE account_id = ?1 AND created_by = ?2",
            params![account_id, device_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// 마지막 키 교체 뒤(바꾼 적이 없으면 계정을 만든 뒤) 해제한 기기 수(D-79 「해제 뒤 키 교체」). 릴레이 기기는
    /// 동기화 키를 가진 적이 없어 세지 않는다.
    pub fn revoked_since_key_change(&self, who: &Authed) -> Result<u32> {
        let n: i64 = self.conn().query_row(
            "SELECT count(*) FROM device d JOIN account a ON a.id = d.account_id
             WHERE d.account_id = ?1 AND d.access = 'full' AND d.revoked_at IS NOT NULL
               AND d.revoked_at > COALESCE(a.key_changed_at, -1)",
            params![who.account_id],
            |r| r.get(0),
        )?;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    /// 복구본을 두거나 바꾼다. 감싼 키 판이 계정의 지금 키 판과 다르면 [`Error::StaleKey`] — 옛 키를 감싼 사본은
    /// 새 키를 되찾지 못한다.
    pub fn put_recovery_key(&self, who: &Authed, wrapped: &WrappedKey) -> Result<()> {
        let json = serde_json::to_string(wrapped)?;
        let n = self.conn().execute(
            "UPDATE account SET recovery_key = ?1 WHERE id = ?2 AND key_version = ?3",
            params![json, who.account_id, wrapped.key_version],
        )?;
        if n == 0 {
            return Err(Error::StaleKey);
        }
        Ok(())
    }

    /// 인증된 기기에 돌려주는 복구본과 계정의 지금 키 판(복구 흐름, D-79).
    pub fn recovery_key_for(&self, who: &Authed) -> Result<(u32, Option<WrappedKey>)> {
        let (version, json): (u32, Option<String>) = self.conn().query_row(
            "SELECT key_version, recovery_key FROM account WHERE id = ?1",
            params![who.account_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let wrapped = json
            .map(|j| serde_json::from_str(&j).map_err(Error::from))
            .transpose()?;
        Ok((version, wrapped))
    }

    /// 계정의 동기화 키 판을 `from` 에서 `to`(= `from` + 1)로 올린다(D-79). 지금 판이 `from` 이 아니면
    /// [`Error::KeyConflict`] — 다만 지금 판이 이미 `to` 이고 확인 값이 같으면 같은 교체를 다시 보낸 것이라 그대로
    /// 성공이다. 복구본은 새 것으로 바꾸고, 없으면 옛 것을 지운다(옛 키를 감쌌다).
    pub fn rotate_key(
        &self,
        who: &Authed,
        from: u32,
        to: u32,
        check: &str,
        recovery: Option<&WrappedKey>,
        now: i64,
    ) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (current, current_check): (u32, Option<String>) = tx.query_row(
            "SELECT key_version, key_check FROM account WHERE id = ?1",
            params![who.account_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if current == to && current_check.as_deref() == Some(check) {
            return Ok(());
        }
        if current != from || from.checked_add(1) != Some(to) {
            return Err(Error::KeyConflict);
        }
        let recovery = recovery.map(serde_json::to_string).transpose()?;
        tx.execute(
            "UPDATE account SET key_version = ?1, key_check = ?2, key_changed_at = ?3, recovery_key = ?4
             WHERE id = ?5",
            params![to, check, now, recovery, who.account_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// 복구본(관리·시험용. 기기에 돌려주는 길은 [`recovery_key_for`](Self::recovery_key_for)).
    pub fn recovery_key(&self, account_id: &str) -> Result<Option<WrappedKey>> {
        let json: Option<Option<String>> = self
            .conn()
            .query_row(
                "SELECT recovery_key FROM account WHERE id = ?1",
                params![account_id],
                |r| r.get(0),
            )
            .optional()?;
        json.flatten()
            .map(|j| serde_json::from_str(&j).map_err(Error::from))
            .transpose()
    }

    // ---- 푸시·풀 ----

    /// 행마다 따로 판정한다: 그 행의 지금 순번이 `base_seq` 와 같을 때만(없는 행은 `None` 일 때만) 받고 새 순번을
    /// 매긴다. 다르면 그 행만 거절하고 지금 순번을 알린다. 한 요청은 트랜잭션 하나다.
    pub fn push(&self, who: &Authed, rows: Vec<PushRow>) -> Result<PushResponse> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (mut last_seq, key_version, stored_before): (Seq, u32, i64) = tx.query_row(
            "SELECT last_seq, key_version, storage_bytes FROM account WHERE id = ?1",
            params![who.account_id],
            |r| Ok((r.get::<_, i64>(0)? as Seq, r.get(1)?, r.get(2)?)),
        )?;
        let mut added_rows = 0i64;
        // 키를 바꾼 뒤에는 지금 키 판의 봉투만 받는다(D-79). 옛 판을 받아 두면 새 키만 가진 기기가 그 행을 읽지 못한다.
        for row in &rows {
            match row.envelope.key_version.cmp(&key_version) {
                std::cmp::Ordering::Less => return Err(Error::StaleKey),
                std::cmp::Ordering::Greater => return Err(Error::UnknownKeyVersion),
                std::cmp::Ordering::Equal => {}
            }
        }
        let mut response = PushResponse {
            protocol: PROTOCOL_VERSION,
            ..PushResponse::default()
        };
        for row in rows {
            let envelope = row.envelope;
            let current: Option<Seq> = tx
                .query_row(
                    "SELECT seq FROM envelope WHERE account_id = ?1 AND row_id = ?2",
                    params![who.account_id, envelope.row_id],
                    |r| r.get::<_, i64>(0).map(|v| v as Seq),
                )
                .optional()?;
            if current != row.base_seq {
                // 거절된 다시 봉하기(키 교체): 새 행 이름에 지금 판의 봉투가 이미 있으면 옛 판 봉투는 그 판으로 대체됐다.
                // 그래도 지운다 — 남겨 두면 교체한 기기가 옛 키를 영영 버리지 못한다(sync.md 「키 교체」).
                if current.is_some()
                    && let Some(old) = row
                        .replaces
                        .as_deref()
                        .filter(|old| *old != envelope.row_id)
                {
                    added_rows -= deleted(tx.execute(
                        "DELETE FROM envelope WHERE account_id = ?1 AND row_id = ?2 AND key_version < ?3",
                        params![who.account_id, old, key_version],
                    )?);
                }
                response.rejected.push(Rejected {
                    row_id: envelope.row_id,
                    current_seq: current,
                });
                continue;
            }
            if let Some(old) = row
                .replaces
                .as_deref()
                .filter(|old| *old != envelope.row_id)
            {
                // 키 교체의 다시 봉하기: 옛 키 판으로 잠긴 같은 행을 지운다. 지금 판의 봉투는 지우지 않는다.
                added_rows -= deleted(tx.execute(
                    "DELETE FROM envelope WHERE account_id = ?1 AND row_id = ?2 AND key_version < ?3",
                    params![who.account_id, old, key_version],
                )?);
            }
            last_seq += 1;
            added_rows += i64::from(current.is_none());
            tx.execute(
                "INSERT INTO envelope (account_id, row_id, seq, collection, key_version, nonce, ciphertext)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT (account_id, row_id) DO UPDATE SET
                   seq = excluded.seq, collection = excluded.collection, key_version = excluded.key_version,
                   nonce = excluded.nonce, ciphertext = excluded.ciphertext",
                params![
                    who.account_id,
                    envelope.row_id,
                    last_seq as i64,
                    envelope.collection,
                    envelope.key_version,
                    envelope.nonce,
                    envelope.ciphertext,
                ],
            )?;
            response.accepted.push(Accepted {
                row_id: envelope.row_id,
                seq: last_seq,
            });
        }
        tx.execute(
            "UPDATE account SET last_seq = ?1 WHERE id = ?2",
            params![last_seq as i64, who.account_id],
        )?;
        check_storage(&tx, &who.account_id, stored_before, added_rows)?;
        tx.commit()?;
        Ok(response)
    }

    /// `since` 보다 큰 순번의 행을 순번 오름차순으로 `limit` 개(1 ~ [`MAX_ROWS_PER_REQUEST`])까지.
    pub fn pull(&self, who: &Authed, since: Seq, limit: u32) -> Result<PullResponse> {
        let limit = limit.clamp(1, MAX_ROWS_PER_REQUEST);
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT seq, row_id, collection, key_version, nonce, ciphertext FROM envelope
             WHERE account_id = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3",
        )?;
        // 하나 더 읽어 다음 쪽이 있는지 안다.
        let since = i64::try_from(since).unwrap_or(i64::MAX);
        let found = stmt.query_map(params![who.account_id, since, i64::from(limit) + 1], |r| {
            Ok(PulledRow {
                seq: r.get::<_, i64>(0)? as Seq,
                envelope: Envelope {
                    row_id: r.get(1)?,
                    collection: r.get(2)?,
                    key_version: r.get(3)?,
                    nonce: r.get(4)?,
                    ciphertext: r.get(5)?,
                },
            })
        })?;
        let mut rows: Vec<PulledRow> = Vec::new();
        let mut has_more = false;
        let mut chars = 0;
        for row in found {
            let row = row?;
            chars += row.envelope.ciphertext.len();
            // 행 하나는 늘 싣는다. 비면 기기가 앞으로 나아가지 못한다.
            if rows.len() == limit as usize || (chars > MAX_PAGE_CHARS && !rows.is_empty()) {
                has_more = true;
                break;
            }
            rows.push(row);
        }
        drop(stmt);
        // 같은 연결에서 읽어 위 행들과 어긋나지 않는다(쓰기는 연결 하나를 잠가 한 줄로 선다).
        let (last_seq, key_version): (i64, u32) = conn.query_row(
            "SELECT last_seq, key_version FROM account WHERE id = ?1",
            params![who.account_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(PullResponse {
            protocol: PROTOCOL_VERSION,
            rows,
            has_more,
            last_seq: last_seq as Seq,
            key_version,
        })
    }

    // ---- 관리 ----

    /// 초대 없이 계정을 만든다(동기화 없이 릴레이만 쓰는 계정). 돌려주는 값: 계정 ID.
    pub fn create_account(&self, name: &str, relay_enabled: bool, now: i64) -> Result<String> {
        let name = check_name(name)?;
        let id = ulid::Ulid::generate().to_string();
        insert_account(&self.conn(), DEFAULT_ORG_ID, &id, name, relay_enabled, now)?;
        Ok(id)
    }

    pub fn rename_account(&self, id: &str, name: &str) -> Result<()> {
        let name = check_name(name)?;
        let n = self.conn().execute(
            "UPDATE account SET name = ?1 WHERE id = ?2",
            params![name, id],
        )?;
        found(n)
    }

    pub fn set_relay_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        let n = self.conn().execute(
            "UPDATE account SET relay_enabled = ?1 WHERE id = ?2",
            params![enabled, id],
        )?;
        found(n)
    }

    /// 릴레이만 쓰는 기기를 만든다. 돌려주는 값: (기기 ID, 토큰). 토큰은 이때만 평문으로 있다.
    pub fn create_relay_device(
        &self,
        account_id: &str,
        name: &str,
        now: i64,
    ) -> Result<(String, String)> {
        let device_token = token::generate()?;
        let device_id =
            self.insert_relay_device(account_id, name, &token::hash(&device_token), now, now)?;
        Ok((device_id, device_token))
    }

    /// 옛 릴레이의 토큰 해시를 릴레이 기기로 옮긴다. 해시 방식이 같아 기기는 다시 연결하지 않는다.
    pub fn import_relay_token(
        &self,
        account_id: &str,
        name: &str,
        hash: &[u8],
        created_at: i64,
        last_used_at: Option<i64>,
    ) -> Result<()> {
        let last_seen = last_used_at.unwrap_or(created_at);
        self.insert_relay_device(account_id, name, hash, created_at, last_seen)?;
        Ok(())
    }

    fn insert_relay_device(
        &self,
        account_id: &str,
        name: &str,
        hash: &[u8],
        connected_at: i64,
        last_seen_at: i64,
    ) -> Result<String> {
        let name = check_name(name)?;
        let device_id = ulid::Ulid::generate().to_string();
        let n = self.conn().execute(
            "INSERT INTO device (account_id, id, name, token_hash, connected_at, last_seen_at, access)
             SELECT id, ?2, ?3, ?4, ?5, ?6, 'relay' FROM account WHERE id = ?1",
            params![account_id, device_id, name, hash, connected_at, last_seen_at],
        )?;
        found(n)?;
        Ok(device_id)
    }

    /// 릴레이 기기를 다른 계정으로 옮긴다. 토큰은 그대로다.
    pub fn move_relay_device(&self, from: &str, device_id: &str, to: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let kind: Option<Access> = tx
            .query_row(
                "SELECT access FROM device WHERE account_id = ?1 AND id = ?2 AND revoked_at IS NULL",
                params![from, device_id],
                |r| access(r, 0),
            )
            .optional()?;
        match kind {
            None => return Err(Error::NotFound),
            Some(Access::Full) => return Err(Error::NotRelayDevice),
            Some(Access::Relay) => {}
        }
        let target: Option<i64> = tx
            .query_row("SELECT 1 FROM account WHERE id = ?1", params![to], |r| {
                r.get(0)
            })
            .optional()?;
        if target.is_none() {
            return Err(Error::NotFound);
        }
        tx.execute(
            "UPDATE device SET account_id = ?1 WHERE account_id = ?2 AND id = ?3",
            params![to, from, device_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// 새 관리자 키를 만들어 앞 해시를 덮는다. 돌려주는 키는 이때만 평문으로 있다.
    pub fn set_admin_key(&self, now: i64) -> Result<String> {
        let key = token::generate()?;
        self.conn().execute(
            "INSERT INTO admin_key (id, key_hash, created_at) VALUES (1, ?1, ?2)
             ON CONFLICT (id) DO UPDATE SET key_hash = excluded.key_hash, created_at = excluded.created_at",
            params![token::hash(&key), now],
        )?;
        Ok(key)
    }

    pub fn admin_key_hash(&self) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn()
            .query_row("SELECT key_hash FROM admin_key WHERE id = 1", [], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn accounts(&self) -> Result<Vec<AccountInfo>> {
        let conn = self.reports();
        let mut stmt = conn.prepare(
            "SELECT a.id, a.created_at, a.last_seq, a.recovery_key IS NOT NULL, a.key_version,
               (SELECT count(*) FROM device d WHERE d.account_id = a.id AND d.revoked_at IS NULL),
               (SELECT count(*) FROM envelope e WHERE e.account_id = a.id),
               a.name, a.relay_enabled,
               (SELECT max(d.last_seen_at) FROM device d WHERE d.account_id = a.id AND d.revoked_at IS NULL),
               a.storage_bytes
             FROM account a ORDER BY a.created_at, a.id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(AccountInfo {
                id: r.get(0)?,
                created_at: r.get(1)?,
                last_seq: r.get::<_, i64>(2)? as Seq,
                has_recovery_key: r.get(3)?,
                key_version: r.get(4)?,
                devices: r.get::<_, i64>(5)? as u64,
                rows: r.get::<_, i64>(6)? as u64,
                name: r.get(7)?,
                relay_enabled: r.get(8)?,
                last_seen_at: r.get(9)?,
                storage_bytes: u64::try_from(r.get::<_, i64>(10)?).unwrap_or(0),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// 기기 목록(해제한 기기 포함). `account` 를 주면 그 계정만.
    pub fn all_devices(&self, account: Option<&str>) -> Result<Vec<DeviceRow>> {
        let conn = self.reports();
        let mut stmt = conn.prepare(
            "SELECT account_id, id, name, connected_at, last_seen_at, revoked_at, access FROM device
             WHERE ?1 IS NULL OR account_id = ?1 ORDER BY account_id, connected_at, id",
        )?;
        let rows = stmt.query_map(params![account], |r| {
            Ok(DeviceRow {
                account_id: r.get(0)?,
                id: r.get(1)?,
                name: r.get(2)?,
                connected_at: r.get(3)?,
                last_seen_at: r.get(4)?,
                revoked_at: r.get(5)?,
                access: access(r, 6)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// 계정과 그 기기·봉투·연결 토큰·복구본을 지운다. 되돌릴 수 없다.
    pub fn delete_account(&self, id: &str) -> Result<()> {
        let n = self
            .conn()
            .execute("DELETE FROM account WHERE id = ?1", params![id])?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }
}

/// [`Db::readiness`] 의 답.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Readiness {
    /// DB 를 읽을 수 있다.
    pub database: bool,
    /// 남은 마이그레이션이 없다.
    pub migrations: bool,
}

/// 데이터 폴더의 DB 를 이 서버의 판으로 올린다. 돌려주는 값은 올리기 전의 판(없었으면 0)이다. 더 새 판은 고치지 않고
/// [`Error::NewerDatabase`] 다.
pub fn migrate_in(data_dir: &Path) -> Result<u32> {
    let before = version_in(data_dir)?.unwrap_or(0);
    if before > SCHEMA_VERSION {
        return Err(Error::NewerDatabase { current: before });
    }
    Db::open_in(data_dir)?;
    Ok(before)
}

/// 데이터 폴더의 DB 판. DB 가 없으면 `None`. 판을 올리거나 파일을 만들지 않는다.
pub fn version_in(data_dir: &Path) -> Result<Option<u32>> {
    let path = data_dir.join(DB_FILE);
    if !path.try_exists()? {
        return Ok(None);
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.pragma_update(None, "query_only", true)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    Ok(Some(user_version(&conn)?))
}

fn user_version(conn: &Connection) -> rusqlite::Result<u32> {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0))
}

/// 더 새 서버가 올린 DB 를 이 서버가 쓸 수 있는가. 스키마는 바로 앞 판의 서버가 그대로 돌게 더하기만 한다(D-99
/// 「운영 약속」). 이 서버가 쓰는 테이블이나 열이 없으면(두 판 넘게 앞섰거나 다른 DB) 열지 않는다.
fn check_newer(conn: &Connection) -> Result<()> {
    for (table, columns) in USED_COLUMNS {
        if conn
            .prepare(&format!("SELECT {columns} FROM {table}"))
            .is_err()
        {
            return Err(rusqlite_migration::Error::MigrationDefinition(
                rusqlite_migration::MigrationDefinitionError::DatabaseTooFarAhead,
            )
            .into());
        }
    }
    Ok(())
}

/// 다른 쪽이 DB 를 여는 동안 기다리는 시간.
const OPEN_WAIT: Duration = Duration::from_secs(30);

/// DB 파일 옆의 `<이름>.lock` 을 잡는다. 돌려준 파일을 버리거나 프로세스가 죽으면 풀린다. 잠금 파일은 지우지 않는다 —
/// 지우면 기다리던 쪽과 새로 연 쪽이 서로 다른 파일을 잠근다. 잠금이 없는 파일 시스템이거나 잠금 파일을 열 권한이 없으면
/// `None` 이다.
fn lock_for_opening(path: &Path, wait: Duration) -> Result<Option<std::fs::File>> {
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    let opened = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&name);
    let lock = std::path::PathBuf::from(name);
    let file = match opened {
        Ok(file) => file,
        // 다른 사용자(root)로 돌린 명령이 만든 잠금 파일이 서버를 못 뜨게 하지 않는다. DB 파일의 권한은 SQLite 가 본다.
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            tracing::warn!(lock = %lock.display(), %error, "cannot open the database lock file; opening the database without the lock");
            return Ok(None);
        }
        Err(source) => return Err(Error::Lock { lock, source }),
    };
    let announce = || {
        tracing::warn!(lock = %lock.display(), "another process is opening the database; waiting for it");
    };
    match wait_for_lock(wait, || file.try_lock(), announce) {
        Ok(Some(true)) => Ok(Some(file)),
        Ok(Some(false)) => Ok(None),
        Ok(None) => Err(Error::OpenTimeout { lock }),
        Err(source) => Err(Error::Lock { lock, source }),
    }
}

/// 「잠글 수 없음」(ENOLCK, NFS 등). 표준 라이브러리는 이것을 `Unsupported` 로 분류하지 않는다.
#[cfg(target_os = "linux")]
const ENOLCK: i32 = 37;
#[cfg(target_os = "macos")]
const ENOLCK: i32 = 77;
#[cfg(target_os = "macos")]
const ENOTSUP: i32 = 45;

/// `Some(true)` 잠갔다, `Some(false)` 이 파일 시스템은 잠그지 못한다, `None` 시간 안에 풀리지 않았다.
fn wait_for_lock(
    wait: Duration,
    mut try_lock: impl FnMut() -> Result<(), TryLockError>,
    announce: impl FnOnce(),
) -> std::io::Result<Option<bool>> {
    let mut announce = Some(announce);
    let deadline = Instant::now() + wait;
    loop {
        match try_lock() {
            Ok(()) => return Ok(Some(true)),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                if let Some(announce) = announce.take() {
                    announce();
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => {
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                let no_locks = error.raw_os_error() == Some(ENOLCK);
                #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                let no_locks = false;
                // macOS 의 `flock` 이 내는 `ENOTSUP` 은 표준 라이브러리가 `Unsupported` 로 분류하지 않는다.
                #[cfg(target_os = "macos")]
                let no_locks = no_locks || error.raw_os_error() == Some(ENOTSUP);
                if !no_locks && error.kind() != std::io::ErrorKind::Unsupported {
                    return Err(error);
                }
                tracing::warn!(
                    %error,
                    "this file system cannot lock files; opening the database without the lock"
                );
                return Ok(Some(false));
            }
        }
    }
}

/// 앞뒤 공백을 뺀 이름. 비었거나, [`MAX_NAME_CHARS`] 보다 길거나, 제어 문자가 있으면 거절한다.
fn check_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > MAX_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return Err(Error::BadName);
    }
    Ok(name)
}

/// 초대로 생기는 계정의 이름: 초대의 계정 이름, 없으면 메모, 그것도 없으면 ID 앞 8자(3판 마이그레이션과 같은 규칙).
/// 메모는 검사 없이 받은 글이라 [`check_name`] 이 거절할 것을 여기서 다듬는다: 제어 문자는 공백으로, 앞뒤 공백을
/// 빼고, [`MAX_NAME_CHARS`] 로 자른 뒤 끝 공백을 뺀다.
fn invited_name(account_name: &str, note: &str, account_id: &str) -> String {
    [account_name, note]
        .into_iter()
        .map(|s| {
            let spaced = s.replace(char::is_control, " ");
            let cut: String = spaced.trim().chars().take(MAX_NAME_CHARS).collect();
            cut.trim_end().to_owned()
        })
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| account_id.chars().take(8).collect())
}

/// 조직을 인자로 받는다: 열에 기본값이 있어 빠뜨려도 DB 는 말하지 않는다.
fn insert_account(
    conn: &Connection,
    org_id: &str,
    id: &str,
    name: &str,
    relay_enabled: bool,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO account (id, created_at, name, relay_enabled, org_id) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, now, name, relay_enabled, org_id],
    )?;
    Ok(())
}

fn deleted(rows: usize) -> i64 {
    i64::try_from(rows).unwrap_or(i64::MAX)
}

/// 푸시를 마친 저장량이 한도 안인가. 넘었어도 늘지 않았으면 받는다. 지우기와 다시 봉하기가 막히면 잃어버린 기기를 끊어
/// 낼 수 없으므로, 행 수가 늘지 않는 푸시는 행마다 [`STORAGE_GRACE_PER_ROW`] 만큼 늘 수 있다. 그 합을 계정에 적어
/// 되풀이해 늘리지 못하게 한다. `MemoryServer` 가 같은 규칙이다.
fn check_storage(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    before: i64,
    added_rows: i64,
) -> Result<()> {
    let Some(limit) = limits::read_limits(tx, account_id)?.storage_bytes else {
        return Ok(());
    };
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let (after, grace): (i64, i64) = tx.query_row(
        "SELECT storage_bytes, storage_grace FROM account WHERE id = ?1",
        params![account_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let grown = after - before;
    let grace_now = if after <= limit {
        0
    } else if grown <= 0 {
        grace
    } else {
        let rows: i64 = tx.query_row(
            "SELECT count(*) FROM envelope WHERE account_id = ?1",
            params![account_id],
            |r| r.get(0),
        )?;
        if added_rows > 0 || grace + grown > rows * STORAGE_GRACE_PER_ROW as i64 {
            return Err(Error::StorageLimit);
        }
        grace + grown
    };
    if grace_now != grace {
        tx.execute(
            "UPDATE account SET storage_grace = ?1 WHERE id = ?2",
            params![grace_now, account_id],
        )?;
    }
    Ok(())
}

/// 새 기기를 붙일 자리가 있는가. 이미 붙어 있는 기기가 다시 붙는 것은 새 기기가 아니다. 새 계정의 첫 기기와 복구 초대는
/// 보지 않는다 — 복구 초대는 운영자가 모든 기기를 잃은 사람에게 준 것이다.
fn check_device_room(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    device_id: &str,
) -> Result<()> {
    let Some(limit) = limits::read_limits(tx, account_id)?.devices else {
        return Ok(());
    };
    let (devices, known): (i64, bool) = tx.query_row(
        "SELECT count(*), COALESCE(max(id = ?2), 0) FROM device
         WHERE account_id = ?1 AND revoked_at IS NULL",
        params![account_id, device_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if known || u64::try_from(devices).unwrap_or(0) < limit {
        return Ok(());
    }
    Err(Error::DeviceLimit)
}

/// 한 행도 고치지 않았으면 그 대상이 없는 것이다.
fn found(changed: usize) -> Result<()> {
    if changed == 0 {
        return Err(Error::NotFound);
    }
    Ok(())
}

/// `device.access` 칸. 모르는 값은 오류다 — 어느 한쪽으로 읽으면 권한을 잘못 보인다.
fn access(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Access> {
    match row.get::<_, String>(column)?.as_str() {
        "full" => Ok(Access::Full),
        "relay" => Ok(Access::Relay),
        other => Err(rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            format!("unknown device access `{other}`").into(),
        )),
    }
}

/// 기기를 계정에 붙이고 새 토큰을 낸다. 같은 ID 가 이미 있으면(다시 연결) 이름과 토큰을 바꾸고 해제를 푼다 —
/// 붙이려면 초대 코드나 연결 토큰이 있어야 하므로, 그것을 가진 쪽을 그 기기로 본다.
fn attach_device(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    device_id: &str,
    device_name: &str,
    now: i64,
) -> Result<String> {
    let device_token = token::generate()?;
    tx.execute(
        "INSERT INTO device (account_id, id, name, token_hash, connected_at, last_seen_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)
         ON CONFLICT (account_id, id) DO UPDATE SET
           name = excluded.name, token_hash = excluded.token_hash, connected_at = excluded.connected_at,
           last_seen_at = excluded.last_seen_at, revoked_at = NULL, access = 'full'",
        params![account_id, device_id, device_name, token::hash(&device_token), now],
    )?;
    Ok(device_token)
}

#[cfg(test)]
mod tests;
