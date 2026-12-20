//! Kotlin 에 넘기는 오류(D-72 「오류 꼴」). 갈래와 기계용 `code` 만 싣고 문장은 싣지 않는다 — 화면 문구는 Kotlin 이
//! 코드로 고르고, Rust 오류 문장은 Rust 로그에만 남긴다(D-70 「백엔드는 문장 대신 구조를 넘긴다」). 받아쓴 내용·
//! 선택 텍스트·API 키는 어느 갈래에도 싣지 않는다. 코드 목록은 docs/guides/design/ffi.md 「오류」가 원본이다.

use talkloft_config::Diagnostics;
use talkloft_config::settings::EditError;
use talkloft_host::settings::WriteError;
use talkloft_host::{AssemblyError, HostError, SecretError, SettingsReadError, SettingsWriteError};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum TalkloftError {
    /// 설정 검증·쓰기 거절. `key_path` 는 거절된 칸(`stt.language`, `profiles[0].llm.style`)이고 모르면 빈 글이다.
    #[error("config: {code} at `{key_path}`")]
    Config { code: String, key_path: String },
    /// 설정 DB·기록 DB·데이터 폴더·기기 ID 를 다루지 못했다.
    #[error("storage: {code}")]
    Storage { code: String },
    /// STT·LLM·동기화 서버 요청의 실패 분류(작업 C·D 가 채운다).
    #[error("network: {kind}")]
    Network { kind: String },
    /// API 키를 읽지·쓰지 못했다. `reference` 는 `keychain:<이름>` 꼴이다(값은 없다).
    #[error("auth: {reference}")]
    Auth { reference: String },
    /// 받아쓰기를 시작할 수 없다: `no_stt`·`no_local_stt`·`vad_failed`·`busy`(ffi.md 「오류」).
    #[error("not ready: {reason}")]
    NotReady { reason: String },
    /// 동기화 실패(작업 D).
    #[error("sync: {code}")]
    Sync { code: String },
    /// 설정은 바뀌었는데 릴레이 토큰이 없다: `relay_not_applied`(앱이 설정을 적용하지 못함, `reason` 은 구성 오류 코드, `provider` 는 그 제공자 ID)·
    /// `relay_token_not_stored`(보안 저장소에 넣지 못함). `keys_removed` 는 `api_key` 를 지운 제공자의 키 경로,
    /// `replaced_other` 는 `RelayUseView` 와 같은 뜻이다.
    #[error("relay unfinished: {code}")]
    RelayUnfinished {
        code: String,
        reason: Option<String>,
        provider: Option<String>,
        keys_removed: Vec<String>,
        replaced_other: bool,
    },
    /// 릴레이 토큰을 필수 키로 쓰는 다른 주소의 제공자가 있다. 아무것도 바꾸지 않았다. `providers` 는 제공자 ID.
    #[error("relay key required")]
    RelayKeyRequired { providers: Vec<String> },
    /// 녹음 중에 취소한 세션을 `finish` 했다.
    #[error("cancelled")]
    Cancelled,
    /// 내부 오류(잡힌 패닉 포함). 그 `TalkloftCore` 는 다시 연다.
    #[error("internal: {code}")]
    Internal { code: String },
}

impl TalkloftError {
    fn config(code: &str, key_path: impl ToString) -> Self {
        Self::Config {
            code: code.to_owned(),
            key_path: key_path.to_string(),
        }
    }

    fn storage(code: &str) -> Self {
        Self::Storage {
            code: code.to_owned(),
        }
    }

    pub(crate) fn internal(code: &str) -> Self {
        Self::Internal {
            code: code.to_owned(),
        }
    }

    pub(crate) fn not_ready(reason: &str) -> Self {
        Self::NotReady {
            reason: reason.to_owned(),
        }
    }

    pub(crate) fn desktop_only(key_path: impl ToString) -> Self {
        Self::config("desktop_only", key_path)
    }
}

/// 첫 오류의 키 경로. 오류가 없으면(경고뿐) 빈 글.
fn first_error_path(diagnostics: &Diagnostics) -> String {
    diagnostics
        .errors()
        .next()
        .map(|d| d.path.to_string())
        .unwrap_or_default()
}

/// Rust 문장을 로그에 남기고 구조만 넘긴다.
fn logged<E: std::fmt::Display>(error: &E, mapped: TalkloftError) -> TalkloftError {
    tracing::warn!(error = %error, code = %mapped, "ffi 호출이 실패했다");
    mapped
}

impl From<HostError> for TalkloftError {
    fn from(error: HostError) -> Self {
        let mapped = match &error {
            HostError::Settings(unreadable) => Self::Storage {
                code: format!("settings_{}", unreadable.kind.as_str()),
            },
            HostError::DataDir { .. } => Self::storage("data_dir"),
            HostError::Store(_) => Self::storage("history_db"),
            HostError::Device(_) => Self::storage("device_id"),
            HostError::Assembly(assembly) => assembly_error(assembly),
        };
        logged(&error, mapped)
    }
}

pub(crate) fn assembly_error(error: &AssemblyError) -> TalkloftError {
    let key_path = match error {
        AssemblyError::UnknownLlmProvider(_) => String::new(),
        AssemblyError::LlmProvider { provider, .. } => format!("llm.providers.{provider}"),
        AssemblyError::UnknownRemoteStt(_) => "stt.remote".to_owned(),
        AssemblyError::RemoteStt { provider, .. } => format!("stt.providers.{provider}"),
    };
    TalkloftError::config(error.code(), key_path)
}

impl From<SettingsWriteError> for TalkloftError {
    fn from(error: SettingsWriteError) -> Self {
        let mapped = match &error {
            SettingsWriteError::NoDatabase => Self::internal("no_settings_db"),
            SettingsWriteError::Write(write) => write_error(write),
        };
        logged(&error, mapped)
    }
}

fn write_error(error: &WriteError) -> TalkloftError {
    match error {
        WriteError::Stored(_) => TalkloftError::storage("settings_unreadable"),
        WriteError::Store(_) => TalkloftError::storage("settings_db"),
        WriteError::Invalid(diagnostics) => {
            TalkloftError::config("invalid", first_error_path(diagnostics))
        }
        WriteError::Edit(edit) => edit_error(edit),
        WriteError::Rejected(_) => TalkloftError::config("rejected", ""),
        WriteError::UnknownChange(_) | WriteError::BadChange(_) => {
            TalkloftError::config("unknown_change", "")
        }
    }
}

fn edit_error(error: &EditError) -> TalkloftError {
    match error {
        EditError::NotAKey { path } => TalkloftError::config("not_a_key", path),
        EditError::NotAMap { path } => TalkloftError::config("not_a_map", path),
        EditError::NotAList { path } => TalkloftError::config("not_a_list", path),
        EditError::NoProfile => TalkloftError::config("no_profile", ""),
        EditError::ProfileExists => TalkloftError::config("profile_exists", ""),
        EditError::NoReplacement => TalkloftError::config("no_replacement", ""),
        EditError::ReplacementExists => TalkloftError::config("replacement_exists", ""),
        EditError::NoLanguagePack(_) => TalkloftError::config("no_language_pack", ""),
    }
}

impl From<SettingsReadError> for TalkloftError {
    fn from(error: SettingsReadError) -> Self {
        let mapped = match &error {
            SettingsReadError::NoDatabase => Self::internal("no_settings_db"),
            SettingsReadError::Stored(_) => Self::storage("settings_unreadable"),
            SettingsReadError::Store(_) => Self::storage("settings_db"),
        };
        logged(&error, mapped)
    }
}

impl From<SecretError> for TalkloftError {
    fn from(error: SecretError) -> Self {
        if let Some(code) = error.screen_code() {
            return logged(&error, Self::config(code, ""));
        }
        let mapped = match &error {
            SecretError::EmptyName => Self::config("empty_key_name", ""),
            SecretError::EmptyKey => Self::config("empty_key", ""),
            // 위에서 코드로 냈다.
            SecretError::OtherServer { .. } => Self::config("token_other_server", ""),
            SecretError::Reserved { .. } => Self::config("secret_name_reserved", ""),
            SecretError::MissingKeychain { name } | SecretError::Store { name, .. } => Self::Auth {
                reference: format!("keychain:{name}"),
            },
            SecretError::MissingEnv { name } | SecretError::EnvNotUnicode { name } => Self::Auth {
                reference: format!("env:{name}"),
            },
        };
        logged(&error, mapped)
    }
}

impl From<tokio::task::JoinError> for TalkloftError {
    fn from(error: tokio::task::JoinError) -> Self {
        let code = if error.is_panic() {
            "panic"
        } else {
            "cancelled_task"
        };
        logged(&error, Self::internal(code))
    }
}
