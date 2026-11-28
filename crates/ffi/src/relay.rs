//! 릴레이 연결(D-74 「기기 쪽 설정과 화면」의 Android 몫, 작업 F): 연결 URI(`talkloft-relay:`) 읽기, 토큰을 `SecretStore` 에
//! 두고 설정에는 `keychain:relay-<id>` 참조만 쓰기(규칙 5), 연결 끊기, 연결 확인(`/v1/info`), 전송 표시
//! ([`PipelineDisclosureView`]). 판정은 host(`talkloft_host::relay`)와 config(`relay_url_problem`)의 것이고 데스크톱 화면과
//! 같다 — Kotlin 이 다시 판정하지 않는다.
//!
//! 토큰은 URI 를 읽자마자 `SecretString` 으로 감싸고 로그·오류·레코드 어디에도 싣지 않는다. 연결 확인은 사람이 누를 때만
//! 부른다(규칙 11).

use secrecy::{ExposeSecret, SecretString};
use serde_json::json;
use talkloft_config::KeyPath;
use talkloft_config::pipeline::{
    PipelineMode, RELAY_SECRET_PREFIX, relay_id_problem, relay_url_problem,
};
use talkloft_config::settings::Change;
use talkloft_host::Host;
use talkloft_host::relay::relay_proto::{
    ConnectUri, Destination, RelayInfo, Retention, UpstreamInfo, UpstreamRole, UpstreamStatus,
    UriError,
};
use talkloft_host::relay::{self as host_relay, PipelineDisclosure, RelayCheckFailure};
use talkloft_host::settings::Edit;

use crate::error::TalkloftError;
use crate::views::{self, ApiKeyDeleted, RetentionView, SettingsWriteResult};

/// 기기 설정 `pipeline`(D-74). 토큰 값은 없다.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PipelineSettingsView {
    /// `pipeline.mode`(`steps`·`integrated`).
    pub mode: String,
    /// `pipeline.relay`(통합 처리에 쓸 릴레이 ID).
    pub relay: Option<String>,
    /// `pipeline.relays`(ID 순서).
    pub relays: Vec<RelayView>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RelayView {
    pub id: String,
    /// 릴레이 주소(userinfo 는 검증이 막는다).
    pub base_url: String,
}

/// 연결 확인 결과(`/v1/info`, 릴레이의 자기 신고).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RelayCheckView {
    pub relay: String,
    pub relay_version: String,
    pub protocol: u32,
    pub bundle_schema: u32,
    /// 릴레이가 이 앱의 설정 묶음을 읽는가. 거짓이면 모든 통합 처리 발화가 단계별로 폴백한다 — 릴레이를 올리라고 알린다.
    pub reads_bundle: bool,
    pub upstreams: Vec<RelayUpstreamView>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RelayUpstreamView {
    pub id: String,
    pub role: RelayUpstreamRole,
    pub destination: RelayDestinationView,
    /// 업스트림 주소의 호스트(포트까지).
    pub host: String,
    pub retention: RetentionView,
    pub status: RelayUpstreamStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RelayUpstreamRole {
    Stt,
    Llm,
}

/// 업스트림이 오디오·글을 보내는 곳(relay-proto `Destination`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum RelayDestinationView {
    OwnServer,
    Cloud { vendor: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RelayUpstreamStatus {
    Up,
    Down,
    /// 클라우드 업스트림은 릴레이가 확인하지 않는다.
    Unchecked,
}

/// 통합 처리의 전송 표시(host `PipelineDisclosure`). 내용은 없다.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PipelineDisclosureView {
    pub relay: String,
    /// 릴레이 주소의 호스트(「relay.home.ts.net 로 전송된다」).
    pub relay_host: String,
    pub sends: PipelineSendsView,
    /// 릴레이가 신고한 업스트림. 연결 확인 결과를 넘기지 않았으면 없다.
    pub upstreams: Option<Vec<RelayUpstreamView>>,
    /// 클라우드 업스트림 회사 이름(겹치지 않게, 신고 순서). 화면이 「그 회사 이름을 함께 보인다」.
    pub cloud_vendors: Vec<String>,
}

/// 릴레이로 나가는 것.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct PipelineSendsView {
    pub audio: bool,
    pub dictionary: bool,
    pub style_and_instructions: bool,
    /// 선택 텍스트 맥락(그 프로필이 쓸 때, D-20).
    pub selected_text: bool,
}

pub(crate) fn pipeline_settings(host: &Host) -> Result<PipelineSettingsView, TalkloftError> {
    let loaded = host.stored_settings()?;
    let pipeline = &loaded.set.config.pipeline;
    Ok(PipelineSettingsView {
        mode: pipeline.mode.as_str().to_owned(),
        relay: pipeline.relay.clone(),
        relays: pipeline
            .relays
            .iter()
            .map(|(id, relay)| RelayView {
                id: id.clone(),
                base_url: relay.base_url.clone(),
            })
            .collect(),
    })
}

/// 연결: URI 를 읽고, 주소를 설정 검증과 같은 규칙으로 보고, 토큰을 `SecretStore` 의 `relay-<id>` 에 넣고, 설정에
/// `pipeline.relays.<id>`(`base_url`, `token: keychain:relay-<id>`)와 `pipeline.relay: <id>` 를 쓴다(쓰기 경로, D-27).
/// `pipeline.mode` 는 바꾸지 않는다 — 「통합 처리로 받아쓰기」는 사람이 확인해 따로 쓴다(규칙 6, D-75).
///
/// 같은 ID 로 다시 연결하면 주소·토큰만 바꾸고 그 릴레이의 다른 칸(시간 제한·비트율)은 그대로 둔다. 설정을 쓰지 못했고 새
/// 릴레이였으면 넣은 토큰과 먼저 쓴 `pipeline.relays.<id>` 를 걷는다.
pub(crate) fn connect(
    host: &Host,
    relay_id: &str,
    uri: &SecretString,
) -> Result<SettingsWriteResult, TalkloftError> {
    let id = checked_relay_id(relay_id)?;
    let parsed = ConnectUri::parse(uri.expose_secret()).map_err(uri_error)?;
    let token = SecretString::from(parsed.token);
    let at = format!("pipeline.relays.{id}");
    if let Some(problem) = relay_url_problem(&parsed.base_url) {
        tracing::info!(relay = id, problem, "relay address refused");
        // 쓰기 경로의 전체 검증이 같은 칸에서 내는 오류와 같다. 토큰을 넣기 전에 막는다.
        return Err(config_error("invalid", format!("{at}.base_url")));
    }
    let existed = host
        .stored_settings()?
        .set
        .config
        .pipeline
        .relays
        .contains_key(id);
    let name = format!("{RELAY_SECRET_PREFIX}{id}");
    host.secrets().set_api_key(&name, token)?;
    let reference = format!("keychain:{name}");
    let changes = if existed {
        vec![
            set(&format!("{at}.base_url"), json!(parsed.base_url)),
            set(&format!("{at}.token"), json!(reference)),
        ]
    } else {
        vec![set(
            &at,
            json!({ "base_url": parsed.base_url, "token": reference }),
        )]
    };
    let mut wrote_relay = false;
    let mut last = None;
    let mut failed = None;
    for change in changes {
        match host.write_settings(Edit::Screen(change)) {
            Ok(written) => {
                wrote_relay = true;
                last = Some(written);
            }
            Err(error) => {
                failed = Some(error);
                break;
            }
        }
    }
    if failed.is_none() {
        match host.write_settings(Edit::Screen(set("pipeline.relay", json!(id)))) {
            Ok(written) => last = Some(written),
            Err(error) => failed = Some(error),
        }
    }
    if let Some(error) = failed {
        // 새 릴레이였으면 반쯤 쓴 것을 걷는다: 토큰 없는 릴레이(`pipeline.relays.<id>`)도, 설정 없는 토큰도 남기지 않는다.
        // 다시 연결이면 이미 바뀐 칸을 되돌릴 이전 값(토큰)이 없으므로 그대로 둔다.
        if !existed {
            if wrote_relay
                && let Err(error) = host.write_settings(Edit::Screen(Change::RemoveKey {
                    path: KeyPath::parse(&at),
                }))
            {
                tracing::warn!(relay = id, %error, "relay entry not removed after a failed connect");
            }
            if let Err(error) = host.secrets().delete_api_key(&name) {
                tracing::warn!(relay = id, %error, "relay token not removed after a failed connect");
            }
        }
        return Err(error.into());
    }
    tracing::info!(relay = id, reconnected = existed, "relay connected");
    let outcome = last.expect("at least one write").outcome;
    Ok(views::write_result(&outcome))
}

/// 연결 끊기: 이 릴레이가 `pipeline.relay` 면 `pipeline.mode` 를 `steps` 로(통합 처리였으면) 쓰고 `pipeline.relay` 를 지우고,
/// `pipeline.relays.<id>` 를 지우고, 토큰을 지운다(D-74 「연결 끊기」). 각 쓰기 뒤의 설정이 늘 검증을 지나는 순서다. 없는
/// 릴레이여도 토큰은 지운다 — `deleted` 는 토큰이 있었는가다.
pub(crate) fn disconnect(host: &Host, relay_id: &str) -> Result<ApiKeyDeleted, TalkloftError> {
    let pipeline = host.stored_settings()?.set.config.pipeline.clone();
    // 설정에 있는 릴레이는 꼴과 상관없이 끊는다 — 가져오기로 들어온 대문자·점 ID 도 Android 에서 지울 수 있어야 한다.
    let id = if pipeline.relays.contains_key(relay_id) {
        relay_id
    } else {
        checked_relay_id(relay_id)?
    };
    let mut changes = Vec::new();
    if pipeline.relay.as_deref() == Some(id) {
        if pipeline.mode == PipelineMode::Integrated {
            changes.push(set("pipeline.mode", json!(PipelineMode::Steps.as_str())));
        }
        changes.push(Change::RemoveKey {
            path: KeyPath::parse("pipeline.relay"),
        });
    }
    if pipeline.relays.contains_key(id) {
        changes.push(Change::RemoveKey {
            path: relay_path(id),
        });
    }
    for change in changes {
        host.write_settings(Edit::Screen(change))?;
    }
    let deleted = host
        .secrets()
        .delete_api_key(&format!("{RELAY_SECRET_PREFIX}{id}"))?;
    tracing::info!(relay = id, deleted, "relay disconnected");
    Ok(ApiKeyDeleted {
        deleted,
        write: views::write_result(&host.reload()),
    })
}

/// 연결 확인([`host_relay::check`]): 그 릴레이의 토큰만 읽어 `/v1/info` 를 한 번 묻는다. 부르는 쪽이 블로킹 스레드에서 돌린다.
pub(crate) fn check(
    host: &Host,
    runtime: &tokio::runtime::Handle,
    relay_id: &str,
) -> Result<RelayCheckView, TalkloftError> {
    let set = host.stored_settings()?.set;
    let info = runtime
        .block_on(host_relay::check(&set, host.secrets(), relay_id))
        .map_err(|failure| check_error(relay_id, &failure))?;
    tracing::info!(
        relay = relay_id,
        upstreams = info.upstreams.len(),
        "relay checked"
    );
    Ok(RelayCheckView {
        relay: relay_id.to_owned(),
        reads_bundle: host_relay::reads_this_bundle(&info),
        relay_version: info.relay_version,
        protocol: info.protocol,
        bundle_schema: info.bundle_schema,
        upstreams: info.upstreams.into_iter().map(upstream_view).collect(),
    })
}

/// 전송 표시: 그 프로필(없으면 기기 설정)로 받아쓰면 무엇이 어느 릴레이로 가는가. 통합 처리가 아니면 없다. `check` 를
/// 넘기면(그 화면을 연 때의 연결 확인) 업스트림 목록과 클라우드 회사 이름을 채운다.
pub(crate) fn disclosure(
    host: &Host,
    profile_id: Option<&str>,
    check: Option<RelayCheckView>,
) -> Result<Option<PipelineDisclosureView>, TalkloftError> {
    let assembly = host.assembly();
    let profile = match profile_id {
        Some(id) => Some(
            assembly
                .config()
                .profiles
                .get(id)
                .ok_or_else(|| config_error("no_profile", ""))?,
        ),
        None => None,
    };
    let info = check.map(relay_info);
    Ok(assembly
        .pipeline_disclosure(profile, info.as_ref())
        .map(disclosure_view))
}

fn disclosure_view(disclosure: PipelineDisclosure) -> PipelineDisclosureView {
    let cloud_vendors = disclosure
        .cloud_vendors()
        .into_iter()
        .map(str::to_owned)
        .collect();
    PipelineDisclosureView {
        relay: disclosure.relay,
        relay_host: disclosure.relay_host,
        sends: PipelineSendsView {
            audio: disclosure.sends.audio,
            dictionary: disclosure.sends.dictionary,
            style_and_instructions: disclosure.sends.style_and_instructions,
            selected_text: disclosure.sends.selected_text,
        },
        upstreams: disclosure.upstreams.map(|upstreams| {
            upstreams
                .into_iter()
                .map(|u| {
                    upstream_view(UpstreamInfo {
                        id: u.id,
                        role: u.role,
                        destination: u.destination,
                        host: u.host,
                        retention: u.retention,
                        status: u.status,
                    })
                })
                .collect()
        }),
        cloud_vendors,
    }
}

fn upstream_view(upstream: UpstreamInfo) -> RelayUpstreamView {
    RelayUpstreamView {
        id: upstream.id,
        role: match upstream.role {
            UpstreamRole::Stt => RelayUpstreamRole::Stt,
            UpstreamRole::Llm => RelayUpstreamRole::Llm,
        },
        destination: match upstream.destination {
            Destination::OwnServer => RelayDestinationView::OwnServer,
            Destination::Cloud { vendor } => RelayDestinationView::Cloud { vendor },
        },
        host: upstream.host,
        retention: match upstream.retention {
            Retention::NotStored => RetentionView::NotStored,
            Retention::VendorPolicy => RetentionView::VendorPolicy,
            Retention::Unknown => RetentionView::Unknown,
        },
        status: match upstream.status {
            UpstreamStatus::Up => RelayUpstreamStatus::Up,
            UpstreamStatus::Down => RelayUpstreamStatus::Down,
            UpstreamStatus::Unchecked => RelayUpstreamStatus::Unchecked,
        },
    }
}

/// Kotlin 이 돌려준 연결 확인 결과를 host 가 읽는 꼴로 되돌린다(값을 옮기기만 한다).
fn relay_info(check: RelayCheckView) -> RelayInfo {
    RelayInfo {
        protocol: check.protocol,
        relay_version: check.relay_version,
        bundle_schema: check.bundle_schema,
        upstreams: check
            .upstreams
            .into_iter()
            .map(|u| UpstreamInfo {
                id: u.id,
                role: match u.role {
                    RelayUpstreamRole::Stt => UpstreamRole::Stt,
                    RelayUpstreamRole::Llm => UpstreamRole::Llm,
                },
                destination: match u.destination {
                    RelayDestinationView::OwnServer => Destination::OwnServer,
                    RelayDestinationView::Cloud { vendor } => Destination::Cloud { vendor },
                },
                host: u.host,
                retention: match u.retention {
                    RetentionView::NotStored => Retention::NotStored,
                    RetentionView::VendorPolicy => Retention::VendorPolicy,
                    RetentionView::Unknown => Retention::Unknown,
                },
                status: match u.status {
                    RelayUpstreamStatus::Up => UpstreamStatus::Up,
                    RelayUpstreamStatus::Down => UpstreamStatus::Down,
                    RelayUpstreamStatus::Unchecked => UpstreamStatus::Unchecked,
                },
            })
            .collect(),
    }
}

/// 새로 쓸 릴레이 ID 의 꼴(config `relay_id_problem`, 설정 검증의 경고와 같은 규칙). 연결이 부른다.
fn checked_relay_id(id: &str) -> Result<&str, TalkloftError> {
    match relay_id_problem(id) {
        None => Ok(id),
        Some(problem) => {
            tracing::info!(problem, "relay id refused");
            Err(config_error("relay_id", "pipeline.relays"))
        }
    }
}

/// `pipeline.relays.<id>` 의 키 경로. 점 경로를 다시 읽지 않고 칸으로 만든다 — 이 규칙 전에 들어온 점·대문자 ID 도 가리킨다.
fn relay_path(id: &str) -> KeyPath {
    KeyPath::root().key("pipeline").key("relays").key(id)
}

/// 연결 URI 를 읽지 못한 까닭(`relay_uri_<까닭>`). 원래 글자(토큰)는 싣지 않는다.
fn uri_error(error: UriError) -> TalkloftError {
    let code = match error {
        UriError::Scheme => "relay_uri_scheme",
        UriError::Version => "relay_uri_version",
        UriError::NewerVersion(_) => "relay_uri_newer",
        UriError::Token => "relay_uri_token",
        UriError::BaseUrl => "relay_uri_address",
    };
    tracing::info!(%error, "relay connection link refused");
    config_error(code, "")
}

/// 연결 확인 실패: 모르는 릴레이는 `Config { unknown_relay }`, 토큰을 읽지 못하면 `Auth`, 그 밖은 `Network { kind }`
/// (`RelayCheckError::code`: `invalid_address`·`unauthorized`·`connect`·`timeout`·`status`·`protocol`·`malformed`).
fn check_error(relay_id: &str, failure: &RelayCheckFailure) -> TalkloftError {
    tracing::warn!(relay = relay_id, error = %failure, code = failure.code(), "relay check failed");
    match failure {
        RelayCheckFailure::UnknownRelay(_) => config_error("unknown_relay", "pipeline.relays"),
        RelayCheckFailure::Token(_) => TalkloftError::Auth {
            reference: format!("keychain:{RELAY_SECRET_PREFIX}{relay_id}"),
        },
        RelayCheckFailure::Check(error) => TalkloftError::Network {
            kind: error.code().to_owned(),
        },
    }
}

fn set(path: &str, value: serde_json::Value) -> Change {
    Change::SetKey {
        path: KeyPath::parse(path),
        value,
    }
}

fn config_error(code: &str, key_path: impl Into<String>) -> TalkloftError {
    TalkloftError::Config {
        code: code.to_owned(),
        key_path: key_path.into(),
    }
}
