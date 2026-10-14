use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use super::*;
use crate::chain::{ChainEntry, FallbackReason};
use crate::fakes::{FakeAudio, FakeStt, Step};
use crate::provider::{ErrorKind, ProviderError};
use crate::stt::SttProvider;
use crate::transcriber::TranscriptStatus;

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
        vocabulary: vec!["React".to_owned(), "useEffect".to_owned()],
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
