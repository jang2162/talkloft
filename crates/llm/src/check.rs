//! 정리 제공자 확인(D-91 「릴레이 설정과 API 키」의 「시험」): 고정 문장으로 짧은 정리 요청 하나를 보내 연결·키·모델을
//! 가른다. 데스크톱의 API 키 확인과 콘솔의 추론 서버 시험이 함께 쓴다.

use std::time::Duration;

use secrecy::SecretString;
use talkloft_config::config_file::{LlmProviderConfig, LlmProviderType};
use talkloft_core::{
    CancelToken, ChatMessage, ChatRole, LlmRequest, LlmResult, ProviderError, Sensitive, TokenMeter,
};

use crate::http::Failure;
use crate::{AnthropicLlm, OpenAiCompatibleLlm};

/// 확인 요청의 지시문과 본문. 고정 문장이다 — 받아쓴 내용이나 사용자 값을 싣지 않는다.
const CHECK_SYSTEM: &str = "받아쓴 문장의 띄어쓰기와 문장 부호만 고쳐 그대로 돌려준다.";
const CHECK_TEXT: &str = "키 확인 문장입니다";

/// 확인 결과.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LlmCheck {
    /// 정리 요청이 인증을 지났다.
    Connected,
    /// 200 이지만 LLM 의 답이 아니다(JSON 이 아님, 너무 큼, 답의 꼴이 없음). 대개 주소가 틀렸다. [`check_llm`] 만 낸다.
    Unrecognized,
    /// HTTP 401·403, 키가 필요한데 없음.
    AuthFailed,
    /// HTTP 404: 모델이 없다(또는 이 키로 쓸 수 없다).
    ModelNotFound,
    /// 시간 안에 답이 없거나 연결하지 못했다.
    Unreachable,
    /// 그 밖의 분류(`http 500` 등). 화면과 로그에 그대로 쓰므로 주소·키·서버가 준 본문은 싣지 않는다.
    Failed { detail: String },
    /// 이 설정으로는 제공자를 만들 수 없다(주소가 없거나 틀림).
    InvalidConfig,
}

/// `config` 대로 요청을 한 번 보낸다. 제한 시간이 지나면 끊는다.
pub async fn check_llm(
    config: &LlmProviderConfig,
    api_key: Option<SecretString>,
    timeout: Duration,
) -> LlmCheck {
    let request = LlmRequest {
        system: Sensitive::from(CHECK_SYSTEM),
        messages: vec![ChatMessage {
            role: ChatRole::User,
            content: Sensitive::from(CHECK_TEXT),
        }],
        temperature: 0.0,
        max_output_tokens: 32,
    };
    let cancel = CancelToken::new();
    let meter = TokenMeter::default();
    match config.kind {
        LlmProviderType::OpenaiCompatible => {
            let Ok(llm) = OpenAiCompatibleLlm::from_config("check", config, api_key) else {
                return LlmCheck::InvalidConfig;
            };
            within(
                timeout,
                &cancel,
                llm.answer(request, cancel.clone(), &meter),
            )
            .await
        }
        LlmProviderType::Anthropic => {
            let Ok(llm) = AnthropicLlm::from_config("check", config, api_key) else {
                return LlmCheck::InvalidConfig;
            };
            within(
                timeout,
                &cancel,
                llm.answer(request, cancel.clone(), &meter),
            )
            .await
        }
    }
}

async fn within(
    timeout: Duration,
    cancel: &CancelToken,
    answer: impl Future<Output = Result<LlmResult, Failure>>,
) -> LlmCheck {
    match tokio::time::timeout(timeout, answer).await {
        Ok(Ok(_)) => LlmCheck::Connected,
        Ok(Err(failure)) if failure.unrecognized => LlmCheck::Unrecognized,
        Ok(Err(failure)) => llm_check_of(Err(failure.error)),
        Err(_) => {
            cancel.cancel();
            LlmCheck::Unreachable
        }
    }
}

/// 요청 결과 → 확인 결과. 출력이 잘리거나 비어도(`InvalidOutput`) 인증은 지난 것이다.
pub fn llm_check_of(result: Result<(), ProviderError>) -> LlmCheck {
    match result {
        Ok(()) | Err(ProviderError::InvalidOutput { .. }) => LlmCheck::Connected,
        Err(ProviderError::Auth { .. }) => LlmCheck::AuthFailed,
        Err(ProviderError::Timeout | ProviderError::Cancelled) => LlmCheck::Unreachable,
        // 연결 확인은 상태만 보인다.
        Err(ProviderError::LimitExceeded(_)) => LlmCheck::Failed {
            detail: "http 402".to_owned(),
        },
        Err(ProviderError::Unavailable { detail }) => match detail.as_str() {
            "http 404" => LlmCheck::ModelNotFound,
            "connect failed" | "request failed" => LlmCheck::Unreachable,
            _ => LlmCheck::Failed { detail },
        },
    }
}
