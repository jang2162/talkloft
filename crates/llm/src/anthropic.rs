//! Anthropic Messages API (`POST {base_url}/messages`). `system` 은 메시지 목록이 아니라 별도 필드다.

use std::fmt;
use std::time::Instant;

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

/// Messages API 의 고정 판. 바꾸면 응답 모양이 달라질 수 있다.
const API_VERSION: &str = "2023-06-01";

pub struct AnthropicLlm {
    id: String,
    model: String,
    endpoint: Url,
    api_key: Option<SecretString>,
    client: Client,
}

impl AnthropicLlm {
    /// `openai_compatible` 의 `base_url` 처럼 버전 경로까지 포함한다.
    pub const DEFAULT_BASE_URL: &str = "https://api.anthropic.com/v1";

    /// 키가 없어도 만든다. 키체인에 항목이 없는 것은 설정 오류가 아니라 호출 때의 `Auth` 다
    /// (providers.md 오류 분류 표 「키 없음」). 그래야 체인이 다음 제공자로 넘어가고 사용자에게 알린다.
    pub fn new(
        id: impl Into<String>,
        base_url: Option<&str>,
        model: impl Into<String>,
        api_key: Option<SecretString>,
    ) -> Result<Self, BuildError> {
        let base = http::base_url(base_url.unwrap_or(Self::DEFAULT_BASE_URL))?;
        Ok(Self {
            id: id.into(),
            model: model.into(),
            endpoint: http::endpoint(&base, "messages")?,
            api_key,
            client: http::client()?,
        })
    }

    /// `llm.providers.<id>` 하나에서 만든다. `api_key` 는 runtime 이 `SecretRef` 를 해석한 값이다.
    pub fn from_config(
        id: &str,
        config: &LlmProviderConfig,
        api_key: Option<SecretString>,
    ) -> Result<Self, BuildError> {
        if config.kind != LlmProviderType::Anthropic {
            return Err(BuildError::WrongType);
        }
        Self::new(
            id,
            config.base_url.as_deref(),
            config.model.as_str(),
            api_key,
        )
    }
}

// 주소는 찍지 않는다. `user:pass@` 나 키가 든 쿼리가 있을 수 있다(logging.md).
impl fmt::Debug for AnthropicLlm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnthropicLlm")
            .field("id", &self.id)
            .field("model", &self.model)
            .field("has_api_key", &self.api_key.is_some())
            .finish_non_exhaustive()
    }
}

// 추론(`thinking`)은 요청에 넣지 않으면 꺼져 있다(cleanup-prompt.md, D-12).
#[derive(Serialize)]
struct MessagesRequest<'a> {
    model: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    system: &'a str,
    messages: Vec<Message<'a>>,
    temperature: f32,
    max_tokens: u32,
}

#[derive(Serialize)]
struct Message<'a> {
    role: ChatRole,
    content: &'a str,
}

#[derive(Deserialize)]
struct MessagesResponse {
    model: Option<String>,
    #[serde(default)]
    content: Vec<Block>,
    stop_reason: Option<String>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Block {
    Text {
        text: String,
    },
    /// `thinking`·`tool_use` 등. 붙여넣을 텍스트가 아니다.
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: Option<u32>,
    output_tokens: Option<u32>,
}

#[async_trait]
impl LlmProvider for AnthropicLlm {
    fn id(&self) -> &str {
        &self.id
    }

    fn capabilities(&self) -> LlmCapabilities {
        LlmCapabilities {
            text_leaves_device: true,
        }
    }

    async fn complete(
        &self,
        req: LlmRequest,
        cancel: CancelToken,
    ) -> Result<LlmResult, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let Some(key) = &self.api_key else {
            return Err(ProviderError::auth(http::MISSING_API_KEY));
        };
        let started = Instant::now();
        let body = MessagesRequest {
            model: &self.model,
            system: req.system.expose(),
            messages: req
                .messages
                .iter()
                .map(|m| Message {
                    role: m.role,
                    content: m.content.expose(),
                })
                .collect(),
            temperature: req.temperature,
            max_tokens: req.max_output_tokens,
        };
        let request = self
            .client
            .post(self.endpoint.clone())
            .header("x-api-key", http::secret_header("", key)?)
            .header("anthropic-version", API_VERSION)
            .json(&body);
        let response: MessagesResponse = http::send_json(request, &cancel).await?;

        if response.stop_reason.as_deref() == Some("max_tokens") {
            return Err(ProviderError::invalid_output(http::TRUNCATED));
        }
        let text: String = response
            .content
            .into_iter()
            .filter_map(|block| match block {
                Block::Text { text } => Some(text),
                Block::Other => None,
            })
            .collect();
        if text.trim().is_empty() {
            return Err(ProviderError::invalid_output(http::EMPTY_RESPONSE));
        }
        let usage = response.usage;
        Ok(LlmResult {
            text: Sensitive::new(text),
            model: response.model.unwrap_or_else(|| self.model.clone()),
            input_tokens: usage.as_ref().and_then(|u| u.input_tokens),
            output_tokens: usage.as_ref().and_then(|u| u.output_tokens),
            elapsed: started.elapsed(),
        })
    }
}
