//! 설정 하나로 만든 구성: LLM 제공자, 사전 치환, STT 요청 설정.
//!
//! 설정을 다시 읽으면 새 [`Assembly`] 를 만들어 `Arc` 로 바꾼다. 진행 중인 발화는 시작할 때 받은 것을
//! 끝까지 쓴다(providers.md 「동시성과 취소」).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use talkloft_config::{ConfigSet, Profile};
use talkloft_core::{
    ChainEntry, LlmChain, LlmProvider, Replacer, Sensitive, SttChain, SttProvider, SttSettings,
};
use talkloft_llm::BuildError;

use crate::secrets::{SecretError, Secrets};

/// `stt.providers.<id>.timeout_ms` 가 없을 때 조각 하나의 전사 시간 제한(결정 7). 값은 D-28 에서 Qwen3-ASR-1.7B(D-44 기본) 지연 측정으로 다시 정한다.
///
/// 정상 전사가 잘리지 않을 만큼 넉넉해야 한다. 시간 초과는 로컬 엔진 워커를 끝내고 다시 올리게 하므로(결정 5)
/// 잘못 자르면 비싸다. 잴 것은 조각 하나다: 조각은 `vad.max_chunk_ms`(기본 12초)를 넘지 않고, 첫 조각의 호출
/// 안에 모델 올리기(앱의 지연 올리기)와 GPU 실패 뒤 CPU 재시도가 들어갈 수 있다. 12초 조각을 실시간의 5배
/// 느리기까지 기다려도 60초다. 그보다 느린 엔진은 쓸 수 없는 것으로 보고 멈춘 것으로 친다.
pub const DEFAULT_STT_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, thiserror::Error)]
pub enum AssemblyError {
    #[error("`{0}` 는 `llm.providers` 에 없는 제공자다")]
    UnknownLlmProvider(String),
    #[error("LLM 제공자 `{provider}` 를 만들지 못했다: {source}")]
    LlmProvider {
        provider: String,
        source: BuildError,
    },
}

/// 키를 얻지 못한 제공자. 제공자는 키 없이 만들어져 호출 때 `Auth` 로 실패하고, 체인은 다음 제공자로
/// 넘어간다(providers.md 오류 분류 표 「키 없음」). 앱은 이 목록으로 사용자에게 한 번 알린다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyProblem {
    pub provider: String,
    pub error: SecretError,
}

pub struct Assembly {
    config: Arc<ConfigSet>,
    secrets: Secrets,
    replacer: Arc<Replacer>,
    llm: BTreeMap<String, Arc<dyn LlmProvider>>,
    key_problems: Vec<KeyProblem>,
}

// 제공자 이름만 찍는다. 설정과 키는 찍지 않는다.
impl fmt::Debug for Assembly {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Assembly")
            .field("llm", &self.llm.keys().collect::<Vec<_>>())
            .field("key_problems", &self.key_problems.len())
            .finish_non_exhaustive()
    }
}

impl Assembly {
    /// 체인(`llm.chain`, 프로필의 `chain`·`command_chain`)에 들어 있는 제공자를 미리 만든다. 정의만 하고
    /// 쓰지 않는 제공자는 키를 읽지 않는다 — macOS 는 다른 앱이 만든 키체인 항목을 읽을 때 허락을 묻는데,
    /// 쓰지도 않을 키 때문에 물으면 안 된다.
    pub fn build(config: Arc<ConfigSet>, secrets: &Secrets) -> Result<Self, AssemblyError> {
        let mut llm = BTreeMap::new();
        let mut key_problems = Vec::new();
        for name in referenced_llm_providers(&config) {
            let (provider, problem) = build_llm_provider(&config, secrets, &name)?;
            key_problems.extend(problem);
            llm.insert(name, provider);
        }
        Ok(Self {
            replacer: Arc::new(Replacer::new(&config.dictionary)),
            config,
            secrets: secrets.clone(),
            llm,
            key_problems,
        })
    }

    pub fn config(&self) -> &Arc<ConfigSet> {
        &self.config
    }

    /// `dictionary.yaml` 의 치환 규칙. 컴파일하지 못한 정규식 규칙은 이미 빠져 있다.
    pub fn replacer(&self) -> &Arc<Replacer> {
        &self.replacer
    }

    pub fn key_problems(&self) -> &[KeyProblem] {
        &self.key_problems
    }

    /// 미리 만든 제공자. 체인에 없는 제공자는 [`Assembly::llm_chain`] 이 그때 만든다.
    pub fn llm_provider(&self, name: &str) -> Option<&Arc<dyn LlmProvider>> {
        self.llm.get(name)
    }

    /// 이름 순서대로 체인을 만든다. 제공자별 타임아웃은 그 제공자의 `timeout_ms`, 없으면 `llm.timeout_ms`,
    /// 발화 예산은 `llm.budget_ms` 다. 끝의 `raw` 는 core 가 붙인다.
    ///
    /// 미리 만들지 않은 제공자(평가 도구가 이름으로 고른 것 등)는 여기서 만들고 키도 이때 읽는다. 그
    /// 키를 얻지 못하면 키 없이 만든다(그 제공자는 `Auth` 로 실패한다).
    pub fn llm_chain(&self, names: &[String]) -> Result<LlmChain, AssemblyError> {
        let llm = &self.config.config.llm;
        let entries = names
            .iter()
            .map(|name| {
                let config = llm
                    .providers
                    .get(name)
                    .ok_or_else(|| AssemblyError::UnknownLlmProvider(name.clone()))?;
                let provider = match self.llm.get(name) {
                    Some(provider) => Arc::clone(provider),
                    None => build_llm_provider(&self.config, &self.secrets, name)?.0,
                };
                let timeout_ms = config.timeout_ms.unwrap_or(llm.timeout_ms);
                Ok(ChainEntry::new(
                    provider,
                    Some(Duration::from_millis(u64::from(timeout_ms))),
                ))
            })
            .collect::<Result<Vec<_>, AssemblyError>>()?;
        Ok(LlmChain::new(
            entries,
            Duration::from_millis(u64::from(llm.budget_ms)),
        ))
    }

    /// 프로필의 `llm.chain`, 없으면 `llm.chain`. 프로필을 고르는 것은 부르는 쪽 몫이다.
    pub fn profile_llm_chain(&self, profile: Option<&Profile>) -> Result<LlmChain, AssemblyError> {
        let chain = profile
            .and_then(|p| p.llm.chain.as_ref())
            .unwrap_or(&self.config.config.llm.chain);
        self.llm_chain(chain)
    }

    /// 프로필의 `stt.provider`, 없으면 `stt.default`.
    pub fn stt_provider_name<'a>(&'a self, profile: Option<&'a Profile>) -> &'a str {
        profile
            .and_then(|p| p.stt.provider.as_deref())
            .unwrap_or(&self.config.config.stt.default)
    }

    /// STT 제공자 하나의 조각 시간 제한. 그 제공자의 `timeout_ms`, 없으면 [`DEFAULT_STT_TIMEOUT`].
    /// 설정에 없는 이름도 기본값이다.
    pub fn stt_timeout(&self, provider: &str) -> Duration {
        self.config
            .config
            .stt
            .providers
            .get(provider)
            .and_then(|p| p.timeout_ms)
            .map_or(DEFAULT_STT_TIMEOUT, |ms| {
                Duration::from_millis(u64::from(ms))
            })
    }

    /// 올린 STT 제공자들로 순서대로 체인을 만든다. 칸마다 그 제공자 `id` 의 [`Assembly::stt_timeout`] 을 둔다 —
    /// 시간이 넘으면 체인이 다음 칸으로 간다(providers.md 「체인과 폴백」). STT 에는 발화 예산이 없어 이 값이
    /// 멈춘 엔진을 끊는 유일한 끝이다.
    pub fn stt_chain(&self, providers: impl IntoIterator<Item = Arc<dyn SttProvider>>) -> SttChain {
        SttChain::new(
            providers
                .into_iter()
                .map(|provider| {
                    let timeout = self.stt_timeout(provider.id());
                    ChainEntry::new(provider, Some(timeout))
                })
                .collect(),
        )
    }

    /// STT 요청에 매번 넣는 값. 언어는 프로필의 `stt.language`(`null` 이면 자동 감지), 없으면
    /// `stt.language`. 용어 목록은 `stt.use_vocabulary` 가 켜져 있을 때만 사전의 `vocabulary` 다.
    pub fn stt_settings(&self, profile: Option<&Profile>) -> SttSettings {
        let stt = &self.config.config.stt;
        let language = match profile.and_then(|p| p.stt.language.as_ref()) {
            Some(language) => language.clone(),
            None => stt.language.clone(),
        };
        let vocabulary = if stt.use_vocabulary {
            self.config.dictionary.vocabulary.clone()
        } else {
            Vec::new()
        };
        SttSettings {
            language,
            vocabulary: Sensitive::new(vocabulary),
        }
    }
}

fn referenced_llm_providers(config: &ConfigSet) -> BTreeSet<String> {
    let profiles = config
        .profiles
        .profiles
        .iter()
        .flat_map(|p| [p.llm.chain.as_ref(), p.llm.command_chain.as_ref()])
        .flatten();
    std::iter::once(&config.config.llm.chain)
        .chain(profiles)
        .flatten()
        .cloned()
        .collect()
}

/// 제공자 하나를 만든다. 키 참조를 해석하지 못하면 키 없이 만들고 그 사유를 돌려준다.
fn build_llm_provider(
    config: &ConfigSet,
    secrets: &Secrets,
    name: &str,
) -> Result<(Arc<dyn LlmProvider>, Option<KeyProblem>), AssemblyError> {
    let provider = config
        .config
        .llm
        .providers
        .get(name)
        .ok_or_else(|| AssemblyError::UnknownLlmProvider(name.to_owned()))?;
    let (key, problem) = match provider.api_key.as_ref().map(|r| secrets.resolve(r)) {
        None => (None, None),
        Some(Ok(key)) => (Some(key), None),
        Some(Err(error)) => {
            tracing::warn!(provider = name, %error, "LLM provider has no API key");
            let problem = KeyProblem {
                provider: name.to_owned(),
                error,
            };
            (None, Some(problem))
        }
    };
    let provider = talkloft_llm::provider_from_config(name, provider, key).map_err(|source| {
        AssemblyError::LlmProvider {
            provider: name.to_owned(),
            source,
        }
    })?;
    Ok((provider, problem))
}
