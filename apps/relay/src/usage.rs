//! 사용량 재기(D-99). 두 가지를 나눠 알린다: 고객이 받은 것([`Delivered`], 이용량)과 업스트림을 부른 것
//! ([`UpstreamCall`], 원가). 릴레이는 저장하지 않고 띄우는 쪽의 [`UsageSink`] 에 넘긴다. 수만 다루고 내용은 없다.
//!
//! 원가는 제공자를 감싸([`MeteredStt`]·[`MeteredLlm`]) 호출마다 적는다. 체인보다 안쪽이라 출력 검사가 버린 답도, 시간
//! 초과·취소로 버려진 호출도 남는다.

use std::sync::{Arc, Mutex, PoisonError};

use talkloft_core::{
    CancelToken, ErrorKind, LlmCapabilities, LlmProvider, LlmRequest, LlmResult, ProviderError,
    SttCapabilities, SttProvider, SttRequest, SttResult, TokenMeter, async_trait, estimate_tokens,
};
use talkloft_relay_proto::UpstreamRole;

use crate::auth::{AuthError, Caller};
use crate::limits::Allowance;
use crate::upstream::{LlmUpstream, SttUpstream};

/// 토큰 수. 업스트림이 알린 값과 추정한 값을 섞지 않는다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub estimated_input: u64,
    pub estimated_output: u64,
}

/// 고객이 받은 것(이용량).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Delivered {
    /// 통합 처리로 처리한 발화.
    pub utterances: u64,
    /// 답을 돌려준 게이트웨이 요청.
    pub gateway_requests: u64,
    pub audio_ms: u64,
    pub tokens: Tokens,
}

/// 업스트림을 한 번 부른 것(원가).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpstreamCall<'a> {
    pub role: UpstreamRole,
    /// `relay.yaml` 의 ID 와 모델 이름. 업스트림이 답에 적은 모델 이름은 쓰지 않는다 — 부를 때마다 다를 수 있다.
    pub upstream: &'a str,
    pub model: &'a str,
    /// 쓸 수 있는 답을 받지 못했다(오류, 잘린 답, 시간 초과, 취소).
    pub failed: bool,
    /// 요금이 매겨졌을 수 있지만 토큰 수를 알 수 없다. 입력만 추정한다.
    pub tokens_unknown: bool,
    pub audio_ms: u64,
    pub tokens: Tokens,
}

/// 사용량을 받고 한도를 아는 쪽. `delivered`·`called` 는 받아쓰기의 길에서 부르므로 막지 않아야 한다(디스크를 기다리지
/// 않는다).
pub trait UsageSink: Send + Sync + 'static {
    /// 이 계정에 지금 허락된 것. 세션을 열거나 게이트웨이 요청을 받을 때 부른다. 막는 호출이다(릴레이가 spawn_blocking
    /// 으로 부른다). 기본 구현은 한도 없음이다.
    fn allowance(&self, who: &Caller) -> Result<Allowance, AuthError> {
        let _ = who;
        Ok(Allowance::default())
    }
    fn delivered(&self, who: &Caller, used: Delivered);
    fn called(&self, who: &Caller, call: UpstreamCall<'_>);
}

/// 적지 않는다(시험용 릴레이).
pub struct NoUsage;

impl UsageSink for NoUsage {
    fn delivered(&self, _: &Caller, _: Delivered) {}
    fn called(&self, _: &Caller, _: UpstreamCall<'_>) {}
}

/// 한 기기의 사용량을 적는 손잡이.
#[derive(Clone)]
pub(crate) struct Meter {
    sink: Arc<dyn UsageSink>,
    who: Caller,
}

impl Meter {
    pub(crate) fn new(sink: Arc<dyn UsageSink>, who: &Caller) -> Self {
        Self {
            sink,
            who: who.clone(),
        }
    }

    pub(crate) fn delivered(&self, used: Delivered) {
        self.sink.delivered(&self.who, used);
    }
}

pub(crate) fn audio_ms(req: &SttRequest) -> u64 {
    req.pcm.len() as u64 * 1000 / u64::from(talkloft_opus::SAMPLE_RATE)
}

pub(crate) fn estimate_input(req: &LlmRequest) -> u64 {
    let messages: u64 = req
        .messages
        .iter()
        .map(|m| u64::from(estimate_tokens(m.content.expose())))
        .sum();
    messages + u64::from(estimate_tokens(req.system.expose()))
}

/// 도는 호출 하나. 끝을 알리지 않고 버려지면(시간 초과·취소로 future 를 버림) 답을 받지 못한 호출로 적는다.
struct Call<'a> {
    meter: &'a Meter,
    role: UpstreamRole,
    upstream: &'a str,
    model: &'a str,
    audio_ms: u64,
    estimated_input: u64,
    told: TokenMeter,
    ended: bool,
}

impl Call<'_> {
    /// 답을 받았다. 알리지 않은 토큰 수는 추정한다.
    fn answered(mut self, output: Option<&str>) -> Tokens {
        let tokens = match output {
            None => Tokens::default(),
            Some(text) => {
                let (input, out) = self.told.get();
                Tokens {
                    input: input.map_or(0, u64::from),
                    output: out.map_or(0, u64::from),
                    estimated_input: input.map_or(self.estimated_input, |_| 0),
                    estimated_output: out.map_or_else(|| u64::from(estimate_tokens(text)), |_| 0),
                }
            }
        };
        self.record(false, false, self.audio_ms, tokens);
        tokens
    }

    /// 업스트림이 받지 않았으면(닿지 않음, HTTP 오류, 인증) 요금이 없는 것으로 본다.
    fn failed(&mut self, kind: ErrorKind) {
        let refused = matches!(kind, ErrorKind::Unavailable | ErrorKind::Auth);
        self.unusable(!refused);
    }

    fn unusable(&mut self, charged: bool) {
        let (input, output) = self.told.get();
        let known = input.is_some() || output.is_some();
        let unknown = charged && !known && self.role == UpstreamRole::Llm;
        let tokens = Tokens {
            input: input.map_or(0, u64::from),
            output: output.map_or(0, u64::from),
            estimated_input: if unknown { self.estimated_input } else { 0 },
            estimated_output: 0,
        };
        let audio_ms = if charged { self.audio_ms } else { 0 };
        self.record(true, unknown, audio_ms, tokens);
    }

    fn record(&mut self, failed: bool, tokens_unknown: bool, audio_ms: u64, tokens: Tokens) {
        self.ended = true;
        self.meter.sink.called(
            &self.meter.who,
            UpstreamCall {
                role: self.role,
                upstream: self.upstream,
                model: self.model,
                failed,
                tokens_unknown,
                audio_ms,
                tokens,
            },
        );
    }
}

impl Drop for Call<'_> {
    fn drop(&mut self) {
        if !self.ended {
            self.unusable(true);
        }
    }
}

/// STT 업스트림을 감싸 부른 것을 적는다. 나머지는 그대로 넘긴다.
pub(crate) struct MeteredStt {
    inner: Arc<dyn SttProvider>,
    model: String,
    meter: Meter,
}

impl MeteredStt {
    pub(crate) fn new(upstream: &SttUpstream, meter: &Meter) -> Self {
        Self {
            inner: Arc::clone(&upstream.provider),
            model: upstream.model.clone(),
            meter: meter.clone(),
        }
    }
}

#[async_trait]
impl SttProvider for MeteredStt {
    fn id(&self) -> &str {
        self.inner.id()
    }

    fn capabilities(&self) -> SttCapabilities {
        self.inner.capabilities()
    }

    async fn transcribe(
        &self,
        req: SttRequest,
        cancel: CancelToken,
    ) -> Result<SttResult, ProviderError> {
        let mut call = Call {
            meter: &self.meter,
            role: UpstreamRole::Stt,
            upstream: self.inner.id(),
            model: &self.model,
            audio_ms: audio_ms(&req),
            estimated_input: 0,
            told: TokenMeter::default(),
            ended: false,
        };
        let result = self.inner.transcribe(req, cancel).await;
        match &result {
            Ok(_) => {
                call.answered(None);
            }
            Err(e) => call.failed(e.kind()),
        }
        result
    }

    fn vocabulary_sent(&self, req: &SttRequest) -> Option<usize> {
        self.inner.vocabulary_sent(req)
    }
}

/// LLM 업스트림을 감싸 부른 것을 적고, 답한 호출의 토큰 수를 `last` 에 남긴다. 나머지는 그대로 넘긴다.
pub(crate) struct MeteredLlm {
    inner: Arc<dyn LlmProvider>,
    model: String,
    meter: Meter,
    last: LastTokens,
}

/// 마지막으로 답한 호출의 토큰 수. 체인은 받아들인 답에서 멈추므로, 체인이 결과를 냈으면 그 결과의 것이다.
#[derive(Clone, Default)]
pub(crate) struct LastTokens(Arc<Mutex<Tokens>>);

impl LastTokens {
    pub(crate) fn get(&self) -> Tokens {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl MeteredLlm {
    pub(crate) fn new(upstream: &LlmUpstream, meter: &Meter, last: &LastTokens) -> Self {
        Self {
            inner: Arc::clone(&upstream.provider),
            model: upstream.model.clone(),
            meter: meter.clone(),
            last: last.clone(),
        }
    }
}

#[async_trait]
impl LlmProvider for MeteredLlm {
    fn id(&self) -> &str {
        self.inner.id()
    }

    fn capabilities(&self) -> LlmCapabilities {
        self.inner.capabilities()
    }

    fn request_params(&self, req: &LlmRequest) -> Option<serde_json::Value> {
        self.inner.request_params(req)
    }

    async fn complete(
        &self,
        req: LlmRequest,
        cancel: CancelToken,
    ) -> Result<LlmResult, ProviderError> {
        let mut call = Call {
            meter: &self.meter,
            role: UpstreamRole::Llm,
            upstream: self.inner.id(),
            model: &self.model,
            audio_ms: 0,
            estimated_input: estimate_input(&req),
            told: TokenMeter::default(),
            ended: false,
        };
        let result = self.inner.complete_metered(req, cancel, &call.told).await;
        match &result {
            Ok(result) => {
                let tokens = call.answered(Some(result.text.expose()));
                *self.last.0.lock().unwrap_or_else(PoisonError::into_inner) = tokens;
            }
            Err(e) => call.failed(e.kind()),
        }
        result
    }

    async fn warm_up(&self, cancel: CancelToken) -> Result<(), ProviderError> {
        self.inner.warm_up(cancel).await
    }
}

#[cfg(test)]
mod tests;
