//! 릴레이 연결·끊기(D-74 「기기 쪽 설정과 화면」). 데스크톱 「릴레이」 화면과 Android ffi(`connect_relay`·`disconnect_relay`)가
//! 같은 규칙을 쓴다: 연결 URI(`talkloft-relay:`) 읽기, 릴레이 ID 꼴(config `relay_id_problem`), 주소 사전 검사(config
//! `relay_url_problem`, 토큰을 넣기 전에), 토큰은 보안 저장소의 `relay-<id>` 에만(설정에는 `keychain:relay-<id>` 참조만,
//! 규칙 5), 같은 ID 로 다시 연결하면 주소·토큰 칸만 바꿈, 실패하면 새 릴레이의 토큰을 걷음, 끊기의 순서.
//!
//! 설정은 한 번의 쓰기(`Change::Batch`)로 쓴다 — 쓰기 경로가 끝 상태 하나만 검증하고 실패하면 아무것도 쓰지 않으므로,
//! 「토큰 없는 릴레이 칸」 같은 반쯤 쓴 상태가 생기지 않는다. 남는 되돌리기는 보안 저장소의 토큰뿐이다.
//!
//! 쓰기는 [`RelaySettings`] 로 한다. 데스크톱은 단축키·STT 뒤처리를 하는 앱의 쓰기 경로를, ffi 는 [`Host`] 를 넘긴다.
//! 토큰은 URI 를 읽자마자 `SecretString` 으로 감싸고 로그·오류 어디에도 싣지 않는다.

use secrecy::{ExposeSecret, SecretString};
use serde_json::json;
use talkloft_config::KeyPath;
use talkloft_config::pipeline::{
    PipelineMode, RELAY_SECRET_PREFIX, relay_id_problem, relay_url_problem,
};
use talkloft_config::settings::Change;
use talkloft_llm::relay_proto::{ConnectUri, UriError};

use crate::secrets::SecretError;
use crate::settings::{Edit, LoadedSettings};
use crate::{Host, Secrets, SettingsReadError, SettingsWriteError, SettingsWritten};

/// 연결·끊기가 쓰는 것: 저장된 설정 읽기, 쓰기 경로, 보안 저장소.
pub trait RelaySettings {
    fn stored_settings(&self) -> Result<LoadedSettings, SettingsReadError>;
    /// 쓰기 경로(출처 화면). 실행 중 구성을 바꾸는 뒤처리까지 한다.
    fn write_settings(&self, edit: Edit) -> Result<SettingsWritten, SettingsWriteError>;
    fn secrets(&self) -> &Secrets;
}

impl RelaySettings for Host {
    fn stored_settings(&self) -> Result<LoadedSettings, SettingsReadError> {
        Host::stored_settings(self)
    }

    fn write_settings(&self, edit: Edit) -> Result<SettingsWritten, SettingsWriteError> {
        Host::write_settings(self, edit)
    }

    fn secrets(&self) -> &Secrets {
        Host::secrets(self)
    }
}

/// 보안 저장소의 릴레이 토큰 이름(`relay-<id>`).
pub fn token_name(id: &str) -> String {
    format!("{RELAY_SECRET_PREFIX}{id}")
}

/// 설정의 토큰 참조(`keychain:relay-<id>`). 게이트웨이를 쓰는 `openai_compatible` 제공자의 `api_key` 도 이 값이다.
pub fn token_reference(id: &str) -> String {
    format!("keychain:{}", token_name(id))
}

/// 연결한 결과.
#[derive(Debug)]
pub struct Connected {
    /// 같은 ID 의 릴레이가 이미 있었다(주소·토큰만 바꿈).
    pub reconnected: bool,
    /// `pipeline.relay` 가 다른 릴레이를 가리키고 있었다(그 릴레이의 설정·토큰은 남는다). 「쓰는 릴레이를 바꾼다」.
    pub replaced: Option<String>,
    pub written: SettingsWritten,
}

/// 연결: URI 를 읽고, ID 꼴과 주소를 설정 검증과 같은 규칙으로 보고, 토큰을 보안 저장소의 `relay-<id>` 에 넣고, 설정에
/// `pipeline.relays.<id>`(`base_url`, `token: keychain:relay-<id>`)와 `pipeline.relay: <id>` 를 한 번에 쓴다(쓰기 경로,
/// D-27). `pipeline.mode` 는 바꾸지 않는다 — 「통합 처리로 받아쓰기」는 사람이 따로 고른다(규칙 6).
///
/// 같은 ID 로 다시 연결하면 주소·토큰 칸만 바꾸고 그 릴레이의 다른 칸(시간 제한·비트율)은 그대로 둔다. 설정을 쓰지
/// 못했고 새 릴레이였으면 넣은 토큰을 지운다(다시 연결이면 이미 덮인 앞 토큰을 되돌릴 값이 없어 그대로 둔다).
pub fn connect(
    target: &impl RelaySettings,
    relay_id: &str,
    uri: &SecretString,
) -> Result<Connected, RelayLinkError> {
    if let Some(problem) = relay_id_problem(relay_id) {
        tracing::info!(problem, "relay id refused");
        return Err(RelayLinkError::RelayId(problem));
    }
    let id = relay_id;
    let parsed = ConnectUri::parse(uri.expose_secret()).map_err(|error| {
        tracing::info!(%error, "relay connection link refused");
        RelayLinkError::Uri(error)
    })?;
    let token = SecretString::from(parsed.token);
    if let Some(problem) = relay_url_problem(&parsed.base_url) {
        tracing::info!(relay = id, problem, "relay address refused");
        // 쓰기 경로의 전체 검증이 같은 칸에서 내는 오류와 같다. 토큰을 넣기 전에 막는다.
        return Err(RelayLinkError::Address {
            relay: id.to_owned(),
            problem,
        });
    }
    let pipeline = target
        .stored_settings()
        .map_err(RelayLinkError::Read)?
        .set
        .config
        .pipeline
        .clone();
    let existed = pipeline.relays.contains_key(id);
    let replaced = pipeline.relay.filter(|current| current != id);
    let name = token_name(id);
    target
        .secrets()
        .set_api_key(&name, token)
        .map_err(RelayLinkError::Secret)?;
    let at = relay_path(id);
    let mut changes = if existed {
        vec![
            set(at.clone().key("base_url"), json!(parsed.base_url)),
            set(at.key("token"), json!(token_reference(id))),
        ]
    } else {
        vec![set(
            at,
            json!({ "base_url": parsed.base_url, "token": token_reference(id) }),
        )]
    };
    changes.push(set(KeyPath::parse("pipeline.relay"), json!(id)));
    match target.write_settings(Edit::Screen(Change::Batch(changes))) {
        Ok(written) => {
            tracing::info!(
                relay = id,
                reconnected = existed,
                replaced = replaced.is_some(),
                "relay connected"
            );
            Ok(Connected {
                reconnected: existed,
                replaced,
                written,
            })
        }
        Err(error) => {
            // 새 릴레이였으면 설정 없는 토큰을 남기지 않는다.
            if !existed && let Err(error) = target.secrets().delete_api_key(&name) {
                tracing::warn!(relay = id, %error, "relay token not removed after a failed connect");
            }
            Err(RelayLinkError::Write(error))
        }
    }
}

/// 끊은 결과.
#[derive(Debug)]
pub struct Disconnected {
    /// 보안 저장소에 토큰이 있었다.
    pub token_deleted: bool,
    /// 설정을 쓴 결과. 설정에 그 릴레이가 없었으면(토큰만 지움) `None`.
    pub written: Option<SettingsWritten>,
}

/// 연결 끊기: 이 릴레이가 `pipeline.relay` 면 `pipeline.mode` 를 `steps` 로(통합 처리였으면) 쓰고 `pipeline.relay` 를
/// 지우고, `pipeline.relays.<id>` 를 지우고(한 번의 쓰기), 토큰을 지운다(D-74 「연결 끊기」). 없는 릴레이여도 토큰은
/// 지운다. 설정에 있는 릴레이는 꼴을 보지 않는다 — 이 규칙 전에 가져오기로 들어온 대문자·점 ID 도 지울 수 있어야 한다.
///
/// 게이트웨이로 쓰는 제공자(`api_key: keychain:relay-<id>`)는 지우지 않는다. 토큰이 없어지면 그 제공자는 키 없음이 되고
/// 화면이 그 제공자를 알린다([`gateway_users`]).
pub fn disconnect(
    target: &impl RelaySettings,
    relay_id: &str,
) -> Result<Disconnected, RelayLinkError> {
    let pipeline = target
        .stored_settings()
        .map_err(RelayLinkError::Read)?
        .set
        .config
        .pipeline
        .clone();
    let known = pipeline.relays.contains_key(relay_id);
    if !known && let Some(problem) = relay_id_problem(relay_id) {
        tracing::info!(problem, "relay id refused");
        return Err(RelayLinkError::RelayId(problem));
    }
    let id = relay_id;
    let mut changes = Vec::new();
    if pipeline.relay.as_deref() == Some(id) {
        if pipeline.mode == PipelineMode::Integrated {
            changes.push(set(
                KeyPath::parse("pipeline.mode"),
                json!(PipelineMode::Steps.as_str()),
            ));
        }
        changes.push(Change::RemoveKey {
            path: KeyPath::parse("pipeline.relay"),
        });
    }
    if known {
        changes.push(Change::RemoveKey {
            path: relay_path(id),
        });
    }
    let written = if changes.is_empty() {
        None
    } else {
        Some(
            target
                .write_settings(Edit::Screen(Change::Batch(changes)))
                .map_err(RelayLinkError::Write)?,
        )
    };
    let token_deleted = target
        .secrets()
        .delete_api_key(&token_name(id))
        .map_err(RelayLinkError::Secret)?;
    tracing::info!(relay = id, token_deleted, "relay disconnected");
    Ok(Disconnected {
        token_deleted,
        written,
    })
}

/// 이 릴레이의 토큰을 게이트웨이 키로 쓰는 제공자(`stt.providers.*`·`llm.providers.*` 의 `api_key: keychain:relay-<id>`).
/// 끊기 전에 화면이 「이 제공자는 키가 없어진다」를 보인다. `(stt|llm, 제공자 ID)`.
pub fn gateway_users(set: &talkloft_config::ConfigSet, id: &str) -> Vec<(&'static str, String)> {
    let reference = talkloft_config::SecretRef::Keychain(token_name(id));
    let stt = set
        .config
        .stt
        .providers
        .iter()
        .filter(|(_, p)| p.api_key.as_ref() == Some(&reference))
        .map(|(pid, _)| ("stt", pid.clone()));
    let llm = set
        .config
        .llm
        .providers
        .iter()
        .filter(|(_, p)| p.api_key.as_ref() == Some(&reference))
        .map(|(pid, _)| ("llm", pid.clone()));
    stt.chain(llm).collect()
}

/// `pipeline.relays.<id>` 의 키 경로. 점 경로를 다시 읽지 않고 칸으로 만든다 — 이 규칙 전에 들어온 점·대문자 ID 도 가리킨다.
fn relay_path(id: &str) -> KeyPath {
    KeyPath::root().key("pipeline").key("relays").key(id)
}

fn set(path: KeyPath, value: serde_json::Value) -> Change {
    Change::SetKey { path, value }
}

/// 연결·끊기가 거절하거나 실패한 까닭. 화면(데스크톱 `FieldError.code`)과 ffi(`TalkloftError`)가 [`RelayLinkError::code`]
/// 로 나눈다. 원래 글자(URI·토큰)는 싣지 않는다.
#[derive(Debug, thiserror::Error)]
pub enum RelayLinkError {
    /// 새로 쓸 릴레이 ID 가 꼴 밖이다(`pipeline.relays`, 코드 `relay_id`).
    #[error("{0}")]
    RelayId(&'static str),
    /// 연결 URI 를 읽지 못했다(코드 `relay_uri_<까닭>`).
    #[error("연결 링크를 읽지 못했다: {0}")]
    Uri(UriError),
    /// 릴레이 주소가 설정 검증의 규칙 밖이다(`pipeline.relays.<id>.base_url`, 코드 `invalid`).
    #[error("{problem}")]
    Address {
        relay: String,
        problem: &'static str,
    },
    #[error(transparent)]
    Read(SettingsReadError),
    #[error(transparent)]
    Secret(SecretError),
    #[error(transparent)]
    Write(SettingsWriteError),
}

impl RelayLinkError {
    /// 거절 코드(ffi `Config { code }` 와 같다). 읽기·보안 저장소·쓰기 실패는 `None` — 부르는 쪽이 그 오류 갈래로 옮긴다.
    pub fn code(&self) -> Option<&'static str> {
        Some(match self {
            Self::RelayId(_) => "relay_id",
            Self::Uri(error) => uri_code(error),
            Self::Address { .. } => "invalid",
            Self::Read(_) | Self::Secret(_) | Self::Write(_) => return None,
        })
    }

    /// 거절한 칸의 키 경로(`pipeline.relays`, `pipeline.relays.<id>.base_url`, URI 는 빈 경로).
    pub fn key_path(&self) -> String {
        match self {
            Self::RelayId(_) => "pipeline.relays".to_owned(),
            Self::Address { relay, .. } => format!("pipeline.relays.{relay}.base_url"),
            _ => String::new(),
        }
    }
}

/// 연결 URI 를 읽지 못한 까닭의 코드(`relay_uri_<까닭>`).
pub fn uri_code(error: &UriError) -> &'static str {
    match error {
        UriError::Scheme => "relay_uri_scheme",
        UriError::Version => "relay_uri_version",
        UriError::NewerVersion(_) => "relay_uri_newer",
        UriError::Token => "relay_uri_token",
        UriError::BaseUrl => "relay_uri_address",
    }
}

#[cfg(test)]
mod tests;
