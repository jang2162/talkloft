//! core 의 `AudioSource`(객체 하나 = 녹음 하나) 구현.

use std::collections::VecDeque;
#[cfg(feature = "capture")]
use std::sync::Arc;
use std::sync::{Mutex, PoisonError};

use talkloft_core::{async_trait, AudioChunk, AudioSource};

#[cfg(feature = "capture")]
use crate::capture::{AudioCapture, ChunkStream, FinishedRecording};
#[cfg(feature = "capture")]
use crate::error::AudioError;
use crate::segment::{ChunkSegmenter, SpeechChunk};

#[cfg(feature = "capture")]
/// 녹음 하나. `AudioCapture` 가 연 마이크 스트림에서 조각을 받는다.
///
/// `stop` 은 녹음기를 멈추고 꼬리 조각을 채널에 넣은 뒤 채널을 닫는다. 그래서 `next_chunk` 는
/// `stop` 전까지는 쉼·최대 길이로 자른 조각을, `stop` 뒤에는 꼬리 조각 하나를 내고 `None` 으로 끝난다.
/// 정지가 실패하면 꼬리와 `None` 사이에 `Err` 가 한 번 온다.
///
/// 녹음 전체 PCM 이 필요하면(`retry_last`) `stop` 대신 [`RecordingSource::stop_and_take`] 로 멈춘다.
///
/// `stop` 없이 버리면(세션 패닉·중단) 녹음을 취소한다. 안 그러면 `AudioCapture` 가 녹음 중으로 남아
/// 다음 녹음이 모두 `AlreadyRecording` 이 된다.
pub struct RecordingSource {
    chunks: tokio::sync::Mutex<ChunkStream>,
    input_device: Option<String>,
    /// 아직 멈추지 않은 녹음. `stop` 이나 `Drop` 이 꺼내 간다.
    capture: Mutex<Option<Arc<Mutex<AudioCapture>>>>,
}

#[cfg(feature = "capture")]
impl RecordingSource {
    /// 녹음을 시작한다. 두 번째 값은 첫 소리가 들어오면 한 번 신호가 온다(녹음 알약 표시용,
    /// [`ActiveRecording::first_audio`](crate::capture::ActiveRecording::first_audio)).
    ///
    /// `capture` 는 녹음이 끝날 때까지 이 객체가 함께 쥔다. 같은 `AudioCapture` 로 녹음이 진행 중이면
    /// `AudioError::AlreadyRecording` 이다.
    pub fn start(
        capture: &Arc<Mutex<AudioCapture>>,
    ) -> Result<(Self, tokio::sync::oneshot::Receiver<()>), AudioError> {
        let mut guard = lock(capture);
        let recording = guard.start()?;
        let input_device = Some(guard.device_name().to_owned());
        drop(guard);
        Ok((
            Self {
                chunks: tokio::sync::Mutex::new(recording.chunks),
                input_device,
                capture: Mutex::new(Some(Arc::clone(capture))),
            },
            recording.first_audio,
        ))
    }

    /// 녹음을 멈추고 녹음 전체(VAD 를 거치지 않은 16 kHz 모노)를 돌려받는다. 조각 스트림은 `stop` 과 똑같이
    /// 꼬리 조각을 내고 닫힌다. PCM 은 메모리에만 있다 — 디스크에 쓰지 않는다(구현 안내 규칙 4).
    ///
    /// 이미 멈췄거나(`stop`·`stop_and_take`) 취소된 녹음이면 `AudioError::NotRecording` 이다. 정지가 실패하면
    /// 그 오류이고, 같은 오류가 스트림의 꼬리 조각 다음에도 온다.
    pub fn stop_and_take(&self) -> Result<FinishedRecording, AudioError> {
        let capture = self.take_capture().ok_or(AudioError::NotRecording)?;
        // 2021 에디션은 꼬리 식의 임시 값(잠금)을 `capture` 보다 늦게 버리므로 한 번 묶는다.
        let finished = lock(&capture).stop();
        finished
    }

    fn take_capture(&self) -> Option<Arc<Mutex<AudioCapture>>> {
        self.capture
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

#[cfg(feature = "capture")]
impl Drop for RecordingSource {
    fn drop(&mut self) {
        if let Some(capture) = self.take_capture() {
            // 이미 다른 경로로 멈췄으면 NotRecording 이다. 버리는 중이라 알릴 곳도 없다.
            let _ = lock(&capture).cancel();
        }
    }
}

#[cfg(feature = "capture")]
fn lock(capture: &Mutex<AudioCapture>) -> std::sync::MutexGuard<'_, AudioCapture> {
    capture.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(feature = "capture")]
#[async_trait]
impl AudioSource for RecordingSource {
    fn input_device(&self) -> Option<String> {
        self.input_device.clone()
    }

    async fn next_chunk(&self) -> Result<Option<AudioChunk>, talkloft_core::AudioError> {
        match self.chunks.lock().await.next().await {
            Some(Ok(chunk)) => Ok(Some(AudioChunk::from(chunk))),
            Some(Err(error)) => Err(talkloft_core::AudioError::Stream(error.to_string())),
            None => Ok(None),
        }
    }

    fn stop(&self) {
        match self.stop_and_take() {
            // 녹음 PCM 은 버린다. 두 번째 `stop` 은 `NotRecording` 이다.
            Ok(_) | Err(AudioError::NotRecording) => {}
            // 오류는 스트림에도 들어가 `next_chunk` 가 낸다.
            Err(error) => tracing::warn!(%error, "recording stop failed"),
        }
    }
}

/// 메모리에 둔 녹음 하나를 다시 조각으로 낸다(`retry_last`, hotkeys-profiles.md 「전역 단축키 목록」).
///
/// 만들 때 녹음 전체를 넘긴 조각 나누기로 한 번에 자른다 — 지금 VAD 설정으로 다시 자르려면 지금 설정으로 만든
/// [`ChunkSegmenter`] 를 넘긴다. 마이크를 열지 않고, 조각을 다 내면 `stop` 없이도 `None` 으로 끝난다.
pub struct ReplaySource {
    chunks: Mutex<VecDeque<AudioChunk>>,
    input_device: Option<String>,
}

impl ReplaySource {
    /// `input_device` 는 원래 녹음의 장치 이름이다(기록 `input_device`). 조각 나누기는 VAD 를 돌리므로
    /// 녹음 길이만큼 시간이 걸린다 — async 작업 안이면 블로킹 스레드에서 만든다.
    pub fn new(pcm: &[f32], mut segmenter: ChunkSegmenter, input_device: Option<String>) -> Self {
        segmenter.reset();
        let mut chunks = VecDeque::new();
        let mut emit = |chunk: SpeechChunk| chunks.push_back(AudioChunk::from(chunk));
        segmenter.push(pcm, &mut emit);
        segmenter.finish(&mut emit);
        Self {
            chunks: Mutex::new(chunks),
            input_device,
        }
    }
}

#[async_trait]
impl AudioSource for ReplaySource {
    fn input_device(&self) -> Option<String> {
        self.input_device.clone()
    }

    async fn next_chunk(&self) -> Result<Option<AudioChunk>, talkloft_core::AudioError> {
        Ok(self
            .chunks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front())
    }

    /// 다시 녹음할 것이 없다. 남은 조각은 그대로 낸다 — 버리는 것은 core 의 취소 몫이다.
    fn stop(&self) {}
}

#[cfg(all(test, feature = "capture"))]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::test_support::{energy_segmenter, fake_capture, samples, silence, tone, Script};

    fn start(capture: &Arc<Mutex<AudioCapture>>) -> RecordingSource {
        RecordingSource::start(capture).unwrap().0
    }

    /// 쉼으로 끝난 말 둘 + 쉼 없이 끝나는 말 하나(꼬리).
    fn two_phrases_and_a_tail() -> Vec<f32> {
        [
            silence(300),
            tone(800),
            silence(600),
            tone(800),
            silence(600),
            tone(700),
        ]
        .concat()
    }

    fn script(on_start: Vec<f32>) -> Script {
        Script {
            on_start,
            ..Script::default()
        }
    }

    #[tokio::test]
    async fn chunks_come_in_recording_order_then_tail_after_stop_then_none() {
        let (capture, _) = fake_capture(script(two_phrases_and_a_tail()));
        let source = start(&capture);

        let first = source.next_chunk().await.unwrap().expect("first phrase");
        let second = source.next_chunk().await.unwrap().expect("second phrase");
        assert!(first.end_ms <= second.start_ms, "{first:?} {second:?}");
        assert!((first.start_ms..first.end_ms).contains(&300), "{first:?}");
        assert!(
            (second.start_ms..second.end_ms).contains(&1800),
            "{second:?}"
        );

        // 꼬리는 쉼이 없어 아직 잘리지 않았다. stop 전에는 기다린다.
        let pending = tokio::time::timeout(Duration::from_millis(50), source.next_chunk()).await;
        assert!(pending.is_err(), "tail must wait for stop: {pending:?}");

        source.stop();
        let tail = source.next_chunk().await.unwrap().expect("tail after stop");
        assert!(second.end_ms <= tail.start_ms, "{second:?} {tail:?}");
        assert!((tail.start_ms..tail.end_ms).contains(&3500), "{tail:?}");
        assert_eq!(
            tail.end_ms - tail.start_ms,
            tail.pcm.len() as u64 * 1000 / 16_000
        );

        assert!(source.next_chunk().await.unwrap().is_none());
        assert!(source.next_chunk().await.unwrap().is_none());
    }

    /// 녹음기가 `stop` 때 흘려보내는 꼬리 소리까지 마지막 조각에 들어가야 한다(키를 떼기 직전의 말끝).
    #[tokio::test]
    async fn last_chunk_includes_audio_the_recorder_flushes_on_stop() {
        let (capture, _) = fake_capture(Script {
            on_start: [silence(300), tone(800)].concat(),
            tail: tone(300),
            ..Script::default()
        });
        let source = start(&capture);
        source.stop();
        let last = source.next_chunk().await.unwrap().expect("last chunk");
        let flushed_end = (samples(1400) * 1000 / samples(1000)) as u64;
        assert!(last.end_ms + 30 >= flushed_end, "tail audio lost: {last:?}");
        assert!(source.next_chunk().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn stop_can_be_called_twice() {
        let (capture, script) = fake_capture(script(tone(500)));
        let source = start(&capture);
        source.stop();
        source.stop();
        assert_eq!(script.lock().unwrap().stops, 1);
        assert!(source.next_chunk().await.unwrap().is_some());
        assert!(source.next_chunk().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn silence_only_ends_with_none() {
        let (capture, _) = fake_capture(script(silence(2000)));
        let source = start(&capture);
        source.stop();
        assert!(source.next_chunk().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn stop_failure_is_reported_after_the_tail() {
        let (capture, _) = fake_capture(Script {
            on_start: tone(500),
            stop_error: Some("unplugged".into()),
            ..Script::default()
        });
        let source = start(&capture);
        source.stop();
        assert!(source.next_chunk().await.unwrap().is_some(), "tail first");
        assert_eq!(
            source.next_chunk().await.unwrap_err(),
            talkloft_core::AudioError::Stream("audio device error: unplugged".into())
        );
        assert!(source.next_chunk().await.unwrap().is_none());
    }

    /// core 의 사용법: 세션이 `next_chunk` 를 기다리는 동안 다른 작업이 `stop` 을 부른다.
    /// 정지 실패는 기다리던 쪽이 `None` 보다 먼저 받아야 한다(리뷰 F1 재현).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn waiting_reader_sees_stop_failure_before_none() {
        for round in 0..300 {
            let (capture, _) = fake_capture(Script {
                on_start: tone(500),
                stop_delay: Duration::from_millis(1),
                stop_error: Some("unplugged".into()),
                ..Script::default()
            });
            let source = Arc::new(start(&capture));
            let reader = {
                let source = Arc::clone(&source);
                tokio::spawn(async move {
                    let mut seen = Vec::new();
                    loop {
                        match source.next_chunk().await {
                            Ok(Some(_)) => seen.push("chunk"),
                            Ok(None) => break,
                            Err(_) => seen.push("error"),
                        }
                    }
                    seen
                })
            };
            tokio::time::sleep(Duration::from_millis(2)).await;
            let stopper = Arc::clone(&source);
            tokio::task::spawn_blocking(move || stopper.stop())
                .await
                .unwrap();
            let seen = reader.await.unwrap();
            assert_eq!(seen, vec!["chunk", "error"], "round {round}");
        }
    }

    /// 세션이 패닉·중단돼 `stop` 없이 소스를 버려도 다음 녹음을 시작할 수 있어야 한다(리뷰 F2).
    #[tokio::test]
    async fn dropping_without_stop_cancels_the_recording() {
        let (capture, script) = fake_capture(script(tone(500)));
        let source = start(&capture);
        drop(source);
        assert_eq!(script.lock().unwrap().stops, 1, "recorder must be stopped");

        let again = RecordingSource::start(&capture);
        assert!(again.is_ok(), "{:?}", again.err());
    }

    #[tokio::test]
    async fn dropping_after_stop_does_not_stop_twice() {
        let (capture, script) = fake_capture(script(tone(500)));
        let source = start(&capture);
        source.stop();
        drop(source);
        assert_eq!(script.lock().unwrap().stops, 1);
        assert!(RecordingSource::start(&capture).is_ok());
    }

    async fn drain(source: &dyn AudioSource) -> Vec<AudioChunk> {
        let mut chunks = Vec::new();
        while let Some(chunk) = source.next_chunk().await.unwrap() {
            chunks.push(chunk);
        }
        chunks
    }

    fn spans(chunks: &[AudioChunk]) -> Vec<(u64, u64, usize)> {
        chunks
            .iter()
            .map(|c| (c.start_ms, c.end_ms, c.pcm.len()))
            .collect()
    }

    /// `retry_last` 가 쓸 녹음 전체: 녹음 중 들어온 소리와 `stop` 때 흘려보낸 꼬리까지. 조각 스트림은 `stop`
    /// 과 똑같이 꼬리 조각을 내고 닫힌다.
    #[tokio::test]
    async fn stop_and_take_returns_the_whole_recording_and_ends_the_stream() {
        let (capture, script) = fake_capture(Script {
            on_start: two_phrases_and_a_tail(),
            tail: tone(300),
            ..Script::default()
        });
        let source = start(&capture);

        let finished = source.stop_and_take().unwrap();

        let expected = [two_phrases_and_a_tail(), tone(300)].concat();
        assert_eq!(finished.pcm.len(), expected.len());
        assert_eq!(&finished.pcm[..], &expected[..]);
        let chunks = drain(&source).await;
        assert_eq!(chunks.len(), 3, "{chunks:?}");
        assert_eq!(finished.chunk_count, 3);
        assert_eq!(script.lock().unwrap().stops, 1);
    }

    #[tokio::test]
    async fn stop_and_take_after_stop_is_not_recording() {
        let (capture, script) = fake_capture(script(tone(500)));
        let source = start(&capture);
        source.stop();
        assert!(matches!(
            source.stop_and_take(),
            Err(AudioError::NotRecording)
        ));
        source.stop();
        assert_eq!(script.lock().unwrap().stops, 1);
        assert!(RecordingSource::start(&capture).is_ok());
    }

    #[tokio::test]
    async fn stop_and_take_failure_is_returned_and_still_queued_after_the_tail() {
        let (capture, _) = fake_capture(Script {
            on_start: tone(500),
            stop_error: Some("unplugged".into()),
            ..Script::default()
        });
        let source = start(&capture);
        assert!(matches!(source.stop_and_take(), Err(AudioError::Device(_))));
        assert!(source.next_chunk().await.unwrap().is_some(), "tail first");
        assert!(source.next_chunk().await.is_err());
        assert!(source.next_chunk().await.unwrap().is_none());
    }

    /// 같은 VAD 설정이면 다시 자른 조각이 녹음 때 조각과 같다.
    #[tokio::test]
    async fn replay_cuts_the_same_chunks_as_the_live_recording() {
        let (capture, _) = fake_capture(Script {
            on_start: two_phrases_and_a_tail(),
            tail: tone(300),
            ..Script::default()
        });
        let source = start(&capture);
        let finished = source.stop_and_take().unwrap();
        let live = drain(&source).await;

        let replay = ReplaySource::new(&finished.pcm, energy_segmenter(), Some("Synthetic".into()));

        assert_eq!(replay.input_device().as_deref(), Some("Synthetic"));
        let replayed = drain(&replay).await;
        assert_eq!(spans(&replayed), spans(&live));
        assert!(replayed
            .iter()
            .zip(&live)
            .all(|(a, b)| a.pcm[..] == b.pcm[..]));
        // 다 낸 뒤에는 `stop` 없이도 계속 `None` 이다.
        assert!(replay.next_chunk().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn replay_of_silence_has_no_chunks() {
        let replay = ReplaySource::new(&silence(2000), energy_segmenter(), None);
        replay.stop();
        assert!(drain(&replay).await.is_empty());
    }

    #[test]
    fn input_device_is_the_device_actually_used() {
        let (capture, _) = fake_capture(Script::default());
        assert_eq!(start(&capture).input_device().as_deref(), Some("Synthetic"));
    }

    #[test]
    fn source_is_a_core_audio_source_object() {
        fn takes(_: Box<dyn AudioSource>) {}
        let (capture, _) = fake_capture(Script::default());
        takes(Box::new(start(&capture)));
    }
}
