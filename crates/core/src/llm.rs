//! LLM 제공자 trait (providers.md 「LLM 제공자」).

use std::time::Duration;

use async_trait::async_trait;
use serde::Serialize;

use crate::cancel::CancelToken;
use crate::provider::ProviderError;
use crate::sensitive::Sensitive;

/// 메시지 목록을 보내고 응답 텍스트 하나를 받는다. 프롬프트 조립·출력 검사·재시도는 하지 않는다.
/// 응답은 스트리밍하지 않는다(D-08).
#[async_trait]
pub trait LlmProvider: Send + Sync {
    /// 설정의 제공자 이름(`llm.providers` 의 키). 로그·트레이스에 남는다.
    fn id(&self) -> &str;
    fn capabilities(&self) -> LlmCapabilities;
    /// `req` 로 [`complete`](Self::complete) 가 요청 본문에 싣는 매개변수(내용·`model` 을 뺀 나머지),
    /// 요청을 보내지 않을 것이면(키 없음 등) `None`. 트레이스 `llm_params_json` 이 이 값을 그대로 남긴다.
    ///
    /// 계약: `complete` 는 이 값과 같은 매개변수를 보내야 한다. 다르면 트레이스가 보내지 않은 값을 기록한다
    /// (D-12 의 `temperature` 0 을 거부하는 모델처럼). 구현은 본문과 이 값을 한 함수에서 만든다.
    fn request_params(&self, req: &LlmRequest) -> Option<serde_json::Value>;
    /// HTTP 요청은 `cancel` 이 오면 끊는다. 체인은 타임아웃·예산 초과·취소 때 이 토큰을 켜고 future 를 버린다.
    async fn complete(
        &self,
        req: LlmRequest,
        cancel: CancelToken,
    ) -> Result<LlmResult, ProviderError>;

    /// 준비 운전(D-54): 서버가 모델을 올려 두도록 짧은 요청을 한 번 보낸다. 받아쓴 내용·사전·프롬프트를 담지 않는
    /// 고정 요청이고 응답은 버린다. 보낼지, 시간 제한, 겹침 방지는 부르는 쪽이 정한다. 기본 구현은 아무것도 보내지
    /// 않는다 — 모델을 올려 둘 서버가 없는 제공자(원격 API)다.
    async fn warm_up(&self, cancel: CancelToken) -> Result<(), ProviderError> {
        let _ = cancel;
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct LlmRequest {
    pub system: Sensitive<String>,
    /// few-shot 예시 쌍 + 마지막 user 메시지.
    pub messages: Vec<ChatMessage>,
    /// 원하는 값(D-12 의 0). 실제로 보낼지는 제공자가 모델을 보고 정한다 — 표본 추출 매개변수를 거부하는
    /// 모델에는 보내지 않는다. 보낸 값은 [`LlmProvider::request_params`] 로 남는다.
    pub temperature: f32,
    pub max_output_tokens: u32,
}

#[derive(Clone, Debug)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: Sensitive<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    User,
    Assistant,
}

#[derive(Clone, Debug)]
pub struct LlmResult {
    pub text: Sensitive<String>,
    pub model: String,
    pub input_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
    pub elapsed: Duration,
}

/// providers.md 는 이 구조체의 필드를 정하지 않았다. 지금은 설정 화면의 전송 표시에 쓸 값 하나만 둔다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LlmCapabilities {
    /// 요청 내용이 이 기기 밖으로 나가는가(원격 API면 `true`, 로컬 Ollama 등은 `false`).
    pub text_leaves_device: bool,
}
