//! 통합 처리의 기기 쪽 조립(D-74 「크레이트 배치」의 host 줄, relay.md 「기기 쪽 설정」): 설정 묶음 만들기, 그 발화를
//! 통합 처리로 할지 고르기, 릴레이 토큰 읽기, 전송 표시([`PipelineDisclosure`]), 연결 확인, 연결·끊기([`connect`]·
//! [`disconnect`], 동기화 토큰의 [`connect_token`]·[`synced_relays`]).
//!
//! 데스크톱(`talkloft-runtime` 위의 받아쓰기 흐름)과 Android(`talkloft-ffi`)가 같은 함수를 쓴다. 녹음을 어느 길로 시작할지
//! (`RecordingSession::start` 또는 `start_integrated`)는 부르는 쪽이 [`Assembly::integrated_pipeline`] 의 값으로 정한다.
//!
//! 설정 묶음에는 사용자가 쓴 말(사전·지시문·선택 텍스트)이 들어 있어 로그에 남기지 않는다. 토큰은 [`Secrets`] 로만 읽는다
//! (`keychain:relay-<id>`, 규칙 5).

use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use talkloft_config::bundle::{Bundle, BundleLlm, BundlePrompts, BundleStt};
use talkloft_config::pipeline::RelayConfig;
use talkloft_config::{ConfigSet, Profile};
use talkloft_core::{
    Cleaner, IntegratedPipeline, PipelineBundle, PipelineStart, PipelineTimeouts,
    PromptVersionSource, Sensitive,
};
use talkloft_llm::relay_proto::{Destination, RelayInfo, Retention, UpstreamRole, UpstreamStatus};
use talkloft_llm::{RelayPipeline, SecretString};

pub use talkloft_config::bundle::BUNDLE_SCHEMA;
pub use talkloft_llm::RelayCheckError;
// `/v1/info`·연결 URI 타입. 화면·CLI·ffi 가 relay-proto 를 따로 의존하지 않게 다시 내보낸다.
pub use talkloft_llm::relay_proto;

use crate::Assembly;
use crate::secrets::SecretError;

mod link;
pub use crate::secrets::same_origin;
pub use link::{
    Connected, Disconnected, RelayLinkError, RelaySettings, connect, connect_token, disconnect,
    disconnect_synced, gateway_users, synced_relays, token_name, token_reference, uri_code,
};
pub use link::{DEFAULT_RELAY_ID, ReleaseFailed, SyncReleased, release_synced, replaces_other};
pub use link::{release_preview, sync_relay_in_use};

/// 프로필이 없는 발화의 프로필(`{"id": ""}`, 데스크톱 받아쓰기 흐름의 `profile_defaults` 와 같다).
pub fn no_profile() -> Profile {
    serde_json::from_value(serde_json::json!({ "id": "" }))
        .expect("a profile with only an id has defaults for every other field")
}

/// 그 발화의 설정 묶음(relay.md 「설정 묶음의 꼴」). 값은 기기가 이미 해석한 것이다: 프로필(없으면 [`no_profile`]), 그
/// 프로필의 언어 고르기로 합친 사전과 언어 층(`ConfigSet::resolve_language`, 기기가 단계별 발화에 쓰는 것 그대로), 프롬프트
/// 사용자 층, `stt.use_vocabulary`,
/// `llm.budget_ms`, 그리고 받아쓰기 방식의 선택 텍스트 맥락(그 프로필이 선택 텍스트 맥락을 쓸 때만, D-20). 제공자 정의·API
/// 키·기기 설정은 싣지 않는다.
pub fn bundle(
    config: &ConfigSet,
    profile: Option<&Profile>,
    selected_text: Option<&Sensitive<String>>,
) -> Bundle {
    let language = config.resolve_language(profile);
    let profile = profile.cloned().unwrap_or_else(no_profile);
    let selected_text = selected_text
        .filter(|_| profile.context.selected_text)
        .map(|text| text.expose().clone())
        .filter(|text| !text.trim().is_empty());
    Bundle {
        dictionary: language.dictionary,
        language: language.layer,
        prompts: BundlePrompts::from_prompts(&config.prompts),
        stt: BundleStt {
            use_vocabulary: config.config.stt.use_vocabulary,
        },
        llm: BundleLlm {
            budget_ms: config.config.llm.budget_ms,
        },
        selected_text,
        profile,
    }
}

/// 와이어에 실을 묶음(스키마 판 + JSON 값).
pub fn pipeline_bundle(bundle: &Bundle) -> PipelineBundle {
    PipelineBundle {
        schema: BUNDLE_SCHEMA,
        value: Sensitive::new(bundle.to_json()),
    }
}

/// 기기가 같은 묶음으로 만든 정리기. 릴레이(`apps/relay` 세션)와 같은 재료·같은 순서로 만든다 — 그래서 프롬프트 판 ID 가
/// 같아야 한다(D-74 「결정적 단계가 같은지」). 통합 처리 발화의 기록은 이 프롬프트를 쓴다
/// (`Trace::set_integrated_prompt(&cleaner)`). `source` 는 `prompt_version.source` 이고 판 ID 에는 들지 않는다.
pub fn device_cleaner(bundle: &Bundle, source: PromptVersionSource) -> Cleaner {
    Cleaner::with_language(
        &bundle.profile,
        &bundle.prompts.to_prompts(),
        &bundle.dictionary,
        &bundle.language,
        source,
    )
    .with_selected_text(bundle.selected_text.clone().map(Sensitive::new))
}

/// 통합 처리 발화의 기록 프롬프트를 트레이스에 둔다(relay.md 「트레이스」): 기기가 같은 묶음으로 조립한 프롬프트
/// ([`device_cleaner`]), 출처는 단계별 정리와 같은 규칙([`crate::dictation::prompt_source`], 프로필이 없으면 기본값). 릴레이가
/// 처리하지 않은 발화(폴백)면 core 가 무시한다. 데스크톱 받아쓰기 흐름과 ffi 가 같이 쓴다.
pub fn record_integrated_prompt(
    trace: &mut talkloft_core::Trace,
    bundle: &Bundle,
    profile: Option<&Profile>,
    prompts: &talkloft_config::Prompts,
) {
    let defaults;
    let profile = match profile {
        Some(profile) => profile,
        None => {
            defaults = crate::dictation::profile_defaults();
            &defaults
        }
    };
    let source = crate::dictation::prompt_source(profile, prompts);
    trace.set_integrated_prompt(&device_cleaner(bundle, source));
}

/// 통합 처리 녹음 하나를 시작하는 데 드는 것([`Assembly::integrated_pipeline`]).
pub struct IntegratedStart {
    /// `RecordingSession::start_integrated` 에 넘긴다.
    pub pipeline: IntegratedPipeline,
    /// 그 발화의 묶음. 기록에 쓸 기기 프롬프트([`device_cleaner`])를 이것으로 만든다.
    pub bundle: Bundle,
}

/// 녹음을 시작한 쪽이 아는 발화 메타데이터. core 는 OS 시계를 읽지 않으므로 부르는 쪽이 넣는다.
#[derive(Clone, Debug, Default)]
pub struct UtteranceMeta {
    pub app_id: Option<String>,
    /// 녹음을 시작한 시각(유닉스 밀리초).
    pub started_at_ms: u64,
}

impl Assembly {
    /// 이 발화를 통합 처리로 보낼 릴레이 ID(`PipelineConfig::integrated_relay`): 프로필 `pipeline.mode`(없으면 기기 값)가
    /// `integrated` 이고 기기 `pipeline.relay` 가 가리키는 릴레이가 있을 때만이다. 아니면 단계별이다.
    pub fn integrated_relay(&self, profile: Option<&Profile>) -> Option<&str> {
        self.config()
            .config
            .pipeline
            .integrated_relay(profile)
            .map(|(id, _)| id)
    }

    /// `pipeline.relays.<id>` 를 가리키는 [`RelayPipeline`]. 토큰은 지금 읽는다 — 읽지 못하면 토큰 없이 만들고(세션 열기가
    /// `Auth` 로 실패해 core 가 그 발화를 단계별로 한다) 사유를 `warn` 한 줄로 남긴다(원격 제공자의 키 없음과 같다).
    pub fn relay_pipeline(&self, id: &str) -> Result<RelayPipeline, RelayError> {
        let relay = self.relay_config(id)?;
        let token = match self.relay_token(relay) {
            Ok(token) => Some(token),
            Err(error) => {
                tracing::warn!(relay = id, %error, "relay has no token");
                None
            }
        };
        RelayPipeline::new(id, &relay.base_url, token, relay.opus_kbps).map_err(|source| {
            RelayError::Build {
                relay: id.to_owned(),
                source,
            }
        })
    }

    /// 이 발화를 통합 처리로 시작할 것. 통합 처리가 아니면(위 [`Assembly::integrated_relay`]) `None` 이고 부르는 쪽은
    /// 지금처럼 단계별로 시작한다. 선택 텍스트 명령 방식(D-66)은 부르지 않는다 — 통합 처리는 받아쓰기 방식만이다.
    pub fn integrated_pipeline(
        &self,
        profile: Option<&Profile>,
        selected_text: Option<&Sensitive<String>>,
        meta: UtteranceMeta,
    ) -> Result<Option<IntegratedStart>, RelayError> {
        let Some(id) = self.integrated_relay(profile) else {
            return Ok(None);
        };
        self.integrated_pipeline_via(id, profile, selected_text, meta)
            .map(Some)
    }

    /// [`Assembly::integrated_pipeline`] 과 같되 방식 고르기 없이 릴레이 `id` 로(평가 `talkloft eval --pipeline <ID>`).
    pub fn integrated_pipeline_via(
        &self,
        id: &str,
        profile: Option<&Profile>,
        selected_text: Option<&Sensitive<String>>,
        meta: UtteranceMeta,
    ) -> Result<IntegratedStart, RelayError> {
        let relay = self.relay_config(id)?;
        let provider = Arc::new(self.relay_pipeline(id)?);
        let bundle = bundle(self.config(), profile, selected_text);
        let start = PipelineStart {
            bundle: pipeline_bundle(&bundle),
            profile_id: profile.map(|p| p.id.clone()).filter(|id| !id.is_empty()),
            app_id: meta.app_id,
            language: self.stt_settings(profile).language,
            started_at_ms: meta.started_at_ms,
        };
        Ok(IntegratedStart {
            pipeline: IntegratedPipeline {
                provider,
                start,
                timeouts: timeouts(relay),
            },
            bundle,
        })
    }

    /// 전송 표시(D-74 「기기 쪽 설정과 화면」): 이 발화를 통합 처리로 보내면 무엇이 어디로 가는가. 통합 처리가 아니면
    /// `None`. 업스트림 목록은 릴레이의 자기 신고(`/v1/info`, [`Assembly::check_relay`])를 받았을 때만 채운다 — 화면은 연
    /// 때 한 번 묻는다(규칙 11).
    pub fn pipeline_disclosure(
        &self,
        profile: Option<&Profile>,
        info: Option<&RelayInfo>,
    ) -> Option<PipelineDisclosure> {
        let id = self.integrated_relay(profile)?;
        relay_disclosure(self.config(), id, profile, info)
    }

    /// 연결 확인([`check`]).
    pub async fn check_relay(&self, id: &str) -> Result<RelayInfo, RelayCheckFailure> {
        check(self.config(), self.secrets(), id).await
    }

    fn relay_config(&self, id: &str) -> Result<&RelayConfig, RelayError> {
        self.config()
            .config
            .pipeline
            .relays
            .get(id)
            .ok_or_else(|| RelayError::UnknownRelay(id.to_owned()))
    }

    fn relay_token(&self, relay: &RelayConfig) -> Result<SecretString, SecretError> {
        self.secrets().resolve(&relay.token, &relay.base_url)
    }
}

/// 릴레이 `id` 로 통합 처리하면 무엇이 어디로 가는가(방식 고르기 없이). 「릴레이」 화면이 「통합 처리로 받아쓰기」를 켜기
/// 전에도 보인다. 없는 릴레이면 `None`. 업스트림 목록은 `/v1/info` 를 받았을 때만 채운다.
pub fn relay_disclosure(
    config: &ConfigSet,
    id: &str,
    profile: Option<&Profile>,
    info: Option<&RelayInfo>,
) -> Option<PipelineDisclosure> {
    let relay = config.config.pipeline.relays.get(id)?;
    let selected_text = profile.map_or_else(
        || no_profile().context.selected_text,
        |p| p.context.selected_text,
    );
    Some(PipelineDisclosure {
        relay: id.to_owned(),
        relay_host: talkloft_llm::url_host(&relay.base_url).unwrap_or_default(),
        sends: PipelineSends {
            audio: true,
            dictionary: true,
            style_and_instructions: true,
            selected_text,
        },
        upstreams: info.map(|info| {
            info.upstreams
                .iter()
                .map(|u| UpstreamDisclosure {
                    id: u.id.clone(),
                    role: u.role,
                    destination: u.destination.clone(),
                    host: u.host.clone(),
                    retention: u.retention,
                    status: u.status,
                })
                .collect()
        }),
    })
}

/// 연결 확인: 릴레이에 `/v1/info` 를 한 번 묻는다(사람이 누를 때만, 규칙 11). 그 릴레이의 토큰만 읽는다 — 구성을 만들지
/// 않으므로 다른 제공자의 키를 읽지 않는다(CLI `talkloft relay check`). 토큰을 읽지 못하면 묻지 않는다.
pub async fn check(
    config: &ConfigSet,
    secrets: &crate::Secrets,
    id: &str,
) -> Result<RelayInfo, RelayCheckFailure> {
    let relay = config
        .config
        .pipeline
        .relays
        .get(id)
        .ok_or_else(|| RelayCheckFailure::UnknownRelay(id.to_owned()))?;
    let token = secrets
        .resolve(&relay.token, &relay.base_url)
        .map_err(RelayCheckFailure::Token)?;
    talkloft_llm::relay_info(&relay.base_url, Some(&token))
        .await
        .map_err(RelayCheckFailure::Check)
}

/// 릴레이가 이 기기의 설정 묶음을 읽는가(`/v1/info` 의 `bundle_schema`). 읽지 못하면 세션 열기가 400 `schema` 로 거절되고
/// 모든 발화가 단계별로 폴백한다 — 릴레이 이미지를 올리라고 알린다.
pub fn reads_this_bundle(info: &RelayInfo) -> bool {
    info.bundle_schema >= BUNDLE_SCHEMA
}

/// `pipeline.relays.<id>` 의 시간 제한(기기 쪽, 생략하면 10초·30초).
pub fn timeouts(relay: &RelayConfig) -> PipelineTimeouts {
    PipelineTimeouts {
        request: Duration::from_millis(u64::from(relay.timeout_ms())),
        finish: Duration::from_millis(u64::from(relay.finish_timeout_ms())),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RelayError {
    #[error("`{0}`는 `pipeline.relays`에 없는 릴레이입니다")]
    UnknownRelay(String),
    #[error("릴레이 `{relay}`를 만들지 못했습니다: {source}")]
    Build {
        relay: String,
        source: talkloft_llm::BuildError,
    },
}

/// 연결 확인이 실패한 까닭. 화면·CLI 는 [`RelayCheckFailure::code`] 로 문구를 고른다(D-70).
#[derive(Debug, thiserror::Error)]
pub enum RelayCheckFailure {
    #[error("`{0}`는 `pipeline.relays`에 없는 릴레이입니다")]
    UnknownRelay(String),
    #[error("릴레이 토큰을 읽지 못했습니다: {0}")]
    Token(SecretError),
    #[error("{0}")]
    Check(RelayCheckError),
}

impl RelayCheckFailure {
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownRelay(_) => "unknown_relay",
            Self::Token(error) => error.screen_code().unwrap_or("missing_token"),
            Self::Check(error) => error.code(),
        }
    }
}

/// 통합 처리의 전송 표시. 데스크톱 화면과 ffi 가 같은 값을 쓴다. 내용은 없다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PipelineDisclosure {
    /// 릴레이 ID.
    pub relay: String,
    /// 릴레이 주소의 호스트(「relay.home.ts.net 로 전송된다」).
    pub relay_host: String,
    pub sends: PipelineSends,
    /// 릴레이가 신고한 업스트림. 연결 확인을 하지 않았으면 `None`.
    pub upstreams: Option<Vec<UpstreamDisclosure>>,
}

/// 릴레이로 나가는 것.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PipelineSends {
    /// 말한 오디오(Opus 조각).
    pub audio: bool,
    /// 사전(용어·치환).
    pub dictionary: bool,
    /// 프로필 말투·지시문과 프롬프트 사용자 층.
    pub style_and_instructions: bool,
    /// 선택 텍스트 맥락(그 프로필이 쓸 때, D-20).
    pub selected_text: bool,
}

/// 릴레이가 신고한 업스트림 하나(`/v1/info`). 값은 릴레이의 자기 신고다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpstreamDisclosure {
    pub id: String,
    pub role: UpstreamRole,
    pub destination: Destination,
    pub host: String,
    pub retention: Retention,
    pub status: UpstreamStatus,
}

impl PipelineDisclosure {
    /// 클라우드 업스트림 회사 이름(겹치지 않게, 신고 순서). 화면이 「그 회사 이름을 함께 보인다」.
    pub fn cloud_vendors(&self) -> Vec<&str> {
        let mut vendors: Vec<&str> = Vec::new();
        for upstream in self.upstreams.iter().flatten() {
            if let Destination::Cloud { vendor } = &upstream.destination
                && !vendors.contains(&vendor.as_str())
            {
                vendors.push(vendor);
            }
        }
        vendors
    }
}

#[cfg(test)]
mod tests;
