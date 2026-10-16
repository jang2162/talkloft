//! 설정 타입에서 제공자 만들기와, 키·내용이 어디에도 찍히지 않는지(카나리아).

mod common;

use common::*;
use serde_json::json;
use talkloft_config::config_file::{
    AnthropicEffort, LlmProviderConfig, LlmProviderType, ReasoningEffort,
};
use talkloft_config::{Config, SecretRef};
use talkloft_core::CancelToken;
use talkloft_llm::{AnthropicLlm, BuildError, OpenAiCompatibleLlm, provider_from_config};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

fn openai_config(base_url: Option<&str>) -> LlmProviderConfig {
    LlmProviderConfig {
        kind: LlmProviderType::OpenaiCompatible,
        base_url: base_url.map(str::to_owned),
        model: "qwen3:8b".into(),
        api_key: None,
        timeout_ms: None,
        effort: None,
        reasoning_effort: None,
    }
}

#[test]
fn builds_every_provider_of_default_config() {
    let config = Config::default();
    for (id, provider) in &config.llm.providers {
        let llm = provider_from_config(id, provider, key()).unwrap();
        assert_eq!(llm.id(), id);
    }
    let local = &config.llm.providers["local"];
    let llm = provider_from_config("local", local, None).unwrap();
    assert!(!llm.capabilities().text_leaves_device);
}

#[test]
fn openai_compatible_requires_valid_http_base_url() {
    assert_eq!(
        OpenAiCompatibleLlm::from_config("local", &openai_config(None), None).unwrap_err(),
        BuildError::MissingBaseUrl
    );
    for bad in ["localhost:11434/v1", "ftp://host/v1", "not a url", ""] {
        assert_eq!(
            OpenAiCompatibleLlm::from_config("local", &openai_config(Some(bad)), None).unwrap_err(),
            BuildError::InvalidBaseUrl,
            "{bad}"
        );
    }
}

#[test]
fn rejects_config_of_other_type() {
    let anthropic = LlmProviderConfig {
        kind: LlmProviderType::Anthropic,
        base_url: None,
        model: "m".into(),
        api_key: Some(SecretRef::Keychain("anthropic".into())),
        timeout_ms: None,
        effort: None,
        reasoning_effort: None,
    };
    assert_eq!(
        OpenAiCompatibleLlm::from_config("a", &anthropic, None).unwrap_err(),
        BuildError::WrongType
    );
    assert_eq!(
        AnthropicLlm::from_config("l", &openai_config(Some("http://localhost/v1")), None)
            .unwrap_err(),
        BuildError::WrongType
    );
    assert!(AnthropicLlm::from_config("a", &anthropic, None).is_ok());
}

#[test]
fn build_error_does_not_echo_base_url() {
    // 주소에 사용자 정보(`user:pass@`)나 키 쿼리가 들어 있을 수 있다.
    let url = format!("ftp://user:{KEY_CANARY}@host/v1?key={KEY_CANARY}");
    let error =
        OpenAiCompatibleLlm::from_config("p", &openai_config(Some(&url)), None).unwrap_err();
    assert_no_canary(&error.to_string());
    assert_no_canary(&format!("{error:?}"));
}

#[test]
fn debug_hides_key_and_base_url_credentials() {
    let url = format!("https://user:{KEY_CANARY}@example.com/v1");
    let openai = OpenAiCompatibleLlm::new("openai", &url, "m", key()).unwrap();
    let anthropic = AnthropicLlm::new("anthropic", Some(&url), "m", key()).unwrap();
    for out in [format!("{openai:?}"), format!("{anthropic:?}")] {
        assert_no_canary(&out);
        assert!(out.contains("openai") || out.contains("anthropic"), "{out}");
    }
}

/// 설정 하나로 만든 제공자가 보낸 요청 본문 하나.
async fn sent_body(
    id: &str,
    config: &LlmProviderConfig,
    reply: serde_json::Value,
) -> serde_json::Value {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(reply))
        .mount(&server)
        .await;
    let mut config = config.clone();
    config.base_url = Some(format!("{}/v1", server.uri()));
    provider_from_config(id, &config, key())
        .unwrap()
        .complete(request(), CancelToken::new())
        .await
        .unwrap();
    server.received_requests().await.unwrap()[0]
        .body_json()
        .unwrap()
}

#[tokio::test]
async fn config_effort_fields_reach_the_request() {
    // 결정 3: 설정 선택 필드 `effort`(anthropic)·`reasoning_effort`(openai_compatible). 생략하면 보내지 않는다.
    let anthropic_reply = json!({
        "content": [{ "type": "text", "text": "x" }],
        "stop_reason": "end_turn"
    });
    let openai_reply =
        json!({ "choices": [{ "message": { "content": "x" }, "finish_reason": "stop" }] });

    let mut anthropic = LlmProviderConfig {
        kind: LlmProviderType::Anthropic,
        base_url: None,
        model: "claude-opus-5-5".into(),
        api_key: None,
        timeout_ms: None,
        effort: None,
        reasoning_effort: None,
    };
    let body = sent_body("a", &anthropic, anthropic_reply.clone()).await;
    assert!(body.get("output_config").is_none(), "{body}");
    for effort in AnthropicEffort::ALL {
        anthropic.effort = Some(effort);
        let body = sent_body("a", &anthropic, anthropic_reply.clone()).await;
        assert_eq!(body["output_config"], json!({ "effort": effort.as_str() }));
        assert!(body.get("reasoning_effort").is_none(), "{body}");
    }

    let mut openai = openai_config(Some("http://unused/v1"));
    let body = sent_body("o", &openai, openai_reply.clone()).await;
    assert!(body.get("reasoning_effort").is_none(), "{body}");
    for effort in ReasoningEffort::ALL {
        openai.reasoning_effort = Some(effort);
        let body = sent_body("o", &openai, openai_reply.clone()).await;
        assert_eq!(body["reasoning_effort"], effort.as_str());
        assert!(body.get("output_config").is_none(), "{body}");
    }
}
