//! 게이트웨이(D-74 사용자 결정 5): 인증된 OpenAI 호환 주소 셋. 앱의 `openai_compatible` 제공자(`base_url` = 릴레이
//! 주소 + `/v1`, `api_key: keychain:relay-<id>`)가 그대로 붙는다. 받은 요청을 업스트림 묶음에 순서대로 보내고, 꺼진
//! 업스트림은 건너뛰며, 실패하면 다음으로 간다. 업스트림을 부르는 것은 통합 처리와 같은 `talkloft-llm` 제공자 코드다.
//!
//! - `POST /v1/audio/transcriptions`: multipart `file`(16 kHz 모노 16비트 WAV), `language`, `prompt`. `prompt` 는 앞 조각
//!   문맥으로 넘긴다(용어 목록과 문맥을 앱이 이미 한 글로 묶어 보낸 것이라 다시 가르지 않는다). 답은 `{"text": …}`.
//! - `POST /v1/chat/completions`: `messages`(system·user·assistant), `temperature`, `max_tokens`. 답은 OpenAI 꼴 하나.
//!   출력 검사는 하지 않는다 — 앱이 받은 뒤 자기 체인에서 한다(D-12). 빈 응답만 다음 업스트림으로 넘긴다.
//! - `GET /v1/models`: 업스트림 모델 목록이 아니라 릴레이가 받는 이름 하나(`relay`)다. 요청의 `model` 은 보지 않는다 —
//!   어느 모델을 쓸지는 `relay.yaml` 이 정한다.
//!
//! 요청·응답 본문(오디오·글)은 로그에 남지 않는다. 요청 로그에는 결과를 낸 업스트림 ID 만 더한다.

use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use talkloft_core::{
    CancelToken, ChatMessage, ChatRole, LlmProvider, LlmRequest, ProviderError, Sensitive,
    SttProvider, SttRequest,
};
use talkloft_relay_proto::ErrorCode;

use crate::http::ApiError;
use crate::upstream::Upstreams;
use crate::usage::{
    Delivered, LastTokens, Meter, MeteredLlm, MeteredStt, audio_ms, estimate_input,
};

/// 게이트웨이의 모델 이름.
pub const MODEL_NAME: &str = "relay";

/// `max_tokens` 가 없을 때.
const DEFAULT_MAX_TOKENS: u32 = 1024;

pub struct Transcribed {
    pub text: String,
    pub upstream: String,
}

/// 오디오 하나를 STT 업스트림 묶음으로 전사한다.
pub async fn transcribe(
    upstreams: &Upstreams,
    meter: &Meter,
    pcm: Vec<f32>,
    language: Option<String>,
    prompt: Option<String>,
) -> Result<Transcribed, ApiError> {
    let req = SttRequest {
        pcm: Arc::from(pcm),
        language: language.filter(|l| !l.trim().is_empty()),
        vocabulary: Vec::new(),
        context_terms: 0,
        context_prompt: prompt.filter(|p| !p.trim().is_empty()).map(Sensitive::new),
    };
    let mut last = None;
    for upstream in upstreams.stt.iter().filter(|u| !u.health.is_down()) {
        let cancel = CancelToken::new();
        match call(
            upstream.timeout,
            &cancel,
            MeteredStt::new(upstream, meter).transcribe(req.clone(), cancel.clone()),
        )
        .await
        {
            Ok(result) => {
                meter.delivered(Delivered {
                    gateway_requests: 1,
                    audio_ms: audio_ms(&req),
                    ..Delivered::default()
                });
                return Ok(Transcribed {
                    text: result.text.expose().clone(),
                    upstream: upstream.id.clone(),
                });
            }
            Err(e) => {
                tracing::debug!(upstream = %upstream.id, error = %e.kind(), "gateway stt attempt failed");
                last = Some(e);
            }
        }
    }
    Err(exhausted(last, ErrorCode::SttFailed))
}

pub struct Completed {
    pub body: Value,
    pub upstream: String,
}

#[derive(Deserialize)]
pub struct ChatRequest {
    #[serde(default)]
    messages: Vec<InMessage>,
    temperature: Option<f32>,
    max_tokens: Option<u32>,
    max_completion_tokens: Option<u32>,
}

#[derive(Deserialize)]
struct InMessage {
    role: String,
    #[serde(default)]
    content: Value,
}

/// 받은 요청을 core 의 `LlmRequest` 로 옮긴다. system 메시지는 이어 붙여 system 칸으로, 나머지는 차례대로.
pub(crate) fn to_request(chat: ChatRequest) -> Result<LlmRequest, ApiError> {
    let mut system = Vec::new();
    let mut messages = Vec::new();
    for message in chat.messages {
        let content = match message.content {
            Value::String(text) => text,
            // 글 조각 배열(`[{type: text, text}]`)도 받는다.
            Value::Array(parts) => parts
                .iter()
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join(""),
            _ => String::new(),
        };
        let role = match message.role.as_str() {
            "system" | "developer" => {
                system.push(content);
                continue;
            }
            "user" => ChatRole::User,
            "assistant" => ChatRole::Assistant,
            _ => return Err(ApiError::new(ErrorCode::BadRequest, "unknown message role")),
        };
        messages.push(ChatMessage {
            role,
            content: Sensitive::new(content),
        });
    }
    if messages.is_empty() {
        return Err(ApiError::new(ErrorCode::BadRequest, "no user message"));
    }
    Ok(LlmRequest {
        system: Sensitive::new(system.join("\n\n")),
        messages,
        temperature: chat.temperature.unwrap_or(0.0),
        max_output_tokens: chat
            .max_completion_tokens
            .or(chat.max_tokens)
            .unwrap_or(DEFAULT_MAX_TOKENS),
    })
}

/// 이 요청이 가장 많이 쓸 토큰: 입력의 추정과 출력의 상한.
pub(crate) fn most_tokens(req: &LlmRequest) -> u64 {
    estimate_input(req).saturating_add(u64::from(req.max_output_tokens))
}

pub async fn complete(
    upstreams: &Upstreams,
    meter: &Meter,
    req: LlmRequest,
) -> Result<Completed, ApiError> {
    let tokens = LastTokens::default();
    let mut last = None;
    for upstream in upstreams.llm.iter().filter(|u| !u.health.is_down()) {
        let cancel = CancelToken::new();
        let result = call(
            upstream.timeout,
            &cancel,
            MeteredLlm::new(upstream, meter, &tokens).complete(req.clone(), cancel.clone()),
        )
        .await
        .and_then(|r| {
            if r.text.expose().trim().is_empty() {
                Err(ProviderError::invalid_output("empty response"))
            } else {
                Ok(r)
            }
        });
        match result {
            Ok(result) => {
                meter.delivered(Delivered {
                    gateway_requests: 1,
                    tokens: tokens.get(),
                    ..Delivered::default()
                });
                let body = json!({
                    "id": format!("relay-{}", ulid::Ulid::generate()),
                    "object": "chat.completion",
                    "created": crate::now_ms() / 1000,
                    "model": result.model,
                    "choices": [{
                        "index": 0,
                        "message": { "role": "assistant", "content": result.text.expose() },
                        "finish_reason": "stop",
                    }],
                    "usage": {
                        "prompt_tokens": result.input_tokens,
                        "completion_tokens": result.output_tokens,
                    },
                });
                return Ok(Completed {
                    body,
                    upstream: upstream.id.clone(),
                });
            }
            Err(e) => {
                tracing::debug!(upstream = %upstream.id, error = %e.kind(), "gateway llm attempt failed");
                last = Some(e);
            }
        }
    }
    Err(exhausted(last, ErrorCode::Internal))
}

pub fn models() -> Value {
    json!({
        "object": "list",
        "data": [{ "id": MODEL_NAME, "object": "model", "owned_by": "talkloft-relay" }],
    })
}

/// 업스트림 한 칸을 시간 제한 안에서 부른다. 넘기면 그 칸의 요청을 끊는다.
async fn call<T>(
    timeout: Duration,
    cancel: &CancelToken,
    future: impl std::future::Future<Output = Result<T, ProviderError>>,
) -> Result<T, ProviderError> {
    match tokio::time::timeout(timeout, future).await {
        Ok(result) => result,
        Err(_) => {
            cancel.cancel();
            Err(ProviderError::Timeout)
        }
    }
}

/// 모든 칸이 실패했다(또는 살아 있는 칸이 없다). 앱은 5xx 를 `Unavailable` 로 받아 자기 체인의 다음 칸으로 간다.
fn exhausted(last: Option<ProviderError>, code: ErrorCode) -> ApiError {
    match last {
        None => ApiError::new(ErrorCode::NoUpstream, "no live upstream"),
        Some(e) => ApiError::new(
            code,
            format!("every upstream failed (last: {})", e.kind().as_str()),
        ),
    }
}
