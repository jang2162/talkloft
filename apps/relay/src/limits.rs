//! 계정의 릴레이 한도(D-99 「한도는 계정마다 두고 기본은 없음」). 숫자는 띄우는 쪽이 [`UsageSink::allowance`] 로 준다.
//!
//! - 세션은 열 때만 본다. 받아들인 발화는 도중에 한도에 닿아도 끝까지 한다.
//! - 게이트웨이는 조각마다 다른 요청이라 발화의 가운데인지 알 수 없다. 같은 기기의 요청을 [`SAME_UTTERANCE`] 안에
//!   받아들였으면 이어지는 발화로 보고, 넘긴 양이 상한에 이를 때까지 받는다.
//!
//! [`UsageSink::allowance`]: crate::usage::UsageSink::allowance

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use talkloft_relay_proto::limit;
use tokio::time::Instant;

use crate::auth::Caller;
use crate::http::ApiError;

/// 같은 기기의 게이트웨이 요청 사이가 이보다 짧으면 한 발화로 본다. 판단값이다.
pub const SAME_UTTERANCE: Duration = Duration::from_secs(30);

/// 이어지는 발화가 한도를 넘길 수 있는 음성(밀리초). 세션 하나의 상한과 같다.
pub const MAX_OVER_AUDIO_MS: u64 = crate::session::MAX_SESSION_AUDIO_MS;

/// 게이트웨이의 정리 요청이 한도를 넘길 수 있는 토큰. 10분을 말한 발화의 정리 하나(어림 2만)에 여유를 둔 판단값이다.
pub const MAX_OVER_TOKENS: u64 = 50_000;

/// 이번 달에 쓴 양과 한도.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub used: u64,
    pub limit: u64,
}

/// 한 계정에 지금 허락된 것. 기본값은 한도 없음이다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Allowance {
    pub audio_ms: Option<Budget>,
    pub tokens: Option<Budget>,
    /// 동시에 처리하는 발화 수(열린 세션 + 게이트웨이 요청).
    pub concurrent: Option<u64>,
    /// 달마다의 한도가 풀릴 때까지.
    pub resets_in: Duration,
}

/// 게이트웨이 요청이 쓰려는 것.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Wants {
    Audio,
    /// 입력의 추정과 출력의 상한을 더한 토큰.
    Tokens(u64),
}

/// 지금 처리하는 것. 계정마다의 수와 답을 기다리는 정리 요청의 토큰.
#[derive(Clone, Copy, Default)]
struct Busy {
    count: u64,
    tokens: u64,
}

type BusyMap = Arc<Mutex<HashMap<String, Busy>>>;

#[derive(Default)]
pub(crate) struct Gate {
    busy: BusyMap,
    /// 기기마다 게이트웨이 요청을 마지막으로 받아들인 때.
    accepted: Mutex<HashMap<Caller, Instant>>,
}

/// 처리하는 동안 쥐는 자리. 버리면 돌려준다.
pub(crate) struct Slot {
    busy: BusyMap,
    account: String,
    tokens: u64,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut busy = lock(&self.busy);
        if let Some(now) = busy.get_mut(&self.account) {
            now.count = now.count.saturating_sub(1);
            now.tokens = now.tokens.saturating_sub(self.tokens);
            if now.count == 0 {
                busy.remove(&self.account);
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Gate {
    /// 세션을 열어도 되는가. 정리하지 않는 발화는 토큰 한도를 보지 않는다.
    pub(crate) fn session(
        &self,
        who: &Caller,
        allowed: &Allowance,
        cleans: bool,
    ) -> Result<Slot, ApiError> {
        if allowed.audio_ms.is_some_and(|b| b.used >= b.limit) {
            return Err(over(limit::AUDIO, allowed));
        }
        let mut busy = lock(&self.busy);
        let now = busy.get(&who.account).copied().unwrap_or_default();
        if cleans
            && allowed
                .tokens
                .is_some_and(|b| b.used.saturating_add(now.tokens) >= b.limit)
        {
            return Err(over(limit::TOKENS, allowed));
        }
        self.take(&mut busy, who, allowed, 0)
    }

    pub(crate) fn gateway(
        &self,
        who: &Caller,
        allowed: &Allowance,
        wants: Wants,
    ) -> Result<Slot, ApiError> {
        let same_utterance = self.same_utterance(who);
        let mut busy = lock(&self.busy);
        let now = busy.get(&who.account).copied().unwrap_or_default();
        let tokens = match wants {
            Wants::Audio => {
                if let Some(b) = allowed.audio_ms {
                    let going_on =
                        same_utterance && b.used < b.limit.saturating_add(MAX_OVER_AUDIO_MS);
                    if b.used >= b.limit && !going_on {
                        return Err(over(limit::AUDIO, allowed));
                    }
                }
                0
            }
            Wants::Tokens(tokens) => {
                if let Some(b) = allowed.tokens {
                    let used = b.used.saturating_add(now.tokens);
                    let fits =
                        used.saturating_add(tokens) <= b.limit.saturating_add(MAX_OVER_TOKENS);
                    if !fits || (used >= b.limit && !same_utterance) {
                        return Err(over(limit::TOKENS, allowed));
                    }
                }
                tokens
            }
        };
        let slot = self.take(&mut busy, who, allowed, tokens)?;
        drop(busy);
        self.touch(who);
        Ok(slot)
    }

    /// 이 기기의 요청을 받아들였다. 통합 처리가 실패해 게이트웨이로 다시 하는 발화도 이어지는 것으로 본다.
    pub(crate) fn touch(&self, who: &Caller) {
        let mut accepted = lock(&self.accepted);
        accepted.retain(|_, at| at.elapsed() < SAME_UTTERANCE);
        accepted.insert(who.clone(), Instant::now());
    }

    fn same_utterance(&self, who: &Caller) -> bool {
        lock(&self.accepted)
            .get(who)
            .is_some_and(|at| at.elapsed() < SAME_UTTERANCE)
    }

    fn take(
        &self,
        busy: &mut HashMap<String, Busy>,
        who: &Caller,
        allowed: &Allowance,
        tokens: u64,
    ) -> Result<Slot, ApiError> {
        let now = busy.get(&who.account).copied().unwrap_or_default();
        if let Some(most) = allowed.concurrent
            && now.count >= most
        {
            // 기기 상한과 같은 답이다. 기다리면 풀린다.
            return Err(ApiError::too_many(format!(
                "this account is processing {} requests, its limit",
                now.count
            )));
        }
        busy.insert(
            who.account.clone(),
            Busy {
                count: now.count + 1,
                tokens: now.tokens.saturating_add(tokens),
            },
        );
        Ok(Slot {
            busy: Arc::clone(&self.busy),
            account: who.account.clone(),
            tokens,
        })
    }
}

fn over(which: &'static str, allowed: &Allowance) -> ApiError {
    ApiError::over_limit(which, allowed.resets_in)
}

#[cfg(test)]
mod tests;
