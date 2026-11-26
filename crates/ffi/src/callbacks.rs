//! Kotlin 이 구현해 넣는 콜백(D-72 「무엇을 내보내는가」의 콜백 표). OS 만 가진 것(보안 저장소, 기기 이름, 로그 출구)
//! 으로 한정한다 — 네트워크·지금 시각·오디오는 콜백이 아니다.

use std::sync::Arc;

use secrecy::{ExposeSecret, SecretString};
use talkloft_host::secrets::{SecretStore as HostSecretStore, StoreError};

/// 보안 저장소(Android 는 Keystore 키로 암호화한 파일, D-72 「저장소」). runtime 의 같은 이름 trait 과 같은 약속이다:
/// 없으면 `null`, 실패는 OS 사유 문장(값은 넣지 않는다). 구현은 값을 로그에 남기지 않는다(구현 안내 규칙 5).
#[uniffi::export(callback_interface)]
pub trait SecretStore: Send + Sync {
    fn get(&self, name: String) -> Result<Option<String>, SecretStoreError>;
    fn set(&self, name: String, value: String) -> Result<(), SecretStoreError>;
    /// 지웠으면 `true`, 원래 없었으면 `false`.
    fn delete(&self, name: String) -> Result<bool, SecretStoreError>;
}

/// 보안 저장소 자체의 실패. `reason` 은 OS 가 준 사유이고 키 값을 넣지 않는다. Rust 는 이 사유를 로그에만 남기고
/// Kotlin 에는 `TalkloftError.Auth` 로 돌려준다.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum SecretStoreError {
    #[error("{reason}")]
    Failed { reason: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for SecretStoreError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed {
            reason: format!("콜백이 예상하지 못한 오류를 냈다: {}", error.reason),
        }
    }
}

/// 이 기기에 대해 OS 만 아는 것.
#[uniffi::export(callback_interface)]
pub trait HostInfo: Send + Sync {
    /// 이 기기를 처음 등록할 때 `device` 행의 이름(동기화 기기 목록용). Android 는 `Build.MODEL` 이나 사람이 정한 이름.
    fn device_name(&self) -> String;
    /// 플랫폼 이름(`android`). 진단과 로그에만 쓴다.
    fn platform_name(&self) -> String;
}

/// Rust 로그 한 줄을 받는 곳(Android 는 logcat). 받는 문장은 이미 가려진 것이다(내용은 `<redacted len=N>`).
#[uniffi::export(callback_interface)]
pub trait LogSink: Send + Sync {
    fn log(&self, level: LogLevel, target: String, message: String);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, uniffi::Enum)]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

/// Kotlin 의 `SecretStore` 를 host 의 `SecretStore` 로 잇는다. 값은 받자마자 `SecretString` 으로 감싼다.
pub(crate) struct ForeignSecretStore(pub(crate) Arc<dyn SecretStore>);

impl HostSecretStore for ForeignSecretStore {
    fn get(&self, name: &str) -> Result<Option<SecretString>, StoreError> {
        self.0
            .get(name.to_owned())
            .map(|value| value.map(SecretString::from))
            .map_err(store_error)
    }

    fn set(&self, name: &str, value: &SecretString) -> Result<(), StoreError> {
        self.0
            .set(name.to_owned(), value.expose_secret().to_owned())
            .map_err(store_error)
    }

    fn delete(&self, name: &str) -> Result<bool, StoreError> {
        self.0.delete(name.to_owned()).map_err(store_error)
    }
}

fn store_error(error: SecretStoreError) -> StoreError {
    match error {
        SecretStoreError::Failed { reason } => StoreError::new(reason),
    }
}
