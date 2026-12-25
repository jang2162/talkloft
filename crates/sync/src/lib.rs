//! 동기화 클라이언트(D-71). 설계는 docs/guides/design/sync.md 가 원본이다.
//!
//! - [`key`]: 계정의 무작위 동기화 키, HKDF 하위 키, 복구 암호문구로 감싸기(Argon2id).
//! - [`envelope`]: 행 ↔ 봉투(XChaCha20-Poly1305, 행 이름은 HMAC). 설정 DB 행과 기록 몫 행(작업 D) 둘 다.
//! - [`merge`]: 충돌 규칙(순수 함수).
//! - [`SyncClient`]: 풀 → 합치기 → 푸시. 전송은 [`Transport`] 뒤에 있고, 시험은 [`MemoryServer`] 로 한다.
//!
//! core 를 모르고, 타이머가 없다. 설정 DB 에는 talkloft-store 를 거쳐서만 쓴다.

mod client;
pub mod envelope;
mod http;
pub mod key;
mod link;
mod memory;
pub mod merge;
mod platform;
mod scope;
mod transport;
mod wire;

#[cfg(test)]
mod history_tests;
#[cfg(test)]
mod tests;

pub use client::{
    AcceptAll, ApplyGate, ChangedRow, FirstSync, FirstSyncCounts, FirstSyncPreview,
    HISTORY_APPLY_CHUNK, HoldReason, MAX_REJECTED_PUSHES, PullReport, PushReport, Refusal,
    ResealReport, ScopeChange, SyncClient, SyncError, SyncReport, connect, disconnect, has_pending,
    pending, pending_count, pending_history, reset_for_new_key, set_scope_enabled,
};
pub use http::{HttpTransport, parse_invite_link, parse_recovery_link};
pub use key::{
    MIN_PASSPHRASE_CHARS, NextKeyError, RecoveryError, RecoveryParams, SubKeys, SyncKey,
    unwrap_key, wrap_key, wrap_key_with,
};
pub use link::{
    LINK_CODE_SCHEME, LINK_CODE_VERSION, LinkCode, LinkCodeError, ServerUrlError, check_server_url,
};
pub use memory::{MemoryServer, MemorySnapshot, MemoryTransport};
pub use platform::{Clock, OsRandom, RandomSource, RandomUnavailable, SystemClock};
pub use scope::Scope;
pub use transport::{AccountLimit, Transport, TransportError};

/// 와이어 타입. 호스트가 sync-proto 를 따로 의존하지 않고 쓴다.
pub use talkloft_sync_proto as proto;
