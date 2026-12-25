//! `AnthropicLlm`: Messages API 요청 모양, 응답 파싱, 오류 분류, 취소.

mod common;

use std::time::{Duration, Instant};

use common::*;
use serde_json::json;
use talkloft_core::{CancelToken, ErrorKind, LlmProvider, ProviderError, TokenMeter};
use talkloft_llm::AnthropicLlm;
use wiremock::matchers::{body_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// 추론이 켜질 수 있는 모델의 `max_tokens` 에 더하는 여유(D-95).
const THINKING_HEADROOM: u32 = 1024;

fn provider(server: &MockServer) -> AnthropicLlm {
    AnthropicLlm::new(
        "anthropic-fast",
        Some(&format!("{}/v1", server.uri())),
        "claude-fast",
        key(),
    )
    .unwrap()
}

fn provider_for(server: &MockServer, model: &str) -> AnthropicLlm {
    AnthropicLlm::new(
        "anthropic-fast",
        Some(&format!("{}/v1", server.uri())),
        model,
        key(),
    )
    .unwrap()
}

/// 받은 요청 본문들.
async fn bodies(server: &MockServer) -> Vec<serde_json::Value> {
    let requests = server.received_requests().await.unwrap();
    requests.iter().map(|r| r.body_json().unwrap()).collect()
}

/// 본문에서 내용(`system`·`messages`)과 `model` 을 뺀 나머지 = 매개변수.
fn params_of(body: &serde_json::Value) -> serde_json::Value {
    let mut params = body.as_object().unwrap().clone();
    for key in ["model", "system", "messages"] {
        params.remove(key);
    }
    serde_json::Value::Object(params)
}

fn ok_body(content: serde_json::Value, stop_reason: &str) -> serde_json::Value {
    json!({
        "id": "msg_1",
        "type": "message",
        "role": "assistant",
        "model": "claude-fast-20261001",
        "content": content,
        "stop_reason": stop_reason,
        "usage": { "input_tokens": 51, "output_tokens": 9 }
    })
}

async fn mount_ok(server: &MockServer, body: serde_json::Value) {
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

#[tokio::test]
async fn sends_messages_request_with_separate_system() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("x-api-key", KEY_CANARY))
        .and(header("anthropic-version", "2023-06-01"))
        .and(header("content-type", "application/json"))
        .and(body_json(json!({
            "model": "claude-fast",
            "system": SYSTEM_CANARY,
            "messages": [
                { "role": "user", "content": "예시 입력" },
                { "role": "assistant", "content": "예시 출력" },
                { "role": "user", "content": USER_CANARY }
            ],
            // 모르는 모델은 추론이 켜질 수 있는 새 모델로 보고 여유를 더한다.
            "max_tokens": 128 + THINKING_HEADROOM
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(ok_body(
            json!([{ "type": "text", "text": REPLY_CANARY }]),
            "end_turn",
        )))
        .expect(1)
        .mount(&server)
        .await;

    let result = provider(&server)
        .complete(request(), CancelToken::new())
        .await
        .unwrap();

    assert_eq!(result.text.expose(), REPLY_CANARY);
    assert_eq!(result.model, "claude-fast-20261001");
    assert_eq!(result.input_tokens, Some(51));
    assert_eq!(result.output_tokens, Some(9));
    assert_no_canary(&format!("{result:?}"));
}

#[tokio::test]
async fn joins_text_blocks_and_skips_other_blocks() {
    let server = MockServer::start().await;
    mount_ok(
        &server,
        ok_body(
            json!([
                { "type": "thinking", "thinking": "생각", "signature": "s" },
                { "type": "text", "text": "앞부분 " },
                { "type": "text", "text": "뒷부분" }
            ]),
            "end_turn",
        ),
    )
    .await;

    let result = provider(&server)
        .complete(request(), CancelToken::new())
        .await
        .unwrap();

    assert_eq!(result.text.expose(), "앞부분 뒷부분");
}

#[tokio::test]
async fn missing_key_is_auth_without_request() {
    let server = MockServer::start().await;
    mount_ok(
        &server,
        ok_body(json!([{ "type": "text", "text": "x" }]), "end_turn"),
    )
    .await;
    let llm = AnthropicLlm::new(
        "anthropic-fast",
        Some(&format!("{}/v1", server.uri())),
        "claude-fast",
        None,
    )
    .unwrap();

    let error = llm
        .complete(request(), CancelToken::new())
        .await
        .unwrap_err();

    assert_eq!(error, ProviderError::auth("missing api key"));
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn classifies_http_status() {
    let cases = [
        (401, ErrorKind::Auth),
        (403, ErrorKind::Auth),
        (429, ErrorKind::Unavailable),
        (500, ErrorKind::Unavailable),
        // Anthropic 의 과부하 응답.
        (529, ErrorKind::Unavailable),
        (400, ErrorKind::Unavailable),
    ];
    for (status, kind) in cases {
        let server = MockServer::start().await;
        let echo = format!(
            "{{\"type\":\"error\",\"error\":{{\"message\":\"{KEY_CANARY} {USER_CANARY}\"}}}}"
        );
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(status).set_body_string(echo))
            .mount(&server)
            .await;
        let error = provider(&server)
            .complete(request(), CancelToken::new())
            .await
            .unwrap_err();
        assert_eq!(error.kind(), kind, "status {status}: {error:?}");
        assert_eq!(error.to_string(), format!("{kind}: http {status}"));
        assert_error_clean(&error);
    }
}

#[tokio::test]
async fn empty_content_is_invalid_output() {
    let bodies = [
        ok_body(json!([]), "end_turn"),
        ok_body(json!([{ "type": "text", "text": " " }]), "end_turn"),
        ok_body(json!([{ "type": "text", "text": " " }]), "stop_sequence"),
    ];
    for body in bodies {
        let server = MockServer::start().await;
        mount_ok(&server, body.clone()).await;
        let error = provider(&server)
            .complete(request(), CancelToken::new())
            .await
            .unwrap_err();
        assert_eq!(
            error,
            ProviderError::invalid_output("empty response"),
            "{body}"
        );
    }
}

/// 요청 하나를 보내고 본문의 매개변수를 돌려준다.
async fn sent_params(model: &str, effort: Option<&str>) -> serde_json::Value {
    let server = MockServer::start().await;
    mount_ok(
        &server,
        ok_body(json!([{ "type": "text", "text": "x" }]), "end_turn"),
    )
    .await;
    let mut llm = provider_for(&server, model);
    if let Some(effort) = effort {
        llm = llm.with_effort(effort);
    }
    llm.complete(request(), CancelToken::new()).await.unwrap();
    params_of(&bodies(&server).await[0])
}

#[tokio::test]
async fn sends_effort_only_when_set() {
    // D-29: `effort` 는 생략하면 보내지 않는다.
    let unset = sent_params("claude-fast", None).await;
    assert!(unset.get("output_config").is_none(), "{unset}");
    let low = sent_params("claude-fast", Some("low")).await;
    assert_eq!(low["output_config"], json!({ "effort": "low" }));
}

#[tokio::test]
async fn haiku_5_5_turns_thinking_off() {
    // D-95: 추론 토큰도 `max_tokens` 에 들어, 켜 두면 짧은 정리가 추론만 하다 잘린다.
    assert_eq!(
        sent_params("claude-haiku-5-5", None).await,
        json!({ "thinking": { "type": "disabled" }, "max_tokens": 128 })
    );
    for effort in ["low", "medium", "high"] {
        assert_eq!(
            sent_params("claude-haiku-5-5", Some(effort)).await,
            json!({
                "thinking": { "type": "disabled" },
                "max_tokens": 128,
                "output_config": { "effort": effort }
            }),
            "{effort}"
        );
    }
}

#[tokio::test]
async fn haiku_5_5_at_xhigh_keeps_thinking_and_gets_headroom() {
    // 이 둘에서 `disabled` 를 보내면 400 이다.
    for effort in ["xhigh", "max"] {
        assert_eq!(
            sent_params("claude-haiku-5-5", Some(effort)).await,
            json!({
                "max_tokens": 128 + THINKING_HEADROOM,
                "output_config": { "effort": effort }
            }),
            "{effort}"
        );
    }
}

#[tokio::test]
async fn opus_5_5_gets_headroom_only() {
    // 추론을 끌 수 없는 모델이다. `disabled` 는 effort 와 상관없이 400 이다.
    assert_eq!(
        sent_params("claude-opus-5-5", None).await,
        json!({ "max_tokens": 128 + THINKING_HEADROOM })
    );
    assert_eq!(
        sent_params("claude-opus-5-5", Some("low")).await,
        json!({
            "max_tokens": 128 + THINKING_HEADROOM,
            "output_config": { "effort": "low" }
        })
    );
}

#[tokio::test]
async fn haiku_4_5_body_is_unchanged() {
    // 요청하지 않으면 추론하지 않는 모델이다. 여유도 `thinking` 도 싣지 않는다.
    assert_eq!(
        sent_params("claude-haiku-4-5", None).await,
        json!({ "temperature": 0.0, "max_tokens": 128 })
    );
}

#[tokio::test]
async fn sends_temperature_only_to_models_that_accept_sampling_parameters() {
    // 결정 3: `temperature` 0 은 받는 모델에만 보낸다. Claude 4.7 이후(Opus 4.7·4.8·5·5.5, Sonnet 5,
    // Fable)는 보내기만 해도, Sonnet 5.5·Haiku 5.5 는 기본값이 아니면 400 이다. 모르는 모델은 보내지 않는다 —
    // 새 모델일수록 거부하고, 빠뜨려도 400 은 나지 않는다.
    let cases = [
        ("claude-fable-5-1", false),
        ("claude-fable-5", false),
        ("claude-opus-5-5", false),
        ("claude-opus-5", false),
        ("claude-opus-4-8", false),
        ("claude-opus-4-7", false),
        ("claude-sonnet-5-5", false),
        ("claude-sonnet-5", false),
        ("claude-haiku-5-5", false),
        ("claude-fast", false),
        ("claude-opus-6", false),
        ("claude-opus-4-6", true),
        ("claude-sonnet-4-6", true),
        ("claude-haiku-4-5", true),
        ("claude-haiku-4-5-20251001", true),
        ("claude-sonnet-4-5-20250929", true),
        ("claude-opus-4-1-20250805", true),
        ("claude-opus-4-20250514", true),
        ("claude-sonnet-4-0", true),
        ("claude-3-5-haiku-latest", true),
        ("claude-3-7-sonnet-20250219", true),
        // Bedrock·Vertex 꼴 이름도 같은 모델로 본다.
        ("anthropic.claude-haiku-4-5-20251001-v1:0", true),
        ("us.anthropic.claude-opus-4-7", false),
        ("claude-sonnet-4-6@default", true),
        // 접두어만 같은 다른 버전(4-60 등)은 아니다.
        ("claude-sonnet-4-60", false),
    ];
    for (model, sends) in cases {
        let server = MockServer::start().await;
        mount_ok(
            &server,
            ok_body(json!([{ "type": "text", "text": "x" }]), "end_turn"),
        )
        .await;
        provider_for(&server, model)
            .complete(request(), CancelToken::new())
            .await
            .unwrap();
        let body = &bodies(&server).await[0];
        if sends {
            assert_eq!(body["temperature"], json!(0.0), "{model}: {body}");
        } else {
            assert!(body.get("temperature").is_none(), "{model}: {body}");
        }
    }
}

#[tokio::test]
async fn request_params_match_the_body() {
    // 결정 3: 트레이스 `llm_params_json` 에는 제공자가 실제로 보낸 매개변수만 남긴다.
    let cases = [
        ("claude-opus-5-5", Some("low"), 128 + THINKING_HEADROOM),
        ("claude-opus-5-5", None, 128 + THINKING_HEADROOM),
        ("claude-haiku-5-5", None, 128),
        ("claude-haiku-5-5", Some("low"), 128),
        ("claude-haiku-5-5", Some("max"), 128 + THINKING_HEADROOM),
        ("claude-haiku-4-5", None, 128),
        ("claude-sonnet-4-6", Some("max"), 128),
    ];
    for (model, effort, max_tokens) in cases {
        let server = MockServer::start().await;
        mount_ok(
            &server,
            ok_body(json!([{ "type": "text", "text": "x" }]), "end_turn"),
        )
        .await;
        let mut llm = provider_for(&server, model);
        if let Some(effort) = effort {
            llm = llm.with_effort(effort);
        }
        let req = request();
        let recorded = llm.request_params(&req).unwrap();
        llm.complete(req, CancelToken::new()).await.unwrap();
        let body = &bodies(&server).await[0];
        assert_eq!(recorded, params_of(body), "{model} {effort:?}");
        assert_eq!(recorded["max_tokens"], max_tokens, "{model} {effort:?}");
    }
}

#[tokio::test]
async fn request_params_are_none_when_no_request_is_sent() {
    // 키가 없으면 요청 없이 `Auth` 로 끝난다. 보낸 매개변수가 없다.
    let server = MockServer::start().await;
    let llm = AnthropicLlm::new(
        "anthropic-fast",
        Some(&format!("{}/v1", server.uri())),
        "claude-haiku-4-5",
        None,
    )
    .unwrap();
    assert_eq!(llm.request_params(&request()), None);
    let error = llm
        .complete(request(), CancelToken::new())
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Auth);
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn abnormal_stop_reasons_are_invalid_output_even_with_text() {
    // 거절·문맥 초과는 일부 내용과 함께 올 수 있다. 붙여넣으면 말한 내용이 사라진다.
    let cases = [
        ("max_tokens", "truncated"),
        ("model_context_window_exceeded", "truncated"),
        ("refusal", "refused"),
        ("pause_turn", "abnormal stop"),
        ("tool_use", "abnormal stop"),
        (REPLY_CANARY, "abnormal stop"),
    ];
    for (stop_reason, detail) in cases {
        for content in [json!([{ "type": "text", "text": REPLY_CANARY }]), json!([])] {
            let server = MockServer::start().await;
            mount_ok(&server, ok_body(content, stop_reason)).await;
            let error = provider(&server)
                .complete(request(), CancelToken::new())
                .await
                .unwrap_err();
            assert_eq!(
                error,
                ProviderError::invalid_output(detail),
                "{stop_reason}"
            );
            assert_error_clean(&error);
        }
    }
}

#[tokio::test]
async fn missing_stop_reason_is_success() {
    let server = MockServer::start().await;
    mount_ok(
        &server,
        json!({ "content": [{ "type": "text", "text": "정리됨" }] }),
    )
    .await;
    let result = provider(&server)
        .complete(request(), CancelToken::new())
        .await
        .unwrap();
    assert_eq!(result.text.expose(), "정리됨");
}

#[tokio::test]
async fn max_tokens_stop_is_truncated() {
    let server = MockServer::start().await;
    mount_ok(
        &server,
        ok_body(
            json!([{ "type": "text", "text": REPLY_CANARY }]),
            "max_tokens",
        ),
    )
    .await;
    let error = provider(&server)
        .complete(request(), CancelToken::new())
        .await
        .unwrap_err();
    assert_eq!(error, ProviderError::invalid_output("truncated"));
    assert_error_clean(&error);
}

#[tokio::test]
async fn connection_refused_is_unavailable() {
    let llm = AnthropicLlm::new("a", Some(&closed_base_url().await), "m", key()).unwrap();
    let error = llm
        .complete(request(), CancelToken::new())
        .await
        .unwrap_err();
    assert_eq!(error, ProviderError::unavailable("connect failed"));
}

#[tokio::test]
async fn cancel_during_request_returns_cancelled_immediately() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(ok_body(
                    json!([{ "type": "text", "text": "늦음" }]),
                    "end_turn",
                ))
                .set_delay(SLOW),
        )
        .mount(&server)
        .await;
    let cancel = CancelToken::new();
    cancel_after(&cancel, Duration::from_millis(50));

    let started = Instant::now();
    let error = provider(&server)
        .complete(request(), cancel)
        .await
        .unwrap_err();

    assert_eq!(error, ProviderError::Cancelled);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn already_cancelled_sends_nothing() {
    let server = MockServer::start().await;
    mount_ok(
        &server,
        ok_body(json!([{ "type": "text", "text": "x" }]), "end_turn"),
    )
    .await;
    let cancel = CancelToken::new();
    cancel.cancel();
    let error = provider(&server)
        .complete(request(), cancel)
        .await
        .unwrap_err();
    assert_eq!(error, ProviderError::Cancelled);
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[test]
fn defaults_to_public_api_and_always_leaves_device() {
    let llm = AnthropicLlm::new("anthropic-fast", None, "m", None).unwrap();
    assert_eq!(llm.id(), "anthropic-fast");
    assert!(llm.capabilities().text_leaves_device);
    assert_eq!(
        AnthropicLlm::DEFAULT_BASE_URL,
        "https://api.anthropic.com/v1"
    );
}

/// 원격 API 는 준비 운전을 하지 않는다(trait 기본 구현, D-54): 요청을 보내지 않는다.
#[tokio::test]
async fn warm_up_sends_nothing() {
    let server = MockServer::start().await;
    provider(&server).warm_up(CancelToken::new()).await.unwrap();
    assert!(server.received_requests().await.unwrap().is_empty());
}

/// 쓸 수 없는 답도 요금이 든다. 오류로 끝나도 업스트림이 알린 토큰 수가 남는다(D-99).
#[tokio::test]
async fn an_unusable_answer_still_tells_its_token_counts() {
    for (text, reason) in [(REPLY_CANARY, "refusal"), ("", "end_turn")] {
        let server = MockServer::start().await;
        mount_ok(
            &server,
            ok_body(json!([{ "type": "text", "text": text }]), reason),
        )
        .await;
        let meter = TokenMeter::default();
        let result = provider(&server)
            .complete_metered(request(), CancelToken::new(), &meter)
            .await;
        assert!(result.is_err(), "{reason}");
        assert_eq!(meter.get(), (Some(51), Some(9)), "{reason}");
    }
}
