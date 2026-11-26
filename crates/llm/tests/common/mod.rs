//! 시험 공용: 카나리아 값과 요청 만들기.

#![allow(dead_code)] // 시험 파일마다 쓰는 도우미가 다르다.

pub mod multipart;

use std::time::Duration;

use secrecy::SecretString;
use talkloft_core::{CancelToken, ChatMessage, ChatRole, LlmRequest, ProviderError, Sensitive};

/// 어디에도 새어 나가면 안 되는 표식들. 하나라도 출력에 보이면 누출이다.
pub const KEY_CANARY: &str = "sk-CANARY-KEY-91c4";
pub const SYSTEM_CANARY: &str = "시스템-카나리아-5d2a";
pub const USER_CANARY: &str = "받아쓰기-카나리아-e81f";
pub const REPLY_CANARY: &str = "응답-카나리아-0b77";
pub const CANARIES: [&str; 4] = [KEY_CANARY, SYSTEM_CANARY, USER_CANARY, REPLY_CANARY];

pub fn key() -> Option<SecretString> {
    Some(SecretString::from(KEY_CANARY))
}

/// few-shot 예시 한 쌍 + 마지막 user 메시지.
pub fn request() -> LlmRequest {
    LlmRequest {
        system: Sensitive::from(SYSTEM_CANARY),
        messages: vec![
            ChatMessage {
                role: ChatRole::User,
                content: Sensitive::from("예시 입력"),
            },
            ChatMessage {
                role: ChatRole::Assistant,
                content: Sensitive::from("예시 출력"),
            },
            ChatMessage {
                role: ChatRole::User,
                content: Sensitive::from(USER_CANARY),
            },
        ],
        temperature: 0.0,
        max_output_tokens: 128,
    }
}

pub fn assert_no_canary(text: &str) {
    for canary in CANARIES {
        assert!(!text.contains(canary), "leaked {canary:?} in: {text}");
    }
    // 카나리아 일부만 찍혀도 누출이다.
    for fragment in ["CANARY", "카나리아"] {
        assert!(!text.contains(fragment), "leaked {fragment:?} in: {text}");
    }
}

/// 오류가 밖으로 나가는 세 모양(`Display`, `Debug`, 분류 문자열) 모두를 본다.
pub fn assert_error_clean(error: &ProviderError) {
    assert_no_canary(&error.to_string());
    assert_no_canary(&format!("{error:?}"));
    assert_no_canary(error.kind().as_str());
}

/// 취소 시험의 서버 지연. 이보다 훨씬 빨리 끝나야 「즉시」다.
pub const SLOW: Duration = Duration::from_secs(30);

/// 짧게 기다렸다가 취소한다.
pub fn cancel_after(cancel: &CancelToken, after: Duration) {
    let cancel = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(after).await;
        cancel.cancel();
    });
}

/// 아무도 듣지 않는 주소. 바인드했다가 바로 놓아 연결이 거부되게 한다.
pub async fn closed_base_url() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    format!("http://{addr}/v1")
}
