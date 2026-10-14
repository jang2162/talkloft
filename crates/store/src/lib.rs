//! SQLite 스키마·마이그레이션·쿼리 (D-10, D-17~D-20 열 포함).
//!
//! API 는 동기다. SQLite 호출은 블로킹이고, 그것을 `spawn_blocking` 으로 감싸는 async 경계는
//! core 가 진다(workspace.md 「공통 규칙」). [`Store`] 는 `Send` 지만 `Sync` 가 아니다.

mod error;
mod records;
mod schema;
mod store;
mod types;

#[cfg(test)]
mod tests;

pub use error::{Error, Result};
pub use records::{
    Correction, Device, NewCorrection, NewPromptProposal, NewPromptVersion, NewUtterance,
    PromptProposal, PromptVersion, Utterance, UtteranceFields,
};
pub use schema::SCHEMA_VERSION;
pub use store::Store;
pub use types::{
    CorrectionId, CorrectionSource, DeviceId, OutputMode, PromptVersionId, PromptVersionSource,
    ProposalId, ProposalStatus, SelectionSource, SensitiveText, UnixMillis, UnknownValue,
    UtteranceId, UtteranceMode, UtteranceStatus,
};
