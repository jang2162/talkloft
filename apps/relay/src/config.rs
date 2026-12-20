//! 릴레이 설정 파일 `relay.yaml`(D-74 「업스트림과 라우팅」). 앱의 설정 DB 가 아니다. 업스트림은 STT 순서 목록 하나와
//! LLM 순서 목록 하나이고, 항목 꼴은 앱의 `stt.providers`·`llm.providers` 와 같은 타입(`talkloft-config` 의
//! `SttProviderConfig`·`LlmProviderConfig`)에 `id`·`allow_cloud` 를 더한 것이다. 키(`api_key`)는 `env:`·`file:` 참조만
//! 받는다([`KeyRef`]).
//!
//! ```yaml
//! stt:
//!   - id: whisper-home
//!     type: openai_compatible
//!     base_url: http://192.168.0.10:8080/v1
//!     model: whisper-large-v3-turbo
//! llm:
//!   - id: ollama-home
//!     type: openai_compatible
//!     base_url: http://192.168.0.10:11434/v1
//!     model: gemma4:e4b
//!   - id: claude
//!     type: anthropic
//!     model: claude-haiku-5-5
//!     api_key: file:/run/secrets/anthropic
//!     allow_cloud: true          # 사설망 밖·클라우드 종류는 이것이 있어야 시작한다
//! ```
//!
//! 진단 문구에는 항목 자리(`llm[1].api_key`)와 까닭만 싣고 값(키·주소)은 싣지 않는다.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::path::Path;

use serde::Deserialize;
use serde_json::{Map, Value};
use talkloft_config::config_file::{
    AnthropicEffort, LlmProviderConfig, LlmProviderType, RAW_PROVIDER, ReasoningEffort, SttDevice,
    SttProviderConfig, SttProviderType,
};
use talkloft_config::{Diagnostic, KeyPath, Segment};
use talkloft_relay_proto::{Destination, Retention, UpstreamRole};

use crate::keys::KeyRef;

/// 설정 파일을 읽지 못했거나 검증에 걸렸다. 한 줄에 하나.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}", .0.join("\n"))]
pub struct ConfigError(pub Vec<String>);

/// 검증을 마친 `relay.yaml`.
#[derive(Clone, Debug, PartialEq)]
pub struct RelayConfig {
    pub stt: Vec<SttUpstreamConfig>,
    pub llm: Vec<LlmUpstreamConfig>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SttUpstreamConfig {
    pub id: String,
    /// `api_key` 는 늘 `None` 이다 — 키는 [`Self::api_key`] 다.
    pub provider: SttProviderConfig,
    pub api_key: Option<KeyRef>,
    pub place: Place,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LlmUpstreamConfig {
    pub id: String,
    /// `api_key` 는 늘 `None` 이다 — 키는 [`Self::api_key`] 다.
    pub provider: LlmProviderConfig,
    pub api_key: Option<KeyRef>,
    pub place: Place,
}

/// 파일의 항목을 적힌 그대로 든다. 콘솔이 고쳐 쓸 때 모르는 칸이 남고, 키 참조도 글자 그대로다. 검증은
/// [`RelayConfig::parse`] 다.
#[derive(Clone, Default, PartialEq, serde::Serialize)]
pub struct RelayDocument {
    pub stt: Vec<Map<String, Value>>,
    pub llm: Vec<Map<String, Value>>,
}

impl RelayDocument {
    pub fn parse(path: &Path, text: &str) -> Result<Self, ConfigError> {
        let raw = read_raw(path, text)?;
        let maps = |entries: Option<Vec<Value>>| {
            entries
                .unwrap_or_default()
                .into_iter()
                .map(|entry| match entry {
                    Value::Object(map) => Ok(map),
                    _ => Err(ConfigError(vec!["each upstream is a map".to_owned()])),
                })
                .collect::<Result<Vec<_>, _>>()
        };
        Ok(Self {
            stt: maps(raw.stt)?,
            llm: maps(raw.llm)?,
        })
    }
}

fn read_raw(path: &Path, text: &str) -> Result<RawFile, ConfigError> {
    talkloft_config::read_yaml_typed(path, text)
        .map_err(|d| ConfigError(d.into_iter().map(shown).collect()))
}

/// 항목의 키가 실제로 가는 곳: (`type`, 주소). `base_url` 이 없으면 종류의 기본 주소이고, 앞뒤 공백과 끝 `/` 만 뗀다.
/// 종류를 읽지 못하거나 주소가 없으면 `None` — 무엇과도 같다고 보지 않는다.
pub fn endpoint_of(role: UpstreamRole, entry: &Map<String, Value>) -> Option<(&str, String)> {
    let kind = entry.get("type")?;
    let default = match role {
        UpstreamRole::Stt => SttProviderType::deserialize(kind).ok()?.default_base_url(),
        UpstreamRole::Llm => match LlmProviderType::deserialize(kind).ok()? {
            LlmProviderType::Anthropic => Some(talkloft_llm::AnthropicLlm::DEFAULT_BASE_URL),
            LlmProviderType::OpenaiCompatible => None,
        },
    };
    let url = match entry.get("base_url") {
        None | Some(Value::Null) => default?,
        Some(Value::String(url)) => url,
        Some(_) => return None,
    };
    Some((kind.as_str()?, url.trim().trim_end_matches('/').to_owned()))
}

/// 업스트림이 어디에 있는가. `/v1/info` 와 상태 확인이 쓴다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// 주소의 호스트(포트까지). userinfo·경로·쿼리는 없다.
    pub host: String,
    pub destination: Destination,
    pub retention: Retention,
    /// 상태 확인 주소(`{base_url}/models`). 클라우드는 확인하지 않는다(요금, 요청 한도).
    pub health_url: Option<String>,
}

impl Place {
    pub fn is_cloud(&self) -> bool {
        matches!(self.destination, Destination::Cloud { .. })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    // 빈 목록(`llm:` 만 쓴 줄)은 null 로 온다.
    #[serde(default)]
    stt: Option<Vec<Value>>,
    #[serde(default)]
    llm: Option<Vec<Value>>,
}

impl RelayConfig {
    /// 업스트림이 하나도 없는 설정. 릴레이는 이 상태로도 뜨고, 세션은 `no_upstream` 으로 거절한다.
    pub fn empty() -> Self {
        Self {
            stt: Vec::new(),
            llm: Vec::new(),
        }
    }

    /// 없는 파일은 [`Self::empty`] 다. 다른 읽기 오류(권한 등)는 오류다 — 빈 설정으로 읽으면 업스트림이 조용히 사라진다.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::empty()),
            Err(e) => {
                return Err(ConfigError(vec![format!(
                    "{}: cannot read: {e}",
                    path.display()
                )]));
            }
        };
        Self::parse(path, &text)
    }

    /// 읽지 못하는 키 참조. 한 줄에 `llm[1].api_key: <까닭>` 하나.
    pub fn missing_keys(&self) -> Vec<String> {
        let stt = self
            .stt
            .iter()
            .enumerate()
            .map(|(i, u)| ("stt", i, u.api_key.as_ref()));
        let llm = self
            .llm
            .iter()
            .enumerate()
            .map(|(i, u)| ("llm", i, u.api_key.as_ref()));
        stt.chain(llm)
            .filter_map(|(role, i, key)| {
                let error = key?.resolve().err()?;
                Some(format!("{role}[{i}].api_key: {error}"))
            })
            .collect()
    }

    pub fn parse(path: &Path, text: &str) -> Result<Self, ConfigError> {
        let raw = read_raw(path, text)?;
        let mut errors = Vec::new();
        let mut ids = BTreeSet::new();
        let stt = raw
            .stt
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .filter_map(|(i, v)| stt_entry(&format!("stt[{i}]"), v, &mut ids, &mut errors))
            .collect();
        let llm = raw
            .llm
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .filter_map(|(i, v)| llm_entry(&format!("llm[{i}]"), v, &mut ids, &mut errors))
            .collect();
        let config = Self { stt, llm };
        if errors.is_empty() {
            Ok(config)
        } else {
            Err(ConfigError(
                errors
                    .into_iter()
                    .map(|e| format!("{}: {e}", path.display()))
                    .collect(),
            ))
        }
    }
}

/// 칸 이름으로 볼 수 있는 글자인가. 칸 자리에 붙여 넣은 주소(`:`·`/`·`.`)나 API 키(길다)는 로그로 나가지 않게 거른다.
fn is_setting_name(name: &str) -> bool {
    (1..=24).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// 앱과 함께 쓰는 진단을 그대로 보이되, 칸 이름이 아닌 것이 경로에 있으면 그 앞까지의 자리만 남긴다(문구도 그 이름을
/// 되읊을 수 있어 바꾼다).
fn shown(diagnostic: Diagnostic) -> String {
    let mut path = KeyPath::root();
    for segment in diagnostic.path.segments() {
        match segment {
            Segment::Key(name) if is_setting_name(name) => path = path.key(name.clone()),
            Segment::Index(index) => path = path.index(*index),
            Segment::Key(_) => {
                return Diagnostic {
                    path,
                    message: "unknown key".to_owned(),
                    ..diagnostic
                }
                .to_string();
            }
        }
    }
    diagnostic.to_string()
}

/// 항목 맵에서 릴레이 몫(`id`·`allow_cloud`·`api_key`)을 떼고, 나머지를 앱의 제공자 타입으로 읽는다.
struct Common {
    id: String,
    allow_cloud: bool,
    api_key: Option<KeyRef>,
    rest: Value,
}

fn common(
    at: &str,
    value: Value,
    ids: &mut BTreeSet<String>,
    errors: &mut Vec<String>,
) -> Option<Common> {
    let Value::Object(mut map) = value else {
        errors.push(format!("{at}: each upstream is a map"));
        return None;
    };
    let id = match map.remove("id") {
        Some(Value::String(id)) => id,
        _ => {
            errors.push(format!("{at}.id: required string"));
            return None;
        }
    };
    let mut ok = true;
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        errors.push(format!("{at}.id: use letters, digits, `-`, `_`, `.`"));
        ok = false;
    } else if id == RAW_PROVIDER {
        errors.push(format!("{at}.id: `{RAW_PROVIDER}` is reserved"));
        ok = false;
    } else if !ids.insert(id.clone()) {
        errors.push(format!("{at}.id: `{id}` is used twice"));
        ok = false;
    }
    let allow_cloud = match map.remove("allow_cloud") {
        None => false,
        Some(Value::Bool(b)) => b,
        Some(_) => {
            errors.push(format!("{at}.allow_cloud: true or false"));
            ok = false;
            false
        }
    };
    let api_key = match map.remove("api_key") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => match KeyRef::parse(&text) {
            Ok(key) => Some(key),
            Err(e) => {
                errors.push(format!("{at}.api_key: {e}"));
                ok = false;
                None
            }
        },
        Some(_) => {
            errors.push(format!(
                "{at}.api_key: {}",
                crate::keys::KeyRefError::NotAReference
            ));
            ok = false;
            None
        }
    };
    ok.then_some(Common {
        id,
        allow_cloud,
        api_key,
        rest: Value::Object(map),
    })
}

/// 고르는 칸 하나: 이름과, 그 값을 받는지.
type Choice = (&'static str, fn(&Value) -> bool);

fn reads<T: serde::de::DeserializeOwned>(value: &Value) -> bool {
    value.is_null() || T::deserialize(value).is_ok()
}

const STT_CHOICES: &[Choice] = &[
    ("type", reads::<SttProviderType>),
    ("device", reads::<SttDevice>),
];
const LLM_CHOICES: &[Choice] = &[
    ("type", reads::<LlmProviderType>),
    ("effort", reads::<AnthropicEffort>),
    ("reasoning_effort", reads::<ReasoningEffort>),
];

/// 앱의 타입으로 읽는다. 모르는 키는 오류다(실험 파일과 같이 오타가 조용히 무시되지 않게). serde 의 문구는 받은 값을
/// 되읊을 수 있어(주소) 자리와 종류만 싣는다.
fn typed<T: serde::de::DeserializeOwned>(
    at: &str,
    rest: Value,
    choices: &[Choice],
    errors: &mut Vec<String>,
) -> Option<T> {
    // serde 는 고르는 칸의 어느 것이 틀렸는지 알려 주지 않는다.
    let wrong: Vec<&str> = choices
        .iter()
        .filter(|(name, reads)| rest.get(name).is_some_and(|v| !reads(v)))
        .map(|(name, _)| *name)
        .collect();
    let mut unknown = Vec::new();
    match serde_ignored::deserialize(rest, |path| unknown.push(path.to_string())) {
        Ok(value) if unknown.is_empty() => Some(value),
        Ok(_) => {
            for key in unknown {
                if is_setting_name(&key) {
                    errors.push(format!("{at}.{key}: unknown key"));
                } else {
                    errors.push(format!("{at}: unknown key"));
                }
            }
            None
        }
        Err(e) => {
            let e: serde_json::Error = e;
            let shown = e.to_string();
            // 값 없이 남길 수 있는 문구(빠진 칸)만 그대로 싣는다. `unknown variant` 는 적은 값을 되읊는다.
            if shown.starts_with("missing field") {
                errors.push(format!("{at}: {shown}"));
            } else if !wrong.is_empty() {
                for name in wrong {
                    errors.push(format!("{at}.{name}: unknown value for a fixed choice"));
                }
            } else {
                errors.push(format!("{at}: invalid entry ({:?})", e.classify()));
            }
            None
        }
    }
}

fn stt_entry(
    at: &str,
    value: Value,
    ids: &mut BTreeSet<String>,
    errors: &mut Vec<String>,
) -> Option<SttUpstreamConfig> {
    let common = common(at, value, ids, errors)?;
    let provider: SttProviderConfig = typed(at, common.rest, STT_CHOICES, errors)?;
    if !provider.kind.is_remote() {
        errors.push(format!(
            "{at}.type: the relay runs no models; use openai_compatible, deepgram or elevenlabs"
        ));
        return None;
    }
    let base_url = match (
        provider.base_url.as_deref(),
        provider.kind.default_base_url(),
    ) {
        (Some(url), _) | (None, Some(url)) => url.to_owned(),
        (None, None) => {
            errors.push(format!("{at}.base_url: required for openai_compatible"));
            return None;
        }
    };
    if provider.kind == SttProviderType::OpenaiCompatible && provider.model.is_none() {
        errors.push(format!("{at}.model: required for openai_compatible"));
        return None;
    }
    let cloud_kind = provider.kind.is_cloud().then(|| provider.kind.as_str());
    let retention = match provider.kind {
        SttProviderType::Deepgram => Retention::NotStored,
        SttProviderType::Elevenlabs if provider.zero_retention() => Retention::NotStored,
        _ => Retention::VendorPolicy,
    };
    let place = place(
        at,
        &base_url,
        cloud_kind,
        retention,
        common.allow_cloud,
        errors,
    )?;
    Some(SttUpstreamConfig {
        id: common.id,
        provider,
        api_key: common.api_key,
        place,
    })
}

fn llm_entry(
    at: &str,
    value: Value,
    ids: &mut BTreeSet<String>,
    errors: &mut Vec<String>,
) -> Option<LlmUpstreamConfig> {
    let common = common(at, value, ids, errors)?;
    let provider: LlmProviderConfig = typed(at, common.rest, LLM_CHOICES, errors)?;
    let base_url = match (provider.base_url.as_deref(), provider.kind) {
        (Some(url), _) => url.to_owned(),
        (None, LlmProviderType::Anthropic) => {
            talkloft_llm::AnthropicLlm::DEFAULT_BASE_URL.to_owned()
        }
        (None, LlmProviderType::OpenaiCompatible) => {
            errors.push(format!("{at}.base_url: required for openai_compatible"));
            return None;
        }
    };
    if provider.timeout_ms == Some(0) {
        errors.push(format!("{at}.timeout_ms: 1 or more"));
        return None;
    }
    let cloud_kind = (provider.kind == LlmProviderType::Anthropic).then_some("anthropic");
    let place = place(
        at,
        &base_url,
        cloud_kind,
        Retention::VendorPolicy,
        common.allow_cloud,
        errors,
    )?;
    Some(LlmUpstreamConfig {
        id: common.id,
        provider,
        api_key: common.api_key,
        place,
    })
}

/// 주소를 보고 자리를 정한다. 클라우드 종류이거나 호스트가 루프백·사설망이 아니면 클라우드이고, 그때는
/// `allow_cloud: true` 가 있어야 한다(D-74: phase2 「API 키는 기기에만」의 예외를 사람이 고른 것으로만 둔다).
/// `cloud_retention` 은 클라우드일 때의 보존 값이다. 내 서버는 `unknown` 이다(D-73 `SttDisclosure`).
fn place(
    at: &str,
    base_url: &str,
    cloud_kind: Option<&'static str>,
    cloud_retention: Retention,
    allow_cloud: bool,
    errors: &mut Vec<String>,
) -> Option<Place> {
    let Ok(url) = reqwest::Url::parse(base_url.trim()) else {
        errors.push(format!("{at}.base_url: not an http(s) address"));
        return None;
    };
    let Some(host) = url
        .host_str()
        .filter(|_| matches!(url.scheme(), "http" | "https"))
    else {
        errors.push(format!("{at}.base_url: not an http(s) address"));
        return None;
    };
    if !url.username().is_empty() || url.password().is_some() {
        errors.push(format!(
            "{at}.base_url: no user name or password in the address; use api_key"
        ));
        return None;
    }
    if url.query().is_some() {
        errors.push(format!(
            "{at}.base_url: no query in the address; use api_key"
        ));
        return None;
    }
    let shown = match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    };
    let private = is_loopback_or_private(host);
    let destination = match cloud_kind {
        Some(vendor) => Destination::Cloud {
            vendor: vendor.to_owned(),
        },
        None if private => Destination::OwnServer,
        None => Destination::Cloud {
            vendor: host.to_owned(),
        },
    };
    let cloud = matches!(destination, Destination::Cloud { .. });
    if cloud && !allow_cloud {
        errors.push(format!(
            "{at}: a cloud or public address; the relay starts only with `allow_cloud: true` on this upstream"
        ));
        return None;
    }
    let health_url = (!cloud).then(|| {
        let mut base = url.as_str().trim_end_matches('/').to_owned();
        base.push_str("/models");
        base
    });
    Some(Place {
        host: shown,
        destination,
        retention: if cloud {
            cloud_retention
        } else {
            Retention::Unknown
        },
        health_url,
    })
}

/// 루프백·사설망(`10/8`, `172.16/12`, `192.168/16`, Tailscale `100.64/10`, `fc00::/7`)이거나 `localhost` 인가. 기기 쪽
/// 릴레이 주소 검사(`talkloft_config::pipeline::relay_url_problem`)와 같은 범위다. 이름은 가리키는 주소를 알 수 없어
/// 사설망으로 보지 않는다 — 사설망 이름이면 `allow_cloud: true` 를 붙인다(화면에는 클라우드로 보인다).
pub fn is_loopback_or_private(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback() || ip.is_private() || (a == 100 && (64..=127).contains(&b))
        }
        Ok(IpAddr::V6(ip)) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00,
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests;
