//! OpenAI 호환 Chat Completions (`POST {base_url}/chat/completions`).
//!
//! OpenAI, Gemini(OpenAI 호환), Ollama, llama.cpp 서버, LM Studio, OpenRouter 를 이 하나로 쓴다
//! (D-08). 서버마다 받는 매개변수가 달라서, 요청에는 모두가 받는 필드만 넣는다.

use std::fmt;
use std::time::Instant;

use reqwest::header::AUTHORIZATION;
use reqwest::{Client, Url};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use talkloft_config::config_file::{LlmProviderConfig, LlmProviderType};
use talkloft_core::{
    CancelToken, ChatRole, LlmCapabilities, LlmProvider, LlmRequest, LlmResult, ProviderError,
    Sensitive, TokenMeter, async_trait,
};

use crate::BuildError;
use crate::{http, sampling};

/// `LlmRequest` 의 `max_output_tokens` 를 그대로, `temperature` 는 받는 모델에만 보낸다(`sampling`).
pub struct OpenAiCompatibleLlm {
    id: String,
    model: String,
    endpoint: Url,
    api_key: Option<SecretString>,
    reasoning_effort: Option<String>,
    /// 이 모델이 `temperature` 를 받는가. OpenAI 추론 모델은 1 이 아닌 값을 거부한다.
    sends_temperature: bool,
    text_leaves_device: bool,
    client: Client,
    /// 준비 운전(`warm_up`)만 쓰는 클라이언트. `client` 와 같고(프록시·리다이렉트 규칙) 연결 시간 제한
    /// [`crate::stt::CONNECT_TIMEOUT`] 만 더한다(D-60) — 꺼진 원격 자체 서버에 연결이 응답 없이 걸리면 OS 의 TCP 연결
    /// 제한까지 「모델을 올리는 중」으로 기다리지 않고 곧 실패해 정리가 평소대로 간다. 연결된 뒤의 응답(모델 올리기)에는
    /// 제한을 두지 않는다. 정리 요청은 체인의 `timeout_ms` 가 자르므로 `client` 를 그대로 쓴다.
    warm_up_client: Client,
}

impl OpenAiCompatibleLlm {
    /// `base_url` 은 버전 경로까지 포함한 주소다(`http://localhost:11434/v1`). 키가 없으면
    /// `Authorization` 헤더를 보내지 않는다(Ollama·llama.cpp 등 로컬 서버).
    pub fn new(
        id: impl Into<String>,
        base_url: &str,
        model: impl Into<String>,
        api_key: Option<SecretString>,
    ) -> Result<Self, BuildError> {
        Self::build(id, base_url, model, api_key, false)
    }

    /// [`OpenAiCompatibleLlm::new`] 과 같고, `relay_token` 이면 키가 릴레이 토큰이라 사설망 `http` 에서도 프록시를 쓰지
    /// 않는다([`http::provider_skips_proxy`], D-97).
    fn build(
        id: impl Into<String>,
        base_url: &str,
        model: impl Into<String>,
        api_key: Option<SecretString>,
        relay_token: bool,
    ) -> Result<Self, BuildError> {
        let base = http::base_url(base_url)?;
        let direct = http::provider_skips_proxy(&base, relay_token);
        let model = model.into();
        Ok(Self {
            id: id.into(),
            sends_temperature: sampling::openai_accepts_temperature(&model),
            model,
            endpoint: http::endpoint(&base, "chat/completions")?,
            api_key,
            reasoning_effort: None,
            text_leaves_device: !http::is_loopback(&base),
            client: http::client(direct)?,
            warm_up_client: http::client_with_connect_timeout(direct, crate::stt::CONNECT_TIMEOUT)?,
        })
    }

    /// `llm.providers.<id>` 하나에서 만든다. `api_key` 는 runtime 이 `SecretRef` 를 해석한 값이다.
    pub fn from_config(
        id: &str,
        config: &LlmProviderConfig,
        api_key: Option<SecretString>,
    ) -> Result<Self, BuildError> {
        Self::from_config_with_relay_token(id, config, api_key, false)
    }

    /// [`OpenAiCompatibleLlm::from_config`] 과 같고 `relay_token` 은 [`OpenAiCompatibleLlm::build`] 의 것이다.
    pub(crate) fn from_config_with_relay_token(
        id: &str,
        config: &LlmProviderConfig,
        api_key: Option<SecretString>,
        relay_token: bool,
    ) -> Result<Self, BuildError> {
        if config.kind != LlmProviderType::OpenaiCompatible {
            return Err(BuildError::WrongType);
        }
        let base_url = config
            .base_url
            .as_deref()
            .ok_or(BuildError::MissingBaseUrl)?;
        let llm = Self::build(id, base_url, config.model.as_str(), api_key, relay_token)?;
        Ok(match config.reasoning_effort {
            Some(effort) => llm.with_reasoning_effort(effort.as_str()),
            None => llm,
        })
    }

    /// 요청에 `reasoning_effort` 를 넣는다(OpenAI·Gemini 호환 API 의 추론 줄이기, 예: `"none"`,
    /// `"minimal"`). 받지 않는 서버는 이 필드에 400 을 내므로 기본으로는 보내지 않는다. 설정에서는
    /// `llm.providers.<id>.reasoning_effort` 다.
    pub fn with_reasoning_effort(mut self, effort: impl Into<String>) -> Self {
        self.reasoning_effort = Some(effort.into());
        self
    }

    /// 요청 본문의 매개변수. 본문([`ChatRequest`])과 트레이스 기록([`LlmProvider::request_params`])이
    /// 둘 다 이것으로 만들어 갈라지지 않는다.
    fn params(&self, req: &LlmRequest) -> Params<'_> {
        Params {
            temperature: self.sends_temperature.then_some(req.temperature),
            max_tokens: req.max_output_tokens,
            stream: false,
            reasoning_effort: self.reasoning_effort.as_deref(),
        }
    }
}

// 주소는 찍지 않는다. `user:pass@` 나 키가 든 쿼리가 있을 수 있다(logging.md).
impl fmt::Debug for OpenAiCompatibleLlm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAiCompatibleLlm")
            .field("id", &self.id)
            .field("model", &self.model)
            .field("has_api_key", &self.api_key.is_some())
            .field("reasoning_effort", &self.reasoning_effort)
            .field("sends_temperature", &self.sends_temperature)
            .finish_non_exhaustive()
    }
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<Message<'a>>,
    #[serde(flatten)]
    params: Params<'a>,
}

#[derive(Serialize)]
struct Params<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    // OpenAI 는 `max_completion_tokens` 로 옮겨 가는 중이지만 Ollama·llama.cpp·LM Studio 가 모두 받는
    // 이름은 아직 이쪽이다.
    max_tokens: u32,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<&'a str>,
}

/// 준비 운전 요청(D-54). 정리 요청과 같은 모델 이름이라 서버가 같은 모델을 올린다. 매개변수는 모두가 받는
/// `max_tokens`·`stream` 만 싣는다(`temperature`·`reasoning_effort` 는 모델을 올리는 데 쓰이지 않는다).
#[derive(Serialize)]
struct WarmUpRequest<'a> {
    model: &'a str,
    messages: [Message<'a>; 1],
    max_tokens: u32,
    stream: bool,
}

/// 준비 운전에 보내는 고정 내용. 받아쓴 내용·사전·프롬프트가 아니다.
const WARM_UP_TEXT: &str = "Hi";

#[derive(Serialize)]
struct Message<'a> {
    role: &'static str,
    content: &'a str,
}

#[derive(Deserialize)]
struct ChatResponse {
    model: Option<String>,
    #[serde(default)]
    choices: Vec<Choice>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Choice {
    message: Option<ResponseMessage>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct ResponseMessage {
    content: Option<String>,
}

#[derive(Deserialize)]
struct Usage {
    prompt_tokens: Option<u32>,
    completion_tokens: Option<u32>,
}

/// `stop` 과 사유 없음(필드를 주지 않는 로컬 서버)만 정상 종료다.
fn abnormal_finish(reason: &str) -> Option<&'static str> {
    match reason {
        "stop" => None,
        "length" => Some(http::TRUNCATED),
        "content_filter" => Some(http::CONTENT_FILTERED),
        _ => Some(http::ABNORMAL_STOP),
    }
}

fn role(role: ChatRole) -> &'static str {
    match role {
        ChatRole::User => "user",
        ChatRole::Assistant => "assistant",
    }
}

#[async_trait]
impl LlmProvider for OpenAiCompatibleLlm {
    fn id(&self) -> &str {
        &self.id
    }

    fn capabilities(&self) -> LlmCapabilities {
        LlmCapabilities {
            text_leaves_device: self.text_leaves_device,
        }
    }

    /// 키가 없어도 보낸다(로컬 서버). 그래서 늘 `Some` 이다.
    fn request_params(&self, req: &LlmRequest) -> Option<serde_json::Value> {
        serde_json::to_value(self.params(req)).ok()
    }

    async fn complete(
        &self,
        req: LlmRequest,
        cancel: CancelToken,
    ) -> Result<LlmResult, ProviderError> {
        self.complete_metered(req, cancel, &TokenMeter::default())
            .await
    }

    async fn complete_metered(
        &self,
        req: LlmRequest,
        cancel: CancelToken,
        meter: &TokenMeter,
    ) -> Result<LlmResult, ProviderError> {
        self.answer(req, cancel, meter).await.map_err(|f| f.error)
    }

    /// 고정 내용에 `max_tokens: 1` 로 한 번 보낸다. 응답은 성공 상태이고 JSON 이면 되고, 내용·종료 사유(1토큰이라
    /// 대개 `length`)는 보지 않는다. 연결 시간 제한이 있는 `warm_up_client` 로 보낸다(D-60).
    async fn warm_up(&self, cancel: CancelToken) -> Result<(), ProviderError> {
        let body = WarmUpRequest {
            model: &self.model,
            messages: [Message {
                role: "user",
                content: WARM_UP_TEXT,
            }],
            max_tokens: 1,
            stream: false,
        };
        let mut request = self.warm_up_client.post(self.endpoint.clone()).json(&body);
        if let Some(key) = &self.api_key {
            request = request.header(AUTHORIZATION, http::secret_header("Bearer ", key)?);
        }
        let _: serde::de::IgnoredAny = http::send_json(request, &cancel).await?;
        Ok(())
    }
}

impl OpenAiCompatibleLlm {
    pub(crate) async fn answer(
        &self,
        req: LlmRequest,
        cancel: CancelToken,
        meter: &TokenMeter,
    ) -> Result<LlmResult, http::Failure> {
        let started = Instant::now();
        let system = req.system.expose();
        let mut messages = Vec::with_capacity(req.messages.len() + 1);
        if !system.is_empty() {
            messages.push(Message {
                role: "system",
                content: system,
            });
        }
        messages.extend(req.messages.iter().map(|m| Message {
            role: role(m.role),
            content: m.content.expose(),
        }));
        let body = ChatRequest {
            model: &self.model,
            messages,
            params: self.params(&req),
        };

        let mut request = self.client.post(self.endpoint.clone()).json(&body);
        if let Some(key) = &self.api_key {
            request = request.header(AUTHORIZATION, http::secret_header("Bearer ", key)?);
        }
        let response: ChatResponse = http::send_answer(request, &cancel).await?;
        // 쓸 수 없는 답도 요금이 드므로 종료 사유를 보기 전에 담는다.
        let usage = response.usage.as_ref();
        let input_tokens = usage.and_then(|u| u.prompt_tokens);
        let output_tokens = usage.and_then(|u| u.completion_tokens);
        meter.record(input_tokens, output_tokens);

        let choice = response.choices.into_iter().next();
        // 답의 꼴: 첫 `choices` 항목에 `message` 나 `finish_reason` 이 있다.
        let shaped = choice
            .as_ref()
            .is_some_and(|c| c.message.is_some() || c.finish_reason.is_some());
        let finish_reason = choice.as_ref().and_then(|c| c.finish_reason.clone());
        let text = choice
            .and_then(|c| c.message)
            .and_then(|m| m.content)
            .unwrap_or_default();
        // 종료 사유를 먼저 본다. 잘리거나 걸러진 응답은 내용이 일부만 오고, 추론 토큰이 한도를 다 쓰면
        // 내용이 비어 오는데 그때도 원인은 「잘림」이다.
        if let Some(reason) = finish_reason.as_deref().and_then(abnormal_finish) {
            return Err(ProviderError::invalid_output(reason).into());
        }
        if text.trim().is_empty() {
            return Err(http::Failure {
                error: ProviderError::invalid_output(http::EMPTY_RESPONSE),
                unrecognized: !shaped,
            });
        }
        Ok(LlmResult {
            text: Sensitive::new(text),
            model: response.model.unwrap_or_else(|| self.model.clone()),
            input_tokens,
            output_tokens,
            elapsed: started.elapsed(),
        })
    }
}
