use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use super::*;
use crate::chain::{ChainEntry, FallbackReason};
use crate::fakes::{FakeAudio, FakeStt, Step};
use crate::provider::{ErrorKind, ProviderError};
use crate::sensitive::Sensitive;
use crate::stt::{SttCapabilities, SttProvider};
use crate::transcriber::{Transcript, TranscriptStatus};

fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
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
    }
}

#[tokio::test(start_paused = true)]
async fn chunks_are_transcribed_in_order_with_previous_text_as_context() {
    let audio = FakeAudio::new(&[(1000, 0, 1000), (1500, 1000, 2500), (800, 2500, 3300)]);
    let stt = FakeStt::new(
        "local",
        vec![
            Step::ok("음 리액트에서", 200),
            Step::ok(" 유즈 이펙트 ", 200),
            Step::ok("빼먹으면", 200),
        ],
    );
    let session = RecordingSession::start(audio.clone(), chain(&stt), settings());
    tokio::time::sleep(ms(5000)).await;
    let out = session.finish().await;

    assert_eq!(out.transcript.status, TranscriptStatus::Complete);
    assert_eq!(
        out.transcript.text.expose(),
        "음 리액트에서 유즈 이펙트 빼먹으면"
    );
    assert_eq!(
        stt.context_prompts(),
        vec![
            None,
            Some("음 리액트에서".to_owned()),
            Some("음 리액트에서 유즈 이펙트".to_owned()),
        ]
    );
    let spans: Vec<_> = out
        .transcript
        .chunks
        .iter()
        .map(|c| (c.start_ms, c.end_ms, c.stt_ms, c.text.expose().as_str()))
        .collect();
    assert_eq!(
        spans,
        vec![
            (0, 1000, 200, "음 리액트에서"),
            (1000, 2500, 200, "유즈 이펙트"),
            (2500, 3300, 200, "빼먹으면"),
        ]
    );
    assert_eq!(out.audio_ms, 3300);
    assert_eq!(out.input_device.as_deref(), Some("Fake Mic"));
    assert_eq!(out.transcript.provider.as_deref(), Some("local"));
    assert_eq!(out.transcript.model.as_deref(), Some("local-model"));
    assert_eq!(out.transcript.language.as_deref(), Some("ko"));
    // 용어 목록은 조각마다 같이 간다.
    let reqs = stt.requests.lock().unwrap();
    assert!(reqs.iter().all(|r| r.vocabulary == ["React", "useEffect"]));
}

#[tokio::test(start_paused = true)]
async fn recording_does_not_wait_for_stt() {
    // STT 가 조각 간격보다 느려도 조각을 놓치지 않고 순서대로 처리한다.
    let audio = FakeAudio::new(&[(100, 0, 100), (100, 100, 200), (100, 200, 300)]);
    let stt = FakeStt::new(
        "local",
        vec![
            Step::ok("가", 1000),
            Step::ok("나", 1000),
            Step::ok("다", 1000),
        ],
    );
    let session = RecordingSession::start(audio.clone(), chain(&stt), settings());
    tokio::time::sleep(ms(300)).await;
    let released = Instant::now();
    let out = session.finish().await;
    assert_eq!(out.transcript.text.expose(), "가 나 다");
    // 첫 조각 전사가 100ms 에 시작해 세 개가 차례로 끝나므로, 키를 뗀(300ms) 뒤 2800ms 가 더 걸린다.
    assert_eq!(out.stt_tail_ms, 2800);
    assert_eq!(released.elapsed(), ms(2800));
    assert_eq!(audio.stop_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn tail_is_zero_when_transcription_finished_before_release() {
    let audio = FakeAudio::new(&[(500, 0, 500)]);
    let stt = FakeStt::new("local", vec![Step::ok("a", 100)]);
    let session = RecordingSession::start(audio, chain(&stt), settings());
    tokio::time::sleep(ms(1000)).await;
    let out = session.finish().await;
    assert_eq!(out.transcript.chunks.len(), 1);
    assert_eq!(out.stt_tail_ms, 0);
}

#[tokio::test(start_paused = true)]
async fn empty_chunk_text_is_not_joined() {
    let audio = FakeAudio::new(&[(10, 0, 10), (10, 10, 20), (10, 20, 30)]);
    let stt = FakeStt::new(
        "local",
        vec![Step::ok("앞", 1), Step::ok("  ", 1), Step::ok("뒤", 1)],
    );
    let session = RecordingSession::start(audio, chain(&stt), settings());
    tokio::time::sleep(ms(100)).await;
    let out = session.finish().await;
    assert_eq!(out.transcript.text.expose(), "앞 뒤");
    assert_eq!(stt.context_prompts()[2].as_deref(), Some("앞"));
}

#[tokio::test(start_paused = true)]
async fn each_session_gets_its_own_id() {
    let stt = FakeStt::new("local", vec![Step::ok("a", 1)]);
    let a = RecordingSession::start(FakeAudio::new(&[]), chain(&stt), settings());
    let b = RecordingSession::start(FakeAudio::new(&[]), chain(&stt), settings());
    assert_ne!(a.id(), b.id());
    let id = a.id();
    let out = a.finish().await;
    assert_eq!(out.id, id);
    assert!(out.transcript.chunks.is_empty());
    assert_eq!(out.transcript.status, TranscriptStatus::Complete);
    b.cancel();
    let _ = b.finish().await;
}

#[tokio::test(start_paused = true)]
async fn cancel_during_recording_stops_and_outputs_nothing() {
    let audio = FakeAudio::new(&[(100, 0, 100), (100, 100, 200), (5000, 200, 5200)]);
    let stt = FakeStt::new("local", vec![Step::ok("가", 50), Step::ok("나", 2000)]);
    let session = RecordingSession::start(audio.clone(), chain(&stt), settings());
    tokio::time::sleep(ms(500)).await;
    let token = session.cancel_token();
    session.cancel();
    assert!(token.is_cancelled());
    let start = Instant::now();
    let out = session.finish().await;
    assert_eq!(out.transcript.status, TranscriptStatus::Cancelled);
    // 진행 중이던 두 번째 조각 전사를 기다리지 않는다.
    assert_eq!(start.elapsed(), Duration::ZERO);
    assert!(stt.token.is_cancelled());
    assert!(audio.stop_calls.load(Ordering::SeqCst) >= 1);
    // 세 번째 조각은 전사하지 않는다.
    assert_eq!(stt.calls(), 2);
}

/// 기록하는 용어 목록은 모델·출처와 같이 마지막으로 성공한 조각의 제공자에게 실제로 실은 것이다. 용어를 받지
/// 않는 제공자(Whisper, D-39)가 실패해 다음 제공자로 넘어간 조각이 있어도 마지막 조각을 따른다.
#[tokio::test(start_paused = true)]
async fn recorded_vocabulary_is_what_the_last_successful_chunk_was_sent() {
    async fn run(chunks: &[(u64, u64, u64)]) -> Transcript {
        let audio = FakeAudio::new(chunks);
        let plain = FakeStt::with_caps(
            "plain",
            vec![
                Step::ok("가", 1),
                Step::err(ProviderError::unavailable("worker exited"), 1),
                Step::ok("다", 1),
            ],
            SttCapabilities {
                vocabulary: false,
                context_prompt: true,
                audio_leaves_device: false,
            },
        );
        let full = FakeStt::new("full", vec![Step::ok("나", 1)]);
        let chain = Arc::new(SttChain::new(
            [&plain, &full]
                .into_iter()
                .map(|p| ChainEntry::new(p.clone() as Arc<dyn SttProvider>, None))
                .collect(),
        ));
        let session = RecordingSession::start(audio, chain, settings());
        tokio::time::sleep(ms(100)).await;
        session.finish().await.transcript
    }

    // 둘째 조각은 plain 이 실패해 full 이 받았다.
    let t = run(&[(10, 0, 10), (10, 10, 20)]).await;
    assert_eq!(t.text.expose(), "가 나");
    assert_eq!(t.model.as_deref(), Some("full-model"));
    assert_eq!(t.vocabulary, ["React", "useEffect"]);

    // 셋째 조각은 다시 plain 이 받았다.
    let t = run(&[(10, 0, 10), (10, 10, 20), (10, 20, 30)]).await;
    assert_eq!(t.text.expose(), "가 나 다");
    let providers: Vec<_> = t.chunks.iter().map(|c| c.provider.as_str()).collect();
    assert_eq!(providers, ["plain", "full", "plain"]);
    assert_eq!(t.model.as_deref(), Some("plain-model"));
    assert!(t.vocabulary.is_empty());
}

#[tokio::test(start_paused = true)]
async fn stt_failure_stops_transcription() {
    let audio = FakeAudio::new(&[(10, 0, 10), (10, 10, 20), (10, 20, 30)]);
    let stt = FakeStt::new(
        "local",
        vec![
            Step::ok("가", 1),
            Step::err(ProviderError::unavailable("worker exited"), 1),
            Step::ok("다", 1),
        ],
    );
    let session = RecordingSession::start(audio, chain(&stt), settings());
    tokio::time::sleep(ms(100)).await;
    let out = session.finish().await;
    assert_eq!(
        out.transcript.status,
        TranscriptStatus::Failed(FallbackReason::Failed(ErrorKind::Unavailable))
    );
    assert_eq!(stt.calls(), 2);
    assert_eq!(out.transcript.chunks.len(), 1);
    assert_eq!(out.transcript.failed_attempts.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn audio_error_ends_recording_with_error() {
    struct Broken;
    #[async_trait::async_trait]
    impl AudioSource for Broken {
        fn input_device(&self) -> Option<String> {
            None
        }
        async fn next_chunk(&self) -> Result<Option<crate::audio::AudioChunk>, AudioError> {
            Err(AudioError::Stream("device unplugged".to_owned()))
        }
        fn stop(&self) {}
    }
    let stt = FakeStt::new("local", vec![Step::ok("a", 1)]);
    let session = RecordingSession::start(Arc::new(Broken), chain(&stt), settings());
    let out = session.finish().await;
    assert_eq!(
        out.audio_error,
        Some(AudioError::Stream("device unplugged".to_owned()))
    );
    assert_eq!(stt.calls(), 0);
}

#[tokio::test(start_paused = true)]
async fn finish_at_measures_the_tail_from_the_given_release() {
    // 키는 300ms 에 뗐지만 처리 작업은 800ms 에야 `finish_at` 을 불렀다.
    let audio = FakeAudio::new(&[(100, 0, 100), (100, 100, 200)]);
    let stt = FakeStt::new("local", vec![Step::ok("가", 1000), Step::ok("나", 1000)]);
    let session = RecordingSession::start(audio, chain(&stt), settings());
    tokio::time::sleep(ms(300)).await;
    let released = Instant::now();
    tokio::time::sleep(ms(500)).await;
    let out = session.finish_at(released).await;
    assert_eq!(out.released_at, released);
    // 첫 조각 전사가 100ms 에 시작해 둘이 차례로 끝나는 2100ms 까지, 키를 뗀 300ms 부터 잰다.
    assert_eq!(out.stt_tail_ms, 1800);
}

#[tokio::test(start_paused = true)]
async fn dropping_an_unfinished_session_cancels_it() {
    let audio = FakeAudio::new(&[(100, 0, 100), (5000, 100, 5100)]);
    let stt = FakeStt::new("local", vec![Step::ok("가", 2000)]);
    let session = RecordingSession::start(audio.clone(), chain(&stt), settings());
    tokio::time::sleep(ms(500)).await;
    let token = session.cancel_token();
    drop(session);
    assert!(token.is_cancelled());
    // 정지는 블로킹 풀에서 돈다. 멈춘 시계는 그 작업이 끝날 때까지 나아가지 않는다.
    tokio::time::sleep(ms(10)).await;
    assert_eq!(audio.stop_calls.load(Ordering::SeqCst), 1);
    assert!(stt.token.is_cancelled(), "진행 중인 전사도 멈춘다");
}

#[tokio::test(start_paused = true)]
async fn dropping_the_finish_future_cancels_the_session() {
    let audio = FakeAudio::new(&[(100, 0, 100)]);
    let stt = FakeStt::new("local", vec![Step::ok("가", 2000)]);
    let session = RecordingSession::start(audio, chain(&stt), settings());
    tokio::time::sleep(ms(200)).await;
    let token = session.cancel_token();
    let finishing = session.finish();
    // 꼬리 전사를 기다리는 중에 버린다(처리 작업이 중단된 경우).
    let _ = tokio::time::timeout(ms(100), finishing).await;
    assert!(token.is_cancelled());
}

#[tokio::test(start_paused = true)]
async fn a_finished_session_is_not_cancelled() {
    let audio = FakeAudio::new(&[(100, 0, 100)]);
    let stt = FakeStt::new("local", vec![Step::ok("가", 10)]);
    let session = RecordingSession::start(audio, chain(&stt), settings());
    tokio::time::sleep(ms(200)).await;
    let out = session.finish().await;
    assert!(!out.cancel.is_cancelled());
    assert_eq!(out.transcript.status, TranscriptStatus::Complete);
}

/// 용어 목록은 사용자가 쓴 말(프로젝트·사람 이름)이라 설정 값을 `{:?}` 로 찍어도 개수만 나온다.
#[test]
fn stt_settings_debug_hides_the_vocabulary() {
    let settings = SttSettings {
        language: Some("ko".to_owned()),
        vocabulary: Sensitive::new(vec!["사내프로젝트-카나리아".to_owned(), "React".to_owned()]),
    };
    let text = format!("{settings:?}");
    assert!(
        !text.contains("카나리아") && !text.contains("React"),
        "{text}"
    );
    assert!(text.contains("<redacted items=2>"), "{text}");
}

/// `stop` 이 문이 열리기를 최대 2초 기다리는 녹음 소스(남은 소리를 비우는 동안 막히는 녹음기). 문은 async 쪽에서만
/// 연다. 정지가 tokio 워커에서 돌면 그 워커가 막혀 문을 열 수 없으므로 정지가 시간 초과로 끝난다.
struct GatedStop {
    gate: std::sync::Mutex<bool>,
    opened: std::sync::Condvar,
    /// 정지 호출마다 문이 열려서 끝났는가(시간 초과면 `false`).
    stops: std::sync::Mutex<Vec<bool>>,
    stopped: std::sync::atomic::AtomicBool,
    stop_notify: tokio::sync::Notify,
}

impl GatedStop {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            gate: std::sync::Mutex::new(false),
            opened: std::sync::Condvar::new(),
            stops: std::sync::Mutex::new(Vec::new()),
            stopped: std::sync::atomic::AtomicBool::new(false),
            stop_notify: tokio::sync::Notify::new(),
        })
    }

    fn open(&self) {
        *self.gate.lock().unwrap() = true;
        self.opened.notify_all();
    }

    /// 정지가 `n` 번 끝나기를 기다려 결과를 낸다.
    async fn stops(&self, n: usize) -> Vec<bool> {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let stops = self.stops.lock().unwrap().clone();
                if stops.len() >= n {
                    return stops;
                }
                tokio::time::sleep(ms(5)).await;
            }
        })
        .await
        .expect("stop calls finish")
    }
}

#[async_trait::async_trait]
impl AudioSource for GatedStop {
    fn input_device(&self) -> Option<String> {
        None
    }

    async fn next_chunk(&self) -> Result<Option<crate::audio::AudioChunk>, AudioError> {
        let notified = self.stop_notify.notified();
        if !self.stopped.load(Ordering::SeqCst) {
            notified.await;
        }
        Ok(None)
    }

    fn stop(&self) {
        let gate = self.gate.lock().unwrap();
        let (gate, _) = self
            .opened
            .wait_timeout_while(gate, Duration::from_secs(2), |open| !*open)
            .unwrap();
        self.stops.lock().unwrap().push(*gate);
        drop(gate);
        self.stopped.store(true, Ordering::SeqCst);
        self.stop_notify.notify_waiters();
    }
}

/// 취소 단축키는 async 작업 안에서 온다. 정지가 그 워커를 막지 않는다(providers.md 「오디오 입력」의 `spawn_blocking`).
#[tokio::test]
async fn cancel_stops_the_source_off_the_async_worker() {
    let audio = GatedStop::new();
    let stt = FakeStt::new("local", vec![Step::ok("가", 1)]);
    let session = RecordingSession::start(audio.clone(), chain(&stt), settings());
    session.cancel();
    // 정지가 이 워커에서 돌았다면 여기 오기 전에 시간 초과로 끝났다.
    audio.open();
    let out = session.finish().await;
    assert_eq!(out.transcript.status, TranscriptStatus::Cancelled);
    assert_eq!(audio.stops(2).await, vec![true, true]);
}

/// 키를 뗀 뒤 꼬리를 비우는 정지도 워커를 막지 않는다. 그동안 다른 작업이 돈다.
#[tokio::test]
async fn finish_stops_the_source_off_the_async_worker() {
    let audio = GatedStop::new();
    let stt = FakeStt::new("local", vec![Step::ok("가", 1)]);
    let session = RecordingSession::start(audio.clone(), chain(&stt), settings());
    let opener = Arc::clone(&audio);
    tokio::spawn(async move { opener.open() });
    let out = session.finish().await;
    assert_eq!(out.transcript.status, TranscriptStatus::Complete);
    assert_eq!(audio.stops(1).await, vec![true]);
}

/// 트레이스에 남는 전사 결과의 용어 목록도 `{:?}` 로 찍으면 개수만 나온다.
#[test]
fn transcript_debug_hides_the_vocabulary() {
    let mut transcript = Transcript::failed_without_output();
    transcript.vocabulary = vec!["사내프로젝트-카나리아".to_owned(), "React".to_owned()];
    let text = format!("{transcript:?}");
    assert!(
        !text.contains("카나리아") && !text.contains("React"),
        "{text}"
    );
    assert!(text.contains("vocabulary_len: 2"), "{text}");
}
