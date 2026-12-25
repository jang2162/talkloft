//! 설정 하나로 만든 구성: LLM 제공자, 사전 치환, STT 요청 설정.
//!
//! 설정을 다시 읽으면 새 [`Assembly`] 를 만들어 `Arc` 로 바꾼다. 진행 중인 발화는 시작할 때 받은 것을
//! 끝까지 쓴다(providers.md 「동시성과 취소」).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use talkloft_config::config_file::{
    LlmProviderType, STT_ROUTE_SEPARATOR, SttMode, SttProviderType,
};
use talkloft_config::{ConfigSet, Profile, ResolvedLanguage};
use talkloft_core::{
    CancelToken, ChainEntry, Cleaner, LanguagePackRef, LlmChain, LlmProvider, PromptVersionSource,
    Replacer, Sensitive, SttChain, SttProvider, SttSettings,
};
use talkloft_llm::BuildError;

use crate::secrets::{SecretError, Secrets, is_relay_token, llm_destination, stt_destination};

/// `stt.providers.<id>.timeout_ms` 가 없을 때 조각 하나의 전사 시간 제한(결정 7). 값은 D-28 에서 Qwen3-ASR-1.7B(D-44 기본) 지연 측정으로 다시 정한다.
///
/// 정상 전사가 잘리지 않을 만큼 넉넉해야 한다. 시간 초과는 로컬 엔진 워커를 끝내고 다시 올리게 하므로(결정 5)
/// 잘못 자르면 비싸다. 잴 것은 조각 하나다: 조각은 `vad.max_chunk_ms`(기본 12초)를 넘지 않고, 첫 조각의 호출
/// 안에 모델 올리기(앱의 지연 올리기)와 GPU 실패 뒤 CPU 재시도가 들어갈 수 있다. 12초 조각을 실시간의 5배
/// 느리기까지 기다려도 60초다. 그보다 느린 엔진은 쓸 수 없는 것으로 보고 멈춘 것으로 친다.
pub const DEFAULT_STT_TIMEOUT: Duration = Duration::from_secs(60);

/// 원격 STT(`openai_compatible`) 제공자의 `timeout_ms` 가 없을 때 조각 하나의 시간 제한(D-55, 판단값). 조각은 12초를
/// 넘지 않고 GPU 서버는 실시간보다 훨씬 빠르다. 60초면 서버가 멈췄을 때 첫 폴백까지 1분을 기다린다. 실제 사용
/// 트레이스로 다시 잰다.
pub const DEFAULT_REMOTE_STT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum AssemblyError {
    #[error("`{0}`는 `llm.providers`에 없는 제공자입니다")]
    UnknownLlmProvider(String),
    #[error("LLM 제공자 `{provider}`를 만들지 못했습니다: {source}")]
    LlmProvider {
        provider: String,
        source: BuildError,
    },
    #[error("`{0}`는 `stt.providers`에 없는 원격 STT 제공자입니다")]
    UnknownRemoteStt(String),
    #[error("원격 STT 제공자 `{provider}`를 만들지 못했습니다: {source}")]
    RemoteStt {
        provider: String,
        source: BuildError,
    },
}

impl AssemblyError {
    /// 화면이 문구를 고르는 코드(D-70). ffi 의 `assemblyCode` 와 릴레이 적용 실패의 까닭이 같은 값이다.
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownLlmProvider(_) => "unknown_llm_provider",
            Self::LlmProvider { .. } => "llm_provider",
            Self::UnknownRemoteStt(_) => "unknown_remote_stt",
            Self::RemoteStt { .. } => "remote_stt",
        }
    }

    /// 까닭이 된 제공자 ID.
    pub fn provider(&self) -> &str {
        match self {
            Self::UnknownLlmProvider(provider) | Self::UnknownRemoteStt(provider) => provider,
            Self::LlmProvider { provider, .. } | Self::RemoteStt { provider, .. } => provider,
        }
    }
}

/// STT 경로 이름을 푼 칸(D-55, providers.md 「STT 방식과 체인」). 이름만으로 풀리므로 받아쓰기 흐름이 쥔 구성과
/// 푸는 구성이 달라도 같은 칸이 나온다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SttRoute {
    /// `[이 기기 모델]`.
    Local(String),
    /// `[원격, 이 기기 모델]`.
    RemoteFirst { remote: String, local: String },
    /// `[원격]`.
    RemoteOnly(String),
}

impl SttRoute {
    /// 원격 칸. 없으면 `None`.
    pub fn remote(&self) -> Option<&str> {
        match self {
            Self::Local(_) => None,
            Self::RemoteFirst { remote, .. } | Self::RemoteOnly(remote) => Some(remote),
        }
    }

    /// 이 기기 칸. 없으면 `None`.
    pub fn local(&self) -> Option<&str> {
        match self {
            Self::Local(local) | Self::RemoteFirst { local, .. } => Some(local),
            Self::RemoteOnly(_) => None,
        }
    }

    pub fn mode(&self) -> SttMode {
        match self {
            Self::Local(_) => SttMode::Local,
            Self::RemoteFirst { .. } => SttMode::RemoteFirst,
            Self::RemoteOnly(_) => SttMode::RemoteOnly,
        }
    }
}

/// 구성을 만들 때 미리 만들어 둔 경로 이름(D-55). [`Assembly::stt_provider_name`] 이 빌려 준다.
struct SttRouteNames {
    /// 프로필 없음.
    default: String,
    /// 프로필 `id` → 그 프로필의 STT 설정과 경로 이름. 받은 프로필이 같은 설정인지 대 본다.
    profiles: BTreeMap<String, ProfileRoute>,
}

/// 프로필 하나의 경로 이름과 그 이름을 만든 프로필 설정(방식·이 기기 모델·원격, D-55·D-73).
struct ProfileRoute {
    mode: Option<SttMode>,
    provider: Option<String>,
    remote: Option<String>,
    route: String,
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
    /// 받아쓰기 언어 고르기(주 언어 팩 `id`, 혼용 언어)마다 하나. 기본(프로필 없음)과 모든 프로필의 고르기를 미리 만든다
    /// — 치환 규칙 컴파일을 발화마다 하지 않기 위해서다(D-76).
    languages: BTreeMap<(String, Vec<String>), Arc<AssembledLanguage>>,
    llm: BTreeMap<String, Arc<dyn LlmProvider>>,
    /// 원격을 쓰는 경로가 가리키는 원격 STT 제공자(기기·프로필 `stt.remote`, D-55·D-73)를 미리 만든 것.
    remote_stt: BTreeMap<String, Arc<dyn SttProvider>>,
    stt_routes: SttRouteNames,
    key_problems: Vec<KeyProblem>,
    /// 준비 운전이 진행 중인 제공자 ID 와 그 준비 운전. 같은 제공자에 겹쳐 보내지 않고(D-54), 정리 요청이 끝나기를
    /// 기다린다(D-60).
    warming: Arc<Mutex<BTreeMap<String, WarmUpRunning>>>,
}

// 제공자 이름만 찍는다. 설정과 키는 찍지 않는다.
impl fmt::Debug for Assembly {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Assembly")
            .field("llm", &self.llm.keys().collect::<Vec<_>>())
            .field("remote_stt", &self.remote_stt.keys().collect::<Vec<_>>())
            .field("key_problems", &self.key_problems.len())
            .finish_non_exhaustive()
    }
}

impl Assembly {
    /// 체인(`llm.chain`, 프로필의 `chain`·`command_chain`)에 들어 있는 제공자와, 원격을 쓰는 STT 경로가 가리키는 원격
    /// 제공자(기기 `stt.remote`, 프로필 `stt.remote`, [`ConfigSet::stt_remotes_in_use`])를 미리 만든다(D-55·D-73). 정의만 하고 쓰지 않는 제공자는 키를 읽지 않는다 —
    /// macOS 는 다른 앱이 만든 키체인 항목을 읽을 때 허락을 묻는데, 쓰지도 않을 키 때문에 물으면 안 된다.
    ///
    /// 기본(프로필 없음)과 프로필마다 STT 경로 이름도 이때 만든다([`Assembly::stt_provider_name`]).
    pub fn build(config: Arc<ConfigSet>, secrets: &Secrets) -> Result<Self, AssemblyError> {
        let mut llm = BTreeMap::new();
        let mut key_problems = Vec::new();
        for name in referenced_llm_providers(&config) {
            let (provider, problem) = build_llm_provider(&config, secrets, &name)?;
            key_problems.extend(problem);
            llm.insert(name, provider);
        }
        let mut remote_stt = BTreeMap::new();
        for remote in config.stt_remotes_in_use() {
            let (provider, problem) = build_remote_stt(&config, secrets, &remote)?;
            key_problems.extend(problem);
            remote_stt.insert(remote, provider);
        }
        let mut languages = BTreeMap::new();
        let choices = std::iter::once(None).chain(config.profiles.profiles.iter().map(Some));
        for profile in choices {
            let (primary, mixed) = config.language_choice(profile);
            languages
                .entry((primary.to_owned(), mixed.to_vec()))
                .or_insert_with(|| {
                    Arc::new(AssembledLanguage::new(config.resolve_language(profile)))
                });
        }
        Ok(Self {
            languages,
            stt_routes: route_names(&config),
            config,
            secrets: secrets.clone(),
            llm,
            remote_stt,
            key_problems,
            warming: Arc::default(),
        })
    }

    pub fn config(&self) -> &Arc<ConfigSet> {
        &self.config
    }

    /// 그 프로필(없으면 사전 몫)의 받아쓰기 언어: 언어 층, 합친 사전, 치환기(D-76).
    pub fn language(&self, profile: Option<&Profile>) -> Arc<AssembledLanguage> {
        let (primary, mixed) = self.config.language_choice(profile);
        match self.languages.get(&(primary.to_owned(), mixed.to_vec())) {
            Some(language) => Arc::clone(language),
            // `build` 가 모든 프로필의 고르기를 만들었으므로 설정에 없는 프로필(플레이그라운드 변형 등)만 여기로 온다.
            None => Arc::new(AssembledLanguage::new(
                self.config.resolve_language(profile),
            )),
        }
    }

    /// 그 프로필의 사전 치환: 사용자 사전 위에 주 언어 팩 사전을 얹은 것(D-76). 컴파일하지 못한 정규식 규칙은 이미
    /// 빠져 있다.
    pub fn replacer(&self, profile: Option<&Profile>) -> Arc<Replacer> {
        Arc::clone(&self.language(profile).replacer)
    }

    /// 그 프로필의 정리기. 언어 층과 합친 사전으로 조립한다(D-76).
    pub fn cleaner(&self, profile: &Profile, source: PromptVersionSource) -> Cleaner {
        let language = self.language(Some(profile));
        Cleaner::with_language(
            profile,
            &self.config.prompts,
            &language.resolved.dictionary,
            &language.resolved.layer,
            source,
        )
    }

    /// 키 참조를 푸는 곳. 통합 처리의 릴레이 토큰(`relay.rs`, D-74)이 같은 저장소를 쓴다.
    pub(crate) fn secrets(&self) -> &Secrets {
        &self.secrets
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

    /// 선택 텍스트 명령 방식(D-20)의 체인: 프로필의 `llm.command_chain`, 없으면 프로필 `llm.chain`, 없으면 `llm.chain`
    /// ([`talkloft_config::command_chain`]).
    pub fn profile_command_chain(
        &self,
        profile: Option<&Profile>,
    ) -> Result<LlmChain, AssemblyError> {
        self.llm_chain(talkloft_config::command_chain(
            profile,
            &self.config.config.llm.chain,
        ))
    }

    /// 미리보기 패널의 글을 지시로 고치는(D-92) 체인: [`Assembly::profile_command_chain`] 과 같은 제공자에 칸마다
    /// `llm.edit_timeout_ms`, 예산은 `llm.edit_budget_ms`. 제공자의 `timeout_ms` 와 `llm.budget_ms` 는 바로 입력의 지연
    /// 목표에서 나온 값이라 글 전체를 다시 쓰기에 짧다.
    pub fn profile_edit_chain(&self, profile: Option<&Profile>) -> Result<LlmChain, AssemblyError> {
        let llm = &self.config.config.llm;
        let limit = |ms: u32| Duration::from_millis(u64::from(ms));
        let entries = self
            .profile_command_chain(profile)?
            .entries()
            .iter()
            .map(|entry| {
                ChainEntry::new(
                    Arc::clone(&entry.provider),
                    Some(limit(llm.edit_timeout_ms)),
                )
            })
            .collect();
        Ok(LlmChain::new(entries, limit(llm.edit_budget_ms)))
    }

    /// 이번 발화의 정리 체인([`Assembly::profile_llm_chain`]과 같은 체인)으로 준비 운전할 제공자(D-54). 맨 앞 칸이
    /// `openai_compatible` 이고 API 키를 쓰지 않을 때(자체 서버: 로컬이든 원격이든)만 그 ID 다. 정리가 꺼진
    /// 프로필, 빈 체인, API 가 맨 앞인 체인은 `None` 이다 — 쓰지 않을 수도 있는 모델로 서버 메모리를 쓰지 않는다.
    pub fn warm_up_target<'a>(&'a self, profile: Option<&'a Profile>) -> Option<&'a str> {
        if profile.is_some_and(|p| !p.llm.enabled) {
            return None;
        }
        let chain = profile
            .and_then(|p| p.llm.chain.as_ref())
            .unwrap_or(&self.config.config.llm.chain);
        self.self_hosted_first(chain)
    }

    /// 명령 방식(D-20)의 체인([`Assembly::profile_command_chain`])으로 준비 운전할 제공자. 규칙은
    /// [`Assembly::warm_up_target`] 과 같다(정리가 꺼진 프로필은 명령 방식도 시작하지 않는다, D-66).
    pub fn command_warm_up_target<'a>(&'a self, profile: Option<&'a Profile>) -> Option<&'a str> {
        if profile.is_some_and(|p| !p.llm.enabled) {
            return None;
        }
        self.self_hosted_first(talkloft_config::command_chain(
            profile,
            &self.config.config.llm.chain,
        ))
    }

    /// 체인 맨 앞 칸이 `openai_compatible` 이고 API 키를 쓰지 않으면(자체 서버) 그 ID.
    fn self_hosted_first<'a>(&'a self, chain: &'a [String]) -> Option<&'a str> {
        let first = chain.first()?;
        let config = self.config.config.llm.providers.get(first)?;
        (config.kind == LlmProviderType::OpenaiCompatible && config.api_key.is_none())
            .then_some(first.as_str())
    }

    /// 녹음을 시작할 때 부른다: [`Assembly::warm_up_target`] 이 있으면 그 제공자에 준비 운전을 따로 띄우고(결과를
    /// 기다리지 않는다) 그 작업을 돌려준다. 같은 제공자의 준비 운전이 진행 중이면 띄우지 않는다. 시간 제한이 없고(D-60)
    /// 녹음 취소와 상관없이 끝까지 둔다 — 올라간 모델은 다음 발화에도 쓰인다. 끊는 길은 그 준비 운전을 기다리던 발화를
    /// 취소하는 것뿐이다([`WarmUpRunning::abort`]).
    ///
    /// 받아쓰기 기록·트레이스에 남지 않는다. 로그는 `debug` 한 줄(제공자 ID 와 결과·오류 분류)뿐이다. tokio
    /// 런타임 밖에서 부르면 띄우지 않는다.
    pub fn warm_llm(&self, profile: Option<&Profile>) -> Option<tokio::task::JoinHandle<()>> {
        let id = self.warm_up_target(profile)?;
        self.warm_provider(id)
    }

    /// [`Assembly::warm_llm`] 과 같되 명령 방식의 체인으로([`Assembly::command_warm_up_target`]).
    pub fn warm_command_llm(
        &self,
        profile: Option<&Profile>,
    ) -> Option<tokio::task::JoinHandle<()>> {
        let id = self.command_warm_up_target(profile)?;
        self.warm_provider(id)
    }

    fn warm_provider(&self, id: &str) -> Option<tokio::task::JoinHandle<()>> {
        let provider = Arc::clone(self.llm.get(id)?);
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            tracing::debug!(provider = id, "llm warm-up skipped: no async runtime");
            return None;
        };
        let Some(claim) = WarmClaim::take(&self.warming, id) else {
            tracing::debug!(provider = id, "llm warm-up already running");
            return None;
        };
        Some(runtime.spawn(async move {
            let started = Instant::now();
            let abort = claim.running.abort.clone();
            let result = tokio::select! {
                result = provider.warm_up(abort.clone()) => Some(result),
                () = abort.cancelled() => None,
            };
            let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let id = claim.id.as_str();
            match result {
                Some(Ok(())) => tracing::debug!(provider = id, elapsed_ms, "llm warm-up finished"),
                Some(Err(error)) => {
                    tracing::debug!(provider = id, error = %error.kind(), elapsed_ms, "llm warm-up failed")
                }
                None => tracing::debug!(provider = id, elapsed_ms, "llm warm-up aborted"),
            }
        }))
    }

    /// `provider` 의 준비 운전이 지금 돌고 있으면 그것(D-60). 정리 요청은 이것이 끝나기를 기다린 뒤 보낸다.
    pub fn warm_up_running(&self, provider: &str) -> Option<WarmUpRunning> {
        self.warming
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(provider)
            .cloned()
    }

    /// 이 발화의 STT 경로 이름(D-55, providers.md 「STT 방식과 체인」). 방식은 프로필 `stt.mode`, 없으면 `stt.mode`이고
    /// 이 기기 모델은 프로필 `stt.provider`, 없으면 `stt.default` 다: `local` 이면 이 기기 모델 ID 그대로(1단계와
    /// 같다), `remote_first` 면 `<원격 ID>><이 기기 모델 ID>`, `remote_only` 면 원격 ID 다. 받아쓰기 흐름은 이 문자열을
    /// `SttSource::chain` 에 넘기고, 푸는 것은 [`Assembly::stt_route`] 다.
    ///
    /// 구성을 만들 때 만들어 둔 이름을 빌려 준다. 받은 프로필이 이 구성의 같은 `id` 프로필과 STT 설정이 다르면(다른
    /// 구성에서 고른 프로필) 이 기기 모델 이름으로 물러선다 — 1단계의 동작이다.
    pub fn stt_provider_name<'a>(&'a self, profile: Option<&'a Profile>) -> &'a str {
        let Some(profile) = profile else {
            return &self.stt_routes.default;
        };
        match self.stt_routes.profiles.get(&profile.id) {
            Some(built)
                if built.mode == profile.stt.mode
                    && built.provider == profile.stt.provider
                    && built.remote == profile.stt.remote =>
            {
                &built.route
            }
            _ => profile
                .stt
                .provider
                .as_deref()
                .unwrap_or(&self.config.config.stt.default),
        }
    }

    /// 기본 경로(프로필 없음)의 방식. 앱 시작 때 올리기·되돌리기·트레이 준비 상태가 이것을 따른다(D-55).
    pub fn default_stt_mode(&self) -> SttMode {
        self.stt_route(&self.stt_routes.default)
            .map_or(SttMode::Local, |route| route.mode())
    }

    /// STT 경로 이름을 칸으로 푼다(D-55). 그 이름의 STT 제공자가 있으면 그 하나(원격 종류면 원격만, 아니면 이 기기만),
    /// 없으면 `>` 자리마다 나눠 앞이 원격 종류(`openai_compatible`·`deepgram`·`elevenlabs`, D-73), 뒤가 `transcribe_cpp` 제공자인 첫 자리를
    /// 찾는다(`>` 가 든 ID 도 이름 그대로 먼저 찾으므로 그대로 돈다). 풀리지 않으면(제공자가 사라짐) `None`.
    pub fn stt_route(&self, name: &str) -> Option<SttRoute> {
        let providers = &self.config.config.stt.providers;
        if let Some(provider) = providers.get(name) {
            return Some(if provider.kind.is_remote() {
                SttRoute::RemoteOnly(name.to_owned())
            } else {
                SttRoute::Local(name.to_owned())
            });
        }
        name.match_indices(STT_ROUTE_SEPARATOR)
            .find_map(|(i, sep)| {
                let (remote, local) = (&name[..i], &name[i + sep.len()..]);
                let is = |id: &str, test: fn(SttProviderType) -> bool| {
                    providers.get(id).is_some_and(|p| test(p.kind))
                };
                (is(remote, SttProviderType::is_remote) && is(local, |k| !k.is_remote())).then(
                    || SttRoute::RemoteFirst {
                        remote: remote.to_owned(),
                        local: local.to_owned(),
                    },
                )
            })
    }

    /// 원격 STT 제공자. 미리 만든 것(`stt.remote`)이 없으면 그때 만들고 키도 이때 읽는다(평가 도구가 `--stt` 로
    /// 고른 것 등). 그 키를 얻지 못하면 키 없이 만든다(그 제공자는 `Auth` 로 실패한다).
    pub fn remote_stt(&self, name: &str) -> Result<Arc<dyn SttProvider>, AssemblyError> {
        match self.remote_stt.get(name) {
            Some(provider) => Ok(Arc::clone(provider)),
            None => Ok(build_remote_stt(&self.config, &self.secrets, name)?.0),
        }
    }

    /// STT 제공자 하나의 조각 시간 제한. 그 제공자의 `timeout_ms`, 없으면 종류별 기본값이다: 이 기기 모델은
    /// [`DEFAULT_STT_TIMEOUT`], 원격은 [`DEFAULT_REMOTE_STT_TIMEOUT`](D-55). 설정에 없는 이름은 이 기기 모델 기본값이다.
    pub fn stt_timeout(&self, provider: &str) -> Duration {
        let Some(config) = self.config.config.stt.providers.get(provider) else {
            return DEFAULT_STT_TIMEOUT;
        };
        match (config.timeout_ms, config.kind) {
            (Some(ms), _) => Duration::from_millis(u64::from(ms)),
            (None, kind) if kind.is_remote() => DEFAULT_REMOTE_STT_TIMEOUT,
            (None, _) => DEFAULT_STT_TIMEOUT,
        }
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

    /// STT 요청에 매번 넣는 값. 언어는 프로필의 `stt.language`(`null` 이면 자동 감지), 없으면 `stt.language`, 그것도
    /// 생략이면 그 발화의 주 언어 팩 `stt.language`(D-76). 용어 목록은 `stt.use_vocabulary` 가 켜져 있을 때만 합친 사전의
    /// `vocabulary`(사용자 → 팩)다.
    pub fn stt_settings(&self, profile: Option<&Profile>) -> SttSettings {
        let stt = &self.config.config.stt;
        let language = self.language(profile);
        let layer = &language.resolved.layer;
        let vocabulary = if stt.use_vocabulary {
            language.resolved.dictionary.vocabulary.clone()
        } else {
            Vec::new()
        };
        SttSettings {
            language: self.config.stt_language(profile, layer),
            vocabulary: Sensitive::new(vocabulary),
            language_pack: Some(LanguagePackRef::of(layer)),
            ..SttSettings::default()
        }
    }
}

/// 받아쓰기 언어 고르기 하나의 구성: 언어 층과 합친 사전, 그것으로 만든 치환기.
#[derive(Debug)]
pub struct AssembledLanguage {
    pub resolved: ResolvedLanguage,
    pub replacer: Arc<Replacer>,
}

impl AssembledLanguage {
    fn new(resolved: ResolvedLanguage) -> Self {
        Self {
            replacer: Arc::new(Replacer::for_language(&resolved)),
            resolved,
        }
    }
}

/// 돌고 있는 준비 운전 하나(D-60). 복제본은 같은 준비 운전을 본다.
#[derive(Clone, Debug, Default)]
pub struct WarmUpRunning {
    /// 준비 운전이 끝나면(성공·실패·끊김·버려짐 모두) 켜진다. 취소 신호를 「끝남」 표시로 빌려 쓴다.
    done: CancelToken,
    /// 켜면 준비 운전 요청을 끊는다.
    abort: CancelToken,
}

impl WarmUpRunning {
    /// 시험·가짜 제공자용: `done` 을 켜면 끝나고, `abort` 가 켜지면 끊으라는 뜻이다.
    pub fn new(done: CancelToken, abort: CancelToken) -> Self {
        Self { done, abort }
    }

    /// 준비 운전이 끝나면 끝난다. 이미 끝났으면 바로 끝난다.
    pub async fn finished(&self) {
        self.done.cancelled().await;
    }

    pub fn is_finished(&self) -> bool {
        self.done.is_cancelled()
    }

    /// 준비 운전 요청을 끊는다. 그 준비 운전을 기다리던 발화를 사용자가 취소했을 때 부른다 — 끝없이 걸린 서버를
    /// 놓아 다음 발화가 다시 기다리지 않게(D-60).
    pub fn abort(&self) {
        self.abort.cancel();
    }
}

/// 진행 중인 준비 운전 표시. 작업이 끝나면(성공·실패·끊김·버려짐 모두) 놓고 기다리던 쪽에 알린다.
struct WarmClaim {
    warming: Arc<Mutex<BTreeMap<String, WarmUpRunning>>>,
    id: String,
    running: WarmUpRunning,
}

impl WarmClaim {
    fn take(warming: &Arc<Mutex<BTreeMap<String, WarmUpRunning>>>, id: &str) -> Option<Self> {
        let mut map = warming.lock().unwrap_or_else(PoisonError::into_inner);
        if map.contains_key(id) {
            return None;
        }
        let running = WarmUpRunning::default();
        map.insert(id.to_owned(), running.clone());
        Some(Self {
            warming: Arc::clone(warming),
            id: id.to_owned(),
            running,
        })
    }
}

impl Drop for WarmClaim {
    fn drop(&mut self) {
        self.warming
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.id);
        self.running.done.cancel();
    }
}

fn route_names(config: &ConfigSet) -> SttRouteNames {
    let stt = &config.config.stt;
    let profiles = config
        .profiles
        .profiles
        .iter()
        .map(|p| {
            let mode = p.stt.mode.unwrap_or(stt.mode);
            let local = p.stt.provider.as_deref().unwrap_or(&stt.default);
            // 원격 ID 는 프로필 `stt.remote`, 없으면 기기 `stt.remote`(D-73 사용자 결정 3).
            let remote = p.stt.remote.as_deref().or(stt.remote.as_deref());
            let built = ProfileRoute {
                mode: p.stt.mode,
                provider: p.stt.provider.clone(),
                remote: p.stt.remote.clone(),
                route: stt.route_name_with(mode, remote, local),
            };
            (p.id.clone(), built)
        })
        .collect();
    SttRouteNames {
        default: stt.route_name(stt.mode, &stt.default),
        profiles,
    }
}

/// 원격 STT 제공자 하나를 만든다. 키 참조를 해석하지 못하면 키 없이 만들고 그 사유를 돌려준다.
fn build_remote_stt(
    config: &ConfigSet,
    secrets: &Secrets,
    name: &str,
) -> Result<(Arc<dyn SttProvider>, Option<KeyProblem>), AssemblyError> {
    let provider = config
        .config
        .stt
        .providers
        .get(name)
        .filter(|p| p.kind.is_remote())
        .ok_or_else(|| AssemblyError::UnknownRemoteStt(name.to_owned()))?;
    let (key, problem) = match provider
        .api_key
        .as_ref()
        .map(|r| secrets.resolve(r, stt_destination(provider)))
    {
        None => (None, None),
        Some(Ok(key)) => (Some(key), None),
        Some(Err(error)) => {
            tracing::warn!(provider = name, %error, "remote STT provider has no API key");
            let problem = KeyProblem {
                provider: name.to_owned(),
                error,
            };
            (None, Some(problem))
        }
    };
    let relay_token = is_relay_token(provider.api_key.as_ref());
    let stt =
        talkloft_llm::remote_stt_from_config_with_relay_token(name, provider, key, relay_token)
            .map_err(|source| AssemblyError::RemoteStt {
                provider: name.to_owned(),
                source,
            })?;
    Ok((stt, problem))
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
    let (key, problem) = match provider
        .api_key
        .as_ref()
        .map(|r| secrets.resolve(r, llm_destination(provider)))
    {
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
    let relay_token = is_relay_token(provider.api_key.as_ref());
    let provider =
        talkloft_llm::provider_from_config_with_relay_token(name, provider, key, relay_token)
            .map_err(|source| AssemblyError::LlmProvider {
                provider: name.to_owned(),
                source,
            })?;
    Ok((provider, problem))
}

#[cfg(test)]
mod tests {
    use talkloft_config::SecretRef;

    use super::*;

    /// 키 이름과 게이트웨이 주소의 조합마다 프록시를 쓰지 않는가(D-97). 루프백은 키와 상관없이 빼고, 사설망 `http` 는
    /// 키가 릴레이 토큰일 때만 뺀다. `https` 원격(사설망 IP 포함)과 공개망 `http` 는 프록시를 따른다.
    #[test]
    fn relay_token_gateways_skip_proxies_only_on_loopback_or_private_http() {
        let urls = [
            "http://100.64.0.1:8787/v1",
            "http://192.168.1.5/v1",
            "http://localhost:1/v1",
            "https://127.0.0.1/v1",
            "http://relay.example.com/v1",
            "https://100.64.0.1/v1",
            "https://relay.example.ts.net/v1",
        ];
        let relay_token = [true, true, true, true, false, false, false];
        let other = [false, false, true, true, false, false, false];
        for (key, expected) in [
            (Some(SecretRef::Keychain("relay-home".into())), relay_token),
            // 이름이 접두어뿐이어도 릴레이 토큰 이름이다(`binding::is_token_name`).
            (Some(SecretRef::Keychain("relay-".into())), relay_token),
            // 저장소가 이름의 대소문자를 가리지 않을 수 있어 견줄 때도 가리지 않는다(D-94 결정 5).
            (Some(SecretRef::Keychain("RELAY-x".into())), relay_token),
            (Some(SecretRef::Keychain("openai".into())), other),
            (Some(SecretRef::Env("relay-home".into())), other),
            (None, other),
        ] {
            for (url, skips) in urls.iter().zip(expected) {
                let relay = is_relay_token(key.as_ref());
                assert_eq!(
                    talkloft_llm::provider_skips_proxy(url, relay),
                    skips,
                    "{key:?} {url}"
                );
            }
        }
    }
}
