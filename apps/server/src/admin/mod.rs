//! 관리자 콘솔(D-91 「관리자 콘솔」·「콘솔 접근」): 기기 주소와 다른 포트의 JSON API 와 화면 파일. 콘솔에 들어온 사람은
//! 앞으로의 받아쓰기를 빼낼 수 있어, 요청 검사([`guard`])를 라우터 전체에 한 번 걸고 로그인 없이 되는 것만 이름으로 연다.

mod accounts;
mod assets;
mod guard;
mod login;
mod relay;
mod usage;

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, FromRequest, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router, middleware};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use talkloft_sync_server::now_ms;

pub use guard::{AdminUrlError, check_public_url};

use crate::{RelayState, Server};

/// 요청 본문 상한.
const MAX_BODY_BYTES: usize = 256 * 1024;
/// 추론 서버 시험 하나의 제한.
const TEST_TIMEOUT: Duration = Duration::from_secs(20);

/// 로그인 만료를 재는 시계(유닉스 밀리초). 시험이 시각을 옮긴다.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

struct Console {
    server: Arc<Server>,
    sessions: login::Sessions,
    clock: Clock,
    test_timeout: Duration,
}

type Shared = Arc<Console>;

/// API 의 오류 본문 `{"error": code, "problems": [...]}`.
#[derive(Debug)]
pub struct AdminError {
    pub status: StatusCode,
    pub code: &'static str,
    pub problems: Vec<String>,
}

impl AdminError {
    pub fn new(status: StatusCode, code: &'static str) -> Self {
        Self {
            status,
            code,
            problems: Vec::new(),
        }
    }

    /// 까닭은 로그에만 남긴다.
    fn internal(error: impl std::fmt::Display) -> Self {
        tracing::error!(%error, "admin request failed");
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")
    }
}

impl IntoResponse for AdminError {
    fn into_response(self) -> Response {
        let body = json!({ "error": self.code, "problems": self.problems });
        (self.status, Json(body)).into_response()
    }
}

/// JSON 본문. 읽지 못한 까닭은 응답에 싣지 않는다 — 파서의 문구에 보낸 값(키)이 섞일 수 있다.
struct AdminJson<T>(T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for AdminJson<T> {
    type Rejection = AdminError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(request, state).await {
            Ok(Json(body)) => Ok(Self(body)),
            Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => {
                Err(AdminError::new(StatusCode::PAYLOAD_TOO_LARGE, "too_large"))
            }
            Err(_) => Err(AdminError::new(StatusCode::BAD_REQUEST, "bad_request")),
        }
    }
}

/// 콘솔에서 한 일 한 줄(D-91 「콘솔 접근」). `target` 은 대상 ID 다. 키·링크·주소·이름은 넣지 않는다.
pub fn audit(action: &'static str, target: &str, ok: bool) {
    tracing::info!(target: "talkloft_server::admin", action, id = target, ok, "admin");
}

/// DB·파일 일을 런타임 밖 스레드에서 한다.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, AdminError> + Send + 'static,
) -> Result<T, AdminError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(AdminError::internal)?
}

/// 바꾸는 일과 그 감사 줄을 한 블로킹 클로저에서 한다. 요청이 끊겨 핸들러가 버려져도 시작한 일은 끝까지 가므로
/// 줄도 함께 남아야 한다. 만든 뒤에야 ID 를 아는 일은 `work` 가 대상을 고쳐 쓴다.
async fn audited<T: Send + 'static>(
    action: &'static str,
    mut target: String,
    work: impl FnOnce(&mut String) -> Result<T, AdminError> + Send + 'static,
) -> Result<T, AdminError> {
    blocking(move || {
        let result = work(&mut target);
        audit(action, &target, result.is_ok());
        result
    })
    .await
}

/// 콘솔의 라우터.
pub fn router(server: Arc<Server>) -> Router {
    router_with_clock(server, Arc::new(now_ms))
}

pub fn router_with_clock(server: Arc<Server>, clock: Clock) -> Router {
    build(server, clock, TEST_TIMEOUT)
}

/// 시험이 추론 서버 시험의 제한을 줄인다.
pub fn router_with_test_timeout(server: Arc<Server>, test_timeout: Duration) -> Router {
    build(server, Arc::new(now_ms), test_timeout)
}

fn build(server: Arc<Server>, clock: Clock, test_timeout: Duration) -> Router {
    let console = Arc::new(Console {
        server,
        sessions: login::Sessions::default(),
        clock,
        test_timeout,
    });
    guarded(routes(), console)
}

/// 콘솔의 모든 경로. 새 경로는 여기에만 더한다 — [`guarded`] 가 바깥에서 검사를 건다.
fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/session", get(login::session))
        .route("/api/login", post(login::login))
        .route("/api/logout", post(login::logout))
        .route("/api/overview", get(overview))
        .merge(accounts::routes())
        .merge(assets::routes())
        .merge(relay::routes())
        .merge(usage::routes())
        .fallback(async || AdminError::new(StatusCode::NOT_FOUND, "not_found"))
        .method_not_allowed_fallback(async || {
            AdminError::new(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed")
        })
}

/// axum 의 `layer` 는 그 앞에 더한 경로에만 걸려, 경로를 다 모은 뒤에 한 번 건다.
fn guarded(routes: Router<Shared>, console: Shared) -> Router {
    routes
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(middleware::from_fn_with_state(
            console.clone(),
            guard::check,
        ))
        .layer(middleware::from_fn(guard::headers))
        .with_state(console)
}

async fn overview(State(console): State<Shared>) -> Result<Json<Value>, AdminError> {
    blocking(move || {
        let server = &console.server;
        let accounts = server.db.accounts().map_err(AdminError::internal)?;
        let devices: u64 = accounts.iter().map(|a| a.devices).sum();
        Ok(Json(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "roles": { "sync": server.options.roles.sync, "relay": server.options.roles.relay },
            "public_url": server.options.public_url,
            "accounts": accounts.len(),
            "devices": devices,
            "relay": relay_overview(server),
        })))
    })
    .await
}

/// `configured` 는 지금 파일에 적힌 업스트림 수(읽지 못하면 0), `running` 은 도는 업스트림 수다.
fn relay_overview(server: &Server) -> Value {
    let Some(relay) = &server.relay else {
        return json!({ "state": "off", "problems": [], "configured": 0, "running": 0 });
    };
    let view = relay.view();
    let (state, problems) = state_of(view.state);
    let configured = view.stt.len() + view.llm.len();
    let running = relay.app().upstreams().info().len();
    json!({ "state": state, "problems": problems, "configured": configured, "running": running })
}

fn state_of(state: RelayState) -> (&'static str, Vec<String>) {
    match state {
        RelayState::Empty => ("empty", Vec::new()),
        RelayState::Ready => ("ready", Vec::new()),
        RelayState::MissingKeys(why) => ("missing_keys", why),
        RelayState::Invalid(why) => ("invalid", why),
    }
}
