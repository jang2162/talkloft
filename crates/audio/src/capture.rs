//! 마이크 녹음 → VAD 조각 스트림. core 의 `AudioSource` 를 이 타입에 붙인다(구현 1단계 작업 4·6).

use std::fmt;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};

use talkloft_config::config_file::{AudioConfig, VadConfig};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use crate::device::resolve_input_device;
use crate::error::AudioError;
use crate::handy::{AudioRecorder, VadPolicy};
use crate::segment::{ChunkSegmenter, SpeechChunk};
use crate::vad::VadResources;

/// 녹음 알약의 음량 표시용 주파수 대역별 크기(0~1, 16개). Handy 시각화 값 그대로다.
pub type LevelCallback = Arc<dyn Fn(Vec<f32>) + Send + Sync + 'static>;

/// 녹음 하나의 조각을 순서대로 받는다. 녹음이 끝나거나 취소되면 `None` 으로 끝난다.
pub struct ChunkStream {
    rx: UnboundedReceiver<SpeechChunk>,
}

impl ChunkStream {
    pub async fn next(&mut self) -> Option<SpeechChunk> {
        self.rx.recv().await
    }

    /// async 가 아닌 곳(평가 실행기, 시험)에서 쓴다. tokio 런타임 스레드 안에서 부르면 안 된다.
    pub fn blocking_next(&mut self) -> Option<SpeechChunk> {
        self.rx.blocking_recv()
    }
}

/// `start` 결과.
pub struct ActiveRecording {
    pub chunks: ChunkStream,
    /// 장치가 첫 샘플을 보내면 한 번 신호가 온다. 블루투스·USB 장치는 스트림을 연 뒤에도 늦게 온다.
    pub first_audio: mpsc::Receiver<()>,
}

/// `stop` 결과. 메모리에만 있다 — 디스크에 쓰는 것은 `keep_audio` 를 켠 호출자만 한다(구현 안내 규칙 4).
pub struct FinishedRecording {
    /// VAD 를 거치지 않은 녹음 전체(16 kHz 모노). 최근 오디오 보관(D-17)용.
    pub pcm: Arc<[f32]>,
    pub chunk_count: u32,
}

impl fmt::Debug for FinishedRecording {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FinishedRecording")
            .field("samples", &self.pcm.len())
            .field("chunk_count", &self.chunk_count)
            .finish()
    }
}

/// 녹음기 소비 스레드와 호출자 사이에서 녹음 하나의 조각 나누기를 맡는다.
pub(crate) struct SessionFeed {
    segmenter: ChunkSegmenter,
    tx: Option<UnboundedSender<SpeechChunk>>,
    chunk_count: u32,
}

impl SessionFeed {
    pub(crate) fn new(segmenter: ChunkSegmenter) -> Self {
        Self {
            segmenter,
            tx: None,
            chunk_count: 0,
        }
    }

    pub(crate) fn begin(&mut self) -> ChunkStream {
        self.segmenter.reset();
        self.chunk_count = 0;
        let (tx, rx) = unbounded_channel();
        self.tx = Some(tx);
        ChunkStream { rx }
    }

    pub(crate) fn feed(&mut self, frame: &[f32]) {
        let Some(tx) = &self.tx else { return };
        let count = &mut self.chunk_count;
        self.segmenter.push(frame, &mut |chunk| {
            *count += 1;
            // 받는 쪽이 먼저 끝났으면(취소) 버린다.
            let _ = tx.send(chunk);
        });
    }

    /// 마지막 조각을 내보내고 스트림을 닫는다.
    pub(crate) fn finish(&mut self) -> u32 {
        if let Some(tx) = self.tx.take() {
            let count = &mut self.chunk_count;
            self.segmenter.finish(&mut |chunk| {
                *count += 1;
                let _ = tx.send(chunk);
            });
        }
        self.chunk_count
    }

    /// 남은 소리를 버리고 스트림을 닫는다. 이미 보낸 조각을 버리는 것은 core 몫이다(mvp.md 5번).
    pub(crate) fn cancel(&mut self) {
        self.tx = None;
        self.segmenter.reset();
    }
}

fn lock(feed: &Mutex<SessionFeed>) -> std::sync::MutexGuard<'_, SessionFeed> {
    // 소비 스레드가 패닉해도 다음 녹음은 받을 수 있게 독(poison)을 무시한다.
    feed.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 열린 마이크 스트림 하나. 열려 있는 동안 macOS 는 메뉴 막대에 마이크 표시를 띄우므로,
/// 계속 열어 둘지(첫 소리 지연 없음) 녹음할 때만 열지는 호출자(runtime)가 정한다.
pub struct AudioCapture {
    recorder: AudioRecorder,
    device: cpal::Device,
    device_name: String,
    feed: Arc<Mutex<SessionFeed>>,
    recording: bool,
}

impl AudioCapture {
    /// 장치를 찾아 스트림을 연다. 처음 열 때 macOS 마이크 권한 창이 뜰 수 있다.
    pub fn open(
        audio: &AudioConfig,
        vad: &VadConfig,
        resources: &VadResources,
        levels: Option<LevelCallback>,
    ) -> Result<Self, AudioError> {
        let segmenter = ChunkSegmenter::from_config(vad, resources)?;
        let (device, device_name) = resolve_input_device(audio)?;
        let feed = Arc::new(Mutex::new(SessionFeed::new(segmenter)));

        let frames = Arc::clone(&feed);
        // VAD 는 녹음기 안이 아니라 조각 나누기에서 돈다. 쉼 지점을 알아야 조각을 자를 수 있는데,
        // 녹음기의 VAD 는 말소리 프레임만 넘기고 쉼은 알려 주지 않는다.
        let mut recorder = AudioRecorder::new()
            .map_err(AudioError::from_recorder)?
            .with_audio_callback(move |frame| lock(&frames).feed(frame));
        if let Some(levels) = levels {
            recorder = recorder.with_level_callback(move |buckets| levels(buckets));
        }
        recorder
            .open(Some(device.clone()))
            .map_err(AudioError::from_recorder)?;
        tracing::info!(input_device = %device_name, "audio capture opened");

        Ok(Self {
            recorder,
            device,
            device_name,
            feed,
            recording: false,
        })
    }

    /// 실제로 녹음하는 장치 이름. 설정의 장치가 없으면 기본 장치 이름이다(기록 `input_device`, D-15).
    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    pub fn start(&mut self) -> Result<ActiveRecording, AudioError> {
        if self.recording {
            return Err(AudioError::AlreadyRecording);
        }
        if self.recorder.needs_reopen() {
            // 장치가 빠졌다 다시 꽂힌 경우 등. Handy 녹음기의 open 은 이때 스트림을 새로 만든다.
            self.recorder
                .open(Some(self.device.clone()))
                .map_err(AudioError::from_recorder)?;
        }
        let chunks = lock(&self.feed).begin();
        match self.recorder.start(VadPolicy::Disabled) {
            Ok(first_audio) => {
                self.recording = true;
                Ok(ActiveRecording {
                    chunks,
                    first_audio,
                })
            }
            Err(error) => {
                lock(&self.feed).cancel();
                Err(AudioError::from_recorder(error))
            }
        }
    }

    /// 녹음 끝. 녹음기가 남은 소리를 다 흘려보낸 뒤 마지막 조각을 내고 스트림을 닫는다.
    pub fn stop(&mut self) -> Result<FinishedRecording, AudioError> {
        if !self.recording {
            return Err(AudioError::NotRecording);
        }
        self.recording = false;
        // Handy 녹음기의 stop 은 링 버퍼와 리샘플러 꼬리까지 콜백으로 넘긴 뒤에 돌아온다.
        let pcm = self.recorder.stop();
        let chunk_count = lock(&self.feed).finish();
        let pcm = pcm.map_err(AudioError::from_recorder)?;
        Ok(FinishedRecording {
            pcm: pcm.into(),
            chunk_count,
        })
    }

    /// 녹음 취소. 마지막 조각을 내지 않고 스트림을 닫는다.
    pub fn cancel(&mut self) -> Result<(), AudioError> {
        if !self.recording {
            return Err(AudioError::NotRecording);
        }
        self.recording = false;
        lock(&self.feed).cancel();
        self.recorder
            .stop()
            .map(drop)
            .map_err(AudioError::from_recorder)
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        let _ = self.recorder.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::segment::ChunkBoundary;
    use crate::vad::{build_detector, VadResources};
    use talkloft_config::config_file::VadBackend;

    /// 실제 백엔드(Earshot)를 쓰는 조각 나누기.
    fn feed() -> SessionFeed {
        let config = VadConfig {
            backend: VadBackend::Earshot,
            ..VadConfig::default()
        };
        let detector = build_detector(&config, &VadResources::default()).unwrap();
        SessionFeed::new(ChunkSegmenter::new(detector, config.max_chunk_ms).unwrap())
    }

    /// 모든 프레임을 말소리로 보는 VAD. 스트림 수명만 볼 때 쓴다.
    fn always_voice_feed() -> SessionFeed {
        struct Always;
        impl crate::vad::VoiceActivityDetector for Always {
            fn push_frame<'a>(
                &'a mut self,
                frame: &'a [f32],
            ) -> crate::handy::vad::Result<crate::vad::VadFrame<'a>> {
                Ok(crate::vad::VadFrame::Speech(frame))
            }
            fn frame_samples(&self) -> usize {
                480
            }
        }
        let detector = crate::vad::smooth(Box::new(Always), 400).unwrap();
        SessionFeed::new(ChunkSegmenter::new(detector, 12_000).unwrap())
    }

    #[test]
    fn frames_before_begin_are_ignored() {
        let mut feed = always_voice_feed();
        feed.feed(&[0.5; 480]);
        let mut stream = feed.begin();
        assert_eq!(feed.finish(), 0);
        assert!(stream.blocking_next().is_none());
    }

    #[test]
    fn finish_sends_the_last_chunk_and_closes_the_stream() {
        let mut feed = always_voice_feed();
        let mut stream = feed.begin();
        for _ in 0..20 {
            feed.feed(&[0.5; 480]);
        }
        assert_eq!(feed.finish(), 1);
        let chunk = stream.blocking_next().expect("final chunk");
        assert_eq!(chunk.boundary, ChunkBoundary::Stop);
        assert_eq!(chunk.pcm.len(), 20 * 480);
        assert!(stream.blocking_next().is_none(), "stream must close");
    }

    #[test]
    fn cancel_closes_the_stream_without_a_final_chunk() {
        let mut feed = always_voice_feed();
        let mut stream = feed.begin();
        for _ in 0..20 {
            feed.feed(&[0.5; 480]);
        }
        feed.cancel();
        assert!(stream.blocking_next().is_none());
        // 취소 뒤에 들어온 소리는 다음 녹음에 섞이지 않는다.
        feed.feed(&[0.5; 480]);
        let mut next = feed.begin();
        assert_eq!(feed.finish(), 0);
        assert!(next.blocking_next().is_none());
    }

    #[test]
    fn each_recording_starts_numbering_from_zero() {
        let mut feed = always_voice_feed();
        for _ in 0..2 {
            let mut stream = feed.begin();
            feed.feed(&[0.5; 480 * 10]);
            feed.finish();
            assert_eq!(stream.blocking_next().unwrap().index, 0);
        }
    }

    #[tokio::test]
    async fn chunks_arrive_on_an_async_receiver() {
        let mut feed = always_voice_feed();
        let mut stream = feed.begin();
        feed.feed(&[0.5; 480 * 10]);
        feed.finish();
        assert!(stream.next().await.is_some());
        assert!(stream.next().await.is_none());
    }

    #[test]
    fn earshot_feed_ignores_silence() {
        let mut feed = feed();
        let mut stream = feed.begin();
        feed.feed(&vec![0.0; 16_000 * 2]);
        assert_eq!(feed.finish(), 0);
        assert!(stream.blocking_next().is_none());
    }

    #[test]
    fn capture_types_can_move_across_threads() {
        fn assert_send<T: Send>() {}
        assert_send::<AudioCapture>();
        assert_send::<ChunkStream>();
        assert_send::<FinishedRecording>();
    }

    #[test]
    fn finished_recording_debug_has_no_samples() {
        let rec = FinishedRecording {
            pcm: vec![0.987_654_f32; 3].into(),
            chunk_count: 1,
        };
        let text = format!("{rec:?}");
        assert!(!text.contains("0.987"), "{text}");
    }
}
