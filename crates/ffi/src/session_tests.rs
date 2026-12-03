//! 받아쓰기 세션(작업 C)을 Rust 라이브러리로 부르는 시험. 원격 STT·LLM 은 가짜 서버(wiremock)이고, 오디오는 합성
//! 신호(톤·무음)다. 평가 오디오(사용자 목소리)는 쓰지 않는다. Silero 와 실제 말소리로 조각 경계를 보는 시험은 모델과
//! 공개 음성 파일이 있을 때만 돈다(`ignored`).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use talkloft_audio::{ChunkSegmenter, STT_SAMPLE_RATE, VadResources};
use talkloft_config::config_file::{VadBackend, VadConfig};
use talkloft_config::settings::Change;
use talkloft_config::{KeyPath, Profile};
use talkloft_core::{
    AudioChunk, AudioError, AudioSource, CancelToken, ChainEntry, LlmCapabilities, LlmChain,
    LlmProvider, LlmRequest, LlmResult, Outcome, ProviderError, RecordingSession, Sensitive,
    SttCapabilities, SttProvider, SttRequest, SttResult, Trace, TraceContext, UtteranceId,
    async_trait,
};
use talkloft_host::settings::Edit;
use talkloft_store::{Utterance, UtteranceMode, UtteranceStatus};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::relay_tests::{FakeUpstream, RELAY_ID, RunningRelay, closed_url};
use crate::tests::{Opened, open};
use crate::*;
use talkloft_host::dictation::{profile_defaults, prompt_source};

const RATE: usize = STT_SAMPLE_RATE as usize;
const SECRET_CANARY: &str = "받아쓴-내용-CANARY-3f9";

// --- 준비 -------------------------------------------------------------------------

/// 세션이 알린 것.
#[derive(Default)]
struct Events {
    states: Mutex<Vec<SessionState>>,
    chunks: Mutex<Vec<u32>>,
    levels: AtomicU32,
}

impl SessionListener for Arc<Events> {
    fn on_state(&self, state: SessionState) -> Result<(), SessionListenerError> {
        self.states.lock().unwrap().push(state);
        Ok(())
    }

    fn on_chunk_transcribed(&self, transcribed: u32) -> Result<(), SessionListenerError> {
        self.chunks.lock().unwrap().push(transcribed);
        Ok(())
    }

    fn on_level(&self, level: f32) -> Result<(), SessionListenerError> {
        assert!((0.0..=1.0).contains(&level), "{level}");
        self.levels.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// Kotlin 구현이 예외를 던지는 것과 같다. 받아쓰기는 멈추지 않아야 한다.
struct FailingListener;

impl SessionListener for FailingListener {
    fn on_state(&self, _: SessionState) -> Result<(), SessionListenerError> {
        Err(SessionListenerError::Failed)
    }
    fn on_chunk_transcribed(&self, _: u32) -> Result<(), SessionListenerError> {
        Err(SessionListenerError::Failed)
    }
    fn on_level(&self, _: f32) -> Result<(), SessionListenerError> {
        Err(SessionListenerError::Failed)
    }
}

fn write(opened: &Opened, path: &str, value: Value) {
    opened
        .core
        .host()
        .write_settings(Edit::Screen(Change::SetKey {
            path: KeyPath::parse(path),
            value,
        }))
        .unwrap();
}

/// 원격 STT(`home`)와 정리(`local`)를 가짜 서버로 돌리는 코어. VAD 는 모델이 없어도 되는 Earshot 이다.
async fn ready(server: &MockServer) -> Opened {
    let opened = open().await;
    let base = format!("{}/v1", server.uri());
    write(
        &opened,
        "stt.providers.home",
        json!({ "type": "openai_compatible", "base_url": base, "model": "whisper-test" }),
    );
    write(&opened, "stt.remote", json!("home"));
    write(&opened, "vad.backend", json!("earshot"));
    write(&opened, "llm.providers.local.base_url", json!(base));
    write(&opened, "llm.chain", json!(["local"]));
    opened
}

async fn mount_stt(server: &MockServer, text: &str) {
    Mock::given(method("POST"))
        .and(path("/v1/audio/transcriptions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "text": text })))
        .mount(server)
        .await;
}

fn chat(content: &str) -> Value {
    json!({
        "id": "chatcmpl-1", "object": "chat.completion", "model": "gemma-test",
        "choices": [{ "index": 0, "message": { "role": "assistant", "content": content }, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15 }
    })
}

async fn mount_llm(server: &MockServer, content: &str, delay: Duration) {
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(chat(content))
                .set_delay(delay),
        )
        .mount(server)
        .await;
}

fn ms(n: usize) -> usize {
    n * RATE / 1000
}

fn silence(n: usize) -> Vec<f32> {
    vec![0.0; ms(n)]
}

fn tone_at(rate: usize, n: usize) -> Vec<f32> {
    (0..n * rate / 1000)
        .map(|i| 0.3 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin())
        .collect()
}

/// 조각 하나가 되는 신호: 쉼 300 ms, 톤 1.2 초, 쉼 800 ms.
fn one_phrase() -> Vec<f32> {
    [silence(300), tone_at(RATE, 1200), silence(800)].concat()
}

/// 쉼으로 끝난 말 둘 + 쉼 없이 끝나는 꼬리(조각 셋).
fn two_phrases_and_a_tail() -> Vec<f32> {
    [
        silence(300),
        tone_at(RATE, 800),
        silence(600),
        tone_at(RATE, 800),
        silence(600),
        tone_at(RATE, 700),
    ]
    .concat()
}

fn pcm16(samples: &[f32]) -> Vec<u8> {
    samples
        .iter()
        .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())
        .collect()
}

/// `AudioRecord` 처럼 100 ms 씩 넣는다.
fn feed_all(session: &DictationSession, samples: &[f32], rate: u32) {
    for piece in samples.chunks(rate as usize / 10) {
        session.feed(pcm16(piece), rate).unwrap();
    }
}

fn request(profile: Option<&str>) -> DictationStart {
    DictationStart {
        app_package: Some("com.example.chat".into()),
        profile_id: profile.map(str::to_owned),
        selection: None,
        record_history: true,
    }
}

async fn start(opened: &Opened, request: DictationStart) -> (Arc<DictationSession>, Arc<Events>) {
    let events = Arc::new(Events::default());
    let session = opened
        .core
        .start_dictation(request, Box::new(Arc::clone(&events)))
        .await
        .unwrap();
    (session, events)
}

async fn start_err(opened: &Opened, request: DictationStart) -> TalkloftError {
    opened
        .core
        .start_dictation(request, Box::new(Arc::new(Events::default())))
        .await
        .expect_err("start is refused")
}

fn row(opened: &Opened, id: &str) -> Option<Utterance> {
    let id: UtteranceId = id.parse().unwrap();
    opened
        .core
        .host()
        .store()
        .lock()
        .unwrap()
        .get_utterance(&id)
        .unwrap()
}

/// 백그라운드 기록(녹음 중 취소)을 기다린다.
async fn wait_row(opened: &Opened, id: &str) -> Utterance {
    for _ in 0..200 {
        if let Some(row) = row(opened, id) {
            return row;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no row for {id}");
}

fn not_ready(reason: &str) -> TalkloftError {
    TalkloftError::NotReady {
        reason: reason.into(),
    }
}

// --- 시작할 때 막는 것 -----------------------------------------------------------

/// Android 첫 실행(처음 값)에는 원격 STT 가 없다 — 검증은 통과시키고 시작에서 막는다(D-75, B2).
#[tokio::test(flavor = "multi_thread")]
async fn first_run_without_remote_stt_is_no_stt() {
    let opened = open().await;
    write(&opened, "vad.backend", json!("earshot"));
    assert_eq!(start_err(&opened, request(None)).await, not_ready("no_stt"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_local_profile_or_device_mode_is_no_local_stt() {
    let server = MockServer::start().await;
    let opened = ready(&server).await;
    opened
        .core
        .set_profile_key(
            "ai_coding".into(),
            "stt.mode".into(),
            SettingValue::Text {
                value: "local".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        start_err(&opened, request(Some("ai_coding"))).await,
        not_ready("no_local_stt")
    );
    // 다른 프로필은 그대로 받아쓴다. 막힌 시작은 「진행 중」을 남기지 않는다.
    let (session, _) = start(&opened, request(Some("messenger"))).await;
    session.cancel();
    drop(session);

    let opened = ready(&server).await;
    write(&opened, "stt.mode", json!("local"));
    assert_eq!(
        start_err(&opened, request(None)).await,
        not_ready("no_local_stt")
    );
}

/// Silero 인데 모델 경로가 없거나 열지 못하면 녹음을 시작하지 않는다.
#[tokio::test(flavor = "multi_thread")]
async fn silero_without_a_usable_model_is_vad_failed() {
    let server = MockServer::start().await;
    let opened = ready(&server).await;
    write(&opened, "vad.backend", json!("silero"));
    assert_eq!(
        start_err(&opened, request(None)).await,
        not_ready("vad_failed")
    );
    opened
        .core
        .set_vad_model(Some("/nonexistent/silero_vad_v4.onnx".into()));
    assert_eq!(
        start_err(&opened, request(None)).await,
        not_ready("vad_failed")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_dictation_waits_until_the_first_is_processed() {
    let server = MockServer::start().await;
    mount_stt(&server, "배포").await;
    let opened = ready(&server).await;
    let (first, _) = start(&opened, request(None)).await;
    assert_eq!(start_err(&opened, request(None)).await, not_ready("busy"));
    feed_all(&first, &one_phrase(), 16_000);
    first.finish().await.unwrap();
    let (second, _) = start(&opened, request(None)).await;
    second.cancel();
}

// --- 한 발화 ---------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn a_dictation_runs_stt_cleaning_and_records_until_the_insert_is_reported() {
    let server = MockServer::start().await;
    mount_stt(&server, "오늘 배포 스크립트를 고쳐서 다시 올려 줘").await;
    mount_llm(
        &server,
        "오늘 배포 스크립트를 고쳐서 다시 올려 줘.",
        Duration::ZERO,
    )
    .await;
    let opened = ready(&server).await;
    let (session, events) = start(&opened, request(Some("messenger"))).await;
    feed_all(&session, &one_phrase(), 16_000);
    let outcome = session.finish().await.unwrap();

    assert_eq!(outcome.status, DictationStatus::Insert);
    assert_eq!(outcome.utterance_id, session.utterance_id());
    assert_eq!(
        outcome.text.as_ref().unwrap().expose(),
        "오늘 배포 스크립트를 고쳐서 다시 올려 줘."
    );
    assert_eq!(outcome.profile_id.as_deref(), Some("messenger"));
    assert_eq!(outcome.stt_provider.as_deref(), Some("home"));
    assert_eq!(outcome.llm_provider.as_deref(), Some("local"));
    assert_eq!(outcome.stt_failure, None);
    assert!(outcome.recorded);
    assert_eq!(
        *events.states.lock().unwrap(),
        [
            SessionState::Listening,
            SessionState::Transcribing,
            SessionState::Cleaning
        ]
    );
    assert_eq!(*events.chunks.lock().unwrap(), [1]);
    assert!(events.levels.load(Ordering::SeqCst) > 0);

    let recorded = row(&opened, &outcome.utterance_id).unwrap();
    assert_eq!(recorded.fields.status, UtteranceStatus::InsertUnconfirmed);
    assert_eq!(recorded.fields.app_id.as_deref(), Some("com.example.chat"));
    assert_eq!(recorded.fields.mode, Some(UtteranceMode::Dictate));
    assert_eq!(recorded.fields.chunk_count, Some(1));
    assert!(recorded.fields.latency_ms.is_some());
    assert_eq!(recorded.fields.input_device, None);
    // 기본 프로필(`auto`)은 띠 없이 바로 넣는다.
    assert!(outcome.preview.is_none());
    assert_eq!(
        recorded.fields.output_mode,
        Some(talkloft_store::OutputMode::Auto)
    );

    let id = outcome.utterance_id.clone();
    assert!(
        opened
            .core
            .report_insert(id.clone(), InsertResult::Inserted)
            .await
            .unwrap()
    );
    assert_eq!(
        row(&opened, &id).unwrap().fields.status,
        UtteranceStatus::Inserted
    );
    // 두 번째 알림은 아무것도 바꾸지 않는다.
    assert!(
        !opened
            .core
            .report_insert(id.clone(), InsertResult::Failed)
            .await
            .unwrap()
    );
    assert_eq!(
        row(&opened, &id).unwrap().fields.status,
        UtteranceStatus::Inserted
    );
    // 두 번째 finish.
    assert_eq!(
        session.finish().await.unwrap_err(),
        TalkloftError::internal("session_finished")
    );
}

/// 넣지 못했다고 알리면 `insert_failed`(통계의 실패), 「넣기」로 나중에 넣으면 `inserted`(D-78).
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_insert_is_recorded_and_a_later_insert_fixes_it() {
    let server = MockServer::start().await;
    mount_stt(&server, "확인").await;
    let opened = ready(&server).await;
    let (session, _) = start(&opened, request(None)).await;
    feed_all(&session, &one_phrase(), 16_000);
    let outcome = session.finish().await.unwrap();
    // 짧은 발화라 정리하지 않는다. 사전 치환까지 한 원문이 입력된다.
    assert_eq!(outcome.text.unwrap().expose(), "확인");
    assert_eq!(
        outcome.llm_skipped_reason.as_deref(),
        Some("short_utterance")
    );
    let id = outcome.utterance_id.clone();
    let report = |result| opened.core.report_insert(id.clone(), result);
    assert!(report(InsertResult::Failed).await.unwrap());
    let failed = row(&opened, &id).unwrap();
    assert_eq!(failed.fields.status, UtteranceStatus::InsertFailed);
    // 「넣기」가 넣을 글이 남아 있다.
    assert_eq!(
        failed.fields.final_text.as_ref().map(|t| t.expose()),
        Some("확인")
    );
    // 같은 실패를 다시 알려도 바꾸지 않는다.
    assert!(!report(InsertResult::Failed).await.unwrap());
    // 「입력하지 못한 받아쓰기 · 넣기」로 넣었다.
    assert!(report(InsertResult::Inserted).await.unwrap());
    assert_eq!(
        row(&opened, &id).unwrap().fields.status,
        UtteranceStatus::Inserted
    );
    assert!(!report(InsertResult::Failed).await.unwrap());
    assert_eq!(
        row(&opened, &id).unwrap().fields.status,
        UtteranceStatus::Inserted
    );
    assert_eq!(
        opened
            .core
            .report_insert("not-a-ulid".into(), InsertResult::Inserted)
            .await
            .unwrap_err(),
        TalkloftError::internal("utterance_id")
    );
}

/// 기록 DB 에 발화 행도 프롬프트 버전 행도 없다.
fn history_is_empty(opened: &Opened) -> bool {
    let store = opened.core.host().store().lock().unwrap();
    store.recent_utterances(100).unwrap().is_empty()
        && store.recent_prompt_versions(100).unwrap().is_empty()
}

/// 시크릿 칸(D-75): 받아쓰기는 하되 기록 DB 에 남기지 않는다. 정리(LLM)와 선택 텍스트 맥락까지 간 발화도 발화 행과
/// 프롬프트 버전 행을 남기지 않는다.
#[tokio::test(flavor = "multi_thread")]
async fn record_history_off_leaves_no_row() {
    let server = MockServer::start().await;
    mount_stt(&server, "비밀 메모를 정리해서 다시 써 줘 내일 회의 전에").await;
    mount_llm(
        &server,
        "비밀 메모를 정리해서 다시 써 줘. 내일 회의 전에.",
        Duration::ZERO,
    )
    .await;
    let opened = ready(&server).await;
    let mut req = request(Some("messenger"));
    req.record_history = false;
    req.selection = Some(SensitiveText::new("시크릿 칸의 선택".into()));
    let (session, _) = start(&opened, req).await;
    feed_all(&session, &one_phrase(), 16_000);
    let outcome = session.finish().await.unwrap();
    assert_eq!(outcome.status, DictationStatus::Insert);
    assert_eq!(outcome.llm_provider.as_deref(), Some("local"));
    assert!(!outcome.recorded);
    assert!(row(&opened, &outcome.utterance_id).is_none());
    assert!(history_is_empty(&opened));
    assert!(
        !opened
            .core
            .report_insert(outcome.utterance_id, InsertResult::Inserted)
            .await
            .unwrap()
    );
}

/// 시크릿 칸에서 녹음 중에 취소해도 `cancelled` 행을 남기지 않는다.
#[tokio::test(flavor = "multi_thread")]
async fn record_history_off_cancel_while_recording_leaves_no_row() {
    let server = MockServer::start().await;
    mount_stt(&server, "버린 비밀").await;
    let opened = ready(&server).await;
    let mut req = request(None);
    req.record_history = false;
    let (session, _) = start(&opened, req).await;
    session.feed(pcm16(&tone_at(RATE, 600)), 16_000).unwrap();
    session.cancel();
    // 취소한 발화의 처리는 백그라운드에서 몇 ms 안에 끝난다(기록을 켠 같은 길은 `wait_row` 가 곧 행을 본다). 0.5초 동안
    // 행이 생기지 않는지 본다.
    for _ in 0..50 {
        assert!(row(&opened, &session.utterance_id()).is_none());
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(history_is_empty(&opened));
}

/// 프롬프트 버전의 `source` 는 사용자 층(프로필 지시문 등)이 있으면 `user_edit`, 없으면 `app_update` 다. 기본 프로필
/// 가운데 `ai_coding` 만 지시문이 있다.
#[tokio::test(flavor = "multi_thread")]
async fn the_prompt_version_source_follows_the_user_layer() {
    let server = MockServer::start().await;
    mount_stt(&server, "이 함수에 테스트를 더해 주고 이름도 바꿔 줘").await;
    mount_llm(
        &server,
        "이 함수에 테스트를 더해 주고 이름도 바꿔 줘.",
        Duration::ZERO,
    )
    .await;
    let opened = ready(&server).await;
    for (profile, expected) in [
        ("ai_coding", talkloft_store::PromptVersionSource::UserEdit),
        ("messenger", talkloft_store::PromptVersionSource::AppUpdate),
    ] {
        let (session, _) = start(&opened, request(Some(profile))).await;
        feed_all(&session, &one_phrase(), 16_000);
        let outcome = session.finish().await.unwrap();
        let id = row(&opened, &outcome.utterance_id)
            .unwrap()
            .fields
            .prompt_version_id
            .expect("cleaned");
        let version = opened
            .core
            .host()
            .store()
            .lock()
            .unwrap()
            .get_prompt_version(&id)
            .unwrap()
            .unwrap();
        assert_eq!(version.source, expected, "{profile}");
    }
}

/// 릴레이를 통합 처리(`pipeline.mode: integrated`)로만 설정하고 원격 STT 가 없으면 아직 `no_stt` 다 — 세션이 쓸 릴레이
/// 클라이언트(`PipelineProvider` 구현)가 없어 시작해도 그 발화는 반드시 실패하기 때문이다(판단 기록 「리뷰 반영」). 릴레이를
/// 게이트웨이(`openai_compatible` 제공자)로 쓰면 보통 원격 STT 라 받아쓴다(`ready` 의 구성이 그 꼴이다). D-74 의 릴레이
/// 클라이언트가 들어오면 이 시험을 「시작된다」로 뒤집는다.
#[tokio::test(flavor = "multi_thread")]
async fn an_integrated_relay_alone_starts_and_fails_with_the_relay_outcome() {
    // 원격 STT 없이 통합 처리 릴레이만 있는 기기(D-74 작업 F 가 D-72 C 의 `no_stt` 를 뒤집음). 릴레이에 닿지 않으면 폴백할
    // 기기 체인이 없어 그 발화는 실패이고, 결과가 그 까닭(`relay_outcome`)을 싣는다.
    let opened = open().await;
    write(&opened, "vad.backend", json!("earshot"));
    opened
        .core
        .connect_relay(
            RELAY_ID.into(),
            SensitiveText::new(format!(
                "talkloft-relay:1:AbCdEfGh_ijklmnop-0123456789:{}",
                closed_url().await
            )),
        )
        .await
        .unwrap();
    write(&opened, "pipeline.mode", json!("integrated"));
    let (session, _) = start(&opened, request(None)).await;
    feed_all(&session, &one_phrase(), 16_000);
    let outcome = session.finish().await.unwrap();
    assert_eq!(outcome.status, DictationStatus::Failed);
    assert_eq!(outcome.stt_failure.as_deref(), Some("fallback_no_provider"));
    assert_eq!(
        outcome.relay_outcome.as_deref(),
        Some("fallback_unavailable")
    );
    let fields = row(&opened, &outcome.utterance_id).unwrap().fields;
    let params: Value = serde_json::from_str(fields.stt_params_json.as_deref().unwrap()).unwrap();
    assert_eq!(params["pipeline"]["outcome"], json!("fallback_unavailable"));
    // 통합 처리가 아니면(방식 steps) 지금처럼 막는다.
    write(&opened, "pipeline.mode", json!("steps"));
    assert_eq!(start_err(&opened, request(None)).await, not_ready("no_stt"));
}

/// 루프백에 띄운 실제 릴레이(가짜 업스트림)로 받아쓰기 세션이 끝까지 돈다: 연결 URI 로 연결 → 통합 처리 켜기 → 녹음 →
/// 릴레이가 전사·치환·정리 → 결과·기록. 기기 STT·LLM 은 부르지 않는다(설정에 없다).
#[tokio::test(flavor = "multi_thread")]
async fn an_integrated_dictation_runs_end_to_end_through_a_loopback_relay() {
    let upstream = crate::relay_tests::upstream(FakeUpstream {
        stt_text: format!("오늘 회의에서 정한 배포 일정을 팀 채널에 공유해 주세요 {SECRET_CANARY}"),
        llm_text: format!(
            "오늘 회의에서 정한 배포 일정을 팀 채널에 공유해 주세요. {SECRET_CANARY}"
        ),
        // 준비 운전이 녹음 동안 이어지게 해 「모델을 올리는 중」을 본다.
        warm_delay: Duration::from_millis(800),
    })
    .await;
    let relay = RunningRelay::start(&upstream.uri()).await;
    let opened = open().await;
    write(&opened, "vad.backend", json!("earshot"));
    opened
        .core
        .connect_relay(RELAY_ID.into(), SensitiveText::new(relay.uri()))
        .await
        .unwrap();
    write(&opened, "pipeline.mode", json!("integrated"));
    let (session, events) = start(&opened, request(None)).await;
    feed_all(&session, &one_phrase(), 16_000);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let outcome = session.finish().await.unwrap();
    assert_eq!(outcome.status, DictationStatus::Insert);
    assert_eq!(outcome.relay_outcome.as_deref(), Some("ok"));
    let text = outcome.text.as_ref().unwrap().expose();
    assert_eq!(
        text,
        format!("오늘 회의에서 정한 배포 일정을 팀 채널에 공유해 주세요. {SECRET_CANARY}")
    );
    assert!(!format!("{outcome:?}").contains(SECRET_CANARY));
    assert_eq!(*events.chunks.lock().unwrap().last().unwrap(), 1);
    let states = events.states.lock().unwrap().clone();
    assert_eq!(states.first(), Some(&SessionState::Listening));
    let warming = states.iter().position(|s| *s == SessionState::Warming);
    let warming = warming.unwrap_or_else(|| panic!("no warming state: {states:?}"));
    assert!(
        states[warming + 1..]
            .iter()
            .any(|s| *s != SessionState::Warming),
        "warming is turned back off: {states:?}"
    );
    // 릴레이가 정리했으므로 기기 정리(`CLEANING`)는 없다.
    assert!(!states.contains(&SessionState::Cleaning), "{states:?}");

    let fields = row(&opened, &outcome.utterance_id).unwrap().fields;
    assert_eq!(fields.llm_provider.as_deref(), Some("gpu-llm"));
    let params: Value = serde_json::from_str(fields.stt_params_json.as_deref().unwrap()).unwrap();
    assert_eq!(params["pipeline"]["relay"], json!("home"));
    assert_eq!(params["pipeline"]["outcome"], json!("ok"));
    // 기록의 프롬프트 판은 기기가 같은 묶음으로 조립한 것이고, 릴레이가 돌려준 판과 같다.
    let relay_prompt = params["pipeline"]["prompt_version_id"].as_str().unwrap();
    assert_eq!(
        fields
            .prompt_version_id
            .as_ref()
            .map(ToString::to_string)
            .as_deref(),
        Some(relay_prompt)
    );
    assert!(
        opened
            .core
            .report_insert(outcome.utterance_id.clone(), InsertResult::Inserted)
            .await
            .unwrap()
    );
    relay.shut_down().await;
}

/// 릴레이에 닿지 않으면 그 발화를 기기의 원격 STT·정리로 처음부터 한다(D-74 「폴백」).
#[tokio::test(flavor = "multi_thread")]
async fn an_unreachable_relay_falls_back_to_the_remote_steps() {
    let server = MockServer::start().await;
    mount_stt(
        &server,
        "릴레이 대신 기기에서 단계별로 다시 처리한 받아쓰기",
    )
    .await;
    mount_llm(
        &server,
        "릴레이 대신 기기에서 단계별로 다시 처리한 받아쓰기.",
        Duration::ZERO,
    )
    .await;
    let opened = ready(&server).await;
    opened
        .core
        .connect_relay(
            RELAY_ID.into(),
            SensitiveText::new(format!(
                "talkloft-relay:1:AbCdEfGh_ijklmnop-0123456789:{}",
                closed_url().await
            )),
        )
        .await
        .unwrap();
    write(&opened, "pipeline.mode", json!("integrated"));
    let (session, events) = start(&opened, request(None)).await;
    feed_all(&session, &one_phrase(), 16_000);
    let outcome = session.finish().await.unwrap();
    assert_eq!(outcome.status, DictationStatus::Insert);
    assert_eq!(
        outcome.text.as_ref().unwrap().expose(),
        "릴레이 대신 기기에서 단계별로 다시 처리한 받아쓰기."
    );
    assert_eq!(
        outcome.relay_outcome.as_deref(),
        Some("fallback_unavailable")
    );
    assert_eq!(outcome.llm_provider.as_deref(), Some("local"));
    assert!(
        events
            .states
            .lock()
            .unwrap()
            .contains(&SessionState::Cleaning)
    );
    // 단계별 발화는 relay_outcome 이 없다.
    write(&opened, "pipeline.mode", json!("steps"));
    let (session, _) = start(&opened, request(None)).await;
    feed_all(&session, &one_phrase(), 16_000);
    assert_eq!(session.finish().await.unwrap().relay_outcome, None);
}

/// 48 kHz 로 넣어도 Rust 가 16 kHz 로 바꿔 같은 처리를 한다.
#[tokio::test(flavor = "multi_thread")]
async fn pcm_at_48_khz_is_resampled() {
    let server = MockServer::start().await;
    mount_stt(&server, "사십팔 킬로헤르츠").await;
    let opened = ready(&server).await;
    let (session, events) = start(&opened, request(None)).await;
    let pcm = [
        vec![0.0; 48 * 300],
        tone_at(48_000, 1200),
        vec![0.0; 48 * 800],
    ]
    .concat();
    feed_all(&session, &pcm, 48_000);
    let outcome = session.finish().await.unwrap();
    assert_eq!(outcome.status, DictationStatus::Insert);
    assert_eq!(*events.chunks.lock().unwrap(), [1]);
    let fields = row(&opened, &outcome.utterance_id).unwrap().fields;
    // 녹음 길이는 16 kHz 로 잰다: 약 2.3 초.
    let audio_ms = fields.audio_ms.unwrap();
    assert!((1500..=2400).contains(&audio_ms), "{audio_ms}");
}

#[tokio::test(flavor = "multi_thread")]
async fn bad_pcm_is_refused_and_pcm_after_finish_is_dropped() {
    let server = MockServer::start().await;
    mount_stt(&server, "끝").await;
    let opened = ready(&server).await;
    let (session, _) = start(&opened, request(None)).await;
    assert_eq!(
        session.feed(vec![0, 0, 0], 16_000).unwrap_err(),
        TalkloftError::internal("pcm_odd_bytes")
    );
    assert_eq!(
        session.feed(vec![0, 0], 4_000).unwrap_err(),
        TalkloftError::internal("sample_rate")
    );
    session.feed(pcm16(&silence(100)), 16_000).unwrap();
    assert_eq!(
        session.feed(pcm16(&silence(100)), 44_100).unwrap_err(),
        TalkloftError::internal("sample_rate_changed")
    );
    feed_all(&session, &one_phrase(), 16_000);
    session.finish().await.unwrap();
    // 끝난 뒤 온 PCM 은 버린다(Kotlin 의 녹음 스레드가 늦게 한 번 더 넣을 수 있다).
    session.feed(pcm16(&silence(100)), 16_000).unwrap();
}

/// 무음뿐이면 조각이 없고 결과는 `Empty` 다(입력하지 않는다).
#[tokio::test(flavor = "multi_thread")]
async fn silence_only_is_empty() {
    let server = MockServer::start().await;
    mount_stt(&server, "들리면 안 됨").await;
    let opened = ready(&server).await;
    let (session, events) = start(&opened, request(None)).await;
    feed_all(&session, &silence(1500), 16_000);
    let outcome = session.finish().await.unwrap();
    assert_eq!(outcome.status, DictationStatus::Empty);
    assert!(outcome.text.is_none());
    assert!(events.chunks.lock().unwrap().is_empty());
    assert_eq!(
        row(&opened, &outcome.utterance_id).unwrap().fields.status,
        UtteranceStatus::Empty
    );
}

/// 원격 STT 가 실패하면 이 기기로 폴백하지 않고 그 발화는 실패다(D-72). 까닭은 코드로 온다.
#[tokio::test(flavor = "multi_thread")]
async fn a_failing_remote_stt_fails_the_utterance_with_its_reason() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/audio/transcriptions"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    let opened = ready(&server).await;
    let (session, events) = start(&opened, request(None)).await;
    feed_all(&session, &one_phrase(), 16_000);
    let outcome = session.finish().await.unwrap();
    assert_eq!(outcome.status, DictationStatus::Failed);
    assert!(outcome.text.is_none());
    assert_eq!(outcome.stt_failure.as_deref(), Some("fallback_unavailable"));
    assert!(events.chunks.lock().unwrap().is_empty());
    assert_eq!(
        row(&opened, &outcome.utterance_id).unwrap().fields.status,
        UtteranceStatus::Failed
    );
}

// --- 취소 ------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn cancel_while_recording_drops_the_audio_and_records_a_cancelled_utterance() {
    let server = MockServer::start().await;
    mount_stt(&server, "버린 말").await;
    let opened = ready(&server).await;
    let (session, _) = start(&opened, request(None)).await;
    // 조각이 끝나기 전(쉼 전)에 취소한다.
    session.feed(pcm16(&tone_at(RATE, 600)), 16_000).unwrap();
    session.cancel();
    assert_eq!(
        session.finish().await.unwrap_err(),
        TalkloftError::Cancelled
    );
    // 취소하고 곧 다시 누르면 시작된다 — 앞 발화의 `cancelled` 기록이 아직 끝나지 않았어도.
    let (next, _) = start(&opened, request(None)).await;
    next.cancel();
    let recorded = wait_row(&opened, &session.utterance_id()).await;
    assert_eq!(recorded.fields.status, UtteranceStatus::Cancelled);
    // 전사 요청은 없다(정리 체인 맨 앞 자체 서버의 준비 운전 요청은 녹음을 시작할 때 이미 나갔다, D-54).
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.url.path() != "/v1/audio/transcriptions")
    );
}

/// 정리 요청이 걸려 있는 동안 취소하면 그 요청을 끊고 `finish` 가 곧 `Cancelled` 결과를 낸다(D-72 「확인할 것」의 첫 줄).
#[tokio::test(flavor = "multi_thread")]
async fn cancel_while_cleaning_cuts_the_llm_request() {
    let server = MockServer::start().await;
    mount_stt(&server, "정리가 오래 걸리는 꽤 긴 문장을 받아쓴다").await;
    mount_llm(&server, "안 와야 한다", Duration::from_secs(30)).await;
    let opened = ready(&server).await;
    write(&opened, "llm.timeout_ms", json!(60_000));
    write(&opened, "llm.budget_ms", json!(60_000));
    let (session, events) = start(&opened, request(None)).await;
    feed_all(&session, &one_phrase(), 16_000);
    let finishing = {
        let session = Arc::clone(&session);
        tokio::spawn(async move { session.finish().await })
    };
    // 정리 중이 될 때까지 기다린 뒤 취소한다.
    for _ in 0..500 {
        if events
            .states
            .lock()
            .unwrap()
            .contains(&SessionState::Cleaning)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let cancelled_at = std::time::Instant::now();
    session.cancel();
    let outcome = tokio::time::timeout(Duration::from_secs(5), finishing)
        .await
        .expect("finish returns soon after cancel")
        .unwrap()
        .unwrap();
    assert!(cancelled_at.elapsed() < Duration::from_secs(5));
    assert_eq!(outcome.status, DictationStatus::Cancelled);
    assert!(outcome.text.is_none());
    assert_eq!(
        row(&opened, &outcome.utterance_id).unwrap().fields.status,
        UtteranceStatus::Cancelled
    );
}

/// Kotlin 쪽 콜백이 예외를 던져도 받아쓰기는 끝까지 간다.
#[tokio::test(flavor = "multi_thread")]
async fn a_throwing_listener_does_not_stop_the_dictation() {
    let server = MockServer::start().await;
    mount_stt(&server, "콜백이 실패해도").await;
    let opened = ready(&server).await;
    let session = opened
        .core
        .start_dictation(request(None), Box::new(FailingListener))
        .await
        .unwrap();
    feed_all(&session, &one_phrase(), 16_000);
    let outcome = session.finish().await.unwrap();
    assert_eq!(outcome.status, DictationStatus::Insert);
}

// --- 선택 텍스트·내용 보호 --------------------------------------------------------

/// 선택 텍스트는 맥락 방식으로만 쓴다: 정리 프롬프트에 들어가고 기록에는 길이·해시와 출처가 남는다. 결과 레코드의
/// `Debug`(Kotlin `toString` 의 자리)에는 받아쓴 글도 선택 텍스트도 나오지 않는다.
#[tokio::test(flavor = "multi_thread")]
async fn a_selection_is_used_as_context_and_content_stays_out_of_debug() {
    let server = MockServer::start().await;
    mount_stt(
        &server,
        &format!("{SECRET_CANARY} 이 부분을 조금 더 다듬어 줘"),
    )
    .await;
    mount_llm(
        &server,
        &format!("{SECRET_CANARY} 이 부분을 조금 더 다듬어 줘."),
        Duration::ZERO,
    )
    .await;
    let opened = ready(&server).await;
    let mut req = request(Some("messenger"));
    req.selection = Some(SensitiveText::new("선택-CANARY 원래 문단".into()));
    let (session, _) = start(&opened, req).await;
    feed_all(&session, &one_phrase(), 16_000);
    let outcome = session.finish().await.unwrap();

    let llm_body = server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        // 녹음을 시작할 때 나간 준비 운전 요청(D-54)이 아니라 받아쓴 글을 실은 정리 요청.
        .find(|r| String::from_utf8_lossy(&r.body).contains(SECRET_CANARY))
        .expect("cleaning request");
    assert!(String::from_utf8_lossy(&llm_body.body).contains("선택-CANARY 원래 문단"));

    let fields = row(&opened, &outcome.utterance_id).unwrap().fields;
    assert_eq!(fields.mode, Some(UtteranceMode::DictateWithContext));
    assert_eq!(fields.selected_text_len, Some(15));
    assert!(fields.selected_text_hash.is_some());
    assert_eq!(fields.selection_editable, Some(true));

    let debug = format!("{outcome:?}");
    assert!(!debug.contains(SECRET_CANARY), "{debug}");
    assert!(!debug.contains("선택-CANARY"), "{debug}");
}

/// 프로필이 선택 텍스트를 끄면 넘겨도 쓰지 않는다.
#[tokio::test(flavor = "multi_thread")]
async fn a_profile_with_selected_text_off_ignores_the_selection() {
    let server = MockServer::start().await;
    mount_stt(&server, "선택은 무시하고 이 문장만 정리해 줘").await;
    mount_llm(
        &server,
        "선택은 무시하고 이 문장만 정리해 줘.",
        Duration::ZERO,
    )
    .await;
    let opened = ready(&server).await;
    opened
        .core
        .set_profile_key(
            "messenger".into(),
            "context.selected_text".into(),
            SettingValue::Bool { value: false },
        )
        .await
        .unwrap();
    let mut req = request(Some("messenger"));
    req.selection = Some(SensitiveText::new("쓰면-안-되는-선택".into()));
    let (session, _) = start(&opened, req).await;
    feed_all(&session, &one_phrase(), 16_000);
    let outcome = session.finish().await.unwrap();
    let fields = row(&opened, &outcome.utterance_id).unwrap().fields;
    assert_eq!(fields.mode, Some(UtteranceMode::Dictate));
    assert_eq!(fields.selected_text_len, None);
    for r in server.received_requests().await.unwrap() {
        assert!(!String::from_utf8_lossy(&r.body).contains("쓰면-안-되는-선택"));
    }
}

// --- 결정적 단계 동등(D-72 「결과가 같은지 보는 방법」 첫 줄) ----------------------

struct FixedStt(String);

#[async_trait]
impl SttProvider for FixedStt {
    fn id(&self) -> &str {
        "home"
    }

    fn capabilities(&self) -> SttCapabilities {
        SttCapabilities {
            vocabulary: true,
            context_prompt: true,
            audio_leaves_device: true,
        }
    }

    async fn transcribe(&self, _: SttRequest, _: CancelToken) -> Result<SttResult, ProviderError> {
        Ok(SttResult {
            text: Sensitive::new(self.0.clone()),
            language: None,
            elapsed: Duration::from_millis(1),
            model: "whisper-test".into(),
            revision: None,
            quant: None,
            sha256_prefix: None,
            device: None,
            vocabulary_echo_removed: false,
        })
    }
}

struct FixedLlm(String);

#[async_trait]
impl LlmProvider for FixedLlm {
    fn id(&self) -> &str {
        "local"
    }

    fn capabilities(&self) -> LlmCapabilities {
        LlmCapabilities::default()
    }

    fn request_params(&self, _: &LlmRequest) -> Option<Value> {
        None
    }

    async fn complete(&self, _: LlmRequest, _: CancelToken) -> Result<LlmResult, ProviderError> {
        Ok(LlmResult {
            text: Sensitive::new(self.0.clone()),
            model: "gemma-test".into(),
            input_tokens: None,
            output_tokens: None,
            elapsed: Duration::from_millis(1),
        })
    }
}

/// 조각 하나를 내고 끝나는 오디오.
struct OneChunk(Mutex<Option<AudioChunk>>);

#[async_trait]
impl AudioSource for OneChunk {
    fn input_device(&self) -> Option<String> {
        None
    }

    async fn next_chunk(&self) -> Result<Option<AudioChunk>, AudioError> {
        Ok(self.0.lock().unwrap().take())
    }

    fn stop(&self) {}
}

/// 결정적 단계의 결과(모델 이름처럼 가짜마다 다른 칸은 뺀다).
#[derive(Debug, PartialEq, Eq)]
struct Deterministic {
    replaced: Option<String>,
    final_text: Option<String>,
    prompt_version: Option<String>,
    llm_provider: Option<String>,
    llm_skipped_reason: Option<String>,
    guard: Option<Value>,
}

fn deterministic(fields: &talkloft_store::UtteranceFields) -> Deterministic {
    Deterministic {
        replaced: fields.replaced_text.as_ref().map(|t| t.expose().to_owned()),
        final_text: fields.final_text.as_ref().map(|t| t.expose().to_owned()),
        prompt_version: fields.prompt_version_id.as_ref().map(ToString::to_string),
        llm_provider: fields.llm_provider.clone(),
        llm_skipped_reason: fields.llm_skipped_reason.clone(),
        guard: fields
            .guard_json
            .as_ref()
            .map(|g| serde_json::from_str(g.expose()).unwrap()),
    }
}

/// core 를 직접 불러 같은 단계를 돈다: 가짜 STT 가 `verbatim` 을 주고 → 사전 치환 → 프롬프트 조립 → 가짜 LLM 이
/// `expected` 를 주고 → 출력 검사. 구성은 ffi 가 쓰는 것(코어의 설정)과 같다.
async fn core_direct(
    opened: &Opened,
    profile: Option<&Profile>,
    verbatim: &str,
    expected: &str,
) -> Deterministic {
    let assembly = opened.core.host().assembly();
    let chunk = AudioChunk::from(talkloft_audio::SpeechChunk {
        index: 0,
        pcm: Arc::from(tone_at(RATE, 1200)),
        start_ms: 0,
        boundary: talkloft_audio::ChunkBoundary::Stop,
        weak: None,
    });
    let stt: Arc<dyn SttProvider> = Arc::new(FixedStt(verbatim.to_owned()));
    let session = RecordingSession::start(
        Arc::new(OneChunk(Mutex::new(Some(chunk)))),
        Arc::new(assembly.stt_chain([stt])),
        assembly.stt_settings(profile),
    );
    let output = session.finish().await;
    let mut trace = Trace::from_session(
        output,
        &assembly.replacer(profile),
        TraceContext {
            app_id: None,
            profile_id: profile.map(|p| p.id.clone()),
            mode: Some(UtteranceMode::Dictate),
        },
    );
    let llm = &assembly.config().config.llm;
    let chain = LlmChain::new(
        vec![ChainEntry::new(
            Arc::new(FixedLlm(expected.to_owned())) as Arc<dyn LlmProvider>,
            Some(Duration::from_millis(u64::from(llm.timeout_ms))),
        )],
        Duration::from_millis(u64::from(llm.budget_ms)),
    );
    let defaults = profile_defaults();
    let p = profile.unwrap_or(&defaults);
    let prompts = &assembly.config().prompts;
    let cleaner = assembly.cleaner(p, prompt_source(p, prompts));
    trace.run_llm(&chain, &cleaner, &CancelToken::new()).await;
    let status = match trace.outcome() {
        Outcome::Insert(_) => UtteranceStatus::InsertUnconfirmed,
        Outcome::Empty => UtteranceStatus::Empty,
        Outcome::Failed => UtteranceStatus::Failed,
        Outcome::Cancelled => UtteranceStatus::Cancelled,
    };
    deterministic(
        &trace
            .to_new_utterance(opened.core.host().device_id(), status)
            .fields,
    )
}

/// 합성 시험 픽스처(`eval/fixtures/synthetic-manifest.yaml`, 매니페스트 형식, D-83)의 모든 발화를 ffi 겉면(가짜 서버를
/// 거친 원격 STT·LLM)과 core 직접 호출로 돌려 사전 치환·프롬프트 버전(내용 주소)·출력 검사 판정·최종 글이 모두 같은지
/// 본다. 발화마다 그 프로필로 받아쓴다. 개인 평가 매니페스트는 저장소에 없어 시험이 읽지 않는다.
#[tokio::test(flavor = "multi_thread")]
async fn manifest_items_give_the_same_deterministic_result_through_ffi_and_core() {
    let manifest_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../eval/fixtures/synthetic-manifest.yaml");
    let manifest = talkloft_eval::Manifest::load(&manifest_path).unwrap();
    let server = MockServer::start().await;
    let opened = ready(&server).await;
    // 픽스처의 `verbatim` 은 영어 용어를 이미 영어 철자로 적어 기본 규칙이 거의 걸리지 않는다. 사전 치환 단계도
    // 비교하도록 픽스처에 걸리는 규칙 하나를 더한다(두 길이 같은 사전을 쓴다).
    opened
        .core
        .put_replacement(ReplacementInput {
            pattern: "줘".into(),
            to: "주세요".into(),
            regex: false,
            particles: false,
        })
        .await
        .unwrap();
    let mut compared = 0;
    let mut cleaned = 0;
    let mut replaced = 0;
    for item in &manifest.items {
        let (Some(verbatim), Some(expected)) = (&item.verbatim, &item.expected) else {
            continue;
        };
        server.reset().await;
        mount_stt(&server, verbatim.expose()).await;
        mount_llm(&server, expected.expose(), Duration::ZERO).await;

        let (session, events) = start(&opened, request(Some(&item.profile))).await;
        feed_all(&session, &one_phrase(), 16_000);
        let outcome = session.finish().await.unwrap();
        assert_eq!(*events.chunks.lock().unwrap(), [1], "{}", item.id);
        assert_eq!(outcome.profile_id.as_deref(), Some(item.profile.as_str()));
        let through_ffi = deterministic(&row(&opened, &outcome.utterance_id).unwrap().fields);
        assert_eq!(
            outcome.text.as_ref().map(|t| t.expose()),
            through_ffi.final_text,
            "{}",
            item.id
        );

        let assembly = opened.core.host().assembly();
        let profile = assembly
            .config()
            .profiles
            .profiles
            .iter()
            .find(|p| p.id == item.profile);
        assert!(profile.is_some(), "{} 의 프로필", item.id);
        let direct = core_direct(&opened, profile, verbatim.expose(), expected.expose()).await;
        assert_eq!(through_ffi, direct, "{}", item.id);
        compared += 1;
        cleaned += usize::from(direct.llm_provider.is_some());
        replaced += usize::from(direct.replaced.as_deref() != Some(verbatim.expose()));
    }
    // 픽스처의 모든 발화를 견줬고, 정리(LLM)를 거친 발화와 건너뛴 발화(4단어 이하), 치환이 걸린 발화가 모두 있어야
    // 각 단계를 비교한 것이다.
    assert_eq!(compared, manifest.items.len(), "정답 없는 항목이 있다");
    assert!(compared >= 10, "compared {compared}");
    assert!(cleaned >= 8 && cleaned < compared, "cleaned {cleaned}");
    assert!(replaced >= 3, "replaced {replaced}");
}

// --- 조각 경계 동등 --------------------------------------------------------------

/// `ChunkSegmenter` 에 녹음 전체를 바로 넣은 조각 경계(시작·끝 ms).
fn direct_boundaries(config: &VadConfig, resources: &VadResources, pcm: &[f32]) -> Vec<(u64, u64)> {
    let mut seg = ChunkSegmenter::from_config(config, resources).unwrap();
    let mut out = Vec::new();
    let mut emit = |c: talkloft_audio::SpeechChunk| {
        if c.weak.is_none() {
            out.push((c.start_ms, c.start_ms + c.duration_ms()));
        }
    };
    for piece in pcm.chunks(480) {
        seg.push(piece, &mut emit);
    }
    seg.finish(&mut emit);
    out
}

/// 기록의 `chunks_json` 에서 조각 경계를 읽는다.
fn recorded_boundaries(fields: &talkloft_store::UtteranceFields) -> Vec<(u64, u64)> {
    let chunks: Value =
        serde_json::from_str(fields.chunks_json.as_ref().unwrap().expose()).unwrap();
    chunks
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["start_ms"].as_u64().unwrap(),
                c["end_ms"].as_u64().unwrap(),
            )
        })
        .collect()
}

async fn ffi_boundaries(opened: &Opened, pcm: &[f32]) -> Vec<(u64, u64)> {
    let (session, _) = start(opened, request(None)).await;
    feed_all(&session, pcm, 16_000);
    let outcome = session.finish().await.unwrap();
    recorded_boundaries(&row(opened, &outcome.utterance_id).unwrap().fields)
}

/// 같은 16 kHz PCM 을 `feed` 로 넣은 조각 경계가 조각 나누기를 바로 부른 것과 같다(Earshot, 합성 신호).
#[tokio::test(flavor = "multi_thread")]
async fn feeding_gives_the_same_chunk_boundaries_as_the_segmenter() {
    let server = MockServer::start().await;
    mount_stt(&server, "조각").await;
    let opened = ready(&server).await;
    let pcm = two_phrases_and_a_tail();
    let config = VadConfig {
        backend: VadBackend::Earshot,
        ..VadConfig::default()
    };
    let direct = direct_boundaries(&config, &VadResources::default(), &pcm);
    assert_eq!(direct.len(), 3, "{direct:?}");
    assert_eq!(ffi_boundaries(&opened, &pcm).await, direct);
}

/// Silero(데스크톱 기본, D-72 사용자 결정 2)와 실제 말소리로 같은 것을 본다. 평가 오디오가 아닌 공개 음성 파일을 쓴다.
///
/// ```sh
/// scripts/fetch-silero-vad.sh --dest /tmp/silero_vad_v4.onnx
/// # 문장 사이 1초 쉼([[slnc]])이 있어야 조각이 여럿이 된다. `say -o` 는 파일에만 쓰고 스피커로 틀지 않는다.
/// say -o /tmp/speech.aiff "The quick brown fox jumps over the lazy dog. [[slnc 1000]] Pack my box with five dozen liquor jugs. [[slnc 1000]] How vexingly quick daft zebras jump."
/// afconvert -f WAVE -d LEI16@16000 -c 1 /tmp/speech.aiff /tmp/speech.wav
/// TALKLOFT_SILERO_MODEL=/tmp/silero_vad_v4.onnx TALKLOFT_SPEECH_WAV=/tmp/speech.wav \
///   cargo test -p talkloft-ffi -- --ignored silero
/// ```
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TALKLOFT_SILERO_MODEL and TALKLOFT_SPEECH_WAV"]
async fn silero_feeding_gives_the_same_chunk_boundaries_on_speech() {
    let model = std::env::var("TALKLOFT_SILERO_MODEL").expect("TALKLOFT_SILERO_MODEL");
    let wav = std::env::var("TALKLOFT_SPEECH_WAV").expect("TALKLOFT_SPEECH_WAV");
    let speech = talkloft_eval::read_wav(std::path::Path::new(&wav)).unwrap();
    let pcm = [silence(300), speech.pcm.to_vec(), silence(800)].concat();
    let server = MockServer::start().await;
    mount_stt(&server, "speech").await;
    let opened = ready(&server).await;
    write(&opened, "vad.backend", json!("silero"));
    opened.core.set_vad_model(Some(model.clone()));
    let resources = VadResources {
        silero_model: Some(model.into()),
    };
    let direct = direct_boundaries(&VadConfig::default(), &resources, &pcm);
    assert!(direct.len() >= 2, "{direct:?}");
    let fed = ffi_boundaries(&opened, &pcm).await;
    eprintln!("silero chunks: {fed:?}");
    assert_eq!(fed, direct);
}

// --- 프로필과 입력 (D-75 작업 B) -------------------------------------------------

fn write_profile(opened: &Opened, id: &str, path: &str, value: Value) {
    opened
        .core
        .host()
        .write_settings(Edit::Screen(Change::SetProfileKey {
            id: id.into(),
            path: KeyPath::parse(path),
            value,
        }))
        .unwrap();
}

/// 키보드 칩이 녹음 전에 보이는 프로필은 받아쓰기가 고르는 것과 같은 규칙이다: 칩 → `match.android_package`(대소문자를
/// 가림) → `default`. 기본 프로필에 Android 패키지가 들어 있다(D-75 「기본 프로필」).
#[tokio::test(flavor = "multi_thread")]
async fn the_chip_shows_the_profile_the_package_picks() {
    let opened = open().await;
    let choose = |package: Option<&str>, chip: Option<&str>| {
        opened
            .core
            .choose_profile(package.map(str::to_owned), chip.map(str::to_owned))
            .map(|c| (c.profile_id, c.source))
    };
    let pick = |id: &str, source| Some((id.to_owned(), source));
    assert_eq!(
        choose(Some("com.kakao.talk"), None),
        pick("messenger", ProfileChoiceSource::AppMatch)
    );
    assert_eq!(
        choose(Some("com.google.android.gm"), None),
        pick("document", ProfileChoiceSource::AppMatch)
    );
    assert_eq!(
        choose(Some("com.KAKAO.talk"), None),
        pick("messenger", ProfileChoiceSource::Default)
    );
    assert_eq!(
        choose(Some("com.kakao.talk"), Some("document")),
        pick("document", ProfileChoiceSource::Chip)
    );
    // 없는 칩은 앱 매칭으로 넘어간다.
    assert_eq!(
        choose(Some("com.google.android.gm"), Some("gone")),
        pick("document", ProfileChoiceSource::AppMatch)
    );
}

/// 받아쓰기도 패키지로 프로필을 고르고, 결과에 그 프로필의 `output.mode`·`press_enter` 를 싣는다(D-75 「입력」).
#[tokio::test(flavor = "multi_thread")]
async fn the_outcome_carries_the_matched_profile_and_its_output_settings() {
    let server = MockServer::start().await;
    mount_stt(&server, "회의 끝나고 다시 연락할게").await;
    mount_llm(&server, "회의 끝나고 다시 연락할게.", Duration::ZERO).await;
    let opened = ready(&server).await;
    write_profile(&opened, "document", "output.press_enter", json!(true));
    write_profile(&opened, "document", "output.mode", json!("preview"));

    let mut req = request(None);
    req.app_package = Some("com.google.android.gm".into());
    let (session, _) = start(&opened, req).await;
    feed_all(&session, &one_phrase(), 16_000);
    let outcome = session.finish().await.unwrap();
    assert_eq!(outcome.profile_id.as_deref(), Some("document"));
    assert_eq!(outcome.insert_mode, InsertMode::Preview);
    assert!(outcome.press_enter);

    let mut req = request(None);
    req.app_package = Some("com.kakao.talk".into());
    let (session, _) = start(&opened, req).await;
    feed_all(&session, &one_phrase(), 16_000);
    let outcome = session.finish().await.unwrap();
    assert_eq!(outcome.profile_id.as_deref(), Some("messenger"));
    assert_eq!(outcome.insert_mode, InsertMode::Auto);
    assert!(!outcome.press_enter);
}

/// 제외 앱(Android 기본값의 비밀번호 관리자)에서는 넘긴 선택 텍스트를 쓰지 않는다. 받아쓰기는 막지 않는다(D-75 「제외 앱」).
#[tokio::test(flavor = "multi_thread")]
async fn an_excluded_package_ignores_the_selection() {
    let server = MockServer::start().await;
    mount_stt(&server, "메모에 적어 둔 것을 정리해 줘").await;
    mount_llm(&server, "메모에 적어 둔 것을 정리해 줘.", Duration::ZERO).await;
    let opened = ready(&server).await;
    for (package, mode) in [
        ("com.x8bit.bitwarden", UtteranceMode::Dictate),
        ("com.example.notes", UtteranceMode::DictateWithContext),
    ] {
        let mut req = request(None);
        req.app_package = Some(package.into());
        req.selection = Some(SensitiveText::new("금고-선택".into()));
        let (session, _) = start(&opened, req).await;
        feed_all(&session, &one_phrase(), 16_000);
        let outcome = session.finish().await.unwrap();
        assert_eq!(outcome.status, DictationStatus::Insert, "{package}");
        let fields = row(&opened, &outcome.utterance_id).unwrap().fields;
        assert_eq!(fields.mode, Some(mode), "{package}");
    }
}

/// 띄어쓰기 판정의 ffi 겉면은 host 규칙 그대로다(표는 host `a_space_goes_between_a_word_and_a_word`).
#[test]
fn the_leading_space_surface_follows_the_host_rule() {
    let text = |t: &str| SensitiveText::new(t.into());
    assert!(needs_leading_space(Some("안녕".into()), text("하세요")));
    assert!(!needs_leading_space(Some("안녕 ".into()), text("하세요")));
    assert!(!needs_leading_space(Some("안녕".into()), text(", 하세요")));
    assert!(!needs_leading_space(None, text("하세요")));
}

// --- 선택 텍스트 길이 한도(D-75 작업 C) -------------------------------------------

/// `context.max_chars` 를 넘는 선택은 core 가 가운데를 줄여 맥락으로 쓴다(데스크톱 규칙 그대로).
#[tokio::test(flavor = "multi_thread")]
async fn a_long_selection_is_cut_to_the_profile_limit() {
    let server = MockServer::start().await;
    mount_stt(&server, "이 문단을 짧게 줄여서 다시 써 줘").await;
    mount_llm(&server, "이 문단을 짧게 줄여서 다시 써 줘.", Duration::ZERO).await;
    let opened = ready(&server).await;
    opened
        .core
        .set_profile_key(
            "messenger".into(),
            "context.max_chars".into(),
            SettingValue::Integer { value: 20 },
        )
        .await
        .unwrap();
    let middle = "가운데-CANARY";
    let selection = format!("{}{middle}{}", "앞".repeat(30), "뒤".repeat(30));
    let mut req = request(Some("messenger"));
    req.selection = Some(SensitiveText::new(selection));
    let (session, _) = start(&opened, req).await;
    feed_all(&session, &one_phrase(), 16_000);
    let outcome = session.finish().await.unwrap();
    let fields = row(&opened, &outcome.utterance_id).unwrap().fields;
    assert_eq!(fields.mode, Some(UtteranceMode::DictateWithContext));
    let len = fields.selected_text_len.unwrap();
    assert!(len <= 21, "{len}");
    for r in server.received_requests().await.unwrap() {
        assert!(!String::from_utf8_lossy(&r.body).contains(middle));
    }
}

// --- 미리보기 띠(D-75 사용자 결정 3, 작업 C) -------------------------------------

/// 프로필의 `output.mode` 를 정한다. ffi 의 `set_profile_key` 는 `output` 을 데스크톱 칸으로 거절하므로 쓰기 경로로 바로 쓴다
/// (동기화로 받은 프로필이 이 값을 가진 경우와 같다).
fn set_output_mode(opened: &Opened, profile: &str, mode: &str) {
    opened
        .core
        .host()
        .write_settings(Edit::Screen(Change::SetProfileKey {
            id: profile.into(),
            path: KeyPath::parse("output.mode"),
            value: json!(mode),
        }))
        .unwrap();
}

const SPOKEN: &str = "음 그러니까 내일 회의는 열 시로 옮기자 그리고 자료는 미리 보내 줘";
const CLEANED: &str = "내일 회의는 10시로 옮기자. 자료는 미리 보내 줘.";

async fn preview_outcome(opened: &Opened, mut req: DictationStart) -> DictationOutcome {
    req.profile_id = Some("messenger".into());
    let (session, _) = start(opened, req).await;
    feed_all(&session, &one_phrase(), 16_000);
    session.finish().await.unwrap()
}

fn latest_correction(opened: &Opened, id: &str) -> Option<talkloft_store::Correction> {
    let id: UtteranceId = id.parse().unwrap();
    opened
        .core
        .host()
        .store()
        .lock()
        .unwrap()
        .latest_correction(&id)
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_preview_profile_opens_the_strip_and_records_what_the_strip_did() {
    let server = MockServer::start().await;
    mount_stt(&server, SPOKEN).await;
    mount_llm(&server, CLEANED, Duration::ZERO).await;
    let opened = ready(&server).await;
    set_output_mode(&opened, "messenger", "preview");
    let outcome = preview_outcome(&opened, request(None)).await;
    assert_eq!(outcome.status, DictationStatus::Insert);
    assert_eq!(outcome.insert_mode, InsertMode::Preview);
    let draft = outcome.preview.clone().expect("strip");
    let segments = draft.segments();
    assert_eq!(segments.len(), 2);
    assert_eq!(segments[0].text.expose(), "내일 회의는 10시로 옮기자.");
    assert!(segments.iter().all(|s| s.revertible && !s.reverted));
    assert_eq!(draft.text().expose(), CLEANED);
    // 띠가 뜬 시각까지가 지연이고, 기록은 미리보기 방식으로 이미 남았다.
    let recorded = row(&opened, &outcome.utterance_id).unwrap().fields;
    assert_eq!(recorded.status, UtteranceStatus::InsertUnconfirmed);
    assert_eq!(
        recorded.output_mode,
        Some(talkloft_store::OutputMode::Preview)
    );
    assert!(recorded.latency_ms.is_some());
    assert_eq!(recorded.preview_ms, None);

    // 첫 조각을 원문으로, 다시 정리본으로, 또 원문으로.
    let original = segments[0].original.expose();
    assert!(draft.toggle(0));
    assert_eq!(draft.segments()[0].text.expose(), original);
    assert!(draft.segments()[0].reverted);
    assert_eq!(draft.edit_count(), 1);
    assert!(draft.toggle(0));
    assert_eq!(
        draft.segments()[0].text.expose(),
        "내일 회의는 10시로 옮기자."
    );
    assert_eq!(draft.edit_count(), 0);
    assert!(draft.toggle(0));
    assert!(!draft.toggle(2));
    let inserted = draft.text().expose();
    assert!(inserted.starts_with(&original), "{inserted}");
    assert!(inserted.ends_with("자료는 미리 보내 줘."), "{inserted}");

    let id = outcome.utterance_id.clone();
    let report = |result| {
        opened
            .core
            .report_preview(id.clone(), Arc::clone(&draft), result, 1_500)
    };
    assert!(report(PreviewResult::Inserted).await.unwrap());
    let fields = row(&opened, &id).unwrap().fields;
    assert_eq!(fields.status, UtteranceStatus::Inserted);
    assert_eq!(fields.preview_ms, Some(1_500));
    assert_eq!(fields.preview_edit_count, Some(1));
    let correction = latest_correction(&opened, &id).expect("correction");
    assert_eq!(
        correction.source,
        talkloft_store::CorrectionSource::PreviewEdit
    );
    assert_eq!(correction.corrected_text.expose(), inserted);
    assert_eq!(
        correction.edit_ops_json.as_ref().map(|j| j.expose()),
        Some(r#"[{"op":"revert","segment":0}]"#)
    );
    // 이미 알린 발화는 바꾸지 않는다.
    assert!(!report(PreviewResult::Discarded).await.unwrap());
    assert_eq!(
        row(&opened, &id).unwrap().fields.status,
        UtteranceStatus::Inserted
    );
    assert_eq!(
        opened
            .core
            .report_preview("not-a-ulid".into(), draft, PreviewResult::Inserted, 0)
            .await
            .unwrap_err(),
        TalkloftError::internal("utterance_id")
    );
    let debug = format!("{outcome:?}");
    assert!(!debug.contains("회의"), "{debug}");
}

/// 「버리기」는 데스크톱 미리보기의 `Esc` 처럼 결과를 기록에 남긴 채 `cancelled` 다(D-52). 되돌린 조각이 없으면 수정
/// 로그도 없다.
#[tokio::test(flavor = "multi_thread")]
async fn discarding_the_strip_keeps_the_result_as_cancelled() {
    let server = MockServer::start().await;
    mount_stt(&server, SPOKEN).await;
    mount_llm(&server, CLEANED, Duration::ZERO).await;
    let opened = ready(&server).await;
    set_output_mode(&opened, "messenger", "preview");
    let outcome = preview_outcome(&opened, request(None)).await;
    let draft = outcome.preview.expect("strip");
    let id = outcome.utterance_id;
    assert!(
        opened
            .core
            .report_preview(id.clone(), draft, PreviewResult::Discarded, 800)
            .await
            .unwrap()
    );
    let fields = row(&opened, &id).unwrap().fields;
    assert_eq!(fields.status, UtteranceStatus::Cancelled);
    assert_eq!(
        fields.final_text.as_ref().map(|t| t.expose()),
        Some(CLEANED)
    );
    assert_eq!(fields.preview_ms, Some(800));
    assert_eq!(fields.preview_edit_count, Some(0));
    assert!(latest_correction(&opened, &id).is_none());
}

/// 띠가 열린 채 키보드가 내려가면 넣지 않고 `insert_failed`(D-78), 「입력하지 못한 받아쓰기 · 넣기」는 `report_insert`.
#[tokio::test(flavor = "multi_thread")]
async fn a_strip_that_could_not_insert_is_insert_failed_until_inserted_later() {
    let server = MockServer::start().await;
    mount_stt(&server, SPOKEN).await;
    mount_llm(&server, CLEANED, Duration::ZERO).await;
    let opened = ready(&server).await;
    set_output_mode(&opened, "messenger", "preview");
    let outcome = preview_outcome(&opened, request(None)).await;
    let draft = outcome.preview.expect("strip");
    let id = outcome.utterance_id;
    assert!(draft.toggle(1));
    assert!(
        opened
            .core
            .report_preview(id.clone(), Arc::clone(&draft), PreviewResult::Failed, 300)
            .await
            .unwrap()
    );
    assert_eq!(
        row(&opened, &id).unwrap().fields.status,
        UtteranceStatus::InsertFailed
    );
    // 넣을 글(되돌린 결과)은 수정 로그에 있다 — 기록 화면이 보이는 글이 키보드가 들고 있는 글과 같다.
    assert_eq!(
        latest_correction(&opened, &id)
            .unwrap()
            .corrected_text
            .expose(),
        draft.text().expose()
    );
    assert!(
        opened
            .core
            .report_insert(id.clone(), InsertResult::Inserted)
            .await
            .unwrap()
    );
    assert_eq!(
        row(&opened, &id).unwrap().fields.status,
        UtteranceStatus::Inserted
    );
}

/// `preview_on_change`: 말투가 그대로고 정리가 폴백하지 않았으면 띠 없이 바로 넣고, 폴백하면 띠를 연다(데스크톱 판정).
#[tokio::test(flavor = "multi_thread")]
async fn preview_on_change_opens_the_strip_only_when_cleaning_falls_back() {
    let server = MockServer::start().await;
    mount_stt(&server, SPOKEN).await;
    mount_llm(&server, CLEANED, Duration::ZERO).await;
    let opened = ready(&server).await;
    set_output_mode(&opened, "messenger", "preview_on_change");
    let calm = preview_outcome(&opened, request(None)).await;
    assert_eq!(calm.insert_mode, InsertMode::PreviewOnChange);
    assert!(calm.preview.is_none());
    assert_eq!(
        row(&opened, &calm.utterance_id).unwrap().fields.output_mode,
        Some(talkloft_store::OutputMode::Auto)
    );

    let failing = MockServer::start().await;
    mount_stt(&failing, SPOKEN).await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&failing)
        .await;
    let opened = ready(&failing).await;
    set_output_mode(&opened, "messenger", "preview_on_change");
    let fell_back = preview_outcome(&opened, request(None)).await;
    assert_eq!(fell_back.status, DictationStatus::Insert);
    assert!(fell_back.llm_skipped_reason.is_some());
    let draft = fell_back.preview.expect("strip after a fallback");
    // 폴백한 결과는 원문 그대로라 오갈 것이 없다.
    assert!(draft.segments().iter().all(|s| !s.revertible));
    assert!(!draft.toggle(0));
}

/// 시크릿 칸(기록하지 않음)의 띠: 알릴 행이 없어 `false` 이고 수정 로그도 남지 않는다(D-75 「개인정보」).
#[tokio::test(flavor = "multi_thread")]
async fn a_strip_in_an_incognito_field_leaves_nothing_behind() {
    let server = MockServer::start().await;
    mount_stt(&server, SPOKEN).await;
    mount_llm(&server, CLEANED, Duration::ZERO).await;
    let opened = ready(&server).await;
    set_output_mode(&opened, "messenger", "preview");
    let mut req = request(None);
    req.record_history = false;
    let outcome = preview_outcome(&opened, req).await;
    let draft = outcome.preview.expect("strip");
    assert!(draft.toggle(0));
    assert!(
        !opened
            .core
            .report_preview(outcome.utterance_id, draft, PreviewResult::Inserted, 10)
            .await
            .unwrap()
    );
    assert!(history_is_empty(&opened));
    let store = opened.core.host().store().lock().unwrap();
    assert!(store.recent_utterances(10).unwrap().is_empty());
}

/// 띠의 조각은 core 의 조각 나누기 그대로이고, 원문이 정리본과 같은 조각은 오가지 않는다. `Debug` 에 내용이 없다.
#[test]
fn a_draft_built_outside_a_session_splits_and_toggles_like_the_strip() {
    let text = |t: &str| SensitiveText::new(t.into());
    let draft = PreviewDraft::new(
        text("같은 문장. 바뀐 문장이야."),
        text("같은 문장. 바뀐 문장이에요."),
    );
    let segments = draft.segments();
    assert_eq!(segments.len(), 2);
    assert!(!segments[0].revertible);
    assert!(segments[1].revertible);
    assert!(!draft.toggle(0));
    assert!(draft.toggle(1));
    assert_eq!(draft.text().expose(), "같은 문장. 바뀐 문장이에요.");
    assert!(!draft.toggle(7));
    let debug = format!("{draft:?} {segments:?}");
    assert!(!debug.contains("문장"), "{debug}");
}

/// 「모델을 올리는 중」 옮기기: 켜지면 `WARMING`, 꺼지면 그때의 상태로 되돌리고, 결과를 낸 뒤(`Done`)에는 알리지 않는다.
#[tokio::test(flavor = "multi_thread")]
async fn warming_is_forwarded_and_stops_after_the_result() {
    use crate::session::{Phase, forward_warming};
    use std::sync::atomic::AtomicU8;

    let (tx, rx) = tokio::sync::watch::channel(false);
    let events = Arc::new(Events::default());
    let phase = Arc::new(AtomicU8::new(Phase::Listening as u8));
    let task = tokio::spawn(forward_warming(
        rx,
        Arc::new(Arc::clone(&events)) as Arc<dyn SessionListener>,
        Arc::clone(&phase),
    ));
    let settle = || tokio::time::sleep(Duration::from_millis(50));
    tx.send(true).unwrap();
    settle().await;
    tx.send(false).unwrap();
    settle().await;
    phase.store(Phase::Transcribing as u8, Ordering::SeqCst);
    tx.send(true).unwrap();
    settle().await;
    tx.send(false).unwrap();
    settle().await;
    tx.send(true).unwrap();
    settle().await;
    phase.store(Phase::Done as u8, Ordering::SeqCst);
    // 결과를 낸 뒤 늦게 온 「꺼짐」은 화면을 되돌리지 않는다.
    tx.send(false).unwrap();
    settle().await;
    drop(tx);
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        *events.states.lock().unwrap(),
        [
            SessionState::Warming,
            SessionState::Listening,
            SessionState::Warming,
            SessionState::Transcribing,
            SessionState::Warming,
        ]
    );
}
