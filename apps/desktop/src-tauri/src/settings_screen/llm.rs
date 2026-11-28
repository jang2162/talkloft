//! 설정 화면 「정리 방식(LLM)」(config.md 「설정 화면: 정리 방식(LLM)」, D-48)과 첫 실행 안내 6단계(onboarding.md
//! 「정리 방식(LLM)」)가 같이 쓰는 것: 방식 ↔ `llm.chain`, 화면 값, 로컬 서버 찾기, API 키 확인, 기기 메모리 판정.
//!
//! 화면에서 고치는 제공자는 둘뿐이다 — API 는 `llm.providers.anthropic-fast` 의 `model`, 로컬은 `llm.providers.local` 의
//! `base_url`·`model`. 다른 필드(`timeout_ms`·`effort`·`reasoning_effort`, 다른 제공자)는 가져오기로 고친다.
//!
//! 네트워크는 사용자가 시킨 일에만 쓴다(구현 안내 규칙 11): 「찾기」, 주소 저장 뒤와 모델 칸을 열 때의 목록 읽기,
//! 안내의 키 확인. 로그에는 결과의 분류만 남긴다 — 주소·모델 목록·키·응답 본문은 싣지 않는다(규칙 3).

use std::fmt;
use std::future::Future;
use std::time::Duration;

use super::FieldErrorCode;
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use specta::Type;
use talkloft_config::config_file::{LlmProviderConfig, LlmProviderType};
use talkloft_config::{ConfigSet, SecretRef};
use talkloft_core::{CancelToken, ChatMessage, ChatRole, LlmRequest, ProviderError, Sensitive};

/// 「API 먼저」·「API만」이 쓰는 제공자(D-07).
pub const API_PROVIDER: &str = "anthropic-fast";
/// 「로컬만」·「API 먼저」의 폴백이 쓰는 제공자(D-06).
pub const LOCAL_PROVIDER: &str = "local";

/// API 모델 칸의 「기본 모델로」가 쓰는 값(D-07, 기본 YAML 의 `anthropic-fast.model`). 제공자 정의에는 내장 기본값이
/// 없어(config.md 「기본 설정」) 키를 지우면 필수 필드가 빠져 검증이 거부한다. 그래서 값으로 써 넣는다.
pub const DEFAULT_API_MODEL: &str = "claude-haiku-5-5";

/// 「찾기」가 묻는 주소: Ollama, LM Studio(config.md 「설정 화면: 정리 방식(LLM)」).
pub const LOCAL_SERVER_CANDIDATES: [(&str, &str); 2] = [
    ("Ollama", "http://localhost:11434/v1"),
    ("LM Studio", "http://localhost:1234/v1"),
];

/// 「찾기」로 못 찾았을 때의 설치 안내(config.md·onboarding.md 「정리 방식(LLM)」). 화면은 어느 서버인지만 넘기고, 여는
/// 주소는 여기 고정된 둘뿐이다 — 화면에서 임의 주소를 열게 하지 않는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LocalServerInstall {
    Ollama,
    LmStudio,
}

impl LocalServerInstall {
    pub fn url(self) -> &'static str {
        match self {
            Self::Ollama => "https://ollama.com/download",
            Self::LmStudio => "https://lmstudio.ai",
        }
    }
}

/// 모델 목록 읽기(`GET /models`)의 시간 제한. 설계에 값이 없다. 로컬 서버는 바로 답하므로 짧게 두어, 서버가 없을 때
/// 「찾기」가 오래 멈추지 않게 한다.
pub const LIST_MODELS_TIMEOUT: Duration = Duration::from_secs(2);

/// 안내의 키 확인 요청 한 번의 시간 제한. 설계에 값이 없다. 첫 TLS 연결이 들어가므로 정리 요청의 제공자 시간
/// 제한(2초)보다 넉넉히 둔다 — 느린 망을 키 오류로 보이지 않게.
pub const KEY_CHECK_TIMEOUT: Duration = Duration::from_secs(10);

/// D-46 권장 사양: 로컬 STT 와 로컬 LLM 을 함께 올리는 기기의 메모리.
const RECOMMENDED_LLM_RAM: u64 = 24 * 1024 * 1024 * 1024;

// --- 방식 ↔ llm.chain ------------------------------------------------------------------------------

/// 화면의 방식 네 가지(D-48). 값은 기기 설정 `llm.chain` 이다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LlmMethod {
    /// 「API 먼저, 실패하면 로컬」: `[anthropic-fast, local]`(앱 기본값).
    ApiThenLocal,
    /// 「로컬만」: `[local]`.
    LocalOnly,
    /// 「API만」: `[anthropic-fast]`.
    ApiOnly,
    /// 「LLM 없이(사전 치환까지)」: `[]`.
    NoLlm,
}

impl LlmMethod {
    pub const ALL: [Self; 4] = [
        Self::ApiThenLocal,
        Self::LocalOnly,
        Self::ApiOnly,
        Self::NoLlm,
    ];

    pub fn chain(self) -> Vec<String> {
        let names: &[&str] = match self {
            Self::ApiThenLocal => &[API_PROVIDER, LOCAL_PROVIDER],
            Self::LocalOnly => &[LOCAL_PROVIDER],
            Self::ApiOnly => &[API_PROVIDER],
            Self::NoLlm => &[],
        };
        names.iter().map(|&n| n.to_owned()).collect()
    }

    /// 저장된 체인이 넷 중 어느 것인가. 아니면(가져오기로 넣은 체인) `None` — 화면은 「사용자 지정」이다.
    pub fn of_chain(chain: &[String]) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.chain() == chain)
    }
}

// --- 화면 값 ------------------------------------------------------------------------------------

/// 자기 체인을 가졌거나 정리를 끈 프로필. 이 프로필에는 방식 칸이 적용되지 않는다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ProfileLlmView {
    pub id: String,
    /// 보일 이름(`name`, 없으면 `id`).
    pub name: String,
    /// 저장된 이름이 그 `id` 의 기본 YAML 이름 그대로다. 설정 창은 그때 화면 언어의 이름을 보인다(D-70 「기본 프로필 이름」).
    pub name_is_default: bool,
    /// `llm.enabled: false` 면 정리하지 않는다(체인이 있어도).
    pub cleanup: bool,
    /// `profiles.*.llm.chain`. 없으면 방식 칸을 따르지만 정리를 끈 프로필이라 목록에 있다.
    pub chain: Option<Vec<String>>,
}

/// 「정리 방식」 칸들의 지금 값. 보안 저장소는 읽지 않는다(키 상태는 `api_keys` 가 따로 읽는다).
#[derive(Clone, PartialEq, Serialize, Type)]
pub struct LlmView {
    /// 저장된 `llm.chain` 의 방식. `None` 이면 「사용자 지정」.
    pub method: Option<LlmMethod>,
    pub chain: Vec<String>,
    /// `llm.providers.anthropic-fast` 가 있고 `anthropic` 꼴인가. 없으면 API 칸은 저장하면 검증이 거부한다.
    pub api_defined: bool,
    pub api_model: Option<String>,
    /// `anthropic-fast` 가 참조하는 키(`keychain:<이름>` 의 이름). 화면은 API 키 칸 중 이 이름을 보인다.
    pub api_key: Option<String>,
    /// 키가 환경 변수(`env:`)면 화면에서 넣지 않는다.
    pub api_key_env: bool,
    pub local_defined: bool,
    /// 사용자 앞에 보이는 값이라 그대로 싣는다. `Debug` 는 가린다(`user:pass@` 가 있을 수 있다).
    pub local_base_url: Option<String>,
    /// 자체 서버 주소의 호스트(「받아쓴 텍스트가 <호스트>로 전송된다」, D-55). 주소가 없거나 읽을 수 없으면 `None`.
    pub local_host: Option<String>,
    /// 자체 서버 주소가 루프백(이 기기)인가. 메모리 경고(D-46)는 주소가 없거나 루프백일 때만 보인다(D-55). 판정은
    /// `OpenAiCompatibleLlm` 의 `text_leaves_device` 와 같다.
    pub local_loopback: bool,
    pub local_model: Option<String>,
    pub profiles: Vec<ProfileLlmView>,
    /// 「릴레이 주소 쓰기」가 쓸 게이트웨이(D-74). 쓰는 릴레이가 없으면 `None`(단추를 숨긴다).
    pub gateway: Option<crate::relay::GatewayView>,
}

impl fmt::Debug for LlmView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LlmView")
            .field("method", &self.method)
            .field("chain", &self.chain)
            .field("api_defined", &self.api_defined)
            .field("api_model", &self.api_model)
            .field("api_key", &self.api_key)
            .field("api_key_env", &self.api_key_env)
            .field("local_defined", &self.local_defined)
            .field(
                "local_base_url",
                &self.local_base_url.as_ref().map(|_| "<redacted>"),
            )
            .field(
                "local_host",
                &self.local_host.as_ref().map(|_| "<redacted>"),
            )
            .field("local_loopback", &self.local_loopback)
            .field("local_model", &self.local_model)
            .field("profiles", &self.profiles)
            .field("gateway", &self.gateway.as_ref().map(|g| &g.relay))
            .finish()
    }
}

pub fn llm_view(set: &ConfigSet) -> LlmView {
    let llm = &set.config.llm;
    let api = llm
        .providers
        .get(API_PROVIDER)
        .filter(|p| p.kind == LlmProviderType::Anthropic);
    let local = llm.providers.get(LOCAL_PROVIDER);
    let (api_key, api_key_env) = match api.and_then(|p| p.api_key.as_ref()) {
        Some(SecretRef::Keychain(name)) => (Some(name.clone()), false),
        Some(SecretRef::Env(name)) => (Some(name.clone()), true),
        None => (None, false),
    };
    LlmView {
        method: LlmMethod::of_chain(&llm.chain),
        chain: llm.chain.clone(),
        api_defined: api.is_some(),
        api_model: api.map(|p| p.model.clone()),
        api_key,
        api_key_env,
        local_defined: local.is_some(),
        local_base_url: local.and_then(|p| p.base_url.clone()),
        local_host: local
            .and_then(|p| p.base_url.as_deref())
            .and_then(talkloft_llm::url_host),
        local_loopback: local
            .and_then(|p| p.base_url.as_deref())
            .is_some_and(talkloft_llm::is_loopback_url),
        local_model: local.map(|p| p.model.clone()),
        profiles: set
            .profiles
            .profiles
            .iter()
            .filter(|p| p.llm.chain.is_some() || !p.llm.enabled)
            .map(|p| ProfileLlmView {
                id: p.id.clone(),
                name: p.name.clone().unwrap_or_else(|| p.id.clone()),
                name_is_default: crate::default_profile_name::is_default_name(
                    &p.id,
                    p.name.as_deref(),
                ),
                cleanup: p.llm.enabled,
                chain: p.llm.chain.clone(),
            })
            .collect(),
        gateway: crate::relay::gateway_view(set),
    }
}

// --- 칸 값 거르기 ----------------------------------------------------------------------------------

pub const API_MODEL_KEY: &str = "llm.providers.anthropic-fast.model";
pub const LOCAL_BASE_URL_KEY: &str = "llm.providers.local.base_url";
pub const LOCAL_MODEL_KEY: &str = "llm.providers.local.model";

/// 글칸의 모델 이름. 비우면 저장하지 않는다.
pub fn model_name(text: &str) -> Result<String, FieldErrorCode> {
    let model = text.trim();
    if model.is_empty() {
        Err(FieldErrorCode::ModelEmpty)
    } else {
        Ok(model.to_owned())
    }
}

/// 로컬 서버 주소. `http(s)` 와 호스트가 있어야 한다 — 그렇지 않은 주소는 저장해도 제공자를 만들지 못한다.
pub fn base_url(text: &str) -> Result<String, FieldErrorCode> {
    let url = text.trim();
    if url.is_empty() {
        return Err(FieldErrorCode::UrlEmpty);
    }
    // `check_base_url` 이 돌려주는 것은 `InvalidBaseUrl` 뿐이다(`talkloft_llm::http::base_url`).
    talkloft_llm::check_base_url(url).map_err(|_| FieldErrorCode::UrlInvalid)?;
    Ok(url.to_owned())
}

// --- 기기 메모리 ------------------------------------------------------------------------------------

/// 로컬 LLM 을 쓰기에 메모리가 권장 사양(24GB, D-46)보다 작은가. macOS 만 판정하고, 메모리를 읽지 못했거나 다른 OS 면
/// `None`(경고하지 않는다). 메모리 읽기는 첫 실행 STT 추천의 16 GiB 판정과 같다(`model_setup::device_spec`).
pub fn below_llm_recommended(spec: &crate::model_setup::DeviceSpec) -> Option<bool> {
    match spec.os {
        "macos" => spec.ram_bytes.map(|ram| ram < RECOMMENDED_LLM_RAM),
        _ => None,
    }
}

// --- 로컬 서버 찾기와 모델 목록 -------------------------------------------------------------------------

/// 모델 목록을 받지 못한 이유(`talkloft_llm::ListModelsError` 의 분류). 화면이 문구를 고른다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ModelListFailure {
    InvalidUrl,
    Timeout,
    Connect,
    /// HTTP 상태가 200 이 아니다.
    Status,
    /// 모델 목록이 아닌 응답(OpenAI 호환 서버가 아님).
    #[serde(rename = "not_openai_compatible")]
    NotOpenAiCompatible,
    Request,
}

impl From<&talkloft_llm::ListModelsError> for ModelListFailure {
    fn from(error: &talkloft_llm::ListModelsError) -> Self {
        use talkloft_llm::ListModelsError as E;
        match error {
            E::InvalidUrl => Self::InvalidUrl,
            E::Timeout => Self::Timeout,
            E::Connect => Self::Connect,
            E::Status(_) => Self::Status,
            E::Malformed | E::TooLarge => Self::NotOpenAiCompatible,
            E::Request => Self::Request,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ModelList {
    /// 서버가 준 ID 그대로, 준 순서대로(거르지 않는다).
    Listed {
        models: Vec<String>,
    },
    Failed {
        reason: ModelListFailure,
    },
}

/// 「찾기」가 물어본 서버 하나.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct LocalServerProbe {
    /// `Ollama`·`LM Studio`.
    pub name: String,
    pub base_url: String,
    pub result: ModelList,
}

/// 주소 하나의 모델 목록. 로그에는 결과의 분류만 남긴다.
pub async fn model_list(base_url: &str, timeout: Duration) -> ModelList {
    match talkloft_llm::list_models(base_url, timeout).await {
        Ok(models) => {
            tracing::info!(models = models.len(), "local llm models listed");
            ModelList::Listed { models }
        }
        Err(error) => {
            tracing::info!(reason = error.kind(), "local llm models not listed");
            ModelList::Failed {
                reason: ModelListFailure::from(&error),
            }
        }
    }
}

/// 후보 주소에 한꺼번에 묻는다. 모두 물을 때까지 기다리고 후보 순서대로 돌려준다.
pub async fn probe_servers(
    candidates: &[(&str, &str)],
    timeout: Duration,
) -> Vec<LocalServerProbe> {
    // 한꺼번에 시작해 모두 기다린다(각자 `timeout` 안에 끝난다). 후보 순서를 지킨다.
    let handles: Vec<_> = candidates
        .iter()
        .map(|&(name, url)| {
            let (name, url) = (name.to_owned(), url.to_owned());
            tokio::spawn(async move {
                let result = model_list(&url, timeout).await;
                LocalServerProbe {
                    name,
                    base_url: url,
                    result,
                }
            })
        })
        .collect();
    let mut out = Vec::with_capacity(handles.len());
    for handle in handles {
        if let Ok(probe) = handle.await {
            out.push(probe);
        }
    }
    out
}

// --- API 키 확인 ----------------------------------------------------------------------------------

/// 안내의 키 확인 결과(onboarding.md 「정리 방식(LLM)」). 실패해도 키는 저장한다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeyCheck {
    /// 정리 요청이 인증을 지났다.
    Valid,
    /// HTTP 401·403.
    InvalidKey,
    /// HTTP 404: 설정의 모델이 없다(또는 이 키로 쓸 수 없다).
    ModelNotFound { model: String },
    /// 시간 안에 답이 없거나 연결하지 못했다. 네트워크가 없을 수 있다.
    Unreachable,
    /// 그 밖의 분류(`http 529` 등). 고정 분류 문자열뿐이다.
    Failed { detail: String },
    /// `anthropic-fast` 제공자가 없거나 `anthropic` 꼴이 아니라 확인하지 못했다.
    NotConfigured,
    /// 설정 DB를 읽지 못해 제공자 정의를 몰라 확인하지 못했다(키는 저장한다).
    SettingsUnreadable,
}

impl KeyCheck {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Valid => "valid",
            Self::InvalidKey => "invalid_key",
            Self::ModelNotFound { .. } => "model_not_found",
            Self::Unreachable => "unreachable",
            Self::Failed { .. } => "failed",
            Self::NotConfigured => "not_configured",
            Self::SettingsUnreadable => "settings_unreadable",
        }
    }
}

/// 키 확인 요청의 지시문과 본문. 고정 문장이다 — 받아쓴 내용이나 사용자 값을 싣지 않는다.
const KEY_CHECK_SYSTEM: &str = "받아쓴 문장의 띄어쓰기와 문장 부호만 고쳐 그대로 돌려준다.";
const KEY_CHECK_TEXT: &str = "키 확인 문장입니다";

/// 안내의 「키 저장하고 확인」: 확인한 뒤 결과와 상관없이 `store` 로 키를 넣는다(onboarding.md 「정리 방식(LLM)」 —
/// 「실패해도 키는 저장하고 이유를 보인다」). 제공자 정의를 읽지 못했으면(`Err`, 설정 DB 읽기 실패) 확인 요청을
/// 보내지 않고 [`KeyCheck::SettingsUnreadable`] 로 둔 채 저장은 계속한다. 저장이 실패한 것만 오류다.
pub async fn check_then_store<T, E, Fut>(
    provider: Result<Option<LlmProviderConfig>, ()>,
    key: SecretString,
    timeout: Duration,
    store: impl FnOnce(SecretString) -> Fut,
) -> Result<(KeyCheck, T), E>
where
    Fut: Future<Output = Result<T, E>>,
{
    let check = match &provider {
        Ok(provider) => check_api_key(provider.as_ref(), key.clone(), timeout).await,
        Err(()) => KeyCheck::SettingsUnreadable,
    };
    let stored = store(key).await?;
    Ok((check, stored))
}

/// `anthropic-fast` 정의로 짧은 정리 요청을 한 번 보내 인증 오류·없는 모델을 가른다.
pub async fn check_api_key(
    provider: Option<&LlmProviderConfig>,
    key: SecretString,
    timeout: Duration,
) -> KeyCheck {
    let Some(config) = provider.filter(|p| p.kind == LlmProviderType::Anthropic) else {
        return KeyCheck::NotConfigured;
    };
    let llm = match talkloft_llm::provider_from_config(API_PROVIDER, config, Some(key)) {
        Ok(llm) => llm,
        Err(_) => return KeyCheck::NotConfigured,
    };
    let request = LlmRequest {
        system: Sensitive::from(KEY_CHECK_SYSTEM),
        messages: vec![ChatMessage {
            role: ChatRole::User,
            content: Sensitive::from(KEY_CHECK_TEXT),
        }],
        temperature: 0.0,
        max_output_tokens: 32,
    };
    let cancel = CancelToken::new();
    let result = tokio::time::timeout(timeout, llm.complete(request, cancel.clone())).await;
    let check = match result {
        Err(_) => {
            cancel.cancel();
            KeyCheck::Unreachable
        }
        Ok(result) => key_check_of(result.map(drop), &config.model),
    };
    tracing::info!(outcome = check.kind(), "api key checked");
    check
}

/// 요청 결과 → 확인 결과. 출력이 잘리거나 비어도(`InvalidOutput`) 인증은 지난 것이다.
pub fn key_check_of(result: Result<(), ProviderError>, model: &str) -> KeyCheck {
    match result {
        Ok(()) | Err(ProviderError::InvalidOutput { .. }) => KeyCheck::Valid,
        Err(ProviderError::Auth { .. }) => KeyCheck::InvalidKey,
        Err(ProviderError::Timeout) => KeyCheck::Unreachable,
        Err(ProviderError::Unavailable { detail }) if detail == "http 404" => {
            KeyCheck::ModelNotFound {
                model: model.to_owned(),
            }
        }
        Err(ProviderError::Unavailable { detail })
            if detail == "connect failed" || detail == "request failed" =>
        {
            KeyCheck::Unreachable
        }
        Err(ProviderError::Unavailable { detail }) => KeyCheck::Failed { detail },
        Err(ProviderError::Cancelled) => KeyCheck::Unreachable,
    }
}

#[cfg(test)]
mod tests;
