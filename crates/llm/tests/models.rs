//! `list_models`: OpenAI 호환 `GET /models` 의 모델 ID 읽기와 오류 분류(config.md 「설정 화면: 정리 방식(LLM)」).

use std::time::{Duration, Instant};

use serde_json::json;
use talkloft_llm::{ListModelsError, check_base_url, list_models};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const SHORT: Duration = Duration::from_secs(2);

async fn serve(status: u16, body: serde_json::Value) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .mount(&server)
        .await;
    server
}

fn base(server: &MockServer) -> String {
    format!("{}/v1", server.uri())
}

#[tokio::test]
async fn reads_model_ids_in_server_order_without_filtering() {
    // Ollama·LM Studio 의 꼴. 임베딩 모델도 그대로 온다.
    let server = serve(
        200,
        json!({
            "object": "list",
            "data": [
                { "id": "gemma4:e4b", "object": "model", "owned_by": "library" },
                { "id": "nomic-embed-text", "object": "model" },
                { "id": "qwen3:8b" }
            ]
        }),
    )
    .await;
    let models = list_models(&base(&server), SHORT).await.unwrap();
    assert_eq!(models, ["gemma4:e4b", "nomic-embed-text", "qwen3:8b"]);
}

#[tokio::test]
async fn a_trailing_slash_in_the_address_reaches_the_same_path() {
    let server = serve(200, json!({ "data": [] })).await;
    let models = list_models(&format!("{}/v1/", server.uri()), SHORT)
        .await
        .unwrap();
    assert!(models.is_empty());
}

#[tokio::test]
async fn an_error_status_is_classified_without_the_body() {
    let server = serve(404, json!({ "error": "secret-body-canary" })).await;
    let error = list_models(&base(&server), SHORT).await.unwrap_err();
    assert_eq!(error, ListModelsError::Status(404));
    assert!(!error.to_string().contains("canary"));
}

#[tokio::test]
async fn a_body_that_is_not_a_model_list_is_malformed() {
    let server = serve(200, json!({ "models": ["a"] })).await;
    assert_eq!(
        list_models(&base(&server), SHORT).await.unwrap_err(),
        ListModelsError::Malformed
    );
}

#[tokio::test]
async fn a_slow_server_times_out_at_the_limit() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "data": [] }))
                .set_delay(Duration::from_secs(5)),
        )
        .mount(&server)
        .await;
    let started = Instant::now();
    let error = list_models(&base(&server), Duration::from_millis(200))
        .await
        .unwrap_err();
    assert_eq!(error, ListModelsError::Timeout);
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn nobody_listening_is_a_connect_failure() {
    // 포트를 잡았다 놓아 아무도 듣지 않는 주소를 만든다.
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let error = list_models(&format!("http://127.0.0.1:{port}/v1"), SHORT)
        .await
        .unwrap_err();
    assert_eq!(error, ListModelsError::Connect);
}

#[tokio::test]
async fn an_address_that_is_not_http_is_refused_without_a_request() {
    for text in ["localhost:11434/v1", "ftp://localhost/v1", "", "http://"] {
        assert_eq!(
            list_models(text, SHORT).await.unwrap_err(),
            ListModelsError::InvalidUrl,
            "{text:?}"
        );
        assert!(check_base_url(text).is_err(), "{text:?}");
    }
    assert!(check_base_url("http://localhost:1234/v1").is_ok());
}

#[tokio::test]
async fn a_redirect_is_not_followed() {
    // 따라가면 사용자가 설정하지 않은 주소로 요청이 간다(규칙 11).
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(302).insert_header("location", "http://example.com/"))
        .mount(&server)
        .await;
    assert_eq!(
        list_models(&base(&server), SHORT).await.unwrap_err(),
        ListModelsError::Status(302)
    );
}

#[tokio::test]
async fn a_response_over_one_mebibyte_is_refused() {
    // 모델 ID 하나가 1 MiB 를 넘는 목록. 고장 난 서버가 메모리를 끝없이 채우지 못하게 한다.
    let huge = "m".repeat(1024 * 1024 + 1);
    let server = serve(200, json!({ "data": [{ "id": huge }] })).await;
    assert_eq!(
        list_models(&base(&server), SHORT).await.unwrap_err(),
        ListModelsError::TooLarge
    );
    // 상한 안쪽은 받는다.
    let fits = "m".repeat(1024 * 1024 - 64);
    let server = serve(200, json!({ "data": [{ "id": fits }] })).await;
    assert_eq!(list_models(&base(&server), SHORT).await.unwrap().len(), 1);
}
