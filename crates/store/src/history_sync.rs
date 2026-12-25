//! 동기화가 쓰는 기록 DB 의 행(D-71 작업 D, sync.md 「받아쓰기 기록 몫」). 기록 몫은 `device`·`utterance`·`correction`
//! 의 정한 열만 주고받는다: 발화는 결과 글(`raw_text`·`replaced_text`·`final_text`)·`status`·`app_id`·`profile_id`·
//! `mode`·`output_mode`·시각, 수정은 행 전체, 기기는 이름. 트레이스 열과 선택 텍스트 열은 이 파일의 타입에 칸이 없어
//! 봉투에 실릴 길이 없다.
//!
//! **한 행은 그 행을 만든 기기만 쓴다.** 발화·수정·기기 행을 다른 기기가 고치는 쓰기 길이 없다(수정은 새 행을 더하고,
//! `status` 는 만든 기기가 입력 결과를 알릴 때만 바뀐다). 그래서 판의 「쓴 기기」(`updated_by`)는 늘 `device_id` 이고
//! 기록 DB 에 `updated_by` 열을 두지 않았다. 다른 기기가 고치는 쓰기(예: 다른 기기의 발화를 기록에서 지우기)를 더하려면
//! 먼저 기록 DB 판을 올려 `updated_by` 를 두고 [`HISTORY_SYNC_SCHEMA_VERSION`] 을 올린다 — 그렇지 않으면 같은 밀리초의
//! 두 판이 같은 판으로 보여 기기마다 다른 값으로 남는다.

use std::collections::HashSet;
use std::str::FromStr;

use rusqlite::{OptionalExtension, Row, Transaction, TransactionBehavior, params};
use ulid::Ulid;

use crate::error::{Error, Result};
use crate::settings::SyncStamp;
use crate::store::Store;
use crate::types::{
    CorrectionSource, DeviceId, OutputMode, SensitiveText, UnixMillis, UtteranceId, UtteranceMode,
    UtteranceStatus,
};

/// 기록 몫 봉투의 값 판(봉투 평문의 `schema`). 기록 DB `user_version` 과 따로 센다(D-78 「확인할 것」의 첫 길).
///
/// **동기화하는 열의 모양이나 값 목록이 바뀔 때 올린다** — `utterance.status`·`mode`·`output_mode`,
/// `correction.source` 에 값을 더하거나, 동기화하는 열을 더하거나 뜻을 바꿀 때. 이 판보다 새 봉투를 받은 기기는 기록 몫을
/// 보류하고 앱을 올리라고 알린다(D-71 「판」). 모르는 `status` 하나가 받는 기기의 기록 목록·통계 읽기 전체를 오류로
/// 만드는 일(D-78)을 이 판이 막는다. 값 목록을 바꾸고 이 판을 올리지 않으면 store 시험
/// `history_sync_value_lists_are_pinned_to_the_value_version` 이 깨진다.
pub const HISTORY_SYNC_SCHEMA_VERSION: u32 = 1;

/// 기록 몫의 테이블. 동기화의 「컬렉션」 이름은 테이블 이름이다. `ALL` 의 순서가 받은 행을 얹는 순서다(가리키는 쪽이
/// 뒤: 기기 ← 발화 ← 수정).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HistoryTable {
    Device,
    Utterance,
    Correction,
}

impl HistoryTable {
    pub const ALL: [HistoryTable; 3] = [Self::Device, Self::Utterance, Self::Correction];

    pub fn name(self) -> &'static str {
        match self {
            Self::Device => "device",
            Self::Utterance => "utterance",
            Self::Correction => "correction",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }
}

/// 동기화하는 발화 열.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncedUtterance {
    pub app_id: Option<String>,
    pub profile_id: Option<String>,
    pub raw_text: Option<SensitiveText>,
    pub replaced_text: Option<SensitiveText>,
    pub final_text: Option<SensitiveText>,
    pub status: UtteranceStatus,
    pub mode: Option<UtteranceMode>,
    pub output_mode: Option<OutputMode>,
}

/// 동기화하는 수정 열(행 전체).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncedCorrection {
    pub utterance_id: UtteranceId,
    pub corrected_text: SensitiveText,
    pub source: CorrectionSource,
    pub edit_ops_json: Option<SensitiveText>,
    pub use_as_example: bool,
}

/// 테이블마다 다른 칸.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryValues {
    /// 기기 이름(호스트 이름). 서버도 기기 이름을 평문으로 안다(sync.md 「HTTP 와 인증」).
    Device {
        name: String,
    },
    Utterance(SyncedUtterance),
    Correction(SyncedCorrection),
}

/// 톰스톤까지 포함한 기록 몫의 한 행. 내용 칸은 [`SensitiveText`] 라 `Debug` 가 글을 내지 않는다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryRow {
    /// 행의 ULID(정규 글자 26자).
    pub id: String,
    /// 행을 만든(그리고 쓰는) 기기.
    pub device_id: DeviceId,
    pub created_at: UnixMillis,
    pub updated_at: UnixMillis,
    pub deleted_at: Option<UnixMillis>,
    pub values: HistoryValues,
}

impl HistoryRow {
    pub fn table(&self) -> HistoryTable {
        match self.values {
            HistoryValues::Device { .. } => HistoryTable::Device,
            HistoryValues::Utterance(_) => HistoryTable::Utterance,
            HistoryValues::Correction(_) => HistoryTable::Correction,
        }
    }

    /// 판. 쓴 기기는 만든 기기다(맨 위 설명).
    pub fn stamp(&self) -> SyncStamp {
        SyncStamp {
            updated_at: self.updated_at,
            updated_by: self.device_id,
        }
    }
}

/// 설정 DB `sync_row` 의 기록 몫 한 행: 그 행을 서버와 마지막으로 맞춘 판. 설정 몫의
/// [`SyncRowState`](crate::SyncRowState) 와 같은 표에 컬렉션 이름으로 갈려 든다 — 그래서 「연결 끊기」·되감긴 서버의
/// 상태 지우기가 기록 몫까지 함께 지운다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistorySyncRow {
    pub table: HistoryTable,
    pub key: String,
    pub server_seq: u64,
    pub synced: SyncStamp,
}

impl Store {
    /// 동기화가 여는 기록 DB. 파일을 만들지 않고 WAL 전환·마이그레이션도 하지 않으며 판이 다르면 열지 않는다 — 판 올리기는
    /// 앱(받아쓰기 쪽)이 연 [`Store::open`] 의 몫이다. 동기화는 앱의 기록 연결과 다른 연결로 쓰고, 같은 행을 동시에 쓰면
    /// SQLite 쓰기 잠금이 한 줄로 세운다.
    pub fn open_for_sync(path: impl AsRef<std::path::Path>) -> Result<Self> {
        let flags =
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let store = Self::open_existing_for(path.as_ref(), flags)?;
        store.conn.pragma_update(None, "foreign_keys", true)?;
        Ok(store)
    }

    /// 톰스톤까지 한 테이블의 모든 행의 판(ID 순). 올리지 못한 행을 가리는 데 쓴다 — 내용은 읽지 않는다.
    pub fn history_stamps(&self, table: HistoryTable) -> Result<Vec<(String, SyncStamp)>> {
        let sql = format!(
            "SELECT id, updated_at, device_id FROM {} ORDER BY id",
            table.name()
        );
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                SyncStamp {
                    updated_at: r.get(1)?,
                    updated_by: r.get(2)?,
                },
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 지운 발화와 수정, 그리고 지운 발화에 딸린 수정의 ID. 발화를 지워도 그 수정은 톰스톤이 되지 않는다.
    pub fn deleted_history_ids(&self) -> Result<HashSet<String>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id FROM utterance WHERE deleted_at IS NOT NULL \
             UNION ALL \
             SELECT c.id FROM correction c JOIN utterance u ON u.id = c.utterance_id \
             WHERE c.deleted_at IS NOT NULL OR u.deleted_at IS NOT NULL",
        )?;
        let ids = stmt.query_map([], |r| r.get(0))?;
        Ok(ids.collect::<rusqlite::Result<_>>()?)
    }

    /// 톰스톤까지 행 하나(동기화하는 열만).
    pub fn history_row(&self, table: HistoryTable, id: &str) -> Result<Option<HistoryRow>> {
        history_row(&self.conn, table, id)
    }

    /// 받은 기록 행을 얹는 쓰기 트랜잭션 하나. `f` 가 `Err` 면 되돌린다.
    pub fn write_history<T, E: From<Error>>(
        &mut self,
        f: impl FnOnce(&HistoryWrite<'_>) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(Error::from)?;
        let write = HistoryWrite { tx };
        let out = f(&write)?;
        write.tx.commit().map_err(Error::from)?;
        Ok(out)
    }
}

/// [`Store::write_history`] 의 트랜잭션.
pub struct HistoryWrite<'a> {
    tx: Transaction<'a>,
}

impl HistoryWrite<'_> {
    pub fn row(&self, table: HistoryTable, id: &str) -> Result<Option<HistoryRow>> {
        history_row(&self.tx, table, id)
    }

    /// 그 ID 의 행이 있는가(톰스톤 포함). 받은 발화·수정이 가리키는 기기·발화가 있는지 본다.
    pub fn exists(&self, table: HistoryTable, id: &str) -> Result<bool> {
        let sql = format!(
            "SELECT EXISTS(SELECT 1 FROM {} WHERE id = ?1)",
            table.name()
        );
        Ok(self
            .tx
            .prepare_cached(&sql)?
            .query_row([id], |r| r.get(0))?)
    }

    /// 다른 기기에서 받아 이긴 판을 그대로 쓴다. 행이 없으면 받은 열로 만들고(동기화하지 않는 열은 NULL), 있으면 동기화하는
    /// 열과 `updated_at`·`deleted_at` 만 바꾼다 — 이 기기의 트레이스 열·`device_id`·`created_at`·수정의 `utterance_id` 는
    /// 그대로다. 시각을 이 기기 시각으로 바꾸지 않는다.
    ///
    /// `id` 가 정규 ULID 글자가 아니면 쓰지 않고 [`Error::InvalidHistoryRow`]. 가리키는 기기·발화가 없으면 외래 키에 걸려
    /// 실패한다 — 부르는 쪽(talkloft-sync)이 먼저 [`exists`](Self::exists) 로 본다.
    pub fn put_received(&self, row: &HistoryRow) -> Result<()> {
        let canonical = Ulid::from_str(&row.id)
            .map(|u| u.to_string() == row.id)
            .unwrap_or(false);
        if !canonical {
            return Err(Error::InvalidHistoryRow("id is not a canonical ULID"));
        }
        match &row.values {
            HistoryValues::Device { name } => {
                self.tx
                    .prepare_cached(
                        "INSERT INTO device (id, device_id, created_at, updated_at, deleted_at, name) \
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
                         ON CONFLICT (id) DO UPDATE SET updated_at = excluded.updated_at, \
                         deleted_at = excluded.deleted_at, name = excluded.name",
                    )?
                    .execute(params![
                        row.id,
                        row.device_id,
                        row.created_at,
                        row.updated_at,
                        row.deleted_at,
                        name
                    ])?;
            }
            HistoryValues::Utterance(u) => {
                self.tx
                    .prepare_cached(
                        "INSERT INTO utterance (id, device_id, created_at, updated_at, deleted_at, \
                         app_id, profile_id, raw_text, replaced_text, final_text, status, mode, output_mode) \
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13) \
                         ON CONFLICT (id) DO UPDATE SET updated_at = excluded.updated_at, \
                         deleted_at = excluded.deleted_at, app_id = excluded.app_id, \
                         profile_id = excluded.profile_id, raw_text = excluded.raw_text, \
                         replaced_text = excluded.replaced_text, final_text = excluded.final_text, \
                         status = excluded.status, mode = excluded.mode, output_mode = excluded.output_mode",
                    )?
                    .execute(params![
                        row.id,
                        row.device_id,
                        row.created_at,
                        row.updated_at,
                        row.deleted_at,
                        u.app_id,
                        u.profile_id,
                        u.raw_text,
                        u.replaced_text,
                        u.final_text,
                        u.status,
                        u.mode,
                        u.output_mode
                    ])?;
            }
            HistoryValues::Correction(c) => {
                self.tx
                    .prepare_cached(
                        "INSERT INTO correction (id, utterance_id, device_id, created_at, updated_at, \
                         deleted_at, corrected_text, source, edit_ops_json, use_as_example) \
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) \
                         ON CONFLICT (id) DO UPDATE SET updated_at = excluded.updated_at, \
                         deleted_at = excluded.deleted_at, corrected_text = excluded.corrected_text, \
                         source = excluded.source, edit_ops_json = excluded.edit_ops_json, \
                         use_as_example = excluded.use_as_example",
                    )?
                    .execute(params![
                        row.id,
                        c.utterance_id,
                        row.device_id,
                        row.created_at,
                        row.updated_at,
                        row.deleted_at,
                        c.corrected_text,
                        c.source,
                        c.edit_ops_json,
                        c.use_as_example
                    ])?;
            }
        }
        Ok(())
    }
}

fn history_row(
    conn: &rusqlite::Connection,
    table: HistoryTable,
    id: &str,
) -> Result<Option<HistoryRow>> {
    let sql = match table {
        HistoryTable::Device => {
            "SELECT id, device_id, created_at, updated_at, deleted_at, name FROM device WHERE id = ?1"
        }
        HistoryTable::Utterance => {
            "SELECT id, device_id, created_at, updated_at, deleted_at, app_id, profile_id, raw_text, \
             replaced_text, final_text, status, mode, output_mode FROM utterance WHERE id = ?1"
        }
        HistoryTable::Correction => {
            "SELECT id, device_id, created_at, updated_at, deleted_at, utterance_id, corrected_text, \
             source, edit_ops_json, use_as_example FROM correction WHERE id = ?1"
        }
    };
    Ok(conn
        .prepare_cached(sql)?
        .query_row([id], |r| row_from(r, table))
        .optional()?)
}

fn row_from(r: &Row<'_>, table: HistoryTable) -> rusqlite::Result<HistoryRow> {
    let values = match table {
        HistoryTable::Device => HistoryValues::Device { name: r.get(5)? },
        HistoryTable::Utterance => HistoryValues::Utterance(SyncedUtterance {
            app_id: r.get(5)?,
            profile_id: r.get(6)?,
            raw_text: r.get(7)?,
            replaced_text: r.get(8)?,
            final_text: r.get(9)?,
            status: r.get(10)?,
            mode: r.get(11)?,
            output_mode: r.get(12)?,
        }),
        HistoryTable::Correction => HistoryValues::Correction(SyncedCorrection {
            utterance_id: r.get(5)?,
            corrected_text: r.get(6)?,
            source: r.get(7)?,
            edit_ops_json: r.get(8)?,
            use_as_example: r.get(9)?,
        }),
    };
    Ok(HistoryRow {
        id: r.get(0)?,
        device_id: r.get(1)?,
        created_at: r.get(2)?,
        updated_at: r.get(3)?,
        deleted_at: r.get(4)?,
        values,
    })
}

#[cfg(test)]
#[path = "history_sync_tests.rs"]
mod tests;
