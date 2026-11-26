//! Android(Kotlin)에 내보내는 공용 FFI(D-72, docs/guides/design/ffi.md).
//!
//! UniFFI proc-macro 방식이다(UDL 없음). 겉면은 객체 몇 개와 콜백 몇 개다:
//!
//! - [`open_core`] → [`TalkloftCore`]: 데이터 폴더를 열고 설정 읽기·쓰기(D-27 쓰기 경로), API 키 넣기·지우기·상태.
//! - 콜백 [`SecretStore`]·[`HostInfo`]·[`LogSink`]: OS 만 가진 것(보안 저장소, 기기 이름, 로그 출구).
//! - [`SensitiveText`]: FFI 너머의 내용. Kotlin `data class` 의 `toString` 으로 새지 않게 객체로 감싼다.
//! - [`TalkloftError`]: 갈래와 `code` 만 싣는 오류.
//!
//! 받아쓰기 세션(`DictationSession`, 작업 C)과 동기화 겉면(작업 D)은 이 위에 얹는다.

#[cfg(target_os = "android")]
mod android;
mod callbacks;
mod core;
mod error;
mod logging;
mod sensitive;
mod views;

#[cfg(test)]
mod tests;

pub use callbacks::{HostInfo, LogLevel, LogSink, LogSinkError, SecretStore, SecretStoreError};
pub use core::{TalkloftCore, ffi_version, open_core};
pub use error::TalkloftError;
pub use logging::install_log_sink;
pub use sensitive::SensitiveText;
pub use views::{
    ApiKeyDeleted, ApiKeyView, DeviceSettingsView, DictionaryView, KeySource, KeyState,
    ProfileView, ReplacementInput, ReplacementView, SettingValue, SettingsWriteResult, StartupView,
};

uniffi::setup_scaffolding!();
