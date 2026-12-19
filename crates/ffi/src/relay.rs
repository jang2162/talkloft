//! 릴레이 연결(D-74 「기기 쪽 설정과 화면」의 Android 몫, 작업 F): 연결 URI(`talkloft-relay:`) 읽기, 토큰을 `SecretStore` 에
//! 두고 설정에는 `keychain:relay-<id>` 참조만 쓰기(규칙 5), 연결 끊기, 연결 확인(`/v1/info`), 전송 표시
//! ([`PipelineDisclosureView`]). 연결·끊기의 흐름과 판정은 host(`talkloft_host::relay::connect`·`disconnect`)와
//! config(`relay_id_problem`·`relay_url_problem`)의 것이고 데스크톱 「릴레이」 화면과 같다 — Kotlin 이 다시 판정하지 않는다.
//!
//! 토큰은 URI 를 읽자마자 `SecretString` 으로 감싸고 로그·오류·레코드 어디에도 싣지 않는다. 연결 확인은 사람이 누를 때만
//! 부른다(규칙 11).

use secrecy::{ExposeSecret, SecretString};
use talkloft_config::pipeline::{RELAY_SECRET_PREFIX, RelayConfig};
use talkloft_config::{ConfigSet, SecretRef};
use talkloft_host::Host;
use talkloft_host::relay::relay_proto::{
    Destination, RelayInfo, Retention, UpstreamInfo, UpstreamRole, UpstreamStatus,
};
use talkloft_host::relay::{
    self as host_relay, PipelineDisclosure, RelayCheckFailure, RelayLinkError,
};
use talkloft_host::sync::RelayOffer;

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

/// 연결한 결과(연결 링크와 동기화 서버의 릴레이가 같다).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RelayUseView {
    pub written: SettingsWriteResult,
    /// 주소가 새 서버가 아니라 `api_key` 를 지운 제공자(`stt.providers.<id>`·`llm.providers.<id>`).
    pub keys_removed: Vec<String>,
    /// 동기화 서버의 릴레이가 다른 릴레이 자리를 바꿨다(주소의 origin 이 다르거나 이 기기 토큰이 아닌 토큰이 있었다).
    /// 옛 릴레이의 기기 해제는 그 운영자의 몫이다.
    /// 연결 링크로 이은 때는 늘 거짓이다.
    pub replaced_other: bool,
}

/// 「이 서버의 릴레이도 쓰기」의 제안(D-91 「앱의 연결」).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncRelayOfferView {
    pub disclosure: PipelineDisclosureView,
    /// 켜짐의 처음 값: 쓰는 릴레이가 없으면 참.
    pub preselected: bool,
    /// 지금 쓰는 릴레이가 이미 이 서버의 것이다. 화면은 제안하지 않는다.
    pub already_used: bool,
}

/// 새로 잇는 릴레이의 ID 가 없을 때의 이름.
const DEFAULT_RELAY_ID: &str = "home";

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

/// 연결([`host_relay::connect`], 데스크톱 화면과 같은 규칙): URI 를 읽고, ID 꼴과 주소를 설정 검증과 같은 규칙으로 보고,
/// 토큰을 `SecretStore` 의 `relay-<id>` 에 넣고, 설정에 `pipeline.relays.<id>`(`base_url`, `token: keychain:relay-<id>`)와
/// `pipeline.relay: <id>` 를 한 번에 쓴다. `pipeline.mode` 는 바꾸지 않는다 — 「통합 처리로 받아쓰기」는 사람이 확인해
/// 따로 쓴다(규칙 6, D-75).
pub(crate) fn connect(
    host: &Host,
    relay_id: &str,
    uri: &SecretString,
) -> Result<RelayUseView, TalkloftError> {
    let connected = host_relay::connect(host, relay_id, uri).map_err(link_error)?;
    Ok(use_view(connected, false))
}

/// 동기화 서버 주소와 기기 토큰으로 잇는다([`host_relay::connect_token`]). `pipeline.mode` 는 바꾸지 않는다.
pub(crate) fn use_sync_relay(
    host: &Host,
    relay_id: &str,
    server_url: &str,
    token: SecretString,
) -> Result<RelayUseView, TalkloftError> {
    let set = host.stored_settings()?.set;
    let replaced_other = set
        .config
        .pipeline
        .relays
        .get(relay_id)
        .is_some_and(|relay| replaces_other(host, relay_id, &relay.base_url, server_url, &token));
    let connected =
        host_relay::connect_token(host, relay_id, server_url, token).map_err(|error| {
            let mut error = link_error(error);
            if let TalkloftError::RelayUnfinished {
                replaced_other: replaced,
                ..
            } = &mut error
            {
                *replaced = replaced_other;
            }
            error
        })?;
    Ok(use_view(connected, replaced_other))
}

/// 있던 릴레이가 지금 잇는 것과 다른가(데스크톱 `replaces_other` 와 같다): 주소의 origin 이 다르거나, 이 기기 토큰이 아닌
/// 토큰이 있다. 토큰이 없고 origin 이 같으면 앞 연결이 토큰을 두지 못한 것이라 같은 릴레이다. 토큰을 읽지 못하면 다르다고
/// 본다 — 해제 부탁을 한 번 더 보이는 쪽이 빠뜨리는 쪽보다 낫다.
fn replaces_other(
    host: &Host,
    relay_id: &str,
    old_url: &str,
    server_url: &str,
    token: &SecretString,
) -> bool {
    !host_relay::same_origin(old_url, server_url)
        || host
            .secrets()
            .store()
            .get(&host_relay::token_name(relay_id))
            .map_or(true, |stored| {
                stored.is_some_and(|stored| {
                    stored.expose_secret().trim() != token.expose_secret().trim()
                })
            })
}

fn use_view(connected: host_relay::Connected, replaced_other: bool) -> RelayUseView {
    RelayUseView {
        written: views::write_result(&connected.written.outcome),
        keys_removed: provider_paths(connected.keys_removed),
        replaced_other,
    }
}

fn provider_paths(providers: Vec<(&'static str, String)>) -> Vec<String> {
    providers
        .into_iter()
        .map(|(role, id)| format!("{role}.providers.{id}"))
        .collect()
}

/// 제안을 화면 값으로. 전송 표시는 그 릴레이를 이었다고 치고 「릴레이」 화면과 같은 것을 만든다(설정은 쓰지 않는다).
pub(crate) fn offer_view(set: &ConfigSet, offer: RelayOffer) -> Option<SyncRelayOfferView> {
    let id = set
        .config
        .pipeline
        .relay
        .clone()
        .unwrap_or_else(|| DEFAULT_RELAY_ID.to_owned());
    let mut preview = set.clone();
    preview.config.pipeline.relays.insert(
        id.clone(),
        RelayConfig {
            base_url: offer.server_url,
            token: SecretRef::Keychain(host_relay::token_name(&id)),
            timeout_ms: None,
            finish_timeout_ms: None,
            opus_kbps: None,
        },
    );
    let disclosure = host_relay::relay_disclosure(&preview, &id, None, Some(&offer.info))?;
    Some(SyncRelayOfferView {
        disclosure: disclosure_view(disclosure),
        preselected: offer.preselected,
        already_used: offer.already_used,
    })
}

/// 연결 끊기([`host_relay::disconnect`]): 이 릴레이가 `pipeline.relay` 면 `pipeline.mode` 를 `steps` 로(통합 처리였으면),
/// `pipeline.relay`·`pipeline.relays.<id>` 를 지우고 토큰을 지운다. 없는 릴레이여도 토큰은 지운다 — `deleted` 는 토큰이
/// 있었는가다.
pub(crate) fn disconnect(host: &Host, relay_id: &str) -> Result<ApiKeyDeleted, TalkloftError> {
    let done = host_relay::disconnect(host, relay_id).map_err(link_error)?;
    Ok(ApiKeyDeleted {
        deleted: done.token_deleted,
        write: views::write_result(&host.reload()),
    })
}

/// 연결·끊기의 거절은 `Config { code, key_path }`(host [`RelayLinkError::code`]), 설정이 바뀐 뒤의 실패는
/// `RelayUnfinished`, 그 밖은 원래 갈래(설정 읽기·보안 저장소·쓰기 경로)다.
pub(crate) fn link_error(error: RelayLinkError) -> TalkloftError {
    match error {
        RelayLinkError::Read(error) => error.into(),
        RelayLinkError::Secret(error) | RelayLinkError::Restore(error) => error.into(),
        RelayLinkError::NotApplied {
            reason,
            keys_removed,
        } => TalkloftError::RelayUnfinished {
            code: "relay_not_applied".to_owned(),
            reason,
            keys_removed: provider_paths(keys_removed),
            replaced_other: false,
        },
        RelayLinkError::TokenNotStored {
            source,
            keys_removed,
        } => {
            tracing::warn!(error = %source, "relay token not stored");
            TalkloftError::RelayUnfinished {
                code: "relay_token_not_stored".to_owned(),
                reason: None,
                keys_removed: provider_paths(keys_removed),
                replaced_other: false,
            }
        }
        RelayLinkError::Write(error) => error.into(),
        refused => config_error(refused.code().unwrap_or("invalid"), refused.key_path()),
    }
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

fn config_error(code: &str, key_path: impl Into<String>) -> TalkloftError {
    TalkloftError::Config {
        code: code.to_owned(),
        key_path: key_path.into(),
    }
}
