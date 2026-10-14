//! API 키 참조 해석과 보안 저장소 읽기·쓰기(config.md 「config.yaml」 규칙, 구현 안내 규칙 5).
//!
//! 키는 [`SecretString`] 으로만 들고 다닌다. 오류 문구에는 참조 이름(`keychain:anthropic`)만 넣고 값은
//! 넣지 않는다(D-24). 저장소는 [`SecretStore`] 뒤에 있어, 시험은 실제 키체인 대신
//! [`MemorySecretStore`] 를 쓴다 — 시험이 사용자의 키체인에 항목을 남기면 안 되기 때문이다.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use secrecy::{ExposeSecret, SecretString};
use talkloft_config::SecretRef;

/// 보안 저장소의 서비스 이름. 계정은 참조의 이름이다(config.md: 서비스 `talkloft`, 계정 `<이름>`).
pub const KEYRING_SERVICE: &str = "talkloft";

/// 키 하나를 이름으로 읽고 쓰는 저장소.
pub trait SecretStore: Send + Sync {
    /// 항목이 없으면 `Ok(None)`.
    fn get(&self, name: &str) -> Result<Option<SecretString>, StoreError>;
    fn set(&self, name: &str, value: &SecretString) -> Result<(), StoreError>;
    /// 지웠으면 `true`, 원래 없었으면 `false`.
    fn delete(&self, name: &str) -> Result<bool, StoreError>;
}

/// 저장소 자체의 실패. 문구는 OS 가 준 사유이고 키 값은 들어가지 않는다.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct StoreError(String);

impl StoreError {
    pub fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }
}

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
            format!("보안 저장소에 접근할 수 없다: {source}")
        }
        keyring::Error::NoEntry => "항목이 없다".to_owned(),
        keyring::Error::BadEncoding(_) => "저장된 값이 UTF-8 이 아니다".to_owned(),
        keyring::Error::TooLong(attribute, limit) => {
            format!("`{attribute}` 가 저장소 한도({limit})보다 길다")
        }
        keyring::Error::Invalid(attribute, reason) => {
            format!("`{attribute}` 가 올바르지 않다: {reason}")
        }
        keyring::Error::Ambiguous(found) => format!("같은 이름의 항목이 {}개 있다", found.len()),
        _ => "알 수 없는 보안 저장소 오류".to_owned(),
    })
}

/// 프로세스 안에서만 사는 저장소. 시험과 키체인이 없는 도구용이다.
#[derive(Default)]
pub struct MemorySecretStore {
    entries: Mutex<HashMap<String, SecretString>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, SecretString>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl fmt::Debug for MemorySecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemorySecretStore")
            .field("entries", &self.entries().len())
            .finish()
    }
}

impl SecretStore for MemorySecretStore {
    fn get(&self, name: &str) -> Result<Option<SecretString>, StoreError> {
        Ok(self.entries().get(name).cloned())
    }

    fn set(&self, name: &str, value: &SecretString) -> Result<(), StoreError> {
        self.entries().insert(name.to_owned(), value.clone());
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<bool, StoreError> {
        Ok(self.entries().remove(name).is_some())
    }
}

type EnvLookup = Arc<dyn Fn(&str) -> Option<OsString> + Send + Sync>;

/// 참조를 실제 키로 바꾸는 것. 앱 설정 창의 키 입력·삭제도 이것을 거친다.
#[derive(Clone)]
pub struct Secrets {
    store: Arc<dyn SecretStore>,
    env: EnvLookup,
}

impl fmt::Debug for Secrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secrets { .. }")
    }
}

impl Secrets {
    /// OS 보안 저장소와 이 프로세스의 환경 변수.
    pub fn system() -> Self {
        Self::new(Arc::new(KeyringStore), |name| std::env::var_os(name))
    }

    /// 시험은 프로세스 환경을 바꾸지 않고 `env` 로 값을 넣는다(다른 시험과 환경을 함께 쓰므로).
    pub fn new(
        store: Arc<dyn SecretStore>,
        env: impl Fn(&str) -> Option<OsString> + Send + Sync + 'static,
    ) -> Self {
        Self {
            store,
            env: Arc::new(env),
        }
    }

    /// 빈 값은 없는 것으로 본다. 빈 키를 보내면 제공자가 401 을 받을 뿐이라, 어디가 비었는지 여기서
    /// 알리는 편이 낫다.
    pub fn resolve(&self, reference: &SecretRef) -> Result<SecretString, SecretError> {
        match reference {
            SecretRef::Keychain(name) => {
                let value = self.store.get(name).map_err(|source| SecretError::Store {
                    name: name.clone(),
                    source,
                })?;
                value
                    .filter(|v| !v.expose_secret().is_empty())
                    .ok_or_else(|| SecretError::MissingKeychain { name: name.clone() })
            }
            SecretRef::Env(name) => {
                let value = (self.env)(name)
                    .filter(|v| !v.is_empty())
                    .ok_or_else(|| SecretError::MissingEnv { name: name.clone() })?;
                let value = value
                    .into_string()
                    .map_err(|_| SecretError::EnvNotUnicode { name: name.clone() })?;
                Ok(SecretString::from(value))
            }
        }
    }

    /// 설정 창에서 넣은 키를 `keychain:<name>` 으로 저장한다. 붙여 넣을 때 딸려 온 앞뒤 공백은 뗀다 —
    /// API 키에는 공백이 들어가지 않는다.
    pub fn set_api_key(&self, name: &str, key: SecretString) -> Result<(), SecretError> {
        let name = checked_name(name)?;
        let trimmed = key.expose_secret().trim();
        if trimmed.is_empty() {
            return Err(SecretError::EmptyKey);
        }
        let key = SecretString::from(trimmed.to_owned());
        self.store
            .set(name, &key)
            .map_err(|source| SecretError::Store {
                name: name.to_owned(),
                source,
            })
    }

    /// `keychain:<name>` 항목을 지운다. 지웠으면 `true`, 없었으면 `false`.
    pub fn delete_api_key(&self, name: &str) -> Result<bool, SecretError> {
        let name = checked_name(name)?;
        self.store
            .delete(name)
            .map_err(|source| SecretError::Store {
                name: name.to_owned(),
                source,
            })
    }
}

/// 참조 문법(`SecretRef::parse`)과 같이 앞뒤 공백을 떼고, 빈 이름은 거부한다.
fn checked_name(name: &str) -> Result<&str, SecretError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(SecretError::EmptyName);
    }
    Ok(name)
}

/// 키를 얻지 못했다. 문구에는 참조 이름만 있다.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SecretError {
    #[error("보안 저장소에 `keychain:{name}` 키가 없다 — 설정 창에서 키를 넣는다")]
    MissingKeychain { name: String },
    #[error("환경 변수 `{name}` 이 없거나 비어 있다 (`env:{name}`)")]
    MissingEnv { name: String },
    #[error("환경 변수 `{name}` 의 값이 UTF-8 이 아니다 (`env:{name}`)")]
    EnvNotUnicode { name: String },
    #[error("키 이름이 비어 있다")]
    EmptyName,
    #[error("빈 키는 저장하지 않는다")]
    EmptyKey,
    #[error("보안 저장소의 `keychain:{name}` 를 다루지 못했다: {source}")]
    Store { name: String, source: StoreError },
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANARY: &str = "sk-CANARY-secrets-41c9";

    fn secrets_with(store: Arc<MemorySecretStore>) -> Secrets {
        Secrets::new(store, |name| match name {
            "TALKLOFT_TEST_KEY" => Some(OsString::from(CANARY)),
            "TALKLOFT_EMPTY" => Some(OsString::new()),
            _ => None,
        })
    }

    #[test]
    fn keychain_reference_reads_the_store() {
        let store = Arc::new(MemorySecretStore::new());
        store
            .set("anthropic", &SecretString::from(CANARY.to_owned()))
            .unwrap();
        let secrets = secrets_with(store);

        let key = secrets
            .resolve(&SecretRef::Keychain("anthropic".into()))
            .unwrap();

        assert_eq!(key.expose_secret(), CANARY);
    }

    #[test]
    fn env_reference_reads_the_environment() {
        let secrets = secrets_with(Arc::new(MemorySecretStore::new()));

        let key = secrets
            .resolve(&SecretRef::Env("TALKLOFT_TEST_KEY".into()))
            .unwrap();

        assert_eq!(key.expose_secret(), CANARY);
    }

    #[test]
    fn missing_or_empty_keys_are_clear_errors() {
        let store = Arc::new(MemorySecretStore::new());
        store
            .set("blank", &SecretString::from(String::new()))
            .unwrap();
        let secrets = secrets_with(store);

        assert_eq!(
            secrets
                .resolve(&SecretRef::Keychain("openai".into()))
                .unwrap_err(),
            SecretError::MissingKeychain {
                name: "openai".into()
            }
        );
        assert_eq!(
            secrets
                .resolve(&SecretRef::Keychain("blank".into()))
                .unwrap_err(),
            SecretError::MissingKeychain {
                name: "blank".into()
            }
        );
        assert_eq!(
            secrets
                .resolve(&SecretRef::Env("TALKLOFT_EMPTY".into()))
                .unwrap_err(),
            SecretError::MissingEnv {
                name: "TALKLOFT_EMPTY".into()
            }
        );
        let error = secrets
            .resolve(&SecretRef::Env("NOT_SET".into()))
            .unwrap_err();
        assert!(error.to_string().contains("NOT_SET"), "{error}");
    }

    #[test]
    fn set_and_delete_go_through_the_store() {
        let store = Arc::new(MemorySecretStore::new());
        let secrets = secrets_with(Arc::clone(&store));

        secrets
            .set_api_key(" anthropic ", SecretString::from(format!("  {CANARY}\n")))
            .unwrap();
        let stored = store.get("anthropic").unwrap().unwrap();
        assert_eq!(stored.expose_secret(), CANARY);

        assert!(secrets.delete_api_key("anthropic").unwrap());
        assert!(!secrets.delete_api_key("anthropic").unwrap());
        assert_eq!(store.get("anthropic").unwrap().map(|_| ()), None);
    }

    #[test]
    fn empty_names_and_keys_are_rejected() {
        let secrets = secrets_with(Arc::new(MemorySecretStore::new()));
        assert_eq!(
            secrets
                .set_api_key("  ", SecretString::from(CANARY.to_owned()))
                .unwrap_err(),
            SecretError::EmptyName
        );
        assert_eq!(
            secrets
                .set_api_key("anthropic", SecretString::from(" \n".to_owned()))
                .unwrap_err(),
            SecretError::EmptyKey
        );
        assert_eq!(
            secrets.delete_api_key("").unwrap_err(),
            SecretError::EmptyName
        );
    }

    /// 저장소 오류에도, 디버그 출력에도 키가 나가지 않는다.
    #[test]
    fn keys_never_appear_in_errors_or_debug_output() {
        struct Failing;
        impl SecretStore for Failing {
            fn get(&self, _: &str) -> Result<Option<SecretString>, StoreError> {
                Err(StoreError::new("locked"))
            }
            fn set(&self, _: &str, _: &SecretString) -> Result<(), StoreError> {
                Err(StoreError::new("locked"))
            }
            fn delete(&self, _: &str) -> Result<bool, StoreError> {
                Err(StoreError::new("locked"))
            }
        }
        let failing = Secrets::new(Arc::new(Failing), |_| None);
        let error = failing
            .set_api_key("anthropic", SecretString::from(CANARY.to_owned()))
            .unwrap_err();
        assert!(matches!(error, SecretError::Store { .. }));

        let store = Arc::new(MemorySecretStore::new());
        store
            .set("anthropic", &SecretString::from(CANARY.to_owned()))
            .unwrap();
        let secrets = secrets_with(Arc::clone(&store));
        let key = secrets
            .resolve(&SecretRef::Keychain("anthropic".into()))
            .unwrap();

        let rendered = format!(
            "{error} {error:?} {key:?} {secrets:?} {store:?} {:?}",
            store.get("anthropic")
        );
        assert!(!rendered.contains("CANARY"), "{rendered}");
    }

    #[test]
    fn keyring_errors_carry_no_key_or_stored_bytes() {
        let bytes = CANARY.as_bytes().to_vec();
        // `{:?}` 로 바이트를 찍는 회귀는 글자가 아니라 숫자 목록(`115, 107, 45, …`)을 낸다.
        let as_numbers = format!("{:?}", &bytes[..4]);
        let as_numbers = as_numbers.trim_matches(|c| c == '[' || c == ']');

        let error = keyring_error(keyring::Error::BadEncoding(bytes));
        assert_eq!(error, StoreError::new("저장된 값이 UTF-8 이 아니다"));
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
            StoreError::new("`password` 가 저장소 한도(2560)보다 길다")
        );
        assert_eq!(
            keyring_error(keyring::Error::Invalid("user".into(), "empty".into())),
            StoreError::new("`user` 가 올바르지 않다: empty")
        );
        assert_eq!(
            keyring_error(keyring::Error::NoEntry),
            StoreError::new("항목이 없다")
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
