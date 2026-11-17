//! 환경 변수 프록시와 루프백 주소. 프로세스 환경을 바꾸므로 시험 하나짜리 바이너리로 둔다.

mod common;

use common::*;
use serde_json::json;
use std::sync::Arc;

use talkloft_core::{CancelToken, LlmProvider, ProviderError, SttProvider, SttRequest};
use talkloft_llm::{AnthropicLlm, OpenAiCompatibleLlm, OpenAiCompatibleStt};
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn loopback_endpoints_bypass_env_proxy_but_remote_ones_use_it() {
    let proxy = MockServer::start().await;
    Mock::given(any())
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{ "message": { "content": "via proxy" }, "finish_reason": "stop" }],
            "content": [{ "type": "text", "text": "via proxy" }],
            "text": "via proxy",
            "stop_reason": "end_turn"
        })))
        .mount(&proxy)
        .await;
    // SAFETY: 이 바이너리의 시험은 이것 하나뿐이고, 클라이언트를 만들기 전에 바꾼다.
    unsafe {
        for name in ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"] {
            std::env::set_var(name, proxy.uri());
        }
        for name in ["NO_PROXY", "no_proxy"] {
            std::env::remove_var(name);
        }
    }

    // 루프백 주소의 닫힌 포트. 프록시를 거치면 프록시가 대신 응답해 성공해 버린다.
    let closed = closed_base_url().await;
    let localhost = closed.replace("127.0.0.1", "localhost");
    let providers: Vec<Box<dyn LlmProvider>> = vec![
        Box::new(OpenAiCompatibleLlm::new("ip", &closed, "m", key()).unwrap()),
        Box::new(OpenAiCompatibleLlm::new("name", &localhost, "m", key()).unwrap()),
        Box::new(AnthropicLlm::new("a", Some(&closed), "m", key()).unwrap()),
    ];
    for llm in &providers {
        let error = llm
            .complete(request(), CancelToken::new())
            .await
            .unwrap_err();
        assert_eq!(
            error,
            ProviderError::unavailable("connect failed"),
            "{}",
            llm.id()
        );
    }
    // 원격 STT(D-55)도 같다: 루프백은 프록시를 거치지 않는다.
    let stt_request = || SttRequest {
        pcm: Arc::from(vec![0.0f32; 160]),
        language: None,
        vocabulary: Vec::new(),
        context_terms: 0,
        context_prompt: None,
    };
    for base in [&closed, &localhost] {
        let stt = OpenAiCompatibleStt::new("remote", base, "m", false, None, true).unwrap();
        let error = stt
            .transcribe(stt_request(), CancelToken::new())
            .await
            .unwrap_err();
        assert_eq!(
            error,
            ProviderError::unavailable("connect failed"),
            "{base}"
        );
    }
    assert!(proxy.received_requests().await.unwrap().is_empty());

    let remote_stt = OpenAiCompatibleStt::new(
        "remote",
        "http://stt.example.invalid/v1",
        "m",
        false,
        None,
        true,
    )
    .unwrap();
    let result = remote_stt
        .transcribe(stt_request(), CancelToken::new())
        .await
        .unwrap();
    assert_eq!(result.text.expose(), "via proxy");
    assert_eq!(proxy.received_requests().await.unwrap().len(), 1);

    // 원격 주소는 사용자가 둔 프록시를 따른다(회사망에서는 프록시 없이 나갈 수 없다).
    let remote =
        OpenAiCompatibleLlm::new("remote", "http://llm.example.invalid/v1", "m", key()).unwrap();
    let result = remote
        .complete(request(), CancelToken::new())
        .await
        .unwrap();
    assert_eq!(result.text.expose(), "via proxy");
    assert_eq!(proxy.received_requests().await.unwrap().len(), 2);
}
