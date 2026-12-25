//! `OpenAiCompatibleLlm`: 요청 모양, 응답 파싱, 오류 분류, 취소.

mod common;

use std::time::{Duration, Instant};

use common::*;
use serde_json::json;
use talkloft_core::{CancelToken, ErrorKind, LlmProvider, ProviderError, TokenMeter};
use talkloft_llm::OpenAiCompatibleLlm;
use wiremock::matchers::{bearer_token, body_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn provider(server: &MockServer) -> OpenAiCompatibleLlm {
    OpenAiCompatibleLlm::new("local", &format!("{}/v1", server.uri()), "qwen3:8b", key()).unwrap()
}

fn provider_for(server: &MockServer, model: &str) -> OpenAiCompatibleLlm {
    OpenAiCompatibleLlm::new("openai-fast", &format!("{}/v1", server.uri()), model, key()).unwrap()
}

/// 받은 요청 본문들.
async fn bodies(server: &MockServer) -> Vec<serde_json::Value> {
    let requests = server.received_requests().await.unwrap();
    requests.iter().map(|r| r.body_json().unwrap()).collect()
}

/// 본문에서 내용(`messages`)과 `model` 을 뺀 나머지 = 매개변수.
fn params_of(body: &serde_json::Value) -> serde_json::Value {
    let mut params = body.as_object().unwrap().clone();
    for key in ["model", "messages"] {
        params.remove(key);
    }
    serde_json::Value::Object(params)
}

fn ok_body(content: serde_json::Value, finish_reason: &str) -> serde_json::Value {
    json!({
        "id": "chatcmpl-1",
        "object": "chat.completion",
        "model": "qwen3:8b-served",
        "choices": [{
            "index": 0,
            "message": { "role": "assistant", "content": content },
            "finish_reason": finish_reason
        }],
        "usage": { "prompt_tokens": 42, "completion_tokens": 7, "total_tokens": 49 }
    })
}

async fn mount_ok(server: &MockServer, body: serde_json::Value) {
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

async fn mount_status(server: &MockServer, status: u16) {
    // 오류 본문에 요청 내용과 키를 되돌려 주는 서버도 있다. 그래도 오류에 실리면 안 된다.
    let echo = format!("{{\"error\":\"{KEY_CANARY} {SYSTEM_CANARY} {USER_CANARY}\"}}");
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(status).set_body_string(echo))
        .mount(server)
        .await;
}

#[tokio::test]
async fn sends_chat_completions_request_with_system_first() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(bearer_token(KEY_CANARY))
        .and(header("content-type", "application/json"))
        .and(body_json(json!({
            "model": "qwen3:8b",
            "messages": [
                { "role": "system", "content": SYSTEM_CANARY },
                { "role": "user", "content": "예시 입력" },
                { "role": "assistant", "content": "예시 출력" },
                { "role": "user", "content": USER_CANARY }
            ],
            "temperature": 0.0,
            "max_tokens": 128,
            "stream": false
        })))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(ok_body(json!(REPLY_CANARY), "stop")),
        )
        .expect(1)
        .mount(&server)
        .await;

    let result = provider(&server)
        .complete(request(), CancelToken::new())
        .await
        .unwrap();

    assert_eq!(result.text.expose(), REPLY_CANARY);
    assert_eq!(result.model, "qwen3:8b-served");
    assert_eq!(result.input_tokens, Some(42));
    assert_eq!(result.output_tokens, Some(7));
    assert_no_canary(&format!("{result:?}"));
}

#[tokio::test]
async fn base_url_with_or_without_trailing_slash_hits_same_endpoint() {
    for suffix in ["/v1", "/v1/"] {
        let server = MockServer::start().await;
        mount_ok(&server, ok_body(json!("정리됨"), "stop")).await;
        let llm =
            OpenAiCompatibleLlm::new("local", &format!("{}{suffix}", server.uri()), "m", None)
                .unwrap();
        let result = llm.complete(request(), CancelToken::new()).await;
        assert!(result.is_ok(), "{suffix}: {result:?}");
    }
}

#[tokio::test]
async fn omits_authorization_without_key_and_falls_back_to_configured_model() {
    let server = MockServer::start().await;
    mount_ok(
        &server,
        json!({ "choices": [{ "message": { "content": "정리됨" } }] }),
    )
    .await;
    let llm = OpenAiCompatibleLlm::new("local", &format!("{}/v1", server.uri()), "qwen3:8b", None)
        .unwrap();

    let result = llm.complete(request(), CancelToken::new()).await.unwrap();

    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    assert!(!requests[0].headers.contains_key("authorization"));
    // 응답에 model·usage·finish_reason 이 없는 서버(llama.cpp 일부 판)도 있다.
    assert_eq!(result.model, "qwen3:8b");
    assert_eq!(result.input_tokens, None);
    assert_eq!(result.output_tokens, None);
}

#[tokio::test]
async fn sends_reasoning_effort_only_when_set() {
    let server = MockServer::start().await;
    mount_ok(&server, ok_body(json!("정리됨"), "stop")).await;

    provider(&server)
        .complete(request(), CancelToken::new())
        .await
        .unwrap();
    provider(&server)
        .with_reasoning_effort("none")
        .complete(request(), CancelToken::new())
        .await
        .unwrap();

    let requests = server.received_requests().await.unwrap();
    let bodies: Vec<serde_json::Value> = requests.iter().map(|r| r.body_json().unwrap()).collect();
    assert!(bodies[0].get("reasoning_effort").is_none(), "{}", bodies[0]);
    assert_eq!(bodies[1]["reasoning_effort"], "none");
}

#[tokio::test]
async fn omits_temperature_for_openai_reasoning_models() {
    // 결정 3: OpenAI 추론 모델(o·gpt-5 계열 이후)은 1 이 아닌 `temperature` 를 거부한다. 로컬 서버와 그 밖의
    // 모델은 받으므로 D-12 의 0 을 보낸다. OpenRouter 꼴(`openai/…`)도 같은 모델로 본다.
    let cases = [
        ("qwen3:8b", true),
        ("gpt-4o-mini", true),
        ("gpt-4.1", true),
        ("gpt-oss:20b", true),
        ("gemini-2.5-flash", true),
        ("llama3.2", true),
        ("o1", false),
        ("o3-mini", false),
        ("o4-mini", false),
        ("gpt-5", false),
        ("gpt-5-mini", false),
        ("gpt-5.1", false),
        ("gpt-5.5", false),
        ("gpt-6", false),
        ("openai/gpt-5-mini", false),
        ("openai/o3", false),
        ("GPT-5", false),
    ];
    for (model, sends) in cases {
        let server = MockServer::start().await;
        mount_ok(&server, ok_body(json!("정리됨"), "stop")).await;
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
async fn request_params_are_exactly_the_sent_parameters() {
    // 결정 3: 트레이스 `llm_params_json` 에는 제공자가 실제로 보낸 매개변수만 남긴다. 키가 없어도 보낸다.
    let cases = [
        ("qwen3:8b", None),
        ("qwen3:8b", Some("none")),
        ("gpt-5-mini", Some("minimal")),
        ("gpt-5-mini", None),
    ];
    for (model, effort) in cases {
        let server = MockServer::start().await;
        mount_ok(&server, ok_body(json!("정리됨"), "stop")).await;
        let mut llm =
            OpenAiCompatibleLlm::new("local", &format!("{}/v1", server.uri()), model, None)
                .unwrap();
        if let Some(effort) = effort {
            llm = llm.with_reasoning_effort(effort);
        }
        let req = request();
        let recorded = llm.request_params(&req).unwrap();
        llm.complete(req, CancelToken::new()).await.unwrap();
        let body = &bodies(&server).await[0];
        assert_eq!(recorded, params_of(body), "{model} {effort:?}");
    }
}

#[tokio::test]
async fn classifies_http_status() {
    let cases = [
        (401, ErrorKind::Auth),
        (403, ErrorKind::Auth),
        (429, ErrorKind::Unavailable),
        (500, ErrorKind::Unavailable),
        (502, ErrorKind::Unavailable),
        (503, ErrorKind::Unavailable),
        // 설계 표에 없는 4xx 는 「이 제공자로는 안 된다」로 보고 다음 제공자로 넘긴다.
        (400, ErrorKind::Unavailable),
        (404, ErrorKind::Unavailable),
    ];
    for (status, kind) in cases {
        let server = MockServer::start().await;
        mount_status(&server, status).await;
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
async fn does_not_follow_redirects() {
    // 키와 내용을 설정하지 않은 곳으로 다시 보내지 않는다.
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(307).insert_header("location", "/elsewhere"))
        .mount(&server)
        .await;
    mount_ok(&server, ok_body(json!("정리됨"), "stop")).await;

    let error = provider(&server)
        .complete(request(), CancelToken::new())
        .await
        .unwrap_err();

    assert_eq!(error, ProviderError::unavailable("http 307"));
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn empty_or_missing_content_is_invalid_output() {
    let bodies = [
        ok_body(json!(""), "stop"),
        ok_body(json!("  \n "), "stop"),
        ok_body(json!(null), "stop"),
        json!({ "choices": [] }),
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
async fn truncated_output_is_invalid_output() {
    // 잘린 정리 결과를 붙여넣으면 말한 내용이 사라진다. 다음 제공자나 raw 로 보낸다.
    let server = MockServer::start().await;
    mount_ok(&server, ok_body(json!(REPLY_CANARY), "length")).await;
    let error = provider(&server)
        .complete(request(), CancelToken::new())
        .await
        .unwrap_err();
    assert_eq!(error, ProviderError::invalid_output("truncated"));
    assert_error_clean(&error);
}

#[tokio::test]
async fn abnormal_finish_reasons_are_invalid_output_even_with_text() {
    let cases = [
        ("length", "truncated"),
        ("content_filter", "content filtered"),
        ("tool_calls", "abnormal stop"),
        ("function_call", "abnormal stop"),
        (REPLY_CANARY, "abnormal stop"),
    ];
    for (finish_reason, detail) in cases {
        let server = MockServer::start().await;
        mount_ok(&server, ok_body(json!(REPLY_CANARY), finish_reason)).await;
        let error = provider(&server)
            .complete(request(), CancelToken::new())
            .await
            .unwrap_err();
        assert_eq!(
            error,
            ProviderError::invalid_output(detail),
            "{finish_reason}"
        );
        assert_error_clean(&error);
    }
}

#[tokio::test]
async fn malformed_success_body_is_invalid_output_without_content() {
    // JSON 파서 오류 문구는 입력 일부를 담는다. 그 문구를 오류에 옮기면 안 된다.
    let bodies = [
        ResponseTemplate::new(200).set_body_json(
            json!({ "choices": [{ "message": { "content": 7 } }], "note": REPLY_CANARY }),
        ),
        ResponseTemplate::new(200).set_body_string(format!("<html>{REPLY_CANARY}")),
    ];
    for body in bodies {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(body)
            .mount(&server)
            .await;
        let error = provider(&server)
            .complete(request(), CancelToken::new())
            .await
            .unwrap_err();
        assert_eq!(error, ProviderError::invalid_output("malformed response"));
        assert_error_clean(&error);
    }
}

#[tokio::test]
async fn oversized_success_body_is_invalid_output() {
    // 올바른 JSON 이어도 1 MiB 를 넘는 본문은 끝까지 읽지 않는다.
    let server = MockServer::start().await;
    mount_ok(&server, ok_body(json!("가".repeat(400 * 1024)), "stop")).await;
    let error = provider(&server)
        .complete(request(), CancelToken::new())
        .await
        .unwrap_err();
    assert_eq!(error, ProviderError::invalid_output("response too large"));

    // 상한 바로 아래 크기는 그대로 읽는다.
    let server = MockServer::start().await;
    mount_ok(&server, ok_body(json!("가".repeat(300 * 1024)), "stop")).await;
    let result = provider(&server)
        .complete(request(), CancelToken::new())
        .await
        .unwrap();
    assert_eq!(result.text.expose().chars().count(), 300 * 1024);
}

#[tokio::test]
async fn connection_refused_is_unavailable() {
    let llm = OpenAiCompatibleLlm::new("local", &closed_base_url().await, "m", key()).unwrap();
    let error = llm
        .complete(request(), CancelToken::new())
        .await
        .unwrap_err();
    assert_eq!(error, ProviderError::unavailable("connect failed"));
    assert_error_clean(&error);
}

#[tokio::test]
async fn cancel_during_request_returns_cancelled_immediately() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(ok_body(json!("늦은 응답"), "stop"))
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
    mount_ok(&server, ok_body(json!("정리됨"), "stop")).await;
    let cancel = CancelToken::new();
    cancel.cancel();

    let error = provider(&server)
        .complete(request(), cancel)
        .await
        .unwrap_err();

    assert_eq!(error, ProviderError::Cancelled);
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn text_leaves_device_unless_loopback() {
    let cases = [
        ("http://localhost:11434/v1", false),
        ("http://127.0.0.1:8080/v1", false),
        ("http://[::1]:1234/v1", false),
        ("http://192.168.0.10:11434/v1", true),
        ("https://api.openai.com/v1", true),
        (
            "https://generativelanguage.googleapis.com/v1beta/openai",
            true,
        ),
    ];
    for (base_url, leaves) in cases {
        let llm = OpenAiCompatibleLlm::new("p", base_url, "m", None).unwrap();
        assert_eq!(llm.capabilities().text_leaves_device, leaves, "{base_url}");
        assert_eq!(llm.id(), "p");
    }
}

// --- 준비 운전 (D-54) -------------------------------------------------------------------------------------

/// 준비 운전은 고정 내용에 `max_tokens: 1` 하나만 싣는다. 키가 없으면 `Authorization` 을 보내지 않는다. 응답의
/// 내용·종료 사유(1토큰이라 `length`)는 보지 않는다.
#[tokio::test]
async fn warm_up_sends_a_fixed_one_token_request_without_a_key() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(body_json(json!({
            "model": "gemma4:e4b",
            "messages": [{ "role": "user", "content": "Hi" }],
            "max_tokens": 1,
            "stream": false
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(ok_body(json!("H"), "length")))
        .expect(1)
        .mount(&server)
        .await;
    let llm =
        OpenAiCompatibleLlm::new("local", &format!("{}/v1", server.uri()), "gemma4:e4b", None)
            .unwrap()
            .with_reasoning_effort("none");

    llm.warm_up(CancelToken::new()).await.unwrap();

    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].headers.get("authorization").is_none());
}

/// 서버 오류는 분류해 돌려준다(부르는 쪽이 `debug` 한 줄로 남긴다). 오류에 본문이 실리지 않는다.
#[tokio::test]
async fn warm_up_reports_a_server_error_by_kind() {
    let server = MockServer::start().await;
    mount_status(&server, 404).await;
    let error = provider(&server)
        .warm_up(CancelToken::new())
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Unavailable);
    assert_no_canary(&format!("{error:?} {error}"));
}

/// 연결 단계가 끝나지 않는 주소: TCP 연결은 받고 TLS 핸드셰이크에 답하지 않는 로컬 서버에 `https` 로 간다. reqwest 의
/// 연결 시간 제한은 TCP 연결과 TLS 핸드셰이크를 함께 잰다. 꺼진 사설망 상대처럼 SYN 에 답이 없는 경우는 바깥 네트워크
/// 없이 흉내 내기 어렵다 — macOS 루프백은 받지 않는 소켓의 대기열이 차면 걸리지 않고 곧바로 재설정으로 답한다. 돌려준
/// 작업이 살아 있는 동안 받은 연결을 쥐고 아무것도 보내지 않는다.
async fn stalled_base_url() -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            held.push(stream);
        }
    });
    (format!("https://{addr}/v1"), task)
}

/// D-60: 준비 운전은 연결 시간 제한([`talkloft_llm::CONNECT_TIMEOUT`], 3초) 안에 연결하지 못하면 `connect failed` 로
/// 끝난다 — 정리가 그 실패 뒤 평소대로 간다. 제한이 없으면 연결 단계에서 끝없이(SYN 무응답이면 OS 의 TCP 연결 제한까지)
/// 기다린다. 느린 CI 에서 흔들리지 않게 판정은 제한의 세 배 안에 끝나는지만 본다.
#[tokio::test]
async fn warm_up_gives_up_when_the_connection_does_not_complete() {
    let (base, server) = stalled_base_url().await;
    let llm = OpenAiCompatibleLlm::new("local", &base, "m", None).unwrap();
    let started = Instant::now();
    let limit = talkloft_llm::CONNECT_TIMEOUT * 3;
    let error = tokio::time::timeout(limit, llm.warm_up(CancelToken::new()))
        .await
        .expect("연결 시간 제한 안에 끝난다")
        .unwrap_err();
    assert_eq!(error, ProviderError::unavailable("connect failed"));
    assert!(started.elapsed() < limit);
    server.abort();
}

/// D-60: 연결된 뒤의 응답(모델 올리기)에는 제한이 없다 — 연결 시간 제한보다 오래 걸리는 응답도 기다린다.
#[tokio::test]
async fn warm_up_waits_for_a_slow_response_past_the_connect_timeout() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(ok_body(json!("H"), "length"))
                .set_delay(talkloft_llm::CONNECT_TIMEOUT + Duration::from_millis(500)),
        )
        .mount(&server)
        .await;
    let llm =
        OpenAiCompatibleLlm::new("local", &format!("{}/v1", server.uri()), "m", None).unwrap();
    llm.warm_up(CancelToken::new()).await.unwrap();
}

/// 쓸 수 없는 답도 요금이 든다. 오류로 끝나도 업스트림이 알린 토큰 수가 남는다(D-99).
#[tokio::test]
async fn an_unusable_answer_still_tells_its_token_counts() {
    for (text, reason) in [(REPLY_CANARY, "length"), ("", "stop")] {
        let server = MockServer::start().await;
        mount_ok(&server, ok_body(json!(text), reason)).await;
        let meter = TokenMeter::default();
        let result = provider(&server)
            .complete_metered(request(), CancelToken::new(), &meter)
            .await;
        assert!(result.is_err(), "{reason}");
        assert_eq!(meter.get(), (Some(42), Some(7)), "{reason}");
    }
}
