//! 통합 처리의 HTTP 구현(D-74 「core 의 trait」, relay.md 「와이어 프로토콜」): core 의 [`PipelineProvider`] 를 모델 릴레이에
//! 대고 구현한다. 운반만 한다 — 시간 제한과 폴백(실패하면 그 발화를 단계별로 처음부터)은 core 의 녹음 세션이 한다.
//!
//! 다른 제공자와 같은 HTTP 규칙이다(`http.rs`): 리다이렉트를 따라가지 않고, 연결 3초, 성공
//! 본문 1 MiB, 토큰 헤더는 민감 표시. 오류 응답은 릴레이의 `ErrorResponse` 를 16 KiB 까지만 읽어 `error` 분류만 쓴다(설명
//! 문구는 쓰지 않는다). 받아쓴 글·설정 묶음·토큰은 로그·오류 어디에도 내지 않는다.
//!
//! 프록시만 다르다: 다른 제공자는 루프백일 때만 프록시를 빼지만, 릴레이는 `http` 주소이거나 루프백이면 뺀다(D-96,
//! `http::relay_skips_proxy`).

use std::sync::Arc;
use std::time::Duration;

use reqwest::header::{CONTENT_ENCODING, CONTENT_TYPE, HeaderValue};
use reqwest::{Client, RequestBuilder, StatusCode, Url};
use secrecy::SecretString;
use serde::de::DeserializeOwned;
use talkloft_core::{
    CancelToken, ChunkAck, ErrorKind, FallbackReason, PipelineAttempt, PipelineChunk,
    PipelineOutcome, PipelineProvider, PipelineSession, PipelineStart, PipelineStatus,
    PipelineTrace, ProviderError, Sensitive, async_trait,
};
use talkloft_opus::Kbps;
use talkloft_relay_proto::{
    self as proto, CHUNK_CONTENT_TYPE, ConfigBundle, ErrorResponse, FinishRequest, OpenSession,
    PROTOCOL_HEADER, PROTOCOL_VERSION, RelayInfo, SessionOpened, UtteranceMeta,
};
use tokio::time::Instant;

use crate::BuildError;
use crate::http::{self, CallError, KeyHeader};

/// 오류 응답 본문을 이만큼까지만 읽는다. `ErrorResponse` 는 짧은 영어 설명 하나다.
const MAX_ERROR_BODY_BYTES: usize = 16 * 1024;
const MISSING_TOKEN: &str = "missing relay token";
const PROTOCOL: &str = "protocol";
const BAD_SESSION_ID: &str = "bad session id";

/// 연결 확인([`relay_info`])의 시간 제한. 사람이 단추를 눌러 기다리는 값이다(규칙 11 — 누를 때만 묻는다).
pub const RELAY_CHECK_TIMEOUT: Duration = Duration::from_secs(10);

/// 모델 릴레이 하나(`pipeline.relays.<id>`).
pub struct RelayPipeline {
    id: String,
    base: Url,
    token: Option<SecretString>,
    kbps: Kbps,
    client: Client,
}

// 토큰은 찍지 않는다.
impl std::fmt::Debug for RelayPipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelayPipeline")
            .field("id", &self.id)
            .field("host", &self.base.host_str())
            .field("kbps", &self.kbps.get())
            .finish_non_exhaustive()
    }
}

impl RelayPipeline {
    /// `base_url` 은 릴레이 주소(경로 접두어까지, `/v1` 없이), `token` 은 `pipeline.relays.<id>.token` 을 해석한 값이다.
    /// 토큰을 얻지 못했으면 `None` 이고, 그때 세션 열기가 `Auth` 로 실패해 core 가 그 발화를 단계별로 한다. `opus_kbps` 가
    /// 없으면 `talkloft-opus` 의 기본값이다.
    pub fn new(
        id: &str,
        base_url: &str,
        token: Option<SecretString>,
        opus_kbps: Option<u32>,
    ) -> Result<Self, BuildError> {
        let base = http::base_url(base_url)?;
        let kbps = match opus_kbps {
            Some(kbps) => Kbps::new(kbps).map_err(|_| BuildError::OpusBitrate)?,
            None => Kbps::DEFAULT,
        };
        let client = http::client_with_connect_timeout(
            http::relay_skips_proxy(base.as_str()),
            CONNECT_TIMEOUT,
        )?;
        Ok(Self {
            id: id.to_owned(),
            base,
            token,
            kbps,
            client,
        })
    }

    fn url(&self, path: &str) -> Result<Url, ProviderError> {
        relay_url(&self.base, path)
    }
}

/// 연결 시간 제한(원격 STT 와 같은 값, D-55). 꺼진 사설망 상대에게 연결이 걸려도 요청 시간 제한 전체를 쓰지 않는다.
const CONNECT_TIMEOUT: Duration = crate::stt::CONNECT_TIMEOUT;

/// 와이어의 주소(`/v1/...`)를 릴레이 주소 뒤에 붙인다. 앞의 `/` 를 떼야 경로 접두어(리버스 프록시)가 남는다.
fn relay_url(base: &Url, path: &str) -> Result<Url, ProviderError> {
    http::endpoint(base, path.trim_start_matches('/'))
        .map_err(|_| ProviderError::unavailable("bad relay url"))
}

fn authorized(
    request: RequestBuilder,
    token: Option<&SecretString>,
) -> Result<RequestBuilder, ProviderError> {
    let token = token.ok_or_else(|| ProviderError::auth(MISSING_TOKEN))?;
    http::with_key(request, KeyHeader::Bearer, token)
}

/// 릴레이에 요청을 보내고 성공 본문을 `T` 로 읽는다. 실패 응답은 `ErrorResponse` 의 분류로 옮긴다
/// (`ErrorCode::device_class`). 읽지 못하면 HTTP 상태로 옮긴다(`http.rs` 의 표).
async fn send<T: DeserializeOwned>(
    request: RequestBuilder,
    cancel: &CancelToken,
) -> Result<T, ProviderError> {
    if cancel.is_cancelled() {
        return Err(ProviderError::Cancelled);
    }
    let call = async {
        let response = request
            .send()
            .await
            .map_err(|e| http::classify_transport(e).into_provider_error())?;
        let status = response.status();
        if !status.is_success() {
            if let Some(hit) = http::limit_hit(&response) {
                return Err(ProviderError::LimitExceeded(hit));
            }
            let body = http::read_capped(response, MAX_ERROR_BODY_BYTES)
                .await
                .unwrap_or_default();
            return Err(error_of(status, &body));
        }
        let body = http::read_capped(response, http::MAX_RESPONSE_BYTES)
            .await
            .map_err(CallError::into_provider_error)?;
        serde_json::from_slice(&body).map_err(|_| CallError::Malformed.into_provider_error())
    };
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err(ProviderError::Cancelled),
        result = call => result,
    }
}

/// 실패 응답을 core 분류로. 401 은 본문과 상관없이 `Auth` 다(사용자 알림 한 번).
fn error_of(status: StatusCode, body: &[u8]) -> ProviderError {
    if status == StatusCode::UNAUTHORIZED {
        return ProviderError::auth("http 401");
    }
    match serde_json::from_slice::<ErrorResponse>(body) {
        Ok(error) => match error.error.device_class() {
            proto::DeviceErrorClass::Unavailable { detail } => ProviderError::unavailable(detail),
            proto::DeviceErrorClass::Auth => ProviderError::auth("http 401"),
            proto::DeviceErrorClass::InvalidOutput => ProviderError::invalid_output("relay error"),
        },
        Err(_) => CallError::Status(status).into_provider_error(),
    }
}

fn check_protocol(protocol: u32) -> Result<(), ProviderError> {
    if protocol == PROTOCOL_VERSION {
        Ok(())
    } else {
        Err(ProviderError::unavailable(PROTOCOL))
    }
}

#[async_trait]
impl PipelineProvider for RelayPipeline {
    fn id(&self) -> &str {
        &self.id
    }

    async fn open(
        &self,
        start: PipelineStart,
        cancel: CancelToken,
    ) -> Result<Box<dyn PipelineSession>, ProviderError> {
        let body = OpenSession {
            protocol: PROTOCOL_VERSION,
            bundle: ConfigBundle {
                schema: start.bundle.schema,
                value: start.bundle.value.expose().clone(),
            },
            utterance: UtteranceMeta {
                profile_id: start.profile_id,
                app_id: start.app_id,
                language: start.language,
                started_at_ms: start.started_at_ms,
            },
        };
        let body = gzip_json(&body)?;
        let request = self
            .client
            .post(self.url(proto::path::SESSIONS)?)
            .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
            .header(CONTENT_ENCODING, HeaderValue::from_static("gzip"))
            .body(body);
        let request = authorized(request, self.token.as_ref())?;
        let opened: SessionOpened = send(request, &cancel).await?;
        check_protocol(opened.protocol)?;
        if !is_session_id(&opened.session_id) {
            return Err(ProviderError::invalid_output(BAD_SESSION_ID));
        }
        Ok(Box::new(RelaySession {
            client: self.client.clone(),
            base: self.base.clone(),
            token: self.token.clone(),
            kbps: self.kbps,
            session_id: opened.session_id,
            sent: 0,
            warming: opened.warming,
            cancelled: false,
        }))
    }
}

/// 세션 열기 본문을 gzip 으로(D-74 「설정 묶음」: 사전 수백 항목이면 수십 KB).
fn gzip_json(value: &impl serde::Serialize) -> Result<Vec<u8>, ProviderError> {
    use std::io::Write as _;
    let json = serde_json::to_vec(value).map_err(|_| ProviderError::unavailable("encode"))?;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(&json)
        .and_then(|()| encoder.finish())
        .map_err(|_| ProviderError::unavailable("encode"))
}

/// 세션 ID 는 주소에 그대로 들어간다(relay-proto: `[A-Za-z0-9_-]`).
fn is_session_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

struct RelaySession {
    client: Client,
    base: Url,
    token: Option<SecretString>,
    kbps: Kbps,
    session_id: String,
    /// 릴레이가 받은 조각 수(다음 조각의 순번).
    sent: u32,
    warming: bool,
    cancelled: bool,
}

impl RelaySession {
    fn url(&self, path: &str) -> Result<Url, ProviderError> {
        relay_url(&self.base, path)
    }
}

#[async_trait]
impl PipelineSession for RelaySession {
    async fn chunk(
        &mut self,
        chunk: &talkloft_core::AudioChunk,
        cancel: CancelToken,
    ) -> Result<ChunkAck, ProviderError> {
        let pcm = Arc::clone(&chunk.pcm);
        let kbps = self.kbps;
        // 12초 조각의 인코드는 수십 ms 다. 비동기 작업 스레드를 막지 않게 따로 돌린다.
        let body = tokio::task::spawn_blocking(move || talkloft_opus::encode(&pcm, kbps))
            .await
            .map_err(|_| ProviderError::unavailable("encode"))?
            .map_err(|_| ProviderError::unavailable("encode"))?;
        let request = self
            .client
            .post(self.url(&proto::path::chunk(&self.session_id, self.sent))?)
            .header(PROTOCOL_HEADER, HeaderValue::from(PROTOCOL_VERSION))
            .header(CONTENT_TYPE, HeaderValue::from_static(CHUNK_CONTENT_TYPE))
            .body(body);
        let request = authorized(request, self.token.as_ref())?;
        let ack: proto::ChunkAck = send(request, &cancel).await?;
        check_protocol(ack.protocol)?;
        self.sent += 1;
        self.warming = ack.warming;
        Ok(ChunkAck {
            transcribed: ack.transcribed,
            warming: ack.warming,
        })
    }

    async fn finish(
        &mut self,
        released_at: Instant,
        cancel: CancelToken,
    ) -> Result<PipelineOutcome, ProviderError> {
        let body = FinishRequest {
            protocol: PROTOCOL_VERSION,
            release_age_ms: u64::try_from(released_at.elapsed().as_millis()).unwrap_or(u64::MAX),
            chunks: self.sent,
        };
        let request = self
            .client
            .post(self.url(&proto::path::finish(&self.session_id))?)
            .json(&body);
        let request = authorized(request, self.token.as_ref())?;
        let outcome: proto::PipelineOutcome = send(request, &cancel).await?;
        check_protocol(outcome.protocol)?;
        // 결과를 냈으면 릴레이가 세션을 지웠다. 버릴 것이 없다.
        self.cancelled = true;
        Ok(outcome_of(outcome))
    }

    fn cancel(&mut self) {
        if std::mem::replace(&mut self.cancelled, true) {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let Ok(url) = self.url(&proto::path::cancel(&self.session_id)) else {
            return;
        };
        let Ok(request) = authorized(
            self.client.post(url).json(&proto::Empty::default()),
            self.token.as_ref(),
        ) else {
            return;
        };
        // 최선 노력이다. 답을 기다리지 않는다 — 릴레이는 60초 뒤에 스스로도 버린다.
        runtime.spawn(async move {
            let _ = request.timeout(Duration::from_secs(5)).send().await;
        });
    }

    fn warming(&self) -> bool {
        self.warming
    }
}

/// 와이어 결과를 core 결과로.
fn outcome_of(outcome: proto::PipelineOutcome) -> PipelineOutcome {
    let t = outcome.trace;
    let status = match outcome.status {
        proto::OutcomeStatus::Ok => PipelineStatus::Ok,
        proto::OutcomeStatus::Empty => PipelineStatus::Empty,
        proto::OutcomeStatus::Fallback => {
            PipelineStatus::Fallback(fallback_reason(t.llm_skipped_reason.as_deref()))
        }
    };
    let attempt = |a: proto::AttemptRecord| PipelineAttempt {
        chunk: a.chunk.map(|c| c as usize),
        provider: a.upstream,
        outcome: a.outcome,
        elapsed_ms: a.elapsed_ms,
    };
    PipelineOutcome {
        raw_text: Sensitive::new(outcome.raw_text),
        replaced_text: Sensitive::new(outcome.replaced_text),
        final_text: Sensitive::new(outcome.final_text),
        status,
        trace: PipelineTrace {
            chunks: t
                .chunks
                .into_iter()
                .map(|c| PipelineChunk {
                    upstream: c.upstream,
                    model: c.model,
                    stt_ms: c.stt_ms,
                    vocabulary_sent: c.vocabulary_sent as usize,
                    text: Sensitive::new(c.text),
                })
                .collect(),
            stt_failed_attempts: t.stt_failed_attempts.into_iter().map(attempt).collect(),
            llm_attempts: t.llm_attempts.into_iter().map(attempt).collect(),
            llm_provider: t.llm_upstream,
            llm_model: t.llm_model,
            llm_ms: t.llm_ms,
            llm_input_tokens: t.llm_input_tokens,
            llm_output_tokens: t.llm_output_tokens,
            llm_skipped_reason: t.llm_skipped_reason,
            prompt_version_id: t.prompt_version_id,
        },
    }
}

/// `fallback_<분류>`(core `FallbackReason::as_skipped_reason` 의 값)를 되읽는다. 모르는 값은 `Unavailable` 로 본다 — 기록의
/// `llm_skipped_reason` 은 릴레이가 보낸 글자 그대로 남는다.
fn fallback_reason(reason: Option<&str>) -> FallbackReason {
    match reason {
        Some("fallback_no_provider") => FallbackReason::NoProviders,
        Some("fallback_budget") => FallbackReason::BudgetExhausted,
        Some("fallback_timeout") => FallbackReason::Failed(ErrorKind::Timeout),
        Some("fallback_auth") => FallbackReason::Failed(ErrorKind::Auth),
        Some("fallback_invalid_output") => FallbackReason::Failed(ErrorKind::InvalidOutput),
        _ => FallbackReason::Failed(ErrorKind::Unavailable),
    }
}

/// 연결 확인([`relay_info`])이 실패한 까닭. 화면·CLI 가 `code` 로 문구를 고른다(D-70). 토큰·주소는 싣지 않는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RelayCheckError {
    #[error("the relay address is not a valid http(s) address")]
    InvalidAddress,
    #[error("no relay token is stored")]
    MissingToken,
    #[error("the relay refused the token")]
    Unauthorized,
    #[error("the relay cannot be reached")]
    Connect,
    #[error("the relay did not answer in time")]
    Timeout,
    #[error("the relay answered with HTTP {0}")]
    Status(u16),
    #[error("the relay speaks protocol {0}; this app speaks {PROTOCOL_VERSION}")]
    Protocol(u32),
    #[error("the relay's answer could not be read")]
    Malformed,
}

impl RelayCheckError {
    /// 화면·CLI·ffi 가 쓰는 분류 이름.
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidAddress => "invalid_address",
            Self::MissingToken => "missing_token",
            Self::Unauthorized => "unauthorized",
            Self::Connect => "connect",
            Self::Timeout => "timeout",
            Self::Status(_) => "status",
            Self::Protocol(_) => "protocol",
            Self::Malformed => "malformed",
        }
    }
}

/// 릴레이 연결 확인: `GET /v1/info` 한 번(사람이 누를 때만, 규칙 11). 시간 제한은 [`RELAY_CHECK_TIMEOUT`].
pub async fn relay_info(
    base_url: &str,
    token: Option<&SecretString>,
) -> Result<RelayInfo, RelayCheckError> {
    let base = http::base_url(base_url).map_err(|_| RelayCheckError::InvalidAddress)?;
    let token = token.ok_or(RelayCheckError::MissingToken)?;
    let client =
        http::client_with_connect_timeout(http::relay_skips_proxy(base.as_str()), CONNECT_TIMEOUT)
            .map_err(|_| RelayCheckError::Connect)?;
    let url = relay_url(&base, proto::path::INFO).map_err(|_| RelayCheckError::InvalidAddress)?;
    let request = http::with_key(client.get(url), KeyHeader::Bearer, token)
        .map_err(|_| RelayCheckError::Unauthorized)?;
    let never = CancelToken::new();
    let call = http::send_json_detailed::<RelayInfo>(request, &never);
    let info = match tokio::time::timeout(RELAY_CHECK_TIMEOUT, call).await {
        Err(_) => return Err(RelayCheckError::Timeout),
        Ok(Ok(info)) => info,
        Ok(Err(CallError::Status(StatusCode::UNAUTHORIZED))) => {
            return Err(RelayCheckError::Unauthorized);
        }
        Ok(Err(CallError::Status(status))) => return Err(RelayCheckError::Status(status.as_u16())),
        Ok(Err(CallError::Limit(_))) => {
            return Err(RelayCheckError::Status(
                StatusCode::PAYMENT_REQUIRED.as_u16(),
            ));
        }
        Ok(Err(CallError::Connect | CallError::Request)) => return Err(RelayCheckError::Connect),
        Ok(Err(CallError::Timeout)) => return Err(RelayCheckError::Timeout),
        Ok(Err(CallError::Malformed | CallError::TooLarge | CallError::Cancelled)) => {
            return Err(RelayCheckError::Malformed);
        }
    };
    if info.protocol != PROTOCOL_VERSION {
        return Err(RelayCheckError::Protocol(info.protocol));
    }
    Ok(info)
}

#[cfg(test)]
mod tests;
