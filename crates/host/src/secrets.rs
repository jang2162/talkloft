//! API 키 참조 해석과 보안 저장소 읽기·쓰기(config.md 「config.yaml」 규칙, 구현 안내 규칙 5).
//!
//! 키는 [`SecretString`] 으로만 들고 다닌다. 오류 문구에는 참조 이름(`keychain:anthropic`)만 넣고 값은
//! 넣지 않는다(D-24). 저장소는 [`SecretStore`] 뒤에 있어, 시험은 실제 키체인 대신
//! [`MemorySecretStore`] 를 쓴다 — 시험이 사용자의 키체인에 항목을 남기면 안 되기 때문이다. OS 보안 저장소
//! 구현(데스크톱의 keyring, Android 의 Keystore)은 이 크레이트 밖에 있다(D-72): 데스크톱은 `talkloft-runtime` 의
//! `KeyringStore` 다.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use secrecy::{ExposeSecret, SecretString};
use talkloft_config::config_file::{LlmProviderConfig, LlmProviderType, SttProviderConfig};
use talkloft_config::{ConfigSet, SecretRef};

mod binding;
pub(crate) use binding::origin;
pub use binding::same_origin;

/// `llm.providers.<id>` 가 실제로 요청을 보내는 주소. 알 수 없으면 빈 글이다.
pub(crate) fn llm_destination(provider: &LlmProviderConfig) -> &str {
    provider.base_url.as_deref().unwrap_or(match provider.kind {
        LlmProviderType::Anthropic => talkloft_llm::AnthropicLlm::DEFAULT_BASE_URL,
        LlmProviderType::OpenaiCompatible => "",
    })
}

/// `stt.providers.<id>` 가 실제로 요청을 보내는 주소. 알 수 없으면 빈 글이다.
pub(crate) fn stt_destination(provider: &SttProviderConfig) -> &str {
    provider
        .base_url
        .as_deref()
        .or_else(|| provider.kind.default_base_url())
        .unwrap_or_default()
}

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
    ///
    /// `destination` 은 이 키를 실은 요청을 보낼 주소다. 릴레이 토큰은 받은 서버의 origin 이 아니면 주지 않는다(D-93).
    pub fn resolve(
        &self,
        reference: &SecretRef,
        destination: &str,
    ) -> Result<SecretString, SecretError> {
        match reference {
            SecretRef::Keychain(name) => {
                let value = self.store.get(name).map_err(|source| SecretError::Store {
                    name: name.clone(),
                    source,
                })?;
                let value = value
                    .filter(|v| !v.expose_secret().is_empty())
                    .ok_or_else(|| SecretError::MissingKeychain { name: name.clone() })?;
                binding::check(self.store.as_ref(), name, &value, destination)?;
                Ok(value)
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

    /// `keychain:<name>` 의 `token` 이 `destination` 에서 받은 것이라고 적는다(릴레이 토큰, D-93).
    pub(crate) fn bind_token(
        &self,
        name: &str,
        token: &SecretString,
        destination: &str,
    ) -> Result<(), SecretError> {
        binding::write(self.store.as_ref(), name, token, destination)
    }

    /// [`Secrets::bind_token`] 의 기록을 지운다. 토큰을 지운 **뒤에** 부른다. 지우지 못하면 경고만 남긴다 — 남은 기록은
    /// 지문이 다른 토큰에는 아무것도 하지 않는다.
    pub(crate) fn forget_binding(&self, name: &str) {
        if let Err(error) = binding::delete(self.store.as_ref(), name) {
            tracing::warn!(%error, "relay token origin record not removed");
        }
    }

    /// 보안 저장소 자체. API 키 밖의 비밀(동기화 키·기기 토큰, [`crate::sync`])을 이 저장소에 둘 때 쓴다.
    pub fn store(&self) -> &Arc<dyn SecretStore> {
        &self.store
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
    /// 릴레이 토큰을 받은 origin 과 보낼 주소의 origin 이 다르다(D-93). 주소와 토큰은 싣지 않는다.
    #[error(
        "`keychain:{name}` 의 토큰은 다른 서버에서 받은 것이라 보내지 않는다 — 릴레이에 다시 연결한다"
    )]
    OtherServer { name: String },
    #[error("키 이름이 비어 있다")]
    EmptyName,
    #[error("빈 키는 저장하지 않는다")]
    EmptyKey,
    #[error("보안 저장소의 `keychain:{name}` 를 다루지 못했다: {source}")]
    Store { name: String, source: StoreError },
}

impl SecretError {
    /// 항목이 없거나 비었다(「없음」). 그 밖의 오류는 「읽지 못함」이다 — 화면이 이미 넣은 키를 다시 넣게 하지 않도록 둘을
    /// 가른다.
    pub fn is_missing(&self) -> bool {
        matches!(self, Self::MissingKeychain { .. } | Self::MissingEnv { .. })
    }
}

/// 설정이 참조하는 API 키 하나의 상태. 값은 싣지 않는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiKeyStatus {
    pub reference: SecretRef,
    /// 이 키를 쓰는 제공자 ID(LLM 제공자 먼저, 그다음 원격 STT, 각각 ID 순).
    pub providers: Vec<String>,
    /// 그 가운데 토큰을 받은 서버가 아닌 곳을 가리키는 제공자(D-93). 비어 있지 않으면 `state` 는 [`SecretError::OtherServer`] 다.
    pub other_server: Vec<String>,
    /// 읽어 본 결과. 없음과 읽지 못함은 [`SecretError::is_missing`] 으로 가른다.
    pub state: Result<(), SecretError>,
}

/// 설정 화면의 API 키 목록(데스크톱 설정 창과 Android 화면이 같은 규칙을 쓴다, D-72·D-73): LLM 제공자와 원격 STT 제공자가
/// 참조하는 키를 참조별로 모아 있는지 읽어 본다. 값은 읽어 보기만 하고 버린다. 원격 STT 는 기기 `stt.remote` 와, 원격을
/// 쓰는 경로가 가리키는 원격(프로필 `stt.remote` 포함, [`ConfigSet::stt_remotes_in_use`])이다. 그 밖의 원격 STT
/// 제공자의 키는 보이지 않는다(쓰지 않을 키체인 항목을 읽지 않는다).
pub fn api_key_status(set: &ConfigSet, secrets: &Secrets) -> Vec<ApiKeyStatus> {
    let config = &set.config;
    let llm = config
        .llm
        .providers
        .iter()
        .filter_map(|(id, p)| p.api_key.as_ref().map(|r| (id, r, llm_destination(p))));
    let mut remotes = set.stt_remotes_in_use();
    remotes.extend(config.stt.remote.clone());
    let remote = config
        .stt
        .providers
        .iter()
        .filter(|(id, _)| remotes.contains(*id))
        .filter_map(|(id, p)| p.api_key.as_ref().map(|r| (id, r, stt_destination(p))));
    let mut keys: Vec<ApiKeyStatus> = Vec::new();
    for (id, reference, destination) in llm.chain(remote) {
        let state = secrets.resolve(reference, destination).map(drop);
        let elsewhere = matches!(state, Err(SecretError::OtherServer { .. }));
        let index = keys.iter().position(|k| &k.reference == reference);
        let status = match index {
            Some(index) => &mut keys[index],
            None => {
                keys.push(ApiKeyStatus {
                    reference: reference.clone(),
                    providers: Vec::new(),
                    other_server: Vec::new(),
                    state: state.clone(),
                });
                keys.last_mut().expect("just pushed")
            }
        };
        status.providers.push(id.clone());
        if elsewhere {
            status.other_server.push(id.clone());
            status.state = state;
        }
    }
    keys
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
            .resolve(&SecretRef::Keychain("anthropic".into()), "")
            .unwrap();

        assert_eq!(key.expose_secret(), CANARY);
    }

    #[test]
    fn env_reference_reads_the_environment() {
        let secrets = secrets_with(Arc::new(MemorySecretStore::new()));

        let key = secrets
            .resolve(&SecretRef::Env("TALKLOFT_TEST_KEY".into()), "")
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
                .resolve(&SecretRef::Keychain("openai".into()), "")
                .unwrap_err(),
            SecretError::MissingKeychain {
                name: "openai".into()
            }
        );
        assert_eq!(
            secrets
                .resolve(&SecretRef::Keychain("blank".into()), "")
                .unwrap_err(),
            SecretError::MissingKeychain {
                name: "blank".into()
            }
        );
        assert_eq!(
            secrets
                .resolve(&SecretRef::Env("TALKLOFT_EMPTY".into()), "")
                .unwrap_err(),
            SecretError::MissingEnv {
                name: "TALKLOFT_EMPTY".into()
            }
        );
        let error = secrets
            .resolve(&SecretRef::Env("NOT_SET".into()), "")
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
            .resolve(&SecretRef::Keychain("anthropic".into()), "")
            .unwrap();

        let rendered = format!(
            "{error} {error:?} {key:?} {secrets:?} {store:?} {:?}",
            store.get("anthropic")
        );
        assert!(!rendered.contains("CANARY"), "{rendered}");
    }
}
