//! `check_llm`: 정리 요청 한 번으로 연결·키·모델을 가른다(D-91 「릴레이 설정과 API 키」의 「시험」).

mod common;

use std::time::Duration;

use common::*;
use serde_json::json;
use talkloft_config::config_file::{LlmProviderConfig, LlmProviderType};
use talkloft_llm::{LlmCheck, check_llm};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const BODY_CANARY: &str = "본문-카나리아-3f9d";
const WAIT: Duration = Duration::from_secs(5);

fn config(kind: LlmProviderType, base_url: Option<String>) -> LlmProviderConfig {
    LlmProviderConfig {
        kind,
        base_url,
        model: "some-model".to_owned(),
        api_key: None,
        timeout_ms: None,
        effort: None,
        reasoning_effort: None,
    }
}

fn openai(server: &MockServer) -> LlmProviderConfig {
    config(
        LlmProviderType::OpenaiCompatible,
        Some(format!("{}/v1", server.uri())),
    )
}

fn chat(content: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "choices": [{ "message": { "content": content }, "finish_reason": "stop" }]
    }))
}

async fn answering(response: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(response)
        .expect(1)
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn a_server_without_a_key_is_asked_without_authorization() {
    let server = answering(chat("고친 문장")).await;
    assert_eq!(
        check_llm(&openai(&server), None, WAIT).await,
        LlmCheck::Connected
    );
    let requests = server.received_requests().await.unwrap();
    assert!(!requests[0].headers.contains_key("authorization"));
}

#[tokio::test]
async fn a_given_key_is_sent() {
    let server = MockServer::start().await;
    Mock::given(header("authorization", format!("Bearer {KEY_CANARY}")))
        .respond_with(chat("고친 문장"))
        .expect(1)
        .mount(&server)
        .await;
    assert_eq!(
        check_llm(&openai(&server), key(), WAIT).await,
        LlmCheck::Connected
    );
}

#[tokio::test]
async fn statuses_are_told_apart_without_repeating_the_server() {
    let failed = |detail: &str| LlmCheck::Failed {
        detail: detail.to_owned(),
    };
    for (status, expected) in [
        (401, LlmCheck::AuthFailed),
        (403, LlmCheck::AuthFailed),
        (404, LlmCheck::ModelNotFound),
        (400, failed("http 400")),
        (500, failed("http 500")),
    ] {
        let server = answering(ResponseTemplate::new(status).set_body_string(BODY_CANARY)).await;
        let check = check_llm(&openai(&server), key(), WAIT).await;
        assert_eq!(check, expected, "{status}");
        let shown = format!("{check:?}");
        for secret in [BODY_CANARY, KEY_CANARY, &server.uri()] {
            assert!(!shown.contains(secret), "{shown}");
        }
    }
}

#[tokio::test]
async fn an_empty_answer_still_passed_authentication() {
    let server = answering(chat("")).await;
    assert_eq!(
        check_llm(&openai(&server), None, WAIT).await,
        LlmCheck::Connected
    );
}

/// 200 이어도 LLM 의 답이 아니면 연결됨이 아니다(주소를 잘못 적은 경우).
#[tokio::test]
async fn a_200_that_is_no_llm_answer_is_unrecognized() {
    let huge = format!(r#"{{"pad":"{}"}}"#, "a".repeat(1024 * 1024));
    let cases = [
        ("html", "<html>hello</html>".to_owned()),
        ("empty object", "{}".to_owned()),
        ("other json", r#"{"status":"ok"}"#.to_owned()),
        ("no choices", r#"{"choices":[]}"#.to_owned()),
        ("empty choice", r#"{"choices":[{}]}"#.to_owned()),
        ("too large", huge),
    ];
    for kind in [
        LlmProviderType::OpenaiCompatible,
        LlmProviderType::Anthropic,
    ] {
        for (name, body) in &cases {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .respond_with(ResponseTemplate::new(200).set_body_string(body.clone()))
                .expect(1)
                .mount(&server)
                .await;
            let config = config(kind, Some(format!("{}/v1", server.uri())));
            let check = check_llm(&config, key(), WAIT).await;
            assert_eq!(check, LlmCheck::Unrecognized, "{kind:?} {name}");
        }
    }
}

/// 답의 꼴은 맞고 글만 없거나 잘린 것은 연결된 것이다.
#[tokio::test]
async fn an_answer_shape_without_text_is_connected() {
    let cases = [
        (
            LlmProviderType::OpenaiCompatible,
            json!({ "choices": [{ "message": { "content": null }, "finish_reason": "stop" }] }),
        ),
        (
            LlmProviderType::OpenaiCompatible,
            json!({ "choices": [{ "finish_reason": "length" }] }),
        ),
        (
            LlmProviderType::Anthropic,
            json!({ "content": [], "stop_reason": "end_turn" }),
        ),
    ];
    for (kind, body) in cases {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&body))
            .mount(&server)
            .await;
        let config = config(kind, Some(format!("{}/v1", server.uri())));
        let check = check_llm(&config, key(), WAIT).await;
        assert_eq!(check, LlmCheck::Connected, "{body}");
    }
}

#[tokio::test]
async fn a_closed_port_and_a_slow_server_are_unreachable() {
    let closed = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap()
    };
    let gone = config(
        LlmProviderType::OpenaiCompatible,
        Some(format!("http://{closed}/v1")),
    );
    assert_eq!(check_llm(&gone, None, WAIT).await, LlmCheck::Unreachable);

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(chat("늦은 답").set_delay(Duration::from_secs(5)))
        .mount(&server)
        .await;
    assert_eq!(
        check_llm(&openai(&server), None, Duration::from_millis(200)).await,
        LlmCheck::Unreachable
    );
}

#[tokio::test]
async fn anthropic_is_checked_too() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("x-api-key", KEY_CANARY))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "content": [{ "type": "text", "text": "고친 문장" }], "stop_reason": "end_turn"
        })))
        .expect(1)
        .mount(&server)
        .await;
    let anthropic = config(
        LlmProviderType::Anthropic,
        Some(format!("{}/v1", server.uri())),
    );
    assert_eq!(
        check_llm(&anthropic, key(), WAIT).await,
        LlmCheck::Connected
    );
    // 키가 없으면 보내지 않고 인증 실패다.
    assert_eq!(
        check_llm(&anthropic, None, WAIT).await,
        LlmCheck::AuthFailed
    );
}

#[tokio::test]
async fn a_config_that_makes_no_provider_is_invalid() {
    for base_url in [None, Some("not a url".to_owned())] {
        let config = config(LlmProviderType::OpenaiCompatible, base_url);
        assert_eq!(
            check_llm(&config, key(), WAIT).await,
            LlmCheck::InvalidConfig
        );
    }
}
