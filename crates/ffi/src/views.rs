//! Kotlin 화면이 읽는 평범한 레코드(D-72 「설정 읽기」). 내용이 아닌 것만 싣는다 — 프로필 이름·말투, 사전 용어·
//! 치환(사용자 파일이라 가리지 않는다, config.md 와 같은 기준), 기기 설정 칸, 키 상태(값 없음). 프로필 지시문
//! (`llm.instructions`, 프롬프트 사용자 층)은 내용이라 싣지 않는다.
//!
//! 레코드는 Kotlin `data class` 라 `toString()` 이 모든 필드를 찍는다. 내용을 뜻하는 이름의 `String` 필드는
//! `scripts/check-ffi-sensitive.sh` 가 생성 Kotlin 에서 막는다.

use talkloft_config::config_file::SttMode;
use talkloft_config::{ConfigSet, SecretRef};
use talkloft_host::{KeyProblem, ReloadOutcome, Secrets, StartupReport};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProfileView {
    pub id: String,
    /// 보일 이름. 없으면 `id`.
    pub name: String,
    pub enabled: bool,
    /// 말투(`minimal`·`casual`·`polished` 또는 사용자 스타일). 없으면 기본 따름.
    pub style: Option<String>,
    /// 프로필 몫의 `default` 가 이 프로필이다.
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReplacementView {
    /// 찾을 문자열(설정의 `match`). 사전의 자연 키다.
    pub pattern: String,
    pub to: String,
    pub regex: bool,
    pub particles: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DictionaryView {
    pub terms: Vec<String>,
    pub replacements: Vec<ReplacementView>,
}

/// 기기 설정 가운데 Android 가 쓰는 칸(D-72). 데스크톱 전용 키(단축키, 출력 방식)는 싣지 않는다.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DeviceSettingsView {
    /// `stt.mode`(`local`·`remote_first`·`remote_only`).
    pub stt_mode: String,
    /// `stt.remote`(원격 STT 제공자 ID).
    pub stt_remote: Option<String>,
    /// `stt.language`. 없으면 자동 감지.
    pub stt_language: Option<String>,
    /// `llm.chain`(끝의 `raw` 는 적지 않는다).
    pub llm_chain: Vec<String>,
    /// `ui.language`(`system`·`ko`·`en`).
    pub ui_language: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum KeySource {
    /// `keychain:<이름>` — `SecretStore` 콜백. 화면에서 넣고 지운다.
    Keychain,
    /// `env:<변수>` — Android 에서는 늘 「없음」이다(D-72).
    Env,
}

/// API 키가 있는가. 값이나 그 일부는 싣지 않는다. 「읽지 못함」의 OS 사유는 Rust 로그에만 남긴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum KeyState {
    Present,
    /// 항목이 없거나 비었다.
    Missing,
    /// 저장소가 잠겼거나 Keystore 키를 잃는 등 읽지 못했다. 「없음」과 갈라 둔다 — 사용자가 이미 넣은 키를 다시
    /// 넣으려 하지 않게.
    Unreadable,
}

/// LLM 제공자와 원격 STT 제공자(`stt.remote`)가 참조하는 키 하나. 데스크톱 설정 화면의 `api_key_status` 와 같은 규칙이다.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ApiKeyView {
    /// 참조 이름(`keychain:anthropic` 의 `anthropic`).
    pub name: String,
    pub source: KeySource,
    /// 이 키를 쓰는 제공자 ID.
    pub providers: Vec<String>,
    pub state: KeyState,
}

/// 열 때 알릴 것.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StartupView {
    /// 이번에 설정 DB 를 새로 만들어 처음 값을 넣었다(첫 실행 안내, D-75).
    pub settings_created: bool,
    /// 저장된 설정의 경고가 걸린 키 경로. 문장은 싣지 않는다.
    pub warning_paths: Vec<String>,
    /// 키를 얻지 못한 제공자 ID.
    pub key_problem_providers: Vec<String>,
}

/// 쓰기 경로로 설정을 바꾼 결과. 값은 이미 커밋됐다.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SettingsWriteResult {
    /// 실행 중 구성을 새 설정으로 바꿨다. `false` 면 커밋한 설정으로 구성을 만들지 못해 이전 구성을 계속 쓴다.
    pub applied: bool,
    /// `applied` 가 `false` 인 까닭(`TalkloftError.Config` 의 `code` 와 같은 값). 바꿨으면 없다.
    pub assembly_code: Option<String>,
    pub warning_paths: Vec<String>,
    pub key_problem_providers: Vec<String>,
}

/// API 키를 지운 결과.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ApiKeyDeleted {
    /// 지웠으면 `true`, 원래 없었으면 `false`.
    pub deleted: bool,
    /// 지운 뒤 다시 만든 구성.
    pub write: SettingsWriteResult,
}

/// 설정 칸 하나의 값. 기기 설정과 프로필 본문의 칸에 쓴다.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum SettingValue {
    /// 「없음」·「자동 감지」(`null` 도 사용자 값으로 저장한다).
    Null,
    Bool {
        value: bool,
    },
    Integer {
        value: i64,
    },
    Number {
        value: f64,
    },
    Text {
        value: String,
    },
    TextList {
        values: Vec<String>,
    },
}

impl SettingValue {
    pub(crate) fn into_json(self) -> serde_json::Value {
        use serde_json::Value;
        match self {
            Self::Null => Value::Null,
            Self::Bool { value } => Value::Bool(value),
            Self::Integer { value } => Value::from(value),
            Self::Number { value } => serde_json::Number::from_f64(value)
                .map(Value::Number)
                .unwrap_or(Value::Null),
            Self::Text { value } => Value::String(value),
            Self::TextList { values } => {
                Value::Array(values.into_iter().map(Value::String).collect())
            }
        }
    }
}

/// 치환 규칙 하나를 더하거나 바꿀 때.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReplacementInput {
    pub pattern: String,
    pub to: String,
    pub regex: bool,
    pub particles: bool,
}

pub(crate) fn profiles(set: &ConfigSet) -> Vec<ProfileView> {
    let default = set.profiles.default.as_deref();
    set.profiles
        .profiles
        .iter()
        .map(|p| ProfileView {
            id: p.id.clone(),
            name: p.display_name().to_owned(),
            enabled: p.enabled,
            style: p.llm.style.clone(),
            is_default: default == Some(p.id.as_str()),
        })
        .collect()
}

pub(crate) fn dictionary(set: &ConfigSet) -> DictionaryView {
    DictionaryView {
        terms: set.dictionary.vocabulary.clone(),
        replacements: set
            .dictionary
            .replacements
            .iter()
            .map(|r| ReplacementView {
                pattern: r.pattern.clone(),
                to: r.to.clone(),
                regex: r.regex,
                particles: r.particles,
            })
            .collect(),
    }
}

pub(crate) fn device_settings(
    set: &ConfigSet,
    ui: &talkloft_config::config_file::UiConfig,
) -> DeviceSettingsView {
    let stt = &set.config.stt;
    DeviceSettingsView {
        stt_mode: stt_mode_name(stt.mode),
        stt_remote: stt.remote.clone(),
        // 실제 요청 언어: 생략이면 주 언어 팩의 것(D-76). 1판 화면처럼 기본이면 `ko`, 자동 감지면 `None`.
        stt_language: set.stt_language(None, &set.resolve_language(None).layer),
        llm_chain: set.config.llm.chain.clone(),
        ui_language: snake_name(&ui.language),
    }
}

fn stt_mode_name(mode: SttMode) -> String {
    snake_name(&mode)
}

/// serde 이름(`remote_first`). 설정 파일에 적는 글자와 같다.
fn snake_name<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// 데스크톱 `settings_screen::api_key_status` 와 같은 규칙: LLM 제공자와 원격 STT 제공자(기기 `stt.remote` 와 원격을
/// 쓰는 경로가 가리키는 원격, 프로필 `stt.remote` 포함 — D-73 [`ConfigSet::stt_remotes_in_use`])가 참조하는 키를
/// 참조별로 모아 읽어 본다. 값은 읽어 보기만 하고 버린다. 두 벌이 갈라지지 않게 host 로 모으는 일은 B2 몫이다.
pub(crate) fn api_keys(set: &ConfigSet, secrets: &Secrets) -> Vec<ApiKeyView> {
    let config = &set.config;
    let llm = config
        .llm
        .providers
        .iter()
        .filter_map(|(id, p)| p.api_key.as_ref().map(|r| (id, r)));
    let mut remotes = set.stt_remotes_in_use();
    remotes.extend(config.stt.remote.clone());
    let remote: Vec<(&String, &SecretRef)> = config
        .stt
        .providers
        .iter()
        .filter(|(id, _)| remotes.contains(*id))
        .filter_map(|(id, p)| p.api_key.as_ref().map(|r| (id, r)))
        .collect();
    let mut keys: Vec<(SecretRef, ApiKeyView)> = Vec::new();
    for (id, reference) in llm.chain(remote) {
        if let Some((_, view)) = keys.iter_mut().find(|(r, _)| r == reference) {
            view.providers.push(id.clone());
            continue;
        }
        let (name, source) = match reference {
            SecretRef::Keychain(name) => (name.clone(), KeySource::Keychain),
            SecretRef::Env(name) => (name.clone(), KeySource::Env),
        };
        let state = match secrets.resolve(reference) {
            Ok(_) => KeyState::Present,
            Err(
                talkloft_host::SecretError::MissingKeychain { .. }
                | talkloft_host::SecretError::MissingEnv { .. },
            ) => KeyState::Missing,
            Err(error) => {
                tracing::warn!(error = %error, "API 키를 읽지 못했다");
                KeyState::Unreadable
            }
        };
        let view = ApiKeyView {
            name,
            source,
            providers: vec![id.clone()],
            state,
        };
        keys.push((reference.clone(), view));
    }
    keys.into_iter().map(|(_, view)| view).collect()
}

fn key_problem_providers(problems: &[KeyProblem]) -> Vec<String> {
    problems.iter().map(|p| p.provider.clone()).collect()
}

fn warning_paths(warnings: &[talkloft_config::Diagnostic]) -> Vec<String> {
    warnings.iter().map(|d| d.path.to_string()).collect()
}

pub(crate) fn startup(report: &StartupReport) -> StartupView {
    StartupView {
        settings_created: report.settings_created,
        warning_paths: warning_paths(&report.warnings),
        key_problem_providers: key_problem_providers(&report.key_problems),
    }
}

pub(crate) fn write_result(outcome: &ReloadOutcome) -> SettingsWriteResult {
    SettingsWriteResult {
        applied: outcome.applied,
        assembly_code: outcome.assembly_error.as_ref().map(
            |e| match crate::error::assembly_error(e) {
                crate::error::TalkloftError::Config { code, .. } => code,
                other => other.to_string(),
            },
        ),
        warning_paths: warning_paths(&outcome.diagnostics.0),
        key_problem_providers: key_problem_providers(&outcome.key_problems),
    }
}
