//! 보안 저장소의 데스크톱 구현(keyring). 참조 해석·[`Secrets`]·[`SecretStore`] trait·메모리 구현은
//! `talkloft-host` 의 [`secrets`](talkloft_host::secrets)에 있고 여기서 다시 내보낸다(D-72).

use std::sync::Arc;

use secrecy::{ExposeSecret, SecretString};

pub use talkloft_host::secrets::*;

/// 보안 저장소의 서비스 이름. 계정은 참조의 이름이다(config.md: 서비스 `talkloft`, 계정 `<이름>`).
pub const KEYRING_SERVICE: &str = "talkloft";

/// OS 보안 저장소(macOS 키체인, Windows 자격 증명 관리자).
#[derive(Debug, Clone, Copy, Default)]
pub struct KeyringStore;

impl KeyringStore {
    fn entry(name: &str) -> Result<keyring::Entry, StoreError> {
        keyring::Entry::new(KEYRING_SERVICE, name).map_err(keyring_error)
    }
}

impl SecretStore for KeyringStore {
    fn get(&self, name: &str) -> Result<Option<SecretString>, StoreError> {
        match Self::entry(name)?.get_password() {
            Ok(password) => Ok(Some(SecretString::from(password))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(keyring_error(error)),
        }
    }

    fn set(&self, name: &str, value: &SecretString) -> Result<(), StoreError> {
        Self::entry(name)?
            .set_password(value.expose_secret())
            .map_err(keyring_error)
    }

    fn delete(&self, name: &str) -> Result<bool, StoreError> {
        match Self::entry(name)?.delete_credential() {
            Ok(()) => Ok(true),
            Err(keyring::Error::NoEntry) => Ok(false),
            Err(error) => Err(keyring_error(error)),
        }
    }
}

/// `keyring::Error` 를 값 없는 문구로 바꾼다. `BadEncoding` 은 읽은 바이트(키 자체)를 들고 있고
/// `Ambiguous` 는 항목 목록을 들고 있어 `Display`·`Debug` 를 그대로 쓰지 않는다.
fn keyring_error(error: keyring::Error) -> StoreError {
    StoreError::new(match error {
        keyring::Error::PlatformFailure(source) => format!("보안 저장소 오류: {source}"),
        keyring::Error::NoStorageAccess(source) => {
            format!("보안 저장소에 접근할 수 없습니다: {source}")
        }
        keyring::Error::NoEntry => "항목이 없습니다".to_owned(),
        keyring::Error::BadEncoding(_) => "저장된 값이 UTF-8이 아닙니다".to_owned(),
        keyring::Error::TooLong(attribute, limit) => {
            format!("`{attribute}`가 저장소 한도({limit})보다 깁니다")
        }
        keyring::Error::Invalid(attribute, reason) => {
            format!("`{attribute}`가 올바르지 않습니다: {reason}")
        }
        keyring::Error::Ambiguous(found) => {
            format!("같은 이름의 항목이 {}개 있습니다", found.len())
        }
        _ => "알 수 없는 보안 저장소 오류".to_owned(),
    })
}

/// OS 보안 저장소([`KeyringStore`])와 이 프로세스의 환경 변수. 앱·CLI 의 기본값이다.
pub fn system() -> Secrets {
    Secrets::new(Arc::new(KeyringStore), |name| std::env::var_os(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANARY: &str = "sk-CANARY-secrets-41c9";

    #[test]
    fn keyring_errors_carry_no_key_or_stored_bytes() {
        let bytes = CANARY.as_bytes().to_vec();
        // `{:?}` 로 바이트를 찍는 회귀는 글자가 아니라 숫자 목록(`115, 107, 45, …`)을 낸다.
        let as_numbers = format!("{:?}", &bytes[..4]);
        let as_numbers = as_numbers.trim_matches(|c| c == '[' || c == ']');

        let error = keyring_error(keyring::Error::BadEncoding(bytes));
        assert_eq!(error, StoreError::new("저장된 값이 UTF-8이 아닙니다"));
        let wrapped = SecretError::Store {
            name: "anthropic".into(),
            source: error.clone(),
        };
        let rendered = format!("{error} {error:?} {wrapped} {wrapped:?}");
        assert!(!rendered.contains("CANARY"), "{rendered}");
        assert!(!rendered.contains(as_numbers), "{rendered}");

        // 나머지 변종은 속성 이름·한도·사유만 드러낸다.
        assert_eq!(
            keyring_error(keyring::Error::TooLong("password".into(), 2560)),
            StoreError::new("`password`가 저장소 한도(2560)보다 깁니다")
        );
        assert_eq!(
            keyring_error(keyring::Error::Invalid("user".into(), "empty".into())),
            StoreError::new("`user`가 올바르지 않습니다: empty")
        );
        assert_eq!(
            keyring_error(keyring::Error::NoEntry),
            StoreError::new("항목이 없습니다")
        );
    }

    /// 실제 OS 보안 저장소 왕복. 사용자의 키체인에 항목을 만들었다 지우므로 손으로만 돌린다:
    /// `cargo test -p talkloft-runtime -- --ignored keyring_round_trip`
    #[test]
    #[ignore = "writes to the real OS keychain"]
    fn keyring_round_trip() {
        let name = "talkloft-runtime-test-entry";
        let store = KeyringStore;
        let _ = store.delete(name);
        assert_eq!(store.get(name).unwrap().map(|_| ()), None);
        store
            .set(name, &SecretString::from(CANARY.to_owned()))
            .unwrap();
        assert_eq!(store.get(name).unwrap().unwrap().expose_secret(), CANARY);
        assert!(store.delete(name).unwrap());
        assert!(!store.delete(name).unwrap());
    }
}
