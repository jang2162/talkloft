//! 설정 화면 「음성 인식(STT) 방식」(config.md 「설정 화면: 음성 인식(STT) 방식」, D-55): 기본 방식 ↔ `stt.mode`,
//! 원격 서버 칸(주소·모델·키 사용), 연결 확인, 그리고 프로필 편집의 STT 방식 칸이 같이 쓰는 방식 이름.
//!
//! 화면에서 고치는 원격 제공자는 `stt.remote` 가 가리키는 것 하나다. 없으면 주소와 모델을 한 쓰기로 저장하며
//! `stt.providers.remote`(겹치면 `remote-2`…)를 만들고 `stt.remote` 를 쓴다. `timeout_ms`·`vocabulary`·다른 원격 제공자는
//! 가져오기로 고친다.
//!
//! 네트워크는 「연결 확인」을 누를 때만 쓴다(구현 안내 규칙 11). 로그에는 결과의 분류와 상태 코드만 남긴다 — 주소·키는
//! 싣지 않는다(규칙 3).

use std::fmt;

use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use specta::Type;
use talkloft_config::config_file::{SttMode, SttProviderConfig, SttProviderType};
use talkloft_config::settings::Change;
use talkloft_config::{ConfigSet, KeyPath, SecretRef};
use talkloft_llm::SttCheck;
use talkloft_runtime::settings::LoadedSettings;

use super::{FieldError, FieldErrorCode};

/// 화면이 처음 만드는 원격 제공자의 ID. 그 이름의 제공자가 이미 있으면(가져온 것) `remote-2` 부터 번호를 붙인다.
pub const REMOTE_PROVIDER: &str = "remote";
/// 「키 사용」을 켜면 쓰는 키 참조(`keychain:remote-stt`). 키는 API 키 절에서 넣는다.
pub const REMOTE_KEY: &str = "remote-stt";

/// 화면의 STT 방식 셋(D-55). 값은 기기 설정·프로필의 `stt.mode` 다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SpeechMode {
    /// 「이 기기만」(`local`, 내장 기본값).
    Local,
    /// 「원격 먼저, 실패하면 이 기기」.
    RemoteFirst,
    /// 「원격만」.
    RemoteOnly,
}

impl SpeechMode {
    pub fn uses_remote(self) -> bool {
        self != Self::Local
    }

    fn value(self) -> &'static str {
        SttMode::from(self).as_str()
    }
}

impl From<SttMode> for SpeechMode {
    fn from(mode: SttMode) -> Self {
        match mode {
            SttMode::Local => Self::Local,
            SttMode::RemoteFirst => Self::RemoteFirst,
            SttMode::RemoteOnly => Self::RemoteOnly,
        }
    }
}

impl From<SpeechMode> for SttMode {
    fn from(mode: SpeechMode) -> Self {
        match mode {
            SpeechMode::Local => Self::Local,
            SpeechMode::RemoteFirst => Self::RemoteFirst,
            SpeechMode::RemoteOnly => Self::RemoteOnly,
        }
    }
}

// --- 화면 값 ------------------------------------------------------------------------------------

/// `stt.remote` 가 가리키는 원격 제공자.
#[derive(Clone, PartialEq, Eq, Serialize, Type)]
pub struct RemoteSttView {
    pub id: String,
    /// 사용자 앞에 보이는 값이라 그대로 싣는다. `Debug` 는 가린다(`user:pass@` 가 있을 수 있다).
    pub base_url: Option<String>,
    pub model: Option<String>,
    /// `api_key` 참조 이름(`keychain:<이름>`·`env:<변수>`). 없으면 키를 쓰지 않는다.
    pub key: Option<String>,
    /// 키가 환경 변수(`env:`)면 화면에서 넣지 않는다.
    pub key_env: bool,
    /// 사전 용어를 `prompt` 에 싣는가(`vocabulary`, 생략하면 거짓, D-55). 전송 표시가 「사전 용어」를 넣을지 정한다.
    pub vocabulary: bool,
    /// 주소의 호스트(전송 표시의 「<호스트>로 전송된다」). 읽을 수 없는 주소면 `None`.
    pub host: Option<String>,
    /// 주소가 루프백(이 기기의 서버)인가.
    pub loopback: bool,
}

impl fmt::Debug for RemoteSttView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemoteSttView")
            .field("id", &self.id)
            .field("base_url", &self.base_url.as_ref().map(|_| "<redacted>"))
            .field("model", &self.model)
            .field("key", &self.key)
            .field("key_env", &self.key_env)
            .field("vocabulary", &self.vocabulary)
            .field("host", &self.host.as_ref().map(|_| "<redacted>"))
            .field("loopback", &self.loopback)
            .finish()
    }
}

/// 자기 방식을 가진 프로필(`profiles.*.stt.mode`). 기본 방식 칸을 따르지 않는다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ProfileSpeechView {
    pub id: String,
    /// 보일 이름(`name`, 없으면 `id`).
    pub name: String,
    /// 저장된 이름이 그 `id` 의 기본 YAML 이름 그대로다. 설정 창은 그때 화면 언어의 이름을 보인다(D-70 「기본 프로필 이름」).
    pub name_is_default: bool,
    pub mode: SpeechMode,
}

/// 「음성 인식(STT) 방식」 칸들의 지금 값. 보안 저장소는 읽지 않는다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SpeechView {
    /// 기본 방식(`stt.mode`, 없으면 「이 기기만」).
    pub mode: SpeechMode,
    /// `stt.mode` 를 저장했는가(「이 기기만」은 키를 지운다).
    pub mode_stored: bool,
    /// `stt.remote` 가 가리키는 원격 제공자. 없거나 원격 꼴이 아니면 `None`.
    pub remote: Option<RemoteSttView>,
    /// `stt.default` 모델 파일을 받아 검증까지 했는가(「원격 먼저」의 「원격이 실패하면 받아쓰지 못한다」). 카탈로그
    /// 모델이 아니거나 읽지 않았으면 `None` — 명령이 [`mark_default_model_ready`] 로 채운다.
    pub default_model_ready: Option<bool>,
    pub profiles: Vec<ProfileSpeechView>,
}

pub fn speech_view(loaded: &LoadedSettings) -> SpeechView {
    let set = &loaded.set;
    let stt = &set.config.stt;
    let mode_stored = loaded
        .settings
        .config
        .get("stt")
        .and_then(Value::as_object)
        .is_some_and(|stt| stt.contains_key("mode"));
    SpeechView {
        mode: stt.mode.into(),
        mode_stored,
        remote: remote_provider(set).map(|(id, p)| remote_view(id, p)),
        default_model_ready: None,
        profiles: set
            .profiles
            .profiles
            .iter()
            .filter_map(|p| {
                p.stt.mode.map(|mode| ProfileSpeechView {
                    id: p.id.clone(),
                    name: p.name.clone().unwrap_or_else(|| p.id.clone()),
                    name_is_default: crate::default_profile_name::is_default_name(
                        &p.id,
                        p.name.as_deref(),
                    ),
                    mode: mode.into(),
                })
            })
            .collect(),
    }
}

/// `stt.default` 가 카탈로그 모델이면 그 파일을 받아 두었는지 채운다. `ready` 는 모델 저장소를 읽는다(명령이 넘긴다).
pub fn mark_default_model_ready(
    view: &mut SpeechView,
    set: &ConfigSet,
    ready: impl Fn(
        &talkloft_engine::catalog::CatalogModel,
        &talkloft_engine::catalog::ModelFile,
    ) -> bool,
) {
    let stt = &set.config.stt;
    view.default_model_ready = stt
        .providers
        .get(&stt.default)
        .filter(|p| p.model_path.is_none())
        .and_then(|p| {
            crate::model_setup::catalog_target(p.model.as_deref(), p.quant.as_deref()).ok()
        })
        .map(|(model, file)| ready(model, file));
}

/// `stt.remote` 가 가리키는 원격 종류 제공자(`openai_compatible`·`deepgram`·`elevenlabs`, D-73). 없거나 원격 종류가
/// 아니면 `None`. 원격 방식을 저장할 수 있는가(「원격 서버를 먼저 저장한다」)와 연결 확인이 이것을 본다.
pub fn remote_target(set: &ConfigSet) -> Option<(&str, &SttProviderConfig)> {
    let id = set.config.stt.remote.as_deref()?;
    let provider = set
        .config
        .stt
        .providers
        .get(id)
        .filter(|p| p.kind.is_remote())?;
    Some((id, provider))
}

/// `stt.remote` 가 가리키는 「내 서버」(`openai_compatible`) 제공자. 화면의 주소·모델·키 사용 칸은 이 꼴만 고친다
/// (클라우드 칸은 D-73 작업 F). 없거나 그 꼴이 아니면 `None`.
pub fn remote_provider(set: &ConfigSet) -> Option<(&str, &SttProviderConfig)> {
    let id = set.config.stt.remote.as_deref()?;
    let provider = set
        .config
        .stt
        .providers
        .get(id)
        .filter(|p| p.kind == SttProviderType::OpenaiCompatible)?;
    Some((id, provider))
}

fn remote_view(id: &str, provider: &SttProviderConfig) -> RemoteSttView {
    let (key, key_env) = match &provider.api_key {
        Some(SecretRef::Keychain(name)) => (Some(name.clone()), false),
        Some(SecretRef::Env(name)) => (Some(name.clone()), true),
        None => (None, false),
    };
    let base_url = provider.base_url.clone();
    RemoteSttView {
        id: id.to_owned(),
        host: base_url.as_deref().and_then(talkloft_llm::url_host),
        loopback: base_url
            .as_deref()
            .is_some_and(talkloft_llm::is_loopback_url),
        base_url,
        model: provider.model.clone(),
        key,
        key_env,
        vocabulary: provider.sends_vocabulary(),
    }
}

// --- 칸 하나 바꾸기 ---------------------------------------------------------------------------

/// 「음성 인식(STT) 방식」 칸 하나에서 바꾼 것.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SpeechEdit {
    /// 기본 방식. 「이 기기만」은 `stt.mode` 를 지운다. 원격 서버가 없으면 원격 방식은 저장하지 않는다.
    SetMode { mode: SpeechMode },
    /// 원격 서버 주소와 모델을 함께 저장한다. 원격 제공자가 없으면 만들고 `stt.remote` 를 같은 쓰기에서 쓴다.
    SetServer { base_url: String, model: String },
    /// 원격 제공자의 주소 하나.
    SetBaseUrl { base_url: String },
    /// 원격 제공자의 모델 이름 하나.
    SetModel { model: String },
    /// 「키 사용」. 켜면 `api_key: keychain:remote-stt`, 끄면 참조만 지운다(보안 저장소의 키는 API 키 절에서 지운다).
    SetUseKey { on: bool },
}

pub const MODE_KEY: &str = "stt.mode";
pub const REMOTE_KEY_PATH: &str = "stt.remote";

/// 칸에서 바꾼 것을 쓰기 경로의 바꿀 것으로. 화면에서 바로 알 수 있는 오류(원격 서버 없이 원격 방식, 빈 모델, 읽을 수
/// 없는 주소)는 여기서 거른다.
pub fn speech_change(
    edit: &SpeechEdit,
    loaded: &LoadedSettings,
) -> Result<Change, Vec<FieldError>> {
    let set = |dotted: &str, value: Value| Change::SetKey {
        path: KeyPath::parse(dotted),
        value,
    };
    let refuse = |dotted: &str, code: FieldErrorCode| Err(vec![FieldError::config(dotted, code)]);
    let remote = remote_provider(&loaded.set).map(|(id, _)| id.to_owned());
    let field = |id: &str, key: &str| format!("stt.providers.{id}.{key}");
    Ok(match edit {
        SpeechEdit::SetMode { mode } => match (mode, remote_target(&loaded.set)) {
            (SpeechMode::Local, _) => Change::RemoveKey {
                path: KeyPath::parse(MODE_KEY),
            },
            (_, None) => return refuse(MODE_KEY, FieldErrorCode::NoRemoteServer),
            (mode, Some(_)) => set(MODE_KEY, json!(mode.value())),
        },
        SpeechEdit::SetServer { base_url, model } => {
            let base_url = match super::llm::base_url(base_url) {
                Ok(url) => url,
                Err(code) => {
                    let id = remote.as_deref().unwrap_or(REMOTE_PROVIDER);
                    return refuse(&field(id, "base_url"), code);
                }
            };
            let model = match super::llm::model_name(model) {
                Ok(model) => model,
                Err(code) => {
                    let id = remote.as_deref().unwrap_or(REMOTE_PROVIDER);
                    return refuse(&field(id, "model"), code);
                }
            };
            match &remote {
                Some(id) => Change::Batch(vec![
                    set(&field(id, "base_url"), json!(base_url)),
                    set(&field(id, "model"), json!(model)),
                ]),
                None => {
                    let id = new_remote_id(loaded);
                    let mut definition = Map::new();
                    definition.insert("type".into(), json!("openai_compatible"));
                    definition.insert("base_url".into(), json!(base_url));
                    definition.insert("model".into(), json!(model));
                    Change::Batch(vec![
                        set(&format!("stt.providers.{id}"), Value::Object(definition)),
                        set(REMOTE_KEY_PATH, json!(id)),
                    ])
                }
            }
        }
        SpeechEdit::SetBaseUrl { base_url } => {
            let Some(id) = &remote else {
                return refuse(REMOTE_KEY_PATH, FieldErrorCode::NoRemoteServer);
            };
            match super::llm::base_url(base_url) {
                Ok(url) => set(&field(id, "base_url"), json!(url)),
                Err(code) => return refuse(&field(id, "base_url"), code),
            }
        }
        SpeechEdit::SetModel { model } => {
            let Some(id) = &remote else {
                return refuse(REMOTE_KEY_PATH, FieldErrorCode::NoRemoteServer);
            };
            match super::llm::model_name(model) {
                Ok(model) => set(&field(id, "model"), json!(model)),
                Err(code) => return refuse(&field(id, "model"), code),
            }
        }
        SpeechEdit::SetUseKey { on } => {
            let Some(id) = &remote else {
                return refuse(REMOTE_KEY_PATH, FieldErrorCode::NoRemoteServer);
            };
            if *on {
                set(
                    &field(id, "api_key"),
                    json!(format!("keychain:{REMOTE_KEY}")),
                )
            } else {
                Change::RemoveKey {
                    path: KeyPath::parse(&field(id, "api_key")),
                }
            }
        }
    })
}

/// 원격 서버가 없을 때 원격 방식을 고르면 칸 옆에 보이는 말(화면 단계 오류).
pub const NO_REMOTE_SERVER: &str = "원격 서버 주소와 모델을 먼저 저장한다";

/// 새 원격 제공자 ID: `remote`, 그 이름의 STT 제공자가 이미 있으면 `remote-2`, `remote-3`…
fn new_remote_id(loaded: &LoadedSettings) -> String {
    let providers = &loaded.set.config.stt.providers;
    std::iter::once(REMOTE_PROVIDER.to_owned())
        .chain((2..).map(|n| format!("{REMOTE_PROVIDER}-{n}")))
        .find(|id| !providers.contains_key(id))
        .expect("끝없는 후보 중 하나는 비어 있다")
}

// --- 연결 확인 ------------------------------------------------------------------------------------

/// 연결 확인 결과(config.md 「설정 화면: 음성 인식(STT) 방식」). 화면이 문구를 고른다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RemoteCheck {
    /// 「연결됨(걸린 시간)」.
    Connected { elapsed_ms: u32 },
    /// 「인증 실패」(401·403).
    AuthFailed { status: u16 },
    /// 「경로가 없음」(404): 주소에 `/v1` 까지 적었는지.
    NotFound,
    /// 「서버 오류(상태 코드)」.
    ServerError { status: u16 },
    /// 「연결 실패」.
    ConnectFailed,
    /// 「시간 초과」.
    TimedOut,
    /// 「응답 모양이 다름」.
    MalformedResponse,
    /// 「키가 없음」: 키 사용을 켰는데 키를 넣지 않았다(읽지 못한 것 포함).
    MissingKey,
    /// 주소가 `http(s)` 주소가 아니다.
    InvalidAddress,
    /// 원격 서버를 저장하지 않았다.
    NotConfigured,
}

impl RemoteCheck {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Connected { .. } => "connected",
            Self::AuthFailed { .. } => "auth_failed",
            Self::NotFound => "not_found",
            Self::ServerError { .. } => "server_error",
            Self::ConnectFailed => "connect_failed",
            Self::TimedOut => "timed_out",
            Self::MalformedResponse => "malformed_response",
            Self::MissingKey => "missing_key",
            Self::InvalidAddress => "invalid_address",
            Self::NotConfigured => "not_configured",
        }
    }

    fn status(&self) -> Option<u16> {
        match self {
            Self::AuthFailed { status } | Self::ServerError { status } => Some(*status),
            Self::NotFound => Some(404),
            _ => None,
        }
    }
}

impl From<SttCheck> for RemoteCheck {
    fn from(check: SttCheck) -> Self {
        match check {
            SttCheck::Connected(elapsed) => Self::Connected {
                elapsed_ms: u32::try_from(elapsed.as_millis()).unwrap_or(u32::MAX),
            },
            SttCheck::AuthFailed(status) => Self::AuthFailed { status },
            SttCheck::NotFound => Self::NotFound,
            SttCheck::ServerError(status) => Self::ServerError { status },
            SttCheck::ConnectFailed => Self::ConnectFailed,
            SttCheck::TimedOut => Self::TimedOut,
            SttCheck::MalformedResponse => Self::MalformedResponse,
            SttCheck::MissingKey => Self::MissingKey,
            SttCheck::InvalidAddress => Self::InvalidAddress,
        }
    }
}

/// 저장된 설정(원격 제공자·`stt.language`·키)으로 연결을 확인한다. 누를 때만 부른다(규칙 11). `key` 는 부르는 쪽이
/// 키 참조를 해석한 값이다(참조가 없거나 읽지 못했으면 `None`).
pub async fn check_remote(set: &ConfigSet, key: Option<SecretString>) -> RemoteCheck {
    let Some((_, provider)) = remote_target(set) else {
        return RemoteCheck::NotConfigured;
    };
    let language = set.stt_language(None, &set.resolve_language(None).layer);
    let language = language.as_deref();
    let check = RemoteCheck::from(talkloft_llm::check_connection(provider, language, key).await);
    tracing::info!(
        outcome = check.kind(),
        status = check.status(),
        "remote stt connection checked"
    );
    check
}

#[cfg(test)]
mod tests;
