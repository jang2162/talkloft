//! HTTP 겉면(axum). 주소·인증·오류 본문은 docs/guides/design/relay.md 「와이어 프로토콜」·「릴레이 서버」가 원본이다.
//!
//! - 인증: `/healthz` 밖의 모든 주소가 `Authorization: Bearer <릴레이 토큰>` 을 싣는다. 인증 미들웨어는 본문을 읽기 전에
//!   토큰을 본다. 누구의 토큰인지는 [`TokenAuth`] 에 묻는다.
//! - 본문 상한: 라우터 전체는 작은 상한([`MAX_SMALL_BODY_BYTES`])이고, 큰 본문을 받는 인증된 주소(세션 열기·조각·게이트웨이
//!   전사·정리)에만 그 주소의 상한을 건다. 그래서 토큰이 없거나 틀린 요청은 큰 본문을 읽히지 못한다(D-71 B 리뷰 지적).
//! - 로그: 요청마다 한 줄(경로 틀, 상태, 크기, 계정, 기기, 세션 ID, 업스트림 ID, 오류 분류, 걸린 시간) — [`log_request`].
//!   본문·주소의 세션 밖 값·토큰은 남기지 않는다. 오류 응답의 `message` 도 요청의 내용을 싣지 않는다.

use std::io::Read;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes, HttpBody};
use axum::extract::{DefaultBodyLimit, FromRequest, MatchedPath, Multipart, Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use talkloft_relay_proto::{
    CHUNK_CONTENT_TYPE, ChunkAck, Empty, ErrorCode, ErrorResponse, FinishRequest,
    MAX_CHUNK_BODY_BYTES, MAX_OPEN_BODY_BYTES, OpenSession, PROTOCOL_HEADER, PROTOCOL_VERSION,
    PipelineOutcome, RelayInfo, SessionOpened, limit, path,
};

use crate::auth::{Caller, TokenAuth};
use crate::gateway;
use crate::limits::{Allowance, Slot, Wants};
use crate::session::{SessionSettings, Sessions};
use crate::upstream::Upstreams;
use crate::usage::{Meter, UsageSink};

/// 로그 한 줄의 target. 시험이 이 줄만 골라 본다.
pub const REQUEST_LOG_TARGET: &str = "talkloft_relay::request";

/// 큰 본문을 받지 않는 주소(인증 전 요청 포함)의 본문 상한. `finish`·`cancel` 의 JSON 은 수십 바이트다.
pub const MAX_SMALL_BODY_BYTES: usize = 16 * 1024;

/// 게이트웨이 전사 본문 상한. 16 kHz 16비트 WAV 로 약 4분이다. 앱의 조각은 12초(384 KB)다. 판단값이다.
pub const MAX_GATEWAY_AUDIO_BYTES: usize = 8 * 1024 * 1024;

/// 게이트웨이 정리 본문 상한. 프롬프트와 예시·선택 텍스트 맥락을 싣는다. 판단값이다.
pub const MAX_GATEWAY_CHAT_BYTES: usize = 1024 * 1024;

/// 게이트웨이 주소(OpenAI 호환 꼴, D-74 사용자 결정 5).
pub mod gateway_path {
    pub const TRANSCRIPTIONS: &str = "/v1/audio/transcriptions";
    pub const CHAT: &str = "/v1/chat/completions";
    pub const MODELS: &str = "/v1/models";
}

#[derive(Clone)]
pub struct AppState {
    inner: Arc<StateInner>,
}

struct StateInner {
    auth: Arc<dyn TokenAuth>,
    upstreams: RwLock<Arc<Upstreams>>,
    sessions: Sessions,
    settings: SessionSettings,
    usage: Arc<dyn UsageSink>,
}

impl AppState {
    pub fn new(
        auth: Arc<dyn TokenAuth>,
        upstreams: Upstreams,
        settings: SessionSettings,
        usage: Arc<dyn UsageSink>,
    ) -> Self {
        Self {
            inner: Arc::new(StateInner {
                auth,
                upstreams: RwLock::new(Arc::new(upstreams)),
                sessions: Sessions::default(),
                settings,
                usage,
            }),
        }
    }

    /// 지금 업스트림 묶음. 세션은 연 때의 것을 끝까지 쓴다.
    pub fn upstreams(&self) -> Arc<Upstreams> {
        Arc::clone(
            &self
                .inner
                .upstreams
                .read()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }

    /// 다시 읽은 묶음으로 바꾼다. 앞 묶음은 그것을 쥔 세션이 모두 끝나면 사라지고 그 상태 확인도 멈춘다.
    pub fn replace_upstreams(&self, upstreams: Upstreams) {
        *self
            .inner
            .upstreams
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Arc::new(upstreams);
    }

    fn meter(&self, who: &Caller) -> Meter {
        Meter::new(Arc::clone(&self.inner.usage), who)
    }

    /// 이 계정에 지금 허락된 것.
    async fn allowance(&self, who: &Caller) -> Result<Allowance, ApiError> {
        let usage = Arc::clone(&self.inner.usage);
        let who = who.clone();
        match tokio::task::spawn_blocking(move || usage.allowance(&who)).await {
            Ok(Ok(allowed)) => Ok(allowed),
            // 까닭은 구현하는 쪽이 남겼다.
            Ok(Err(_)) => Err(ApiError::new(ErrorCode::Internal, "internal server error")),
            Err(e) => {
                tracing::error!(error = %e, "limit lookup task failed");
                Err(ApiError::new(ErrorCode::Internal, "internal server error"))
            }
        }
    }

    /// 게이트웨이 요청 하나의 자리. 답을 만들 때까지 쥔다.
    async fn admit(&self, who: &Caller, wants: Wants) -> Result<Slot, ApiError> {
        let allowed = self.allowance(who).await?;
        self.sessions().gate.gateway(who, &allowed, wants)
    }

    pub fn sessions(&self) -> &Sessions {
        &self.inner.sessions
    }

    /// 마지막 요청 뒤 `idle` 이 지난 세션을 버리는 작업. tokio 런타임 안에서 부른다.
    pub fn spawn_sweeper(&self) -> tokio::task::JoinHandle<()> {
        let state = self.clone();
        tokio::spawn(async move {
            let mut every = tokio::time::interval(state.inner.settings.sweep_every);
            loop {
                every.tick().await;
                state.inner.sessions.sweep(state.inner.settings.idle);
            }
        })
    }
}

pub fn router(state: AppState) -> Router {
    let authed = Router::new()
        // 큰 본문 상한은 인증된 주소에만 건다. 인증 미들웨어가 본문을 읽기 전에 토큰을 보므로, 토큰이 없는 쪽은 이 상한까지
        // 읽히지 않는다.
        .route(
            path::SESSIONS,
            post(open_session).layer(DefaultBodyLimit::max(MAX_OPEN_BODY_BYTES)),
        )
        .route(
            "/v1/pipeline/sessions/{id}/chunks/{n}",
            post(chunk).layer(DefaultBodyLimit::max(MAX_CHUNK_BODY_BYTES)),
        )
        .route("/v1/pipeline/sessions/{id}/finish", post(finish))
        .route("/v1/pipeline/sessions/{id}/cancel", post(cancel))
        .route(path::INFO, get(info))
        .route(
            gateway_path::TRANSCRIPTIONS,
            post(transcriptions).layer(DefaultBodyLimit::max(MAX_GATEWAY_AUDIO_BYTES)),
        )
        .route(
            gateway_path::CHAT,
            post(chat).layer(DefaultBodyLimit::max(MAX_GATEWAY_CHAT_BYTES)),
        )
        .route(gateway_path::MODELS, get(models))
        .route_layer(middleware::from_fn_with_state(state.clone(), authenticate));
    Router::new()
        .route(path::HEALTH, get(|| async { "ok" }))
        .merge(authed)
        .fallback(|| async { ApiError::new(ErrorCode::NotFound, "no such endpoint") })
        .layer(DefaultBodyLimit::max(MAX_SMALL_BODY_BYTES))
        .layer(middleware::from_fn(log_request))
        .with_state(state)
}

// ---- 오류 ----

#[derive(Debug)]
pub struct ApiError {
    code: ErrorCode,
    message: String,
    /// 분류의 기본 상태 대신 쓸 상태(429). 기기는 상태가 아니라 `error` 로 분류한다.
    status: Option<StatusCode>,
    /// 넘은 한도와 풀릴 때까지의 시간. 머리말로 나간다.
    over: Option<(&'static str, Duration)>,
}

impl ApiError {
    /// `message` 는 영어 설명이고 요청의 내용(글·용어·토큰)을 싣지 않는다.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            status: None,
            over: None,
        }
    }

    /// 동시에 열린 세션이 상한에 닿았다: 429 `too_large`. 와이어에 「바쁨」 분류가 없어 `too_large` 를 쓰고(기기는
    /// `Unavailable { detail: "too_large" }` 로 받아 단계별로 폴백한다), 상태만 429 로 알린다.
    pub fn too_many(message: impl Into<String>) -> Self {
        Self {
            status: Some(StatusCode::TOO_MANY_REQUESTS),
            ..Self::new(ErrorCode::TooLarge, message)
        }
    }

    /// 달마다의 한도를 다 썼다(402). `which` 는 [`limit`] 의 값이다.
    pub fn over_limit(which: &'static str, resets_in: Duration) -> Self {
        Self {
            over: Some((which, resets_in)),
            ..Self::new(
                ErrorCode::LimitExceeded,
                format!("this account has used up its limit ({which})"),
            )
        }
    }

    pub fn code(&self) -> ErrorCode {
        self.code
    }

    fn bad(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::BadRequest, message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status.unwrap_or(match self.code {
            ErrorCode::Protocol | ErrorCode::Schema | ErrorCode::BadRequest => {
                StatusCode::BAD_REQUEST
            }
            ErrorCode::Unauthorized => StatusCode::UNAUTHORIZED,
            ErrorCode::NotFound => StatusCode::NOT_FOUND,
            ErrorCode::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            ErrorCode::NoUpstream => StatusCode::SERVICE_UNAVAILABLE,
            ErrorCode::SttFailed => StatusCode::BAD_GATEWAY,
            ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
            ErrorCode::LimitExceeded => StatusCode::PAYMENT_REQUIRED,
            ErrorCode::RateLimited => StatusCode::TOO_MANY_REQUESTS,
        });
        let mut response = (
            status,
            Json(ErrorResponse {
                protocol: PROTOCOL_VERSION,
                error: self.code,
                message: self.message,
            }),
        )
            .into_response();
        if let Some((which, resets_in)) = self.over {
            let headers = response.headers_mut();
            headers.insert(limit::HEADER, HeaderValue::from_static(which));
            headers.insert(
                header::RETRY_AFTER,
                HeaderValue::from(resets_in.as_secs().max(1)),
            );
        }
        response.extensions_mut().insert(self.code);
        response
    }
}

// ---- 본문 ----

/// 본문 바이트. 상한을 넘으면 `too_large` 다.
async fn body_bytes(req: Request) -> Result<Bytes, ApiError> {
    Bytes::from_request(req, &()).await.map_err(|e| {
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            ApiError::new(ErrorCode::TooLarge, "request body is too large")
        } else {
            ApiError::bad("cannot read request body")
        }
    })
}

#[derive(Deserialize)]
struct ProtocolProbe {
    protocol: u32,
}

/// 판을 먼저 보고 나머지를 읽는다. 판이 다르면 모양이 달라도 `protocol` 로 답한다 — 모든 와이어 타입이
/// `deny_unknown_fields` 라 그대로 읽으면 새 판 기기가 「모르는 칸」으로 400 을 받고 판 안내를 받지 못한다.
fn parse_proto<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, ApiError> {
    match serde_json::from_slice::<ProtocolProbe>(bytes) {
        Ok(probe) if probe.protocol != PROTOCOL_VERSION => {
            return Err(protocol_error(&probe.protocol.to_string()));
        }
        Ok(_) => {}
        Err(e) => return Err(body_error(&e)),
    }
    serde_json::from_slice(bytes).map_err(|e| body_error(&e))
}

fn protocol_error(used: &str) -> ApiError {
    // 판 글자는 숫자만 되읊는다.
    let used: String = used.chars().filter(char::is_ascii_digit).take(10).collect();
    ApiError::new(
        ErrorCode::Protocol,
        format!("relay speaks protocol {PROTOCOL_VERSION}, request used {used}"),
    )
}

/// serde 의 문구는 받은 값을 되읊을 수 있어(용어·지시문·선택 텍스트) 종류와 자리만 알린다.
fn body_error(e: &serde_json::Error) -> ApiError {
    ApiError::bad(format!(
        "invalid request body ({:?} error at line {} column {})",
        e.classify(),
        e.line(),
        e.column()
    ))
}

/// JSON 본문을 판부터 읽는 추출기.
pub struct Proto<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for Proto<T> {
    type Rejection = ApiError;

    async fn from_request(req: Request, _: &S) -> Result<Self, Self::Rejection> {
        let bytes = body_bytes(req).await?;
        parse_proto(&bytes).map(Proto)
    }
}

/// 세션 열기 본문. `Content-Encoding: gzip` 이면 풀고, 푼 크기도 [`MAX_OPEN_BODY_BYTES`] 를 넘지 않는다(압축 폭탄).
pub struct OpenBody(pub OpenSession);

impl<S: Send + Sync> FromRequest<S> for OpenBody {
    type Rejection = ApiError;

    async fn from_request(req: Request, _: &S) -> Result<Self, Self::Rejection> {
        let encoding = req
            .headers()
            .get(header::CONTENT_ENCODING)
            .map(|v| v.to_str().unwrap_or("?").trim().to_ascii_lowercase());
        let bytes = body_bytes(req).await?;
        let plain = match encoding.as_deref() {
            None | Some("identity") => bytes.to_vec(),
            Some("gzip") => {
                let mut out = Vec::new();
                let limit = MAX_OPEN_BODY_BYTES as u64 + 1;
                flate2::read::GzDecoder::new(&bytes[..])
                    .take(limit)
                    .read_to_end(&mut out)
                    .map_err(|_| ApiError::bad("the gzip body cannot be read"))?;
                if out.len() > MAX_OPEN_BODY_BYTES {
                    return Err(ApiError::new(
                        ErrorCode::TooLarge,
                        "the decompressed body is too large",
                    ));
                }
                out
            }
            Some(_) => return Err(ApiError::bad("only gzip content encoding is accepted")),
        };
        parse_proto(&plain).map(OpenBody)
    }
}

// ---- 인증 ----

/// 처리기가 요청 로그에 더할 값(내용 없음).
#[derive(Clone, Debug, Default)]
struct LogNote {
    session: Option<String>,
    chunk: Option<u32>,
    upstream: Option<String>,
}

async fn authenticate(
    State(state): State<AppState>,
    headers: HeaderMap,
    mut req: Request,
    next: Next,
) -> Response {
    let Some(token) = bearer(&headers) else {
        return ApiError::new(ErrorCode::Unauthorized, "missing relay token").into_response();
    };
    let auth = Arc::clone(&state.inner.auth);
    let found =
        tokio::task::spawn_blocking(move || auth.authenticate(&token, crate::now_ms())).await;
    let who = match found {
        Ok(Ok(Some(caller))) => caller,
        Ok(Ok(None)) => {
            return ApiError::new(ErrorCode::Unauthorized, "unknown or revoked relay token")
                .into_response();
        }
        Ok(Err(e)) => {
            tracing::error!(error = %e, "token storage error");
            return ApiError::new(ErrorCode::Internal, "internal server error").into_response();
        }
        Err(e) => {
            tracing::error!(error = %e, "token storage task failed");
            return ApiError::new(ErrorCode::Internal, "internal server error").into_response();
        }
    };
    req.extensions_mut().insert(who.clone());
    let mut response = next.run(req).await;
    response.extensions_mut().insert(who);
    response
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = value.strip_prefix("Bearer ")?.trim();
    (!token.is_empty()).then(|| token.to_owned())
}

/// 로그에 남길 세션 ID. 경로의 글자는 아무것이나 될 수 있어 릴레이가 매기는 꼴(ULID 26자)일 때만 남긴다.
fn session_note(id: &str) -> Option<String> {
    (id.len() == 26 && id.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| id.to_owned())
}

fn noted<T: IntoResponse>(body: T, note: LogNote) -> Response {
    let mut response = body.into_response();
    response.extensions_mut().insert(note);
    response
}

fn with_note(result: Result<Response, ApiError>, note: LogNote) -> Response {
    let mut response = match result {
        Ok(response) => response,
        Err(e) => e.into_response(),
    };
    response.extensions_mut().insert(note);
    response
}

// ---- 통합 처리 ----

async fn open_session(
    State(state): State<AppState>,
    Extension(who): Extension<Caller>,
    OpenBody(request): OpenBody,
) -> Response {
    let allowed = match state.allowance(&who).await {
        Ok(allowed) => allowed,
        Err(e) => return e.into_response(),
    };
    let result = state
        .sessions()
        .open(
            state.upstreams(),
            &who,
            request,
            &state.inner.settings,
            &state.inner.usage,
            &allowed,
        )
        .map(|opened: SessionOpened| {
            let note = LogNote {
                session: Some(opened.session_id.clone()),
                ..LogNote::default()
            };
            noted((StatusCode::CREATED, Json(opened)), note)
        });
    match result {
        Ok(response) => response,
        Err(e) => e.into_response(),
    }
}

/// 순번은 글자로 받아 직접 읽는다(axum 의 경로 거절은 이 프로토콜의 오류 꼴이 아니다).
fn chunk_number(text: &str) -> Result<u32, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad("the chunk number is not a number"))
}

async fn chunk(
    State(state): State<AppState>,
    Extension(who): Extension<Caller>,
    Path((id, n)): Path<(String, String)>,
    headers: HeaderMap,
    req: Request,
) -> Response {
    let note = LogNote {
        session: session_note(&id),
        chunk: n.parse().ok(),
        ..LogNote::default()
    };
    let result: Result<Response, ApiError> = async {
        match headers
            .get(PROTOCOL_HEADER)
            .map(|v| v.to_str().unwrap_or("?"))
        {
            Some(v) if v.trim() == PROTOCOL_VERSION.to_string() => {}
            Some(v) => return Err(protocol_error(v)),
            None => return Err(protocol_error("")),
        }
        let content_type = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if content_type.split(';').next().unwrap_or("").trim() != CHUNK_CONTENT_TYPE {
            return Err(ApiError::bad(format!(
                "chunk bodies are `{CHUNK_CONTENT_TYPE}`"
            )));
        }
        let n = chunk_number(&n)?;
        let session = state.sessions().get(&id, &who)?;
        let body = body_bytes(req).await?;
        let ack: ChunkAck = state
            .sessions()
            .chunk(&session, n, &body, &state.inner.settings)
            .await?;
        Ok(Json(ack).into_response())
    }
    .await;
    with_note(result, note)
}

async fn finish(
    State(state): State<AppState>,
    Extension(who): Extension<Caller>,
    Path(id): Path<String>,
    Proto(request): Proto<FinishRequest>,
) -> Response {
    let mut note = LogNote {
        session: session_note(&id),
        chunk: Some(request.chunks),
        ..LogNote::default()
    };
    let result: Result<PipelineOutcome, ApiError> = async {
        let session = state.sessions().get(&id, &who)?;
        let outcome: PipelineOutcome = state.sessions().finish(&session, request).await?;
        Ok(outcome)
    }
    .await;
    match result {
        Ok(outcome) => {
            note.upstream = outcome.trace.llm_upstream.clone();
            noted(Json(outcome), note)
        }
        Err(e) => with_note(Err(e), note),
    }
}

async fn cancel(
    State(state): State<AppState>,
    Extension(who): Extension<Caller>,
    Path(id): Path<String>,
    Proto(_): Proto<Empty>,
) -> Response {
    state.sessions().cancel(&id, &who);
    noted(
        Json(Empty::default()),
        LogNote {
            session: session_note(&id),
            ..LogNote::default()
        },
    )
}

async fn info(State(state): State<AppState>) -> Json<RelayInfo> {
    Json(RelayInfo {
        protocol: PROTOCOL_VERSION,
        relay_version: crate::RELAY_VERSION.to_owned(),
        bundle_schema: crate::bundle::BUNDLE_SCHEMA,
        upstreams: state.upstreams().info(),
    })
}

// ---- 게이트웨이 ----

async fn transcriptions(
    State(state): State<AppState>,
    Extension(who): Extension<Caller>,
    multipart: Result<Multipart, axum::extract::multipart::MultipartRejection>,
) -> Response {
    let result: Result<Response, ApiError> = async {
        // 본문을 읽기 전에 본다.
        let _slot = state.admit(&who, Wants::Audio).await?;
        let mut multipart = multipart.map_err(|_| ApiError::bad("expected a multipart form"))?;
        let mut file = None;
        let mut language = None;
        let mut prompt = None;
        loop {
            let field = match multipart.next_field().await {
                Ok(Some(field)) => field,
                Ok(None) => break,
                Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => {
                    return Err(ApiError::new(
                        ErrorCode::TooLarge,
                        "request body is too large",
                    ));
                }
                Err(_) => return Err(ApiError::bad("cannot read the multipart form")),
            };
            let name = field.name().unwrap_or("").to_owned();
            let read = |e: axum::extract::multipart::MultipartError| {
                if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
                    ApiError::new(ErrorCode::TooLarge, "request body is too large")
                } else {
                    ApiError::bad("cannot read the multipart form")
                }
            };
            match name.as_str() {
                "file" => file = Some(field.bytes().await.map_err(read)?),
                "language" => language = Some(field.text().await.map_err(read)?),
                "prompt" => prompt = Some(field.text().await.map_err(read)?),
                _ => {
                    field.bytes().await.map_err(read)?;
                }
            }
        }
        let file = file.ok_or_else(|| ApiError::bad("the form has no `file`"))?;
        let pcm = crate::wav::decode(&file).map_err(|e| ApiError::bad(e.to_string()))?;
        let upstreams = state.upstreams();
        let done =
            gateway::transcribe(&upstreams, &state.meter(&who), pcm, language, prompt).await?;
        let note = LogNote {
            upstream: Some(done.upstream),
            ..LogNote::default()
        };
        Ok(noted(Json(serde_json::json!({ "text": done.text })), note))
    }
    .await;
    match result {
        Ok(response) => response,
        Err(e) => e.into_response(),
    }
}

async fn chat(
    State(state): State<AppState>,
    Extension(who): Extension<Caller>,
    req: Request,
) -> Response {
    let result: Result<Response, ApiError> = async {
        let bytes = body_bytes(req).await?;
        let chat: gateway::ChatRequest =
            serde_json::from_slice(&bytes).map_err(|e| body_error(&e))?;
        let request = gateway::to_request(chat)?;
        let _slot = state
            .admit(&who, Wants::Tokens(gateway::most_tokens(&request)))
            .await?;
        let upstreams = state.upstreams();
        let done = gateway::complete(&upstreams, &state.meter(&who), request).await?;
        let note = LogNote {
            upstream: Some(done.upstream),
            ..LogNote::default()
        };
        Ok(noted(Json(done.body), note))
    }
    .await;
    match result {
        Ok(response) => response,
        Err(e) => e.into_response(),
    }
}

async fn models() -> Json<serde_json::Value> {
    Json(gateway::models())
}

// ---- 로그 ----

async fn log_request(matched: Option<MatchedPath>, req: Request<Body>, next: Next) -> Response {
    let start = Instant::now();
    let kind = matched
        .as_ref()
        .map_or("unmatched", |m| m.as_str())
        .to_owned();
    let method = req.method().clone();
    let request_bytes = req.body().size_hint().exact();
    let response = next.run(req).await;
    // 상태 확인(컨테이너가 30초마다 부른다)은 남기지 않는다. 실패만 남긴다.
    if kind == path::HEALTH && response.status().is_success() {
        return response;
    }
    let who = response.extensions().get::<Caller>();
    let error = response.extensions().get::<ErrorCode>();
    let note = response.extensions().get::<LogNote>();
    tracing::info!(
        target: REQUEST_LOG_TARGET,
        method = %method,
        kind = %kind,
        status = response.status().as_u16(),
        request_bytes,
        response_bytes = response.body().size_hint().exact(),
        account = who.map(|w| w.account.as_str()),
        device = who.map(|w| w.device.as_str()),
        session = note.and_then(|n| n.session.as_deref()),
        chunk = note.and_then(|n| n.chunk),
        upstream = note.and_then(|n| n.upstream.as_deref()),
        error = error.map(|e| format!("{e:?}")),
        elapsed_ms = start.elapsed().as_millis() as u64,
    );
    response
}
