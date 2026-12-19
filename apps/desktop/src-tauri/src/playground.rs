//! 설정 창 「플레이그라운드」(D-69, playground.md 「데스크톱 화면」). 실행은 core `playground` 서비스
//! ([`plan_playground`])가 한다 — CLI `replay` 와 같은 정리 경로·결과 파일(`playground/runs/`)·호출 수 확인이다.
//!
//! 이 모듈은 화면 값과 서비스 값을 서로 바꾸고 명령을 둔다. 지킬 것:
//!
//! - 실험 값은 설정 DB 에 쓰지 않는다. 저장된 설정을 읽어 값으로 넘긴다(`stored_settings`).
//! - 기록 DB 는 읽기 전용 연결로만 연다(`Store::open_read_only`). 발화를 남기지 않고, 다른 앱에 입력하지 않으며,
//!   클립보드를 건드리지 않는다 — 이 모듈에는 그 포트가 없다.
//! - STT 부터 도는 실행은 앱의 모델 관리(`EngineStt`)로 이 기기 모델을 올리고, 녹음이 시작되면 멈춘다(받아쓰기가 이긴다).
//!   받아쓰기 중에는 STT 실행을 받지 않는다.
//! - 녹음 입력(D-69)은 [`crate::shell::playground_mic`] 가 메모리에만 둔 녹음을 ID 로 찾아 넘긴다. 받아쓰기 흐름을 타지
//!   않고 디스크에 쓰지 않는다.
//! - 받아쓴 글·지시문·공통 지침은 내용이다. `Debug` 는 길이만 내고 로그에 싣지 않는다.

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use talkloft_config::{ConfigSet, Profile, Replacement};
use talkloft_core::Sensitive;
use talkloft_core::playground::{
    CALL_LIMIT, PlaygroundError, PlaygroundRequest, PlaygroundSource, PlaygroundValues,
    ProfileFields, ProposalWarning, ReplayFrom, ReplayOutcome, RunReport, RunResult,
    SAVE_CHECK_TRACES, SaveCheck, VariantMetrics, apply_values, plan_save_check, profile_digest,
    rules_digest, save_check_traces,
};
use talkloft_runtime::Runtime;
use talkloft_runtime::settings::LoadedSettings;
use talkloft_store::UtteranceId;

use crate::commands::{CommandError, blocking, services};
use crate::settings_screen::llm::LlmMethod;
use crate::settings_screen::profiles::ProfileLlmMethod;
use crate::settings_screen::stt::SpeechMode;

mod save;
#[cfg(test)]
mod tests;

pub use save::{
    PlaygroundSaveCheckInput, PlaygroundSaveInput, PlaygroundSaveRefusal, PlaygroundSaveTarget,
    PlaygroundSaved, ProfileField, changed_profile_fields, check_values, save_change,
};

type Result<T> = std::result::Result<T, CommandError>;

/// 약한 조각 문턱의 내장값(D-67). 기기 칸의 시작값이다.
pub const DEFAULT_WEAK_DBFS: f64 = talkloft_audio::WEAK_CHUNK_MIN_PEAK_DBFS as f64;

// --- 화면 값 ------------------------------------------------------------------------------------

/// 받아쓸 언어: `follows` 면 키 없음(기본 따름), 아니면 `value`(`None` 은 자동 감지).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PlaygroundLanguage {
    pub follows: bool,
    pub value: Option<String>,
}

/// 프로필 칸(실험 값). 시작 프로필에서 읽은 값을 화면이 고쳐 돌려준다. 입력 방식(`output_mode`)은 실행에 영향이 없어
/// 화면이 들고만 있다(프로필로 저장할 때 쓴다).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PlaygroundFields {
    /// ② STT 방식. `None` 은 기본 방식 따름.
    pub stt_mode: Option<SpeechMode>,
    /// ② 이 기기 모델 제공자(`stt.providers` 의 ID). `None` 은 기본 모델 따름.
    pub stt_provider: Option<String>,
    pub language: PlaygroundLanguage,
    /// ④ 정리 방식. `None` 은 「사용자 지정」(가져오기로 넣은 체인, `llm_chain` 그대로).
    pub llm_method: Option<ProfileLlmMethod>,
    /// 시작 프로필의 저장된 체인. 「사용자 지정」·「정리 안 함」이 그대로 둔다.
    pub llm_chain: Option<Vec<String>>,
    pub style: Option<String>,
    pub instructions: String,
    /// ⑤ 입력 방식(`auto`·`preview`·`preview_on_change`).
    pub output_mode: String,
}

impl fmt::Debug for PlaygroundFields {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlaygroundFields")
            .field("stt_mode", &self.stt_mode)
            .field("stt_provider", &self.stt_provider)
            .field("language", &self.language)
            .field("llm_method", &self.llm_method)
            .field("style", &self.style)
            .field("instructions_len", &self.instructions.chars().count())
            .field("output_mode", &self.output_mode)
            .finish()
    }
}

/// 실험용 치환 하나(③, 공통 칸). 조사 살리기는 사전 화면의 기본값(켬)이다.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PlaygroundReplacement {
    pub pattern: String,
    pub to: String,
}

impl fmt::Debug for PlaygroundReplacement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PlaygroundReplacement(<redacted>)")
    }
}

/// 공통 칸(실험 값). `rules` 는 공통 지침 전체다.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PlaygroundCommon {
    pub rules: String,
    pub replacements_add: Vec<PlaygroundReplacement>,
}

impl fmt::Debug for PlaygroundCommon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlaygroundCommon")
            .field("rules_len", &self.rules.chars().count())
            .field("replacements_add", &self.replacements_add.len())
            .finish()
    }
}

/// 고를 수 있는 프로필 하나.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PlaygroundProfileOption {
    pub id: String,
    pub name: String,
    /// 저장된 이름이 그 `id` 의 기본 YAML 이름 그대로다. 설정 창은 그때 화면 언어의 이름을 보인다(D-70 「기본 프로필 이름」).
    pub name_is_default: bool,
}

/// 고를 수 있는 이 기기 모델 제공자 하나. `label` 은 모델 이름이다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PlaygroundSttOption {
    pub id: String,
    pub label: String,
}

/// 시작 프로필을 골랐을 때 모든 칸의 시작값과 고를 것들. 지금 저장된 값이다.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct PlaygroundStart {
    /// `None` 은 프로필 없음.
    pub profile_id: Option<String>,
    pub fields: PlaygroundFields,
    pub common: PlaygroundCommon,
    /// 약한 조각 문턱(dBFS, 기기 칸). 내장값이다.
    pub weak_dbfs: f64,
    pub profiles: Vec<PlaygroundProfileOption>,
    /// 맞는 앱이 없을 때 쓰는 프로필(`profiles.yaml` 의 `default`, 켜진 것만).
    pub default_profile: Option<String>,
    pub styles: Vec<String>,
    pub stt_providers: Vec<PlaygroundSttOption>,
    /// 기본 모델(`stt.default`)과 기본 방식·언어 — 「따름」 옵션의 이름에 보인다.
    pub stt_default: String,
    pub stt_default_mode: SpeechMode,
    pub stt_default_language: Option<String>,
    /// 사전 치환 규칙 수와, 이 프로필·스타일에 쓰일 사용자 예시 수.
    pub dictionary_rules: u32,
    pub examples: u32,
    /// 시작 프로필 항목과 공통 지침의 해시(「프로필로 저장」의 덮어쓰기·공통 지침이 묶는다). 저장할 때 그대로 돌려준다.
    pub profile_digest: String,
    pub rules_digest: String,
}

/// 지난 발화 하나(① 입력 소스 고르기).
#[derive(Clone, PartialEq, Serialize, Type)]
pub struct PlaygroundUtterance {
    pub id: String,
    pub created_at_ms: f64,
    pub profile_id: Option<String>,
    /// 보일 글: 입력한 텍스트, 없으면 치환 후 텍스트.
    pub text: Option<String>,
    /// 보관한 오디오가 있다(STT 부터 돈다).
    pub has_audio: bool,
    pub audio_ms: Option<f64>,
    /// STT 원문이 있다(사전 치환부터 돌 수 있다).
    pub has_transcript: bool,
}

impl fmt::Debug for PlaygroundUtterance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlaygroundUtterance")
            .field("id", &self.id)
            .field("has_audio", &self.has_audio)
            .finish_non_exhaustive()
    }
}

/// 어디서부터 도나.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PlaygroundFrom {
    Stt,
    Replace,
    Llm,
}

impl From<PlaygroundFrom> for ReplayFrom {
    fn from(from: PlaygroundFrom) -> Self {
        match from {
            PlaygroundFrom::Stt => Self::Stt,
            PlaygroundFrom::Replace => Self::Replace,
            PlaygroundFrom::Llm => Self::Llm,
        }
    }
}

/// 입력 소스. 지난 발화는 `stt`(보관 오디오)·`replace`, 텍스트는 `replace`·`llm`(앞 단계의 지금 글)이다.
#[derive(Clone, PartialEq, Eq, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlaygroundSourceInput {
    Trace {
        id: String,
        from: PlaygroundFrom,
        /// 기록된 맥락(선택 텍스트·명령 방식)을 싣는가(① 「선택 텍스트 맥락」, 시작값은 켬).
        context: bool,
    },
    Text {
        text: String,
        from: PlaygroundFrom,
        /// 맥락(선택 텍스트)을 가져올 지난 발화.
        context: Option<String>,
    },
    /// 화면에서 녹음한 것(`playground_record_stop` 이 준 ID). 늘 음성 인식부터 돈다.
    Recording {
        id: String,
        /// 맥락(선택 텍스트)을 가져올 지난 발화.
        context: Option<String>,
    },
}

impl fmt::Debug for PlaygroundSourceInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Trace { id, from, context } => {
                write!(f, "Trace({id}, {from:?}, context={context})")
            }
            Self::Text {
                text,
                from,
                context,
            } => write!(
                f,
                "Text(len={}, {from:?}, context={context:?})",
                text.chars().count()
            ),
            Self::Recording { id, context } => write!(f, "Recording({id}, context={context:?})"),
        }
    }
}

/// 변형 하나: 「시작 프로필 그대로」(`start`) 또는 「지금」(`now`). `weak_dbfs` 는 그 변형의 약한 조각 문턱(기기 칸)이고
/// STT 부터 돌 때만 쓴다. `None` 이면 내장값이다 — 화면은 `start` 에 늘 `None` 을 보낸다.
#[derive(Clone, Debug, PartialEq, Deserialize, Type)]
pub struct PlaygroundVariantInput {
    pub name: String,
    pub profile_id: Option<String>,
    pub fields: PlaygroundFields,
    pub common: PlaygroundCommon,
    pub weak_dbfs: Option<f64>,
}

/// 실행 요청.
#[derive(Clone, Debug, PartialEq, Deserialize, Type)]
pub struct PlaygroundRunInput {
    pub variants: Vec<PlaygroundVariantInput>,
    pub source: PlaygroundSourceInput,
}

/// 예상 호출 수(playground.md 「안전장치」). 100회를 넘으면 화면이 한 번 더 묻는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PlaygroundEstimate {
    pub llm_calls: u32,
    pub max_llm_calls: u32,
    /// STT 부터 받아쓰는 실행 수(녹음 하나를 변형마다 한 번).
    pub stt_runs: u32,
    pub limit: u32,
    pub needs_confirmation: bool,
}

// --- 결과 ---------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct PlaygroundHit {
    pub rule: String,
    pub to: String,
}

/// ① 받은 것과 ② 다시 받아쓴 것. STT 부터 돌지 않았으면 없다.
#[derive(Clone, PartialEq, Serialize, Type)]
pub struct PlaygroundSttView {
    /// `complete`·`cancelled` 또는 실패 사유.
    pub status: String,
    pub text: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    /// 받아쓴 조각과 STT 에 보내지 않은 약한 조각 수.
    pub chunks: u32,
    pub weak_chunks: u32,
    /// 조각마다 걸린 STT 시간의 합.
    pub elapsed_ms: f64,
}

/// ③ 사전 치환. 이번에 치환했을 때만.
#[derive(Clone, PartialEq, Serialize, Type)]
pub struct PlaygroundReplaceView {
    pub text: String,
    pub hits: Vec<PlaygroundHit>,
    pub elapsed_ms: f64,
}

/// 출력 검사를 받은 응답 하나.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct PlaygroundGuard {
    pub provider: String,
    pub passed: bool,
    /// 걸린 항목(`length_ratio`·`term_loss`·`empty`·`copied_selection`·`explanation`).
    pub failure: Option<String>,
    pub length_ratio: Option<f64>,
    pub terms_total: u32,
    pub terms_missing: u32,
}

/// ④ LLM 정리와 ⑤ 검사.
#[derive(Clone, PartialEq, Serialize, Type)]
pub struct PlaygroundLlmView {
    /// `llm`·`raw`·`skipped`·`cancelled`.
    pub outcome: String,
    /// LLM 입력(이번 시작 텍스트).
    pub input: Option<String>,
    /// 정리한 글. 건너뛰었거나 취소했으면 없다.
    pub text: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    /// 건너뛴 사유(`no_input`·`disabled`·`short_utterance` 등) 또는 `raw` 로 끝난 사유(`fallback_*`).
    pub reason: Option<String>,
    pub elapsed_ms: Option<f64>,
    pub guard: Vec<PlaygroundGuard>,
    pub tone_shift: Option<String>,
    pub ending_changes: Option<u32>,
    pub prompt_version_id: String,
}

#[derive(Clone, PartialEq, Serialize, Type)]
pub struct PlaygroundVariantView {
    pub name: String,
    pub stt: Option<PlaygroundSttView>,
    pub replace: Option<PlaygroundReplaceView>,
    pub llm: PlaygroundLlmView,
    /// 앱이었다면 입력했을 글: 정리한 글, 건너뛰었으면 시작 텍스트 그대로. 부르지 못했으면(취소·입력 없음) 없다.
    pub final_text: Option<String>,
}

impl fmt::Debug for PlaygroundVariantView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlaygroundVariantView")
            .field("name", &self.name)
            .field("outcome", &self.llm.outcome)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct PlaygroundRunView {
    pub run_id: String,
    /// 결과 파일 이름(`playground/runs/` 안).
    pub file: Option<String>,
    pub variants: Vec<PlaygroundVariantView>,
    /// 키를 얻지 못한 LLM 제공자 이름 등 알릴 것이 있었다(문장은 로그에만).
    pub warnings: u32,
}

// --- 바꾸기 --------------------------------------------------------------------------------------

/// 저장된 설정에서 시작 프로필의 시작값. 없는 프로필이면 `None`.
pub fn start_view(set: &ConfigSet, profile_id: Option<&str>) -> Option<PlaygroundStart> {
    let profile = match profile_id.filter(|id| !id.is_empty()) {
        None => no_profile(),
        Some(id) => set.profiles.get(id)?.clone(),
    };
    let config = &set.config;
    let mut styles: Vec<String> = talkloft_config::prompts::BUILTIN_STYLES
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    styles.extend(
        set.prompts
            .styles
            .styles
            .keys()
            .filter(|n| !talkloft_config::prompts::BUILTIN_STYLES.contains(&n.as_str()))
            .cloned(),
    );
    let style = profile.llm.style.as_deref().unwrap_or("minimal");
    let examples = set
        .prompts
        .examples
        .examples
        .iter()
        .filter(|e| e.scope.style.as_deref().is_none_or(|s| s == style))
        .filter(|e| e.scope.profile.as_deref().is_none_or(|p| p == profile.id))
        .count();
    Some(PlaygroundStart {
        profile_id: (!profile.id.is_empty()).then(|| profile.id.clone()),
        fields: fields_of(&profile),
        common: PlaygroundCommon {
            rules: set.prompts.rules.clone().unwrap_or_default(),
            replacements_add: Vec::new(),
        },
        weak_dbfs: DEFAULT_WEAK_DBFS,
        profiles: set
            .profiles
            .profiles
            .iter()
            .map(|p| PlaygroundProfileOption {
                id: p.id.clone(),
                name: p.display_name().to_owned(),
                name_is_default: crate::default_profile_name::is_default_name(
                    &p.id,
                    p.name.as_deref(),
                ),
            })
            .collect(),
        default_profile: set
            .profiles
            .default
            .clone()
            .filter(|id| set.profiles.get(id).is_some_and(|p| p.enabled)),
        styles,
        stt_providers: config
            .stt
            .providers
            .iter()
            .filter(|(_, p)| p.kind == talkloft_config::config_file::SttProviderType::TranscribeCpp)
            .map(|(id, p)| PlaygroundSttOption {
                id: id.clone(),
                label: p.model.clone().unwrap_or_else(|| id.clone()),
            })
            .collect(),
        stt_default: config.stt.default.clone(),
        stt_default_mode: config.stt.mode.into(),
        stt_default_language: set.stt_language(None, &set.resolve_language(None).layer),
        dictionary_rules: u32::try_from(set.dictionary.replacements.len()).unwrap_or(u32::MAX),
        examples: u32::try_from(examples).unwrap_or(u32::MAX),
        profile_digest: String::new(),
        rules_digest: String::new(),
    })
}

/// 저장된 값에서 시작값과, 「프로필로 저장」이 묶을 해시.
pub fn start_of(loaded: &LoadedSettings, profile_id: Option<&str>) -> Option<PlaygroundStart> {
    let mut view = start_view(&loaded.set, profile_id)?;
    view.profile_digest = profile_digest(&loaded.settings, view.profile_id.as_deref());
    view.rules_digest = rules_digest(&loaded.settings);
    Some(view)
}

fn no_profile() -> Profile {
    serde_json::from_value(serde_json::json!({ "id": "" }))
        .expect("a profile with only an id has defaults for every other field")
}

/// 프로필의 칸을 화면 값으로.
pub fn fields_of(profile: &Profile) -> PlaygroundFields {
    PlaygroundFields {
        stt_mode: profile.stt.mode.map(SpeechMode::from),
        stt_provider: profile.stt.provider.clone(),
        language: PlaygroundLanguage {
            follows: profile.stt.language.is_none(),
            value: profile.stt.language.clone().flatten(),
        },
        llm_method: ProfileLlmMethod::of(profile.llm.enabled, profile.llm.chain.as_deref()),
        llm_chain: profile.llm.chain.clone(),
        style: profile.llm.style.clone(),
        instructions: profile.llm.instructions.clone().unwrap_or_default(),
        output_mode: serde_json::to_value(profile.output.mode)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default(),
    }
}

/// 화면 값을 서비스의 프로필 칸으로. 정리 방식은 프로필 화면과 같은 뜻이다(`ProfileLlmMethod`).
pub fn profile_fields(fields: &PlaygroundFields) -> ProfileFields {
    let (llm_enabled, llm_chain) = match fields.llm_method {
        Some(ProfileLlmMethod::Follow) => (true, None),
        Some(ProfileLlmMethod::Off) => (false, fields.llm_chain.clone()),
        Some(ProfileLlmMethod::ApiThenLocal) => (true, Some(LlmMethod::ApiThenLocal.chain())),
        Some(ProfileLlmMethod::LocalOnly) => (true, Some(LlmMethod::LocalOnly.chain())),
        Some(ProfileLlmMethod::ApiOnly) => (true, Some(LlmMethod::ApiOnly.chain())),
        None => (true, fields.llm_chain.clone()),
    };
    ProfileFields {
        stt_mode: fields.stt_mode.map(Into::into),
        stt_provider: fields.stt_provider.clone(),
        stt_language: (!fields.language.follows).then(|| fields.language.value.clone()),
        llm_enabled,
        llm_chain,
        style: fields.style.clone(),
        instructions: Some(fields.instructions.clone()).filter(|t| !t.trim().is_empty()),
    }
}

pub fn values_of(variant: &PlaygroundVariantInput) -> PlaygroundValues {
    PlaygroundValues {
        profile_id: variant.profile_id.clone(),
        profile: Some(profile_fields(&variant.fields)),
        rules: Some(variant.common.rules.clone()),
        replacements_add: variant
            .common
            .replacements_add
            .iter()
            .filter(|r| !r.pattern.trim().is_empty())
            .map(|r| Replacement {
                pattern: r.pattern.clone(),
                to: r.to.clone(),
                regex: false,
                particles: true,
            })
            .collect(),
        weak_min_dbfs: variant.weak_dbfs.map(|dbfs| dbfs as f32),
    }
}

/// 메모리에 남은 플레이그라운드 녹음을 ID 로 찾는다(`PlaygroundMic::audio`).
pub type Recordings<'a> = &'a dyn Fn(u64) -> Option<Arc<[f32]>>;

/// 녹음이 없는 자리(시험, 녹음을 쓰지 않는 명령).
pub fn no_recordings(_: u64) -> Option<Arc<[f32]>> {
    None
}

/// 화면의 요청을 서비스 요청으로. 발화 ID 를 읽지 못하면 `HistoryNotFound`.
pub fn request_of(input: &PlaygroundRunInput) -> Result<PlaygroundRequest> {
    request_with(input, &no_recordings)
}

/// [`request_of`] 와 같되 녹음 입력을 `recordings` 에서 찾는다. 녹음이 없으면(버렸거나 받아쓰기가 이겨 멈춤)
/// `PlaygroundRecordingGone`.
pub fn request_with(
    input: &PlaygroundRunInput,
    recordings: Recordings,
) -> Result<PlaygroundRequest> {
    let id = |text: &str| {
        text.parse::<UtteranceId>()
            .map_err(|_| CommandError::HistoryNotFound)
    };
    let source = match &input.source {
        PlaygroundSourceInput::Trace {
            id: trace,
            from,
            context,
        } => PlaygroundSource::Trace {
            id: id(trace)?,
            from: (*from).into(),
            context: *context,
        },
        PlaygroundSourceInput::Text {
            text,
            from,
            context,
        } => PlaygroundSource::Text {
            text: Sensitive::new(text.clone()),
            from: (*from).into(),
            context: context.as_deref().map(id).transpose()?,
        },
        PlaygroundSourceInput::Recording {
            id: recording,
            context,
        } => PlaygroundSource::Recording {
            pcm: recording
                .parse::<u64>()
                .ok()
                .and_then(recordings)
                .ok_or(CommandError::PlaygroundRecordingGone)?,
            context: context.as_deref().map(id).transpose()?,
        },
    };
    Ok(PlaygroundRequest {
        variants: input
            .variants
            .iter()
            .map(|v| (v.name.clone(), values_of(v)))
            .collect(),
        source,
    })
}

/// 서비스의 실패를 화면의 까닭으로. 문장은 로그에만 남는다(값의 이름이 들 수 있으나 내용은 없다).
pub fn error_of(error: PlaygroundError) -> CommandError {
    match error {
        PlaygroundError::UnknownTrace(_) => CommandError::HistoryNotFound,
        PlaygroundError::TooManyCalls { estimated, limit } => {
            CommandError::PlaygroundTooManyCalls {
                estimated: u32::try_from(estimated).unwrap_or(u32::MAX),
                limit: u32::try_from(limit).unwrap_or(u32::MAX),
            }
        }
        PlaygroundError::Store(error) => CommandError::HistoryStore.logged(error),
        error @ (PlaygroundError::Chain(_) | PlaygroundError::Stt(_)) => {
            CommandError::PlaygroundEngine.logged(error)
        }
        error @ PlaygroundError::Save(_) => CommandError::PlaygroundSave.logged(error),
        error => CommandError::PlaygroundValues.logged(error),
    }
}

pub fn estimate_view(
    estimate: talkloft_core::playground::CallEstimate,
    stt_runs: usize,
) -> PlaygroundEstimate {
    let n = |v: u64| u32::try_from(v).unwrap_or(u32::MAX);
    PlaygroundEstimate {
        llm_calls: n(estimate.estimated_calls),
        max_llm_calls: n(estimate.max_calls),
        stt_runs: u32::try_from(stt_runs).unwrap_or(u32::MAX),
        limit: n(CALL_LIMIT),
        needs_confirmation: estimate.needs_confirmation(),
    }
}

/// 실행 결과를 화면 값으로. 변형 순서 그대로다(대상은 하나다).
pub fn run_view(report: &RunReport) -> PlaygroundRunView {
    PlaygroundRunView {
        run_id: report.id.clone(),
        file: report.saved_to.as_deref().map(|path| {
            std::path::Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        }),
        variants: report.results.iter().map(variant_view).collect(),
        warnings: u32::try_from(report.warnings.len()).unwrap_or(u32::MAX),
    }
}

fn variant_view(result: &RunResult) -> PlaygroundVariantView {
    let replay = &result.replay;
    let input = result.input.as_ref().map(|t| t.expose().clone());
    let stt = result.stt.as_ref().map(|s| PlaygroundSttView {
        status: s.status().to_owned(),
        text: s.transcript.text.expose().clone(),
        provider: s.transcript.provider.clone(),
        model: s.transcript.model.clone(),
        chunks: u32::try_from(s.transcript.chunks.len()).unwrap_or(u32::MAX),
        weak_chunks: u32::try_from(s.transcript.weak_chunks.len()).unwrap_or(u32::MAX),
        elapsed_ms: s.transcript.chunks.iter().map(|c| c.stt_ms as f64).sum(),
    });
    let replace = result
        .replace
        .as_ref()
        .zip(input.as_ref())
        .map(|(step, text)| PlaygroundReplaceView {
            text: text.clone(),
            hits: step
                .hits
                .iter()
                .map(|h| PlaygroundHit {
                    rule: h.rule.clone(),
                    to: h.to.clone(),
                })
                .collect(),
            elapsed_ms: step.elapsed_us as f64 / 1000.0,
        });
    let text = replay.text.as_ref().map(|t| t.expose().clone());
    // 앱은 건너뛴 발화(정리 안 함·짧은 발화)를 시작 텍스트 그대로 입력한다. 입력이 없거나 취소했으면 입력하지 않는다.
    let final_text = match replay.outcome {
        ReplayOutcome::Llm | ReplayOutcome::Raw => text.clone(),
        ReplayOutcome::Skipped if replay.reason.as_deref() != Some("no_input") => input.clone(),
        ReplayOutcome::Skipped | ReplayOutcome::Cancelled => None,
    };
    PlaygroundVariantView {
        name: result.variant.clone(),
        stt,
        replace,
        llm: PlaygroundLlmView {
            outcome: replay.outcome.as_str().to_owned(),
            input,
            text,
            provider: replay.provider.clone(),
            model: replay.model.clone(),
            reason: replay.reason.clone(),
            elapsed_ms: replay.llm_ms.map(|ms| ms as f64),
            guard: guard_views(&replay.guard),
            tone_shift: replay.tone_shift.clone(),
            ending_changes: replay.ending_changes,
            prompt_version_id: replay.prompt_version_id.clone(),
        },
        final_text,
    }
}

fn guard_views(guard: &Value) -> Vec<PlaygroundGuard> {
    let n = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
    guard
        .as_array()
        .into_iter()
        .flatten()
        .map(|g| PlaygroundGuard {
            provider: g["provider"].as_str().unwrap_or_default().to_owned(),
            passed: g["passed"].as_bool().unwrap_or(false),
            failure: g["failure"].as_str().map(str::to_owned),
            length_ratio: g["length_ratio"].as_f64(),
            terms_total: n(&g["terms_total"]),
            terms_missing: n(&g["terms_missing"]),
        })
        .collect()
}

/// 조립된 프롬프트(④ 「조립된 프롬프트 보기」). 맥락·명령 방식과 상관없는 정리 프롬프트의 system 이다.
pub fn assembled_prompt(base: &ConfigSet, variant: &PlaygroundVariantInput) -> Result<String> {
    let (set, profile) = apply_values(base, &values_of(variant)).map_err(error_of)?;
    let cleaner = talkloft_core::Cleaner::for_set(
        &profile,
        &set,
        talkloft_store::PromptVersionSource::AppUpdate,
    );
    Ok(cleaner.prompt().system().expose().clone())
}

/// 이번 실행이 STT 부터 받아쓰는가.
pub fn uses_stt(input: &PlaygroundRunInput) -> bool {
    matches!(
        input.source,
        PlaygroundSourceInput::Trace {
            from: PlaygroundFrom::Stt,
            ..
        } | PlaygroundSourceInput::Recording { .. }
    )
}

/// 보관 오디오 파일이 지금 있는가(`RecentAudio::exists`). 기록의 `audio_path` 는 파일이 지워져도 남는다.
pub type KeptAudio<'a> = &'a dyn Fn(&str) -> bool;

/// 기록의 발화 목록(새것부터). 보관 파일이 없으면(`kept`) 보관 오디오가 없는 발화로 보인다 — 사전 치환부터 돈다.
pub fn utterances(
    rows: Vec<talkloft_store::Utterance>,
    kept: KeptAudio,
) -> Vec<PlaygroundUtterance> {
    rows.into_iter()
        .map(|u| {
            let f = u.fields;
            PlaygroundUtterance {
                id: u.id.to_string(),
                created_at_ms: u.created_at.0 as f64,
                profile_id: f.profile_id,
                has_audio: f.audio_path.as_deref().is_some_and(kept),
                audio_ms: f.audio_ms.map(|ms| ms as f64),
                has_transcript: f.raw_text.is_some() && f.replaced_text.is_some(),
                text: f
                    .final_text
                    .or(f.replaced_text)
                    .map(talkloft_store::SensitiveText::into_inner),
            }
        })
        .collect()
}

/// 실행 직전의 입력: STT 부터 달라는 지난 발화의 보관 파일이 그사이 없어졌으면(목록을 그린 뒤 지워짐) 사전 치환부터
/// 돈다. 보관 파일이 있거나 STT 부터가 아니면 그대로다.
pub fn kept_source(
    store: &talkloft_store::ReadOnlyStore,
    input: &PlaygroundRunInput,
    kept: KeptAudio,
) -> Result<PlaygroundRunInput> {
    let PlaygroundSourceInput::Trace {
        id,
        from: PlaygroundFrom::Stt,
        context,
    } = &input.source
    else {
        return Ok(input.clone());
    };
    let utterance = id
        .parse::<UtteranceId>()
        .map_err(|_| CommandError::HistoryNotFound)
        .and_then(|id| {
            store
                .get_utterance(&id)
                .map_err(|e| CommandError::HistoryStore.logged(e))
        })?
        .ok_or(CommandError::HistoryNotFound)?;
    if utterance.fields.audio_path.as_deref().is_some_and(kept) {
        return Ok(input.clone());
    }
    tracing::info!(utterance = %id, "kept audio gone; playground runs from replace");
    Ok(PlaygroundRunInput {
        variants: input.variants.clone(),
        source: PlaygroundSourceInput::Trace {
            id: id.clone(),
            from: PlaygroundFrom::Replace,
            context: *context,
        },
    })
}

/// 기록 DB 의 읽기 전용 연결. 플레이그라운드는 이 연결로만 기록을 읽는다(쓸 메서드가 없다).
pub fn open_history(path: &std::path::Path) -> Result<talkloft_store::ReadOnlyStore> {
    talkloft_store::Store::open_read_only(path).map_err(|e| CommandError::HistoryStore.logged(e))
}

/// 화면의 요청으로 실행을 계획한다(네트워크 없음).
pub fn plan(
    store: &talkloft_store::ReadOnlyStore,
    base: &ConfigSet,
    input: &PlaygroundRunInput,
    recordings: Recordings,
) -> Result<talkloft_core::playground::Experiment> {
    talkloft_core::playground::plan_playground(store, base, request_with(input, recordings)?)
        .map_err(error_of)
}

// --- 명령 ---------------------------------------------------------------------------------------

// 명령 본문은 `Runtime` 만 받는 함수로 둔다 — 시험이 임시 `Runtime` 위에서 명령과 같은 길을 돌린다(`save/tests.rs`
// `the_commands_before_saving_leave_the_settings_db_untouched`).

/// 저장된 설정. 실험 값은 이 위에 얹는다(설정 DB 에 쓰지 않는다).
fn stored(runtime: &Runtime) -> Result<Arc<ConfigSet>> {
    runtime
        .stored_settings()
        .map(|loaded| loaded.set)
        .map_err(CommandError::of_settings_read)
}

fn start_in(runtime: &Runtime, profile_id: Option<&str>) -> Result<PlaygroundStart> {
    let loaded = runtime
        .stored_settings()
        .map_err(CommandError::of_settings_read)?;
    start_of(&loaded, profile_id).ok_or(CommandError::PlaygroundValues)
}

fn recent_audio(runtime: &Runtime) -> talkloft_runtime::recent_audio::RecentAudio {
    talkloft_runtime::recent_audio::RecentAudio::in_data_dir(&runtime.paths().data_dir)
}

fn utterances_in(runtime: &Runtime, limit: u32) -> Result<Vec<PlaygroundUtterance>> {
    let store = open_history(&runtime.paths().db_path())?;
    let audio = recent_audio(runtime);
    store
        .recent_utterances(limit.min(200))
        .map(|rows| utterances(rows, &|path| audio.exists(path)))
        .map_err(|e| CommandError::HistoryStore.logged(e))
}

/// 계획과, 실제로 돌 입력(보관 파일이 없어졌으면 사전 치환부터, [`kept_source`]).
fn plan_in(
    runtime: &Runtime,
    input: &PlaygroundRunInput,
    recordings: Recordings,
) -> Result<(talkloft_core::playground::Experiment, PlaygroundRunInput)> {
    let set = stored(runtime)?;
    let store = open_history(&runtime.paths().db_path())?;
    let audio = recent_audio(runtime);
    let input = kept_source(&store, input, &|path| audio.exists(path))?;
    let planned = plan(&store, &set, &input, recordings)?;
    Ok((planned, input))
}

fn estimate_in(
    runtime: &Runtime,
    input: &PlaygroundRunInput,
    recordings: Recordings,
) -> Result<PlaygroundEstimate> {
    let (experiment, input) = plan_in(runtime, input, recordings)?;
    let stt_runs = if uses_stt(&input) {
        input.variants.len()
    } else {
        0
    };
    Ok(estimate_view(experiment.estimate(), stt_runs))
}

fn check_plan_in(
    runtime: &Runtime,
    input: &PlaygroundSaveCheckInput,
) -> Result<PlaygroundSaveCheckPlan> {
    let plan = plan_check(runtime, input)?;
    Ok(PlaygroundSaveCheckPlan {
        traces: u32::try_from(plan.traces()).unwrap_or(u32::MAX),
        estimate: estimate_view(plan.estimate(), 0),
    })
}

/// 시작 프로필(`None` 은 프로필 없음)의 지금 저장된 값으로 모든 칸의 시작값.
#[tauri::command]
#[specta::specta]
pub async fn playground_start(
    shell: tauri::State<'_, crate::shell::Shell>,
    profile_id: Option<String>,
) -> Result<PlaygroundStart> {
    let runtime = Arc::clone(&services(&shell)?.runtime);
    blocking(move || start_in(&runtime, profile_id.as_deref())).await?
}

/// 고를 지난 발화(새것부터).
#[tauri::command]
#[specta::specta]
pub async fn playground_utterances(
    shell: tauri::State<'_, crate::shell::Shell>,
    limit: u32,
) -> Result<Vec<PlaygroundUtterance>> {
    let runtime = Arc::clone(&services(&shell)?.runtime);
    blocking(move || utterances_in(&runtime, limit)).await?
}

/// 이번 실행의 예상 호출 수. 부르지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn playground_estimate(
    shell: tauri::State<'_, crate::shell::Shell>,
    input: PlaygroundRunInput,
) -> Result<PlaygroundEstimate> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let mic = &services.playground_mic;
        estimate_in(&services.runtime, &input, &|id| mic.audio(id))
    })
    .await?
}

/// 조립된 프롬프트(④). 내용이다 — 화면에만 보이고 로그에 싣지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn playground_prompt(
    shell: tauri::State<'_, crate::shell::Shell>,
    variant: PlaygroundVariantInput,
) -> Result<String> {
    let runtime = Arc::clone(&services(&shell)?.runtime);
    blocking(move || assembled_prompt(&*stored(&runtime)?, &variant)).await?
}

/// 돌린다. 호출 수가 100회를 넘으면 `confirmed` 가 있어야 한다(서비스가 거부한다). STT 부터 도는 실행은 받아쓰기 중이면
/// 받지 않고(`DictationBusy`), 도는 중에 녹음이 시작되면 멈춘다(결과는 `cancelled`). 「받아쓰기 중인가」와 「실행 등록」은
/// [`crate::shell::playground_slot::PlaygroundSlot`] 의 한 잠금 아래에서 맞춘다 — 그 사이에 시작한 녹음이 빠지지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn playground_run(
    shell: tauri::State<'_, crate::shell::Shell>,
    input: PlaygroundRunInput,
    confirmed: bool,
) -> Result<PlaygroundRunView> {
    let services = Arc::clone(services(&shell)?);
    // 먼저 보는 것은 계획(설정·기록 읽기)을 하지 않으려는 것이다. 판정은 아래 `begin_playground` 가 한다.
    if uses_stt(&input) && services.dictation.is_recording() {
        return Err(CommandError::DictationBusy);
    }
    let (planned, input) = {
        let services = Arc::clone(&services);
        let input = input.clone();
        blocking(move || {
            let mic = &services.playground_mic;
            plan_in(&services.runtime, &input, &|id| mic.audio(id))
        })
        .await??
    };
    // 보관 파일이 없어져 사전 치환부터 도는 실행은 엔진을 쓰지 않는다.
    let stt = uses_stt(&input);
    let runtime = &services.runtime;
    let data_dir = runtime.paths().data_dir.clone();
    let chains = talkloft_runtime::playground::AssemblyChains::new(runtime.secrets().clone());
    let sink = talkloft_runtime::playground::RunFiles::in_data_dir(&data_dir);
    let engine_stt = Arc::clone(&services.stt);
    let replay = talkloft_runtime::replay_stt::AssemblySttReplay::new(
        &data_dir,
        runtime.secrets().clone(),
        runtime.engine().clone(),
        runtime.vad_resources().clone(),
    )
    .with_local(Arc::new(move |name: &str| {
        engine_stt.playground_local(name)
    }));
    // 받아쓰기가 이 기기 STT 를 쥐고 있으면 등록하지 않는다. 등록한 뒤에 시작한 녹음은 토큰을 울린다.
    let Some(turn) = services.stt.begin_playground(stt) else {
        return Err(CommandError::DictationBusy);
    };
    let report = planned
        .run_cancellable(
            confirmed,
            &chains,
            stt.then_some(&replay as &dyn talkloft_core::playground::SttReplay),
            &sink,
            turn.token(),
        )
        .await;
    services.stt.finish_playground(&turn);
    report.map(|r| run_view(&r)).map_err(error_of)
}

// --- 녹음 (D-69) ------------------------------------------------------------------------------

/// 끝난 녹음(메모리). 돌릴 때 `id` 로 넘긴다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PlaygroundRecorded {
    pub id: String,
    pub audio_ms: u32,
    /// 길이 상한([`crate::shell::playground_mic::LIMIT`])에서 멈췄다.
    pub capped: bool,
}

/// 녹음 길이 상한(초). 화면이 녹음 중 남은 시간을 보인다.
pub const RECORD_LIMIT_S: u32 = crate::shell::playground_mic::LIMIT.as_secs() as u32;

/// 마이크를 열어 녹음 하나를 연다. 조각은 꺼내 버린다(꺼내지 않으면 채널에 쌓인다) — 돌릴 때 녹음 전체를 다시 자른다.
fn open_recording(
    runtime: &Runtime,
    media: &crate::media::RecordingMedia,
) -> std::result::Result<Arc<dyn crate::dictation::Recording>, crate::dictation::NotStarted> {
    use talkloft_core::AudioSource as _;
    crate::media::record(media, crate::shell::ports::media_mode(runtime), || {
        let capture = runtime
            .open_capture(None)
            .map_err(crate::shell::ports::audio_not_started)?;
        let (source, _) = talkloft_audio::RecordingSource::start(&capture)
            .map_err(crate::shell::ports::audio_not_started)?;
        let source = Arc::new(source);
        let drain = Arc::clone(&source);
        tauri::async_runtime::spawn(
            async move { while let Ok(Some(_)) = drain.next_chunk().await {} },
        );
        Ok(source)
    })
}

/// 「녹음해서 돌리기」: 녹음을 시작한다. 앞 녹음은 버린다. 받아쓰기 녹음 중이면 `DictationBusy`, 마이크를 열지 못하면
/// `Microphone`(권한 없음 등, 받아쓰기 알림과 같은 까닭).
#[tauri::command]
#[specta::specta]
pub async fn playground_record_start(
    shell: tauri::State<'_, crate::shell::Shell>,
) -> Result<String> {
    use crate::shell::playground_mic::StartRefused;
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        // 같은 마이크를 둘이 열지 않는다(음량 확인은 다른 화면의 것이다).
        crate::shell::preview::close(&services.preview);
        let runtime = Arc::clone(&services.runtime);
        match services
            .playground_mic
            .start(|| open_recording(&runtime, &services.media))
        {
            Ok(id) => {
                tracing::info!("playground recording started");
                Ok(id.to_string())
            }
            Err(StartRefused::DictationBusy) => Err(CommandError::DictationBusy),
            Err(StartRefused::NotStarted(not_started)) => Err(CommandError::Microphone {
                reason: not_started.reason,
            }
            .logged(not_started.detail)),
        }
    })
    .await?
}

/// 녹음을 끝낸다(또는 상한에서 이미 멈춘 녹음을 받는다). 받아쓰기가 이겨 버렸거나 버린 녹음이면 `PlaygroundRecordingGone`.
#[tauri::command]
#[specta::specta]
pub async fn playground_record_stop(
    shell: tauri::State<'_, crate::shell::Shell>,
    id: String,
) -> Result<PlaygroundRecorded> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let id = id
            .parse::<u64>()
            .map_err(|_| CommandError::PlaygroundRecordingGone)?;
        let recorded = services
            .playground_mic
            .stop(id)
            .map_err(|_| CommandError::PlaygroundRecordingGone)?;
        tracing::info!(
            audio_ms = recorded.audio_ms(),
            capped = recorded.capped,
            "playground recording stopped"
        );
        Ok(PlaygroundRecorded {
            id: recorded.id.to_string(),
            audio_ms: u32::try_from(recorded.audio_ms()).unwrap_or(u32::MAX),
            capped: recorded.capped,
        })
    })
    .await?
}

/// 녹음을 버린다(도는 것·끝난 것). 화면을 떠날 때 부른다. 설정 창이 닫혀도 버린다(`lib.rs`).
#[tauri::command]
#[specta::specta]
pub async fn playground_record_discard(shell: tauri::State<'_, crate::shell::Shell>) -> Result<()> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || services.playground_mic.discard()).await
}

// --- 프로필로 저장 (D-69 B) -------------------------------------------------------------------------

/// 변형 하나의 회귀 지표(`prompt propose` 의 회귀 확인과 같은 항목, playground.md 「안전장치」).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PlaygroundMetrics {
    pub runs: u32,
    pub llm: u32,
    pub raw: u32,
    /// 출력 검사까지 간 응답 수. 0이면 견줄 것이 없다.
    pub responses: u32,
    pub guard_rejections: u32,
    pub answer_suspects: u32,
    /// 말투 등급 유지: 같은 등급으로 짝지은 문장 수 / 짝지은 문장 수.
    pub tone_same: u32,
    pub tone_pairs: u32,
    /// 영어 용어: 나온 수 / 셀 용어 수.
    pub term_hits: u32,
    pub term_total: u32,
}

impl From<&VariantMetrics> for PlaygroundMetrics {
    fn from(m: &VariantMetrics) -> Self {
        let n = |v: usize| u32::try_from(v).unwrap_or(u32::MAX);
        Self {
            runs: n(m.runs),
            llm: n(m.llm),
            raw: n(m.raw),
            responses: n(m.responses),
            guard_rejections: n(m.guard_rejections),
            answer_suspects: n(m.answer_suspects),
            tone_same: n(m.tone_matches),
            tone_pairs: n(m.tone_pairs),
            term_hits: n(m.term_hits),
            term_total: n(m.term_total),
        }
    }
}

/// 회귀 확인의 경고(`answers_increased`·`term_accuracy_dropped`·`not_checked`). 경고가 있어도 저장할 수 있다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PlaygroundCheckWarning {
    pub code: String,
    pub message: String,
}

impl From<&ProposalWarning> for PlaygroundCheckWarning {
    fn from(w: &ProposalWarning) -> Self {
        Self {
            code: w.code.to_owned(),
            message: w.message.clone(),
        }
    }
}

/// 저장 전 확인을 돌리기 전에 보이는 것: 고른 발화 수와 예상 호출 수.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PlaygroundSaveCheckPlan {
    pub traces: u32,
    pub estimate: PlaygroundEstimate,
}

/// 저장 전 확인 결과.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct PlaygroundSaveCheckView {
    pub traces: u32,
    pub before: PlaygroundMetrics,
    pub after: PlaygroundMetrics,
    pub warnings: Vec<PlaygroundCheckWarning>,
    pub run_id: String,
    pub file: Option<String>,
}

pub fn check_view(check: &SaveCheck) -> PlaygroundSaveCheckView {
    let run = run_view(&check.report);
    PlaygroundSaveCheckView {
        traces: u32::try_from(check.traces).unwrap_or(u32::MAX),
        before: (&check.before).into(),
        after: (&check.after).into(),
        warnings: check.warnings.iter().map(Into::into).collect(),
        run_id: run.run_id,
        file: run.file,
    }
}

/// 저장 전 확인의 계획: 시작 프로필로 받아쓴 최근 발화(최대 [`SAVE_CHECK_TRACES`] 개)를 변경 전·후로. 기록 DB 는 읽기
/// 전용, 설정은 값으로만 읽는다.
fn plan_check(
    runtime: &Runtime,
    input: &PlaygroundSaveCheckInput,
) -> Result<talkloft_core::playground::SaveCheckPlan> {
    let set = stored(runtime)?;
    let store = open_history(&runtime.paths().db_path())?;
    let traces = save_check_traces(&store, input.profile_id.as_deref(), SAVE_CHECK_TRACES)
        .map_err(|e| CommandError::HistoryStore.logged(e))?;
    let (before, after) = check_values(input);
    plan_save_check(&set, &before, &after, traces).map_err(error_of)
}

/// 저장 전 확인에 쓸 발화 수와 예상 호출 수. 부르지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn playground_save_check_plan(
    shell: tauri::State<'_, crate::shell::Shell>,
    input: PlaygroundSaveCheckInput,
) -> Result<PlaygroundSaveCheckPlan> {
    let runtime = Arc::clone(&services(&shell)?.runtime);
    blocking(move || check_plan_in(&runtime, &input)).await?
}

/// 저장 전 확인을 돌린다(설정 DB·기록 DB 에 쓰지 않는다, 결과는 `playground/runs/`). 100회를 넘으면 `confirmed` 가
/// 있어야 한다.
#[tauri::command]
#[specta::specta]
pub async fn playground_save_check(
    shell: tauri::State<'_, crate::shell::Shell>,
    input: PlaygroundSaveCheckInput,
    confirmed: bool,
) -> Result<PlaygroundSaveCheckView> {
    let services = Arc::clone(services(&shell)?);
    let plan = {
        let runtime = Arc::clone(&services.runtime);
        blocking(move || plan_check(&runtime, &input)).await??
    };
    let runtime = &services.runtime;
    let chains = talkloft_runtime::playground::AssemblyChains::new(runtime.secrets().clone());
    let sink = talkloft_runtime::playground::RunFiles::in_data_dir(&runtime.paths().data_dir);
    plan.run(confirmed, &chains, &sink, &talkloft_eval::EvalScorer)
        .await
        .map(|check| check_view(&check))
        .map_err(error_of)
}

/// 저장 창의 저장 단추. 플레이그라운드에서 설정 DB 에 쓰는 것은 이 명령뿐이다(D-69 「실험 값은 저장하지 않는다」).
#[tauri::command]
#[specta::specta]
pub async fn playground_save(
    shell: tauri::State<'_, crate::shell::Shell>,
    input: PlaygroundSaveInput,
) -> Result<PlaygroundSaved> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let platform = services.platform;
        let saved = save::save_with(
            |make| services.write_settings_playground(make),
            &input,
            platform,
        );
        tracing::info!(
            target_kind = ?input.target,
            include_common = input.include_common,
            saved = matches!(saved, Ok(PlaygroundSaved::Saved { .. })),
            "playground saved to a profile"
        );
        saved
    })
    .await?
}
