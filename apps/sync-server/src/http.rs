//! HTTP 겉면(axum). 주소·인증·오류 본문은 docs/guides/design/sync.md 「HTTP 와 인증」이 원본이다.
//!
//! 로그에는 요청 본문·주소·토큰을 남기지 않는다(D-71 「서버」). 한 요청에 한 줄: 요청 종류(경로 틀), 결과, 크기,
//! 계정·기기 ID, 걸린 시간 — [`log_request`].

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes, HttpBody};
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequest, MatchedPath, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use talkloft_sync_proto::{
    ConnectRequest, ConnectResponse, DeviceList, Empty, Envelope, ErrorCode, ErrorResponse,
    LinkTokenResponse, MAX_CIPHERTEXT_CHARS, MAX_COLLECTION_CHARS, MAX_DEVICE_ID_CHARS,
    MAX_DEVICE_NAME_CHARS, MAX_KEY_CHECK_CHARS, MAX_PUSH_BODY_BYTES, MAX_ROW_ID_CHARS,
    MAX_ROWS_PER_REQUEST, MAX_SMALL_BODY_BYTES, PROTOCOL_VERSION, PullRequest, PullResponse,
    PushRequest, PushResponse, PutRecoveryKey, RecoveryKeyResponse, RevokeDevice, RotateKey,
    WrappedKey, limit, path,
};

use crate::db::{self, Authed, Db};
use crate::guard::{Guard, PUSH_READ, TrustedProxies};
use crate::now_ms;

/// 로그 한 줄의 target. 시험이 이 줄만 골라 본다.
pub const REQUEST_LOG_TARGET: &str = "talkloft_sync_server::request";

#[derive(Clone)]
pub struct AppState {
    db: Arc<Db>,
    guard: Arc<Guard>,
}

/// `trusted` 는 `X-Forwarded-For` 를 믿을 앞단이다. 있으면 연결 시도를 주소마다 센다. 주소는 `ConnectInfo<SocketAddr>` 에서
/// 온다.
pub fn router(db: Arc<Db>, trusted: Option<TrustedProxies>) -> Router {
    let state = AppState {
        db,
        guard: Arc::new(Guard::new(trusted)),
    };
    let authed = Router::new()
        // 큰 본문 상한은 인증된 푸시에만 건다. 인증 미들웨어가 본문을 읽기 전에 토큰을 보므로, 토큰이 없는 쪽은
        // 이 상한까지 읽히지 않는다.
        .route(
            path::PUSH,
            post(push).layer(DefaultBodyLimit::max(MAX_PUSH_BODY_BYTES)),
        )
        .route(path::PULL, post(pull))
        .route(path::LINK_TOKEN, post(link_token))
        .route(path::DEVICES, post(devices))
        .route(path::REVOKE_DEVICE, post(revoke_device))
        .route(path::RECOVERY_KEY, post(put_recovery_key))
        .route(path::RECOVERY_KEY_GET, post(get_recovery_key))
        .route(path::KEY_ROTATE, post(rotate_key))
        .route_layer(middleware::from_fn_with_state(state.clone(), authenticate));
    let connect = Router::new()
        .route(path::CONNECT_INVITE, post(connect_invite))
        .route(path::CONNECT_LINK, post(connect_link))
        .route(path::CONNECT_RECOVER, post(connect_recover))
        .route_layer(middleware::from_fn_with_state(state.clone(), count_connect));
    Router::new()
        .route(path::HEALTH, get(|| async { "ok" }))
        .route(
            &format!("{}{{code}}", path::INVITE_LINK_PREFIX),
            get(invite_page),
        )
        .route(
            &format!("{}{{code}}", path::RECOVER_LINK_PREFIX),
            get(recover_page),
        )
        .merge(connect)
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
    /// 넘은 한도와 기다릴 시간. 머리말로 나간다.
    limit: Option<&'static str>,
    retry_after: Option<Duration>,
}

impl ApiError {
    fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            limit: None,
            retry_after: None,
        }
    }

    fn over_limit(which: &'static str, message: impl Into<String>) -> Self {
        Self {
            limit: Some(which),
            ..Self::new(ErrorCode::LimitExceeded, message)
        }
    }

    /// 기다렸다 다시 하면 된다.
    fn later(message: impl Into<String>, wait: Duration) -> Self {
        Self {
            retry_after: Some(wait),
            ..Self::new(ErrorCode::RateLimited, message)
        }
    }

    fn bad(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::BadRequest, message)
    }
}

impl From<db::Error> for ApiError {
    fn from(e: db::Error) -> Self {
        match e {
            db::Error::InvalidCode => Self::new(ErrorCode::InvalidCode, e.to_string()),
            db::Error::NotFound => Self::new(ErrorCode::NotFound, "not found"),
            db::Error::StaleKey => Self::new(ErrorCode::StaleKey, e.to_string()),
            db::Error::KeyConflict => Self::new(ErrorCode::KeyConflict, e.to_string()),
            db::Error::NoRecoveryKey => Self::new(ErrorCode::NoRecoveryKey, e.to_string()),
            db::Error::UnknownKeyVersion | db::Error::BadName | db::Error::NotRelayDevice => {
                Self::bad(e.to_string())
            }
            db::Error::StorageLimit => Self::over_limit(limit::STORAGE, e.to_string()),
            db::Error::DeviceLimit => Self::over_limit(limit::DEVICES, e.to_string()),
            other => {
                // DB 오류 문구에는 묶은 값이 들지 않는다(rusqlite 는 SQL 과 코드만 낸다).
                tracing::error!(error = %other, "storage error");
                Self::new(ErrorCode::Internal, "internal server error")
            }
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match self.code {
            ErrorCode::Protocol | ErrorCode::BadRequest => StatusCode::BAD_REQUEST,
            ErrorCode::Unauthorized => StatusCode::UNAUTHORIZED,
            ErrorCode::InvalidCode => StatusCode::FORBIDDEN,
            ErrorCode::NotFound => StatusCode::NOT_FOUND,
            ErrorCode::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
            ErrorCode::StaleKey | ErrorCode::KeyConflict | ErrorCode::NoRecoveryKey => {
                StatusCode::CONFLICT
            }
            ErrorCode::LimitExceeded => StatusCode::PAYMENT_REQUIRED,
            ErrorCode::RateLimited => StatusCode::TOO_MANY_REQUESTS,
        };
        let mut response = (
            status,
            Json(ErrorResponse {
                protocol: PROTOCOL_VERSION,
                error: self.code,
                message: self.message,
            }),
        )
            .into_response();
        let headers = response.headers_mut();
        if let Some(which) = self.limit {
            headers.insert(limit::HEADER, HeaderValue::from_static(which));
        }
        if let Some(wait) = self.retry_after {
            let seconds = wait.as_millis().div_ceil(1000).max(1) as u64;
            headers.insert(header::RETRY_AFTER, HeaderValue::from(seconds));
        }
        response.extensions_mut().insert(self.code);
        response
    }
}

// ---- 본문 ----

/// 판을 먼저 보고 나머지를 읽는 JSON 본문. 판이 다르면 모양이 달라도 [`ErrorCode::Protocol`] 로 답한다.
pub struct Proto<T>(pub T);

#[derive(Deserialize)]
struct ProtocolProbe {
    protocol: u32,
}

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for Proto<T> {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let bytes = Bytes::from_request(req, state).await.map_err(|e| {
            if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
                ApiError::new(ErrorCode::TooLarge, "request body is too large")
            } else {
                ApiError::bad("cannot read request body")
            }
        })?;
        match serde_json::from_slice::<ProtocolProbe>(&bytes) {
            Ok(probe) if probe.protocol != PROTOCOL_VERSION => {
                return Err(ApiError::new(
                    ErrorCode::Protocol,
                    format!(
                        "server speaks protocol {PROTOCOL_VERSION}, request used {}",
                        probe.protocol
                    ),
                ));
            }
            Ok(_) => {}
            Err(e) => return Err(body_error(&e)),
        }
        serde_json::from_slice(&bytes)
            .map(Proto)
            .map_err(|e| body_error(&e))
    }
}

/// serde 의 문구는 받은 값을 되읊을 수 있어(봉투·기기 이름) 종류와 자리만 알린다.
fn body_error(e: &serde_json::Error) -> ApiError {
    ApiError::bad(format!(
        "invalid request body ({:?} error at line {} column {})",
        e.classify(),
        e.line(),
        e.column()
    ))
}

// ---- 인증 ----

async fn authenticate(
    State(state): State<AppState>,
    headers: HeaderMap,
    mut req: Request,
    next: Next,
) -> Response {
    let Some(token) = bearer(&headers) else {
        return ApiError::new(ErrorCode::Unauthorized, "missing device token").into_response();
    };
    let db = state.db.clone();
    let found = blocking(move || {
        let Some(who) = db.authenticate(&token, now_ms())? else {
            return Ok(None);
        };
        let most = db.limits(&who.account_id)?.requests_per_minute;
        Ok(Some((who, most)))
    })
    .await;
    let (who, most) = match found {
        Ok(Some(found)) => found,
        Ok(None) => {
            return ApiError::new(ErrorCode::Unauthorized, "unknown or revoked device token")
                .into_response();
        }
        Err(e) => return e.into_response(),
    };
    let refused = most.and_then(|most| state.guard.request(&who.account_id, most).err());
    let mut response = match refused {
        None => {
            req.extensions_mut().insert(who.clone());
            next.run(req).await
        }
        Some(wait) => ApiError {
            limit: Some(limit::REQUESTS),
            ..ApiError::later("this account sends too many requests", wait)
        }
        .into_response(),
    };
    response.extensions_mut().insert(who);
    response
}

/// 연결 시도를 주소마다 센다(`TRUST_PROXY` 가 있을 때). 본문을 읽기 전이다.
async fn count_connect(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let peer = req.extensions().get::<ConnectInfo<SocketAddr>>();
    let peer = peer.map(|ConnectInfo(peer)| peer.ip());
    match state.guard.connect(req.headers(), peer) {
        Ok(()) => next.run(req).await,
        Err(wait) => ApiError::later("too many connection attempts", wait).into_response(),
    }
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = value.strip_prefix("Bearer ")?.trim();
    (!token.is_empty()).then(|| token.to_owned())
}

/// DB 일은 막는 호출이라 async 일꾼을 잡지 않게 따로 돌린다.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, db::Error> + Send + 'static,
) -> Result<T, ApiError> {
    match tokio::task::spawn_blocking(f).await {
        Ok(result) => result.map_err(ApiError::from),
        Err(e) => {
            tracing::error!(error = %e, "storage task failed");
            Err(ApiError::new(ErrorCode::Internal, "internal server error"))
        }
    }
}

/// 인증 없는 연결 주소의 DB 일. 함께 하는 수를 묶어 다른 요청의 토큰 확인이 밀리지 않게 한다.
async fn connecting<T: Send + 'static>(
    state: &AppState,
    f: impl FnOnce() -> Result<T, db::Error> + Send + 'static,
) -> Result<T, ApiError> {
    let Some(_turn) = state.guard.connect_turn().await else {
        return Err(ApiError::later(
            "too many connection attempts",
            Duration::from_secs(10),
        ));
    };
    blocking(f).await
}

// ---- 처리기 ----

/// 큰 본문을 함께 많이 읽지 않게, 읽기 전에 그 크기만큼 자리를 얻고 처리를 마칠 때까지 쥔다.
async fn push(
    State(state): State<AppState>,
    Extension(who): Extension<Authed>,
    req: Request,
) -> Result<Json<PushResponse>, ApiError> {
    let declared = req
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse::<usize>().ok());
    if declared.is_some_and(|n| n > MAX_PUSH_BODY_BYTES) {
        return Err(ApiError::new(
            ErrorCode::TooLarge,
            "request body is too large",
        ));
    }
    let Some(_room) = state.guard.push_room(&who.account_id, declared).await else {
        return Err(ApiError::later(
            "the server is receiving other uploads",
            Duration::from_secs(30),
        ));
    };
    let read = tokio::time::timeout(PUSH_READ, Proto::<PushRequest>::from_request(req, &state));
    let Proto(request) = read
        .await
        .map_err(|_| ApiError::bad("the request body took too long to arrive"))??;
    if request.rows.len() > MAX_ROWS_PER_REQUEST as usize {
        return Err(ApiError::new(
            ErrorCode::TooLarge,
            format!("at most {MAX_ROWS_PER_REQUEST} rows per push"),
        ));
    }
    for row in &request.rows {
        check_envelope(&row.envelope)?;
        if let Some(old) = &row.replaces {
            check_row_id(old)?;
        }
    }
    let db = state.db.clone();
    Ok(Json(blocking(move || db.push(&who, request.rows)).await?))
}

async fn pull(
    State(state): State<AppState>,
    Extension(who): Extension<Authed>,
    Proto(request): Proto<PullRequest>,
) -> Result<Json<PullResponse>, ApiError> {
    let db = state.db.clone();
    Ok(Json(
        blocking(move || db.pull(&who, request.since, request.limit)).await?,
    ))
}

async fn connect_invite(
    State(state): State<AppState>,
    Proto(request): Proto<ConnectRequest>,
) -> Result<Response, ApiError> {
    check_device(&request)?;
    let db = state.db.clone();
    let connected = connecting(&state, move || {
        db.redeem_invite(
            &request.code,
            &request.device_id,
            &request.device_name,
            now_ms(),
        )
        .map(|c| (c, request.device_id))
    })
    .await?;
    Ok(connected_response(connected))
}

async fn connect_link(
    State(state): State<AppState>,
    Proto(request): Proto<ConnectRequest>,
) -> Result<Response, ApiError> {
    check_device(&request)?;
    let db = state.db.clone();
    let connected = connecting(&state, move || {
        db.redeem_link(
            &request.code,
            &request.device_id,
            &request.device_name,
            now_ms(),
        )
        .map(|c| (c, request.device_id))
    })
    .await?;
    Ok(connected_response(connected))
}

async fn connect_recover(
    State(state): State<AppState>,
    Proto(request): Proto<ConnectRequest>,
) -> Result<Response, ApiError> {
    check_device(&request)?;
    let db = state.db.clone();
    let connected = connecting(&state, move || {
        db.redeem_recovery(
            &request.code,
            &request.device_id,
            &request.device_name,
            now_ms(),
        )
        .map(|c| (c, request.device_id))
    })
    .await?;
    Ok(connected_response(connected))
}

fn connected_response((connected, device_id): (db::Connected, String)) -> Response {
    let who = Authed {
        account_id: connected.account_id.clone(),
        device_id,
    };
    let mut response = Json(ConnectResponse {
        protocol: PROTOCOL_VERSION,
        account_id: connected.account_id,
        device_token: connected.device_token,
    })
    .into_response();
    response.extensions_mut().insert(who);
    response
}

async fn link_token(
    State(state): State<AppState>,
    Extension(who): Extension<Authed>,
    Proto(_): Proto<Empty>,
) -> Result<Json<LinkTokenResponse>, ApiError> {
    let db = state.db.clone();
    let (link_token, expires_at) = blocking(move || db.create_link_token(&who, now_ms())).await?;
    Ok(Json(LinkTokenResponse {
        protocol: PROTOCOL_VERSION,
        link_token,
        expires_at,
    }))
}

async fn devices(
    State(state): State<AppState>,
    Extension(who): Extension<Authed>,
    Proto(_): Proto<Empty>,
) -> Result<Json<DeviceList>, ApiError> {
    let db = state.db.clone();
    let (devices, revoked_since_key_change) =
        blocking(move || Ok((db.devices(&who)?, db.revoked_since_key_change(&who)?))).await?;
    Ok(Json(DeviceList {
        protocol: PROTOCOL_VERSION,
        devices,
        revoked_since_key_change,
    }))
}

async fn revoke_device(
    State(state): State<AppState>,
    Extension(who): Extension<Authed>,
    Proto(request): Proto<RevokeDevice>,
) -> Result<Json<Empty>, ApiError> {
    let db = state.db.clone();
    blocking(move || db.revoke_device(&who, &request.device_id, now_ms())).await?;
    Ok(Json(Empty::default()))
}

async fn put_recovery_key(
    State(state): State<AppState>,
    Extension(who): Extension<Authed>,
    Proto(request): Proto<PutRecoveryKey>,
) -> Result<Json<Empty>, ApiError> {
    check_wrapped(&request.wrapped)?;
    let db = state.db.clone();
    blocking(move || db.put_recovery_key(&who, &request.wrapped)).await?;
    Ok(Json(Empty::default()))
}

async fn get_recovery_key(
    State(state): State<AppState>,
    Extension(who): Extension<Authed>,
    Proto(_): Proto<Empty>,
) -> Result<Json<RecoveryKeyResponse>, ApiError> {
    let db = state.db.clone();
    let (key_version, wrapped) = blocking(move || db.recovery_key_for(&who)).await?;
    Ok(Json(RecoveryKeyResponse {
        protocol: PROTOCOL_VERSION,
        key_version,
        wrapped,
    }))
}

async fn rotate_key(
    State(state): State<AppState>,
    Extension(who): Extension<Authed>,
    Proto(request): Proto<RotateKey>,
) -> Result<Json<Empty>, ApiError> {
    if request.check.is_empty()
        || request.check.len() > MAX_KEY_CHECK_CHARS
        || !request
            .check
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(ApiError::bad("check must be 1-64 base64url characters"));
    }
    if let Some(wrapped) = &request.recovery {
        check_wrapped(wrapped)?;
        if wrapped.key_version != request.to_version {
            return Err(ApiError::bad(
                "the recovery key must wrap the new key version",
            ));
        }
    }
    let db = state.db.clone();
    blocking(move || {
        db.rotate_key(
            &who,
            request.from_version,
            request.to_version,
            &request.check,
            request.recovery.as_ref(),
            now_ms(),
        )
    })
    .await?;
    Ok(Json(Empty::default()))
}

fn check_wrapped(w: &WrappedKey) -> Result<(), ApiError> {
    if [&w.kdf, &w.salt, &w.nonce, &w.ciphertext]
        .iter()
        .any(|s| s.len() > 1024)
    {
        return Err(ApiError::bad("recovery key fields are too long"));
    }
    Ok(())
}

/// 초대 링크를 브라우저로 열었을 때의 안내. 코드를 확인하지도 쓰지도 않는다(링크를 미리보기로 여는 메신저가
/// 초대를 써 버리지 않게).
async fn invite_page() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        "talkloft sync invite\n\n\
         이 링크를 talkloft 설정 창의 ‘동기화’ 화면에 붙여 넣으세요.\n\
         Paste this link into the Sync screen of the talkloft settings window.\n",
    )
}

/// 복구 초대 링크를 브라우저로 열었을 때의 안내. 초대 링크와 같이 코드를 보지도 쓰지도 않는다.
async fn recover_page() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        "talkloft sync recovery invite\n\n\
         이 링크를 새 기기의 talkloft 설정 창 ‘동기화’ 화면의 ‘모든 기기를 잃었을 때 복구’에 붙여 넣고 복구 암호문구를 입력하세요.\n\
         Paste this link into \"Recover with a recovery invite\" on the Sync screen of the talkloft settings window \
         and enter the recovery passphrase.\n",
    )
}

// ---- 검사 ----

/// 서버는 봉투를 열지 못하지만 겉모양은 본다: 정직한 클라이언트가 만들 수 없는 값을 받아 두면 모든 기기의 그
/// 몫이 보류된다(sync.md 「보류」). base64 는 디코드해 길이를 본다.
fn check_envelope(e: &Envelope) -> Result<(), ApiError> {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    check_row_id(&e.row_id)?;
    if e.collection.is_empty()
        || e.collection.len() > MAX_COLLECTION_CHARS
        || !e
            .collection
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(ApiError::bad(
            "collection must be 1-64 characters of a-z, 0-9 and _",
        ));
    }
    if e.key_version == 0 {
        return Err(ApiError::bad("key_version starts at 1"));
    }
    if !matches!(STANDARD.decode(&e.nonce), Ok(n) if n.len() == 24) {
        return Err(ApiError::bad("nonce must be 24 bytes of base64"));
    }
    if e.ciphertext.len() > MAX_CIPHERTEXT_CHARS {
        return Err(ApiError::new(
            ErrorCode::TooLarge,
            format!("ciphertext is longer than {MAX_CIPHERTEXT_CHARS} characters"),
        ));
    }
    // 태그(16바이트)보다 짧은 암호문은 어떤 평문으로도 나오지 않는다.
    if !matches!(STANDARD.decode(&e.ciphertext), Ok(c) if c.len() >= 16) {
        return Err(ApiError::bad(
            "ciphertext must be base64 of at least 16 bytes",
        ));
    }
    Ok(())
}

fn check_row_id(row_id: &str) -> Result<(), ApiError> {
    if row_id.is_empty()
        || row_id.len() > MAX_ROW_ID_CHARS
        || !row_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(ApiError::bad("row_id must be 1-128 base64url characters"));
    }
    Ok(())
}

fn check_device(request: &ConnectRequest) -> Result<(), ApiError> {
    let id = &request.device_id;
    if id.is_empty()
        || id.len() > MAX_DEVICE_ID_CHARS
        || !id.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err(ApiError::bad(
            "device_id must be 1-64 ASCII letters and digits",
        ));
    }
    let name = request.device_name.trim();
    if name.is_empty()
        || name.chars().count() > MAX_DEVICE_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return Err(ApiError::bad(
            "device_name must be 1-100 characters without control characters",
        ));
    }
    if request.code.is_empty() || request.code.len() > 128 {
        return Err(ApiError::new(
            ErrorCode::InvalidCode,
            db::Error::InvalidCode.to_string(),
        ));
    }
    Ok(())
}

// ---- 로그 ----

/// 요청 한 줄. 주소(`/invite/<코드>` 같은 비밀이 들 수 있다)가 아니라 경로 틀(`/invite/{code}`)을 남기고, 본문·
/// 머리말은 크기만 본다.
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
    let who = response.extensions().get::<Authed>();
    let error = response.extensions().get::<ErrorCode>();
    tracing::info!(
        target: REQUEST_LOG_TARGET,
        method = %method,
        kind = %kind,
        status = response.status().as_u16(),
        request_bytes,
        response_bytes = response.body().size_hint().exact(),
        account = who.map(|w| w.account_id.as_str()),
        device = who.map(|w| w.device_id.as_str()),
        error = error.map(|e| format!("{e:?}")),
        elapsed_ms = start.elapsed().as_millis() as u64,
    );
    response
}
