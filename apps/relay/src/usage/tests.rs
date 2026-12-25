use std::time::Duration;

use talkloft_core::{ChatMessage, ChatRole, Sensitive};

use super::*;

#[derive(Default)]
struct Seen(Mutex<Vec<(bool, bool, u64, Tokens)>>);

impl UsageSink for Seen {
    fn delivered(&self, _: &Caller, _: Delivered) {}
    fn called(&self, who: &Caller, call: UpstreamCall<'_>) {
        assert_eq!((who.account.as_str(), call.model), ("A", "configured"));
        self.0
            .lock()
            .unwrap()
            .push((call.failed, call.tokens_unknown, call.audio_ms, call.tokens));
    }
}

/// 담아 둔 결과를 내는 제공자. `None` 이면 끝나지 않는다.
struct Fake {
    result: Option<Result<LlmResult, ProviderError>>,
    told: (Option<u32>, Option<u32>),
}

#[async_trait]
impl LlmProvider for Fake {
    fn id(&self) -> &str {
        "fake"
    }
    fn capabilities(&self) -> LlmCapabilities {
        LlmCapabilities {
            text_leaves_device: true,
        }
    }
    fn request_params(&self, _: &LlmRequest) -> Option<serde_json::Value> {
        Some(serde_json::json!("params"))
    }
    async fn complete(&self, _: LlmRequest, _: CancelToken) -> Result<LlmResult, ProviderError> {
        unreachable!("the meter asks for the token counts")
    }
    async fn complete_metered(
        &self,
        _: LlmRequest,
        _: CancelToken,
        meter: &TokenMeter,
    ) -> Result<LlmResult, ProviderError> {
        match &self.result {
            None => std::future::pending().await,
            Some(result) => {
                meter.record(self.told.0, self.told.1);
                result.clone()
            }
        }
    }
    async fn warm_up(&self, _: CancelToken) -> Result<(), ProviderError> {
        Err(ProviderError::unavailable("warmed"))
    }
}

fn request() -> LlmRequest {
    LlmRequest {
        system: Sensitive::from("abcdefgh"),
        messages: vec![ChatMessage {
            role: ChatRole::User,
            content: Sensitive::from("가나"),
        }],
        temperature: 0.0,
        max_output_tokens: 10,
    }
}

fn answer(text: &str) -> Result<LlmResult, ProviderError> {
    Ok(LlmResult {
        text: Sensitive::from(text),
        model: "changes-every-time".into(),
        input_tokens: None,
        output_tokens: None,
        elapsed: Duration::ZERO,
    })
}

fn metered(fake: Fake) -> (MeteredLlm, Arc<Seen>, LastTokens) {
    let seen = Arc::new(Seen::default());
    let last = LastTokens::default();
    let who = Caller {
        account: "A".into(),
        device: "D".into(),
    };
    let llm = MeteredLlm {
        inner: Arc::new(fake),
        model: "configured".into(),
        meter: Meter::new(seen.clone(), &who),
        last: last.clone(),
    };
    (llm, seen, last)
}

fn tokens(input: u64, output: u64, estimated_input: u64, estimated_output: u64) -> Tokens {
    Tokens {
        input,
        output,
        estimated_input,
        estimated_output,
    }
}

#[tokio::test]
async fn each_way_a_call_ends_is_recorded_once() {
    let cut = || Err(ProviderError::invalid_output("truncated"));
    // (결과, 업스트림이 알린 수, 실패, 모름, 적힌 토큰). 요청의 추정은 2 + 4 다.
    let cases = [
        (
            answer("abcd"),
            (Some(9), Some(3)),
            false,
            false,
            tokens(9, 3, 0, 0),
        ),
        (
            answer("abcd"),
            (None, None),
            false,
            false,
            tokens(0, 0, 6, 1),
        ),
        (
            answer("abcd"),
            (Some(9), None),
            false,
            false,
            tokens(9, 0, 0, 1),
        ),
        (cut(), (Some(9), Some(3)), true, false, tokens(9, 3, 0, 0)),
        (cut(), (None, None), true, true, tokens(0, 0, 6, 0)),
        (
            Err(ProviderError::Timeout),
            (None, None),
            true,
            true,
            tokens(0, 0, 6, 0),
        ),
        (
            Err(ProviderError::Cancelled),
            (None, None),
            true,
            true,
            tokens(0, 0, 6, 0),
        ),
        (
            Err(ProviderError::unavailable("http 500")),
            (None, None),
            true,
            false,
            Tokens::default(),
        ),
        (
            Err(ProviderError::auth("no key")),
            (None, None),
            true,
            false,
            Tokens::default(),
        ),
    ];
    for (result, told, failed, unknown, expected) in cases {
        let ok = result.is_ok();
        let (llm, seen, last) = metered(Fake {
            result: Some(result),
            told,
        });
        let _ = llm.complete(request(), CancelToken::new()).await;
        assert_eq!(*seen.0.lock().unwrap(), [(failed, unknown, 0, expected)]);
        assert_eq!(last.get(), if ok { expected } else { Tokens::default() });
    }
}

#[tokio::test]
async fn a_dropped_call_is_recorded_as_unknown() {
    let (llm, seen, _) = metered(Fake {
        result: None,
        told: (None, None),
    });
    let call = llm.complete(request(), CancelToken::new());
    assert!(
        tokio::time::timeout(Duration::from_millis(10), call)
            .await
            .is_err()
    );
    assert_eq!(
        *seen.0.lock().unwrap(),
        [(true, true, 0, tokens(0, 0, 6, 0))]
    );
}

/// 하나라도 빠지면 trait 의 기본 구현이 대신 불려 준비 운전이나 트레이스가 말없이 달라진다.
#[tokio::test]
async fn the_wrapper_passes_every_other_method_on() {
    let (llm, seen, _) = metered(Fake {
        result: None,
        told: (None, None),
    });
    assert_eq!(llm.id(), "fake");
    assert!(llm.capabilities().text_leaves_device);
    assert!(llm.request_params(&request()).is_some());
    let warmed = llm.warm_up(CancelToken::new()).await;
    assert_eq!(warmed, Err(ProviderError::unavailable("warmed")));
    assert!(seen.0.lock().unwrap().is_empty());
}
