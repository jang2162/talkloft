//! `AnthropicLlm`: Messages API 요청 모양, 응답 파싱, 오류 분류, 취소.

mod common;

use std::time::{Duration, Instant};

use common::*;
use serde_json::json;
use talkloft_core::{CancelToken, ErrorKind, LlmProvider, ProviderError};
use talkloft_llm::AnthropicLlm;
use wiremock::matchers::{body_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn provider(server: &MockServer) -> AnthropicLlm {
    AnthropicLlm::new(
        "anthropic-fast",
        Some(&format!("{}/v1", server.uri())),
        "claude-fast",
        key(),
    )
    .unwrap()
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
            "temperature": 0.0,
            "max_tokens": 128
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
        // 거절은 빈 내용으로 온다.
        ok_body(json!([]), "refusal"),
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
