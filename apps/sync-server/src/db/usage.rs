//! 사용량 합계의 저장(D-99). 무엇을 세는지는 부르는 쪽(`apps/server`)이 정한다.

use std::collections::HashMap;

use rusqlite::{TransactionBehavior, params};

use super::{Db, Result};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TokenCounts {
    pub input: u64,
    pub output: u64,
    pub estimated_input: u64,
    pub estimated_output: u64,
}

impl TokenCounts {
    /// 한도와 견줄 수. 추정값도 더한다.
    pub fn total(&self) -> u64 {
        self.input + self.output + self.estimated_input + self.estimated_output
    }

    pub fn add(&mut self, more: &Self) {
        self.input += more.input;
        self.output += more.output;
        self.estimated_input += more.estimated_input;
        self.estimated_output += more.estimated_output;
    }
}

/// 고객이 받은 것(이용량).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UsageCounts {
    pub utterances: u64,
    pub gateway_requests: u64,
    pub sync_requests: u64,
    pub audio_ms: u64,
    pub tokens: TokenCounts,
}

impl UsageCounts {
    pub fn add(&mut self, more: &Self) {
        self.utterances += more.utterances;
        self.gateway_requests += more.gateway_requests;
        self.sync_requests += more.sync_requests;
        self.audio_ms += more.audio_ms;
        self.tokens.add(&more.tokens);
    }
}

/// 업스트림을 부른 것(원가).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UpstreamCounts {
    pub calls: u64,
    pub failed_calls: u64,
    pub unknown_token_calls: u64,
    pub audio_ms: u64,
    pub tokens: TokenCounts,
}

impl UpstreamCounts {
    pub fn add(&mut self, more: &Self) {
        self.calls += more.calls;
        self.failed_calls += more.failed_calls;
        self.unknown_token_calls += more.unknown_token_calls;
        self.audio_ms += more.audio_ms;
        self.tokens.add(&more.tokens);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DayKey {
    pub account: String,
    pub device: String,
    /// UTC 의 `YYYY-MM-DD`.
    pub day: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct UpstreamKey {
    pub day: DayKey,
    /// `stt`·`llm`.
    pub role: &'static str,
    pub upstream: String,
    pub model: String,
}

/// 아직 쓰지 않은 합계.
#[derive(Debug, Default)]
pub struct UsageBatch {
    pub days: HashMap<DayKey, UsageCounts>,
    pub upstreams: HashMap<UpstreamKey, UpstreamCounts>,
}

impl UsageBatch {
    pub fn is_empty(&self) -> bool {
        self.days.is_empty() && self.upstreams.is_empty()
    }

    pub fn merge(&mut self, other: Self) {
        for (key, counts) in other.days {
            self.days.entry(key).or_default().add(&counts);
        }
        for (key, counts) in other.upstreams {
            self.upstreams.entry(key).or_default().add(&counts);
        }
    }
}

/// 읽을 범위: 날짜(양 끝 포함)와 계정.
#[derive(Clone, Copy, Debug)]
pub struct UsageRange<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub account: Option<&'a str>,
    /// 기기마다 가른다. 아니면 계정의 합계다.
    pub by_device: bool,
}

/// 합계 한 줄의 주인.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageOwner {
    pub account_id: String,
    pub account_name: String,
    /// [`UsageRange::by_device`] 일 때만.
    pub device_id: Option<String>,
    /// 그 계정에 지금 없는 기기(다른 계정으로 옮긴 기기)면 `None`.
    pub device_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpstreamRow {
    pub owner: UsageOwner,
    pub role: String,
    pub upstream: String,
    pub model: String,
    pub counts: UpstreamCounts,
}

fn stored(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn count(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<u64> {
    Ok(u64::try_from(row.get::<_, i64>(column)?).unwrap_or(0))
}

fn tokens(row: &rusqlite::Row<'_>, first: usize) -> rusqlite::Result<TokenCounts> {
    Ok(TokenCounts {
        input: count(row, first)?,
        output: count(row, first + 1)?,
        estimated_input: count(row, first + 2)?,
        estimated_output: count(row, first + 3)?,
    })
}

fn owner(row: &rusqlite::Row<'_>) -> rusqlite::Result<UsageOwner> {
    Ok(UsageOwner {
        account_id: row.get(0)?,
        account_name: row.get(1)?,
        device_id: row.get(2)?,
        device_name: row.get(3)?,
    })
}

const TOKEN_SUMS: &str = "sum(u.input_tokens), sum(u.output_tokens), sum(u.estimated_input_tokens), \
                          sum(u.estimated_output_tokens)";

/// 주인의 네 열을 앞에 두고 `sums` 를 더하는 SELECT. `keys` 는 더 가를 열이다.
fn summed(table: &str, keys: &str, sums: &str, by_device: bool) -> String {
    let (device, group) = if by_device {
        ("u.device_id, d.name", ", u.device_id")
    } else {
        ("NULL, NULL", "")
    };
    format!(
        "SELECT u.account_id, a.name, {device}{keys}, {sums}, {TOKEN_SUMS}
         FROM {table} u JOIN account a ON a.id = u.account_id
         LEFT JOIN device d ON d.account_id = u.account_id AND d.id = u.device_id
         WHERE u.day BETWEEN ?1 AND ?2 AND (?3 IS NULL OR u.account_id = ?3)
         GROUP BY u.account_id{group}{keys}
         ORDER BY a.created_at, u.account_id{group}{keys}"
    )
}

impl Db {
    /// 합계를 더한다. 한 트랜잭션이라 모두 쓰거나 하나도 쓰지 않는다. 그 사이 지운 계정의 몫은 버린다.
    pub fn add_usage(&self, batch: &UsageBatch) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut add = tx.prepare(
                "INSERT INTO usage_day AS t (account_id, device_id, day, utterances, gateway_requests,
                   sync_requests, audio_ms, input_tokens, output_tokens, estimated_input_tokens,
                   estimated_output_tokens)
                 SELECT id, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11 FROM account WHERE id = ?1
                 ON CONFLICT (account_id, device_id, day) DO UPDATE SET
                   utterances = t.utterances + excluded.utterances,
                   gateway_requests = t.gateway_requests + excluded.gateway_requests,
                   sync_requests = t.sync_requests + excluded.sync_requests,
                   audio_ms = t.audio_ms + excluded.audio_ms,
                   input_tokens = t.input_tokens + excluded.input_tokens,
                   output_tokens = t.output_tokens + excluded.output_tokens,
                   estimated_input_tokens = t.estimated_input_tokens + excluded.estimated_input_tokens,
                   estimated_output_tokens = t.estimated_output_tokens + excluded.estimated_output_tokens",
            )?;
            for (key, c) in &batch.days {
                add.execute(params![
                    key.account,
                    key.device,
                    key.day,
                    stored(c.utterances),
                    stored(c.gateway_requests),
                    stored(c.sync_requests),
                    stored(c.audio_ms),
                    stored(c.tokens.input),
                    stored(c.tokens.output),
                    stored(c.tokens.estimated_input),
                    stored(c.tokens.estimated_output),
                ])?;
            }
            let mut add = tx.prepare(
                "INSERT INTO upstream_day AS t (account_id, device_id, day, role, upstream, model, calls,
                   failed_calls, unknown_token_calls, audio_ms, input_tokens, output_tokens,
                   estimated_input_tokens, estimated_output_tokens)
                 SELECT id, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14 FROM account
                 WHERE id = ?1
                 ON CONFLICT (account_id, device_id, day, role, upstream, model) DO UPDATE SET
                   calls = t.calls + excluded.calls,
                   failed_calls = t.failed_calls + excluded.failed_calls,
                   unknown_token_calls = t.unknown_token_calls + excluded.unknown_token_calls,
                   audio_ms = t.audio_ms + excluded.audio_ms,
                   input_tokens = t.input_tokens + excluded.input_tokens,
                   output_tokens = t.output_tokens + excluded.output_tokens,
                   estimated_input_tokens = t.estimated_input_tokens + excluded.estimated_input_tokens,
                   estimated_output_tokens = t.estimated_output_tokens + excluded.estimated_output_tokens",
            )?;
            for (key, c) in &batch.upstreams {
                add.execute(params![
                    key.day.account,
                    key.day.device,
                    key.day.day,
                    key.role,
                    key.upstream,
                    key.model,
                    stored(c.calls),
                    stored(c.failed_calls),
                    stored(c.unknown_token_calls),
                    stored(c.audio_ms),
                    stored(c.tokens.input),
                    stored(c.tokens.output),
                    stored(c.tokens.estimated_input),
                    stored(c.tokens.estimated_output),
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// `day` 보다 앞선 날의 합계를 지운다. 지운 행 수.
    pub fn delete_usage_before(&self, day: &str) -> Result<usize> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut deleted = 0;
        for table in ["usage_day", "upstream_day"] {
            deleted += tx.execute(&format!("DELETE FROM {table} WHERE day < ?1"), params![day])?;
        }
        tx.commit()?;
        Ok(deleted)
    }

    pub fn usage(&self, range: &UsageRange<'_>) -> Result<Vec<(UsageOwner, UsageCounts)>> {
        let conn = self.reports();
        let mut stmt = conn.prepare(&summed(
            "usage_day",
            "",
            "sum(u.utterances), sum(u.gateway_requests), sum(u.sync_requests), sum(u.audio_ms)",
            range.by_device,
        ))?;
        let rows = stmt.query_map(params![range.from, range.to, range.account], |r| {
            Ok((
                owner(r)?,
                UsageCounts {
                    utterances: count(r, 4)?,
                    gateway_requests: count(r, 5)?,
                    sync_requests: count(r, 6)?,
                    audio_ms: count(r, 7)?,
                    tokens: tokens(r, 8)?,
                },
            ))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn upstream_usage(&self, range: &UsageRange<'_>) -> Result<Vec<UpstreamRow>> {
        let conn = self.reports();
        let mut stmt = conn.prepare(&summed(
            "upstream_day",
            ", u.role, u.upstream, u.model",
            "sum(u.calls), sum(u.failed_calls), sum(u.unknown_token_calls), sum(u.audio_ms)",
            range.by_device,
        ))?;
        let rows = stmt.query_map(params![range.from, range.to, range.account], |r| {
            Ok(UpstreamRow {
                owner: owner(r)?,
                role: r.get(4)?,
                upstream: r.get(5)?,
                model: r.get(6)?,
                counts: UpstreamCounts {
                    calls: count(r, 7)?,
                    failed_calls: count(r, 8)?,
                    unknown_token_calls: count(r, 9)?,
                    audio_ms: count(r, 10)?,
                    tokens: tokens(r, 11)?,
                },
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// 모든 계정이 부른 것을 역할과 업스트림마다 더한다: (역할, 업스트림, 합계).
    pub fn upstream_totals(
        &self,
        from: &str,
        to: &str,
    ) -> Result<Vec<(String, String, UpstreamCounts)>> {
        let conn = self.reports();
        let mut stmt = conn.prepare(&format!(
            "SELECT u.role, u.upstream, sum(u.calls), sum(u.failed_calls), sum(u.unknown_token_calls),
               sum(u.audio_ms), {TOKEN_SUMS}
             FROM upstream_day u WHERE u.day BETWEEN ?1 AND ?2
             GROUP BY u.role, u.upstream ORDER BY u.role, u.upstream"
        ))?;
        let rows = stmt.query_map(params![from, to], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                UpstreamCounts {
                    calls: count(r, 2)?,
                    failed_calls: count(r, 3)?,
                    unknown_token_calls: count(r, 4)?,
                    audio_ms: count(r, 5)?,
                    tokens: tokens(r, 6)?,
                },
            ))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}
