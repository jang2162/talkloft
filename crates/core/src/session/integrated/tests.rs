//! 통합 처리 길과 단계별 폴백(D-74 「폴백」). 가짜 릴레이(`FakePipeline`)로 세션 열기·조각·`finish` 실패를 만든다.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::audio::WeakChunk;
use crate::chain::{ChainEntry, FallbackReason, LlmChain, SttChain};
use crate::fakes::{FakeAudio, FakeLlm, FakePipeline, FakeStt, Step};
use crate::pipeline::{
    IntegratedPipeline, PipelineBundle, PipelineProvider, PipelineResult, PipelineStart,
    PipelineStatus, PipelineTimeouts,
};
use crate::provider::{ErrorKind, ProviderError};
use crate::sensitive::Sensitive;
use crate::session::{RecordingSession, SessionOutput};
use crate::stt::SttProvider;
use crate::trace::{Outcome, Trace, TraceContext};
use crate::transcriber::{SttSettings, TranscriptStatus};
use crate::{LlmProvider, Replacer};

fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

/// 0~1초, 1~2.5초, 2.5~3.3초 세 조각.
fn audio() -> Arc<FakeAudio> {
    FakeAudio::new(&[(1000, 0, 1000), (1500, 1000, 2500), (800, 2500, 3300)])
}

fn local_stt() -> Arc<FakeStt> {
    FakeStt::new(
        "local",
        vec![
            Step::ok("하나", 200),
            Step::ok("둘", 200),
            Step::ok("셋", 200),
        ],
    )
}

fn chain(stt: &Arc<FakeStt>) -> Arc<SttChain> {
    Arc::new(SttChain::new(vec![ChainEntry::new(
        stt.clone() as Arc<dyn SttProvider>,
        None,
    )]))
}

fn settings() -> SttSettings {
    SttSettings {
        language: Some("ko".to_owned()),
        vocabulary: Sensitive::new(vec!["React".to_owned(), "useEffect".to_owned()]),
        ..SttSettings::default()
    }
}

fn integrated(relay: &Arc<FakePipeline>) -> IntegratedPipeline {
    IntegratedPipeline {
        provider: Arc::new(Arc::clone(relay)) as Arc<dyn PipelineProvider>,
        start: PipelineStart {
            bundle: PipelineBundle {
                schema: 1,
                value: Sensitive::new(serde_json::json!({})),
            },
            profile_id: Some("slack".to_owned()),
            app_id: None,
            language: Some("ko".to_owned()),
            started_at_ms: 0,
        },
        timeouts: PipelineTimeouts {
            request: ms(1000),
            finish: ms(5000),
        },
    }
}

async fn record(relay: FakePipeline, stt: &Arc<FakeStt>) -> (SessionOutput, Arc<FakePipeline>) {
    record_with(relay, stt, audio()).await
}

async fn record_with(
    relay: FakePipeline,
    stt: &Arc<FakeStt>,
    audio: Arc<FakeAudio>,
) -> (SessionOutput, Arc<FakePipeline>) {
    let relay = Arc::new(relay);
    let session =
        RecordingSession::start_integrated(audio, chain(stt), settings(), integrated(&relay));
    tokio::time::sleep(ms(5000)).await;
    (session.finish().await, relay)
}

/// 짧은 발화도 정리하는 정리기(시험 발화는 세 낱말이다).
fn cleaner() -> crate::cleaner::Cleaner {
    let mut profile: talkloft_config::Profile =
        serde_json::from_value(serde_json::json!({ "id": "p" })).unwrap();
    profile.skip_llm_max_words = 0;
    crate::cleaner::Cleaner::new(
        &profile,
        &talkloft_config::Prompts::default(),
        &talkloft_config::Dictionary::default(),
        talkloft_store::PromptVersionSource::UserEdit,
    )
}

fn device() -> talkloft_store::DeviceId {
    let store = talkloft_store::Store::open_in_memory().unwrap();
    store.register_device("test-host").unwrap().id
}

fn result(out: &SessionOutput) -> &PipelineResult {
    &out.pipeline.as_ref().expect("통합 처리 녹음").result
}

/// 단계별로 처음부터 했는지: 기기 STT 가 세 조각을 모두 받아 이었다.
fn assert_stepwise_from_the_start(out: &SessionOutput, stt: &Arc<FakeStt>) {
    assert_eq!(stt.calls(), 3);
    assert_eq!(out.transcript.status, TranscriptStatus::Complete);
    assert_eq!(out.transcript.text.expose(), "하나 둘 셋");
    let spans: Vec<_> = out
        .transcript
        .chunks
        .iter()
        .map(|c| (c.start_ms, c.provider.as_str()))
        .collect();
    assert_eq!(spans, [(0, "local"), (1000, "local"), (2500, "local")]);
}

#[tokio::test(start_paused = true)]
async fn the_relay_result_is_used_and_the_device_stt_is_not_called() {
    let stt = local_stt();
    let (out, relay) = record(FakePipeline::new(), &stt).await;

    let PipelineResult::Integrated(outcome) = result(&out) else {
        panic!("{:?}", result(&out));
    };
    assert_eq!(outcome.final_text.expose(), "0번 1번 2번.");
    assert_eq!(stt.calls(), 0);
    assert_eq!(relay.received(), [0, 1000, 2500]);
    assert_eq!(relay.cancelled.load(Ordering::SeqCst), 0);
    assert_eq!(out.transcript.text.expose(), "0번 1번 2번");
    let chunks: Vec<_> = out
        .transcript
        .chunks
        .iter()
        .map(|c| {
            (
                c.start_ms,
                c.end_ms,
                c.text.expose().as_str(),
                c.context_prompt.as_ref().map(|p| p.expose().clone()),
                c.provider.as_str(),
            )
        })
        .collect();
    assert_eq!(
        chunks,
        [
            (0, 1000, "0번", None, "gpu"),
            (1000, 2500, "1번", Some("0번".to_owned()), "gpu"),
            (2500, 3300, "2번", Some("0번 1번".to_owned()), "gpu"),
        ]
    );
    assert_eq!(out.transcript.vocabulary, ["React"]);
    assert!(out.has_transcript());
}

#[tokio::test(start_paused = true)]
async fn weak_chunks_are_kept_on_the_device_and_not_uploaded() {
    let stt = local_stt();
    let quiet = Some(WeakChunk {
        peak_rms_dbfs: -70.0,
    });
    let audio = FakeAudio::with_weak(&[
        (500, 0, 500, quiet),
        (1000, 500, 1500, None),
        (1000, 1500, 2500, None),
    ]);
    let (out, relay) = record_with(FakePipeline::new(), &stt, audio).await;
    assert!(matches!(result(&out), PipelineResult::Integrated(_)));
    assert_eq!(relay.received(), [500, 1500]);
    assert_eq!(out.transcript.chunks.len(), 2);
    assert_eq!(out.transcript.weak_chunks.len(), 1);
    assert_eq!(out.transcript.weak_chunks[0].start_ms, 0);
}

#[tokio::test(start_paused = true)]
async fn an_open_failure_transcribes_every_chunk_in_steps() {
    let stt = local_stt();
    let relay = FakePipeline {
        open: Step::err(ProviderError::unavailable("no_upstream"), 10),
        ..FakePipeline::new()
    };
    let (out, relay) = record(relay, &stt).await;
    assert!(matches!(
        result(&out),
        PipelineResult::Fallback(ErrorKind::Unavailable)
    ));
    assert_eq!(relay.received(), Vec::<u64>::new());
    assert_stepwise_from_the_start(&out, &stt);
}

#[tokio::test(start_paused = true)]
async fn an_open_timeout_falls_back() {
    let stt = local_stt();
    let relay = FakePipeline {
        open: Step::ok("", 60_000),
        ..FakePipeline::new()
    };
    let (out, _) = record(relay, &stt).await;
    assert!(matches!(
        result(&out),
        PipelineResult::Fallback(ErrorKind::Timeout)
    ));
    assert_stepwise_from_the_start(&out, &stt);
}

/// 두째 조각이 시간 제한을 넘기면 릴레이 세션을 버리고, 이미 올린 첫 조각까지 처음부터 단계별로 한다.
#[tokio::test(start_paused = true)]
async fn a_chunk_failure_drops_the_session_and_restarts_from_the_first_chunk() {
    let stt = local_stt();
    let relay = FakePipeline {
        chunks: vec![Step::ok("", 5), Step::ok("", 60_000)],
        ..FakePipeline::new()
    };
    let (out, relay) = record(relay, &stt).await;
    assert!(matches!(
        result(&out),
        PipelineResult::Fallback(ErrorKind::Timeout)
    ));
    assert_eq!(relay.received(), [0]);
    assert_eq!(relay.cancelled.load(Ordering::SeqCst), 1);
    assert_eq!(relay.finished.load(Ordering::SeqCst), 0);
    assert_stepwise_from_the_start(&out, &stt);
}

#[tokio::test(start_paused = true)]
async fn a_finish_failure_falls_back_for_each_error_kind() {
    for (error, kind) in [
        (
            ProviderError::unavailable("stt_failed"),
            ErrorKind::Unavailable,
        ),
        (ProviderError::auth("401"), ErrorKind::Auth),
        (
            ProviderError::invalid_output("bad body"),
            ErrorKind::InvalidOutput,
        ),
        (ProviderError::Timeout, ErrorKind::Timeout),
    ] {
        let stt = local_stt();
        let relay = FakePipeline {
            finish: Step::err(error, 100),
            ..FakePipeline::new()
        };
        let (out, relay) = record(relay, &stt).await;
        assert!(
            matches!(result(&out), PipelineResult::Fallback(k) if *k == kind),
            "{kind:?}: {:?}",
            result(&out)
        );
        assert_eq!(relay.cancelled.load(Ordering::SeqCst), 1);
        assert_stepwise_from_the_start(&out, &stt);
    }
}

#[tokio::test(start_paused = true)]
async fn a_slow_finish_is_cut_at_the_finish_timeout_and_falls_back() {
    let stt = local_stt();
    let relay = FakePipeline {
        finish: Step::ok("", 60_000),
        ..FakePipeline::new()
    };
    let relay = Arc::new(relay);
    let session =
        RecordingSession::start_integrated(audio(), chain(&stt), settings(), integrated(&relay));
    tokio::time::sleep(ms(5000)).await;
    let released = tokio::time::Instant::now();
    let out = session.finish_at(released).await;
    assert!(matches!(
        result(&out),
        PipelineResult::Fallback(ErrorKind::Timeout)
    ));
    // `finish` 시간 제한(5초) 뒤 단계별 세 조각(600 ms).
    assert_eq!(out.stt_tail_ms, 5600);
    assert_stepwise_from_the_start(&out, &stt);
}

/// 릴레이가 STT 를 마쳤는데 LLM 이 모두 실패해 `raw` 로 끝난 것은 정상 결과다(규칙 10). 기기는 폴백하지 않는다.
#[tokio::test(start_paused = true)]
async fn an_llm_only_failure_in_the_relay_is_not_a_fallback() {
    let stt = local_stt();
    let mut raw_end = FakePipeline::outcome_for(3);
    raw_end.final_text = raw_end.replaced_text.clone();
    raw_end.status = PipelineStatus::Fallback(FallbackReason::Failed(ErrorKind::Timeout));
    raw_end.trace.llm_provider = None;
    raw_end.trace.llm_skipped_reason = Some("fallback_timeout".to_owned());
    let relay = FakePipeline::new();
    *relay.outcome.lock().unwrap() = Some(raw_end);
    let (out, relay) = record(relay, &stt).await;
    let PipelineResult::Integrated(outcome) = result(&out) else {
        panic!("{:?}", result(&out));
    };
    assert_eq!(outcome.final_text.expose(), "0번 1번 2번");
    assert_eq!(stt.calls(), 0);
    assert_eq!(relay.cancelled.load(Ordering::SeqCst), 0);
}

/// 올린 조각 수와 결과의 조각 수가 다르면 결과를 믿지 않는다.
#[tokio::test(start_paused = true)]
async fn an_outcome_with_the_wrong_chunk_count_falls_back() {
    let stt = local_stt();
    let relay = FakePipeline::new();
    *relay.outcome.lock().unwrap() = Some(FakePipeline::outcome_for(2));
    let (out, _) = record(relay, &stt).await;
    assert!(matches!(
        result(&out),
        PipelineResult::Fallback(ErrorKind::InvalidOutput)
    ));
    assert_stepwise_from_the_start(&out, &stt);
}

#[tokio::test(start_paused = true)]
async fn cancel_during_recording_does_not_fall_back() {
    let stt = local_stt();
    let relay = Arc::new(FakePipeline::new());
    let session =
        RecordingSession::start_integrated(audio(), chain(&stt), settings(), integrated(&relay));
    tokio::time::sleep(ms(1200)).await;
    session.cancel();
    let out = session.finish().await;
    assert!(matches!(result(&out), PipelineResult::Cancelled));
    assert_eq!(out.transcript.status, TranscriptStatus::Cancelled);
    assert_eq!(stt.calls(), 0);
    assert_eq!(relay.cancelled.load(Ordering::SeqCst), 1);
    assert_eq!(relay.finished.load(Ordering::SeqCst), 0);
}

/// 구현이 스스로 `Cancelled` 를 내도 폴백하지 않는다.
#[tokio::test(start_paused = true)]
async fn a_cancelled_error_from_the_relay_does_not_fall_back() {
    let stt = local_stt();
    let relay = FakePipeline {
        finish: Step::err(ProviderError::Cancelled, 100),
        ..FakePipeline::new()
    };
    let (out, _) = record(relay, &stt).await;
    assert!(matches!(result(&out), PipelineResult::Cancelled));
    assert_eq!(out.transcript.status, TranscriptStatus::Cancelled);
    assert_eq!(stt.calls(), 0);
}

#[tokio::test(start_paused = true)]
async fn warming_follows_the_chunk_acks() {
    let stt = local_stt();
    let relay = Arc::new(FakePipeline::new());
    relay.warming.store(true, Ordering::SeqCst);
    let session =
        RecordingSession::start_integrated(audio(), chain(&stt), settings(), integrated(&relay));
    let warming = session.warming().expect("통합 처리");
    tokio::time::sleep(ms(1200)).await;
    assert!(*warming.borrow());
    relay.warming.store(false, Ordering::SeqCst);
    tokio::time::sleep(ms(1500)).await;
    assert!(!*warming.borrow());
    let _ = session.finish().await;
    assert!(
        RecordingSession::start(audio(), chain(&local_stt()), settings())
            .warming()
            .is_none()
    );
}

/// 세션을 연 답이 준비 운전 중이라고 하면 첫 조각의 답(여기서는 5초 뒤)을 기다리지 않고 곧바로 「모델을 올리는 중」이다.
#[tokio::test(start_paused = true)]
async fn warming_starts_from_the_open_reply() {
    let stt = local_stt();
    let mut relay = FakePipeline::new();
    relay.chunks = vec![Step::ok("", 5000)];
    let relay = Arc::new(relay);
    relay.opened_warming.store(true, Ordering::SeqCst);
    let session =
        RecordingSession::start_integrated(audio(), chain(&stt), settings(), integrated(&relay));
    let warming = session.warming().expect("통합 처리");
    tokio::time::sleep(ms(100)).await;
    assert_eq!(relay.received().len(), 0, "첫 조각의 답은 아직이다");
    assert!(*warming.borrow());
    let _ = session.finish().await;
    assert!(!*warming.borrow());
}

/// 트레이스: 릴레이가 처리한 발화는 기기에서 다시 정리하지 않고 릴레이의 최종 글을 입력한다. 기록에는 어느 릴레이로
/// 어떻게 끝났는지가 남는다.
#[tokio::test(start_paused = true)]
async fn the_trace_inserts_the_relay_text_without_cleaning_again() {
    let stt = local_stt();
    let (out, _) = record(FakePipeline::new(), &stt).await;
    let mut trace = Trace::from_session(out, &Replacer::default(), TraceContext::default());
    let llm = FakeLlm::new("local", vec![Step::ok("기기 정리", 10)]);
    let chain = LlmChain::new(
        vec![ChainEntry::new(llm.clone() as Arc<dyn LlmProvider>, None)],
        ms(3500),
    );
    let cleaner = cleaner();
    trace
        .run_llm(&chain, &cleaner, &trace.session.cancel.clone())
        .await;
    assert_eq!(llm.calls(), 0);
    assert_eq!(
        trace.outcome(),
        Outcome::Insert(&Sensitive::from("0번 1번 2번."))
    );
    let row = trace.to_new_utterance(device(), talkloft_store::UtteranceStatus::Inserted);
    let f = &row.fields;
    assert_eq!(f.llm_provider.as_deref(), Some("gpu-llm"));
    assert_eq!(f.stt_provider.as_deref(), Some("gpu"));
    let params: serde_json::Value =
        serde_json::from_str(f.stt_params_json.as_deref().unwrap()).unwrap();
    assert_eq!(params["pipeline"]["relay"], "home");
    assert_eq!(params["pipeline"]["outcome"], "ok");
    assert_eq!(params["pipeline"]["prompt_version_id"], "pv-relay");
}

#[tokio::test(start_paused = true)]
async fn the_trace_records_a_fallback_and_cleans_on_the_device() {
    let stt = local_stt();
    let relay = FakePipeline {
        open: Step::err(ProviderError::unavailable("no_upstream"), 10),
        ..FakePipeline::new()
    };
    let (out, _) = record(relay, &stt).await;
    let mut trace = Trace::from_session(out, &Replacer::default(), TraceContext::default());
    let llm = FakeLlm::new("local", vec![Step::ok("하나 둘 셋.", 10)]);
    let chain = LlmChain::new(
        vec![ChainEntry::new(llm.clone() as Arc<dyn LlmProvider>, None)],
        ms(3500),
    );
    let cleaner = cleaner();
    trace
        .run_llm(&chain, &cleaner, &trace.session.cancel.clone())
        .await;
    assert_eq!(llm.calls(), 1);
    let row = trace.to_new_utterance(device(), talkloft_store::UtteranceStatus::Inserted);
    let params: serde_json::Value =
        serde_json::from_str(row.fields.stt_params_json.as_deref().unwrap()).unwrap();
    assert_eq!(params["pipeline"]["outcome"], "fallback_unavailable");
}

/// 세션 열기에서 구현이 스스로 낸 `Cancelled` 도 폴백하지 않는다.
#[tokio::test(start_paused = true)]
async fn a_cancelled_open_does_not_fall_back() {
    let stt = local_stt();
    let relay = FakePipeline {
        open: Step::err(ProviderError::Cancelled, 10),
        ..FakePipeline::new()
    };
    let (out, relay) = record(relay, &stt).await;
    assert!(
        matches!(result(&out), PipelineResult::Cancelled),
        "{:?}",
        result(&out)
    );
    assert_eq!(out.transcript.status, TranscriptStatus::Cancelled);
    assert_eq!(stt.calls(), 0);
    assert_eq!(relay.received(), Vec::<u64>::new());
}

/// 조각에서 구현이 스스로 낸 `Cancelled` 도 폴백하지 않고 릴레이 세션을 버린다.
#[tokio::test(start_paused = true)]
async fn a_cancelled_chunk_does_not_fall_back() {
    let stt = local_stt();
    let relay = FakePipeline {
        chunks: vec![Step::ok("", 5), Step::err(ProviderError::Cancelled, 5)],
        ..FakePipeline::new()
    };
    let (out, relay) = record(relay, &stt).await;
    assert!(
        matches!(result(&out), PipelineResult::Cancelled),
        "{:?}",
        result(&out)
    );
    assert_eq!(out.transcript.status, TranscriptStatus::Cancelled);
    assert_eq!(stt.calls(), 0);
    assert_eq!(relay.received(), [0]);
    assert_eq!(relay.cancelled.load(Ordering::SeqCst), 1);
    assert_eq!(relay.finished.load(Ordering::SeqCst), 0);
}

/// 릴레이가 `raw` 로 끝난 까닭을 비워 보내도 기록의 `llm_skipped_reason` 은 상태에서 채운다.
#[tokio::test(start_paused = true)]
async fn a_raw_end_without_a_reason_is_recorded_from_the_status() {
    let stt = local_stt();
    let mut raw_end = FakePipeline::outcome_for(3);
    raw_end.final_text = raw_end.replaced_text.clone();
    raw_end.status = PipelineStatus::Fallback(FallbackReason::Failed(ErrorKind::Timeout));
    raw_end.trace.llm_provider = None;
    raw_end.trace.llm_skipped_reason = None;
    let relay = FakePipeline::new();
    *relay.outcome.lock().unwrap() = Some(raw_end);
    let (out, _) = record(relay, &stt).await;
    let trace = Trace::from_session(out, &Replacer::default(), TraceContext::default());
    let row = trace.to_new_utterance(device(), talkloft_store::UtteranceStatus::Inserted);
    assert_eq!(
        row.fields.llm_skipped_reason.as_deref(),
        Some("fallback_timeout")
    );
}

/// 기기가 다시 한 사전 치환이 릴레이의 치환과 다르면 경고 한 줄(길이만)을 남기고 기기 것을 쓴다. 같으면 남기지 않는다.
///
/// 로그는 자식 프로세스 + 전역 구독자로 본다(`crate::test_support`). 범위 구독자로 보면 병렬로 도는 다른 시험이 구독자 없이
/// `Trace::from_session` 의 자리를 먼저 지날 때 그 줄이 빠져, 「경고가 없다」·「카나리아가 없다」가 거짓으로 통과할 수 있다.
#[test]
fn a_replacement_mismatch_with_the_relay_is_warned_without_content() {
    crate::test_support::run_log_child(
        "session::integrated::tests::a_replacement_mismatch_with_the_relay_is_warned_without_content_child",
    );
}

#[tokio::test(start_paused = true)]
#[ignore = "자식 프로세스 전용: a_replacement_mismatch_with_the_relay_is_warned_without_content 가 띄운다"]
async fn a_replacement_mismatch_with_the_relay_is_warned_without_content_child() {
    let Some(logs) = crate::test_support::capture_logs() else {
        return;
    };
    const CANARY: &str = "카나리아치환";
    for (relay_replaced, warned) in [(None, false), (Some(CANARY), true)] {
        let stt = local_stt();
        let mut outcome = FakePipeline::outcome_for(3);
        if let Some(text) = relay_replaced {
            outcome.replaced_text = Sensitive::from(text);
        }
        let relay = FakePipeline::new();
        *relay.outcome.lock().unwrap() = Some(outcome);
        let (out, _) = record(relay, &stt).await;
        let trace = Trace::from_session(out, &Replacer::default(), TraceContext::default());
        let lines = logs.take();
        // 캡처가 실제로 돌았다(같은 함수의 다른 자리). 빠진 줄은 아래 검사를 비껴간다.
        assert!(
            lines.iter().any(|l| l.contains("dictionary applied")),
            "{lines:?}"
        );
        assert_eq!(
            lines
                .iter()
                .any(|l| l.contains("relay replaced text differs")),
            warned,
            "{lines:?}"
        );
        assert!(lines.iter().all(|l| !l.contains(CANARY)), "{lines:?}");
        assert_eq!(
            trace.replaced.as_ref().unwrap().text.expose(),
            "0번 1번 2번"
        );
    }
}

/// 기기가 같은 묶음으로 조립한 프롬프트(D-74 「결정적 단계가 같은지」): 릴레이가 정리를 불렀으면 기록의
/// `prompt_version_id` 열과 `prompt_version` 행이 기기의 것이고, 릴레이의 ID 와 다르면 두 ID 만 담은 경고 한 줄을 남긴다.
/// 정리를 부르지 않은 발화(짧은 발화)에는 열을 채우지 않는다.
///
/// 로그는 자식 프로세스 + 전역 구독자로 본다(`crate::test_support`, 위 시험과 같은 까닭).
#[test]
fn the_device_prompt_is_recorded_and_compared_with_the_relay() {
    crate::test_support::run_log_child(
        "session::integrated::tests::the_device_prompt_is_recorded_and_compared_with_the_relay_child",
    );
}

#[tokio::test(start_paused = true)]
#[ignore = "자식 프로세스 전용: the_device_prompt_is_recorded_and_compared_with_the_relay 가 띄운다"]
async fn the_device_prompt_is_recorded_and_compared_with_the_relay_child() {
    let Some(logs) = crate::test_support::capture_logs() else {
        return;
    };
    let device_cleaner = cleaner();
    let device_id = device_cleaner.prompt().version_id().as_str().to_owned();
    for (relay_id, warned, skipped) in [
        (device_id.clone(), false, None),
        ("pv-relay".to_owned(), true, None),
        (device_id.clone(), false, Some("short_utterance")),
    ] {
        let stt = local_stt();
        let mut outcome = FakePipeline::outcome_for(3);
        outcome.trace.prompt_version_id = Some(relay_id);
        outcome.trace.llm_skipped_reason = skipped.map(str::to_owned);
        let relay = FakePipeline::new();
        *relay.outcome.lock().unwrap() = Some(outcome);
        let (out, _) = record(relay, &stt).await;
        let mut trace = Trace::from_session(out, &Replacer::default(), TraceContext::default());
        trace.set_integrated_prompt(&device_cleaner);
        let lines = logs.take();
        // 캡처가 실제로 돌았다(이 발화의 `Trace::from_session` 줄). 빠진 줄은 아래 검사를 비껴간다.
        assert!(
            lines.iter().any(|l| l.contains("dictionary applied")),
            "{lines:?}"
        );
        assert_eq!(
            lines
                .iter()
                .any(|l| l.contains("relay prompt version differs")),
            warned,
            "{lines:?}"
        );
        let store = Arc::new(std::sync::Mutex::new(
            talkloft_store::Store::open_in_memory().unwrap(),
        ));
        let device = store
            .lock()
            .unwrap()
            .register_device("test-host")
            .unwrap()
            .id;
        crate::TraceRecorder::new(Arc::clone(&store), device)
            .record(&trace, talkloft_store::UtteranceStatus::Inserted)
            .wait()
            .await
            .unwrap();
        let row = store
            .lock()
            .unwrap()
            .get_utterance(&trace.id())
            .unwrap()
            .unwrap();
        let recorded = row
            .fields
            .prompt_version_id
            .map(|id| id.as_str().to_owned());
        if skipped.is_some() {
            assert_eq!(recorded, None);
        } else {
            assert_eq!(recorded.as_deref(), Some(device_id.as_str()));
        }
    }
}

/// 릴레이가 처리하지 않은 발화(폴백)에는 기기 프롬프트를 넣어도 아무것도 바뀌지 않는다 — 정리는 `run_llm` 이 한다.
#[tokio::test(start_paused = true)]
async fn the_device_prompt_is_ignored_when_the_relay_did_not_process() {
    let stt = local_stt();
    let mut relay = FakePipeline::new();
    relay.open = Step::err(ProviderError::unavailable("down"), 10);
    let (out, _) = record(relay, &stt).await;
    let mut trace = Trace::from_session(out, &Replacer::default(), TraceContext::default());
    trace.set_integrated_prompt(&cleaner());
    let row = trace.to_new_utterance(device(), talkloft_store::UtteranceStatus::Inserted);
    assert_eq!(row.fields.prompt_version_id, None);
}

/// 세션을 연 뒤 맥락을 빼면(데스크톱 `Backspace`) 릴레이 세션을 버리고 이미 올린 조각부터 단계별로 한다. `finish` 는
/// 보내지 않고, 기록의 까닭은 `fallback_context_removed` 다.
#[tokio::test(start_paused = true)]
async fn abandoning_after_the_open_drops_the_relay_and_restarts_in_steps() {
    let stt = local_stt();
    let relay = Arc::new(FakePipeline::new());
    let session =
        RecordingSession::start_integrated(audio(), chain(&stt), settings(), integrated(&relay));
    tokio::time::sleep(ms(1500)).await;
    assert_eq!(relay.received(), [0]);
    session.abandon_integrated();
    tokio::time::sleep(ms(3500)).await;
    let out = session.finish().await;
    assert!(
        matches!(result(&out), PipelineResult::ContextRemoved),
        "{:?}",
        result(&out)
    );
    assert_eq!(relay.received(), [0]);
    assert_eq!(relay.cancelled.load(Ordering::SeqCst), 1);
    assert_eq!(relay.finished.load(Ordering::SeqCst), 0);
    assert_stepwise_from_the_start(&out, &stt);
    let trace = Trace::from_session(out, &Replacer::default(), TraceContext::default());
    assert!(trace.integrated().is_none());
    let row = trace.to_new_utterance(device(), talkloft_store::UtteranceStatus::Inserted);
    let params: serde_json::Value =
        serde_json::from_str(row.fields.stt_params_json.as_deref().unwrap()).unwrap();
    assert_eq!(params["pipeline"]["outcome"], "fallback_context_removed");
}

/// 조각을 다 보낸 뒤(오디오는 끝났지만 키를 떼기 전, 조각 큐는 아직 열려 있다) 버리면 작업의 조각 기다림(`biased`
/// `select!` 의 버림 갈래)이 받아 `finish` 를 보내지 않는다. 이미 단계별로 넘어간 녹음과 단계별 녹음에서는 아무 일도 하지
/// 않는다. 큐가 닫힌 뒤의 검사(키를 뗀 순간과 엇갈린 버림)는 이 시험이 지나지 않는다.
#[tokio::test(start_paused = true)]
async fn abandoning_before_the_release_skips_the_finish_and_is_a_no_op_elsewhere() {
    let stt = local_stt();
    let relay = Arc::new(FakePipeline::new());
    let session =
        RecordingSession::start_integrated(audio(), chain(&stt), settings(), integrated(&relay));
    tokio::time::sleep(ms(5000)).await;
    session.abandon_integrated();
    let out = session.finish().await;
    assert!(matches!(result(&out), PipelineResult::ContextRemoved));
    assert_eq!(relay.finished.load(Ordering::SeqCst), 0);
    assert_stepwise_from_the_start(&out, &stt);

    // 열기에서 이미 실패해 단계별로 넘어간 녹음: 까닭은 처음 실패 그대로다.
    let stt = local_stt();
    let relay = Arc::new(FakePipeline {
        open: Step::err(ProviderError::unavailable("no_upstream"), 10),
        ..FakePipeline::new()
    });
    let session =
        RecordingSession::start_integrated(audio(), chain(&stt), settings(), integrated(&relay));
    tokio::time::sleep(ms(1500)).await;
    session.abandon_integrated();
    tokio::time::sleep(ms(3500)).await;
    let out = session.finish().await;
    assert!(matches!(
        result(&out),
        PipelineResult::Fallback(ErrorKind::Unavailable)
    ));
    assert_stepwise_from_the_start(&out, &stt);

    // 단계별 녹음.
    let stt = local_stt();
    let session = RecordingSession::start(audio(), chain(&stt), settings());
    session.abandon_integrated();
    tokio::time::sleep(ms(5000)).await;
    let out = session.finish().await;
    assert!(out.pipeline.is_none());
    assert_stepwise_from_the_start(&out, &stt);
}
