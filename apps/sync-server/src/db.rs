//! 서버 저장소: SQLite 파일 하나(D-71 「서버」). 푸시·풀의 규칙은 docs/guides/design/sync.md 「서버 규칙」이 원본이고,
//! `talkloft_sync::MemoryServer` 가 같은 규칙의 시험용 구현이다.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use rusqlite_migration::{M, Migrations};
use talkloft_sync_proto::{
    Accepted, DeviceInfo, Envelope, LINK_TOKEN_TTL_MS, MAX_ROWS_PER_REQUEST, PROTOCOL_VERSION,
    PullResponse, PulledRow, PushResponse, PushRow, Rejected, Seq, WrappedKey,
};

use crate::token;

const MIGRATION_SLICE: &[M<'static>] = &[M::up(include_str!("migrations/0001_init.sql"))];
const MIGRATIONS: Migrations<'static> = Migrations::from_slice(MIGRATION_SLICE);

/// `last_seen_at` 을 이보다 잦게 고쳐 쓰지 않는다. 요청마다 쓰기가 하나 더 생기지 않게 한다.
const LAST_SEEN_GRANULARITY_MS: i64 = 60_000;

/// DB 파일 이름. 데이터 폴더 안에 둔다.
pub const DB_FILE: &str = "sync.db";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// 초대 코드·연결 토큰이 없거나, 썼거나, 지났다.
    #[error("invite code or link token is unknown, used or expired")]
    InvalidCode,
    #[error("not found")]
    NotFound,
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Migration(#[from] rusqlite_migration::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("cannot create the data directory: {0}")]
    Io(#[from] std::io::Error),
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountInfo {
    pub id: String,
    pub created_at: i64,
    pub devices: u64,
    pub rows: u64,
    pub last_seq: Seq,
    pub has_recovery_key: bool,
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
}

/// 연결 하나를 잠가 쓴다. 서버는 계정이 소수라 쓰기를 한 줄로 세워도 충분하고, 그래야 한 계정의 순번 매기기가
/// 트랜잭션 하나 안에서 끝난다.
pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    /// 데이터 폴더의 DB 를 연다(없으면 만든다). 서버와 관리 명령이 같은 파일을 함께 열 수 있다(WAL).
    pub fn open_in(data_dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(data_dir)?;
        Self::open(&data_dir.join(DB_FILE))
    }

    pub fn open(path: &Path) -> Result<Self> {
        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        MIGRATIONS.to_latest(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    // ---- 초대 ----

    /// 새 계정 초대를 만든다. 돌려주는 코드는 이때만 평문으로 있다(DB 에는 해시).
    pub fn create_invite(&self, now: i64, ttl_ms: i64, note: &str) -> Result<(InviteInfo, String)> {
        let code = token::generate()?;
        let info = InviteInfo {
            id: ulid::Ulid::generate().to_string(),
            note: note.to_owned(),
            created_at: now,
            expires_at: now.saturating_add(ttl_ms),
            used_at: None,
            account_id: None,
        };
        self.conn().execute(
            "INSERT INTO invite (id, code_hash, note, created_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![info.id, token::hash(&code), info.note, info.created_at, info.expires_at],
        )?;
        Ok((info, code))
    }

    pub fn invites(&self) -> Result<Vec<InviteInfo>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, note, created_at, expires_at, used_at, account_id FROM invite ORDER BY created_at, id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(InviteInfo {
                id: r.get(0)?,
                note: r.get(1)?,
                created_at: r.get(2)?,
                expires_at: r.get(3)?,
                used_at: r.get(4)?,
                account_id: r.get(5)?,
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
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let invite: Option<String> = tx
            .query_row(
                "SELECT id FROM invite WHERE code_hash = ?1 AND used_at IS NULL AND expires_at > ?2",
                params![token::hash(code), now],
                |r| r.get(0),
            )
            .optional()?;
        let Some(invite) = invite else {
            return Err(Error::InvalidCode);
        };
        let account_id = ulid::Ulid::generate().to_string();
        tx.execute(
            "INSERT INTO account (id, created_at) VALUES (?1, ?2)",
            params![account_id, now],
        )?;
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

    /// 기기 토큰으로 기기를 찾는다. 해제한 기기와 모르는 토큰은 `None`.
    pub fn authenticate(&self, device_token: &str, now: i64) -> Result<Option<Authed>> {
        let conn = self.conn();
        let hash = token::hash(device_token);
        let found: Option<(String, String, i64)> = conn
            .query_row(
                "SELECT account_id, id, last_seen_at FROM device WHERE token_hash = ?1 AND revoked_at IS NULL",
                params![hash],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((account_id, device_id, last_seen)) = found else {
            return Ok(None);
        };
        if now - last_seen >= LAST_SEEN_GRANULARITY_MS {
            conn.execute(
                "UPDATE device SET last_seen_at = ?1 WHERE account_id = ?2 AND id = ?3",
                params![now, account_id, device_id],
            )?;
        }
        Ok(Some(Authed {
            account_id,
            device_id,
        }))
    }

    /// 계정의 해제하지 않은 기기.
    pub fn devices(&self, who: &Authed) -> Result<Vec<DeviceInfo>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, name, connected_at, last_seen_at FROM device
             WHERE account_id = ?1 AND revoked_at IS NULL ORDER BY connected_at, id",
        )?;
        let rows = stmt.query_map(params![who.account_id], |r| {
            let id: String = r.get(0)?;
            Ok(DeviceInfo {
                this_device: id == who.device_id,
                device_id: id,
                name: r.get(1)?,
                connected_at: r.get(2)?,
                last_seen_at: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// 같은 계정의 기기를 해제한다(자기 자신도 된다). 그 기기 토큰은 곧바로 무효이고, 그 기기가 만들어 둔 연결
    /// 토큰도 지운다 — 남겨 두면 해제된 쪽이 미리 만든 토큰으로 10분 안에 다시 붙는다(같은 ID 든 새 ID 든).
    pub fn revoke_device(&self, who: &Authed, device_id: &str, now: i64) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let n = tx.execute(
            "UPDATE device SET token_hash = NULL, revoked_at = ?1
             WHERE account_id = ?2 AND id = ?3 AND revoked_at IS NULL",
            params![now, who.account_id, device_id],
        )?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        tx.execute(
            "DELETE FROM link_token WHERE account_id = ?1 AND created_by = ?2",
            params![who.account_id, device_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn put_recovery_key(&self, who: &Authed, wrapped: &WrappedKey) -> Result<()> {
        let json = serde_json::to_string(wrapped)?;
        self.conn().execute(
            "UPDATE account SET recovery_key = ?1 WHERE id = ?2",
            params![json, who.account_id],
        )?;
        Ok(())
    }

    /// 복구본(관리·시험용. 기기에 돌려주는 길은 복구 흐름, D-71 작업 F 가 정한다).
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
        let mut last_seq: Seq = tx.query_row(
            "SELECT last_seq FROM account WHERE id = ?1",
            params![who.account_id],
            |r| r.get::<_, i64>(0).map(|v| v as Seq),
        )?;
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
                response.rejected.push(Rejected {
                    row_id: envelope.row_id,
                    current_seq: current,
                });
                continue;
            }
            last_seq += 1;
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
        let mut rows: Vec<PulledRow> = stmt
            .query_map(params![who.account_id, since, i64::from(limit) + 1], |r| {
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
            })?
            .collect::<Result<_, _>>()?;
        let has_more = rows.len() > limit as usize;
        rows.truncate(limit as usize);
        drop(stmt);
        // 같은 연결에서 읽어 위 행들과 어긋나지 않는다(쓰기는 연결 하나를 잠가 한 줄로 선다).
        let last_seq: i64 = conn.query_row(
            "SELECT last_seq FROM account WHERE id = ?1",
            params![who.account_id],
            |r| r.get(0),
        )?;
        Ok(PullResponse {
            protocol: PROTOCOL_VERSION,
            rows,
            has_more,
            last_seq: last_seq as Seq,
        })
    }

    // ---- 관리 ----

    pub fn accounts(&self) -> Result<Vec<AccountInfo>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT a.id, a.created_at, a.last_seq, a.recovery_key IS NOT NULL,
               (SELECT count(*) FROM device d WHERE d.account_id = a.id AND d.revoked_at IS NULL),
               (SELECT count(*) FROM envelope e WHERE e.account_id = a.id)
             FROM account a ORDER BY a.created_at, a.id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(AccountInfo {
                id: r.get(0)?,
                created_at: r.get(1)?,
                last_seq: r.get::<_, i64>(2)? as Seq,
                has_recovery_key: r.get(3)?,
                devices: r.get::<_, i64>(4)? as u64,
                rows: r.get::<_, i64>(5)? as u64,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// 기기 목록(해제한 기기 포함). `account` 를 주면 그 계정만.
    pub fn all_devices(&self, account: Option<&str>) -> Result<Vec<DeviceRow>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT account_id, id, name, connected_at, last_seen_at, revoked_at FROM device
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
           last_seen_at = excluded.last_seen_at, revoked_at = NULL",
        params![account_id, device_id, device_name, token::hash(&device_token), now],
    )?;
    Ok(device_token)
}

#[cfg(test)]
mod tests;
