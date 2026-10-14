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
    Sensitive, async_trait,
};

use crate::BuildError;
use crate::http;

/// `LlmRequest` 의 `temperature`·`max_output_tokens` 를 그대로 보낸다.
pub struct OpenAiCompatibleLlm {
    id: String,
    model: String,
    endpoint: Url,
    api_key: Option<SecretString>,
    reasoning_effort: Option<String>,
    text_leaves_device: bool,
    client: Client,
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
        let base = http::base_url(base_url)?;
        Ok(Self {
            id: id.into(),
            model: model.into(),
            endpoint: http::endpoint(&base, "chat/completions")?,
            api_key,
            reasoning_effort: None,
            text_leaves_device: !http::is_loopback(&base),
            client: http::client(http::is_loopback(&base))?,
        })
    }

    /// `llm.providers.<id>` 하나에서 만든다. `api_key` 는 runtime 이 `SecretRef` 를 해석한 값이다.
    pub fn from_config(
        id: &str,
        config: &LlmProviderConfig,
        api_key: Option<SecretString>,
    ) -> Result<Self, BuildError> {
        if config.kind != LlmProviderType::OpenaiCompatible {
            return Err(BuildError::WrongType);
        }
        let base_url = config
            .base_url
            .as_deref()
            .ok_or(BuildError::MissingBaseUrl)?;
        Self::new(id, base_url, config.model.as_str(), api_key)
    }

    /// 요청에 `reasoning_effort` 를 넣는다(OpenAI·Gemini 호환 API 의 추론 줄이기, 예: `"none"`,
    /// `"minimal"`). 받지 않는 서버는 이 필드에 400 을 내므로 기본으로는 보내지 않는다.
    pub fn with_reasoning_effort(mut self, effort: impl Into<String>) -> Self {
        self.reasoning_effort = Some(effort.into());
        self
    }
}

// 주소는 찍지 않는다. `user:pass@` 나 키가 든 쿼리가 있을 수 있다(logging.md).
impl fmt::Debug for OpenAiCompatibleLlm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAiCompatibleLlm")
            .field("id", &self.id)
            .field("model", &self.model)
            .field("has_api_key", &self.api_key.is_some())
            .finish_non_exhaustive()
    }
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<Message<'a>>,
    temperature: f32,
    // OpenAI 는 `max_completion_tokens` 로 옮겨 가는 중이지만 Ollama·llama.cpp·LM Studio 가 모두 받는
    // 이름은 아직 이쪽이다.
    max_tokens: u32,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<&'a str>,
}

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

    async fn complete(
        &self,
        req: LlmRequest,
        cancel: CancelToken,
    ) -> Result<LlmResult, ProviderError> {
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
            temperature: req.temperature,
            max_tokens: req.max_output_tokens,
            stream: false,
            reasoning_effort: self.reasoning_effort.as_deref(),
        };

        let mut request = self.client.post(self.endpoint.clone()).json(&body);
        if let Some(key) = &self.api_key {
            request = request.header(AUTHORIZATION, http::secret_header("Bearer ", key)?);
        }
        let response: ChatResponse = http::send_json(request, &cancel).await?;

        let choice = response.choices.into_iter().next();
        let finish_reason = choice.as_ref().and_then(|c| c.finish_reason.clone());
        let text = choice
            .and_then(|c| c.message)
            .and_then(|m| m.content)
            .unwrap_or_default();
        // 종료 사유를 먼저 본다. 잘리거나 걸러진 응답은 내용이 일부만 오고, 추론 토큰이 한도를 다 쓰면
        // 내용이 비어 오는데 그때도 원인은 「잘림」이다.
        if let Some(reason) = finish_reason.as_deref().and_then(abnormal_finish) {
            return Err(ProviderError::invalid_output(reason));
        }
        if text.trim().is_empty() {
            return Err(ProviderError::invalid_output(http::EMPTY_RESPONSE));
        }
        let usage = response.usage;
        Ok(LlmResult {
            text: Sensitive::new(text),
            model: response.model.unwrap_or_else(|| self.model.clone()),
            input_tokens: usage.as_ref().and_then(|u| u.prompt_tokens),
            output_tokens: usage.as_ref().and_then(|u| u.completion_tokens),
            elapsed: started.elapsed(),
        })
    }
}
