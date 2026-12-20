//! 설정 창 「릴레이」 화면(D-74 「기기 쪽 설정과 화면」의 데스크톱 몫, 작업 E): 연결 URI 붙여넣기로 연결, 연결 확인
//! (`/v1/info`, 누를 때와 화면을 연 때 한 번, 규칙 11), 전송 표시, 「통합 처리로 받아쓰기」, 연결 끊기, 해제 안내.
//!
//! 연결·끊기의 규칙(ID 꼴, 주소 사전 검사, 토큰은 보안 저장소에만, 다시 연결의 칸 보존, 실패 되돌리기, 끊기 순서)은 host
//! `relay::connect`·`disconnect` 의 것이고 Android ffi 와 같다. 여기는 그것을 앱의 쓰기 경로(단축키·STT 뒤처리)로 부르고
//! 화면 값으로 바꾼다. 연결 URI·토큰은 받자마자 `SecretString` 으로 감싸고 로그·오류·화면 값에 싣지 않는다.
//!
//! 동기화 서버의 릴레이를 함께 쓰는 길(D-91 「앱의 연결」, 명령은 `sync.rs`)의 흐름도 여기 있다: 제안의 화면 값, 기기
//! 토큰으로 잇기, 동기화를 끊기 전에 함께 끊기.
//!
//! 「통합 처리로 받아쓰기」(`pipeline.mode`)·프로필 「처리 방식」·「릴레이 주소 쓰기」는 설정 화면의 칸 쓰기(`save_setting`·
//! `save_profile`)로 쓴다 — 바꿀 것은 이 모듈의 순수 함수가 만든다.

use std::sync::Arc;

use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use specta::Type;
use talkloft_config::pipeline::PipelineMode;
use talkloft_config::settings::Change;
use talkloft_config::{ConfigSet, KeyPath};
use talkloft_runtime::relay::relay_proto::{
    Destination, RelayInfo, Retention, UpstreamRole, UpstreamStatus, UriError,
};
use talkloft_runtime::relay::{
    self as host_relay, PipelineDisclosure, RelayLinkError, RelaySettings, SyncReleased,
};
use talkloft_runtime::settings::{Edit, LoadedSettings};
use talkloft_runtime::sync::{RelayOffer, RelayOfferFailure};
use talkloft_runtime::{Secrets, SettingsReadError, SettingsWriteError, SettingsWritten};
use tauri::State;

use crate::commands::{CommandError, CommandResult as Result, blocking, services};
use crate::settings_screen::FieldErrorCode;
use crate::settings_screen::stt::RetentionView;
use crate::settings_screen::{self, FieldError};
use crate::shell::{Services, Shell};

/// 데스크톱이 연결하는 릴레이의 ID. 화면은 릴레이 하나를 다룬다 — 이미 있으면 그 ID 로 다시 연결한다(주소·토큰만 바뀜).
/// URI 에는 ID 가 없다(relay-proto). 설계 문서의 예와 같은 이름이다.
pub const DESKTOP_RELAY_ID: &str = host_relay::DEFAULT_RELAY_ID;

/// 게이트웨이(OpenAI 호환 주소)의 모델 이름. 릴레이는 요청의 `model` 을 보지 않는다(relay.md 「게이트웨이」) — 새 제공자를
/// 만들 때만 쓴다(`openai_compatible` 은 모델이 필수다).
pub const GATEWAY_MODEL: &str = "relay";

// ---- 화면 값 ----

/// 처리 방식(`pipeline.mode`). 프로필 칸은 `None` 이 「기본 따름」이다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PipelineChoice {
    Steps,
    Integrated,
}

impl From<PipelineMode> for PipelineChoice {
    fn from(mode: PipelineMode) -> Self {
        match mode {
            PipelineMode::Steps => Self::Steps,
            PipelineMode::Integrated => Self::Integrated,
        }
    }
}

impl PipelineChoice {
    fn mode(self) -> PipelineMode {
        match self {
            Self::Steps => PipelineMode::Steps,
            Self::Integrated => PipelineMode::Integrated,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct RelayScreenView {
    /// 화면이 다루는 릴레이(`pipeline.relay`, 없으면 `pipeline.relays` 의 첫 것). 없으면 「릴레이에 연결」 카드.
    pub relay: Option<RelayConnectionView>,
    /// 기기 `pipeline.mode` 가 `integrated` 다(「통합 처리로 받아쓰기」).
    pub integrated: bool,
    /// 자기 방식이 통합 처리인 프로필. 릴레이를 연결하면 기기 방식과 상관없이 곧바로 릴레이로 간다(부작용 ①).
    pub integrated_profiles: Vec<RelayProfileView>,
    /// 기기 설정(프로필 없음)으로 이 릴레이에 보내면 무엇이 가는가. 업스트림은 연결 확인([`relay_check`])이 채운다.
    pub disclosure: Option<PipelineDisclosureView>,
    /// 이 릴레이 토큰을 게이트웨이 키로 쓰는 제공자. 끊으면 키가 없어진다.
    pub gateway_users: Vec<GatewayUserView>,
    /// 동기화 서버에 연결했다 — 해제 안내가 동기화 기기 목록을 함께 적는다(D-74 「대가」 기기 목록 둘).
    pub sync_connected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct RelayConnectionView {
    pub id: String,
    /// 릴레이 주소(userinfo 는 검증이 막는다).
    pub base_url: String,
    pub host: String,
    /// `pipeline.relay` 가 이 릴레이다.
    pub in_use: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct RelayProfileView {
    pub id: String,
    pub name: String,
    pub name_is_default: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum GatewayPart {
    Stt,
    Llm,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct GatewayUserView {
    pub part: GatewayPart,
    pub provider: String,
}

/// 통합 처리 전송 표시(host `PipelineDisclosure`). 내용은 없다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PipelineDisclosureView {
    pub relay: String,
    pub relay_host: String,
    pub audio: bool,
    pub dictionary: bool,
    pub style_and_instructions: bool,
    /// 선택 텍스트 맥락(그 프로필이 쓸 때, D-20).
    pub selected_text: bool,
    /// 릴레이가 신고한 업스트림. 연결 확인을 하지 않았으면 `None`.
    pub upstreams: Option<Vec<RelayUpstreamView>>,
    /// 클라우드 업스트림 회사 이름(겹치지 않게, 신고 순서).
    pub cloud_vendors: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct RelayUpstreamView {
    pub id: String,
    pub role: GatewayPart,
    /// 클라우드면 회사 이름, 자체 서버면 `None`.
    pub vendor: Option<String>,
    pub host: String,
    pub retention: RetentionView,
    pub status: RelayUpstreamStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RelayUpstreamStatus {
    Up,
    Down,
    /// 클라우드 업스트림은 릴레이가 확인하지 않는다.
    Unchecked,
}

pub fn disclosure_view(disclosure: PipelineDisclosure) -> PipelineDisclosureView {
    let cloud_vendors = disclosure
        .cloud_vendors()
        .into_iter()
        .map(str::to_owned)
        .collect();
    PipelineDisclosureView {
        relay: disclosure.relay,
        relay_host: disclosure.relay_host,
        audio: disclosure.sends.audio,
        dictionary: disclosure.sends.dictionary,
        style_and_instructions: disclosure.sends.style_and_instructions,
        selected_text: disclosure.sends.selected_text,
        upstreams: disclosure.upstreams.map(|upstreams| {
            upstreams
                .into_iter()
                .map(|u| RelayUpstreamView {
                    id: u.id,
                    role: match u.role {
                        UpstreamRole::Stt => GatewayPart::Stt,
                        UpstreamRole::Llm => GatewayPart::Llm,
                    },
                    vendor: match u.destination {
                        Destination::OwnServer => None,
                        Destination::Cloud { vendor } => Some(vendor),
                    },
                    host: u.host,
                    retention: match u.retention {
                        Retention::NotStored => RetentionView::NotStored,
                        Retention::VendorPolicy => RetentionView::VendorPolicy,
                        Retention::Unknown => RetentionView::Unknown,
                    },
                    status: match u.status {
                        UpstreamStatus::Up => RelayUpstreamStatus::Up,
                        UpstreamStatus::Down => RelayUpstreamStatus::Down,
                        UpstreamStatus::Unchecked => RelayUpstreamStatus::Unchecked,
                    },
                })
                .collect()
        }),
        cloud_vendors,
    }
}

/// 화면이 다루는 릴레이: `pipeline.relay`(있는 릴레이일 때), 없으면 `pipeline.relays` 의 첫 것.
pub fn screen_relay(set: &ConfigSet) -> Option<&str> {
    let pipeline = &set.config.pipeline;
    pipeline
        .relay
        .as_deref()
        .filter(|id| pipeline.relays.contains_key(*id))
        .or_else(|| pipeline.relays.keys().next().map(String::as_str))
}

pub fn screen_view(
    set: &ConfigSet,
    info: Option<&RelayInfo>,
    sync_connected: bool,
) -> RelayScreenView {
    let pipeline = &set.config.pipeline;
    let relay = screen_relay(set);
    RelayScreenView {
        relay: relay.and_then(|id| {
            let config = pipeline.relays.get(id)?;
            Some(RelayConnectionView {
                id: id.to_owned(),
                base_url: config.base_url.clone(),
                host: talkloft_llm::url_host(&config.base_url).unwrap_or_default(),
                in_use: pipeline.relay.as_deref() == Some(id),
            })
        }),
        integrated: pipeline.mode == PipelineMode::Integrated,
        integrated_profiles: set
            .profiles
            .profiles
            .iter()
            .filter(|p| p.pipeline.mode == Some(PipelineMode::Integrated))
            .map(|p| RelayProfileView {
                id: p.id.clone(),
                name: p.name.clone().unwrap_or_else(|| p.id.clone()),
                name_is_default: crate::default_profile_name::is_default_name(
                    &p.id,
                    p.name.as_deref(),
                ),
            })
            .collect(),
        disclosure: relay
            .and_then(|id| host_relay::relay_disclosure(set, id, None, info))
            .map(disclosure_view),
        gateway_users: relay
            .map(|id| provider_views(host_relay::gateway_users(set, id)))
            .unwrap_or_default(),
        sync_connected,
    }
}

/// host 의 `(stt|llm, 제공자 ID)` 를 화면 값으로.
fn provider_views(users: Vec<(&'static str, String)>) -> Vec<GatewayUserView> {
    users
        .into_iter()
        .map(|(part, provider)| GatewayUserView {
            part: if part == "stt" {
                GatewayPart::Stt
            } else {
                GatewayPart::Llm
            },
            provider,
        })
        .collect()
}

// ---- 칸 쓰기(설정 화면의 `save_setting`·`save_profile`) ----

pub const MODE_KEY: &str = "pipeline.mode";

/// 「통합 처리로 받아쓰기」. 켜기는 사람이 누를 때만이고(규칙 6), 쓰는 릴레이(`pipeline.relay`)가 없으면 거절한다. 끄기는
/// 키를 지운다(기본 `steps`).
pub fn integrated_change(
    on: bool,
    set: &ConfigSet,
) -> std::result::Result<Change, Vec<FieldError>> {
    if !on {
        return Ok(Change::RemoveKey {
            path: KeyPath::parse(MODE_KEY),
        });
    }
    if relay_in_use(set).is_none() {
        return Err(vec![FieldError::config(MODE_KEY, FieldErrorCode::NoRelay)]);
    }
    Ok(Change::SetKey {
        path: KeyPath::parse(MODE_KEY),
        value: json!(PipelineMode::Integrated.as_str()),
    })
}

/// 프로필 「처리 방식」. `None` 은 「기본 따름」(키를 지운다). 통합 처리는 이 기기에 쓰는 릴레이가 없으면 거절한다 —
/// 동기화로 온 값은 이 칸을 지나지 않으므로 그대로 둔다(그 기기에서는 단계별, D-74).
pub fn profile_pipeline_change(
    id: &str,
    mode: Option<PipelineChoice>,
    set: &ConfigSet,
) -> std::result::Result<Change, Vec<FieldError>> {
    let path = KeyPath::parse(MODE_KEY);
    match mode {
        None => Ok(Change::RemoveProfileKey {
            id: id.to_owned(),
            path,
        }),
        Some(PipelineChoice::Integrated) if relay_in_use(set).is_none() => {
            Err(vec![FieldError::coded(
                "profiles",
                MODE_KEY,
                FieldErrorCode::NoRelay,
            )])
        }
        Some(choice) => Ok(Change::SetProfileKey {
            id: id.to_owned(),
            path,
            value: json!(choice.mode().as_str()),
        }),
    }
}

/// 이 프로필(없으면 기기 설정)이 통합 처리를 골랐는데 이 기기에 쓰는 릴레이가 없어 단계별로 처리하는가(프로필 화면의
/// 「이 기기에 릴레이가 없어 단계별로 처리한다」).
pub fn steps_without_relay(set: &ConfigSet, profile: &talkloft_config::Profile) -> bool {
    let pipeline = &set.config.pipeline;
    pipeline.mode_for(Some(profile)) == PipelineMode::Integrated
        && pipeline.integrated_relay(Some(profile)).is_none()
}

fn relay_in_use(set: &ConfigSet) -> Option<&str> {
    let pipeline = &set.config.pipeline;
    pipeline
        .relay
        .as_deref()
        .filter(|id| pipeline.relays.contains_key(*id))
}

/// 게이트웨이 주소(릴레이 주소 + `/v1`).
pub fn gateway_url(base_url: &str) -> String {
    format!("{}/v1", base_url.trim_end_matches('/'))
}

/// 「릴레이 주소 쓰기」가 쓸 게이트웨이(쓰는 릴레이의 `/v1` 주소). 쓰는 릴레이가 없으면 `None`(단추를 숨긴다).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct GatewayView {
    pub relay: String,
    pub base_url: String,
}

pub fn gateway_view(set: &ConfigSet) -> Option<GatewayView> {
    let id = relay_in_use(set)?;
    let relay = set.config.pipeline.relays.get(id)?;
    Some(GatewayView {
        relay: id.to_owned(),
        base_url: gateway_url(&relay.base_url),
    })
}

/// 「음성 인식」 탭 「내 서버」 칸의 「릴레이 주소 쓰기」: `stt.remote` 가 가리키는 `openai_compatible` 제공자의 주소를
/// 게이트웨이로, 키를 `keychain:relay-<id>` 로 한 쓰기에 바꾼다(모델은 그대로). 「내 서버」가 없으면 만들고 `stt.remote` 를
/// 같은 쓰기에서 쓴다(D-74 「게이트웨이로 쓰기」, 새 제공자 종류는 없다).
pub fn gateway_stt_change(loaded: &LoadedSettings) -> std::result::Result<Change, Vec<FieldError>> {
    let set = &loaded.set;
    let Some(gateway) = gateway_view(set) else {
        return Err(vec![FieldError::config(
            settings_screen::stt::REMOTE_KEY_PATH,
            FieldErrorCode::NoRelay,
        )]);
    };
    let key = host_relay::token_reference(&gateway.relay);
    let set_key = |dotted: String, value: Value| Change::SetKey {
        path: KeyPath::parse(&dotted),
        value,
    };
    Ok(match settings_screen::stt::remote_provider(set) {
        Some((id, _)) => Change::Batch(vec![
            set_key(
                format!("stt.providers.{id}.base_url"),
                json!(gateway.base_url),
            ),
            set_key(format!("stt.providers.{id}.api_key"), json!(key)),
        ]),
        None => {
            let id = settings_screen::stt::new_provider_id(
                loaded,
                settings_screen::stt::REMOTE_PROVIDER,
            );
            let mut definition = Map::new();
            definition.insert("type".into(), json!("openai_compatible"));
            definition.insert("base_url".into(), json!(gateway.base_url));
            definition.insert("model".into(), json!(GATEWAY_MODEL));
            definition.insert("api_key".into(), json!(key));
            Change::Batch(vec![
                set_key(format!("stt.providers.{id}"), Value::Object(definition)),
                set_key(settings_screen::stt::REMOTE_KEY_PATH.to_owned(), json!(id)),
            ])
        }
    })
}

/// LLM 화면 「내 서버」(`llm.providers.local`)의 「릴레이 주소 쓰기」: 주소를 게이트웨이로, 키를 `keychain:relay-<id>` 로
/// 한 쓰기에 바꾼다(모델은 그대로). `local` 이 없으면 `openai_compatible` 로 만든다. 체인은 바꾸지 않는다. 대가: 키가 있는
/// 제공자라 준비 운전(D-54)이 기기에서 나가지 않는다(D-74 「대가」).
pub fn gateway_llm_change(set: &ConfigSet) -> std::result::Result<Change, Vec<FieldError>> {
    let Some(gateway) = gateway_view(set) else {
        return Err(vec![FieldError::config(
            settings_screen::llm::LOCAL_BASE_URL_KEY,
            FieldErrorCode::NoRelay,
        )]);
    };
    let key = host_relay::token_reference(&gateway.relay);
    let local = settings_screen::llm::LOCAL_PROVIDER;
    let set_key = |dotted: String, value: Value| Change::SetKey {
        path: KeyPath::parse(&dotted),
        value,
    };
    let openai_local =
        set.config.llm.providers.get(local).is_some_and(|p| {
            p.kind == talkloft_config::config_file::LlmProviderType::OpenaiCompatible
        });
    // 가져오기로 `local` 을 다른 종류(`anthropic`)로 둔 경우에는 주소·키만 바꾸면 쓸 수 없는 제공자가 되므로 통째로 쓴다.
    Ok(if openai_local {
        Change::Batch(vec![
            set_key(
                format!("llm.providers.{local}.base_url"),
                json!(gateway.base_url),
            ),
            set_key(format!("llm.providers.{local}.api_key"), json!(key)),
        ])
    } else {
        set_key(
            format!("llm.providers.{local}"),
            json!({ "type": "openai_compatible", "base_url": gateway.base_url, "model": GATEWAY_MODEL, "api_key": key }),
        )
    })
}

// ---- 연결 거절 → 칸 거절 ----

/// 연결·끊기의 거절을 화면이 알리는 값으로(칸 거절은 D-70 코드). 그 밖(읽기·보안 저장소·쓰기 실패)은 명령 오류다.
pub fn link_refusal(error: RelayLinkError) -> std::result::Result<LinkFailure, CommandError> {
    use talkloft_runtime::settings::WriteError;
    let path = error.key_path();
    let code = match error {
        RelayLinkError::RelayId(_) => FieldErrorCode::RelayId,
        RelayLinkError::Uri(UriError::Scheme) => FieldErrorCode::RelayUriScheme,
        RelayLinkError::Uri(UriError::Version) => FieldErrorCode::RelayUriVersion,
        RelayLinkError::Uri(UriError::NewerVersion(_)) => FieldErrorCode::RelayUriNewer,
        RelayLinkError::Uri(UriError::Token) => FieldErrorCode::RelayUriToken,
        RelayLinkError::Uri(UriError::BaseUrl) => FieldErrorCode::RelayUriAddress,
        RelayLinkError::Address { .. } => FieldErrorCode::RelayAddress,
        RelayLinkError::Read(error) => return Err(CommandError::of_settings_read(error)),
        RelayLinkError::KeyRequired { providers } => {
            return Ok(LinkFailure::KeyRequired { providers });
        }
        RelayLinkError::NotApplied {
            reason,
            keys_removed,
        } => {
            return Ok(LinkFailure::NotApplied {
                reason: reason.map(|error| NotAppliedReason {
                    code: error.code().to_owned(),
                    provider: error.provider().to_owned(),
                }),
                keys_removed: provider_views(keys_removed),
            });
        }
        RelayLinkError::TokenNotStored {
            source,
            keys_removed,
        } => {
            tracing::warn!(error = %source, "relay token not stored");
            return Ok(LinkFailure::TokenNotStored {
                keys_removed: provider_views(keys_removed),
            });
        }
        RelayLinkError::Secret(error) | RelayLinkError::Restore(error) => {
            return Err(CommandError::Keychain.logged(error));
        }
        RelayLinkError::Write(SettingsWriteError::Write(WriteError::Invalid(diagnostics))) => {
            return Ok(LinkFailure::Rejected(FieldError::from_diagnostics(
                &diagnostics,
            )));
        }
        RelayLinkError::Write(error) => return Err(CommandError::of_settings_write(error)),
    };
    tracing::info!(code = ?code, "relay link refused");
    Ok(LinkFailure::Rejected(vec![FieldError::config(&path, code)]))
}

// ---- 앱 쪽 구동 ----

/// 앱의 쓰기 경로(단축키·STT 뒤처리를 하는 [`Services::write_settings`])로 host 의 연결·끊기를 부른다.
pub(crate) struct AppSettings<'a>(pub(crate) &'a Services);

impl RelaySettings for AppSettings<'_> {
    fn stored_settings(&self) -> std::result::Result<LoadedSettings, SettingsReadError> {
        self.0.runtime.stored_settings()
    }

    fn write_settings(
        &self,
        edit: Edit,
    ) -> std::result::Result<SettingsWritten, SettingsWriteError> {
        self.0.write_settings(edit)
    }

    fn secrets(&self) -> &Secrets {
        self.0.runtime.secrets()
    }
}

fn stored(services: &Services) -> Result<LoadedSettings> {
    services
        .runtime
        .stored_settings()
        .map_err(CommandError::of_settings_read)
}

fn sync_connected(services: &Services) -> bool {
    services
        .runtime
        .host()
        .sync()
        .is_some_and(|driver| driver.connected())
}

pub(crate) fn view(services: &Services) -> Result<RelayScreenView> {
    Ok(screen_view(
        &stored(services)?.set,
        None,
        sync_connected(services),
    ))
}

/// 앱이 설정을 적용하지 못한 까닭. `code` 는 [`talkloft_runtime::AssemblyError::code`] 이고 화면이 문구를 고른다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct NotAppliedReason {
    pub code: String,
    pub provider: String,
}

/// 연결 결과. 거절이면 그 칸 옆 오류. `NotApplied`·`TokenNotStored` 는 설정이 이미 바뀐 뒤라 새 화면 값을 함께 싣는다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RelayConnected {
    Connected {
        /// 같은 릴레이에 다시 연결했다(주소·토큰만 바뀜).
        reconnected: bool,
        /// 동기화 서버의 릴레이가 다른 릴레이 자리를 바꿨다. 옛 릴레이의 기기 해제는 그 운영자의 몫이다.
        replaced_other: bool,
        /// 주소가 새 서버가 아니라 `api_key` 를 지운 제공자.
        keys_removed: Vec<GatewayUserView>,
        view: Box<RelayScreenView>,
    },
    Rejected {
        errors: Vec<FieldError>,
    },
    /// 이 릴레이의 토큰이 다른 서버 제공자의 필수 키다. 아무것도 바꾸지 않았다.
    KeyRequired {
        providers: Vec<String>,
    },
    /// 설정은 저장했지만 앱이 적용하지 못했다. 릴레이 토큰이 없다.
    NotApplied {
        reason: Option<NotAppliedReason>,
        replaced_other: bool,
        keys_removed: Vec<GatewayUserView>,
        view: Box<RelayScreenView>,
    },
    /// 설정은 적용했지만 보안 저장소에 토큰을 넣지 못했다.
    TokenNotStored {
        replaced_other: bool,
        keys_removed: Vec<GatewayUserView>,
        view: Box<RelayScreenView>,
    },
}

/// 연결이 되지 않은 까닭 가운데 화면이 따로 알리는 것.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkFailure {
    Rejected(Vec<FieldError>),
    KeyRequired {
        providers: Vec<String>,
    },
    NotApplied {
        reason: Option<NotAppliedReason>,
        keys_removed: Vec<GatewayUserView>,
    },
    TokenNotStored {
        keys_removed: Vec<GatewayUserView>,
    },
}

/// 연결 확인 결과(`/v1/info`, 릴레이의 자기 신고).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RelayCheckView {
    Ok {
        relay_version: String,
        protocol: u32,
        /// 릴레이가 이 앱의 설정 묶음을 읽는가. 거짓이면 모든 통합 처리 발화가 단계별로 폴백한다 — 릴레이를 올리라고 알린다.
        reads_bundle: bool,
        /// 업스트림이 채워진 전송 표시.
        disclosure: Option<PipelineDisclosureView>,
    },
    /// `RelayCheckFailure::code`(`unknown_relay`·`missing_token`·`invalid_address`·`unauthorized`·`connect`·`timeout`·
    /// `status`·`protocol`·`malformed`). 화면이 문구를 고른다.
    Failed { code: String },
}

pub fn check_view(
    set: &ConfigSet,
    id: &str,
    result: std::result::Result<RelayInfo, host_relay::RelayCheckFailure>,
) -> RelayCheckView {
    match result {
        Ok(info) => RelayCheckView::Ok {
            reads_bundle: host_relay::reads_this_bundle(&info),
            relay_version: info.relay_version.clone(),
            protocol: info.protocol,
            disclosure: host_relay::relay_disclosure(set, id, None, Some(&info))
                .map(disclosure_view),
        },
        Err(failure) => {
            tracing::warn!(relay = id, code = failure.code(), error = %failure, "relay check failed");
            RelayCheckView::Failed {
                code: failure.code().to_owned(),
            }
        }
    }
}

// ---- 흐름(명령과 시험이 같이 쓴다) ----

/// 새로 잇는 릴레이의 ID: 화면이 다루는 릴레이, 없으면 [`DESKTOP_RELAY_ID`]. 둘째 값은 그 릴레이가 이미 있는가다.
fn connect_id(set: &ConfigSet) -> (String, bool) {
    match screen_relay(set) {
        Some(id) => (id.to_owned(), true),
        None => (DESKTOP_RELAY_ID.to_owned(), false),
    }
}

pub type LinkResult = std::result::Result<host_relay::Connected, LinkFailure>;

fn link_result(
    result: std::result::Result<host_relay::Connected, RelayLinkError>,
) -> Result<LinkResult> {
    match result {
        Ok(connected) => Ok(Ok(connected)),
        Err(error) => link_refusal(error).map(Err),
    }
}

/// 연결: 화면이 다루는 릴레이가 있으면 그 ID 로 다시 연결하고, 없으면 [`DESKTOP_RELAY_ID`] 다.
pub fn connect_flow(target: &impl RelaySettings, uri: &SecretString) -> Result<LinkResult> {
    let loaded = target
        .stored_settings()
        .map_err(CommandError::of_settings_read)?;
    let (id, _) = connect_id(&loaded.set);
    link_result(host_relay::connect(target, &id, uri))
}

/// 동기화 서버의 릴레이를 함께 쓴 결과.
pub struct UsedSyncRelay {
    pub result: LinkResult,
    /// 그 자리에 다른 릴레이가 있었다([`host_relay::replaces_other`]).
    pub replaced_other: bool,
}

/// 동기화 서버 주소와 기기 토큰으로 [`connect_flow`] 와 같은 ID 에 잇는다. `pipeline.mode` 는 바꾸지 않는다(규칙 6).
pub fn use_sync_relay(
    target: &impl RelaySettings,
    server_url: &str,
    token: SecretString,
) -> Result<UsedSyncRelay> {
    let loaded = target
        .stored_settings()
        .map_err(CommandError::of_settings_read)?;
    let (id, _) = connect_id(&loaded.set);
    let replaced_other = host_relay::replaces_other(target, &loaded.set, &id, server_url, &token);
    Ok(UsedSyncRelay {
        result: link_result(host_relay::connect_token(target, &id, server_url, token))?,
        replaced_other,
    })
}

/// 연결 결과를 화면 값으로. 설정이 바뀐 결과에만 `view` 를 부른다.
pub(crate) fn connected_view(
    result: LinkResult,
    replaced_other: bool,
    view: impl FnOnce() -> Result<RelayScreenView>,
) -> Result<RelayConnected> {
    Ok(match result {
        Ok(connected) => RelayConnected::Connected {
            reconnected: connected.reconnected,
            replaced_other,
            keys_removed: provider_views(connected.keys_removed),
            view: Box::new(view()?),
        },
        Err(LinkFailure::Rejected(errors)) => RelayConnected::Rejected { errors },
        Err(LinkFailure::KeyRequired { providers }) => RelayConnected::KeyRequired { providers },
        Err(LinkFailure::NotApplied {
            reason,
            keys_removed,
        }) => RelayConnected::NotApplied {
            reason,
            replaced_other,
            keys_removed,
            view: Box::new(view()?),
        },
        Err(LinkFailure::TokenNotStored { keys_removed }) => RelayConnected::TokenNotStored {
            replaced_other,
            keys_removed,
            view: Box::new(view()?),
        },
    })
}

/// 연결 뒤처리: 설정이 바뀌었으면 키 상태(API 키 화면·게이트웨이 제공자)를 다시 읽고 화면 값을 만든다.
pub(crate) fn finish_connect(
    services: &Services,
    result: LinkResult,
    replaced_other: bool,
) -> Result<RelayConnected> {
    if !matches!(
        result,
        Err(LinkFailure::Rejected(_) | LinkFailure::KeyRequired { .. })
    ) {
        services.reload_keys();
    }
    connected_view(result, replaced_other, || view(services))
}

// ---- 동기화 서버의 릴레이 ----

/// 「이 서버의 릴레이도 쓰기」의 제안.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SyncRelayOfferView {
    /// `RelayOfferFailure::code`.
    None { code: String },
    Offer {
        host: String,
        disclosure: PipelineDisclosureView,
        preselected: bool,
        already_used: bool,
    },
}

/// 제안을 화면 값으로. 전송 표시는 그 릴레이를 이었다고 치고 「릴레이」 화면과 같은 것을 만든다(설정은 쓰지 않는다).
pub fn offer_view(
    set: &ConfigSet,
    offer: std::result::Result<RelayOffer, RelayOfferFailure>,
) -> SyncRelayOfferView {
    let offer = match offer {
        Ok(offer) => offer,
        Err(failure) => {
            tracing::info!(code = failure.code(), "no relay offer");
            return SyncRelayOfferView::None {
                code: failure.code().to_owned(),
            };
        }
    };
    let (id, _) = connect_id(set);
    let mut preview = set.clone();
    preview.config.pipeline.relays.insert(
        id.clone(),
        talkloft_config::pipeline::RelayConfig {
            base_url: offer.server_url,
            token: talkloft_config::SecretRef::Keychain(host_relay::token_name(&id)),
            timeout_ms: None,
            finish_timeout_ms: None,
            opus_kbps: None,
        },
    );
    match host_relay::relay_disclosure(&preview, &id, None, Some(&offer.info)) {
        Some(disclosure) => SyncRelayOfferView::Offer {
            host: disclosure.relay_host.clone(),
            disclosure: disclosure_view(disclosure),
            preselected: offer.preselected,
            already_used: offer.already_used,
        },
        None => SyncRelayOfferView::None {
            code: "no_relay".to_owned(),
        },
    }
}

/// 동기화를 끊기 전에 함께 끊을 릴레이를 끊지 못한 까닭.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayBlocked {
    pub error: CommandError,
    /// 설정 검증이 거절했으면 그 칸 오류.
    pub errors: Vec<FieldError>,
    /// 실패하기 전에 끊은 릴레이.
    pub released: Vec<String>,
    /// 그 릴레이의 토큰을 키로 쓰던 제공자.
    pub keyless_providers: Vec<String>,
}

fn blocked(error: RelayLinkError) -> RelayBlocked {
    let (error, errors) = match link_refusal(error) {
        Ok(LinkFailure::Rejected(errors)) => (CommandError::SettingsWrite, errors),
        Ok(_) => (CommandError::SettingsWrite, Vec::new()),
        Err(error) => (error, Vec::new()),
    };
    RelayBlocked {
        error,
        errors,
        released: Vec::new(),
        keyless_providers: Vec::new(),
    }
}

/// 동기화를 끊으면 함께 끊기는 릴레이와 키를 잃는 제공자.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type)]
pub struct SharedRelaysView {
    pub relays: Vec<String>,
    pub keyless_providers: Vec<String>,
}

/// 이 기기의 동기화 토큰을 쓰는 릴레이와, 끊으면 키를 잃는 제공자.
pub fn shared_relays(target: &impl RelaySettings) -> Result<SharedRelaysView> {
    host_relay::release_preview(target)
        .map(|preview| SharedRelaysView {
            relays: preview.relays,
            keyless_providers: preview.keyless_providers,
        })
        .map_err(|error| blocked(error).error)
}

/// 그 릴레이를 모두 끊는다. 동기화를 끊기 전에 부른다.
pub fn release_synced_relays(
    target: &impl RelaySettings,
) -> std::result::Result<SyncReleased, RelayBlocked> {
    host_relay::release_synced(target).map_err(|failed| RelayBlocked {
        released: failed.released,
        keyless_providers: failed.keyless_providers,
        ..blocked(failed.error)
    })
}

/// 동기화 끊기 앞의 릴레이 정리 뒤에 키를 다시 읽어야 하는가. 일부만 끊고 실패했을 수도 있어 실패도 읽는다.
pub fn release_changed_keys(released: &std::result::Result<SyncReleased, RelayBlocked>) -> bool {
    !released
        .as_ref()
        .is_ok_and(|done| done.relays.is_empty() && !done.removed_copies)
}

/// 동기화 끊기의 결과.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SyncDisconnectView {
    Disconnected {
        /// 서버에서 이 기기를 해제했다.
        revoked: bool,
        /// 함께 끊은 릴레이의 토큰(이나 그 사본)을 키로 쓰던 제공자.
        keyless_providers: Vec<String>,
    },
    /// 함께 끊을 릴레이를 끊지 못해 동기화를 두었다. 「그래도 끊기」(`force`)로 끊을 수 있다.
    RelayBlocked {
        error: CommandError,
        errors: Vec<FieldError>,
        /// 막히기 전에 끊은 릴레이의 토큰을 키로 쓰던 제공자.
        keyless_providers: Vec<String>,
    },
    /// 릴레이를 끊은 뒤 동기화를 끊지 못했다.
    SyncFailed {
        error: CommandError,
        /// 이미 끊은 릴레이.
        relays: Vec<String>,
        /// 함께 끊은 릴레이의 토큰(이나 그 사본)을 키로 쓰던 제공자.
        keyless_providers: Vec<String>,
    },
}

/// 릴레이를 먼저 끊고(끊고 나면 견줄 토큰이 없다) 동기화를 끊는다. `force` 면 릴레이를 못 끊어도 이어 간다.
pub async fn disconnect_releasing_relays(
    force: bool,
    release: impl Future<Output = Result<std::result::Result<SyncReleased, RelayBlocked>>>,
    disconnect: impl Future<Output = Result<bool>>,
) -> Result<SyncDisconnectView> {
    let released = match release.await? {
        Ok(released) => released,
        Err(RelayBlocked {
            error,
            errors,
            released,
            keyless_providers,
        }) => {
            if !force {
                return Ok(SyncDisconnectView::RelayBlocked {
                    error,
                    errors,
                    keyless_providers,
                });
            }
            tracing::warn!(kind = ?error, "sync disconnect goes on with a relay token left");
            SyncReleased {
                relays: released,
                keyless_providers,
                ..SyncReleased::default()
            }
        }
    };
    let SyncReleased {
        relays,
        keyless_providers,
        ..
    } = released;
    match disconnect.await {
        Ok(revoked) => Ok(SyncDisconnectView::Disconnected {
            revoked,
            keyless_providers,
        }),
        Err(error) if !relays.is_empty() || !keyless_providers.is_empty() => {
            Ok(SyncDisconnectView::SyncFailed {
                error,
                relays,
                keyless_providers,
            })
        }
        Err(error) => Err(error),
    }
}

/// 연결 확인: 화면이 다루는 릴레이에 `/v1/info` 를 한 번 묻는다. 그 릴레이의 토큰만 읽는다.
pub async fn check_flow(set: &ConfigSet, secrets: &Secrets) -> RelayCheckView {
    let Some(id) = screen_relay(set).map(str::to_owned) else {
        return RelayCheckView::Failed {
            code: "unknown_relay".to_owned(),
        };
    };
    let result = host_relay::check(set, secrets, &id).await;
    check_view(set, &id, result)
}

/// 끊기: 화면이 다루는 릴레이를 끊는다. 끊었으면 `true`(없었으면 `false`).
pub fn disconnect_flow(target: &impl RelaySettings) -> Result<bool> {
    let loaded = target
        .stored_settings()
        .map_err(CommandError::of_settings_read)?;
    let Some(id) = screen_relay(&loaded.set).map(str::to_owned) else {
        return Ok(false);
    };
    // 끊기는 설정에 있는 릴레이만 부르므로 칸 거절이 나지 않는다. 쓰기 경로의 거절도 명령 오류로 둔다.
    host_relay::disconnect(target, &id).map_err(|error| blocked(error).error)?;
    Ok(true)
}

// ---- 명령 ----

/// 지금 값. 설정 DB 만 읽고 릴레이에 묻지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn relay_screen(shell: State<'_, Shell>) -> Result<RelayScreenView> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || view(&services)).await?
}

/// 「연결」: 붙여 넣은 연결 URI(`talkloft-relay:<판>:<토큰>:<주소>`)로 연결한다([`connect_flow`]). `pipeline.mode` 는
/// 바꾸지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn relay_connect(shell: State<'_, Shell>, uri: String) -> Result<RelayConnected> {
    let uri = SecretString::from(uri.trim().to_owned());
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let result = connect_flow(&AppSettings(&services), &uri)?;
        finish_connect(&services, result, false)
    })
    .await?
}

/// 「연결 확인」([`check_flow`]): 누를 때와 화면을 연 때 한 번(규칙 11, D-74 「업스트림 상태」).
#[tauri::command]
#[specta::specta]
pub async fn relay_check(shell: State<'_, Shell>) -> Result<RelayCheckView> {
    let services = Arc::clone(services(&shell)?);
    let loaded = {
        let services = Arc::clone(&services);
        blocking(move || stored(&services)).await??
    };
    Ok(check_flow(&loaded.set, services.runtime.secrets()).await)
}

/// 「연결 끊기」([`disconnect_flow`]): 통합 처리였으면 `pipeline.mode` → `steps`, 릴레이 설정·토큰을 지운다. 릴레이 서버의
/// 토큰은 그대로다 — 화면이 서버에서 기기를 해제하라는 안내를 보인다.
#[tauri::command]
#[specta::specta]
pub async fn relay_disconnect(shell: State<'_, Shell>) -> Result<RelayScreenView> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        if disconnect_flow(&AppSettings(&services))? {
            services.reload_keys();
        }
        view(&services)
    })
    .await?
}

#[cfg(test)]
mod tests;
