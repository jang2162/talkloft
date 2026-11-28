//! SQLite 스키마·마이그레이션·쿼리. 기록 DB(D-10, D-17~D-20 열 포함)와 설정 DB([`SettingsStore`], D-27).
//!
//! API 는 동기다. SQLite 호출은 블로킹이고, 그것을 `spawn_blocking` 으로 감싸는 async 경계는
//! core 가 진다(workspace.md 「공통 규칙」). [`Store`] 는 `Send` 지만 `Sync` 가 아니다.

mod error;
mod history;
mod history_sync;
mod records;
mod schema;
mod settings;
mod stats;
mod store;
mod types;
mod upgrade;

#[cfg(test)]
mod tests;

pub use error::{Error, Result};
pub use history::{
    ATTENTION_STATUSES, ATTENTION_WINDOW_MS, HistoryKeys, HistoryQuery, HistoryShow, KeyFilter,
    attention_since,
};
pub use history_sync::{
    HISTORY_SYNC_SCHEMA_VERSION, HistoryRow, HistorySyncRow, HistoryTable, HistoryValues,
    HistoryWrite, SyncedCorrection, SyncedUtterance,
};
pub use records::{
    Correction, Device, NewCorrection, NewPromptProposal, NewPromptVersion, NewUtterance,
    PromptProposal, PromptVersion, Utterance, UtteranceFields,
};
pub use schema::SCHEMA_VERSION;
pub use settings::{
    ReadOnlySettingsStore, SETTINGS_CHANGE_KEEP, SETTINGS_DB_FILE, SETTINGS_SCHEMA_VERSION,
    SettingsChange, SettingsDocument, SettingsLanguagePack, SettingsOpenError, SettingsProfile,
    SettingsReplacement, SettingsRow, SettingsSnapshot, SettingsStore, SettingsTable,
    SettingsVocabularyTerm, SettingsWrite, SyncConnection, SyncRowState, SyncScopeState, SyncStamp,
    UPGRADE_PHASE1_DICTIONARY, position_between, positions_between,
};
pub use stats::{DictionaryHitRow, StatsQuery, StatsRow};
pub use store::{GoneUtterances, PlaygroundStore, ReadOnlyStore, Store};
pub use types::{
    CorrectionId, CorrectionSource, DeviceId, OutputMode, PromptVersionId, PromptVersionSource,
    ProposalId, ProposalStatus, SelectionSource, SensitiveText, SettingsChangeId,
    SettingsChangeSource, UnixMillis, UnknownValue, UtteranceId, UtteranceMode, UtteranceStatus,
};
