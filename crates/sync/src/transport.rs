//! 서버와 주고받는 길. 실제 HTTP 는 [`HttpTransport`](crate::HttpTransport), 시험은 [`MemoryServer`](crate::MemoryServer)
//! 를 쓴다.

use std::future::Future;

use talkloft_sync_proto::{PullRequest, PullResponse, PushRequest, PushResponse};

/// 푸시·풀 한 번. 요청마다 [`PROTOCOL_VERSION`](talkloft_sync_proto::PROTOCOL_VERSION) 을 싣는다.
pub trait Transport {
    fn push(
        &mut self,
        request: PushRequest,
    ) -> impl Future<Output = Result<PushResponse, TransportError>> + Send;

    fn pull(
        &mut self,
        request: PullRequest,
    ) -> impl Future<Output = Result<PullResponse, TransportError>> + Send;
}

#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    /// 서버에 닿지 못했다(오프라인 포함). 다음 때에 다시 한다.
    #[error("sync server is unreachable: {0}")]
    Unreachable(String),
    /// 기기 토큰이 거절됐다(해제된 기기).
    #[error("sync server refused this device")]
    Unauthorized,
    /// 서버가 이 프로토콜 판을 모른다.
    #[error("sync server speaks protocol version {server}, this app speaks {client}")]
    ProtocolMismatch { server: u32, client: u32 },
    /// 초대 코드·연결 토큰이 없거나, 썼거나, 지났다(연결할 때만).
    #[error("invite code or link token is unknown, used or expired")]
    InvalidCode,
    #[error("sync server error: {0}")]
    Server(String),
}
