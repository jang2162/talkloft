//! 동기화가 쓰는 설정 DB 의 행 읽기·쓰기와 이 기기의 동기화 상태 표(2판, D-71). 규칙은 sync.md 「설정 DB」가
//! 원본이다.
//!
//! store 는 무엇이 이기는지 정하지 않는다. 충돌 규칙은 talkloft-sync 의 순수 함수이고, 여기는 그 결과를 받은 판
//! 그대로(시각·쓴 기기까지) 쓰는 길과, 톰스톤까지 모든 행을 읽는 길만 둔다.

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{SettingsStore, SettingsWrite};
use crate::error::Result;
use crate::history_sync::{HistorySyncRow, HistoryTable};
use crate::types::{DeviceId, SensitiveText, UnixMillis};

/// 설정 DB 의 항목·문서 테이블. 동기화의 「컬렉션」이 이 넷이다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SettingsTable {
    Document,
    Profile,
    VocabularyTerm,
    Replacement,
}

impl SettingsTable {
    pub const ALL: [SettingsTable; 4] = [
        Self::Document,
        Self::Profile,
        Self::VocabularyTerm,
        Self::Replacement,
    ];

    /// 테이블 이름. 동기화 봉투의 `collection` 과 상태 표의 `collection` 도 이 이름이다.
    pub fn name(self) -> &'static str {
        match self {
            Self::Document => "settings_document",
            Self::Profile => "profile",
            Self::VocabularyTerm => "vocabulary_term",
            Self::Replacement => "replacement",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }

    fn key_column(self) -> &'static str {
        match self {
            Self::Document => "name",
            Self::Profile => "id",
            Self::VocabularyTerm => "term",
            Self::Replacement => "match_text",
        }
    }

    pub fn has_position(self) -> bool {
        !matches!(self, Self::Document)
    }

    pub fn has_body(self) -> bool {
        !matches!(self, Self::VocabularyTerm)
    }
}

/// 한 행의 판. 충돌 규칙은 이 순서(시각, 같으면 기기 ID)로 나중 값을 가린다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SyncStamp {
    pub updated_at: UnixMillis,
    pub updated_by: DeviceId,
}

/// 톰스톤까지 포함한 설정 DB 의 한 행. 테이블에 없는 열(`position`·`body`)은 `None` 이다.
///
/// `Debug` 는 키를 내지 않는다(길이만). 사전 용어·치환 `match` 처럼 키가 곧 사용자가 쓴 내용이다.
#[derive(Clone, PartialEq, Eq)]
pub struct SettingsRow {
    pub table: SettingsTable,
    pub key: String,
    pub device_id: DeviceId,
    pub created_at: UnixMillis,
    pub updated_at: UnixMillis,
    pub updated_by: DeviceId,
    pub deleted_at: Option<UnixMillis>,
    pub position: Option<String>,
    pub body: Option<SensitiveText>,
}

impl std::fmt::Debug for SettingsRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsRow")
            .field("table", &self.table)
            .field("key_len", &self.key.chars().count())
            .field("device_id", &self.device_id)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .field("updated_by", &self.updated_by)
            .field("deleted_at", &self.deleted_at)
            .field("position", &self.position)
            .field("body", &self.body)
            .finish()
    }
}

impl SettingsRow {
    pub fn stamp(&self) -> SyncStamp {
        SyncStamp {
            updated_at: self.updated_at,
            updated_by: self.updated_by,
        }
    }
}

/// `sync_row` 한 행: 그 행을 서버와 마지막으로 맞춘 판.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncRowState {
    pub table: SettingsTable,
    pub key: String,
    pub server_seq: u64,
    pub synced: SyncStamp,
}

/// `sync_state` 의 연결 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncConnection {
    pub server_url: String,
    pub account_id: String,
    pub device_id: DeviceId,
    pub pull_seq: u64,
}

/// `sync_scope` 한 행.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncScopeState {
    pub scope: String,
    pub enabled: bool,
    /// talkloft-sync 가 정한 보류 사유(JSON). `None` 이면 보류가 아니다.
    pub held_reason: Option<String>,
    pub held_from_seq: Option<u64>,
}

impl SettingsStore {
    /// 톰스톤까지 한 테이블의 모든 행, 키 순.
    pub fn rows(&self, table: SettingsTable) -> Result<Vec<SettingsRow>> {
        rows(&self.conn, table)
    }

    pub fn sync_connection(&self) -> Result<Option<SyncConnection>> {
        sync_connection(&self.conn)
    }

    pub fn sync_rows(&self) -> Result<Vec<SyncRowState>> {
        sync_rows(&self.conn)
    }

    pub fn sync_scopes(&self) -> Result<Vec<SyncScopeState>> {
        sync_scopes(&self.conn)
    }

    /// 기록 몫(D-71 작업 D)의 `sync_row`. 같은 표에 컬렉션 이름(`device`·`utterance`·`correction`)으로 든다.
    pub fn history_sync_rows(&self) -> Result<Vec<HistorySyncRow>> {
        history_sync_rows(&self.conn)
    }

    /// 연결 상태를 마지막으로 고친 때(`sync_state.updated_at`). 풀마다 받은 순번을 적으므로 마지막으로 서버에서 받은
    /// 때다(몫을 켜도 순번을 0으로 적어 함께 바뀐다). 연결하지 않았으면 `None`.
    pub fn sync_synced_at(&self) -> Result<Option<UnixMillis>> {
        Ok(self
            .conn
            .query_row("SELECT updated_at FROM sync_state WHERE id = 1", [], |r| {
                r.get(0)
            })
            .optional()?)
    }
}

impl SettingsWrite<'_> {
    pub fn rows(&self, table: SettingsTable) -> Result<Vec<SettingsRow>> {
        rows(&self.tx, table)
    }

    pub fn row(&self, table: SettingsTable, key: &str) -> Result<Option<SettingsRow>> {
        let sql = format!(
            "SELECT * FROM {} WHERE {} = ?1",
            table.name(),
            table.key_column()
        );
        Ok(self
            .tx
            .prepare_cached(&sql)?
            .query_row([key], |r| row_from(r, table))
            .optional()?)
    }

    /// 다른 기기에서 받아 이긴 판을 그대로 쓴다: `updated_at`·`updated_by`·`deleted_at`·`position`·`body` 를
    /// 받은 값으로 바꾸고, 행이 없으면 `created_at`·`device_id` 를 받은 판의 시각·기기로 만든다(봉투에는 처음 만든
    /// 때가 없다). 있던 행의 `created_at`·`device_id` 는 그대로다. 이 쓰기는 [`SettingsStore::write`] 의 시각
    /// 맞추기에 들지 않는다 — 받은 판의 시각을 이 기기 시각으로 바꾸면 모든 기기가 같은 답을 내지 못한다.
    ///
    /// `position` 이 [`position_between`](crate::position_between) 이 만드는 꼴이 아니면 쓰지 않고
    /// [`Error::InvalidPosition`](crate::Error::InvalidPosition). 테이블에 있는 열(`position`·`body`)이 `None` 이면
    /// `NOT NULL` 에 걸려 실패한다 — 받은 행의 모양은 talkloft-sync 가 열 때 먼저 본다.
    pub fn put_received(&self, row: &SettingsRow) -> Result<()> {
        if let Some(position) = &row.position {
            super::position::validated(position)?;
        }
        let table = row.table;
        let body = row.body.as_ref().map(SensitiveText::expose);
        let (columns, values, updates) = match (table.has_position(), table.has_body()) {
            (true, true) => (
                ", position, body",
                ", ?7, ?8",
                ", position = excluded.position, body = excluded.body",
            ),
            (true, false) => (", position", ", ?7", ", position = excluded.position"),
            (false, true) => (", body", ", ?8", ", body = excluded.body"),
            (false, false) => ("", "", ""),
        };
        let sql = format!(
            "INSERT INTO {name} \
             ({key}, device_id, created_at, updated_at, updated_by, deleted_at{columns}) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6{values}) \
             ON CONFLICT ({key}) DO UPDATE SET \
             updated_at = excluded.updated_at, updated_by = excluded.updated_by, \
             deleted_at = excluded.deleted_at{updates}",
            name = table.name(),
            key = table.key_column(),
        );
        // 자리 번호를 고정해 두고(?7 position, ?8 body) SQL 에 나오는 가장 큰 번호까지만 묶는다. 테이블에 없는 열의
        // 번호는 SQL 에 없거나 쓰이지 않는 빈자리다.
        let mut stmt = self.tx.prepare_cached(&sql)?;
        let count = stmt.parameter_count();
        let all: [&dyn rusqlite::ToSql; 8] = [
            &row.key,
            &row.updated_by,
            &row.updated_at,
            &row.updated_at,
            &row.updated_by,
            &row.deleted_at,
            &row.position,
            &body,
        ];
        for (i, value) in all.iter().enumerate().take(count) {
            stmt.raw_bind_parameter(i + 1, value)?;
        }
        stmt.raw_execute()?;
        Ok(())
    }

    pub fn sync_connection(&self) -> Result<Option<SyncConnection>> {
        sync_connection(&self.tx)
    }

    /// 연결을 만들거나 바꾼다. 받은 순번은 바꾸지 않는다(처음이면 0).
    pub fn set_sync_connection(
        &self,
        server_url: &str,
        account_id: &str,
        device_id: DeviceId,
        now: UnixMillis,
    ) -> Result<()> {
        self.tx.execute(
            "INSERT INTO sync_state (id, server_url, account_id, device_id, created_at, updated_at) \
             VALUES (1, ?1, ?2, ?3, ?4, ?4) \
             ON CONFLICT (id) DO UPDATE SET server_url = excluded.server_url, \
             account_id = excluded.account_id, device_id = excluded.device_id, \
             updated_at = excluded.updated_at",
            params![server_url, account_id, device_id, now],
        )?;
        Ok(())
    }

    pub fn set_pull_seq(&self, seq: u64, now: UnixMillis) -> Result<()> {
        self.tx.execute(
            "UPDATE sync_state SET pull_seq = ?1, updated_at = ?2 WHERE id = 1",
            params![to_sql_seq(seq), now],
        )?;
        Ok(())
    }

    /// 「연결 끊기」: 이 기기의 동기화 상태 표를 모두 지운다. 설정 값(항목·문서 행)은 그대로다.
    pub fn clear_sync_state(&self) -> Result<()> {
        self.tx.execute_batch(
            "DELETE FROM sync_state; DELETE FROM sync_row; DELETE FROM sync_scope;",
        )?;
        Ok(())
    }

    /// 되감긴 서버(sync.md 「되감긴 서버」): 받은 순번을 0으로 되돌리고 서버와 맞춘 판(`sync_row`)을 모두 지운다. 연결과
    /// 몫 켜짐은 그대로다. 다음 풀이 서버의 행을 처음부터 받고, 다음 푸시가 이 기기의 행을 모두 다시 올린다.
    pub fn reset_sync_progress(&self, now: UnixMillis) -> Result<()> {
        self.tx.execute("DELETE FROM sync_row", [])?;
        self.set_pull_seq(0, now)
    }

    pub fn sync_rows(&self) -> Result<Vec<SyncRowState>> {
        sync_rows(&self.tx)
    }

    pub fn history_sync_rows(&self) -> Result<Vec<HistorySyncRow>> {
        history_sync_rows(&self.tx)
    }

    /// 기록 몫 행 하나를 서버와 맞춘 판으로 적는다. 기록 DB 가 아니라 이 설정 DB 의 `sync_row` 에 둔다 — 「연결 끊기」·
    /// 되감긴 서버가 한 표만 지우면 되게. 기록 DB 의 커밋과 한 트랜잭션이 아니라서, 얹은 뒤 이것을 적지 못하면 그 행은
    /// 올리지 못한 행으로 보이고 다음 푸시가 거절된 뒤 풀이 같은 판으로 다시 적는다.
    pub fn set_history_sync_row(&self, state: &HistorySyncRow) -> Result<()> {
        put_sync_row(
            &self.tx,
            state.table.name(),
            &state.key,
            state.server_seq,
            state.synced,
        )
    }

    pub fn set_sync_row(&self, state: &SyncRowState) -> Result<()> {
        put_sync_row(
            &self.tx,
            state.table.name(),
            &state.key,
            state.server_seq,
            state.synced,
        )
    }
}

fn put_sync_row(
    tx: &rusqlite::Transaction<'_>,
    collection: &str,
    key: &str,
    server_seq: u64,
    synced: SyncStamp,
) -> Result<()> {
    tx.prepare_cached(
        "INSERT INTO sync_row \
                 (collection, key, server_seq, synced_updated_at, synced_updated_by) \
                 VALUES (?1, ?2, ?3, ?4, ?5) \
                 ON CONFLICT (collection, key) DO UPDATE SET server_seq = excluded.server_seq, \
                 synced_updated_at = excluded.synced_updated_at, \
                 synced_updated_by = excluded.synced_updated_by",
    )?
    .execute(params![
        collection,
        key,
        to_sql_seq(server_seq),
        synced.updated_at,
        synced.updated_by
    ])?;
    Ok(())
}

impl SettingsWrite<'_> {
    pub fn sync_scopes(&self) -> Result<Vec<SyncScopeState>> {
        sync_scopes(&self.tx)
    }

    pub fn set_sync_scope(&self, state: &SyncScopeState, now: UnixMillis) -> Result<()> {
        self.tx.execute(
            "INSERT INTO sync_scope (scope, enabled, held_reason, held_from_seq, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT (scope) DO UPDATE SET enabled = excluded.enabled, \
             held_reason = excluded.held_reason, held_from_seq = excluded.held_from_seq, \
             updated_at = excluded.updated_at",
            params![
                state.scope,
                state.enabled,
                state.held_reason,
                state.held_from_seq.map(to_sql_seq),
                now
            ],
        )?;
        Ok(())
    }
}

// 서버 순번은 SQLite INTEGER(i64) 안에 든다. 넘는 값은 서버가 2^63 번 넘게 받아야 생기므로 잘라 둔다.
fn to_sql_seq(seq: u64) -> i64 {
    i64::try_from(seq).unwrap_or(i64::MAX)
}

fn from_sql_seq(seq: i64) -> u64 {
    u64::try_from(seq).unwrap_or(0)
}

fn rows(conn: &Connection, table: SettingsTable) -> Result<Vec<SettingsRow>> {
    let sql = format!(
        "SELECT * FROM {} ORDER BY {}",
        table.name(),
        table.key_column()
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([], |r| row_from(r, table))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn row_from(r: &Row<'_>, table: SettingsTable) -> rusqlite::Result<SettingsRow> {
    Ok(SettingsRow {
        table,
        key: r.get(table.key_column())?,
        device_id: r.get("device_id")?,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
        updated_by: r.get("updated_by")?,
        deleted_at: r.get("deleted_at")?,
        position: if table.has_position() {
            Some(r.get("position")?)
        } else {
            None
        },
        body: if table.has_body() {
            Some(r.get("body")?)
        } else {
            None
        },
    })
}

fn sync_connection(conn: &Connection) -> Result<Option<SyncConnection>> {
    Ok(conn
        .query_row(
            "SELECT server_url, account_id, device_id, pull_seq FROM sync_state WHERE id = 1",
            [],
            |r| {
                Ok(SyncConnection {
                    server_url: r.get(0)?,
                    account_id: r.get(1)?,
                    device_id: r.get(2)?,
                    pull_seq: from_sql_seq(r.get(3)?),
                })
            },
        )
        .optional()?)
}

/// `sync_row` 에서 이 컬렉션들의 행만 고르는 조건. 이름은 이 크레이트의 상수뿐이다.
fn collection_filter(names: impl Iterator<Item = &'static str>) -> String {
    let quoted: Vec<String> = names.map(|n| format!("'{n}'")).collect();
    format!("collection IN ({})", quoted.join(", "))
}

fn sync_rows(conn: &Connection) -> Result<Vec<SyncRowState>> {
    // 기록 몫의 행(작업 D)도 같은 표에 있다. 설정 몫만 고른다.
    let sql = format!(
        "SELECT collection, key, server_seq, synced_updated_at, synced_updated_by \
         FROM sync_row WHERE {} ORDER BY collection, key",
        collection_filter(SettingsTable::ALL.into_iter().map(SettingsTable::name))
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([], |r| {
        let collection: String = r.get(0)?;
        let table = SettingsTable::from_name(&collection).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                format!("unknown sync collection {collection:?}").into(),
            )
        })?;
        Ok(SyncRowState {
            table,
            key: r.get(1)?,
            server_seq: from_sql_seq(r.get(2)?),
            synced: SyncStamp {
                updated_at: r.get(3)?,
                updated_by: r.get(4)?,
            },
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn history_sync_rows(conn: &Connection) -> Result<Vec<HistorySyncRow>> {
    let sql = format!(
        "SELECT collection, key, server_seq, synced_updated_at, synced_updated_by \
         FROM sync_row WHERE {} ORDER BY collection, key",
        collection_filter(HistoryTable::ALL.into_iter().map(HistoryTable::name))
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([], |r| {
        let collection: String = r.get(0)?;
        let table = HistoryTable::from_name(&collection).expect("filtered to history collections");
        Ok(HistorySyncRow {
            table,
            key: r.get(1)?,
            server_seq: from_sql_seq(r.get(2)?),
            synced: SyncStamp {
                updated_at: r.get(3)?,
                updated_by: r.get(4)?,
            },
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn sync_scopes(conn: &Connection) -> Result<Vec<SyncScopeState>> {
    let mut stmt = conn.prepare_cached(
        "SELECT scope, enabled, held_reason, held_from_seq FROM sync_scope ORDER BY scope",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(SyncScopeState {
            scope: r.get(0)?,
            enabled: r.get(1)?,
            held_reason: r.get(2)?,
            held_from_seq: r.get::<_, Option<i64>>(3)?.map(from_sql_seq),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;
