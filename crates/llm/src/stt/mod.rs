//! 원격 STT 제공자(providers.md 「원격 STT 제공자」·「클라우드 STT 제공자 (D-73)」).
//!
//! - `openai`: OpenAI 전사 API 형식(`openai_compatible`, D-55).
//! - `deepgram`·`elevenlabs`: 클라우드 STT(D-73).
//! - `wav`: 조각 오디오를 요청 본문으로. `terms`: 클라우드 용어 힌트 목록 자르기.
//!
//! 조각마다 요청 하나를 보낸다. HTTP 클라이언트와 오류 분류는 LLM 제공자와 같다(`http`). 조각 오디오는 메모리에서
//! 만들고 디스크에 쓰지 않는다(규칙 4). 로그를 남기지 않는다 — 체인이 칸마다 제공자 ID·분류·걸린 시간을 남긴다.
//! 주소·용어·`prompt`·응답 텍스트는 어디에도 싣지 않는다(D-24).

use std::time::{Duration, Instant};

use secrecy::SecretString;
use talkloft_config::config_file::{SttProviderConfig, SttProviderType};
use talkloft_core::{CancelToken, ProviderError};

use crate::http::{self, CallError};

pub(crate) mod deepgram;
pub(crate) mod elevenlabs;
pub(crate) mod openai;
pub(crate) mod terms;
pub(crate) mod wav;

use deepgram::DeepgramStt;
use elevenlabs::ElevenLabsStt;
use openai::OpenAiCompatibleStt;
use wav::SAMPLE_RATE;

/// 연결 시간 제한(D-55, 판단값). 꺼진 사설망 상대에게 연결이 응답 없이 걸려도 칸의 시간 제한 전체를 기다리지 않는다.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

/// 요청 한 건이 나가지 못했거나 실패한 까닭. 체인에는 [`SendError::into_provider_error`] 로, 연결 확인에는 그대로 쓴다.
pub(crate) enum SendError {
    /// 키 참조가 있는데 키를 얻지 못했다. 보내지 않았다.
    MissingKey,
    Call(CallError),
    Provider(ProviderError),
}

impl SendError {
    pub(crate) fn into_provider_error(self) -> ProviderError {
        match self {
            Self::MissingKey => ProviderError::auth(http::MISSING_API_KEY),
            Self::Call(error) => error.into_provider_error(),
            Self::Provider(error) => error,
        }
    }
}

// --- 연결 확인 ------------------------------------------------------------------

/// 연결 확인의 시간 제한(D-55, 판단값). 모델을 늦게 올리는 서버를 기다린다.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(20);

/// 연결 확인 결과(config.md 「설정 화면: 음성 인식(STT) 방식」). 로그에는 분류와 상태 코드만 남긴다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SttCheck {
    /// 전사 요청이 성공했다. 걸린 시간.
    Connected(Duration),
    /// 401·403.
    AuthFailed(u16),
    /// 404. 주소에 `/v1` 까지 적었는지.
    NotFound,
    /// 그 밖의 상태 코드(3xx·4xx·5xx).
    ServerError(u16),
    /// 연결하지 못했다(거부, 연결 시간 제한, 이름 풀기 실패).
    ConnectFailed,
    /// [`CHECK_TIMEOUT`] 안에 응답이 없었다.
    TimedOut,
    /// 응답이 그 종류의 꼴이 아니다(1 MiB 넘음 포함).
    MalformedResponse,
    /// 설정에 키 참조가 있는데 키를 얻지 못했다.
    MissingKey,
    /// 주소가 `http(s)` 주소가 아니다(원격 종류가 아닌 제공자 포함).
    InvalidAddress,
}

/// 저장된 원격 종류 STT 설정으로 1초짜리 무음(16 kHz 0 샘플)을 그 종류의 전사 요청 하나로 보낸다(D-55·D-73). 누를
/// 때만 부른다(규칙 11). `prompt`·용어는 싣지 않고(받아쓴 내용·사전 용어가 나가지 않는다) 응답 텍스트는 버린다.
/// `language` 는 저장된 `stt.language` 다(클라우드는 제공자의 `language` 가 있으면 그것).
pub async fn check_connection(
    config: &SttProviderConfig,
    language: Option<&str>,
    api_key: Option<SecretString>,
) -> SttCheck {
    check_connection_with_relay_token(config, language, api_key, false).await
}

/// [`check_connection`] 과 같고, `relay_token` 은 [`crate::remote_stt_from_config_with_relay_token`] 의 것이다 — 키가 릴레이
/// 토큰이면 `openai_compatible` 확인 요청도 사설망 `http` 주소에서 프록시를 쓰지 않는다(D-97). 발화 때의 제공자와 같은
/// 생성 경로라 둘의 프록시 규칙이 갈리지 않는다.
pub async fn check_connection_with_relay_token(
    config: &SttProviderConfig,
    language: Option<&str>,
    api_key: Option<SecretString>,
    relay_token: bool,
) -> SttCheck {
    let silence = vec![0.0f32; SAMPLE_RATE as usize];
    let cancel = CancelToken::new();
    let started = Instant::now();
    let result = match config.kind {
        SttProviderType::OpenaiCompatible => {
            let Ok(stt) = OpenAiCompatibleStt::from_config_with_relay_token(
                "check",
                config,
                api_key,
                relay_token,
            ) else {
                return SttCheck::InvalidAddress;
            };
            tokio::time::timeout(CHECK_TIMEOUT, stt.send(&silence, language, None, &cancel)).await
        }
        SttProviderType::Deepgram => {
            let Ok(stt) = DeepgramStt::from_config("check", config, api_key) else {
                return SttCheck::InvalidAddress;
            };
            tokio::time::timeout(CHECK_TIMEOUT, stt.send(&silence, language, &[], &cancel)).await
        }
        SttProviderType::Elevenlabs => {
            let Ok(stt) = ElevenLabsStt::from_config("check", config, api_key) else {
                return SttCheck::InvalidAddress;
            };
            tokio::time::timeout(CHECK_TIMEOUT, stt.send(&silence, language, &[], &cancel)).await
        }
        SttProviderType::TranscribeCpp => return SttCheck::InvalidAddress,
    };
    match result {
        Err(_) => SttCheck::TimedOut,
        Ok(Ok(_)) => SttCheck::Connected(started.elapsed()),
        // 헤더로 보낼 수 없는 키(`Provider`)는 보내지 못했다는 점에서 없는 키와 같다.
        Ok(Err(SendError::MissingKey | SendError::Provider(_))) => SttCheck::MissingKey,
        Ok(Err(SendError::Call(error))) => match error {
            CallError::Status(status) => match status.as_u16() {
                code @ (401 | 403) => SttCheck::AuthFailed(code),
                404 => SttCheck::NotFound,
                code => SttCheck::ServerError(code),
            },
            CallError::Limit(_) => SttCheck::ServerError(402),
            CallError::Connect | CallError::Request => SttCheck::ConnectFailed,
            CallError::Timeout | CallError::Cancelled => SttCheck::TimedOut,
            CallError::TooLarge | CallError::Malformed => SttCheck::MalformedResponse,
        },
    }
}
