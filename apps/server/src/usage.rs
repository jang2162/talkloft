//! 사용량 기록(D-99, docs/guides/design/server.md 「사용량」). 메모리에 계정·기기·날짜마다의 합계를 모아 두고
//! [`WRITE_EVERY`] 마다 DB 에 쓴다. 적는 쪽은 디스크를 기다리지 않는다: 쓰지 못하면 메모리에 두고 다음에 다시 쓰며,
//! 받아쓰기와 동기화는 그대로 돈다.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use talkloft_relay::{
    Allowance, AuthError, Budget, Caller, Delivered, Tokens, UpstreamCall, UsageSink,
};
use talkloft_relay_proto::UpstreamRole;
use talkloft_sync_server::Db;
use talkloft_sync_server::db::{
    self, Authed, DayKey, TokenCounts, UpstreamCounts, UpstreamKey, UsageBatch, UsageCounts,
};

/// 모은 합계를 쓰는 간격. 서버가 갑자기 죽으면 이만큼을 잃는다.
pub const WRITE_EVERY: Duration = Duration::from_secs(5);

/// 합계를 두는 달 수. 작년 같은 달과 견줄 수 있는 가장 짧은 기간이다.
pub const KEEP_MONTHS: i32 = 13;

/// 쓰기가 이어서 실패할 때 경고하는 간격.
const WARN_EVERY: Duration = Duration::from_secs(60);

pub struct UsageRecorder {
    db: Arc<Db>,
    pending: Mutex<UsageBatch>,
    writing: Mutex<Written>,
}

/// 쓰는 쪽의 상태. 이것을 쥔 쪽만 쓴다.
#[derive(Default)]
struct Written {
    /// 지난 합계를 마지막으로 지운 날.
    pruned_on: Option<Date>,
    warned_at: Option<std::time::Instant>,
}

/// 지금의 날짜(UTC).
pub fn today() -> Date {
    Timestamp::now().to_zoned(TimeZone::UTC).date()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn counts(tokens: Tokens) -> TokenCounts {
    TokenCounts {
        input: tokens.input,
        output: tokens.output,
        estimated_input: tokens.estimated_input,
        estimated_output: tokens.estimated_output,
    }
}

fn key(account: &str, device: &str) -> DayKey {
    DayKey {
        account: account.to_owned(),
        device: device.to_owned(),
        day: today().to_string(),
    }
}

impl UsageRecorder {
    pub fn new(db: Arc<Db>) -> Self {
        Self {
            db,
            pending: Mutex::default(),
            writing: Mutex::default(),
        }
    }

    /// 인증된 동기화 요청 하나.
    pub fn sync_request(&self, who: &Authed) {
        self.used(
            key(&who.account_id, &who.device_id),
            &UsageCounts {
                sync_requests: 1,
                ..UsageCounts::default()
            },
        );
    }

    fn used(&self, key: DayKey, more: &UsageCounts) {
        lock(&self.pending).days.entry(key).or_default().add(more);
    }

    /// 모은 것을 DB 에 쓴다. 쓰지 못하면 도로 넣고 `false` 다. 막는 호출이다.
    pub fn flush(&self) -> bool {
        let mut writing = lock(&self.writing);
        let batch = std::mem::take(&mut *lock(&self.pending));
        if batch.is_empty() {
            return true;
        }
        let Err(e) = self.db.add_usage(&batch) else {
            writing.warned_at = None;
            return true;
        };
        lock(&self.pending).merge(batch);
        if writing
            .warned_at
            .is_none_or(|at| at.elapsed() >= WARN_EVERY)
        {
            writing.warned_at = Some(std::time::Instant::now());
            tracing::warn!(error = %e, "cannot write usage totals; keeping them in memory");
        }
        false
    }

    /// 기간이 지난 합계를 하루 한 번 지운다. 막는 호출이다.
    pub fn prune(&self, today: Date) {
        let mut writing = lock(&self.writing);
        if writing.pruned_on == Some(today) {
            return;
        }
        let oldest = today.saturating_sub(KEEP_MONTHS.months());
        match self.db.delete_usage_before(&oldest.to_string()) {
            Ok(_) => writing.pruned_on = Some(today),
            Err(e) => tracing::debug!(error = %e, "cannot delete old usage totals"),
        }
    }
}

impl UsageRecorder {
    /// 이번 달의 한도와 쓴 양. 한도가 없는 계정은 쓴 양을 세지 않는다.
    fn allowed(&self, account: &str, now: Timestamp) -> db::Result<Allowance> {
        let limits = self.db.limits(account)?;
        let mut allowed = Allowance {
            concurrent: limits.concurrent,
            ..Allowance::default()
        };
        if limits.audio_ms.is_none() && limits.tokens.is_none() {
            return Ok(allowed);
        }
        let now = now.to_zoned(TimeZone::UTC);
        let first = now.date().first_of_month();
        let from = first.to_string();
        // DB 를 먼저 읽는다. 그 사이에 쓰인 몫은 한 번 빠질 뿐 두 번 세지 않는다.
        let (mut audio_ms, mut tokens) = self.db.used_since(account, &from)?;
        for (key, counts) in &lock(&self.pending).days {
            if key.account == account && key.day >= from {
                audio_ms += counts.audio_ms;
                tokens += counts.tokens.total();
            }
        }
        let budget = |used, limit: Option<u64>| limit.map(|limit| Budget { used, limit });
        allowed.audio_ms = budget(audio_ms, limits.audio_ms);
        allowed.tokens = budget(tokens, limits.tokens);
        allowed.resets_in = first
            .saturating_add(1.month())
            .to_zoned(TimeZone::UTC)
            .ok()
            .and_then(|next| Duration::try_from(next.timestamp() - now.timestamp()).ok())
            .unwrap_or_default();
        Ok(allowed)
    }
}

impl UsageSink for UsageRecorder {
    fn allowance(&self, who: &Caller) -> Result<Allowance, AuthError> {
        self.allowed(&who.account, Timestamp::now()).map_err(|e| {
            tracing::error!(error = %e, "limit lookup failed");
            AuthError
        })
    }

    fn delivered(&self, who: &Caller, used: Delivered) {
        self.used(
            key(&who.account, &who.device),
            &UsageCounts {
                utterances: used.utterances,
                gateway_requests: used.gateway_requests,
                sync_requests: 0,
                audio_ms: used.audio_ms,
                tokens: counts(used.tokens),
            },
        );
    }

    fn called(&self, who: &Caller, call: UpstreamCall<'_>) {
        let key = UpstreamKey {
            day: key(&who.account, &who.device),
            role: match call.role {
                UpstreamRole::Stt => "stt",
                UpstreamRole::Llm => "llm",
            },
            upstream: call.upstream.to_owned(),
            model: call.model.to_owned(),
        };
        let more = UpstreamCounts {
            calls: 1,
            failed_calls: u64::from(call.failed),
            unknown_token_calls: u64::from(call.tokens_unknown),
            audio_ms: call.audio_ms,
            tokens: counts(call.tokens),
        };
        lock(&self.pending)
            .upstreams
            .entry(key)
            .or_default()
            .add(&more);
    }
}

/// 주기마다 쓰는 작업. tokio 런타임 안에서 부른다.
pub(crate) fn spawn_writer(usage: &Arc<UsageRecorder>) -> tokio::task::JoinHandle<()> {
    let usage = Arc::clone(usage);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(WRITE_EVERY).await;
            let usage = Arc::clone(&usage);
            let wrote = tokio::task::spawn_blocking(move || {
                usage.flush();
                usage.prune(today());
            });
            if let Err(e) = wrote.await {
                tracing::error!(error = %e, "the usage writer failed");
            }
        }
    })
}
