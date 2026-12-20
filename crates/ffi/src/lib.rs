//! Android(Kotlin)에 내보내는 공용 FFI(D-72, docs/guides/design/ffi.md).
//!
//! UniFFI proc-macro 방식이다(UDL 없음). 겉면은 객체 몇 개와 콜백 몇 개다:
//!
//! - [`open_core`] → [`TalkloftCore`]: 데이터 폴더를 열고 설정 읽기·쓰기(D-27 쓰기 경로), API 키 넣기·지우기·상태.
//! - 콜백 [`SecretStore`]·[`HostInfo`]·[`LogSink`]: OS 만 가진 것(보안 저장소, 기기 이름, 로그 출구).
//! - [`SensitiveText`]: FFI 너머의 내용. Kotlin `data class` 의 `toString` 으로 새지 않게 객체로 감싼다.
//! - [`TalkloftError`]: 갈래와 `code` 만 싣는 오류.
//! - [`DictationSession`](`TalkloftCore::start_dictation`): 받아쓰기 한 번. PCM 을 밀어 넣고(`feed`) 결과 하나를 받는다.
//!   진행은 콜백 [`SessionListener`] 로 온다.
//! - [`PreviewDraft`]: 미리보기 띠(D-75)의 조각과 조각별 원문 되돌리기. 닫으면 `TalkloftCore::report_preview`.
//! - 릴레이(D-74 작업 F): `TalkloftCore::connect_relay`·`disconnect_relay`·`check_relay`·`pipeline_disclosure`·
//!   `pipeline_settings`. 통합 처리 프로필의 받아쓰기는 같은 [`DictationSession`] 겉면으로 릴레이를 거친다.
//!
//! - 동기화(D-72 작업 D, D-75 작업 E): `TalkloftCore::sync_*`. host 의 `SyncDriver` 를 감싸고, 동기화 키가 든 글자와
//!   복구 암호문구는 [`SensitiveText`] 로만 건넌다. 언제 부를지는 Kotlin 이 정하고 [`SyncTrigger`] 로 알린다.

#[cfg(target_os = "android")]
mod android;
mod callbacks;
mod core;
mod error;
mod logging;
mod preview;
mod relay;
mod screens;
mod sensitive;
mod session;
mod sync;
mod views;

#[cfg(test)]
mod relay_tests;
#[cfg(test)]
mod screens_tests;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod sync_tests;
#[cfg(test)]
mod tests;

pub use callbacks::{HostInfo, LogLevel, LogSink, LogSinkError, SecretStore, SecretStoreError};
pub use core::{TalkloftCore, ffi_version, open_core};
pub use error::TalkloftError;
pub use logging::install_log_sink;
pub use preview::{PreviewDraft, PreviewResult, PreviewSegment};
pub use relay::{
    PipelineDisclosureView, PipelineSendsView, PipelineSettingsView, RelayCheckView,
    RelayDestinationView, RelayUpstreamRole, RelayUpstreamStatus, RelayUpstreamView, RelayUseView,
    RelayView, SyncRelayOfferView,
};
pub use screens::{
    DiagnosticsFileView, HistoryDetailView, HistoryItemView, LanguagePackView,
    LanguageSettingsView, LlmProviderView, SttCheckView, SttProviderView,
};
pub use sensitive::SensitiveText;
pub use session::{
    DictationOutcome, DictationSession, DictationStart, DictationStatus, InsertMode, InsertResult,
    ProfileChoiceSource, ProfileChoiceView, SessionListener, SessionListenerError, SessionState,
    needs_leading_space,
};
pub use sync::{
    FirstSyncMode, FirstSyncScopeView, FirstSyncView, SyncConnectionView, SyncDeviceView,
    SyncDevicesView, SyncDisconnectView, SyncErrorView, SyncHoldView, SyncLinkCodeView,
    SyncRelayBlock, SyncRotateView, SyncRunView, SyncScope, SyncScopeCount, SyncScopeView,
    SyncStatusView, SyncTrigger, SyncUnlockView,
};
pub use views::{
    ApiKeyDeleted, ApiKeyView, DeviceSettingsView, DictionaryView, KeySource, KeyState,
    ProfileView, ReplacementInput, ReplacementView, RetentionView, SettingEntry, SettingValue,
    SettingsWriteResult, StartupView, SttDestinationView, SttDisclosureView,
};

uniffi::setup_scaffolding!();
