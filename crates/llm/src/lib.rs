//! OpenAI 호환·Anthropic 클라이언트. core의 `LlmProvider` 구현과 원격 STT(`OpenAiCompatibleStt`, D-55)·클라우드
//! STT(`DeepgramStt`·`ElevenLabsStt`, D-73)의 `SttProvider` 구현.
//!
//! 제공자는 요청 한 건을 보내고 응답 한 건을 받는 운반만 한다. 프롬프트 조립·출력 검사는 core 의
//! `Cleaner`, 순서·타임아웃·폴백은 `LlmChain`, 설정 전체를 읽어 체인을 만드는 일과 API 키 해석
//! (`SecretRef` → 키체인·환경 변수)은 talkloft-runtime 이 한다(providers.md, D-08).
//!
//! `LlmRequest::temperature` 는 받는 모델에만 보낸다(D-12 보완). 최신 Claude 모델과 OpenAI 추론 모델은
//! 기본값이 아닌 `temperature` 를 400 으로 거부한다. 어느 모델인지는 `sampling` 한 곳이 정하고, 보낸
//! 매개변수는 `LlmProvider::request_params` 로 트레이스에 남는다.
//!
//! 내용 보호(D-24): 요청·응답 본문과 키는 로그·오류 어디에도 내지 않는다. 오류의 `detail` 은
//! `http 503` 같은 분류 문자열뿐이다.

mod anthropic;
mod check;
mod http;
mod models;
mod openai;
mod relay;
mod sampling;
mod stt;

use std::sync::Arc;

use talkloft_config::config_file::{
    LlmProviderConfig, LlmProviderType, SttProviderConfig, SttProviderType,
};
use talkloft_core::{LlmProvider, SttProvider};

pub use anthropic::AnthropicLlm;
pub use check::{LlmCheck, check_llm, llm_check_of};
pub use models::{ListModelsError, check_base_url, list_models};
pub use openai::OpenAiCompatibleLlm;
pub use relay::{RELAY_CHECK_TIMEOUT, RelayCheckError, RelayPipeline, relay_info};
// 릴레이 와이어 타입(`/v1/info`·연결 URI). host·화면이 relay-proto 를 따로 의존하지 않게 다시 내보낸다(D-74 「크레이트 배치」).
pub use stt::deepgram::{DEEPGRAM_BASE_URL, DEEPGRAM_MODEL, DeepgramStt};
pub use stt::elevenlabs::{ELEVENLABS_BASE_URL, ELEVENLABS_MODEL, ElevenLabsStt};
pub use stt::openai::{
    CONTEXT_PROMPT_CHARS, OpenAiCompatibleStt, Prompt, VOCAB_PROMPT_CHARS, build_prompt,
    strip_vocabulary_echo,
};
pub use stt::terms::{DEEPGRAM_TERMS, ELEVENLABS_TERMS, Keyterms, TermLimits, take_keyterms};
pub use stt::wav::{encode_pcm16, encode_wav};
pub use stt::{
    CHECK_TIMEOUT, CONNECT_TIMEOUT, SttCheck, check_connection, check_connection_with_relay_token,
};
pub use talkloft_relay_proto as relay_proto;
// 키를 넘기는 쪽(runtime)이 같은 판의 비밀 값 타입을 쓰도록 다시 내보낸다.
pub use secrecy::SecretString;

/// 주소가 `localhost`·루프백 IP 를 가리키는가(설정 화면의 전송 표시, 진단 정보). 읽을 수 없는 주소는 `false` 다.
pub fn is_loopback_url(text: &str) -> bool {
    http::base_url(text).is_ok_and(|url| http::is_loopback(&url))
}

/// `openai_compatible` 제공자가 `base_url` 로 보내는 요청이 프록시를 쓰지 않는가. 루프백이면 쓰지 않고, `relay_token`(키가
/// 릴레이 토큰)이면 스킴이 `http` 이고 호스트가 루프백·사설망 IP 일 때도 쓰지 않는다(D-97). 읽을 수 없는 주소는 `false` 다.
pub fn provider_skips_proxy(base_url: &str, relay_token: bool) -> bool {
    http::base_url(base_url).is_ok_and(|url| http::provider_skips_proxy(&url, relay_token))
}

/// 주소의 호스트 부분(설정 화면의 「<호스트>로 전송된다」). 읽을 수 없는 주소는 `None` 이다.
pub fn url_host(text: &str) -> Option<String> {
    http::base_url(text)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
}

/// 제공자를 만들 수 없다. 설정 값은 문구에 넣지 않는다 — 주소에 `user:pass@` 나 키가 있을 수 있다.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BuildError {
    #[error("`openai_compatible` 제공자에는 base_url 이 필요하다")]
    MissingBaseUrl,
    #[error("base_url 이 올바른 http(s) 주소가 아니다")]
    InvalidBaseUrl,
    #[error("제공자 type 이 이 구현과 맞지 않는다")]
    WrongType,
    #[error("HTTP 클라이언트를 만들 수 없다")]
    Client,
    #[error("릴레이 `opus_kbps` 가 Opus 가 받는 범위 밖이다")]
    OpusBitrate,
}

/// 설정의 `type` 에 맞는 제공자를 만든다. `api_key` 는 `api_key` 참조를 runtime 이 해석한 값이고,
/// 참조가 없거나 해석하지 못했으면 `None` 이다.
pub fn provider_from_config(
    id: &str,
    config: &LlmProviderConfig,
    api_key: Option<SecretString>,
) -> Result<Arc<dyn LlmProvider>, BuildError> {
    provider_from_config_with_relay_token(id, config, api_key, false)
}

/// [`provider_from_config`] 과 같고, `relay_token` 이면 키가 릴레이 토큰(키 참조 `keychain:relay-<id>`, 판정은 host)이라
/// `openai_compatible` 제공자가 사설망 `http` 주소에서도 프록시를 쓰지 않는다([`provider_skips_proxy`], D-97).
pub fn provider_from_config_with_relay_token(
    id: &str,
    config: &LlmProviderConfig,
    api_key: Option<SecretString>,
    relay_token: bool,
) -> Result<Arc<dyn LlmProvider>, BuildError> {
    Ok(match config.kind {
        LlmProviderType::OpenaiCompatible => Arc::new(
            OpenAiCompatibleLlm::from_config_with_relay_token(id, config, api_key, relay_token)?,
        ),
        LlmProviderType::Anthropic => Arc::new(AnthropicLlm::from_config(id, config, api_key)?),
    })
}

/// 원격 종류 STT 제공자(`openai_compatible`·`deepgram`·`elevenlabs`, D-55·D-73)를 설정의 `type` 대로 만든다. `api_key` 는
/// 키 참조를 runtime 이 해석한 값이고, 참조가 없거나 해석하지 못했으면 `None` 이다. 이 기기 모델(`transcribe_cpp`)은
/// [`BuildError::WrongType`] 이다.
pub fn remote_stt_from_config(
    id: &str,
    config: &SttProviderConfig,
    api_key: Option<SecretString>,
) -> Result<Arc<dyn SttProvider>, BuildError> {
    remote_stt_from_config_with_relay_token(id, config, api_key, false)
}

/// [`remote_stt_from_config`] 과 같고 `relay_token` 은 [`provider_from_config_with_relay_token`] 의 것이다(D-97).
pub fn remote_stt_from_config_with_relay_token(
    id: &str,
    config: &SttProviderConfig,
    api_key: Option<SecretString>,
    relay_token: bool,
) -> Result<Arc<dyn SttProvider>, BuildError> {
    Ok(match config.kind {
        SttProviderType::OpenaiCompatible => Arc::new(
            OpenAiCompatibleStt::from_config_with_relay_token(id, config, api_key, relay_token)?,
        ),
        SttProviderType::Deepgram => Arc::new(DeepgramStt::from_config(id, config, api_key)?),
        SttProviderType::Elevenlabs => Arc::new(ElevenLabsStt::from_config(id, config, api_key)?),
        SttProviderType::TranscribeCpp => return Err(BuildError::WrongType),
    })
}
