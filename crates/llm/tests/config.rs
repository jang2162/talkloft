//! 설정 타입에서 제공자 만들기와, 키·내용이 어디에도 찍히지 않는지(카나리아).

mod common;

use common::*;
use talkloft_config::config_file::{LlmProviderConfig, LlmProviderType};
use talkloft_config::{Config, SecretRef};
use talkloft_llm::{AnthropicLlm, BuildError, OpenAiCompatibleLlm, provider_from_config};

fn openai_config(base_url: Option<&str>) -> LlmProviderConfig {
    LlmProviderConfig {
        kind: LlmProviderType::OpenaiCompatible,
        base_url: base_url.map(str::to_owned),
        model: "qwen3:8b".into(),
        api_key: None,
        timeout_ms: None,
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
