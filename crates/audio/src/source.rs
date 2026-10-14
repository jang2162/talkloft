//! core 의 `AudioSource`(객체 하나 = 녹음 하나) 구현.

use std::sync::{mpsc, Arc, Mutex, PoisonError};

use talkloft_core::{async_trait, AudioChunk, AudioSource};

use crate::capture::{AudioCapture, ChunkStream};
use crate::error::AudioError;
use crate::segment::SpeechChunk;

type Stopper = Box<dyn FnOnce() -> Result<(), AudioError> + Send>;

/// 녹음 하나. `AudioCapture` 가 연 마이크 스트림에서 조각을 받는다.
///
/// `stop` 은 녹음기를 멈추고 꼬리 조각을 채널에 넣은 뒤 채널을 닫는다. 그래서 `next_chunk` 는
/// `stop` 전까지는 쉼·최대 길이로 자른 조각을, `stop` 뒤에는 꼬리 조각 하나를 내고 `None` 으로 끝난다.
pub struct RecordingSource {
    chunks: tokio::sync::Mutex<ChunkStream>,
    input_device: Option<String>,
    stopper: Mutex<Option<Stopper>>,
    /// `stop` 이 실패하면 여기 두었다가 스트림이 끝날 때 `next_chunk` 가 돌려준다.
    stop_error: Mutex<Option<AudioError>>,
}

impl RecordingSource {
    /// 녹음을 시작한다. 두 번째 값은 장치가 첫 샘플을 보내면 한 번 신호가 온다(녹음 알약 표시용).
    ///
    /// `capture` 는 녹음이 끝날 때까지 이 객체가 함께 쥔다. 같은 `AudioCapture` 로 녹음이 진행 중이면
    /// `AudioError::AlreadyRecording` 이다.
    pub fn start(
        capture: &Arc<Mutex<AudioCapture>>,
    ) -> Result<(Self, mpsc::Receiver<()>), AudioError> {
        let mut guard = capture.lock().unwrap_or_else(PoisonError::into_inner);
        let recording = guard.start()?;
        let input_device = Some(guard.device_name().to_owned());
        drop(guard);
        let capture = Arc::clone(capture);
        let stopper: Stopper = Box::new(move || {
            capture
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .stop()
                .map(drop)
        });
        Ok((
            Self::new(recording.chunks, input_device, stopper),
            recording.first_audio,
        ))
    }

    fn new(chunks: ChunkStream, input_device: Option<String>, stopper: Stopper) -> Self {
        Self {
            chunks: tokio::sync::Mutex::new(chunks),
            input_device,
            stopper: Mutex::new(Some(stopper)),
            stop_error: Mutex::new(None),
        }
    }
}

fn to_core_chunk(chunk: SpeechChunk) -> AudioChunk {
    let end_ms = chunk.start_ms + chunk.duration_ms();
    AudioChunk {
        pcm: chunk.pcm,
        start_ms: chunk.start_ms,
        end_ms,
    }
}

#[async_trait]
impl AudioSource for RecordingSource {
    fn input_device(&self) -> Option<String> {
        self.input_device.clone()
    }

    async fn next_chunk(&self) -> Result<Option<AudioChunk>, talkloft_core::AudioError> {
        if let Some(chunk) = self.chunks.lock().await.next().await {
            return Ok(Some(to_core_chunk(chunk)));
        }
        // 스트림이 닫힌 뒤 한 번만 정지 실패를 알리고, 그 다음부터는 `None` 이다.
        match self
            .stop_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            Some(error) => Err(talkloft_core::AudioError::Stream(error.to_string())),
            None => Ok(None),
        }
    }

    fn stop(&self) {
        let stopper = self
            .stopper
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(stop) = stopper {
            if let Err(error) = stop() {
                tracing::warn!(%error, "recording stop failed");
                *self
                    .stop_error
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Some(error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::capture::SessionFeed;
    use crate::segment::{ChunkSegmenter, STT_SAMPLE_RATE};
    use crate::vad::{smooth, VadFrame, VoiceActivityDetector};

    /// RMS 문턱 VAD(30 ms 프레임). 합성 톤을 결정적으로 말소리로 본다.
    struct EnergyVad;

    impl VoiceActivityDetector for EnergyVad {
        fn push_frame<'a>(
            &'a mut self,
            frame: &'a [f32],
        ) -> crate::handy::vad::Result<VadFrame<'a>> {
            let rms = (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt();
            Ok(if rms > 0.05 {
                VadFrame::Speech(frame)
            } else {
                VadFrame::Noise
            })
        }

        fn frame_samples(&self) -> usize {
            480
        }
    }

    fn samples(ms: u64) -> usize {
        (ms * u64::from(STT_SAMPLE_RATE) / 1000) as usize
    }

    fn silence(ms: u64) -> Vec<f32> {
        vec![0.0; samples(ms)]
    }

    fn tone(ms: u64) -> Vec<f32> {
        (0..samples(ms))
            .map(|i| 0.5 * (i as f32 * 0.17).sin())
            .collect()
    }

    /// 마이크 대신 합성 신호를 넣는 녹음. `stop` 은 `AudioCapture::stop` 처럼 꼬리를 내고 스트림을 닫는다.
    fn synthetic(signal: &[f32]) -> RecordingSource {
        let segmenter =
            ChunkSegmenter::new(smooth(Box::new(EnergyVad), 400).unwrap(), 12_000).unwrap();
        let feed = Arc::new(Mutex::new(SessionFeed::new(segmenter)));
        let chunks = feed.lock().unwrap().begin();
        for piece in signal.chunks(480) {
            feed.lock().unwrap().feed(piece);
        }
        let stopper: Stopper = Box::new(move || {
            feed.lock().unwrap().finish();
            Ok(())
        });
        RecordingSource::new(chunks, Some("Synthetic".into()), stopper)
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

    #[tokio::test]
    async fn chunks_come_in_recording_order_then_tail_after_stop_then_none() {
        let source = synthetic(&two_phrases_and_a_tail());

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

    #[tokio::test]
    async fn stop_can_be_called_twice() {
        let source = synthetic(&tone(500));
        source.stop();
        source.stop();
        assert!(source.next_chunk().await.unwrap().is_some());
        assert!(source.next_chunk().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn silence_only_ends_with_none() {
        let source = synthetic(&silence(2000));
        source.stop();
        assert!(source.next_chunk().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn stop_failure_is_reported_after_the_stream_ends() {
        let feed = {
            let segmenter =
                ChunkSegmenter::new(smooth(Box::new(EnergyVad), 400).unwrap(), 12_000).unwrap();
            Arc::new(Mutex::new(SessionFeed::new(segmenter)))
        };
        let chunks = feed.lock().unwrap().begin();
        let stopper: Stopper = Box::new(move || {
            feed.lock().unwrap().finish();
            Err(AudioError::Device("unplugged".into()))
        });
        let source = RecordingSource::new(chunks, None, stopper);
        source.stop();
        let error = source.next_chunk().await.unwrap_err();
        assert_eq!(
            error,
            talkloft_core::AudioError::Stream("audio device error: unplugged".into())
        );
        assert!(source.next_chunk().await.unwrap().is_none());
    }

    #[test]
    fn input_device_is_the_device_actually_used() {
        assert_eq!(synthetic(&[]).input_device().as_deref(), Some("Synthetic"));
    }

    #[test]
    fn source_is_a_core_audio_source_object() {
        fn takes(_: Box<dyn AudioSource>) {}
        takes(Box::new(synthetic(&[])));
    }
}
