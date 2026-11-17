use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use super::*;
use crate::fakes::{FakeLlm, FakeStt, Step};
use crate::llm::{ChatMessage, ChatRole};

fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

fn req() -> LlmRequest {
    LlmRequest {
        system: "system".into(),
        messages: vec![ChatMessage {
            role: ChatRole::User,
            content: "리액트 훅 질문".into(),
        }],
        temperature: 0.0,
        max_output_tokens: 256,
    }
}

fn entry(p: &Arc<FakeLlm>, timeout_ms: u64) -> ChainEntry<dyn LlmProvider> {
    ChainEntry::new(p.clone() as Arc<dyn LlmProvider>, Some(ms(timeout_ms)))
}

fn kinds(attempts: &[Attempt]) -> Vec<(&str, &str, u128)> {
    attempts
        .iter()
        .map(|a| {
            (
                a.provider.as_str(),
                a.outcome.as_str(),
                a.elapsed.as_millis(),
            )
        })
        .collect()
}

fn provider_text(out: &LlmOutput) -> (&str, &str) {
    match out {
        LlmOutput::Provider { provider, result } => (provider, result.text.expose()),
        other => panic!("expected provider output, got {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn first_provider_answers() {
    let a = FakeLlm::new("a", vec![Step::ok("React 훅 질문", 300)]);
    let b = FakeLlm::new("b", vec![Step::ok("b", 10)]);
    let chain = LlmChain::new(vec![entry(&a, 2000), entry(&b, 2000)], ms(3500));
    let out = chain
        .run(&req(), "raw".into(), Instant::now(), &CancelToken::new())
        .await;
    assert_eq!(provider_text(&out.output), ("a", "React 훅 질문"));
    assert_eq!(kinds(&out.attempts), vec![("a", "ok", 300)]);
    assert_eq!(b.calls(), 0);
}

#[tokio::test(start_paused = true)]
async fn falls_back_in_chain_order() {
    let a = FakeLlm::new(
        "a",
        vec![Step::err(ProviderError::unavailable("http 503"), 100)],
    );
    let b = FakeLlm::new("b", vec![Step::err(ProviderError::auth("http 401"), 100)]);
    let c = FakeLlm::new("c", vec![Step::ok("정리됨", 100)]);
    let chain = LlmChain::new(
        vec![entry(&a, 2000), entry(&b, 2000), entry(&c, 2000)],
        ms(3500),
    );
    let out = chain
        .run(&req(), "raw".into(), Instant::now(), &CancelToken::new())
        .await;
    assert_eq!(provider_text(&out.output), ("c", "정리됨"));
    assert_eq!(
        kinds(&out.attempts),
        vec![
            ("a", "unavailable", 100),
            ("b", "auth", 100),
            ("c", "ok", 100)
        ]
    );
    // 같은 발화 안에서 재시도하지 않는다.
    assert_eq!((a.calls(), b.calls(), c.calls()), (1, 1, 1));
}

#[tokio::test(start_paused = true)]
async fn provider_timeout_moves_to_next() {
    let a = FakeLlm::new("a", vec![Step::ok("늦음", 5000)]);
    let b = FakeLlm::new("b", vec![Step::ok("빠름", 200)]);
    let chain = LlmChain::new(vec![entry(&a, 1000), entry(&b, 2000)], ms(3500));
    let start = Instant::now();
    let out = chain
        .run(&req(), "raw".into(), start, &CancelToken::new())
        .await;
    assert_eq!(provider_text(&out.output), ("b", "빠름"));
    assert_eq!(
        kinds(&out.attempts),
        vec![("a", "timeout", 1000), ("b", "ok", 200)]
    );
    assert_eq!(start.elapsed(), ms(1200));
}

#[tokio::test(start_paused = true)]
async fn budget_clips_timeouts_and_skips_rest() {
    let a = FakeLlm::new("a", vec![Step::ok("늦음", 5000)]);
    let b = FakeLlm::new("b", vec![Step::ok("늦음", 5000)]);
    let c = FakeLlm::new("c", vec![Step::ok("빠름", 1)]);
    let chain = LlmChain::new(
        vec![entry(&a, 2000), entry(&b, 2000), entry(&c, 2000)],
        ms(3500),
    );
    let start = Instant::now();
    let out = chain
        .run(&req(), "원문".into(), start, &CancelToken::new())
        .await;
    match &out.output {
        LlmOutput::Raw { text, reason } => {
            assert_eq!(text.expose(), "원문");
            assert_eq!(*reason, FallbackReason::BudgetExhausted);
            assert_eq!(reason.as_skipped_reason(), "fallback_budget");
        }
        other => panic!("expected raw, got {other:?}"),
    }
    // b 는 남은 1500ms 만 받는다. c 는 부르지 않는다.
    assert_eq!(
        kinds(&out.attempts),
        vec![
            ("a", "timeout", 2000),
            ("b", "timeout", 1500),
            ("c", "skipped_budget", 0)
        ]
    );
    assert_eq!(c.calls(), 0);
    assert_eq!(start.elapsed(), ms(3500));
}

#[tokio::test(start_paused = true)]
async fn budget_counts_from_key_release() {
    // 키를 뗀 뒤 STT 꼬리에 3000ms 를 이미 썼다.
    let released_at = Instant::now();
    tokio::time::advance(ms(3000)).await;
    let a = FakeLlm::new("a", vec![Step::ok("늦음", 1000)]);
    let chain = LlmChain::new(vec![entry(&a, 2000)], ms(3500));
    let out = chain
        .run(&req(), "raw".into(), released_at, &CancelToken::new())
        .await;
    assert!(matches!(
        out.output,
        LlmOutput::Raw {
            reason: FallbackReason::Failed(ErrorKind::Timeout),
            ..
        }
    ));
    assert_eq!(kinds(&out.attempts), vec![("a", "timeout", 500)]);
    assert_eq!(released_at.elapsed(), ms(3500));
}

#[tokio::test(start_paused = true)]
async fn budget_already_spent_skips_everything() {
    let released_at = Instant::now();
    tokio::time::advance(ms(4000)).await;
    let a = FakeLlm::new("a", vec![Step::ok("x", 1)]);
    let chain = LlmChain::new(vec![entry(&a, 2000)], ms(3500));
    let out = chain
        .run(&req(), "raw".into(), released_at, &CancelToken::new())
        .await;
    assert!(matches!(
        out.output,
        LlmOutput::Raw {
            reason: FallbackReason::BudgetExhausted,
            ..
        }
    ));
    assert_eq!(kinds(&out.attempts), vec![("a", "skipped_budget", 0)]);
    assert_eq!(a.calls(), 0);
}

#[tokio::test(start_paused = true)]
async fn all_failing_ends_in_raw_with_last_error() {
    let a = FakeLlm::new(
        "a",
        vec![Step::err(ProviderError::unavailable("connect"), 10)],
    );
    let b = FakeLlm::new("b", vec![Step::err(ProviderError::auth("no key"), 10)]);
    let chain = LlmChain::new(vec![entry(&a, 2000), entry(&b, 2000)], ms(3500));
    let out = chain
        .run(
            &req(),
            "리액트를 썼다".into(),
            Instant::now(),
            &CancelToken::new(),
        )
        .await;
    match &out.output {
        LlmOutput::Raw { text, reason } => {
            assert_eq!(text.expose(), "리액트를 썼다");
            assert_eq!(*reason, FallbackReason::Failed(ErrorKind::Auth));
            assert_eq!(reason.as_skipped_reason(), "fallback_auth");
        }
        other => panic!("expected raw, got {other:?}"),
    }
    assert_eq!(out.output.text().unwrap().expose(), "리액트를 썼다");
}

#[tokio::test(start_paused = true)]
async fn empty_chain_is_raw() {
    let chain = LlmChain::new(vec![], ms(3500));
    let out = chain
        .run(&req(), "raw".into(), Instant::now(), &CancelToken::new())
        .await;
    assert!(matches!(
        out.output,
        LlmOutput::Raw {
            reason: FallbackReason::NoProviders,
            ..
        }
    ));
    assert!(out.attempts.is_empty());
}

#[tokio::test(start_paused = true)]
async fn empty_response_is_invalid_output() {
    let a = FakeLlm::new("a", vec![Step::ok("  \n", 10)]);
    let b = FakeLlm::new("b", vec![Step::ok("정상", 10)]);
    let chain = LlmChain::new(vec![entry(&a, 2000), entry(&b, 2000)], ms(3500));
    let out = chain
        .run(&req(), "raw".into(), Instant::now(), &CancelToken::new())
        .await;
    assert_eq!(provider_text(&out.output), ("b", "정상"));
    assert_eq!(out.attempts[0].outcome.as_str(), "invalid_output");
}

#[tokio::test(start_paused = true)]
async fn failed_check_moves_to_next() {
    let a = FakeLlm::new("a", vec![Step::ok("답변입니다", 10)]);
    let b = FakeLlm::new("b", vec![Step::ok("정상", 10)]);
    let chain = LlmChain::new(vec![entry(&a, 2000), entry(&b, 2000)], ms(3500));
    let out = chain
        .run_checked(
            &req(),
            "raw".into(),
            Instant::now(),
            &CancelToken::new(),
            |r| {
                if r.text.expose().contains("답변") {
                    Err("length_ratio".to_owned())
                } else {
                    Ok(())
                }
            },
        )
        .await;
    assert_eq!(provider_text(&out.output), ("b", "정상"));
    assert_eq!(
        out.attempts[0].outcome,
        AttemptOutcome::Failed(ProviderError::invalid_output("length_ratio"))
    );
}

/// 검사 훅은 어느 칸의 응답인지 받는다. 빈 응답은 훅에 오기 전에 걸러진다.
#[tokio::test(start_paused = true)]
async fn guarded_check_sees_each_provider_id() {
    let a = FakeLlm::new("a", vec![Step::ok("", 10)]);
    let b = FakeLlm::new("b", vec![Step::ok("답변입니다", 10)]);
    let c = FakeLlm::new("c", vec![Step::ok("정상", 10)]);
    let chain = LlmChain::new(
        vec![entry(&a, 2000), entry(&b, 2000), entry(&c, 2000)],
        ms(3500),
    );
    let seen = std::sync::Mutex::new(Vec::new());
    let out = chain
        .run_guarded(
            &req(),
            "raw".into(),
            Instant::now(),
            &CancelToken::new(),
            |provider, r| {
                seen.lock()
                    .unwrap()
                    .push((provider.to_owned(), r.text.expose().clone()));
                if r.text.expose().contains("답변") {
                    Err("length_ratio".to_owned())
                } else {
                    Ok(())
                }
            },
        )
        .await;
    assert_eq!(provider_text(&out.output), ("c", "정상"));
    assert_eq!(
        seen.into_inner().unwrap(),
        vec![
            ("b".to_owned(), "답변입니다".to_owned()),
            ("c".to_owned(), "정상".to_owned())
        ]
    );
    assert_eq!(
        kinds(&out.attempts),
        vec![
            ("a", "invalid_output", 10),
            ("b", "invalid_output", 10),
            ("c", "ok", 10)
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn cancel_mid_call_stops_without_output() {
    let a = FakeLlm::new("a", vec![Step::ok("늦음", 1500)]);
    let b = FakeLlm::new("b", vec![Step::ok("b", 10)]);
    let chain = LlmChain::new(vec![entry(&a, 2000), entry(&b, 2000)], ms(3500));
    let cancel = CancelToken::new();
    let start = Instant::now();
    let canceller = {
        let cancel = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(ms(500)).await;
            cancel.cancel();
        })
    };
    let out = chain.run(&req(), "raw".into(), start, &cancel).await;
    canceller.await.unwrap();
    assert!(matches!(out.output, LlmOutput::Cancelled));
    assert!(out.output.text().is_none());
    assert_eq!(start.elapsed(), ms(500));
    assert!(a.token.is_cancelled());
    assert_eq!(b.calls(), 0);
    assert_eq!(kinds(&out.attempts), vec![("a", "cancelled", 500)]);
}

/// 취소 신호를 보지 않는 제공자라도 체인은 기다리지 않고 멈춘다.
#[tokio::test(start_paused = true)]
async fn cancel_does_not_wait_for_provider_that_ignores_it() {
    struct Deaf;
    #[async_trait::async_trait]
    impl LlmProvider for Deaf {
        fn id(&self) -> &str {
            "deaf"
        }
        fn capabilities(&self) -> crate::llm::LlmCapabilities {
            Default::default()
        }
        fn request_params(&self, _: &LlmRequest) -> Option<serde_json::Value> {
            None
        }
        async fn complete(
            &self,
            _: LlmRequest,
            _: CancelToken,
        ) -> Result<LlmResult, ProviderError> {
            tokio::time::sleep(Duration::from_secs(60)).await;
            Err(ProviderError::Timeout)
        }
    }
    let chain = LlmChain::new(vec![ChainEntry::new(Arc::new(Deaf), None)], ms(3500));
    let cancel = CancelToken::new();
    let start = Instant::now();
    let c = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(ms(100)).await;
        c.cancel();
    });
    let out = chain.run(&req(), "raw".into(), start, &cancel).await;
    assert!(matches!(out.output, LlmOutput::Cancelled));
    assert_eq!(start.elapsed(), ms(100));
}

/// 응답과 취소가 같은 깨움에 함께 준비되면 취소가 이긴다(`select!` 의 `biased`). `biased` 가 없으면
/// `select!` 가 가지를 무작위로 골라 반쯤은 응답이 이기므로, 여러 번 돌려 한 번이라도 지면 깨진다.
#[tokio::test(start_paused = true)]
async fn cancel_wins_when_ready_with_the_response() {
    /// 응답 직전에 바깥 취소를 켜고 한 번 양보한다. 다시 깨어날 때는 취소와 응답이 둘 다 준비돼 있다.
    struct CancelsThenAnswers(CancelToken);
    #[async_trait::async_trait]
    impl LlmProvider for CancelsThenAnswers {
        fn id(&self) -> &str {
            "racer"
        }
        fn capabilities(&self) -> crate::llm::LlmCapabilities {
            Default::default()
        }
        fn request_params(&self, _: &LlmRequest) -> Option<serde_json::Value> {
            None
        }
        async fn complete(
            &self,
            _: LlmRequest,
            _: CancelToken,
        ) -> Result<LlmResult, ProviderError> {
            tokio::time::sleep(ms(100)).await;
            self.0.cancel();
            tokio::task::yield_now().await;
            Ok(LlmResult {
                text: "응답".into(),
                model: "racer-model".into(),
                input_tokens: None,
                output_tokens: None,
                elapsed: ms(100),
            })
        }
    }
    for _ in 0..64 {
        let cancel = CancelToken::new();
        let provider = Arc::new(CancelsThenAnswers(cancel.clone()));
        let chain = LlmChain::new(vec![ChainEntry::new(provider, None)], ms(3500));
        let out = chain
            .run(&req(), "raw".into(), Instant::now(), &cancel)
            .await;
        assert!(matches!(out.output, LlmOutput::Cancelled));
        assert_eq!(kinds(&out.attempts), vec![("racer", "cancelled", 100)]);
    }
}

#[tokio::test(start_paused = true)]
async fn cancelled_before_start_calls_nobody() {
    let a = FakeLlm::new("a", vec![Step::ok("x", 10)]);
    let chain = LlmChain::new(vec![entry(&a, 2000)], ms(3500));
    let cancel = CancelToken::new();
    cancel.cancel();
    let out = chain
        .run(&req(), "raw".into(), Instant::now(), &cancel)
        .await;
    assert!(matches!(out.output, LlmOutput::Cancelled));
    assert_eq!(a.calls(), 0);
    assert!(out.attempts.is_empty());
}

#[tokio::test(start_paused = true)]
async fn provider_reporting_cancelled_is_treated_as_cancel() {
    // 제공자가 스스로 `Cancelled` 를 내면(엔진 쪽 취소) 다음 제공자로 가지 않는다.
    let a = FakeLlm::new("a", vec![Step::err(ProviderError::Cancelled, 10)]);
    let b = FakeLlm::new("b", vec![Step::ok("b", 10)]);
    let chain = LlmChain::new(vec![entry(&a, 2000), entry(&b, 2000)], ms(3500));
    let out = chain
        .run(&req(), "raw".into(), Instant::now(), &CancelToken::new())
        .await;
    assert!(matches!(out.output, LlmOutput::Cancelled));
    assert_eq!(b.calls(), 0);
}

#[test]
fn skipped_reason_names() {
    use FallbackReason::*;
    let names: Vec<_> = [
        Failed(ErrorKind::Timeout),
        Failed(ErrorKind::Unavailable),
        Failed(ErrorKind::Auth),
        Failed(ErrorKind::InvalidOutput),
        BudgetExhausted,
        NoProviders,
    ]
    .iter()
    .map(FallbackReason::as_skipped_reason)
    .collect();
    assert_eq!(
        names,
        [
            "fallback_timeout",
            "fallback_unavailable",
            "fallback_auth",
            "fallback_invalid_output",
            "fallback_budget",
            "fallback_no_provider"
        ]
    );
}

// --- STT ---

fn stt_req() -> SttRequest {
    SttRequest {
        pcm: vec![0.0_f32; 160].into(),
        language: Some("ko".to_owned()),
        vocabulary: vec!["React".to_owned()],
        context_terms: 0,
        context_prompt: Some("앞 조각".into()),
    }
}

fn stt_entry(p: &Arc<FakeStt>, timeout_ms: Option<u64>) -> ChainEntry<dyn SttProvider> {
    ChainEntry::new(p.clone() as Arc<dyn SttProvider>, timeout_ms.map(ms))
}

#[tokio::test(start_paused = true)]
async fn stt_falls_back_and_times_out() {
    let a = FakeStt::new("a", vec![Step::ok("늦음", 10_000)]);
    let b = FakeStt::new(
        "b",
        vec![Step::err(ProviderError::unavailable("worker exited 3"), 10)],
    );
    let c = FakeStt::new("c", vec![Step::ok("리액트", 300)]);
    let chain = SttChain::new(vec![
        stt_entry(&a, Some(5000)),
        stt_entry(&b, None),
        stt_entry(&c, None),
    ]);
    let out = chain
        .transcribe(&stt_req(), None, &CancelToken::new())
        .await;
    match &out.output {
        SttOutput::Provider {
            provider, result, ..
        } => {
            assert_eq!(provider, "c");
            assert_eq!(result.text.expose(), "리액트");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        kinds(&out.attempts),
        vec![
            ("a", "timeout", 5000),
            ("b", "unavailable", 10),
            ("c", "ok", 300)
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn stt_all_failing_is_failed_not_raw() {
    let a = FakeStt::new(
        "a",
        vec![Step::err(
            ProviderError::unavailable("gpu and cpu failed"),
            10,
        )],
    );
    let chain = SttChain::new(vec![stt_entry(&a, None)]);
    let out = chain
        .transcribe(&stt_req(), None, &CancelToken::new())
        .await;
    assert!(matches!(
        out.output,
        SttOutput::Failed {
            reason: FallbackReason::Failed(ErrorKind::Unavailable)
        }
    ));
}

#[tokio::test(start_paused = true)]
async fn stt_respects_deadline() {
    let a = FakeStt::new("a", vec![Step::ok("늦음", 10_000)]);
    let chain = SttChain::new(vec![stt_entry(&a, None)]);
    let start = Instant::now();
    let out = chain
        .transcribe(&stt_req(), Some(start + ms(700)), &CancelToken::new())
        .await;
    assert!(matches!(
        out.output,
        SttOutput::Failed {
            reason: FallbackReason::Failed(ErrorKind::Timeout)
        }
    ));
    assert_eq!(start.elapsed(), ms(700));
}

#[tokio::test(start_paused = true)]
async fn stt_cancel() {
    let a = FakeStt::new("a", vec![Step::ok("x", 1000)]);
    let chain = SttChain::new(vec![stt_entry(&a, None)]);
    let cancel = CancelToken::new();
    let c = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(ms(200)).await;
        c.cancel();
    });
    let out = chain.transcribe(&stt_req(), None, &cancel).await;
    assert!(matches!(out.output, SttOutput::Cancelled));
    assert!(a.token.is_cancelled());
}

#[tokio::test(start_paused = true)]
async fn stt_drops_fields_the_provider_cannot_take() {
    let plain = FakeStt::with_caps("plain", vec![Step::ok("x", 1)], Default::default());
    let full = FakeStt::new("full", vec![Step::ok("x", 1)]);
    let req = SttRequest {
        context_terms: 1,
        ..stt_req()
    };
    let mut sent = Vec::new();
    for p in [&plain, &full] {
        let chain = SttChain::new(vec![stt_entry(p, None)]);
        let out = chain.transcribe(&req, None, &CancelToken::new()).await;
        match out.output {
            SttOutput::Provider { vocabulary, .. } => sent.push(vocabulary),
            other => panic!("{other:?}"),
        }
    }
    // 결과는 설정의 용어가 아니라 그 제공자에게 실제로 실은 용어를 알린다(트레이스용).
    assert_eq!(sent, vec![Vec::new(), vec!["React".to_owned()]]);
    let plain_req = plain.requests.lock().unwrap()[0].clone();
    assert!(plain_req.vocabulary.is_empty());
    // 용어를 비우면 선택 용어 자리도 없다(D-65).
    assert_eq!(plain_req.context_terms, 0);
    assert!(plain_req.context_prompt.is_none());
    let full_req = full.requests.lock().unwrap()[0].clone();
    assert_eq!(full_req.vocabulary, vec!["React".to_owned()]);
    assert_eq!(full_req.context_terms, 1);
    assert_eq!(full_req.context_prompt.unwrap().expose(), "앞 조각");
}

const DROPPED_CHILD: &str = "chain::tests::dropped_fields_are_logged_at_debug_child";
const LOG_CHILD_ENV: &str = "TALKLOFT_CHAIN_LOG_CHILD";

/// 받지 않는 필드를 버리는 것은 조각마다 생기는 정상 동작이라 `debug` 다(D-42). 경고로 쌓지 않는다.
///
/// 로그는 이 시험 바이너리를 자식 프로세스로 다시 띄워 전역 구독자로 본다(runtime `settings/tests.rs` 와 같은 방식).
/// 범위 구독자(`set_default`)로 보면, 병렬로 도는 `stt_drops_fields_the_provider_cannot_take` 가 구독자 없이 같은
/// `debug!` 자리를 먼저 지날 때 tracing 이 그 자리를 「받는 구독자 없음」으로 기억해 두어 줄이 가끔 빠진다.
#[test]
fn dropped_fields_are_logged_at_debug() {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            DROPPED_CHILD,
            "--nocapture",
            "--test-threads=1",
        ])
        .env(LOG_CHILD_ENV, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains(&format!("test {DROPPED_CHILD} ... ok")),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[tokio::test(start_paused = true)]
#[ignore = "자식 프로세스 전용: dropped_fields_are_logged_at_debug 가 띄운다"]
async fn dropped_fields_are_logged_at_debug_child() {
    if std::env::var_os(LOG_CHILD_ENV).is_none() {
        return;
    }
    #[derive(Clone, Default)]
    struct Buf(Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for Buf {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let buf = Buf::default();
    let writer = buf.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let plain = FakeStt::with_caps("plain", vec![Step::ok("x", 1)], Default::default());
    let chain = SttChain::new(vec![stt_entry(&plain, None)]);
    chain
        .transcribe(&stt_req(), None, &CancelToken::new())
        .await;

    let logs = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    let dropped: Vec<&str> = logs.lines().filter(|l| l.contains("dropped")).collect();
    assert_eq!(dropped.len(), 2, "{logs}");
    assert!(dropped.iter().all(|l| l.contains("DEBUG")), "{logs}");
    assert!(!logs.contains("WARN"), "{logs}");
}

// --- 타임아웃이 제공자 토큰을 켠다 ---

/// 블로킹 엔진은 future 가 버려져도 모르므로, 타임아웃 때 넘긴 토큰이 켜져야 멈춘다.
#[tokio::test(start_paused = true)]
async fn provider_timeout_cancels_the_token_given_to_provider() {
    let slow = FakeStt::new("slow", vec![Step::ok("늦음", 10_000)]);
    let chain = SttChain::new(vec![stt_entry(&slow, Some(100))]);
    let session = CancelToken::new();
    let out = chain.transcribe(&stt_req(), None, &session).await;
    assert!(matches!(out.output, SttOutput::Failed { .. }));
    assert!(
        slow.token.is_cancelled(),
        "provider token must be cancelled on timeout"
    );
    // 세션 토큰은 그대로다.
    assert!(!session.is_cancelled());
}

#[tokio::test(start_paused = true)]
async fn budget_timeout_cancels_the_token_given_to_provider() {
    let a = FakeLlm::new("a", vec![Step::ok("늦음", 10_000)]);
    let b = FakeLlm::new("b", vec![Step::ok("b", 10)]);
    let chain = LlmChain::new(vec![entry(&a, 5000), entry(&b, 2000)], ms(1000));
    let session = CancelToken::new();
    let out = chain
        .run(&req(), "raw".into(), Instant::now(), &session)
        .await;
    assert!(matches!(out.output, LlmOutput::Raw { .. }));
    assert!(a.token.is_cancelled());
    assert!(!session.is_cancelled());
}

#[tokio::test(start_paused = true)]
async fn each_attempt_gets_a_fresh_token() {
    let a = FakeLlm::new("a", vec![Step::ok("늦음", 10_000)]);
    let b = FakeLlm::new("b", vec![Step::ok("b", 10)]);
    let chain = LlmChain::new(vec![entry(&a, 100), entry(&b, 2000)], ms(3500));
    let out = chain
        .run(&req(), "raw".into(), Instant::now(), &CancelToken::new())
        .await;
    assert_eq!(provider_text(&out.output), ("b", "b"));
    assert!(a.token.is_cancelled());
    // b 는 a 의 취소에 끌려가지 않고 끝까지 돌았다.
    assert_eq!(b.calls(), 1);
}
