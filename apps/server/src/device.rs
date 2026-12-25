//! 기기 주소: 두 서버의 라우터를 한 포트에 연다. 축의 `merge` 는 두 `fallback` 이 부딪혀 쓸 수 없고, 나눠 두면 본문
//! 상한·인증 순서·로그·오류 본문이 경로마다 저마다의 규칙 그대로다. 그래서 경로만 보고 요청을 통째로 넘긴다.
//!
//! `/health` 와 `/ready` 는 가르기 전에 여기서 답한다(D-99 「운영 약속」). 어느 역할이 켜졌든 같다.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;
use talkloft_relay::{AuthError, Caller, TokenAuth};
use talkloft_relay_proto::path;
use talkloft_sync_server::Db;
use talkloft_sync_server::db::Authed;
use tower::ServiceExt;

use crate::relay_store::RelayStore;
use crate::usage::UsageRecorder;

/// 릴레이의 토큰 확인을 계정 DB 로 한다.
pub struct DbAuth(pub Arc<Db>);

impl TokenAuth for DbAuth {
    fn authenticate(&self, token: &str, now: i64) -> Result<Option<Caller>, AuthError> {
        match self.0.authenticate_relay(token, now) {
            // 요청 로그에 남으므로 ID 만 넣고 기기 이름은 넣지 않는다.
            Ok(found) => Ok(found.map(|who| Caller {
                account: who.account_id,
                device: who.device_id,
            })),
            Err(e) => {
                // `AuthError` 에는 까닭이 없다. DB 오류 문구에는 묶은 값이 들지 않는다.
                tracing::error!(error = %e, "relay token lookup failed");
                Err(AuthError)
            }
        }
    }
}

fn is_relay_path(requested: &str) -> bool {
    requested == path::INFO
        || requested == "/v1/models"
        || ["/v1/pipeline/", "/v1/audio/", "/v1/chat/"]
            .iter()
            .any(|prefix| requested.starts_with(prefix))
}

/// 준비 확인이 DB 를 기다리는 시간.
const READY_TIMEOUT: Duration = Duration::from_secs(2);

/// 요청을 받을 수 있는가: DB 를 읽을 수 있고 남은 마이그레이션이 없다. 릴레이 설정이 틀린 것은 보지 않는다 — 그래도
/// 동기화는 돈다(D-91). 답의 꼴은 sillplate 의 `/ready` 와 같고 까닭은 이름만 싣는다.
async fn ready(db: Arc<Db>) -> Response {
    let asked = tokio::task::spawn_blocking(move || db.readiness());
    let found = tokio::time::timeout(READY_TIMEOUT, asked).await;
    let (database, migrations) = match found {
        Ok(Ok(found)) => (found.database, found.migrations),
        Ok(Err(_)) | Err(_) => (false, false),
    };
    let name = |ok: bool| if ok { "ok" } else { "failed" };
    let checks = json!({ "database": name(database), "migrations": name(migrations) });
    if database && migrations {
        return Json(json!({ "status": "ready", "checks": checks })).into_response();
    }
    tracing::warn!(database, migrations, "not ready");
    let problem = json!({
        "type": "about:blank",
        "title": "Service unavailable",
        "status": 503,
        "code": "unavailable",
        "detail": "One or more readiness checks failed.",
        "checks": checks,
    });
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::CONTENT_TYPE, "application/problem+json")],
        problem.to_string(),
    )
        .into_response()
}

/// 한쪽이 꺼져 있으면 모든 요청을 켜진 쪽에 보내고 그 라우터의 404 가 답한다. `/healthz` 는 어느 쪽이든 답한다.
pub(crate) fn router(
    sync: Option<Router>,
    relay: Option<Arc<RelayStore>>,
    db: Arc<Db>,
    usage: Arc<UsageRecorder>,
) -> Router {
    // 저장소를 함께 쥔다: 라우터가 사는 동안 세션 청소 작업도 산다.
    let relay = relay.map(|store| (talkloft_relay::http::router(store.app().clone()), store));
    let status = Router::new()
        .route("/health", get(async || Json(json!({ "status": "ok" }))))
        .route("/ready", get(move || ready(db.clone())));
    status.fallback(move |request: Request| {
        let chosen = match (&sync, &relay) {
            (Some(sync), Some((relay, _))) => Some(if is_relay_path(request.uri().path()) {
                relay
            } else {
                sync
            }),
            (Some(sync), None) => Some(sync),
            (None, Some((relay, _))) => Some(relay),
            (None, None) => None,
        }
        .cloned();
        let usage = usage.clone();
        async move {
            match chosen {
                Some(router) => {
                    let response = router.oneshot(request).await.into_response();
                    // 동기화 라우터는 인증한 기기를 응답에 싣는다(그 라우터의 로그도 이것을 읽는다).
                    if let Some(who) = response.extensions().get::<Authed>() {
                        usage.sync_request(who);
                    }
                    response
                }
                None => StatusCode::NOT_FOUND.into_response(),
            }
        }
    })
}
