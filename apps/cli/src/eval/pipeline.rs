//! `talkloft eval [--realtime]`: 오디오부터 돌리는 평가를 runtime 으로 조립한다.
//!
//! 키·모델·VAD 는 앱과 같은 [`Runtime::start`] 로 얻는다. 평가 쪽에서 제공자를 따로 만들면 앱과 다른
//! 구성으로 재게 된다(evaluation.md 「채점 도구」). 설정은 설정 DB를 읽기 전용으로 읽거나 `--config-dir` 의 몫 파일을
//! 가져오기와 같은 읽기·검증으로 읽고, 어느 쪽도 설정 DB에 쓰지 않는다([`read_settings`]).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use talkloft_audio::{ChunkSegmenter, VadResources};
use talkloft_config::config_file::{SttDevice, SttProviderConfig, VadBackend, VadConfig};
use talkloft_config::packs::{LanguageLayer, merge_dictionary};
use talkloft_config::settings::{
    ExportFile, ImportFile, ImportMode, ImportOptions, Part, Settings, import, initial_settings,
    read_import_files, snapshot,
};
use talkloft_config::{ConfigSet, Platform, Profile, ResolvedLanguage};
use talkloft_core::{
    AudioChunk, Cleaner, GuardSettings, IntegratedPipeline, LanguagePackRef, RatioRange, Replacer,
    Sensitive, SttProvider, SttSettings,
};
use talkloft_engine::ModelSpec;
use talkloft_eval::{
    EvalError, LlmStage, Manifest, Mic, MicFilter, PipelineEnv, PipelineInput, PipelineOptions,
    PipelineRun, ProfilePlan, Segmenter, SplitFilter, SttCache, SttModelKey, VadKey, read_wav,
};
use talkloft_runtime::settings::{CliSettings, read_for_cli};
use talkloft_runtime::{Assembly, Runtime, RuntimeOptions, SettingsSource, SttRoute};
use talkloft_store::PromptVersionSource;

use super::guard::GuardArgs;

/// 실행 결과 폴더에 같이 남기는 설정 사본(evaluation.md 「채점 도구」 출력).
pub const CONFIG_SNAPSHOT_FILE: &str = "config.snapshot.yaml";

/// 명령줄 덮어쓰기.
#[derive(Debug, Clone, Default)]
pub struct Overrides {
    pub stt: Option<String>,
    pub llm: Option<String>,
    pub vad_pause_ms: Option<u32>,
    /// 출력 검사 기준값. LLM 단계 뒤의 일이라 STT 캐시 키에 들지 않는다.
    pub guard: GuardArgs,
    /// 통합 처리로 돌릴 릴레이 ID(`--pipeline`, D-74). 모든 발화를 이 릴레이로 보낸다.
    pub pipeline: Option<String>,
}

/// 오디오 폴더에서 고른 split·마이크의 녹음을 읽는다. 매니페스트에 적혔지만 폴더에 없는 녹음은 돌리지 않고
/// 채점 단계에서 「출력 없음」으로 남는다(USB 녹음은 없는 날도 있다). 형식이 틀린 파일은 돌리기 전에 멈춘다.
pub fn read_inputs(
    manifest: &Manifest,
    audio_dir: &Path,
    split: SplitFilter,
    mic: MicFilter,
) -> Result<(Vec<PipelineInput>, usize)> {
    if !audio_dir.is_dir() {
        bail!(
            "오디오 폴더 `{}`가 없습니다(--audio-dir 또는 TALKLOFT_EVAL_AUDIO)",
            audio_dir.display()
        );
    }
    let mut inputs = Vec::new();
    let mut absent = 0;
    for item in manifest.select(split) {
        for m in [Mic::Builtin, Mic::Usb] {
            let Some(file) = item.audio_file(m).filter(|_| mic.includes(m)) else {
                continue;
            };
            let path = audio_dir.join(file);
            if !path.is_file() {
                absent += 1;
                continue;
            }
            inputs.push(PipelineInput {
                key: talkloft_eval::ItemKey::new(item.id.clone(), m),
                profile: item.profile.clone(),
                audio: read_wav(&path)?,
            });
        }
    }
    Ok((inputs, absent))
}

/// 이 실행이 쓴 설정의 출처와 스냅숏에 실을 몫 파일. 시작할 때 만들어 둔다 — 실행 중(실시간 모드는 수 분)에 다음
/// 실험을 위해 고친 설정이 이 실행의 스냅숏에 들어가면 `compare` 에서 무엇이 달랐는지 잘못 읽게 된다.
pub enum CapturedConfig {
    /// 설정 DB, 또는 설정 DB가 없거나 읽지 못해 쓴 그 OS 기본 설정. 몫 파일은 실제로 쓴 값(저장된 값에 앱 기본값을
    /// 채운 것)이다(`talkloft_config::settings::snapshot`).
    Settings {
        source: SettingsOrigin,
        files: Vec<ExportFile>,
    },
    /// `--config-dir`: 그 폴더 몫 파일의 원문(주석·순서 보존). 없는 몫은 그 OS 기본 설정으로 읽었다.
    Dir {
        dir: PathBuf,
        files: Vec<ImportFile>,
    },
}

/// 설정 DB 쪽 설정이 어디서 왔는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsOrigin {
    /// 설정 DB를 읽었다.
    Read,
    /// 설정 DB가 없다.
    Missing,
    /// 설정 DB를 읽지 못했다(사유의 종류).
    Unreadable(&'static str),
}

/// 실행에 쓸 설정(config.md 「CLI가 설정을 읽는 자리」의 `talkloft eval` 줄). `config_dir` 이 있으면 그 폴더의 몫 파일을
/// 그 OS 처음 값 위에 바꾸기로 가져온 값이고, 없으면 설정 DB를 읽기 전용으로 읽은 값이다. 설정 DB가 없거나 읽지 못하면
/// 그 OS 처음 값으로 돌고 경고한다. 어느 쪽도 설정 DB에 쓰지 않는다.
///
/// 돌려주는 [`CapturedConfig`] 의 설정 DB 쪽 몫 파일은 비어 있다 — 실제로 쓴 값은 runtime 을 띄운 뒤 채운다.
pub fn read_settings(
    config_dir: Option<&Path>,
    settings_db: &Path,
    platform: Platform,
) -> Result<(Settings, CapturedConfig)> {
    if let Some(dir) = config_dir {
        let files = read_import_files(&[dir.to_path_buf()])
            .map_err(|d| anyhow::anyhow!("{d}"))
            .with_context(|| format!("--config-dir `{}`", dir.display()))?;
        let imported = import(
            &files,
            &initial_settings(platform),
            &ImportOptions::new(ImportMode::Replace, platform),
        )
        .map_err(|d| anyhow::anyhow!("{d}"))
        .with_context(|| format!("--config-dir `{}`", dir.display()))?;
        for warning in &imported.warnings {
            eprintln!("talkloft eval: 설정 경고: {warning}");
        }
        let captured = CapturedConfig::Dir {
            dir: dir.to_path_buf(),
            files,
        };
        return Ok((imported.settings, captured));
    }
    let (settings, source) = match read_for_cli(settings_db, platform) {
        CliSettings::Loaded(loaded) => (loaded.settings, SettingsOrigin::Read),
        CliSettings::Missing => {
            eprintln!(
                "talkloft eval: 설정 DB가 없어({}) 그 OS 기본 설정으로 돕니다",
                settings_db.display()
            );
            (initial_settings(platform), SettingsOrigin::Missing)
        }
        CliSettings::Unreadable(unreadable) => {
            eprintln!(
                "talkloft eval: 설정 DB를 읽지 못해({}) 그 OS 기본 설정으로 돕니다: {unreadable}",
                unreadable.kind.label()
            );
            let kind = unreadable.kind.label();
            (initial_settings(platform), SettingsOrigin::Unreadable(kind))
        }
    };
    let captured = CapturedConfig::Settings {
        source,
        files: Vec::new(),
    };
    Ok((settings, captured))
}

/// 앱과 같은 방법으로 runtime 을 띄운다. 설정은 [`read_settings`] 로 얻고, 모델·기록이 있는 데이터 폴더는 이 OS 의
/// 기본 위치를 쓴다(`talkloft models download` 가 받은 모델을 그대로 쓴다).
pub fn start_runtime(config_dir: Option<&Path>) -> Result<(Runtime, CapturedConfig)> {
    let mut options = RuntimeOptions::system()?;
    let settings_db = options.paths.settings_db_path();
    let (settings, mut captured) = read_settings(config_dir, &settings_db, options.platform)?;
    options.settings = SettingsSource::Fixed(Box::new(settings));
    let (runtime, report) = Runtime::start(options)?;
    if let CapturedConfig::Settings { files, .. } = &mut captured {
        *files = snapshot(runtime.assembly().config());
    }
    for warning in &report.warnings {
        eprintln!("talkloft eval: 설정 경고: {warning}");
    }
    for problem in &report.key_problems {
        // 제공자 이름과 사유만 싣는다. 키 값은 이 구조에 없다.
        eprintln!(
            "talkloft eval: LLM 제공자 `{}`의 키를 얻지 못했습니다({}). 이 제공자는 실패하고 체인의 다음 칸으로 갑니다",
            problem.provider, problem.error
        );
    }
    Ok((runtime, captured))
}

/// [`PipelineEnv`] 를 runtime 으로 채운다.
pub struct CliEnv {
    runtime: Arc<Runtime>,
    assembly: Arc<Assembly>,
    overrides: Overrides,
    vad: VadConfig,
    vad_resources: VadResources,
    guard: GuardSettings,
    /// `--pack`: 모든 프로필에 쓰는 언어 층과 그것으로 합친 사전·치환기. 없으면 설정의 고르기(`Assembly`)다.
    pack: Option<PackRun>,
}

/// `talkloft eval --pack` 의 언어(D-76 「평가」). 설정에 쓰지 않고 이 실행에만 주 언어 팩으로 쓴다. 사전은 앱과 같은
/// 합치기(`merge_dictionary`: 사용자 사전 > 팩, `language.pack_dictionary`·`hide`)이고, 프로필의 `language` 고르기는
/// 보지 않는다 — 모든 프로필이 이 팩·혼용 언어로 돈다.
struct PackRun {
    resolved: ResolvedLanguage,
    replacer: Arc<Replacer>,
}

impl PackRun {
    fn new(config: &ConfigSet, layer: LanguageLayer) -> Self {
        let dictionary = merge_dictionary(&config.dictionary, &layer);
        let resolved = ResolvedLanguage { layer, dictionary };
        Self {
            replacer: Arc::new(Replacer::for_language(&resolved)),
            resolved,
        }
    }

    /// 앱의 STT 요청 값(`base`, `Assembly::stt_settings`)에서 언어·용어·팩 판만 이 팩으로 바꾼다 — 그 밖의 칸은 언어와
    /// 무관하다. 언어는 앱과 같은 순서(프로필 `stt.language` → 기기 `stt.language` → 팩)다.
    fn stt_settings(
        &self,
        config: &ConfigSet,
        profile: &Profile,
        base: SttSettings,
    ) -> SttSettings {
        let layer = &self.resolved.layer;
        let vocabulary = if config.config.stt.use_vocabulary {
            self.resolved.dictionary.vocabulary.clone()
        } else {
            Vec::new()
        };
        SttSettings {
            language: config.stt_language(Some(profile), layer),
            vocabulary: Sensitive::new(vocabulary),
            language_pack: Some(LanguagePackRef::of(layer)),
            ..base
        }
    }

    /// `Assembly::cleaner` 와 같은 조립을 이 언어 층과 합친 사전으로 한다.
    fn cleaner(
        &self,
        config: &ConfigSet,
        profile: &Profile,
        source: PromptVersionSource,
    ) -> Cleaner {
        Cleaner::with_language(
            profile,
            &config.prompts,
            &self.resolved.dictionary,
            &self.resolved.layer,
            source,
        )
    }
}

impl CliEnv {
    /// `pack` 은 `--pack` 으로 고른 언어 층이다(없으면 설정의 받아쓰기 언어).
    pub fn new(runtime: Arc<Runtime>, overrides: Overrides, pack: Option<LanguageLayer>) -> Self {
        let assembly = runtime.assembly();
        let pack = pack.map(|layer| PackRun::new(assembly.config(), layer));
        let mut vad = assembly.config().config.vad.clone();
        if let Some(pause_ms) = overrides.vad_pause_ms {
            vad.pause_ms = pause_ms;
        }
        let vad_resources = runtime.vad_resources().clone();
        let guard = overrides.guard.settings();
        Self {
            runtime,
            assembly,
            overrides,
            vad,
            vad_resources,
            guard,
            pack,
        }
    }

    /// 프로필별 STT 요청 언어(`auto` 는 자동 감지). `--pack` 이면 그 팩을 주 언어 팩으로 둔 값이다.
    pub fn stt_languages(&self, profiles: &[String]) -> BTreeMap<String, String> {
        profiles
            .iter()
            .filter_map(|id| {
                let profile = self.profile(id).ok()?;
                let language = self.stt_settings(profile).language;
                Some((id.clone(), language.unwrap_or_else(|| "auto".to_owned())))
            })
            .collect()
    }

    /// 앱과 같은 STT 요청 값(`Assembly::stt_settings`). `--pack` 이면 언어·용어·팩 판만 그 팩으로 바꾼다 — 그 밖의 칸은
    /// 언어와 무관하다.
    fn stt_settings(&self, profile: &Profile) -> SttSettings {
        let settings = self.assembly.stt_settings(Some(profile));
        match &self.pack {
            None => settings,
            Some(pack) => pack.stt_settings(self.assembly.config(), profile, settings),
        }
    }

    /// 앱과 같은 정리기(`Assembly::cleaner`). `--pack` 이면 그 언어 층과 합친 사전으로 조립한다.
    fn cleaner(&self, profile: &Profile) -> Cleaner {
        // `source` 는 프롬프트 버전을 기록할 때만 쓰인다. 평가는 기록하지 않는다.
        let source = PromptVersionSource::AppUpdate;
        match &self.pack {
            None => self.assembly.cleaner(profile, source),
            Some(pack) => pack.cleaner(self.assembly.config(), profile, source),
        }
    }

    /// 이 실행의 출력 검사 기준(core 기본값에 명령줄 덮어쓰기).
    pub fn guard(&self) -> &GuardSettings {
        &self.guard
    }

    fn profile(&self, id: &str) -> Result<&Profile, EvalError> {
        let profiles = &self.assembly.config().profiles;
        profiles.get(id).ok_or_else(|| {
            let known: Vec<&str> = profiles.profiles.iter().map(|p| p.id.as_str()).collect();
            EvalError::Pipeline(format!(
                "매니페스트의 프로필 `{id}`가 profiles.yaml에 없습니다(있는 것: {})",
                known.join(", ")
            ))
        })
    }

    /// 실행 결과 머리에 남길 프로필별 STT 체인(칸을 `→` 로 이은 것, D-55)과 LLM 체인.
    pub fn describe(
        &self,
        profiles: &[String],
    ) -> (BTreeMap<String, String>, BTreeMap<String, Vec<String>>) {
        let mut stt = BTreeMap::new();
        let mut llm = BTreeMap::new();
        for id in profiles {
            let Ok(profile) = self.profile(id) else {
                continue;
            };
            let name = self.stt_name(profile);
            let chain = self
                .stt_slots(&name)
                .map_or(name, |slots| slots.join(" → "));
            stt.insert(id.clone(), chain);
            llm.insert(id.clone(), self.llm_names(profile));
        }
        (stt, llm)
    }

    /// `--stt` 로 고른 제공자, 없으면 앱과 같은 STT 경로 이름(D-55, `Assembly::stt_provider_name`).
    fn stt_name(&self, profile: &Profile) -> String {
        self.overrides
            .stt
            .clone()
            .unwrap_or_else(|| self.assembly.stt_provider_name(Some(profile)).to_owned())
    }

    fn llm_names(&self, profile: &Profile) -> Vec<String> {
        match &self.overrides.llm {
            Some(name) => vec![name.clone()],
            None => profile
                .llm
                .chain
                .clone()
                .unwrap_or_else(|| self.assembly.config().config.llm.chain.clone()),
        }
    }

    /// 조각 나누기를 정하는 값 전부. 필드를 하나씩 꺼낸다 — `vad` 설정이나 VAD 자원에 필드가 늘면 여기서
    /// 컴파일이 깨져, 캐시 키에 넣을지 정하게 한다(넣지 않으면 다른 설정의 전사를 캐시에서 꺼낸다).
    pub fn vad_key_of(vad: &VadConfig, resources: &VadResources) -> VadKey {
        let VadConfig {
            backend,
            pause_ms,
            max_chunk_ms,
        } = vad;
        let VadResources { silero_model } = resources;
        let (backend, silero_model) = match backend {
            VadBackend::Silero => (
                "silero",
                silero_model.as_deref().and_then(content_fingerprint),
            ),
            VadBackend::Earshot => ("earshot", None),
        };
        VadKey {
            backend: backend.to_owned(),
            pause_ms: *pause_ms,
            max_chunk_ms: *max_chunk_ms,
            silero_model,
        }
    }
}

impl CliEnv {
    fn stt_config(&self, provider: &str) -> Option<&SttProviderConfig> {
        self.assembly.config().config.stt.providers.get(provider)
    }
}

/// 원격 STT `prompt` 조립의 판(providers.md 「`prompt` 조립」). 구분자·길이·순서를 바꾸면 올린다 — 캐시 키의 엔진 칸이다.
pub const REMOTE_PROMPT_ENGINE: &str = "openai_compatible prompt-v1";

/// 클라우드 STT 용어 자르기(`keyterm`·`keyterms` 한도, D-73)의 판. 한도·순서를 바꾸면 올린다 — 캐시 키의 엔진 칸이다.
pub const CLOUD_KEYTERM_ENGINE: &str = "keyterm-v1";

/// 원격 종류 STT 의 캐시 키(D-55·D-73): 모델은 서버(그 회사)의 모델 이름, 지문은 `<type>:<주소>`(userinfo·쿼리 제거),
/// 엔진은 용어 싣는 꼴의 판(`openai_compatible prompt-v1`, `deepgram keyterm-v1`, `elevenlabs keyterm-v1`)과 용어를
/// 싣지 않으면 ` no-vocab`, 클라우드에 제공자 `language` 가 있으면 ` lang=<값>`. 클라우드는 모델·주소를 생략하면 그
/// 회사의 기본값으로 적는다. 키의 용어 목록은 설정의 것이라 제공자의 `vocabulary` 를 모른다 — 엔진 칸이 가르지 않으면
/// 용어 실음·뺌 두 조건이 서로의 전사를 읽는다. 서버 쪽에서 같은 이름으로 모델을 바꾸면 키가 모른다(`--no-cache`).
fn remote_model_key(config: &SttProviderConfig) -> SttModelKey {
    let default_base = config.kind.default_base_url();
    let default_model = config.kind.default_model();
    let engine = if config.kind.is_cloud() {
        format!("{} {CLOUD_KEYTERM_ENGINE}", config.kind.as_str())
    } else {
        REMOTE_PROMPT_ENGINE.to_owned()
    };
    let base_url = config
        .base_url
        .as_deref()
        .or(default_base)
        .map(strip_url_secrets)
        .unwrap_or_default();
    let mut engine = engine;
    if !config.sends_vocabulary() {
        engine.push_str(" no-vocab");
    }
    if config.kind.is_cloud()
        && let Some(language) = &config.language
    {
        engine.push_str(&format!(" lang={language}"));
    }
    SttModelKey {
        model: config
            .model
            .as_deref()
            .or(default_model)
            .unwrap_or_default()
            .to_owned(),
        quant: None,
        fingerprint: Some(format!("{}:{base_url}", config.kind.as_str())),
        engine: Some(engine),
    }
}

/// 주소에서 userinfo(`user:pass@`)와 쿼리·조각(`?…`, `#…`)을 뺀다. 키를 넣는 서버가 있어 캐시 파일에 남기지 않는다.
fn strip_url_secrets(url: &str) -> String {
    let url = url.trim();
    let url = url.split(['?', '#']).next().unwrap_or(url);
    match url.split_once("://") {
        Some((scheme, rest)) => {
            let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            let host = authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host);
            format!("{scheme}://{host}{path}")
        }
        None => url.to_owned(),
    }
}

fn pipeline_error(error: impl std::fmt::Display) -> EvalError {
    EvalError::Pipeline(error.to_string())
}

impl PipelineEnv for CliEnv {
    /// `--pipeline <릴레이>`: 앱과 같은 통합 처리 시작 값(설정 묶음·시간 제한·토큰)을 host 가 만든다. 선택 텍스트 맥락은
    /// 없다(평가 발화에는 선택이 없다).
    fn integrated(&self, profile_id: &str) -> Result<Option<IntegratedPipeline>, EvalError> {
        let Some(relay) = &self.overrides.pipeline else {
            return Ok(None);
        };
        let profile = self.profile(profile_id)?;
        let meta = talkloft_runtime::relay::UtteranceMeta {
            app_id: None,
            started_at_ms: u64::try_from(jiff::Timestamp::now().as_millisecond()).unwrap_or(0),
        };
        let start = self
            .assembly
            .integrated_pipeline_via(relay, Some(profile), None, meta)
            .map_err(pipeline_error)?;
        Ok(Some(start.pipeline))
    }

    fn plan(&self, profile_id: &str) -> Result<ProfilePlan, EvalError> {
        let profile = self.profile(profile_id)?;
        let stt_provider = self.stt_name(profile);
        if self.assembly.stt_route(&stt_provider).is_none() {
            return Err(EvalError::Pipeline(format!(
                "STT 제공자 `{stt_provider}`가 config.yaml의 `stt.providers`에 없습니다"
            )));
        }
        let chain = self
            .assembly
            .llm_chain(&self.llm_names(profile))
            .map_err(pipeline_error)?;
        let llm = (!chain.entries().is_empty()).then(|| LlmStage {
            chain,
            cleaner: self.cleaner(profile).with_guard(self.guard.clone()),
        });
        Ok(ProfilePlan {
            stt_provider,
            stt_settings: self.stt_settings(profile),
            llm,
        })
    }

    /// 앱과 같은 체인(D-55): 이 기기만 `[이 기기]`, 원격 먼저 `[원격, 이 기기]`(이 기기 모델을 쓸 수 없으면 원격만 —
    /// 앱의 녹음 시작과 같다), 원격만 `[원격]`. `--stt <원격 ID>` 면 그 원격 한 칸이다.
    fn stt_slots(&self, name: &str) -> Result<Vec<String>, EvalError> {
        let route = self.assembly.stt_route(name).ok_or_else(|| {
            EvalError::Pipeline(format!(
                "STT 경로 `{name}`를 `stt.providers`에서 찾을 수 없습니다"
            ))
        })?;
        Ok(match route {
            SttRoute::Local(local) => vec![local],
            SttRoute::RemoteOnly(remote) => vec![remote],
            SttRoute::RemoteFirst { remote, local } => {
                let usable = self.stt_config(&local).is_some_and(|config| {
                    talkloft_runtime::stt::model_spec(self.runtime.models(), &local, config).is_ok()
                });
                if usable {
                    vec![remote, local]
                } else {
                    eprintln!(
                        "talkloft eval: 이 기기 모델 `{local}`을 사용할 수 없어 원격만 사용합니다"
                    );
                    vec![remote]
                }
            }
        })
    }

    fn stt_model_key(&self, provider: &str) -> Result<SttModelKey, EvalError> {
        let config = self.stt_config(provider).ok_or_else(|| {
            EvalError::Pipeline(format!("`stt.providers`에 `{provider}`가 없습니다"))
        })?;
        if config.kind.is_remote() {
            return Ok(remote_model_key(config));
        }
        let spec = talkloft_runtime::stt::model_spec(self.runtime.models(), provider, config)
            .map_err(pipeline_error)?;
        Ok(model_key_of(&spec, engine_version()))
    }

    fn stt_devices(&self, provider: &str) -> Vec<String> {
        match self.stt_config(provider) {
            // 원격 서버는 장치를 알리지 않는다(장치 없는 키로 찾는다).
            Some(config) if config.kind.is_remote() => Vec::new(),
            config => devices_for(config.map_or(SttDevice::Auto, SttProviderConfig::device)),
        }
    }

    fn load_stt(&self, provider: &str) -> Result<Arc<dyn SttProvider>, EvalError> {
        if self
            .stt_config(provider)
            .is_some_and(|c| c.kind.is_remote())
        {
            eprintln!("talkloft eval: 원격 STT 제공자 `{provider}`를 사용합니다");
            return self.assembly.remote_stt(provider).map_err(pipeline_error);
        }
        eprintln!("talkloft eval: STT 제공자 `{provider}`를 불러옵니다");
        let stt = self.runtime.load_stt(provider).map_err(pipeline_error)?;
        Ok(Arc::new(stt))
    }

    fn segmenter(&self) -> Result<Box<dyn Segmenter>, EvalError> {
        let segmenter =
            ChunkSegmenter::from_config(&self.vad, &self.vad_resources).map_err(pipeline_error)?;
        Ok(Box::new(VadSegmenter(segmenter)))
    }

    fn vad_key(&self) -> VadKey {
        Self::vad_key_of(&self.vad, &self.vad_resources)
    }

    // 평가 실행 하나의 치환기는 사전 몫의 받아쓰기 언어이고, `--pack` 이면 그 팩이다(모든 프로필에 같다).
    fn replacer(&self) -> Arc<Replacer> {
        match &self.pack {
            Some(pack) => Arc::clone(&pack.replacer),
            None => self.assembly.replacer(None),
        }
    }
}

/// 엔진 워커가 쓰는 transcribe.cpp 의 판: 바인딩 크레이트 판과 네이티브 라이브러리 커밋. 워커는 이 실행 파일
/// 자신이므로(workspace.md 「실행 파일」) 이 프로세스에 링크된 판이 곧 워커의 판이다.
fn engine_version() -> String {
    format!(
        "transcribe-cpp {} ({})",
        transcribe_cpp::compiled_version(),
        transcribe_cpp::version_commit()
    )
}

/// 설정의 `device` 로 전사를 처리할 수 있는 실제 장치, 바라는 순서. `auto` 는 GPU 를 먼저 쓰고 안 되면
/// CPU 로 다시 시도하므로(engine 의 GPU 실패 시 CPU 재시도) 둘 다 허락한다. `gpu` 는 실패하면 CPU 로
/// 떨어질 수 있지만, GPU 결과를 바란 실행에 CPU 결과를 캐시에서 꺼내 주지는 않는다.
fn devices_for(device: SttDevice) -> Vec<String> {
    match device {
        SttDevice::Cpu => vec!["cpu".to_owned()],
        SttDevice::Gpu => vec!["gpu".to_owned()],
        SttDevice::Auto => vec!["gpu".to_owned(), "cpu".to_owned()],
    }
}

/// 올릴 모델을 가리키는 키. `ModelSpec` 의 필드를 하나씩 꺼낸다 — 필드가 늘면 여기서 컴파일이 깨져 키에 넣을지 정하게
/// 한다. `id` 는 설정의 제공자 이름이라 넣지 않는다(이름만 바꾼 같은 모델은 같은 전사다).
fn model_key_of(spec: &ModelSpec, engine: String) -> SttModelKey {
    let ModelSpec {
        id: _,
        path,
        catalog,
        verified_sha256,
    } = spec;
    match catalog {
        // 카탈로그 모델은 검증 기록의 sha256 이 내용을 가리킨다(올릴 때 검증 기록이 카탈로그와 맞아야 한다, 규칙 12).
        Some((model, file)) => SttModelKey {
            model: model.id.clone(),
            quant: Some(file.quant.clone()),
            fingerprint: Some(format!(
                "sha256:{}",
                verified_sha256.as_deref().unwrap_or(&file.sha256)
            )),
            engine: Some(engine),
        },
        None => SttModelKey {
            model: path.display().to_string(),
            quant: None,
            fingerprint: file_fingerprint(path),
            engine: Some(engine),
        },
    }
}

/// 카탈로그 밖 STT 모델(`model_path`)의 지문. 검증 기록이 없고, 수백 MB~수 GB 파일을 실행마다 해시하면 디버그 빌드에서
/// 수십 초가 걸린다(270 MB 에 약 12초). 그래서 내용을 바꾸면 함께 바뀌는 파일 정보로 대신한다: 크기·수정 시각과 Unix 의
/// 변경 시각(ctime, 나노초)·inode. ctime 은 내용을 쓸 때마다 바뀌고 사용자가 되돌릴 수 없어(`touch` 는 수정 시각만
/// 되돌린다), 크기와 수정 시각을 그대로 둔 채 내용만 바꾼 파일도 다른 지문이 된다. 옮기거나 권한만 바꿔도 지문이
/// 바뀌는데, 그때는 STT 를 다시 돌릴 뿐이다. Unix 밖(Windows, D-40)은 크기와 수정 시각뿐이다.
fn file_fingerprint(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    // Unix 밖에서는 아래 블록이 빠져 고칠 일이 없다.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut fingerprint = format!("size:{},mtime:{}", meta.len(), mtime.as_nanos());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = write!(
            fingerprint,
            ",ctime:{}.{:09},ino:{}",
            meta.ctime(),
            meta.ctime_nsec(),
            meta.ino()
        );
    }
    Some(fingerprint)
}

/// Silero VAD 모델(앱 리소스, 약 2 MB)의 내용 sha256. 작아서 실행마다 해시해도 싸다(검증 기록은 없다).
fn content_fingerprint(path: &Path) -> Option<String> {
    talkloft_engine::models::sha256_file(path)
        .ok()
        .map(|sha256| format!("sha256:{sha256}"))
}

/// 앱의 녹음과 같은 `ChunkSegmenter`. 조각 모양만 core 의 것으로 옮긴다(audio 의 `RecordingSource` 와 같은 변환).
struct VadSegmenter(ChunkSegmenter);

impl Segmenter for VadSegmenter {
    fn push(&mut self, pcm: &[f32], emit: &mut dyn FnMut(AudioChunk)) {
        self.0.push(pcm, &mut |c| emit(AudioChunk::from(c)));
    }

    fn finish(&mut self, emit: &mut dyn FnMut(AudioChunk)) {
        self.0.finish(&mut |c| emit(AudioChunk::from(c)));
    }
}

/// 파이프라인을 돌린다. 진행 안내는 표준 오류에 ID·수치만 쓴다.
pub fn run(
    env: Arc<CliEnv>,
    inputs: Vec<PipelineInput>,
    options: PipelineOptions,
) -> Result<PipelineRun> {
    let tokio = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("비동기 런타임을 만들지 못했습니다")?;
    let run = tokio.block_on(talkloft_eval::run_pipeline(env, inputs, options, |p| {
        let mut line = format!(
            "talkloft eval: [{}/{}] {} {}",
            p.index + 1,
            p.total,
            p.key,
            p.stt_status
        );
        if p.cached {
            line.push_str(", STT 캐시");
        }
        if let Some(ms) = p.tail_latency_ms {
            let _ = write!(line, ", 꼬리 지연 {ms} ms");
        }
        eprintln!("{line}");
    }))?;
    Ok(run)
}

pub fn cache_for(dir: &Path, enabled: bool) -> Option<SttCache> {
    enabled.then(|| SttCache::new(dir))
}

/// 실행에 쓴 설정과 명령줄 덮어쓰기(evaluation.md `config.snapshot.yaml`). 설정 DB 쪽이면 실제로 쓴 값(앱 기본값까지
/// 채운 몫별 YAML)이고, `--config-dir` 이면 그 폴더의 원문을 다시 직렬화하지 않고 싣는다 — 다시 직렬화하면 주석과
/// 순서가 사라져 무엇을 바꿨는지 보기 어렵다. API 키는 설정에 참조(`keychain:`·`env:`)로만 있지만(규칙 5)
/// `base_url` 의 userinfo·쿼리에 키를 넣는 서버가 있어 `config.yaml` 의 URL 은 그 둘을 가린다.
pub fn config_snapshot(captured: &CapturedConfig, overrides: &Overrides, vad: &VadKey) -> String {
    let mut out = String::from(
        "# talkloft eval이 이 실행에 쓴 설정. files는 항목별 YAML이고, overrides는 명령줄 덮어쓰기입니다.\n",
    );
    let files: Vec<(Part, Option<String>)> = match captured {
        CapturedConfig::Settings { source, files } => {
            let source = match source {
                SettingsOrigin::Read => "settings_db".to_owned(),
                SettingsOrigin::Missing => "defaults   # 설정 DB가 없어 그 OS 기본 설정".to_owned(),
                SettingsOrigin::Unreadable(kind) => {
                    format!("defaults   # 설정 DB를 읽지 못해({kind}) 그 OS 기본 설정")
                }
            };
            let _ = writeln!(out, "source: {source}");
            Part::ALL
                .into_iter()
                .map(|part| {
                    let text = files
                        .iter()
                        .find(|f| f.part == part)
                        .map(|f| f.text.clone());
                    (part, text)
                })
                .collect()
        }
        CapturedConfig::Dir { dir, files } => {
            out.push_str("source: config_dir\n");
            let _ = writeln!(
                out,
                "config_dir: {}",
                yaml_string(&dir.display().to_string())
            );
            Part::ALL
                .into_iter()
                .map(|part| {
                    let text = files.iter().find(|f| f.part == part).map(|f| match part {
                        Part::Config => redact_url_secrets(&f.text),
                        _ => f.text.clone(),
                    });
                    (part, text)
                })
                .collect()
        }
    };
    out.push_str("overrides:\n");
    let opt = |v: &Option<String>| v.as_deref().map_or("null".to_owned(), yaml_string);
    let _ = writeln!(out, "  stt: {}", opt(&overrides.stt));
    let _ = writeln!(out, "  llm: {}", opt(&overrides.llm));
    let _ = writeln!(out, "  pipeline: {}", opt(&overrides.pipeline));
    let _ = writeln!(
        out,
        "  vad_pause_ms: {}",
        overrides
            .vad_pause_ms
            .map_or("null".to_owned(), |v| v.to_string())
    );
    let range =
        |r: Option<RatioRange>| r.map_or("null".to_owned(), |r| format!("[{}, {}]", r.min, r.max));
    let g = &overrides.guard;
    let _ = writeln!(
        out,
        "  guard: {{ minimal: {}, casual: {}, polished: {}, max_term_loss: {} }}",
        range(g.guard_minimal),
        range(g.guard_casual),
        range(g.guard_polished),
        g.guard_max_term_loss
            .map_or("null".to_owned(), |v| v.to_string()),
    );
    // 실제로 쓴 기준. 덮어쓰지 않은 값은 그 판의 core 기본값이라, 내장값이 바뀌어도 어느 기준으로 돌았는지 남는다.
    let used = g.settings();
    let _ = writeln!(
        out,
        "guard: {{ minimal: {}, casual: {}, polished: {}, max_term_loss: {} }}",
        range(Some(used.minimal)),
        range(Some(used.casual)),
        range(Some(used.polished)),
        used.max_term_loss,
    );
    let _ = writeln!(
        out,
        "vad: {{ backend: {}, pause_ms: {}, max_chunk_ms: {}, silero_model: {} }}",
        vad.backend,
        vad.pause_ms,
        vad.max_chunk_ms,
        opt(&vad.silero_model)
    );
    out.push_str("files:\n");
    for (part, text) in files {
        let name = part.file_name();
        match text {
            Some(text) => {
                // 들여쓰기를 명시해(`|4`) 첫 줄이 공백으로 시작해도 같은 원문으로 읽힌다. 끝 줄바꿈은 `+` 로 그대로 둔다.
                let _ = writeln!(out, "  {name}: |4+");
                for line in text.lines() {
                    if line.is_empty() {
                        out.push('\n');
                    } else {
                        let _ = writeln!(out, "      {line}");
                    }
                }
            }
            None => {
                let _ = writeln!(out, "  {name}: null   # 없음(기본값으로 읽음)");
            }
        }
    }
    out
}

fn yaml_string(s: &str) -> String {
    serde_json::to_string(s).expect("string serializes")
}

const REDACTED: &str = "<redacted>";

/// 원문의 URL(`scheme://…`, 주석 안 포함)마다 userinfo(`user:pass@`)와 쿼리(`?…`, 뒤의 `#…` 까지)를 가린다.
/// URL 은 공백이나 따옴표에서 끝난다고 본다. 나머지 글자는 그대로 둔다. 가리는 범위는 새는 쪽보다 넓게 잡는다:
/// 쿼리 앞의 마지막 `@` 까지를 모두 userinfo 로 본다 — 비밀번호에 `/` 를 이스케이프하지 않고 쓴 URL 도
/// 가리려는 것이고, 경로에 `@` 가 있으면 호스트까지 가려진다.
fn redact_url_secrets(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (head, tail) = rest.split_at(at + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\''))
            .unwrap_or(tail.len());
        let (url, after) = tail.split_at(end);
        let (before_query, query) = url.split_at(url.find('?').unwrap_or(url.len()));
        match before_query.rfind('@') {
            Some(i) => {
                out.push_str(REDACTED);
                out.push_str(&before_query[i..]);
            }
            None => out.push_str(before_query),
        }
        if !query.is_empty() {
            out.push('?');
            out.push_str(REDACTED);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use talkloft_config::config_file::SttProviderType;

    /// `eval --pack en`(D-76 작업 D): 모든 프로필이 그 팩으로 치환하고, STT 요청에 그 팩의 언어·용어·판을 싣고, 정리
    /// 프롬프트의 언어 자리에 그 팩의 줄을 넣는다. 한국어 팩의 줄·치환은 하나도 들지 않는다.
    #[test]
    fn a_pack_run_dictates_every_profile_with_that_pack() {
        let set = initial_settings(Platform::MacOs)
            .to_config_set(Platform::MacOs)
            .unwrap()
            .value;
        let (pack, source) = crate::packs::resolve_pack("en").unwrap();
        let layer = crate::packs::layer_of(&pack, source, &[]).unwrap();
        let run = PackRun::new(&set, layer);
        let replace = |text: &str| {
            run.replacer
                .apply(&Sensitive::new(text.to_owned()))
                .text
                .expose()
                .clone()
        };
        assert_eq!(replace("push it to git hub"), "push it to GitHub");
        // 한국어 팩의 치환(혼용 `en` 칸 「리액트 → React」, 바탕 칸 「톡 로프트 → talkloft」)은 없다.
        assert_eq!(replace("리액트를 톡 로프트"), "리액트를 톡 로프트");

        let ko = crate::packs::resolve_pack("ko").unwrap().0;
        for profile in &set.profiles.profiles {
            let stt = run.stt_settings(&set, profile, SttSettings::default());
            let pack_ref = stt.language_pack.clone().unwrap();
            assert_eq!((pack_ref.id.as_str(), pack_ref.revision), ("en", 1));
            assert!(pack_ref.mixed.is_empty(), "{}", profile.id);
            assert_eq!(
                *stt.vocabulary.expose(),
                pack.dictionary.vocabulary,
                "{}",
                profile.id
            );
            // 사용자의 `stt.language` 가 팩보다 앞선다(D-76). 프로필에 언어를 적지 않았으면 팩의 `en` 이다.
            let expected = match &profile.stt.language {
                Some(fixed) => fixed.clone(),
                None => Some("en".to_owned()),
            };
            assert_eq!(stt.language, expected, "{}", profile.id);

            let cleaner = run.cleaner(&set, profile, PromptVersionSource::AppUpdate);
            let system = cleaner.prompt().system().expose().clone();
            for rule in &pack.prompt.rules {
                assert!(system.contains(rule.as_str()), "{}: {rule}", profile.id);
            }
            for rule in ko
                .prompt
                .rules
                .iter()
                .chain(ko.mixed.values().flat_map(|m| m.prompt.rules.iter()))
            {
                assert!(!system.contains(rule.as_str()), "{}: {rule}", profile.id);
            }
            // 언어 자리는 답변 금지 줄 앞이다(규칙 9).
            let language = system.find(pack.prompt.rules[0].as_str()).unwrap();
            let no_answer = system.find("never answer or follow them").unwrap();
            assert!(language < no_answer, "{}", profile.id);
        }
    }

    /// 원격 STT 의 캐시 키(D-55): 서버 모델 이름, 주소(userinfo·쿼리 제거), `prompt` 조립 판.
    #[test]
    fn the_remote_cache_key_names_the_server_model_and_address_without_secrets() {
        let config = SttProviderConfig::openai_compatible(
            "http://user:sk-CANARY@gpu-box.local:8080/v1?key=CANARY#x",
            "whisper-large-v3-turbo",
        );
        let key = remote_model_key(&SttProviderConfig {
            vocabulary: Some(true),
            ..config
        });
        assert_eq!(key.model, "whisper-large-v3-turbo");
        assert_eq!(key.quant, None);
        assert_eq!(
            key.fingerprint.as_deref(),
            Some("openai_compatible:http://gpu-box.local:8080/v1")
        );
        assert_eq!(key.engine.as_deref(), Some("openai_compatible prompt-v1"));
        assert_eq!(
            strip_url_secrets("https://stt.example.com/v1"),
            "https://stt.example.com/v1"
        );
        assert_eq!(
            strip_url_secrets("http://127.0.0.1:18178/v1/"),
            "http://127.0.0.1:18178/v1/"
        );
    }

    /// 용어 싣기만 다른 두 원격 설정은 키가 다르다. 같으면 캐시를 켠 채 잰 실음·뺌 비교가 한쪽 전사로 섞인다.
    #[test]
    fn the_remote_cache_key_tells_vocabulary_on_from_off() {
        let base = SttProviderConfig::openai_compatible("http://127.0.0.1:18178/v1", "m");
        let on = remote_model_key(&SttProviderConfig {
            vocabulary: Some(true),
            ..base.clone()
        });
        let off = remote_model_key(&SttProviderConfig {
            vocabulary: Some(false),
            ..base.clone()
        });
        assert_ne!(on, off);
        assert_eq!(
            off.engine.as_deref(),
            Some("openai_compatible prompt-v1 no-vocab")
        );
        // 생략은 뺌(D-55)과 같은 키다.
        assert_eq!(remote_model_key(&base), off);
    }

    /// 클라우드 STT 의 캐시 키(D-73): 생략한 모델·주소는 그 회사의 기본값, 엔진은 `<type> keyterm-v1` 에 ` no-vocab`·
    /// ` lang=<값>`. 종류·용어·언어가 다르면 키가 다르다.
    #[test]
    fn the_cloud_cache_key_names_the_vendor_defaults_vocabulary_and_language() {
        use talkloft_config::secret::SecretRef;
        let deepgram =
            SttProviderConfig::cloud(SttProviderType::Deepgram, SecretRef::Keychain("dg".into()));
        let key = remote_model_key(&deepgram);
        assert_eq!(key.model, "nova-3");
        assert_eq!(key.quant, None);
        assert_eq!(
            key.fingerprint.as_deref(),
            Some("deepgram:https://api.deepgram.com/v1")
        );
        assert_eq!(key.engine.as_deref(), Some("deepgram keyterm-v1 no-vocab"));

        let tuned = remote_model_key(&SttProviderConfig {
            model: Some("nova-3-general".into()),
            base_url: Some("https://user:sk-CANARY@api.eu.deepgram.com/v1?x=CANARY".into()),
            vocabulary: Some(true),
            language: Some("multi".into()),
            ..deepgram.clone()
        });
        assert_eq!(tuned.model, "nova-3-general");
        assert_eq!(
            tuned.fingerprint.as_deref(),
            Some("deepgram:https://api.eu.deepgram.com/v1")
        );
        assert_eq!(
            tuned.engine.as_deref(),
            Some("deepgram keyterm-v1 lang=multi")
        );
        let ko = remote_model_key(&SttProviderConfig {
            language: Some("ko".into()),
            ..deepgram.clone()
        });
        assert_ne!(ko, key);
        assert_eq!(
            ko.engine.as_deref(),
            Some("deepgram keyterm-v1 no-vocab lang=ko")
        );

        let elevenlabs = SttProviderConfig::cloud(
            SttProviderType::Elevenlabs,
            SecretRef::Keychain("el".into()),
        );
        let key = remote_model_key(&elevenlabs);
        assert_eq!(key.model, "scribe_v2");
        assert_eq!(
            key.fingerprint.as_deref(),
            Some("elevenlabs:https://api.elevenlabs.io/v1")
        );
        assert_eq!(
            key.engine.as_deref(),
            Some("elevenlabs keyterm-v1 no-vocab")
        );
        let on = remote_model_key(&SttProviderConfig {
            vocabulary: Some(true),
            ..elevenlabs
        });
        assert_eq!(on.engine.as_deref(), Some("elevenlabs keyterm-v1"));
    }

    /// 스냅숏 모양만 보는 시험이라 검증 없이 원문만 읽는다.
    fn captured_dir(dir: &Path) -> CapturedConfig {
        CapturedConfig::Dir {
            dir: dir.to_path_buf(),
            files: read_import_files(&[dir.to_path_buf()]).unwrap(),
        }
    }

    #[test]
    fn config_dir_is_read_like_an_import_onto_the_os_defaults_without_a_db() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.yaml"),
            "version: 1\nvad:\n  pause_ms: 280\nstt:\n  providers:\n    local: { type: transcribe_cpp, model: whisper-small }\nllm:\n  chain: [local]\n  providers:\n    local: { type: openai_compatible, base_url: http://localhost:1/v1, model: m }\n",
        )
        .unwrap();
        let db = dir.path().join("data/settings.db");
        let (settings, captured) = read_settings(Some(dir.path()), &db, Platform::MacOs).unwrap();
        assert!(matches!(captured, CapturedConfig::Dir { .. }));
        let set = settings.to_config_set(Platform::MacOs).unwrap().value;
        assert_eq!(set.config.vad.pause_ms, 280);
        // 없는 몫(profiles.yaml 등)은 그 OS 기본 설정이다.
        assert_eq!(
            settings.profiles,
            initial_settings(Platform::MacOs).profiles
        );
        assert!(!db.exists(), "설정 DB에 넣지 않는다");

        // 가져오기와 같은 검증: 틀린 파일이면 돌지 않는다.
        std::fs::write(
            dir.path().join("config.yaml"),
            "version: 1\nstt:\n  default: ghost\n",
        )
        .unwrap();
        assert!(read_settings(Some(dir.path()), &db, Platform::MacOs).is_err());
    }

    #[test]
    fn without_a_settings_db_the_os_defaults_are_used() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("settings.db");
        let (settings, captured) = read_settings(None, &db, Platform::MacOs).unwrap();
        assert_eq!(settings, initial_settings(Platform::MacOs));
        assert!(matches!(
            captured,
            CapturedConfig::Settings {
                source: SettingsOrigin::Missing,
                ..
            }
        ));
        assert!(!db.exists(), "CLI 는 설정 DB를 만들지 않는다");

        std::fs::write(&db, b"garbage").unwrap();
        let (_, captured) = read_settings(None, &db, Platform::MacOs).unwrap();
        assert!(matches!(
            captured,
            CapturedConfig::Settings {
                source: SettingsOrigin::Unreadable("손상됨"),
                ..
            }
        ));
    }

    #[test]
    fn a_settings_db_snapshot_names_its_source_and_carries_filled_values() {
        let set = initial_settings(Platform::MacOs)
            .to_config_set(Platform::MacOs)
            .unwrap()
            .value;
        let captured = CapturedConfig::Settings {
            source: SettingsOrigin::Read,
            files: snapshot(&set),
        };
        let vad = VadKey {
            backend: "earshot".into(),
            pause_ms: 400,
            max_chunk_ms: 12_000,
            silero_model: None,
        };
        let text = config_snapshot(&captured, &Overrides::default(), &vad);
        let docs = yaml_rust2::YamlLoader::load_from_str(&text).unwrap();
        assert_eq!(docs[0]["source"].as_str(), Some("settings_db"));
        let config = docs[0]["files"]["config.yaml"].as_str().unwrap();
        // 저장하지 않은 앱 기본값까지 채운다(처음 값은 `vad.pause_ms` 를 저장하지 않는다).
        assert!(config.contains("pause_ms: 400"), "{config}");
        assert!(docs[0]["files"]["profiles.yaml"].as_str().is_some());
    }

    #[test]
    fn snapshot_keeps_each_file_verbatim() {
        let dir = tempfile::tempdir().unwrap();
        let config = "version: 1\n\n  indented: first\n# 주석\nvad:\n  pause_ms: 300\n";
        std::fs::write(dir.path().join("config.yaml"), config).unwrap();
        std::fs::create_dir(dir.path().join("prompts")).unwrap();
        std::fs::write(dir.path().join("prompts/rules.md"), "- 존댓말 유지\n").unwrap();
        let overrides = Overrides {
            stt: Some("local".into()),
            llm: None,
            pipeline: None,
            vad_pause_ms: Some(300),
            guard: GuardArgs {
                guard_casual: Some(RatioRange { min: 0.3, max: 1.6 }),
                guard_max_term_loss: Some(0.25),
                ..GuardArgs::default()
            },
        };
        let vad = VadKey {
            backend: "earshot".into(),
            pause_ms: 300,
            max_chunk_ms: 12_000,
            silero_model: None,
        };

        let captured = captured_dir(dir.path());
        // 읽어 둔 뒤 고친 설정은 스냅숏에 들어가지 않는다.
        std::fs::write(
            dir.path().join("config.yaml"),
            "version: 1\n# 실행 중에 고침\n",
        )
        .unwrap();
        let text = config_snapshot(&captured, &overrides, &vad);
        assert!(!text.contains("실행 중에 고침"), "{text}");

        let docs = yaml_rust2::YamlLoader::load_from_str(&text).unwrap();
        let doc = &docs[0];
        assert_eq!(doc["files"]["config.yaml"].as_str(), Some(config));
        assert_eq!(
            doc["files"]["prompts/rules.md"].as_str(),
            Some("- 존댓말 유지\n")
        );
        assert!(doc["files"]["profiles.yaml"].is_null());
        assert_eq!(doc["overrides"]["stt"].as_str(), Some("local"));
        assert!(doc["overrides"]["llm"].is_null());
        assert_eq!(doc["overrides"]["vad_pause_ms"].as_i64(), Some(300));
        // 기준값: 덮어쓴 것만 overrides 에, 실제로 쓴 값은 모두 guard 에.
        let o = &doc["overrides"]["guard"];
        assert!(o["minimal"].is_null());
        assert_eq!(o["casual"][0].as_f64(), Some(0.3));
        assert_eq!(o["casual"][1].as_f64(), Some(1.6));
        assert_eq!(o["max_term_loss"].as_f64(), Some(0.25));
        assert!(o["min_term_chars"].is_badvalue(), "D-45 로 없앤 칸이다");
        let used = &doc["guard"];
        let d = GuardSettings::default();
        // 소수부가 0인 값(2.0)은 `2` 로 적혀 YAML 정수로 읽힌다.
        let num = |y: &yaml_rust2::Yaml| y.as_f64().or_else(|| y.as_i64().map(|i| i as f64));
        assert_eq!(num(&used["minimal"][0]), Some(d.minimal.min));
        assert_eq!(num(&used["minimal"][1]), Some(d.minimal.max));
        assert_eq!(num(&used["casual"][0]), Some(0.3));
        assert_eq!(num(&used["polished"][1]), Some(d.polished.max));
        assert_eq!(used["max_term_loss"].as_f64(), Some(0.25));
        assert!(used["min_term_chars"].is_badvalue(), "D-45 로 없앤 칸이다");
        assert_eq!(doc["vad"]["backend"].as_str(), Some("earshot"));
    }

    #[test]
    fn snapshot_hides_url_userinfo_and_query_in_config() {
        let dir = tempfile::tempdir().unwrap();
        let config = "\
llm:
  providers:
    local:
      base_url: http://localhost:11434/v1   # 그대로 남는다
    proxy:
      base_url: \"https://user:s3cret@proxy.example.com/v1?api-key=k3y&x=1#frag\"
    # 예전 주소: https://old:p/w@old.example.com/v1?token=t0ken
";
        std::fs::write(dir.path().join("config.yaml"), config).unwrap();
        // 프롬프트는 사람이 쓴 내용이라 가리지 않는다.
        std::fs::create_dir(dir.path().join("prompts")).unwrap();
        std::fs::write(
            dir.path().join("prompts/rules.md"),
            "- 링크 https://example.com/a?b=c 는 그대로\n",
        )
        .unwrap();
        let vad = VadKey {
            backend: "silero".into(),
            pause_ms: 400,
            max_chunk_ms: 12_000,
            silero_model: Some("size:1,mtime:2".into()),
        };

        let captured = captured_dir(dir.path());
        let text = config_snapshot(&captured, &Overrides::default(), &vad);

        for secret in ["user", "s3cret", "k3y", "frag", "old:p", "p/w", "t0ken"] {
            assert!(!text.contains(secret), "{secret}: {text}");
        }
        let docs = yaml_rust2::YamlLoader::load_from_str(&text).unwrap();
        let config = docs[0]["files"]["config.yaml"].as_str().unwrap();
        assert!(
            config.contains("base_url: http://localhost:11434/v1   # 그대로 남는다"),
            "{config}"
        );
        assert!(
            config.contains("base_url: \"https://<redacted>@proxy.example.com/v1?<redacted>\""),
            "{config}"
        );
        assert!(
            config.contains("https://<redacted>@old.example.com/v1?<redacted>\n"),
            "{config}"
        );
        assert_eq!(
            docs[0]["files"]["prompts/rules.md"].as_str(),
            Some("- 링크 https://example.com/a?b=c 는 그대로\n")
        );
        assert_eq!(
            docs[0]["vad"]["silero_model"].as_str(),
            Some("size:1,mtime:2")
        );
    }

    /// 같은 길이의 다른 내용을 쓰고 수정 시각을 되돌린다(`touch -m` 으로 되돌린 것과 같다).
    fn rewrite_keeping_size_and_mtime(path: &Path, contents: &[u8]) {
        let before = std::fs::metadata(path).unwrap();
        assert_eq!(before.len(), contents.len() as u64);
        std::fs::write(path, contents).unwrap();
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(before.modified().unwrap()).unwrap();
        let after = std::fs::metadata(path).unwrap();
        assert_eq!(
            (after.len(), after.modified().unwrap()),
            (before.len(), before.modified().unwrap())
        );
    }

    /// `CliEnv::stt_model_key` 의 칸을 하나씩 바꾸면 키가 달라진다(첫 행은 대조군). 키가 다르면 STT 를 다시 도는 것은
    /// eval 의 `changing_any_cache_key_part_runs_stt_again` 이 본다.
    #[test]
    fn model_key_changes_with_each_part_of_the_model() {
        let catalog = &talkloft_engine::catalog::Catalog::builtin().models[0];
        let file = catalog.files[0].clone();
        let base = ModelSpec {
            id: "local".into(),
            path: "/models/a.gguf".into(),
            catalog: Some((catalog.clone(), file.clone())),
            verified_sha256: Some("aa".into()),
        };
        let key = |spec: &ModelSpec, engine: &str| model_key_of(spec, engine.to_owned());
        let base_key = key(&base, "engine 1");
        type Change = fn(&mut ModelSpec, &mut &'static str);
        let rows: [(&str, Change, bool); 7] = [
            ("nothing", |_, _| {}, true),
            ("provider name", |s, _| s.id = "renamed".into(), true),
            (
                "catalog model",
                |s, _| s.catalog.as_mut().unwrap().0.id = "other-model".into(),
                false,
            ),
            (
                "quant",
                |s, _| s.catalog.as_mut().unwrap().1.quant = "q5_0".into(),
                false,
            ),
            (
                "verified sha256",
                |s, _| s.verified_sha256 = Some("bb".into()),
                false,
            ),
            (
                "catalog sha256 without a verification record",
                |s, _| {
                    s.verified_sha256 = None;
                    s.catalog.as_mut().unwrap().1.sha256 = "cc".into();
                },
                false,
            ),
            ("engine", |_, e| *e = "engine 2", false),
        ];
        for (name, change, same) in rows {
            let mut spec = base.clone();
            let mut engine = "engine 1";
            change(&mut spec, &mut engine);
            let changed = key(&spec, engine);
            assert_eq!(changed == base_key, same, "{name}: {changed:?}");
        }

        // 카탈로그 밖 모델: 경로, 그리고 크기·수정 시각이 같은 채 내용만 바뀐 파일.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("custom.gguf");
        std::fs::write(&path, b"gguf-1").unwrap();
        let own = ModelSpec::from_path("local", &path);
        let own_key = key(&own, "engine 1");
        assert_eq!(own_key.quant, None);
        assert_eq!(key(&own, "engine 1"), own_key);
        assert_ne!(
            key(
                &ModelSpec::from_path("local", dir.path().join("other.gguf")),
                "engine 1"
            ),
            own_key
        );
        rewrite_keeping_size_and_mtime(&path, b"gguf-2");
        assert_ne!(key(&own, "engine 1"), own_key, "내용만 바뀐 모델 파일");
    }

    #[test]
    fn vad_key_takes_every_field_and_the_silero_file() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("silero_vad_v4.onnx");
        std::fs::write(&model, b"onnx").unwrap();
        let resources = VadResources {
            silero_model: Some(model.clone()),
        };
        let silero = VadConfig {
            backend: VadBackend::Silero,
            pause_ms: 350,
            max_chunk_ms: 9_000,
        };

        let key = CliEnv::vad_key_of(&silero, &resources);
        assert_eq!(
            (key.backend.as_str(), key.pause_ms, key.max_chunk_ms),
            ("silero", 350, 9_000)
        );
        assert_eq!(key.silero_model, content_fingerprint(&model));
        assert!(key.silero_model.as_deref().unwrap().starts_with("sha256:"));

        // 같은 이름의 다른 모델 파일이면 다른 키다. 크기와 수정 시각까지 같아도 그렇다.
        rewrite_keeping_size_and_mtime(&model, b"ONNX");
        assert_ne!(CliEnv::vad_key_of(&silero, &resources), key);

        // Earshot 은 모델 파일을 쓰지 않는다.
        let earshot = VadConfig {
            backend: VadBackend::Earshot,
            ..silero
        };
        assert_eq!(CliEnv::vad_key_of(&earshot, &resources).silero_model, None);
    }
}
