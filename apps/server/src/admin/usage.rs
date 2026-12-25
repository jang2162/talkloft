//! 콘솔의 사용량과 한도(D-99, docs/guides/design/server.md 「사용량」·「한도」). 값의 이름과 단위는 `account_limit.kind` 와
//! 같다. 집계는 따로 둔 읽기 연결에서 한다. 아직 DB 에 쓰지 않은 5초 몫은 들지 않는다.

use std::collections::HashMap;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use jiff::ToSpan;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use talkloft_sync_server::Db;
use talkloft_sync_server::db::{AccountLimits, Error, LimitKind, Result, UsageCounts, UsageRange};

use super::{AdminError, AdminJson, Shared, audited, blocking};
use crate::usage::today;

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/accounts/{id}/limits", post(set_limits))
        .route("/api/relay/usage", get(relay_usage))
}

/// 이번 달(UTC).
pub(super) struct Month {
    from: String,
    to: String,
    /// 다음 달이 시작하는 때(유닉스 밀리초).
    pub resets_at: i64,
}

impl Month {
    pub fn now() -> Self {
        Self::of(today())
    }

    fn of(day: Date) -> Self {
        let first = day.first_of_month();
        let next = first.saturating_add(1.month());
        Self {
            from: first.to_string(),
            to: day.last_of_month().to_string(),
            resets_at: next
                .to_zoned(TimeZone::UTC)
                .map_or(0, |at| at.timestamp().as_millisecond()),
        }
    }
}

/// 한 계정이 이번 달에 쓴 것: 기기 ID 마다.
#[derive(Default)]
pub(super) struct Used(HashMap<String, UsageCounts>);

impl Used {
    /// 계정 ID 마다. 기기까지 한 번에 읽는다.
    pub fn by_account(db: &Db, month: &Month) -> Result<HashMap<String, Self>> {
        let rows = db.usage(&UsageRange {
            from: &month.from,
            to: &month.to,
            account: None,
            by_device: true,
        })?;
        let mut all: HashMap<String, Self> = HashMap::new();
        for (owner, counts) in rows {
            let device = owner.device_id.unwrap_or_default();
            all.entry(owner.account_id)
                .or_default()
                .0
                .entry(device)
                .or_default()
                .add(&counts);
        }
        Ok(all)
    }

    /// 기기의 몫을 꺼낸다. 꺼내고 남은 것이 [`Self::rest`] 다.
    pub fn take(&mut self, device: &str) -> UsageCounts {
        self.0.remove(device).unwrap_or_default()
    }

    /// 해제했거나 다른 계정으로 옮긴 기기의 몫.
    pub fn rest(&self) -> UsageCounts {
        let mut sum = UsageCounts::default();
        for counts in self.0.values() {
            sum.add(counts);
        }
        sum
    }
}

/// `tokens` 는 한도가 보는 수라 추정까지 더한 것이고, `estimated_tokens` 는 그 가운데 추정이다.
pub(super) fn usage_json(used: &UsageCounts) -> Value {
    json!({
        "audio_ms": used.audio_ms,
        "tokens": used.tokens.total(),
        "estimated_tokens": used.tokens.estimated_input + used.tokens.estimated_output,
    })
}

/// 정한 한도만 든다. 없는 칸은 제한 없음이다.
pub(super) fn limits_json(limits: &AccountLimits) -> Value {
    let set = LimitKind::ALL
        .into_iter()
        .filter_map(|kind| Some((kind.name().to_owned(), json!(limits.get(kind)?))));
    Value::Object(set.collect::<Map<_, _>>())
}

/// 여섯 칸이 모두 있어야 한다. `Option` 은 빠진 칸도 `None`(제한 없음)으로 읽어, 칸을 빠뜨린 요청이 한도를 지우므로 쓰지
/// 않는다.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetLimits {
    audio_ms: Value,
    tokens: Value,
    concurrent: Value,
    storage_bytes: Value,
    devices: Value,
    requests_per_minute: Value,
}

impl SetLimits {
    fn changes(&self) -> Option<Vec<(LimitKind, Option<u64>)>> {
        LimitKind::ALL
            .into_iter()
            .map(|kind| {
                let value = match kind {
                    LimitKind::AudioMs => &self.audio_ms,
                    LimitKind::Tokens => &self.tokens,
                    LimitKind::Concurrent => &self.concurrent,
                    LimitKind::StorageBytes => &self.storage_bytes,
                    LimitKind::Devices => &self.devices,
                    LimitKind::RequestsPerMinute => &self.requests_per_minute,
                };
                if value.is_null() {
                    return Some((kind, None));
                }
                let limit = value.as_u64().filter(|n| i64::try_from(*n).is_ok())?;
                Some((kind, Some(limit)))
            })
            .collect()
    }
}

/// 이미 쓴 양보다 낮은 값도 받는다. 감사 줄에는 바꾼 값과 종류를 남기지 않는다.
async fn set_limits(
    State(console): State<Shared>,
    Path(id): Path<String>,
    AdminJson(body): AdminJson<SetLimits>,
) -> std::result::Result<StatusCode, AdminError> {
    audited("account_limits", id.clone(), move |_| {
        let changes = body
            .changes()
            .ok_or_else(|| AdminError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_limit"))?;
        console
            .server
            .db
            .set_limits(&id, &changes)
            .map_err(|error| match error {
                Error::NotFound => AdminError::new(StatusCode::NOT_FOUND, "not_found"),
                other => AdminError::internal(other),
            })
    })
    .await
    .map(|()| StatusCode::NO_CONTENT)
}

/// 추론 서버마다 이번 달에 부른 것. 지금 설정에 없는 것도 든다.
async fn relay_usage(
    State(console): State<Shared>,
) -> std::result::Result<Json<Value>, AdminError> {
    if console.server.relay.is_none() {
        return Err(AdminError::new(StatusCode::NOT_FOUND, "relay_off"));
    }
    blocking(move || {
        let month = Month::now();
        let totals = console
            .server
            .db
            .upstream_totals(&month.from, &month.to)
            .map_err(AdminError::internal)?;
        let upstreams: Vec<Value> = totals
            .into_iter()
            .map(|(role, upstream, counts)| {
                let tokens = counts.tokens;
                json!({
                    "role": role,
                    "upstream": upstream,
                    "calls": counts.calls,
                    "failed_calls": counts.failed_calls,
                    "unknown_token_calls": counts.unknown_token_calls,
                    "audio_ms": counts.audio_ms,
                    "input_tokens": tokens.input + tokens.estimated_input,
                    "output_tokens": tokens.output + tokens.estimated_output,
                    "estimated_tokens": tokens.estimated_input + tokens.estimated_output,
                })
            })
            .collect();
        Ok(Json(
            json!({ "resets_at": month.resets_at, "upstreams": upstreams }),
        ))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_month_ends_at_the_next_first_in_utc() {
        for (day, from, to, next) in [
            (
                "2026-12-31",
                "2026-12-01",
                "2026-12-31",
                "2027-01-01T00:00:00Z",
            ),
            (
                "2028-02-01",
                "2028-02-01",
                "2028-02-29",
                "2028-03-01T00:00:00Z",
            ),
        ] {
            let month = Month::of(day.parse().unwrap());
            assert_eq!((month.from.as_str(), month.to.as_str()), (from, to));
            let next: jiff::Timestamp = next.parse().unwrap();
            assert_eq!(month.resets_at, next.as_millisecond());
        }
    }
}
