//! 마이크 녹음 → VAD 조각 스트림. core 의 `AudioSource` 를 이 타입에 붙인다(구현 1단계 작업 4·6).

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use talkloft_config::config_file::{AudioConfig, VadConfig};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;

use crate::device::resolve_input_device;
use crate::error::AudioError;
use crate::handy::{AudioRecorder, VadPolicy};
use crate::segment::{ChunkSegmenter, SpeechChunk};
use crate::vad::VadResources;

/// 녹음 중에 입력 스트림이 끊겼을 때 스트림에 넣는 오류의 설명.
const STREAM_LOST: &str = "input stream lost during recording";

/// 녹음 알약의 음량 표시용 주파수 대역별 크기(0~1, 16개). Handy 시각화 값 그대로다.
pub type LevelCallback = Arc<dyn Fn(Vec<f32>) + Send + Sync + 'static>;

type StreamItem = Result<SpeechChunk, AudioError>;

/// 녹음 하나의 조각을 순서대로 받는다. 녹음이 끝나거나 취소되면 `None` 으로 끝난다.
///
/// 녹음기 정지가 실패하면 꼬리 조각 다음, `None` 앞에 `Err` 가 한 번 온다. 오류를 채널 순서 안에
/// 두어야 다른 작업이 `stop` 하는 동안 기다리던 쪽이 오류보다 `None` 을 먼저 받는 일이 없다.
pub struct ChunkStream {
    rx: UnboundedReceiver<StreamItem>,
}

impl ChunkStream {
    pub async fn next(&mut self) -> Option<StreamItem> {
        self.rx.recv().await
    }

    /// async 가 아닌 곳(평가 실행기, 시험)에서 쓴다. tokio 런타임 스레드 안에서 부르면 안 된다.
    pub fn blocking_next(&mut self) -> Option<StreamItem> {
        self.rx.blocking_recv()
    }
}

/// `start` 결과.
pub struct ActiveRecording {
    pub chunks: ChunkStream,
    /// 녹음의 첫 소리(무음 포함)가 조각 나누기에 들어오면 한 번 신호가 온다. 블루투스·USB 장치는 스트림을
    /// 연 뒤에도 늦게 온다. async 에서는 `.await`, 그 밖에서는 `blocking_recv`·`try_recv` 로 받는다. 첫 소리
    /// 없이 녹음이 끝나거나 취소되면 오류(`RecvError`)로 끝난다.
    pub first_audio: oneshot::Receiver<()>,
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
    tx: Option<UnboundedSender<StreamItem>>,
    /// 이 녹음에 아직 소리가 들어오지 않았으면 있다. 첫 프레임에 꺼내 신호를 보낸다.
    first_audio: Option<oneshot::Sender<()>>,
    chunk_count: u32,
}

impl SessionFeed {
    pub(crate) fn new(segmenter: ChunkSegmenter) -> Self {
        Self {
            segmenter,
            tx: None,
            first_audio: None,
            chunk_count: 0,
        }
    }

    /// 녹음 하나를 시작한다. 둘째 값은 [`ActiveRecording::first_audio`] 다.
    pub(crate) fn begin(&mut self) -> (ChunkStream, oneshot::Receiver<()>) {
        self.segmenter.reset();
        self.chunk_count = 0;
        let (tx, rx) = unbounded_channel();
        self.tx = Some(tx);
        let (first_tx, first_rx) = oneshot::channel();
        self.first_audio = Some(first_tx);
        (ChunkStream { rx }, first_rx)
    }

    pub(crate) fn feed(&mut self, frame: &[f32]) {
        let Some(tx) = &self.tx else { return };
        if let Some(first_audio) = self.first_audio.take() {
            // 받는 쪽이 신호를 버렸어도(쓰지 않는 호출자) 녹음은 이어진다.
            let _ = first_audio.send(());
        }
        let count = &mut self.chunk_count;
        self.segmenter.push(frame, &mut |chunk| {
            *count += 1;
            // 받는 쪽이 먼저 끝났으면(취소) 버린다.
            let _ = tx.send(Ok(chunk));
        });
    }

    /// 마지막 조각을 내보내고, 녹음기 정지가 실패했으면 그 오류를 넣은 뒤 스트림을 닫는다.
    pub(crate) fn finish(&mut self, error: Option<AudioError>) -> u32 {
        self.first_audio = None;
        if let Some(tx) = self.tx.take() {
            let count = &mut self.chunk_count;
            self.segmenter.finish(&mut |chunk| {
                *count += 1;
                let _ = tx.send(Ok(chunk));
            });
            if let Some(error) = error {
                let _ = tx.send(Err(error));
            }
        }
        self.chunk_count
    }

    /// 남은 소리를 버리고 스트림을 닫는다. 이미 보낸 조각을 버리는 것은 core 몫이다(mvp.md 5번).
    pub(crate) fn cancel(&mut self) {
        self.tx = None;
        self.first_audio = None;
        self.segmenter.reset();
    }
}

fn lock(feed: &Mutex<SessionFeed>) -> std::sync::MutexGuard<'_, SessionFeed> {
    // 소비 스레드가 패닉해도 다음 녹음은 받을 수 있게 독(poison)을 무시한다.
    feed.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `AudioCapture` 가 쓰는 녹음기. 실제로는 Handy `AudioRecorder`(마이크) 하나뿐이고, 시험이 마이크 없이
/// `AudioCapture` 의 순서(녹음기가 꼬리를 흘려보낸 뒤 마지막 조각)를 보려고 trait 으로 뺐다.
///
/// 녹음기는 16 kHz 프레임을 열 때 받은 `SessionFeed` 에 넣는다. `stop` 은 남은 소리를 다 넣은 뒤에 돌아와야 한다.
pub(crate) trait Recorder: Send {
    /// 장치가 끊겼다 다시 꽂혀 스트림을 새로 만들어야 하면 만든다.
    fn ensure_open(&mut self) -> Result<(), AudioError>;
    fn start(&mut self) -> Result<(), AudioError>;
    fn stop(&mut self) -> Result<Vec<f32>, AudioError>;
    /// 스트림이 끊겨 다시 열어야 한다(장치가 빠짐, 콜백이 멈춤). `stop` 뒤에 보면 녹음 중에 끊겼는지다.
    fn stream_lost(&self) -> bool;
    fn close(&mut self);
}

struct MicRecorder {
    recorder: AudioRecorder,
    device: cpal::Device,
}

impl Recorder for MicRecorder {
    fn ensure_open(&mut self) -> Result<(), AudioError> {
        if self.recorder.needs_reopen() {
            // 장치가 빠졌다 다시 꽂힌 경우 등. Handy 녹음기의 open 은 이때 스트림을 새로 만든다.
            self.recorder
                .open(Some(self.device.clone()))
                .map_err(AudioError::from_recorder)?;
        }
        Ok(())
    }

    fn start(&mut self) -> Result<(), AudioError> {
        // Handy 녹음기의 첫 소리 신호는 동기 채널이라 쓰지 않는다. 같은 신호를 `SessionFeed` 가 첫 프레임에 낸다.
        self.recorder
            .start(VadPolicy::Disabled)
            .map(drop)
            .map_err(AudioError::from_recorder)
    }

    fn stop(&mut self) -> Result<Vec<f32>, AudioError> {
        // Handy 녹음기의 stop 은 링 버퍼와 리샘플러 꼬리까지 콜백으로 넘긴 뒤에 돌아온다.
        self.recorder.stop().map_err(AudioError::from_recorder)
    }

    fn stream_lost(&self) -> bool {
        self.recorder.needs_reopen()
    }

    fn close(&mut self) {
        let _ = self.recorder.close();
    }
}

/// 열린 마이크 스트림 하나. 열려 있는 동안 macOS 는 메뉴 막대에 마이크 표시를 띄우므로,
/// 계속 열어 둘지(첫 소리 지연 없음) 녹음할 때만 열지는 호출자(runtime)가 정한다.
pub struct AudioCapture {
    recorder: Box<dyn Recorder>,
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

        Ok(Self::with_recorder(
            Box::new(MicRecorder { recorder, device }),
            device_name,
            feed,
        ))
    }

    /// `recorder` 는 프레임을 `feed` 에 넣는다.
    pub(crate) fn with_recorder(
        recorder: Box<dyn Recorder>,
        device_name: String,
        feed: Arc<Mutex<SessionFeed>>,
    ) -> Self {
        Self {
            recorder,
            device_name,
            feed,
            recording: false,
        }
    }

    /// 실제로 녹음하는 장치 이름. 설정의 장치가 없으면 기본 장치 이름이다(기록 `input_device`, D-15).
    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    pub fn start(&mut self) -> Result<ActiveRecording, AudioError> {
        if self.recording {
            return Err(AudioError::AlreadyRecording);
        }
        self.recorder.ensure_open()?;
        let (chunks, first_audio) = lock(&self.feed).begin();
        match self.recorder.start() {
            Ok(()) => {
                self.recording = true;
                Ok(ActiveRecording {
                    chunks,
                    first_audio,
                })
            }
            Err(error) => {
                lock(&self.feed).cancel();
                Err(error)
            }
        }
    }

    /// 녹음 끝. 녹음기가 남은 소리를 다 흘려보낸 뒤 마지막 조각을 내고 스트림을 닫는다.
    /// 녹음기 정지가 실패하면 그 오류를 돌려주고, 같은 오류가 스트림의 꼬리 조각 다음에도 온다.
    ///
    /// 녹음 중에 입력 스트림이 끊겼으면(장치를 뽑음) 끊기기 전까지의 녹음을 돌려주고, 스트림에는 꼬리 조각
    /// 다음에 [`AudioError::Device`] 를 넣는다. core 는 그것을 끊긴 녹음으로 다룬다(D-30).
    pub fn stop(&mut self) -> Result<FinishedRecording, AudioError> {
        if !self.recording {
            return Err(AudioError::NotRecording);
        }
        self.recording = false;
        // 순서가 중요하다: 녹음기가 꼬리 소리를 다 넣은 뒤에야 마지막 조각을 자를 수 있다.
        let pcm = self.recorder.stop();
        let stream_error = match &pcm {
            Err(error) => Some(error.clone()),
            // 녹음을 시작할 때 끊긴 스트림은 다시 열었으므로, 지금 끊겨 있으면 녹음 중에 끊긴 것이다.
            Ok(_) if self.recorder.stream_lost() => {
                tracing::warn!("input stream lost during recording");
                Some(AudioError::Device(STREAM_LOST.into()))
            }
            Ok(_) => None,
        };
        let chunk_count = lock(&self.feed).finish(stream_error);
        let pcm = pcm?;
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
        self.recorder.stop().map(drop)
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        self.recorder.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::segment::ChunkBoundary;
    use crate::test_support::{fake_capture, silence, tone, Script};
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
        let (mut stream, _) = feed.begin();
        assert_eq!(feed.finish(None), 0);
        assert!(stream.blocking_next().is_none());
    }

    #[test]
    fn finish_sends_the_last_chunk_and_closes_the_stream() {
        let mut feed = always_voice_feed();
        let (mut stream, _) = feed.begin();
        for _ in 0..20 {
            feed.feed(&[0.5; 480]);
        }
        assert_eq!(feed.finish(None), 1);
        let chunk = stream.blocking_next().expect("final chunk").unwrap();
        assert_eq!(chunk.boundary, ChunkBoundary::Stop);
        assert_eq!(chunk.pcm.len(), 20 * 480);
        assert!(stream.blocking_next().is_none(), "stream must close");
    }

    #[test]
    fn cancel_closes_the_stream_without_a_final_chunk() {
        let mut feed = always_voice_feed();
        let (mut stream, _) = feed.begin();
        for _ in 0..20 {
            feed.feed(&[0.5; 480]);
        }
        feed.cancel();
        assert!(stream.blocking_next().is_none());
        // 취소 뒤에 들어온 소리는 다음 녹음에 섞이지 않는다.
        feed.feed(&[0.5; 480]);
        let (mut next, _) = feed.begin();
        assert_eq!(feed.finish(None), 0);
        assert!(next.blocking_next().is_none());
    }

    #[test]
    fn each_recording_starts_numbering_from_zero() {
        let mut feed = always_voice_feed();
        for _ in 0..2 {
            let (mut stream, _) = feed.begin();
            feed.feed(&[0.5; 480 * 10]);
            feed.finish(None);
            assert_eq!(stream.blocking_next().unwrap().unwrap().index, 0);
        }
    }

    #[tokio::test]
    async fn chunks_arrive_on_an_async_receiver() {
        let mut feed = always_voice_feed();
        let (mut stream, _) = feed.begin();
        feed.feed(&[0.5; 480 * 10]);
        feed.finish(None);
        assert!(stream.next().await.is_some());
        assert!(stream.next().await.is_none());
    }

    #[test]
    fn earshot_feed_ignores_silence() {
        let mut feed = feed();
        let (mut stream, _) = feed.begin();
        feed.feed(&vec![0.0; 16_000 * 2]);
        assert_eq!(feed.finish(None), 0);
        assert!(stream.blocking_next().is_none());
    }

    /// 정지 실패는 꼬리 조각 뒤, 스트림이 닫히기 전에 스트림 안에 있어야 한다. 그래야 기다리던 쪽이
    /// `None` 보다 먼저 받는다(리뷰 F1). 경합 없이 이 순서를 보는 시험이다.
    #[test]
    fn stop_failure_is_queued_after_the_tail_before_the_stream_closes() {
        let (capture, _) = fake_capture(Script {
            on_start: tone(500),
            stop_error: Some("unplugged".into()),
            ..Script::default()
        });
        let mut capture = capture.lock().unwrap();
        let mut recording = capture.start().unwrap();
        assert!(matches!(capture.stop(), Err(AudioError::Device(_))));
        assert!(matches!(recording.chunks.blocking_next(), Some(Ok(_))));
        assert!(matches!(
            recording.chunks.blocking_next(),
            Some(Err(AudioError::Device(_)))
        ));
        assert!(recording.chunks.blocking_next().is_none());
    }

    /// 녹음기는 `stop` 안에서 꼬리 소리를 흘려보낸다. 마지막 조각은 그 뒤에 잘라야 한다(리뷰 F5-R1).
    #[test]
    fn stop_cuts_the_last_chunk_after_the_recorder_flushes() {
        let (capture, _) = fake_capture(Script {
            on_start: [silence(300), tone(800)].concat(),
            tail: tone(300),
            ..Script::default()
        });
        let mut capture = capture.lock().unwrap();
        let mut recording = capture.start().unwrap();
        let finished = capture.stop().unwrap();
        let last = recording.chunks.blocking_next().unwrap().unwrap();
        assert_eq!(finished.chunk_count, 1);
        // 프리롤(300 ms 무음 일부)부터 꼬리 끝(1400 ms)까지.
        assert!(last.start_ms + last.duration_ms() + 30 >= 1400, "{last:?}");
        assert!(recording.chunks.blocking_next().is_none());
    }

    #[test]
    fn stop_and_cancel_free_the_capture_for_the_next_recording() {
        let (capture, _) = fake_capture(script_tone());
        let mut capture = capture.lock().unwrap();
        capture.start().unwrap();
        assert!(matches!(capture.start(), Err(AudioError::AlreadyRecording)));
        capture.stop().unwrap();
        capture.start().unwrap();
        capture.cancel().unwrap();
        assert!(capture.start().is_ok());
    }

    /// 첫 소리 신호는 녹음을 시작할 때가 아니라 소리가 처음 들어올 때 온다.
    #[test]
    fn first_audio_fires_on_the_first_frame_not_on_start() {
        let (capture, _) = fake_capture(Script {
            tail: silence(100),
            ..Script::default()
        });
        let mut capture = capture.lock().unwrap();
        let mut recording = capture.start().unwrap();
        assert!(matches!(
            recording.first_audio.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        // 가짜 녹음기는 `stop` 안에서 꼬리 소리를 넣는다. 무음도 첫 소리다.
        capture.stop().unwrap();
        assert!(recording.first_audio.try_recv().is_ok());
    }

    /// 소리가 한 번도 들어오지 않고 녹음이 끝나면 신호 대신 닫힘으로 끝난다(기다리던 쪽이 멈추지 않는다).
    #[test]
    fn first_audio_closes_when_the_recording_ends_silent() {
        let (capture, _) = fake_capture(Script::default());
        let mut capture = capture.lock().unwrap();
        let mut stopped = capture.start().unwrap();
        capture.stop().unwrap();
        assert!(matches!(
            stopped.first_audio.try_recv(),
            Err(oneshot::error::TryRecvError::Closed)
        ));
        let mut cancelled = capture.start().unwrap();
        capture.cancel().unwrap();
        assert!(matches!(
            cancelled.first_audio.try_recv(),
            Err(oneshot::error::TryRecvError::Closed)
        ));
    }

    /// async 쪽은 블로킹 없이 기다린다.
    #[tokio::test]
    async fn first_audio_can_be_awaited() {
        let (capture, _) = fake_capture(script_tone());
        let recording = capture.lock().unwrap().start().unwrap();
        recording.first_audio.await.unwrap();
    }

    /// 녹음 중에 장치가 빠지면 끊기기 전까지의 녹음은 돌려주고, 스트림은 꼬리 조각 뒤에 오류를 낸다.
    #[test]
    fn stream_lost_during_recording_is_reported_after_the_tail() {
        let (capture, script) = fake_capture(script_tone());
        let mut capture = capture.lock().unwrap();
        let mut recording = capture.start().unwrap();
        script.lock().unwrap().stream_lost = true;
        let finished = capture.stop().unwrap();
        assert_eq!(finished.pcm.len(), tone(500).len());
        assert!(matches!(recording.chunks.blocking_next(), Some(Ok(_))));
        assert!(matches!(
            recording.chunks.blocking_next(),
            Some(Err(AudioError::Device(message))) if message == STREAM_LOST
        ));
        assert!(recording.chunks.blocking_next().is_none());
    }

    fn script_tone() -> Script {
        Script {
            on_start: tone(500),
            ..Script::default()
        }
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
