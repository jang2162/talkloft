//! STT 전송 표시(D-73 「설정 화면과 「데이터가 기기를 떠난다」 표시」의 `SttDisclosure`): 이 발화의 STT 가 원격을 쓰면
//! 무엇이 어디로 가는가. 데스크톱 화면과 ffi(D-75)가 같은 값을 쓴다 — 판정을 한 곳에 두어 두 플랫폼이 같은 것을 보인다.
//! 화면 문구는 이 값으로 고른다(config.md 「설정 화면: 음성 인식(STT) 방식」). 통합 처리의 것은 [`crate::relay`] 의
//! `PipelineDisclosure` 다.

use serde::Serialize;
use talkloft_config::config_file::{SttProviderConfig, SttProviderType};
use talkloft_config::{ConfigSet, Profile};
use talkloft_llm::relay_proto::Retention;

use crate::Assembly;

/// `openai_compatible` 인데 클라우드로 보는 호스트와 그 회사 이름(D-73 표 `destination`).
const CLOUD_OPENAI_COMPATIBLE_HOSTS: [(&str, &str); 2] =
    [("api.openai.com", "openai"), ("api.groq.com", "groq")];

/// 오디오가 가는 곳.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum SttDestination {
    /// 루프백 주소(이 기기의 서버).
    ThisDevice,
    /// `openai_compatible` 의 그 밖 주소(내 서버).
    OwnServer,
    /// 클라우드 회사(`deepgram`·`elevenlabs`·`openai`·`groq`). 회사 이름은 화면이 고른다.
    Cloud { vendor: String },
}

/// STT 전송 표시. 내용은 없다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SttDisclosure {
    /// 원격 제공자 ID.
    pub provider: String,
    pub destination: SttDestination,
    /// 보내는 곳의 호스트(userinfo·포트·쿼리 없음). 읽을 수 없는 주소면 `None`.
    pub host: Option<String>,
    /// 말한 오디오가 기기를 떠나는가(`this_device` 면 거짓).
    pub audio: bool,
    /// 사전 용어가 실리는가(그 제공자의 `vocabulary`, [`stt_disclosure`] 는 기기 `stt.use_vocabulary` 도 본다).
    pub vocabulary: bool,
    /// 선택 텍스트에서 뽑은 용어가 실리는가(`vocabulary` 이고 그 프로필이 선택 텍스트 맥락을 쓸 때, D-20).
    pub selection_terms: bool,
    /// 앞 문장이 실리는가(`context_prompt` 능력: `openai_compatible` 만, 클라우드 둘은 거짓).
    pub context: bool,
    pub retention: Retention,
}

impl SttDisclosure {
    /// 원격 제공자 하나의 전송 표시. `selected_text` 는 그 발화의 프로필이 선택 텍스트 맥락을 쓰는가다.
    pub fn of(id: &str, provider: &SttProviderConfig, selected_text: bool) -> Option<Self> {
        if !provider.kind.is_remote() {
            return None;
        }
        let url = provider
            .base_url
            .as_deref()
            .or(provider.kind.default_base_url());
        let host = url.and_then(talkloft_llm::url_host);
        let destination = match provider.kind {
            SttProviderType::Deepgram => SttDestination::Cloud {
                vendor: "deepgram".into(),
            },
            SttProviderType::Elevenlabs => SttDestination::Cloud {
                vendor: "elevenlabs".into(),
            },
            _ if url.is_some_and(talkloft_llm::is_loopback_url) => SttDestination::ThisDevice,
            _ => match CLOUD_OPENAI_COMPATIBLE_HOSTS
                .iter()
                .find(|(cloud, _)| host.as_deref() == Some(*cloud))
            {
                Some((_, vendor)) => SttDestination::Cloud {
                    vendor: (*vendor).to_owned(),
                },
                None => SttDestination::OwnServer,
            },
        };
        let retention = match provider.kind {
            // Deepgram 은 늘 `mip_opt_out` 을 싣는다(D-73).
            SttProviderType::Deepgram => Retention::NotStored,
            SttProviderType::Elevenlabs if provider.zero_retention.unwrap_or(false) => {
                Retention::NotStored
            }
            SttProviderType::Elevenlabs => Retention::VendorPolicy,
            _ if matches!(destination, SttDestination::Cloud { .. }) => Retention::VendorPolicy,
            _ => Retention::Unknown,
        };
        let vocabulary = provider.sends_vocabulary();
        Some(Self {
            provider: id.to_owned(),
            audio: destination != SttDestination::ThisDevice,
            destination,
            host,
            vocabulary,
            selection_terms: vocabulary && selected_text,
            context: !provider.kind.is_cloud(),
            retention,
        })
    }
}

/// 이 발화(`profile`, 없으면 기기 설정)의 STT 전송 표시. 방식(프로필 `stt.mode`, 없으면 기기)이 원격을 쓰지 않거나 원격
/// (프로필 `stt.remote`, 없으면 기기 `stt.remote`)이 원격 종류 제공자가 아니면 `None` 이다. 보안 저장소는 읽지 않는다.
///
/// 사전 용어(`vocabulary`)는 제공자의 `vocabulary` 이고 기기 `stt.use_vocabulary` 도 켜져 있을 때만이다 — 꺼져 있으면
/// 요청의 용어 목록에 사전 용어가 없다([`Assembly::stt_settings`]). 선택 텍스트 용어는 그래도 실린다(D-65).
pub fn stt_disclosure(set: &ConfigSet, profile: Option<&Profile>) -> Option<SttDisclosure> {
    let stt = &set.config.stt;
    let mode = profile.and_then(|p| p.stt.mode).unwrap_or(stt.mode);
    if !mode.uses_remote() {
        return None;
    }
    let id = profile
        .and_then(|p| p.stt.remote.as_deref())
        .or(stt.remote.as_deref())?;
    let provider = stt.providers.get(id)?;
    let selected_text = profile.map_or_else(
        || crate::relay::no_profile().context.selected_text,
        |p| p.context.selected_text,
    );
    let mut disclosure = SttDisclosure::of(id, provider, selected_text)?;
    disclosure.vocabulary &= stt.use_vocabulary;
    Some(disclosure)
}

impl Assembly {
    /// 이 구성의 [`stt_disclosure`].
    pub fn stt_disclosure(&self, profile: Option<&Profile>) -> Option<SttDisclosure> {
        stt_disclosure(self.config(), profile)
    }
}

#[cfg(test)]
mod tests;
