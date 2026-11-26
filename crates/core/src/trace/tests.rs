use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use talkloft_config::{Dictionary, Replacement};
use talkloft_store::{Store, UtteranceStatus};

use super::*;
use crate::chain::{ChainEntry, SttChain};
use crate::cleaner::Cleaner;
use crate::fakes::{FakeAudio, FakeLlm, FakeStt, Step};
use crate::llm::LlmProvider;
use crate::provider::ProviderError;
use crate::session::{RecordingSession, SessionOutput};
use crate::stt::{SttCapabilities, SttProvider};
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
        vocabulary: Sensitive::new(vec!["React".to_owned()]),
        ..SttSettings::default()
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

/// `llm.enabled: false` 프로필의 정리기.
fn disabled_cleaner() -> Cleaner {
    let profile: talkloft_config::Profile =
        serde_json::from_value(serde_json::json!({ "id": "plain", "llm": { "enabled": false } }))
            .unwrap();
    Cleaner::new(
        &profile,
        &talkloft_config::Prompts::default(),
        &Dictionary::default(),
        talkloft_store::PromptVersionSource::AppUpdate,
    )
}

/// 기본 프로필(`minimal`, `skip_llm_max_words` 4)의 정리기.
fn cleaner() -> Cleaner {
    cleaner_skipping(4)
}

fn cleaner_skipping(max_words: u32) -> Cleaner {
    let mut profile: talkloft_config::Profile =
        serde_json::from_value(serde_json::json!({ "id": "ai_coding" })).unwrap();
    profile.skip_llm_max_words = max_words;
    Cleaner::new(
        &profile,
        &talkloft_config::Prompts::default(),
        &Dictionary {
            vocabulary: vec!["React".to_owned()],
            ..Dictionary::default()
        },
        talkloft_store::PromptVersionSource::UserEdit,
    )
}

fn llm_chain(providers: &[&Arc<FakeLlm>]) -> LlmChain {
    LlmChain::new(
        providers
            .iter()
            .map(|p| ChainEntry::new((*p).clone() as Arc<dyn LlmProvider>, Some(ms(2000))))
            .collect(),
        ms(3500),
    )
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

/// STT 가 용어를 받지 않아(Whisper, D-39) 버린 발화는 용어를 넘기지 않은 것으로 남는다. 값은 용어 목록이 빈
/// 때(`stt.use_vocabulary: false`)와 같다.
#[tokio::test(start_paused = true)]
async fn vocabulary_the_stt_did_not_take_is_recorded_as_none_sent() {
    async fn params(caps: SttCapabilities, vocabulary: &[&str]) -> serde_json::Value {
        let audio = FakeAudio::new(&[(500, 0, 500)]);
        let stt = FakeStt::with_caps("local", vec![Step::ok("음 리액트에서", 200)], caps);
        let chain = Arc::new(SttChain::new(vec![ChainEntry::new(
            stt as Arc<dyn SttProvider>,
            None,
        )]));
        let settings = SttSettings {
            language: Some("ko".to_owned()),
            vocabulary: Sensitive::new(vocabulary.iter().map(|&v| v.to_owned()).collect()),
            ..SttSettings::default()
        };
        let session = RecordingSession::start(audio, chain, settings);
        tokio::time::sleep(ms(2000)).await;
        let trace = Trace::from_session(session.finish().await, &replacer(), context());
        stt_params_json(&trace)
    }
    let takes = SttCapabilities {
        vocabulary: true,
        context_prompt: true,
        audio_leaves_device: false,
    };
    let no_vocabulary = SttCapabilities {
        vocabulary: false,
        ..takes
    };

    let dropped = params(no_vocabulary, &["React"]).await;
    let off = params(takes, &[]).await;
    let sent = params(takes, &["React"]).await;

    assert_eq!(dropped["vocabulary_len"], 0);
    assert_eq!(dropped["vocabulary_len"], off["vocabulary_len"]);
    assert_eq!(dropped["vocabulary_hash"], off["vocabulary_hash"]);
    assert_eq!(sent["vocabulary_len"], 1);
    assert_ne!(sent["vocabulary_hash"], off["vocabulary_hash"]);
}

/// D-43: 제공자가 용어 목록 덤프를 지운 조각 수가 남는다(내용은 남지 않는다). 다음 조각의 문맥은 지운 뒤의
/// 텍스트다.
#[tokio::test(start_paused = true)]
async fn chunks_whose_vocabulary_echo_was_removed_are_counted() {
    async fn run(first: Step) -> (serde_json::Value, Vec<Option<String>>) {
        let audio = FakeAudio::new(&[(500, 0, 500), (500, 500, 1000), (500, 1000, 1500)]);
        let stt = FakeStt::new("local", vec![first, Step::ok("배포", 200)]);
        let chain = Arc::new(SttChain::new(vec![ChainEntry::new(
            Arc::clone(&stt) as Arc<dyn SttProvider>,
            None,
        )]));
        let settings = SttSettings {
            language: Some("ko".to_owned()),
            vocabulary: Sensitive::new(vec!["React".to_owned()]),
            ..SttSettings::default()
        };
        let session = RecordingSession::start(audio, chain, settings);
        tokio::time::sleep(ms(3000)).await;
        let trace = Trace::from_session(session.finish().await, &replacer(), context());
        (stt_params_json(&trace), stt.context_prompts())
    }

    let (removed, prompts) = run(Step::ok_echo_removed("스크립트", 200)).await;
    let (kept, _) = run(Step::ok("스크립트", 200)).await;

    assert_eq!(removed["vocabulary_echo_chunks"], 1);
    assert_eq!(kept["vocabulary_echo_chunks"], 0);
    assert_eq!(prompts[1].as_deref(), Some("스크립트"));
}

/// D-61: 앞 문맥을 되풀이해 비운 조각 수가 `stt_params_json` 에 남는다(내용은 남지 않는다).
#[tokio::test(start_paused = true)]
async fn context_echo_chunks_are_counted_in_stt_params() {
    let audio = FakeAudio::new(&[(1000, 0, 4000), (500, 4000, 4500)]);
    let stt = FakeStt::new(
        "local",
        vec![
            Step::ok("테스트 코드를 추가해 줘", 50),
            Step::ok("테스트 코드를 추가해 줘", 50),
        ],
    );
    let chain = Arc::new(SttChain::new(vec![ChainEntry::new(
        stt.clone() as Arc<dyn SttProvider>,
        None,
    )]));
    let session = RecordingSession::start(audio, chain, SttSettings::default());
    tokio::time::sleep(ms(3000)).await;
    let trace = Trace::from_session(session.finish().await, &replacer(), context());
    let params = stt_params_json(&trace);
    assert_eq!(params["context_echo_chunks"], 1);
    assert_eq!(
        trace.session.transcript.text.expose(),
        "테스트 코드를 추가해 줘"
    );
    assert!(!params.to_string().contains("테스트"));
}

/// D-55: 조각마다 처리한 제공자가 `chunks_json` 에, 실패한 시도와 그 조각 번호가 `failed_attempts` 에 남는다.
/// 실은 용어는 마지막으로 성공한 조각의 제공자가 실었다고 알린 만큼이다.
#[tokio::test(start_paused = true)]
async fn per_chunk_providers_and_failed_chunk_numbers_are_recorded() {
    let audio = FakeAudio::new(&[(500, 0, 500), (500, 500, 1000), (500, 1000, 1500)]);
    let remote = FakeStt::sending_vocabulary(
        "remote",
        vec![
            Step::ok("가", 100),
            Step::err(ProviderError::unavailable("http 503"), 100),
        ],
        1,
    );
    let local = FakeStt::new("local", vec![Step::ok("나", 100), Step::ok("다", 100)]);
    let chain = Arc::new(SttChain::new(vec![
        ChainEntry::new(Arc::clone(&remote) as Arc<dyn SttProvider>, None),
        ChainEntry::new(Arc::clone(&local) as Arc<dyn SttProvider>, None),
    ]));
    let settings = SttSettings {
        language: Some("ko".to_owned()),
        vocabulary: Sensitive::new(vec!["React".to_owned(), "Tauri".to_owned()]),
        ..SttSettings::default()
    };
    let session = RecordingSession::start(audio, chain, settings);
    tokio::time::sleep(ms(3000)).await;
    let session = session.finish().await;
    assert_eq!(
        session.transcript.vocabulary,
        ["React", "Tauri"],
        "마지막 조각은 local 이 전부 실었다"
    );
    let trace = Trace::from_session(session, &replacer(), context());
    let chunks: serde_json::Value = serde_json::from_str(chunks_json(&trace).expose()).unwrap();
    let providers: Vec<&str> = chunks
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["provider"].as_str().unwrap())
        .collect();
    assert_eq!(providers, ["remote", "local", "local"]);
    let params = stt_params_json(&trace);
    let failed = params["failed_attempts"].as_array().unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0]["provider"], "remote");
    assert_eq!(failed[0]["chunk"], 1);
    assert_eq!(failed[0]["outcome"], "unavailable");
    assert_eq!(params["vocabulary_len"], 2);
    assert_eq!(remote.calls(), 2);

    // 원격이 끝까지 처리하면 원격이 실었다고 알린 1개만 남는다.
    let audio = FakeAudio::new(&[(500, 0, 500)]);
    let remote = FakeStt::sending_vocabulary("remote", vec![Step::ok("가", 100)], 1);
    let chain = Arc::new(SttChain::new(vec![ChainEntry::new(
        Arc::clone(&remote) as Arc<dyn SttProvider>,
        None,
    )]));
    let settings = SttSettings {
        language: Some("ko".to_owned()),
        vocabulary: Sensitive::new(vec!["React".to_owned(), "Tauri".to_owned()]),
        ..SttSettings::default()
    };
    let session = RecordingSession::start(audio, chain, settings);
    tokio::time::sleep(ms(3000)).await;
    let trace = Trace::from_session(session.finish().await, &replacer(), context());
    assert_eq!(stt_params_json(&trace)["vocabulary_len"], 1);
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
        .run_llm(&chain, &cleaner_skipping(0), &CancelToken::new())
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
    // 입력 「React 고쳤거든요」: ASCII 5글자(→ 2) + 한글 5글자(→ 10) = 12. 2배 + 64 (D-12).
    // 값은 제공자가 요청에 실은 것이다(`LlmProvider::request_params`). 가짜는 `sent_by` 로 자기를 밝힌다.
    assert_eq!(
        params,
        serde_json::json!([
            { "provider": "anthropic-fast", "params": { "sent_by": "anthropic-fast", "max_tokens": 88, "temperature": 0.0 } },
            { "provider": "local", "params": { "sent_by": "local", "max_tokens": 88, "temperature": 0.0 } },
        ])
    );
    assert_eq!(
        local.last_user.lock().unwrap().as_deref(),
        Some("<TRANSCRIPT>React 고쳤거든요</TRANSCRIPT>")
    );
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
        .run_llm(&chain, &cleaner_skipping(0), &CancelToken::new())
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
    trace.run_llm(&chain, &cleaner_skipping(0), &cancel).await;
    assert_eq!(trace.outcome(), Outcome::Cancelled);
    let row = trace.to_new_utterance(other_device(), UtteranceStatus::Cancelled);
    assert_eq!(row.fields.final_text, None);
    assert_eq!(row.fields.replaced_text.unwrap().expose(), "React");
}

/// D-60: 준비 운전을 기다리는 동안 정리 요청을 보내지 않고, 기다린 시간은 칸 시간 제한·발화 예산에 들어가지 않는다.
/// 키를 뗀 뒤 10초를 기다렸어도 예산(3.5초)이 남아 1.5초 걸리는 칸이 정리한다.
#[tokio::test(start_paused = true)]
async fn waiting_for_warm_up_is_outside_the_timeout_and_budget() {
    let session = record_session(vec![Step::ok("리액트 고쳤거든요", 100)], &[(500, 0, 500)]).await;
    let mut trace = Trace::from_session(session, &replacer(), context());
    let local = FakeLlm::new("local", vec![Step::ok("React 고쳤습니다.", 1500)]);
    let chain = LlmChain::new(
        vec![ChainEntry::new(
            local.clone() as Arc<dyn LlmProvider>,
            Some(ms(2000)),
        )],
        ms(3500),
    );
    let ready = async {
        tokio::time::sleep(ms(10_000)).await;
        true
    };
    let watch = async {
        tokio::time::sleep(ms(9_000)).await;
        local.calls()
    };
    let (cleaner, cancel) = (cleaner_skipping(0), CancelToken::new());
    let ((), calls_while_waiting) = tokio::join!(
        trace.run_llm_when_ready(&chain, &cleaner, &cancel, ready),
        watch
    );
    assert_eq!(calls_while_waiting, 0, "기다리는 동안 보내지 않는다");
    assert_eq!(
        trace.outcome(),
        Outcome::Insert(&"React 고쳤습니다.".into())
    );
    let row = trace.to_new_utterance(other_device(), UtteranceStatus::Inserted);
    assert_eq!(row.fields.llm_provider.as_deref(), Some("local"));
    assert_eq!(row.fields.llm_skipped_reason, None);
}

/// D-60: 기다리는 동안 취소하면 정리하지 않고 돌아온다.
#[tokio::test(start_paused = true)]
async fn cancelling_while_waiting_for_warm_up_skips_the_cleanup() {
    let session = record_session(vec![Step::ok("리액트", 100)], &[(500, 0, 500)]).await;
    let mut trace = Trace::from_session(session, &replacer(), context());
    let a = FakeLlm::new("a", vec![Step::ok("x", 10)]);
    let chain = LlmChain::new(
        vec![ChainEntry::new(
            a.clone() as Arc<dyn LlmProvider>,
            Some(ms(2000)),
        )],
        ms(3500),
    );
    let cancel = trace.session.cancel.clone();
    let c = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(ms(100)).await;
        c.cancel();
    });
    tokio::time::timeout(
        ms(60_000),
        trace.run_llm_when_ready(
            &chain,
            &cleaner_skipping(0),
            &cancel,
            std::future::pending::<bool>(),
        ),
    )
    .await
    .expect("취소하면 기다림을 멈춘다");
    assert_eq!(a.calls(), 0);
    assert_eq!(trace.outcome(), Outcome::Cancelled);
}

/// D-60: 정리를 부르지 않는 짧은 발화는 준비 운전을 기다리지 않는다.
#[tokio::test(start_paused = true)]
async fn a_skipped_cleanup_does_not_wait_for_warm_up() {
    let session = record_session(vec![Step::ok("리액트", 100)], &[(500, 0, 500)]).await;
    let mut trace = Trace::from_session(session, &replacer(), context());
    let a = FakeLlm::new("a", vec![Step::ok("x", 10)]);
    let chain = LlmChain::new(
        vec![ChainEntry::new(a.clone() as Arc<dyn LlmProvider>, None)],
        ms(3500),
    );
    tokio::time::timeout(
        ms(1),
        trace.run_llm_when_ready(
            &chain,
            &cleaner(),
            &CancelToken::new(),
            std::future::pending::<bool>(),
        ),
    )
    .await
    .expect("기다리지 않는다");
    assert_eq!(a.calls(), 0);
}

/// D-60: `ready` 가 실제로 기다렸다고 할 때(`true`)만 그 시간을 예산 기준에 더한다(같은 값으로 `llm waited for
/// warm-up` 도 그때만 남긴다 — manual-check 「LLM 준비 운전」이 그 줄을 기다린 증거로 쓴다). `false` 면 그동안 흐른
/// 3초가 예산(3.5초)에서 빠져 1.5초 걸리는 칸이 끝나지 못한다.
#[tokio::test(start_paused = true)]
async fn only_an_actual_wait_moves_the_budget() {
    async fn cleaned_after(waited: bool) -> Option<String> {
        let session =
            record_session(vec![Step::ok("리액트 고쳤거든요", 100)], &[(500, 0, 500)]).await;
        let mut trace = Trace::from_session(session, &replacer(), context());
        let local = FakeLlm::new("local", vec![Step::ok("React 고쳤습니다.", 1500)]);
        let chain = LlmChain::new(
            vec![ChainEntry::new(local as Arc<dyn LlmProvider>, None)],
            ms(3500),
        );
        let ready = async move {
            tokio::time::sleep(ms(3000)).await;
            waited
        };
        trace
            .run_llm_when_ready(&chain, &cleaner_skipping(0), &CancelToken::new(), ready)
            .await;
        trace
            .to_new_utterance(other_device(), UtteranceStatus::Inserted)
            .fields
            .llm_provider
    }
    assert_eq!(cleaned_after(true).await.as_deref(), Some("local"));
    assert_eq!(cleaned_after(false).await, None);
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
    trace.run_llm(&chain, &cleaner(), &CancelToken::new()).await;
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

const CANARY_CHILD: &str = "trace::tests::canary_never_reaches_logs_or_debug_output_child";
const LOG_CHILD_ENV: &str = "TALKLOFT_TRACE_LOG_CHILD";

/// 받아쓰기 전체(녹음 → STT → 치환 → LLM → 기록)를 debug 로그를 켜고 돌려도 내용이 로그에 나가지 않는다.
///
/// 로그는 이 시험 바이너리를 자식 프로세스로 다시 띄워 전역 구독자로 본다(`chain/tests.rs` 의
/// `dropped_fields_are_logged_at_debug` 와 같은 방식). 범위 구독자(`set_default`)로 보면 병렬로 도는 다른 시험이
/// 구독자 없이 같은 로그 자리를 먼저 지날 때 그 줄이 빠진다. 「없어야 한다」만 보는 시험이라 실패하지 않고 약해진다.
#[test]
fn canary_never_reaches_logs_or_debug_output() {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            CANARY_CHILD,
            "--nocapture",
            "--test-threads=1",
        ])
        .env(LOG_CHILD_ENV, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains(&format!("test {CANARY_CHILD} ... ok")),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[tokio::test(start_paused = true)]
#[ignore = "자식 프로세스 전용: canary_never_reaches_logs_or_debug_output 가 띄운다"]
async fn canary_never_reaches_logs_or_debug_output_child() {
    if std::env::var_os(LOG_CHILD_ENV).is_none() {
        return;
    }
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
    tracing::subscriber::set_global_default(subscriber).unwrap();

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
    // 출력 검사에 걸리는 응답. 걸린 사유는 로그에 남지만 응답 내용은 남지 않아야 한다.
    let answering = FakeLlm::new(
        "answering",
        vec![Step::ok(
            &format!(
                "<think>{CANARY}</think>{CANARY} 에 대해 답하면 {CANARY_TAIL} {CANARY_TAIL} {CANARY_TAIL} {CANARY_TAIL}"
            ),
            10,
        )],
    );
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
            ChainEntry::new(answering as Arc<dyn LlmProvider>, None),
            ChainEntry::new(ok as Arc<dyn LlmProvider>, None),
        ],
        ms(3500),
    );
    trace
        .run_llm(&chain, &cleaner_skipping(0), &CancelToken::new())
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
    assert!(logs.contains("output check: length_ratio"), "{logs}");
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

/// 녹음·전사가 끝난 뒤(입력 직전) 취소했다. 트레이스는 세션의 취소 신호를 보고 아무것도 입력하지 않게 한다.
/// 이미 입력한 뒤에 온 취소는 기록의 `final_text` 를 지우지 않는다.
#[tokio::test(start_paused = true)]
async fn cancel_after_finish_is_seen_by_outcome_but_not_by_the_record() {
    let session = record_session(vec![Step::ok("리액트", 10)], &[(100, 0, 100)]).await;
    let token = session.cancel.clone();
    let trace = Trace::from_session(session, &replacer(), context());
    assert_eq!(trace.outcome(), Outcome::Insert(&"React".into()));

    token.cancel();
    assert_eq!(trace.outcome(), Outcome::Cancelled);
    assert_eq!(
        trace.outcome_ignoring_cancel(),
        Outcome::Insert(&"React".into())
    );
    let (_, device) = store_with_device();
    let row = trace.to_new_utterance(device, UtteranceStatus::Inserted);
    assert_eq!(
        row.fields.final_text.as_ref().map(|t| t.expose()),
        Some("React")
    );
}

// --- 정리기(출력 검사)와 함께 체인 끝까지 ---

const QUESTION_STT: &str = "리액트에서 useEffect 의존성 배열을 빼먹으면 어떻게 돼";
const QUESTION: &str = "React에서 useEffect 의존성 배열을 빼먹으면 어떻게 돼";
const ANSWER: &str = "React에서 useEffect의 의존성 배열을 빼먹으면 매 렌더링마다 이펙트가 다시 실행됩니다. \
                      무한 루프가 생길 수 있으니 의존성을 정확히 적어 주세요.";

fn guard_entries(row: &NewUtterance) -> Vec<serde_json::Value> {
    serde_json::from_str::<serde_json::Value>(row.fields.guard_json.as_ref().unwrap().expose())
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

#[tokio::test(start_paused = true)]
async fn rejected_output_moves_to_next_provider_and_is_traced() {
    let session = record_session(vec![Step::ok(QUESTION_STT, 100)], &[(500, 0, 500)]).await;
    let mut trace = Trace::from_session(session, &replacer(), context());
    let answering = FakeLlm::new("anthropic-fast", vec![Step::ok(ANSWER, 300)]);
    let raw_ok = format!("<think>질문이다</think>\"{QUESTION}?\"");
    let local = FakeLlm::new("local", vec![Step::ok(&raw_ok, 200)]);
    let cleaner = cleaner();
    trace
        .run_llm(
            &llm_chain(&[&answering, &local]),
            &cleaner,
            &CancelToken::new(),
        )
        .await;

    let cleaned = format!("{QUESTION}?");
    assert_eq!(trace.outcome(), Outcome::Insert(&cleaned.clone().into()));
    assert_eq!(
        local.last_user.lock().unwrap().as_deref(),
        Some(format!("<TRANSCRIPT>{QUESTION}</TRANSCRIPT>").as_str())
    );

    let row = trace.to_new_utterance(other_device(), UtteranceStatus::Inserted);
    let f = &row.fields;
    assert_eq!(f.llm_provider.as_deref(), Some("local"));
    assert_eq!(f.llm_skipped_reason, None);
    // 원본 응답은 검사 전 그대로, 입력한 텍스트는 정리한 것.
    assert_eq!(f.llm_raw_output.as_ref().unwrap().expose(), &raw_ok);
    assert_eq!(f.final_text.as_ref().unwrap().expose(), &cleaned);
    assert_eq!(
        f.prompt_version_id.as_ref(),
        Some(cleaner.prompt().version_id())
    );

    let guard = guard_entries(&row);
    assert_eq!(guard.len(), 2);
    assert_eq!(guard[0]["provider"], "anthropic-fast");
    assert_eq!(guard[0]["passed"], false);
    assert_eq!(guard[0]["failure"], "length_ratio");
    assert_eq!(guard[1]["provider"], "local");
    assert_eq!(guard[1]["passed"], true);
    assert_eq!(guard[1]["removed"]["think_blocks"], 1);
    assert_eq!(guard[1]["removed"]["quotes"], 1);

    let attempts: serde_json::Value =
        serde_json::from_str(f.llm_attempts_json.as_ref().unwrap().expose()).unwrap();
    assert_eq!(attempts[0]["outcome"], "invalid_output");
    assert!(
        attempts[0]["detail"]
            .as_str()
            .unwrap()
            .starts_with("output check: length_ratio"),
        "{attempts}"
    );
    assert_eq!(attempts[1]["outcome"], "ok");
}

#[tokio::test(start_paused = true)]
async fn all_rejected_outputs_end_in_raw() {
    let session = record_session(vec![Step::ok(QUESTION_STT, 100)], &[(500, 0, 500)]).await;
    let mut trace = Trace::from_session(session, &replacer(), context());
    let answering = FakeLlm::new("a", vec![Step::ok(ANSWER, 100)]);
    let summary = FakeLlm::new("b", vec![Step::ok("의존성 질문.", 100)]);
    trace
        .run_llm(
            &llm_chain(&[&answering, &summary]),
            &cleaner(),
            &CancelToken::new(),
        )
        .await;

    assert_eq!(trace.outcome(), Outcome::Insert(&QUESTION.into()));
    let row = trace.to_new_utterance(other_device(), UtteranceStatus::Inserted);
    let f = &row.fields;
    assert_eq!(f.llm_provider, None);
    assert_eq!(
        f.llm_skipped_reason.as_deref(),
        Some("fallback_invalid_output")
    );
    assert_eq!(f.final_text.as_ref().unwrap().expose(), QUESTION);
    // 끝내 쓰지 않았어도 마지막으로 검사에 걸린 응답을 남긴다.
    assert_eq!(f.llm_raw_output.as_ref().unwrap().expose(), "의존성 질문.");
    assert!(f.prompt_version_id.is_some());
    assert_eq!(f.tone_shift, None);
    let guard = guard_entries(&row);
    assert_eq!(
        guard
            .iter()
            .map(|g| g["failure"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["length_ratio", "length_ratio"]
    );
}

#[tokio::test(start_paused = true)]
async fn llm_params_list_only_requests_a_provider_sent() {
    // 결정 3: 트레이스에는 제공자가 실제로 보낸 매개변수만 남긴다. 요청을 만들지 않은 칸(키 없음)과
    // 예산이 끝나 부르지 않은 칸은 빠진다.
    let session = record_session(vec![Step::ok("리액트 고쳤거든요", 100)], &[(500, 0, 500)]).await;
    let mut trace = Trace::from_session(session, &replacer(), context());
    let keyless = FakeLlm::without_request(
        "anthropic-fast",
        vec![Step::err(ProviderError::auth("missing api key"), 0)],
    );
    let slow = FakeLlm::new("local", vec![Step::ok("늦음", 5000)]);
    let skipped = FakeLlm::new("openai-fast", vec![Step::ok("안 불림", 10)]);
    let chain = LlmChain::new(
        vec![
            ChainEntry::new(keyless as Arc<dyn LlmProvider>, Some(ms(1000))),
            ChainEntry::new(slow as Arc<dyn LlmProvider>, None),
            ChainEntry::new(skipped.clone() as Arc<dyn LlmProvider>, None),
        ],
        ms(1000),
    );
    trace
        .run_llm(&chain, &cleaner_skipping(0), &CancelToken::new())
        .await;
    assert_eq!(skipped.calls(), 0);

    let row = trace.to_new_utterance(other_device(), UtteranceStatus::Inserted);
    let f = &row.fields;
    let attempts: serde_json::Value =
        serde_json::from_str(f.llm_attempts_json.as_ref().unwrap().expose()).unwrap();
    let outcomes: Vec<&str> = attempts
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["outcome"].as_str().unwrap())
        .collect();
    assert_eq!(outcomes, ["auth", "timeout", "skipped_budget"]);
    let params: serde_json::Value =
        serde_json::from_str(f.llm_params_json.as_ref().unwrap()).unwrap();
    assert_eq!(
        params,
        serde_json::json!([
            { "provider": "local", "params": { "sent_by": "local", "max_tokens": 88, "temperature": 0.0 } },
        ])
    );
}

#[tokio::test(start_paused = true)]
async fn disabled_profile_skips_the_llm_with_reason_disabled() {
    // 결정 14: 프로필 `llm.enabled: false` 면 LLM 을 부르지 않고 `llm_skipped_reason` 에 `disabled` 를 남긴다.
    // 짧은 발화 기준보다 먼저 본다 — 짧아도 사유는 「꺼짐」이다.
    for text in ["리액트 고쳐 줘", "리액트 고쳐 줘 지금 바로 부탁해"] {
        let session = record_session(vec![Step::ok(text, 100)], &[(500, 0, 500)]).await;
        let mut trace = Trace::from_session(session, &replacer(), context());
        let llm = FakeLlm::new("local", vec![Step::ok("정리됨", 100)]);
        trace
            .run_llm(
                &llm_chain(&[&llm]),
                &disabled_cleaner(),
                &CancelToken::new(),
            )
            .await;

        assert_eq!(llm.calls(), 0, "{text}");
        let replaced = text.replace("리액트", "React");
        assert_eq!(trace.outcome(), Outcome::Insert(&replaced.clone().into()));
        let row = trace.to_new_utterance(other_device(), UtteranceStatus::Inserted);
        let f = &row.fields;
        assert_eq!(f.llm_skipped_reason.as_deref(), Some("disabled"), "{text}");
        assert_eq!(f.final_text.as_ref().unwrap().expose(), &replaced);
        assert_eq!(f.llm_params_json, None);
        assert_eq!(f.prompt_version_id, None);
    }
}

#[tokio::test(start_paused = true)]
async fn short_utterance_skips_the_llm_and_inserts_the_replaced_text() {
    let session = record_session(vec![Step::ok("리액트 고쳐 줘", 100)], &[(500, 0, 500)]).await;
    let mut trace = Trace::from_session(session, &replacer(), context());
    let llm = FakeLlm::new("local", vec![Step::ok("React 고쳐 줘.", 100)]);
    trace
        .run_llm(&llm_chain(&[&llm]), &cleaner(), &CancelToken::new())
        .await;

    assert_eq!(llm.calls(), 0);
    assert_eq!(trace.outcome(), Outcome::Insert(&"React 고쳐 줘".into()));
    let row = trace.to_new_utterance(other_device(), UtteranceStatus::Inserted);
    let f = &row.fields;
    assert_eq!(f.llm_skipped_reason.as_deref(), Some("short_utterance"));
    assert_eq!(f.final_text.as_ref().unwrap().expose(), "React 고쳐 줘");
    assert_eq!(f.prompt_version_id, None);
    assert_eq!(f.llm_raw_output, None);
    assert_eq!(f.guard_json, None);
}

#[tokio::test(start_paused = true)]
async fn recording_saves_the_prompt_version_once_before_the_utterance() {
    let (store, device_id) = store_with_device();
    let recorder = TraceRecorder::new(Arc::clone(&store), device_id);
    let cleaner = cleaner();
    let mut ids = Vec::new();
    for _ in 0..2 {
        let session = record_session(vec![Step::ok(QUESTION_STT, 100)], &[(500, 0, 500)]).await;
        let mut trace = Trace::from_session(session, &replacer(), context());
        let local = FakeLlm::new("local", vec![Step::ok(&format!("{QUESTION}?"), 100)]);
        trace
            .run_llm(&llm_chain(&[&local]), &cleaner, &CancelToken::new())
            .await;
        // 외래 키(`utterance.prompt_version_id`)가 걸려 있어 버전이 먼저 저장되지 않으면 실패한다.
        recorder
            .record(&trace, UtteranceStatus::Inserted)
            .wait()
            .await
            .unwrap();
        ids.push(trace.id());
    }
    let store = store.lock().unwrap();
    let version = store
        .get_prompt_version(cleaner.prompt().version_id())
        .unwrap()
        .unwrap();
    assert_eq!(
        version.system_text.expose(),
        cleaner.prompt().system().expose()
    );
    assert_eq!(version.base_version, crate::cleaner::BASE_PROMPT_VERSION);
    for id in ids {
        let row = store.get_utterance(&id).unwrap().unwrap();
        assert_eq!(row.fields.prompt_version_id.as_ref(), Some(&version.id));
    }
}

// --- 녹음 중 오디오가 끊긴 발화 (결정 6) ---

/// 조각을 차례로 낸 뒤 입력이 끊긴다(장치를 뽑은 것처럼).
struct CutAudio {
    chunks: Mutex<std::collections::VecDeque<crate::audio::AudioChunk>>,
}

impl CutAudio {
    fn after(chunks: usize) -> Arc<Self> {
        let chunks = (0..chunks as u64)
            .map(|i| crate::audio::AudioChunk {
                pcm: vec![0.0_f32; 1600].into(),
                start_ms: i * 100,
                end_ms: i * 100 + 100,
                weak: None,
            })
            .collect();
        Arc::new(Self {
            chunks: Mutex::new(chunks),
        })
    }
}

#[async_trait::async_trait]
impl crate::audio::AudioSource for CutAudio {
    fn input_device(&self) -> Option<String> {
        Some("Fake Mic".to_owned())
    }

    async fn next_chunk(
        &self,
    ) -> Result<Option<crate::audio::AudioChunk>, crate::audio::AudioError> {
        match self.chunks.lock().unwrap().pop_front() {
            Some(chunk) => Ok(Some(chunk)),
            None => Err(crate::audio::AudioError::Stream(
                "device unplugged".to_owned(),
            )),
        }
    }

    fn stop(&self) {}
}

async fn record_cut(steps: Vec<Step>, chunks: usize) -> SessionOutput {
    let stt = FakeStt::new("local", steps);
    let chain = Arc::new(SttChain::new(vec![ChainEntry::new(
        stt as Arc<dyn SttProvider>,
        None,
    )]));
    let session = RecordingSession::start(CutAudio::after(chunks), chain, SttSettings::default());
    tokio::time::sleep(ms(2000)).await;
    session.finish().await
}

fn stt_params(row: &NewUtterance) -> Value {
    serde_json::from_str(row.fields.stt_params_json.as_ref().unwrap()).unwrap()
}

/// 성공한 조각이 하나 이상이면 그 텍스트로 처리를 이어 간다(치환·LLM·입력).
#[tokio::test(start_paused = true)]
async fn audio_cut_after_chunks_continues_with_their_text() {
    let session = record_cut(
        vec![Step::ok("리액트 컴포넌트", 10), Step::ok("만들어", 10)],
        2,
    )
    .await;
    assert!(session.audio_error.is_some());
    let mut trace = Trace::from_session(session, &replacer(), context());
    assert_eq!(
        trace.outcome(),
        Outcome::Insert(&Sensitive::from("React 컴포넌트 만들어"))
    );

    let a = FakeLlm::new("a", vec![Step::ok("React 컴포넌트 만들어.", 1)]);
    let chain = LlmChain::new(
        vec![ChainEntry::new(a.clone() as Arc<dyn LlmProvider>, None)],
        ms(3500),
    );
    trace
        .run_llm(&chain, &cleaner_skipping(0), &CancelToken::new())
        .await;
    assert_eq!(a.calls(), 1);
    assert_eq!(
        trace.outcome(),
        Outcome::Insert(&Sensitive::from("React 컴포넌트 만들어."))
    );

    let row = trace.to_new_utterance(other_device(), UtteranceStatus::Inserted);
    assert_eq!(
        row.fields.final_text.as_ref().unwrap().expose(),
        "React 컴포넌트 만들어."
    );
    assert_eq!(row.fields.chunk_count, Some(2));
    // 「오디오가 중간에 끊겼다」는 `stt_params_json` 의 `audio_error` 로 남는다. 끊기지 않았으면 `null`.
    assert_eq!(
        stt_params(&row)["audio_error"],
        serde_json::json!({ "kind": "stream", "detail": "device unplugged" })
    );
}

/// 한 조각이라도 STT 가 실패하면 앞 조각이 있어도 발화 전체를 입력하지 않는다.
#[tokio::test(start_paused = true)]
async fn audio_cut_with_a_failed_chunk_inserts_nothing() {
    let session = record_cut(
        vec![
            Step::ok("리액트", 10),
            Step::err(ProviderError::unavailable("gpu and cpu failed"), 10),
        ],
        2,
    )
    .await;
    let trace = Trace::from_session(session, &replacer(), context());
    assert_eq!(trace.outcome(), Outcome::Failed);
    let row = trace.to_new_utterance(other_device(), UtteranceStatus::Failed);
    assert_eq!(row.fields.replaced_text, None);
    assert_eq!(row.fields.final_text, None);
    assert_eq!(stt_params(&row)["audio_error"]["kind"], "stream");
}

/// 조각이 하나도 나오기 전에 끊기면 이어 갈 텍스트가 없다. 실패다.
#[tokio::test(start_paused = true)]
async fn audio_cut_before_any_chunk_is_failed() {
    let session = record_cut(vec![Step::ok("x", 10)], 0).await;
    let trace = Trace::from_session(session, &replacer(), context());
    assert_eq!(trace.outcome(), Outcome::Failed);
    assert!(trace.replaced.is_none());
}

#[tokio::test(start_paused = true)]
async fn uncut_recording_has_no_audio_error() {
    let session = record_session(vec![Step::ok("a", 10)], &[(100, 0, 100)]).await;
    let trace = Trace::from_session(session, &replacer(), context());
    let row = trace.to_new_utterance(other_device(), UtteranceStatus::Inserted);
    assert_eq!(stt_params(&row)["audio_error"], Value::Null);
}

// --- 입력 방식과 미리보기 기록 (floating-ui.md 「입력 방식」, D-51·D-52) ---

use crate::preview::output_mode;
use talkloft_config::profiles::OutputMode as Mode;

async fn cleaned_with(stt: &str, steps: Vec<Vec<Step>>) -> Trace {
    let session = record_session(vec![Step::ok(stt, 100)], &[(500, 0, 500)]).await;
    let mut trace = Trace::from_session(session, &replacer(), context());
    let providers: Vec<Arc<FakeLlm>> = steps
        .into_iter()
        .enumerate()
        .map(|(i, steps)| FakeLlm::new(&format!("p{i}"), steps))
        .collect();
    let refs: Vec<&Arc<FakeLlm>> = providers.iter().collect();
    trace
        .run_llm(&llm_chain(&refs), &cleaner_skipping(0), &CancelToken::new())
        .await;
    trace
}

#[tokio::test(start_paused = true)]
async fn auto_and_preview_profiles_follow_the_setting_and_tab() {
    let trace = cleaned_with("리액트 고쳤어", vec![vec![Step::ok("React 고쳤어.", 100)]]).await;
    assert_eq!(output_mode(Mode::Auto, false, &trace), OutputMode::Auto);
    assert_eq!(output_mode(Mode::Auto, true, &trace), OutputMode::Preview);
    assert_eq!(
        output_mode(Mode::Preview, false, &trace),
        OutputMode::Preview
    );
    // 말투도 그대로고 폴백도 없으면 바로 입력한다.
    assert_eq!(
        output_mode(Mode::PreviewOnChange, false, &trace),
        OutputMode::Auto
    );
    assert_eq!(
        output_mode(Mode::PreviewOnChange, true, &trace),
        OutputMode::Preview
    );
}

#[tokio::test(start_paused = true)]
async fn preview_on_change_previews_a_tone_shift() {
    let trace = cleaned_with(
        "리액트 고쳤거든요",
        vec![vec![Step::ok("React 고쳤습니다.", 100)]],
    )
    .await;
    assert_eq!(
        output_mode(Mode::PreviewOnChange, false, &trace),
        OutputMode::Preview
    );
}

#[tokio::test(start_paused = true)]
async fn preview_on_change_previews_a_fallback() {
    // 체인이 모두 실패해 원문으로 끝났다.
    let failed = cleaned_with(
        "리액트 고쳤어",
        vec![vec![Step::err(ProviderError::auth("http 401"), 50)]],
    )
    .await;
    assert_eq!(
        output_mode(Mode::PreviewOnChange, false, &failed),
        OutputMode::Preview
    );
    // 앞 칸이 실패하고 뒤 칸이 받았다(출력 검사에 걸린 것도 실패 시도다).
    let second = cleaned_with(
        "리액트 고쳤어",
        vec![
            vec![Step::err(ProviderError::unavailable("down"), 50)],
            vec![Step::ok("React 고쳤어.", 100)],
        ],
    )
    .await;
    assert_eq!(
        output_mode(Mode::PreviewOnChange, false, &second),
        OutputMode::Preview
    );
    // 체인이 빈 것은 LLM 을 쓰지 않는 설정이라 폴백이 아니다.
    let empty = cleaned_with("리액트 고쳤어", vec![]).await;
    assert_eq!(
        output_mode(Mode::PreviewOnChange, false, &empty),
        OutputMode::Auto
    );
}

#[tokio::test(start_paused = true)]
async fn preview_cancel_keeps_the_shown_result_and_the_preview_columns() {
    let mut trace = cleaned_with("리액트 고쳤어", vec![vec![Step::ok("React 고쳤어.", 100)]]).await;
    trace.output_mode = Some(OutputMode::Preview);
    trace.preview = Some(PreviewRecord {
        preview_ms: 4200,
        edit_count: 1,
        cancelled: true,
    });
    trace.session.cancel.cancel();
    let row = trace.to_new_utterance(other_device(), UtteranceStatus::Cancelled);
    let f = &row.fields;
    assert_eq!(f.output_mode, Some(OutputMode::Preview));
    assert_eq!(f.preview_ms, Some(4200));
    assert_eq!(f.preview_edit_count, Some(1));
    assert_eq!(f.final_text.as_ref().unwrap().expose(), "React 고쳤어.");

    // 패널을 열기 전에 취소된 발화는 지금처럼 결과를 남기지 않는다.
    trace.preview = None;
    let row = trace.to_new_utterance(other_device(), UtteranceStatus::Cancelled);
    assert_eq!(row.fields.final_text, None);
    assert_eq!(row.fields.preview_ms, None);
}

/// D-20: 맥락 방식 발화의 선택 텍스트 열. `store_context: false` 면 본문 없이 길이·해시만.
#[tokio::test(start_paused = true)]
async fn selection_columns_follow_store_context() {
    use crate::selection::SelectionContext;
    use talkloft_store::SelectionSource;

    for store_context in [true, false] {
        let session = record_session(vec![Step::ok("네 좋아요", 10)], &[(10, 0, 500)]).await;
        let mut trace = Trace::from_session(session, &replacer(), context());
        trace.context.mode = Some(UtteranceMode::DictateWithContext);
        let ctx = SelectionContext::new(
            "Kim님 확인 부탁",
            SelectionSource::Accessibility,
            Some(true),
            4000,
        )
        .unwrap();
        trace.selection = Some(ctx.record(store_context));
        let (store, device) = store_with_device();
        let f = trace
            .to_new_utterance(device, UtteranceStatus::Inserted)
            .fields;
        assert_eq!(f.mode, Some(UtteranceMode::DictateWithContext));
        assert_eq!(f.selected_text_len, Some(10));
        assert_eq!(
            f.selected_text_hash.as_deref(),
            Some(crate::selection::text_hash("Kim님 확인 부탁").as_str())
        );
        assert_eq!(f.selection_source, Some(SelectionSource::Accessibility));
        assert_eq!(f.selection_editable, Some(true));
        assert_eq!(
            f.selected_text.as_ref().map(|t| t.expose().to_owned()),
            store_context.then(|| "Kim님 확인 부탁".to_owned())
        );
        // 저장소까지 그대로 간다.
        let recorder = TraceRecorder::new(store.clone(), device);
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
        assert_eq!(row.fields.selected_text_len, Some(10));
        assert_eq!(row.fields.selected_text.is_some(), store_context);
    }
}

#[tokio::test(start_paused = true)]
async fn plain_dictation_leaves_selection_columns_empty() {
    let session = record_session(vec![Step::ok("네 좋아요", 10)], &[(10, 0, 500)]).await;
    let trace = Trace::from_session(session, &replacer(), context());
    let (_, device) = store_with_device();
    let f = trace
        .to_new_utterance(device, UtteranceStatus::Inserted)
        .fields;
    assert!(f.selected_text.is_none() && f.selected_text_len.is_none());
    assert!(f.selection_source.is_none() && f.selection_editable.is_none());
    let params: serde_json::Value =
        serde_json::from_str(f.stt_params_json.as_ref().unwrap()).unwrap();
    assert_eq!(params["context_terms"], 0);
}

/// D-67: 마이크 스트림을 열 때의 과도음으로 생긴 가짜 첫 조각.
fn stream_start_transient() -> crate::audio::WeakChunk {
    crate::audio::WeakChunk {
        peak_rms_dbfs: -90.5,
    }
}

async fn weak_first_session(speech: bool) -> SessionOutput {
    let mut chunks = vec![(500, 0, 810, Some(stream_start_transient()))];
    if speech {
        chunks.push((500, 1200, 3000, None));
    }
    let audio = FakeAudio::with_weak(&chunks);
    let stt = FakeStt::new("local", vec![Step::ok("배포", 100)]);
    let chain = Arc::new(SttChain::new(vec![ChainEntry::new(
        Arc::clone(&stt) as Arc<dyn SttProvider>,
        None,
    )]));
    let session = RecordingSession::start(audio, chain, SttSettings::default());
    tokio::time::sleep(ms(3000)).await;
    session.finish().await
}

/// D-67: STT 에 보내지 않은 약한 조각은 `stt_params_json` 에 시각·까닭·수치만 남고 `chunks_json` 에는 없다.
#[tokio::test(start_paused = true)]
async fn weak_chunks_are_recorded_in_stt_params_without_content() {
    let trace = Trace::from_session(weak_first_session(true).await, &replacer(), context());
    let params = stt_params_json(&trace);
    assert_eq!(
        params["weak_chunks"],
        serde_json::json!([{
            "start_ms": 0,
            "end_ms": 810,
            "reason": "quiet",
            "peak_rms_dbfs": -90.5,
        }])
    );
    assert_eq!(trace.session.transcript.chunks.len(), 1);
    assert_eq!(trace.session.transcript.chunks[0].start_ms, 1200);
    assert_eq!(trace.outcome(), Outcome::Insert(&"배포".into()));
}

/// D-67: 약한 조각뿐인 녹음은 무음 녹음처럼 빈 발화로 끝난다.
#[tokio::test(start_paused = true)]
async fn a_recording_of_only_weak_chunks_is_empty() {
    let trace = Trace::from_session(weak_first_session(false).await, &replacer(), context());
    assert_eq!(trace.outcome(), Outcome::Empty);
    assert_eq!(
        stt_params_json(&trace)["weak_chunks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

/// D-76: 이 발화의 언어 팩 판(`id`·`revision`·출처)과 고른 혼용 언어가 `stt_params_json` 에 남는다. 언어 팩을 모르는
/// 부르는 쪽이면 `null` 이다.
#[tokio::test(start_paused = true)]
async fn the_language_pack_is_recorded_in_stt_params() {
    let run = |language_pack| async move {
        let audio = FakeAudio::new(&[(500, 0, 500)]);
        let stt = FakeStt::new("local", vec![Step::ok("가", 100)]);
        let chain = Arc::new(SttChain::new(vec![ChainEntry::new(
            stt as Arc<dyn SttProvider>,
            None,
        )]));
        let settings = SttSettings {
            language: Some("ko".to_owned()),
            language_pack,
            ..SttSettings::default()
        };
        let session = RecordingSession::start(audio, chain, settings);
        tokio::time::sleep(ms(3000)).await;
        let trace = Trace::from_session(session.finish().await, &replacer(), context());
        stt_params_json(&trace)
    };
    let layer = talkloft_config::packs::default_layer();
    let params = run(Some(crate::LanguagePackRef::of(layer))).await;
    assert_eq!(
        params["language_pack"],
        serde_json::json!({ "id": "ko", "revision": layer.revision, "source": "bundled", "mixed": ["en"] })
    );
    assert_eq!(run(None).await["language_pack"], Value::Null);
}
