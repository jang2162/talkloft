//! `talkloft-sync-server`: 셀프 호스팅 동기화 서버(D-71). 봉투를 넣고 꺼내기만 하고 평문을 모른다. 설계는
//! docs/guides/design/sync.md 「서버」가 원본이다.

pub mod db;
pub mod guard;
pub mod http;
pub mod token;

use std::net::SocketAddr;
use std::sync::Arc;

pub use db::Db;

/// 지금 시각(유닉스 밀리초).
pub fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// 듣기 시작한 서버. `shutdown` 이 끝나면 받던 요청을 마치고 멈춘다.
pub async fn serve(
    db: Arc<Db>,
    listener: tokio::net::TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(listener, http::router(db, None))
        .with_graceful_shutdown(shutdown)
        .await
}

/// 시험·관리용: 주소에 붙어 듣는다.
pub async fn bind(addr: SocketAddr) -> std::io::Result<tokio::net::TcpListener> {
    tokio::net::TcpListener::bind(addr).await
}
