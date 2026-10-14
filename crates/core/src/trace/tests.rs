use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use talkloft_config::{Dictionary, Replacement};
use talkloft_store::{Store, UtteranceStatus};

use super::*;
use crate::chain::{ChainEntry, SttChain};
use crate::fakes::{FakeAudio, FakeLlm, FakeStt, Step};
use crate::llm::{ChatMessage, ChatRole, LlmProvider};
use crate::provider::ProviderError;
use crate::session::RecordingSession;
use crate::stt::SttProvider;
use crate::transcriber::SttSettings;

fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

fn replacer() -> Replacer {
    Replacer::new(&Dictionary {
        vocabulary: vec!["React".to_owned()],
        replacements: vec![Replacement {
            pattern: "리액트".to_owned(),
            to: "React".to_owned(),
            regex: false,
            particles: true,
        }],
        ..Dictionary::default()
    })
}

fn context() -> TraceContext {
    TraceContext {
        app_id: Some("com.apple.Terminal".to_owned()),
        profile_id: Some("ai_coding".to_owned()),
        mode: Some(UtteranceMode::Dictate),
    }
}

async fn record_session(steps: Vec<Step>, chunks: &[(u64, u64, u64)]) -> SessionOutput {
    let audio = FakeAudio::new(chunks);
    let stt = FakeStt::new("local", steps);
    let chain = Arc::new(SttChain::new(vec![ChainEntry::new(
        stt as Arc<dyn SttProvider>,
        None,
    )]));
    let settings = SttSettings {
        language: Some("ko".to_owned()),
        vocabulary: vec!["React".to_owned()],
    };
    let session = RecordingSession::start(audio, chain, settings);
    tokio::time::sleep(ms(2000)).await;
    session.finish().await
}

fn store_with_device() -> (Arc<Mutex<Store>>, DeviceId) {
    let store = Store::open_in_memory().unwrap();
    let device = store.register_device("test-host").unwrap();
    (Arc::new(Mutex::new(store)), device.id)
}

fn llm_req(user: &str) -> LlmRequest {
    LlmRequest {
        system: "system".into(),
        messages: vec![ChatMessage {
            role: ChatRole::User,
            content: user.into(),
        }],
        temperature: 0.2,
        max_output_tokens: 512,
    }
}

#[tokio::test(start_paused = true)]
async fn dictation_without_llm_is_recorded_to_store() {
    let session = record_session(
        vec![
            Step::ok("음 리액트에서", 200),
            Step::ok("유즈 이펙트 빼먹으면", 300),
        ],
        &[(500, 0, 500), (500, 500, 1000)],
    )
    .await;
    let trace = Trace::from_session(session, &replacer(), context());
    assert_eq!(
        trace.outcome(),
        Outcome::Insert(&"음 React에서 유즈 이펙트 빼먹으면".into())
    );

    let (store, device_id) = store_with_device();
    let recorder = TraceRecorder::new(store.clone(), device_id);
    recorder
        .record(&trace, UtteranceStatus::Inserted)
        .wait()
        .await
        .unwrap();

    let row = store
        .lock()
        .unwrap()
        .get_utterance(&trace.id())
        .unwrap()
        .unwrap();
    assert_eq!(row.device_id, device_id);
    let f = &row.fields;
    assert_eq!(f.status, UtteranceStatus::Inserted);
    assert_eq!(f.app_id.as_deref(), Some("com.apple.Terminal"));
    assert_eq!(f.profile_id.as_deref(), Some("ai_coding"));
    assert_eq!(f.mode, Some(UtteranceMode::Dictate));
    assert_eq!(f.language.as_deref(), Some("ko"));
    assert_eq!(
        f.raw_text.as_ref().unwrap().expose(),
        "음 리액트에서 유즈 이펙트 빼먹으면"
    );
    assert_eq!(
        f.replaced_text.as_ref().unwrap().expose(),
        "음 React에서 유즈 이펙트 빼먹으면"
    );
    assert_eq!(
        f.final_text.as_ref().unwrap().expose(),
        "음 React에서 유즈 이펙트 빼먹으면"
    );
    assert_eq!(f.stt_provider.as_deref(), Some("local"));
    assert_eq!(f.stt_model.as_deref(), Some("local-model"));
    assert_eq!(f.input_device.as_deref(), Some("Fake Mic"));
    assert_eq!(f.audio_ms, Some(1000));
    assert_eq!(f.chunk_count, Some(2));
    assert_eq!(f.llm_provider, None);
    assert_eq!(f.tone_shift, None);

    let chunks: serde_json::Value =
        serde_json::from_str(f.chunks_json.as_ref().unwrap().expose()).unwrap();
    assert_eq!(chunks[0]["text"], "음 리액트에서");
    assert_eq!(chunks[0]["context_prompt"], serde_json::Value::Null);
    assert_eq!(chunks[1]["context_prompt"], "음 리액트에서");
    assert_eq!(chunks[1]["start_ms"], 500);
    assert_eq!(chunks[1]["end_ms"], 1000);
    assert_eq!(chunks[1]["stt_ms"], 300);

    let hits: serde_json::Value =
        serde_json::from_str(f.dictionary_hits_json.as_ref().unwrap().expose()).unwrap();
    assert_eq!(
        hits,
        serde_json::json!([{ "match": "리액트", "to": "React", "start": 2, "end": 5, "from": "리액트" }])
    );

    let params: serde_json::Value =
        serde_json::from_str(f.stt_params_json.as_ref().unwrap()).unwrap();
    assert_eq!(params["language"], "ko");
    assert_eq!(params["vocabulary_len"], 1);
    // models.md 「기록과 재현」: 모델 id·revision·양자화·sha256 앞 12자·장치.
    assert_eq!(params["model"], "local-model");
    assert_eq!(params["revision"], "rev-abc");
    assert_eq!(params["quant"], "q8_0");
    assert_eq!(params["sha256_prefix"], "0123456789ab");
    assert_eq!(params["device"], "gpu");
    assert!(
        params["vocabulary_hash"]
            .as_str()
            .unwrap()
            .starts_with("fnv1a64:")
    );
}

#[tokio::test(start_paused = true)]
async fn llm_cleanup_records_attempts_and_tone_shift() {
    let session = record_session(vec![Step::ok("리액트 고쳤거든요", 100)], &[(500, 0, 500)]).await;
    let mut trace = Trace::from_session(session, &replacer(), context());
    let slow = FakeLlm::new("anthropic-fast", vec![Step::ok("늦음", 5000)]);
    let local = FakeLlm::new("local", vec![Step::ok("React 고쳤습니다.", 400)]);
    let chain = LlmChain::new(
        vec![
            ChainEntry::new(slow as Arc<dyn LlmProvider>, Some(ms(1000))),
            ChainEntry::new(local.clone() as Arc<dyn LlmProvider>, Some(ms(2000))),
        ],
        ms(3500),
    );
    trace
        .run_llm(&chain, &llm_req("React 고쳤거든요"), &CancelToken::new())
        .await;
    assert_eq!(
        trace.outcome(),
        Outcome::Insert(&"React 고쳤습니다.".into())
    );

    let row = trace.to_new_utterance(other_device(), UtteranceStatus::Inserted);
    let f = &row.fields;
    assert_eq!(f.llm_provider.as_deref(), Some("local"));
    assert_eq!(f.llm_model.as_deref(), Some("local-model"));
    assert_eq!(f.llm_skipped_reason, None);
    assert_eq!(f.llm_ms, Some(1400));
    assert_eq!(f.llm_input_tokens, Some(10));
    assert_eq!(f.llm_output_tokens, Some(5));
    assert_eq!(
        f.llm_raw_output.as_ref().unwrap().expose(),
        "React 고쳤습니다."
    );
    assert_eq!(f.final_text.as_ref().unwrap().expose(), "React 고쳤습니다.");
    assert_eq!(f.tone_shift.as_deref(), Some("haeyo→hapsyo"));
    assert_eq!(f.ending_changes, Some(1));
    let attempts: serde_json::Value =
        serde_json::from_str(f.llm_attempts_json.as_ref().unwrap().expose()).unwrap();
    assert_eq!(
        attempts,
        serde_json::json!([
            { "provider": "anthropic-fast", "outcome": "timeout", "elapsed_ms": 1000 },
            { "provider": "local", "outcome": "ok", "elapsed_ms": 400 },
        ])
    );
    let params: serde_json::Value =
        serde_json::from_str(f.llm_params_json.as_ref().unwrap()).unwrap();
    assert_eq!(params["max_output_tokens"], 512);
}

#[tokio::test(start_paused = true)]
async fn llm_chain_failure_falls_back_to_replaced_text() {
    let session = record_session(vec![Step::ok("리액트를 썼다", 100)], &[(500, 0, 500)]).await;
    let mut trace = Trace::from_session(session, &replacer(), context());
    let a = FakeLlm::new("a", vec![Step::err(ProviderError::auth("http 401"), 50)]);
    let chain = LlmChain::new(
        vec![ChainEntry::new(a as Arc<dyn LlmProvider>, Some(ms(2000)))],
        ms(3500),
    );
    trace
        .run_llm(&chain, &llm_req("React를 썼다"), &CancelToken::new())
        .await;
    assert_eq!(trace.outcome(), Outcome::Insert(&"React를 썼다".into()));
    let row = trace.to_new_utterance(other_device(), UtteranceStatus::Inserted);
    assert_eq!(row.fields.llm_provider, None);
    assert_eq!(
        row.fields.llm_skipped_reason.as_deref(),
        Some("fallback_auth")
    );
    assert_eq!(row.fields.final_text.unwrap().expose(), "React를 썼다");
    assert_eq!(row.fields.tone_shift, None);
}

#[tokio::test(start_paused = true)]
async fn cancelled_llm_outputs_nothing_and_records_cancelled() {
    let session = record_session(vec![Step::ok("리액트", 100)], &[(500, 0, 500)]).await;
    let mut trace = Trace::from_session(session, &replacer(), context());
    let a = FakeLlm::new("a", vec![Step::ok("x", 1000)]);
    let chain = LlmChain::new(
        vec![ChainEntry::new(a as Arc<dyn LlmProvider>, Some(ms(2000)))],
        ms(3500),
    );
    let cancel = CancelToken::new();
    let c = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(ms(100)).await;
        c.cancel();
    });
    trace.run_llm(&chain, &llm_req("React"), &cancel).await;
    assert_eq!(trace.outcome(), Outcome::Cancelled);
    let row = trace.to_new_utterance(other_device(), UtteranceStatus::Cancelled);
    assert_eq!(row.fields.final_text, None);
    assert_eq!(row.fields.replaced_text.unwrap().expose(), "React");
}

#[tokio::test(start_paused = true)]
async fn stt_failure_is_failed_and_skips_llm() {
    let session = record_session(
        vec![Step::err(
            ProviderError::unavailable("gpu and cpu failed"),
            10,
        )],
        &[(100, 0, 100)],
    )
    .await;
    let mut trace = Trace::from_session(session, &replacer(), context());
    assert_eq!(trace.outcome(), Outcome::Failed);
    let a = FakeLlm::new("a", vec![Step::ok("x", 1)]);
    let chain = LlmChain::new(
        vec![ChainEntry::new(a.clone() as Arc<dyn LlmProvider>, None)],
        ms(3500),
    );
    trace
        .run_llm(&chain, &llm_req("x"), &CancelToken::new())
        .await;
    assert_eq!(a.calls(), 0);
    let row = trace.to_new_utterance(other_device(), UtteranceStatus::Failed);
    assert_eq!(row.fields.replaced_text, None);
    assert_eq!(row.fields.final_text, None);
}

#[tokio::test(start_paused = true)]
async fn silence_is_empty() {
    let session = record_session(vec![Step::ok(" ", 10)], &[(100, 0, 100)]).await;
    let trace = Trace::from_session(session, &replacer(), context());
    assert_eq!(trace.outcome(), Outcome::Empty);
}

#[tokio::test(start_paused = true)]
async fn record_failure_is_reported_not_panicked() {
    let session = record_session(vec![Step::ok("a", 10)], &[(100, 0, 100)]).await;
    let trace = Trace::from_session(session, &replacer(), context());
    let (store, _) = store_with_device();
    // 등록되지 않은 기기 ID 라 외래 키 검사에 걸린다.
    let recorder = TraceRecorder::new(store, other_device());
    let err = recorder
        .record(&trace, UtteranceStatus::Inserted)
        .wait()
        .await
        .unwrap_err();
    assert!(matches!(err, RecordError::Store(_)), "{err:?}");
}

fn other_device() -> DeviceId {
    "01ARZ3NDEKTSV4RRFFQ69G5FAV".parse().unwrap()
}

const CANARY: &str = "카나리아7f3e";
/// 한글 어미로 끝나 말투 분류가 어미를 잡는 카나리아.
const CANARY_TAIL: &str = "카나리호랑이요";

/// 받아쓰기 전체(녹음 → STT → 치환 → LLM → 기록)를 debug 로그를 켜고 돌려도 내용이 로그에 나가지 않는다.
#[tokio::test(start_paused = true)]
async fn canary_never_reaches_logs_or_debug_output() {
    #[derive(Clone, Default)]
    struct Buf(Arc<Mutex<Vec<u8>>>);
    impl Write for Buf {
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
    let _guard = tracing::subscriber::set_default(subscriber);

    let session = record_session(
        vec![
            Step::ok(&format!("{CANARY} 리액트 {CANARY_TAIL}"), 10),
            Step::err(ProviderError::unavailable("worker exited"), 10),
        ],
        &[(100, 0, 100)],
    )
    .await;
    let mut trace = Trace::from_session(session, &replacer(), context());
    let bad = FakeLlm::new("bad", vec![Step::ok("", 10)]);
    let ok = FakeLlm::new(
        "ok",
        vec![Step::ok(
            &format!("{CANARY} React. 카나리호랑이입니다."),
            10,
        )],
    );
    let chain = LlmChain::new(
        vec![
            ChainEntry::new(bad as Arc<dyn LlmProvider>, None),
            ChainEntry::new(ok as Arc<dyn LlmProvider>, None),
        ],
        ms(3500),
    );
    trace
        .run_llm(&chain, &llm_req(CANARY), &CancelToken::new())
        .await;
    let (store, device_id) = store_with_device();
    TraceRecorder::new(store, device_id)
        .record(&trace, UtteranceStatus::Inserted)
        .wait()
        .await
        .unwrap();
    tracing::debug!(?trace, "trace debug");
    tracing::info!(text = %trace.session.transcript.text, "display");

    let logs = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    assert!(!logs.is_empty());
    assert!(logs.contains("redacted"), "{logs}");
    assert!(!logs.contains(CANARY), "{logs}");
    let debug = format!("{trace:?}");
    assert!(
        trace.tone.is_some(),
        "tone must be computed so its Debug is exercised"
    );
    for leak in [CANARY, "호랑", "이요", "니다"] {
        assert!(!logs.contains(leak), "{leak} in logs: {logs}");
        assert!(!debug.contains(leak), "{leak} in debug: {debug}");
    }
}

/// 마지막 조각 전사가 끝난 뒤, 키를 떼기 전에 취소했다. LLM 을 건너뛰는 경로(1·2단계 기본)에서는
/// 전사기의 마지막 확인만이 「취소면 아무것도 입력하지 않음」을 지킨다.
#[tokio::test(start_paused = true)]
async fn cancel_after_last_chunk_is_still_cancelled() {
    let audio = FakeAudio::new(&[(100, 0, 100)]);
    let stt = FakeStt::new("local", vec![Step::ok("리액트", 10)]);
    let chain = Arc::new(SttChain::new(vec![ChainEntry::new(
        stt.clone() as Arc<dyn SttProvider>,
        None,
    )]));
    let session = RecordingSession::start(audio, chain, SttSettings::default());
    tokio::time::sleep(ms(1000)).await;
    assert_eq!(stt.calls(), 1);
    session.cancel_token().cancel();
    let out = session.finish().await;
    assert_eq!(
        out.transcript.status,
        crate::transcriber::TranscriptStatus::Cancelled
    );
    let trace = Trace::from_session(out, &replacer(), context());
    assert_eq!(trace.outcome(), Outcome::Cancelled);
}
