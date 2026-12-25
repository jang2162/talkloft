//! Anthropic Messages API (`POST {base_url}/messages`). `system` 은 메시지 목록이 아니라 별도 필드다.

use std::fmt;
use std::time::Instant;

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

/// Messages API 의 고정 판. 바꾸면 응답 모양이 달라질 수 있다.
const API_VERSION: &str = "2023-06-01";

/// 추론이 켜질 수 있는 요청의 `max_tokens` 에 더하는 여유. 추론 토큰도 `max_tokens` 에 드는데,
/// `LlmRequest::max_output_tokens` 는 답 길이만 보고 잡은 값이다(D-95).
const THINKING_HEADROOM: u32 = 1024;

/// `LlmRequest::temperature` 는 받는 모델에만 보내고, 추론은 끌 수 있는 모델에서 끈다(`sampling`). 끌 수
/// 없는 모델의 지연은 [`AnthropicLlm::with_effort`] 로 줄인다(아래 `Params` 주석).
pub struct AnthropicLlm {
    id: String,
    model: String,
    endpoint: Url,
    api_key: Option<SecretString>,
    effort: Option<String>,
    /// 이 모델이 `temperature` 를 받는가. 모델은 만든 뒤 바뀌지 않으므로 한 번만 판정한다.
    sends_temperature: bool,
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
        let model = model.into();
        Ok(Self {
            id: id.into(),
            sends_temperature: sampling::anthropic_accepts_temperature(&model),
            model,
            endpoint: http::endpoint(&base, "messages")?,
            api_key,
            effort: None,
            client: http::client(http::is_loopback(&base))?,
        })
    }

    /// 요청에 `output_config.effort`(`low`·`medium`·`high`·`xhigh`·`max`)를 넣는다. 추론을 하는
    /// 모델의 지연을 줄이는 공통 손잡이다. Haiku 4.5 같은 옛 모델은 이 필드를 받지 않으므로 기본으로는
    /// 보내지 않는다. 설정에서는 `llm.providers.<id>.effort` 다.
    pub fn with_effort(mut self, effort: impl Into<String>) -> Self {
        self.effort = Some(effort.into());
        self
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
        let llm = Self::new(
            id,
            config.base_url.as_deref(),
            config.model.as_str(),
            api_key,
        )?;
        Ok(match config.effort {
            Some(effort) => llm.with_effort(effort.as_str()),
            None => llm,
        })
    }

    /// 요청 본문의 매개변수. 본문([`MessagesRequest`])과 트레이스 기록([`LlmProvider::request_params`])이
    /// 둘 다 이것으로 만들어 갈라지지 않는다.
    fn params(&self, req: &LlmRequest) -> Params<'_> {
        let effort = self.effort.as_deref();
        let thinking_off = sampling::anthropic_thinking_off(&self.model, effort);
        // `temperature` 를 받는 모델은 요청하지 않으면 추론하지 않는다. 받지 않는 새 모델은 켤 수 있다.
        let may_think = !thinking_off && !self.sends_temperature;
        let headroom = if may_think { THINKING_HEADROOM } else { 0 };
        Params {
            temperature: self.sends_temperature.then_some(req.temperature),
            max_tokens: req.max_output_tokens.saturating_add(headroom),
            thinking: thinking_off.then_some(Thinking { kind: "disabled" }),
            output_config: effort.map(|effort| OutputConfig { effort }),
        }
    }
}

// 주소는 찍지 않는다. `user:pass@` 나 키가 든 쿼리가 있을 수 있다(logging.md).
impl fmt::Debug for AnthropicLlm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnthropicLlm")
            .field("id", &self.id)
            .field("model", &self.model)
            .field("has_api_key", &self.api_key.is_some())
            .field("effort", &self.effort)
            .field("sends_temperature", &self.sends_temperature)
            .finish_non_exhaustive()
    }
}

#[derive(Serialize)]
struct MessagesRequest<'a> {
    model: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    system: &'a str,
    messages: Vec<Message<'a>>,
    #[serde(flatten)]
    params: Params<'a>,
}

// `temperature` 는 받는 모델에만, `thinking` 은 끌 수 있는 모델을 끌 때만 보낸다. 어느 모델인지는 `sampling`
// 한 곳이 정한다.
// - Opus 4.7 이후·Opus 5·5.5·Sonnet 5·Fable 은 `temperature`·`top_p`·`top_k` 를 보내기만 해도 400,
//   Sonnet 5.5·Haiku 5.5 는 기본값이 아닌 값이면 400 이다.
// - `thinking` 을 생략해도 추론이 꺼지지 않는 모델이 있다. 추론 토큰이 `max_tokens` 를 다 쓰면 답이 한 글자도
//   없이 잘리고, effort 를 낮춰도 추론이 사라지지 않는다. 그래서 기본 모델인 Haiku 5.5 는 effort `high`
//   이하에서 `disabled` 를 보낸다(`xhigh`·`max` 와 함께면 400). 끄는 방법은 모델마다 다르다: Opus 5.5 는
//   끌 수 없고 Sonnet 5.5 는 `between_tools` 만 받는다. 끄지 않은 모델에는 `THINKING_HEADROOM` 을 더한다.
#[derive(Serialize)]
struct Params<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking: Option<Thinking>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_config: Option<OutputConfig<'a>>,
}

#[derive(Serialize)]
struct Thinking {
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(Serialize)]
struct OutputConfig<'a> {
    effort: &'a str,
}

#[derive(Serialize)]
struct Message<'a> {
    role: ChatRole,
    content: &'a str,
}

#[derive(Deserialize)]
struct MessagesResponse {
    model: Option<String>,
    #[serde(default, deserialize_with = "present")]
    content: Option<Vec<Block>>,
    stop_reason: Option<String>,
    usage: Option<Usage>,
}

/// 칸이 있는지를 남긴다. 값은 `Vec` 로만 받는다(`null` 은 `malformed response` 다).
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Vec<Block>>, D::Error> {
    Vec::deserialize(d).map(Some)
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

/// `end_turn`·`stop_sequence` 와 사유 없음만 정상 종료다.
fn abnormal_stop(reason: &str) -> Option<&'static str> {
    match reason {
        "end_turn" | "stop_sequence" => None,
        "max_tokens" | "model_context_window_exceeded" => Some(http::TRUNCATED),
        "refusal" => Some(http::REFUSED),
        // `tool_use`·`pause_turn` 등. 도구를 주지 않으므로 붙여넣을 완성된 답이 아니다.
        _ => Some(http::ABNORMAL_STOP),
    }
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

    /// 키가 없으면 요청 없이 `Auth` 로 끝나므로 보낸 것이 없다.
    fn request_params(&self, req: &LlmRequest) -> Option<serde_json::Value> {
        self.api_key.as_ref()?;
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
}

impl AnthropicLlm {
    pub(crate) async fn answer(
        &self,
        req: LlmRequest,
        cancel: CancelToken,
        meter: &TokenMeter,
    ) -> Result<LlmResult, http::Failure> {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled.into());
        }
        let Some(key) = &self.api_key else {
            return Err(ProviderError::auth(http::MISSING_API_KEY).into());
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
            params: self.params(&req),
        };
        let request = self
            .client
            .post(self.endpoint.clone())
            .header("x-api-key", http::secret_header("", key)?)
            .header("anthropic-version", API_VERSION)
            .json(&body);
        let response: MessagesResponse = http::send_answer(request, &cancel).await?;
        // 쓸 수 없는 답도 요금이 드므로 종료 사유를 보기 전에 담는다.
        let usage = response.usage.as_ref();
        let input_tokens = usage.and_then(|u| u.input_tokens);
        let output_tokens = usage.and_then(|u| u.output_tokens);
        meter.record(input_tokens, output_tokens);

        // 거절·문맥 초과는 일부 내용과 함께 올 수 있다. 내용보다 종료 사유를 먼저 본다.
        if let Some(reason) = response.stop_reason.as_deref().and_then(abnormal_stop) {
            return Err(ProviderError::invalid_output(reason).into());
        }
        let shaped = response.content.is_some() || response.stop_reason.is_some();
        let text: String = response
            .content
            .into_iter()
            .flatten()
            .filter_map(|block| match block {
                Block::Text { text } => Some(text),
                Block::Other => None,
            })
            .collect();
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
