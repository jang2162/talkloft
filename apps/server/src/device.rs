//! 기기 주소: 두 서버의 라우터를 한 포트에 연다. 축의 `merge` 는 두 `fallback` 이 부딪혀 쓸 수 없고, 나눠 두면 본문
//! 상한·인증 순서·로그·오류 본문이 경로마다 저마다의 규칙 그대로다. 그래서 경로만 보고 요청을 통째로 넘긴다.

use std::sync::Arc;

use axum::Router;
use axum::extract::Request;
use axum::response::IntoResponse;
use talkloft_relay::{AuthError, Caller, TokenAuth};
use talkloft_relay_proto::path;
use talkloft_sync_server::Db;
use tower::ServiceExt;

use crate::relay_store::RelayStore;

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

/// 한쪽이 꺼져 있으면 모든 요청을 켜진 쪽에 보내고 그 라우터의 404 가 답한다. `/healthz` 는 어느 쪽이든 답한다.
pub(crate) fn router(sync: Option<Router>, relay: Option<Arc<RelayStore>>) -> Router {
    // 저장소를 함께 쥔다: 라우터가 사는 동안 세션 청소 작업도 산다.
    let relay = relay.map(|store| (talkloft_relay::http::router(store.app().clone()), store));
    Router::new().fallback(move |request: Request| {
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
        async move {
            match chosen {
                Some(router) => router.oneshot(request).await.into_response(),
                None => axum::http::StatusCode::NOT_FOUND.into_response(),
            }
        }
    })
}
