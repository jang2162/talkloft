//! 서버와 주고받는 길. 실제 HTTP 는 [`HttpTransport`](crate::HttpTransport), 시험은 [`MemoryServer`](crate::MemoryServer)
//! 를 쓴다.

use std::future::Future;

use talkloft_sync_proto::{
    PullRequest, PullResponse, PushRequest, PushResponse, RecoveryKeyResponse, RotateKey,
};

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

    /// 계정의 동기화 키 판을 하나 올린다(D-79).
    fn rotate_key(
        &mut self,
        request: RotateKey,
    ) -> impl Future<Output = Result<(), TransportError>> + Send;

    /// 계정의 복구본과 지금 키 판(복구 흐름).
    fn recovery_key(
        &mut self,
    ) -> impl Future<Output = Result<RecoveryKeyResponse, TransportError>> + Send;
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
    /// 이 기기가 가진 키 판이 계정의 지금 키 판보다 낮다 — 다른 기기가 동기화 키를 바꿨다(D-79).
    #[error("another device changed the sync key")]
    StaleKey,
    /// 키를 바꾸려 했는데 다른 기기가 먼저 바꿨다.
    #[error("another device changed the sync key first")]
    KeyConflict,
    /// 복구 초대의 계정에 복구본이 없다.
    #[error("the account has no recovery key")]
    NoRecoveryKey,
    /// 계정의 한도를 넘는다(D-99). 푸시면 통째로, 연결이면 코드를 쓰지 않은 채 거절됐다.
    #[error("the account has reached its {0} limit")]
    LimitExceeded(AccountLimit),
    /// 계정의 1분 요청 한도를 넘었다. 기다리면 풀린다.
    #[error("too many requests to the sync server")]
    RateLimited,
    #[error("sync server error: {0}")]
    Server(String),
}

/// 앱이 할 일을 말해 줄 수 있는 한도. 서버가 새로 둔, 이 앱이 모르는 한도는 [`TransportError::Server`] 다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountLimit {
    Storage,
    Devices,
}

impl std::fmt::Display for AccountLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Storage => "storage",
            Self::Devices => "device",
        })
    }
}
