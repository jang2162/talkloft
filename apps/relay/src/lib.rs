//! `talkloft-relay`: 모델 릴레이(D-74). GPU 가 없고 모델을 돌리지 않는다. 기기가 보낸 조각 오디오와 설정 묶음으로
//! STT → 사전 치환 → 정리를 core 코드 그대로 하고(통합 처리), 인증된 OpenAI 호환 주소로 뒤의 추론 서버 묶음을
//! 라우팅하며(게이트웨이), 업스트림이 살아 있는지 서버 쪽에서 본다. 설계는 docs/guides/design/relay.md 「릴레이 서버」가
//! 원본이다.
//!
//! 릴레이는 평문을 본다(D-74 「신뢰 경계」). 그래서 받아쓴 글·오디오·사전·지시문은 메모리에만 두고, 로그·디스크·오류
//! 응답에 남기지 않는다. 로그는 시각·토큰 이름·세션 ID·조각 수·크기·업스트림 ID·오류 분류·걸린 시간뿐이다.

pub mod bundle;
pub mod config;
pub mod db;
mod gateway;
pub mod http;
pub mod keys;
pub mod qr;
pub mod session;
mod token;
pub mod upstream;
mod wav;

use std::net::SocketAddr;

pub use config::RelayConfig;
pub use db::Db;
pub use http::AppState;
pub use session::SessionSettings;
pub use upstream::{HealthTiming, Upstreams};

/// 기본 듣기 주소. 컨테이너는 `0.0.0.0:8790` 으로 바꾼다(Dockerfile). 동기화 서버는 8787 이다.
pub const DEFAULT_LISTEN: &str = "127.0.0.1:8790";

/// 릴레이 실행 파일의 판(`/v1/info` 의 `relay_version`).
pub const RELAY_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 지금 시각(유닉스 밀리초).
pub fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// 듣기 시작한 서버. `shutdown` 이 끝나면 받던 요청을 마치고 멈춘다.
pub async fn serve(
    state: AppState,
    listener: tokio::net::TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let sweeper = state.spawn_sweeper();
    let result = axum::serve(listener, http::router(state))
        .with_graceful_shutdown(shutdown)
        .await;
    sweeper.abort();
    result
}

/// 시험·관리용: 주소에 붙어 듣는다.
pub async fn bind(addr: SocketAddr) -> std::io::Result<tokio::net::TcpListener> {
    tokio::net::TcpListener::bind(addr).await
}
