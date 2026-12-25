//! 계정의 한도(D-99). 여기에는 숫자만 있다. 넘었는지는 쓰는 자리마다 본다.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use super::{Db, Error, Result};

/// 한도의 종류. DB 에는 [`name`](Self::name) 으로 적는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitKind {
    /// 한 달(UTC)에 말할 수 있는 길이(밀리초).
    AudioMs,
    /// 한 달(UTC)에 쓸 수 있는 정리 토큰(입력 + 출력, 추정 포함).
    Tokens,
    /// 동시에 처리하는 발화(열린 세션 + 게이트웨이 요청).
    Concurrent,
    /// 봉투의 저장량(바이트).
    StorageBytes,
    /// 해제하지 않은 기기 수.
    Devices,
    /// 1분 동기화 요청 수.
    RequestsPerMinute,
}

impl LimitKind {
    pub const ALL: [Self; 6] = [
        Self::AudioMs,
        Self::Tokens,
        Self::Concurrent,
        Self::StorageBytes,
        Self::Devices,
        Self::RequestsPerMinute,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::AudioMs => "audio_ms",
            Self::Tokens => "tokens",
            Self::Concurrent => "concurrent",
            Self::StorageBytes => "storage_bytes",
            Self::Devices => "devices",
            Self::RequestsPerMinute => "requests_per_minute",
        }
    }
}

/// 한 계정의 한도. 없는 것은 `None` 이다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AccountLimits {
    pub audio_ms: Option<u64>,
    pub tokens: Option<u64>,
    pub concurrent: Option<u64>,
    pub storage_bytes: Option<u64>,
    pub devices: Option<u64>,
    pub requests_per_minute: Option<u64>,
}

impl AccountLimits {
    pub fn get(&self, kind: LimitKind) -> Option<u64> {
        match kind {
            LimitKind::AudioMs => self.audio_ms,
            LimitKind::Tokens => self.tokens,
            LimitKind::Concurrent => self.concurrent,
            LimitKind::StorageBytes => self.storage_bytes,
            LimitKind::Devices => self.devices,
            LimitKind::RequestsPerMinute => self.requests_per_minute,
        }
    }

    fn set(&mut self, kind: LimitKind, value: u64) {
        let slot = match kind {
            LimitKind::AudioMs => &mut self.audio_ms,
            LimitKind::Tokens => &mut self.tokens,
            LimitKind::Concurrent => &mut self.concurrent,
            LimitKind::StorageBytes => &mut self.storage_bytes,
            LimitKind::Devices => &mut self.devices,
            LimitKind::RequestsPerMinute => &mut self.requests_per_minute,
        };
        *slot = Some(value);
    }

    /// DB 의 한 행을 담는다. 더 새 서버가 적은 종류는 이 서버가 지키지 못하므로 건너뛴다.
    fn set_named(&mut self, name: &str, value: i64) {
        if let Some(kind) = LimitKind::ALL.into_iter().find(|k| k.name() == name) {
            self.set(kind, u64::try_from(value).unwrap_or(0));
        }
    }
}

impl Db {
    /// 계정의 한도. 모르는 계정도 한도가 없는 것으로 답한다. 받아쓰기의 길에서 부르므로 읽기 연결을 쓴다.
    pub fn limits(&self, account_id: &str) -> Result<AccountLimits> {
        read_limits(&self.reader(), account_id)
    }

    /// 한도를 정한 계정과 그 한도. 콘솔의 목록이 쓴다.
    pub fn all_limits(&self) -> Result<HashMap<String, AccountLimits>> {
        let conn = self.reports();
        let mut stmt = conn.prepare("SELECT account_id, kind, value FROM account_limit")?;
        let mut rows = stmt.query([])?;
        let mut all: HashMap<String, AccountLimits> = HashMap::new();
        while let Some(row) = rows.next()? {
            let kind: String = row.get(1)?;
            all.entry(row.get(0)?)
                .or_default()
                .set_named(&kind, row.get(2)?);
        }
        Ok(all)
    }

    /// 한도를 바꾼다. `None` 은 한도 없음이다. 주지 않은 종류는 그대로다.
    pub fn set_limits(&self, account_id: &str, changes: &[(LimitKind, Option<u64>)]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM account WHERE id = ?1",
                params![account_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(Error::NotFound);
        }
        for (kind, value) in changes {
            match value {
                Some(value) => tx.execute(
                    "INSERT INTO account_limit (account_id, kind, value) VALUES (?1, ?2, ?3)
                     ON CONFLICT (account_id, kind) DO UPDATE SET value = excluded.value",
                    params![
                        account_id,
                        kind.name(),
                        i64::try_from(*value).unwrap_or(i64::MAX)
                    ],
                )?,
                None => tx.execute(
                    "DELETE FROM account_limit WHERE account_id = ?1 AND kind = ?2",
                    params![account_id, kind.name()],
                )?,
            };
        }
        tx.commit()?;
        Ok(())
    }

    /// `from` 부터 적힌 이용량: (음성 밀리초, 추정까지 더한 토큰). 읽기 연결을 쓴다.
    pub fn used_since(&self, account_id: &str, from: &str) -> Result<(u64, u64)> {
        let found = self.reader().query_row(
            "SELECT COALESCE(sum(audio_ms), 0),
               COALESCE(sum(input_tokens + output_tokens + estimated_input_tokens
                 + estimated_output_tokens), 0)
             FROM usage_day WHERE account_id = ?1 AND day >= ?2",
            params![account_id, from],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )?;
        let count = |n: i64| u64::try_from(n).unwrap_or(0);
        Ok((count(found.0), count(found.1)))
    }
}

pub(super) fn read_limits(conn: &Connection, account_id: &str) -> Result<AccountLimits> {
    let mut stmt =
        conn.prepare_cached("SELECT kind, value FROM account_limit WHERE account_id = ?1")?;
    let mut rows = stmt.query(params![account_id])?;
    let mut limits = AccountLimits::default();
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        limits.set_named(&name, row.get(1)?);
    }
    Ok(limits)
}
