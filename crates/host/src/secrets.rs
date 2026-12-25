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

/// 제공자의 키가 릴레이 토큰인가: 키 참조가 `keychain:` 이고 이름이 릴레이 토큰 이름(`relay-<id>`, 대소문자를 가리지 않음)이다.
/// 「릴레이 주소 쓰기」로 만든 게이트웨이 제공자가 이 꼴이고, 참이면 사설망 `http` 게이트웨이에 프록시를 쓰지 않는다(D-97).
/// 연결 기록(D-93)으로 가리지 않는다 — 0.2.0 이하에서 연결한 토큰은 기록이 없다.
pub(crate) fn is_relay_token(key: Option<&SecretRef>) -> bool {
    matches!(key, Some(SecretRef::Keychain(name)) if binding::is_token_name(name))
}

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
    /// 앱이 쓰는 이름은 저장소를 읽기 전에 거절한다(D-94).
    pub fn resolve(
        &self,
        reference: &SecretRef,
        destination: &str,
    ) -> Result<SecretString, SecretError> {
        let read = self.read(reference)?;
        read.allow(destination)?;
        Ok(read.value)
    }

    /// [`Secrets::resolve`] 의 읽는 절반. 저장소는 여기서만 읽는다.
    fn read(&self, reference: &SecretRef) -> Result<ReadKey, SecretError> {
        match reference {
            SecretRef::Keychain(name) => {
                if binding::is_reserved(name) {
                    return Err(SecretError::Reserved { name: name.clone() });
                }
                let value = self.store.get(name).map_err(|source| SecretError::Store {
                    name: name.clone(),
                    source,
                })?;
                let value = value
                    .filter(|v| !v.expose_secret().is_empty())
                    .ok_or_else(|| SecretError::MissingKeychain { name: name.clone() })?;
                let bound = binding::bound_origin(self.store.as_ref(), name, &value)?;
                Ok(ReadKey {
                    value,
                    bound: bound.map(|origin| (name.clone(), origin)),
                })
            }
            SecretRef::Env(name) => {
                let value = (self.env)(name)
                    .filter(|v| !v.is_empty())
                    .ok_or_else(|| SecretError::MissingEnv { name: name.clone() })?;
                let value = value
                    .into_string()
                    .map_err(|_| SecretError::EnvNotUnicode { name: name.clone() })?;
                Ok(ReadKey {
                    value: SecretString::from(value),
                    bound: None,
                })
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

/// 읽은 키와, 릴레이 토큰이면 보낼 수 있는 곳(`(이름, origin)`).
struct ReadKey {
    value: SecretString,
    bound: Option<(String, binding::Origin)>,
}

impl ReadKey {
    fn allow(&self, destination: &str) -> Result<(), SecretError> {
        match &self.bound {
            Some((name, bound)) if binding::origin(destination).as_ref() != Some(bound) => {
                Err(SecretError::OtherServer { name: name.clone() })
            }
            _ => Ok(()),
        }
    }
}

/// 참조 문법(`SecretRef::parse`)과 같이 앞뒤 공백을 떼고, 빈 이름과 앱이 쓰는 이름(D-94)은 거부한다.
fn checked_name(name: &str) -> Result<&str, SecretError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(SecretError::EmptyName);
    }
    if binding::is_reserved(name) {
        return Err(SecretError::Reserved {
            name: name.to_owned(),
        });
    }
    Ok(name)
}

/// 키를 얻지 못했다. 문구에는 참조 이름만 있다.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SecretError {
    #[error("보안 저장소에 `keychain:{name}` 키가 없습니다. 설정 창에서 키를 입력하세요")]
    MissingKeychain { name: String },
    #[error("환경 변수 `{name}`이 없거나 비어 있습니다 (`env:{name}`)")]
    MissingEnv { name: String },
    #[error("환경 변수 `{name}`의 값이 UTF-8이 아닙니다 (`env:{name}`)")]
    EnvNotUnicode { name: String },
    /// 릴레이 토큰을 받은 origin 과 보낼 주소의 origin 이 다르다(D-93). 주소와 토큰은 싣지 않는다.
    #[error(
        "`keychain:{name}`의 토큰은 다른 서버에서 받은 것이라 보내지 않습니다. 릴레이에 다시 연결하세요"
    )]
    OtherServer { name: String },
    /// 앱이 제 비밀을 두는 이름이다(D-94).
    #[error("`keychain:{name}`는 앱이 쓰는 이름이라 키로 쓸 수 없습니다. 다른 이름을 사용하세요")]
    Reserved { name: String },
    #[error("키 이름이 비어 있습니다")]
    EmptyName,
    #[error("빈 키는 저장하지 않습니다")]
    EmptyKey,
    #[error("보안 저장소의 `keychain:{name}`를 다루지 못했습니다: {source}")]
    Store { name: String, source: StoreError },
}

impl SecretError {
    /// 항목이 없거나 비었다(「없음」). 그 밖의 오류는 「읽지 못함」이다 — 화면이 이미 넣은 키를 다시 넣게 하지 않도록 둘을
    /// 가른다.
    pub fn is_missing(&self) -> bool {
        matches!(self, Self::MissingKeychain { .. } | Self::MissingEnv { .. })
    }

    /// 릴레이 토큰(이나 그 기록)을 읽지 못했다. 다시 넣을 것이 아니라 다시 연결할 일이다.
    pub fn is_token_unreadable(&self) -> bool {
        matches!(self, Self::Store { name, .. } if binding::is_token_name(name))
    }

    /// 화면이 「키 없음」과 갈라 보이는 까닭의 코드(D-70). 그 밖은 `None` 이다.
    pub fn screen_code(&self) -> Option<&'static str> {
        match self {
            Self::OtherServer { .. } => Some("token_other_server"),
            Self::Reserved { .. } => Some("secret_name_reserved"),
            _ if self.is_token_unreadable() => Some("token_unreadable"),
            _ => None,
        }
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
    // 참조마다 한 번 읽고 주소만 제공자마다 견준다(`keys` 와 같은 차례).
    let mut reads: Vec<Result<ReadKey, SecretError>> = Vec::new();
    for (id, reference, destination) in llm.chain(remote) {
        let index = match keys.iter().position(|k| &k.reference == reference) {
            Some(index) => index,
            None => {
                let read = secrets.read(reference);
                keys.push(ApiKeyStatus {
                    reference: reference.clone(),
                    providers: Vec::new(),
                    other_server: Vec::new(),
                    state: read.as_ref().map(drop).map_err(Clone::clone),
                });
                reads.push(read);
                keys.len() - 1
            }
        };
        let status = &mut keys[index];
        status.providers.push(id.clone());
        if let Ok(read) = &reads[index]
            && let Err(error) = read.allow(destination)
        {
            status.other_server.push(id.clone());
            status.state = Err(error);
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

    /// 앱이 저장소에 두는 이름은 모두 예약 접두어에 걸린다(D-94). `sync.rs` 의 상수를 원문에서 읽으므로, 접두어 밖의
    /// 이름을 더하면 여기서 실패한다.
    #[test]
    fn every_name_the_app_writes_is_reserved() {
        let names: Vec<&str> = include_str!("sync.rs")
            .split("_SECRET: &str = \"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .collect();
        assert!(names.len() >= 5, "{names:?}");
        for name in names {
            assert!(binding::is_reserved(name), "{name}");
        }
        let store = Arc::new(MemorySecretStore::new());
        let token = SecretString::from(CANARY.to_owned());
        secrets_with(Arc::clone(&store))
            .bind_token("relay-home", &token, "https://relay.example")
            .unwrap();
        let written: Vec<String> = store.entries().keys().cloned().collect();
        assert_eq!(written.len(), 1);
        assert!(binding::is_reserved(&written[0]), "{written:?}");
    }

    /// 예약 이름은 저장소를 읽기 전에 거절하고, API 키로 넣거나 지우지도 못한다(D-94).
    #[test]
    fn reserved_names_are_neither_read_nor_written_as_api_keys() {
        let store = Arc::new(CaseBlindStore::default());
        store
            .set("talkloft-sync-key", &SecretString::from(CANARY.to_owned()))
            .unwrap();
        let secrets = Secrets::new(Arc::clone(&store) as Arc<dyn SecretStore>, |_| None);
        for name in [
            "talkloft-sync-key",
            "TALKLOFT-Sync-Key",
            "Relay_Origin.home",
        ] {
            let error = secrets
                .resolve(&SecretRef::Keychain(name.to_owned()), "https://a.example")
                .unwrap_err();
            assert_eq!(error, SecretError::Reserved { name: name.into() });
            assert!(!error.is_missing());
            assert_eq!(error.screen_code(), Some("secret_name_reserved"));
            assert_eq!(
                secrets
                    .set_api_key(name, SecretString::from("other".to_owned()))
                    .unwrap_err(),
                SecretError::Reserved { name: name.into() }
            );
            assert_eq!(
                secrets.delete_api_key(name).unwrap_err(),
                SecretError::Reserved { name: name.into() }
            );
        }
        assert_eq!(store.gets(), 0);
        let kept = store.get("talkloft-sync-key").unwrap().unwrap();
        assert_eq!(kept.expose_secret(), CANARY);
    }

    /// 대소문자를 가리지 않는 저장소에서 `Relay-HOME` 으로 적어도 묶음을 지나치지 못한다(D-94 결정 5).
    #[test]
    fn a_token_name_in_another_case_is_still_bound() {
        let store = Arc::new(CaseBlindStore::default());
        let secrets = Secrets::new(Arc::clone(&store) as Arc<dyn SecretStore>, |_| None);
        let token = SecretString::from(CANARY.to_owned());
        secrets
            .bind_token("relay-home", &token, "https://a.example")
            .unwrap();
        store.set("relay-home", &token).unwrap();

        let reference = SecretRef::Keychain("Relay-HOME".to_owned());
        assert!(matches!(
            secrets.resolve(&reference, "https://b.example"),
            Err(SecretError::OtherServer { .. })
        ));
        assert!(secrets.resolve(&reference, "https://a.example").is_ok());
    }

    /// 키 상태는 참조마다 한 번 읽는다(릴레이 토큰은 토큰과 기록).
    #[test]
    fn key_status_reads_the_store_once_per_reference() {
        let config = "version: 1\nstt:\n  remote: s\n  providers:\n    local: { type: transcribe_cpp, model: qwen3-asr-1.7b }\n    s: { type: openai_compatible, base_url: 'https://b.example/v1', model: m, api_key: 'keychain:relay-home' }\nllm:\n  chain: []\n  providers:\n    a: { type: openai_compatible, base_url: 'https://a.example/v1', model: m, api_key: 'keychain:relay-home' }\n    b: { type: openai_compatible, base_url: 'https://a.example/v1', model: m, api_key: 'keychain:plain' }\n    c: { type: openai_compatible, base_url: 'https://b.example/v1', model: m, api_key: 'keychain:plain' }\n";
        let set = ConfigSet::from_sources(
            &talkloft_config::Sources::new("/cfg")
                .with(talkloft_config::FileKind::Config, config)
                .with(talkloft_config::FileKind::Profiles, "version: 1\n")
                .with(talkloft_config::FileKind::Dictionary, "version: 1\n"),
            talkloft_config::Platform::MacOs,
        )
        .unwrap()
        .value;
        let store = Arc::new(CaseBlindStore::default());
        let secrets = Secrets::new(Arc::clone(&store) as Arc<dyn SecretStore>, |_| None);
        let token = SecretString::from(CANARY.to_owned());
        secrets
            .bind_token("relay-home", &token, "https://a.example")
            .unwrap();
        store.set("relay-home", &token).unwrap();
        store.set("plain", &token).unwrap();

        let status = api_key_status(&set, &secrets);

        assert_eq!(store.gets(), 3, "plain, relay-home, relay_origin.home");
        let relay = status
            .iter()
            .find(|s| s.reference == SecretRef::Keychain("relay-home".into()))
            .unwrap();
        assert_eq!(relay.providers, ["a", "s"]);
        assert_eq!(relay.other_server, ["s"]);
    }

    /// 이름의 대소문자를 가리지 않고, 읽은 횟수를 세는 저장소.
    #[derive(Default)]
    struct CaseBlindStore {
        inner: MemorySecretStore,
        gets: std::sync::atomic::AtomicUsize,
    }

    impl CaseBlindStore {
        fn gets(&self) -> usize {
            self.gets.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    impl SecretStore for CaseBlindStore {
        fn get(&self, name: &str) -> Result<Option<SecretString>, StoreError> {
            self.gets.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.inner.get(&name.to_ascii_lowercase())
        }
        fn set(&self, name: &str, value: &SecretString) -> Result<(), StoreError> {
            self.inner.set(&name.to_ascii_lowercase(), value)
        }
        fn delete(&self, name: &str) -> Result<bool, StoreError> {
            self.inner.delete(&name.to_ascii_lowercase())
        }
    }
}
