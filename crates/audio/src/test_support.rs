//! 시험용: 마이크 대신 합성 신호를 내는 녹음기와 결정적 VAD.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::capture::{AudioCapture, Recorder, SessionFeed};
use crate::error::AudioError;
use crate::segment::{ChunkSegmenter, STT_SAMPLE_RATE};
use crate::vad::{smooth, VadFrame, VoiceActivityDetector};

/// RMS 문턱 VAD(30 ms 프레임). 합성 톤을 결정적으로 말소리로 본다.
pub(crate) struct EnergyVad;

impl VoiceActivityDetector for EnergyVad {
    fn push_frame<'a>(&'a mut self, frame: &'a [f32]) -> crate::handy::vad::Result<VadFrame<'a>> {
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

pub(crate) fn energy_segmenter() -> ChunkSegmenter {
    ChunkSegmenter::new(smooth(Box::new(EnergyVad), 400).unwrap(), 12_000).unwrap()
}

pub(crate) fn samples(ms: u64) -> usize {
    (ms * u64::from(STT_SAMPLE_RATE) / 1000) as usize
}

pub(crate) fn silence(ms: u64) -> Vec<f32> {
    vec![0.0; samples(ms)]
}

pub(crate) fn tone(ms: u64) -> Vec<f32> {
    (0..samples(ms))
        .map(|i| 0.5 * (i as f32 * 0.17).sin())
        .collect()
}

/// 가짜 녹음기가 할 일과 한 일.
#[derive(Default)]
pub(crate) struct Script {
    /// `start` 때 바로 넣는 소리(녹음 중에 들어온 소리).
    pub on_start: Vec<f32>,
    /// `stop` 때 넣는 소리. Handy 녹음기가 링 버퍼·리샘플러에서 흘려보내는 꼬리에 해당한다.
    pub tail: Vec<f32>,
    /// 꼬리를 넣은 뒤 `stop` 이 돌아오기까지 걸리는 시간.
    pub stop_delay: Duration,
    /// 있으면 `stop` 이 이 설명으로 실패한다.
    pub stop_error: Option<String>,
    /// 참이면 입력 스트림이 끊긴 것으로 보인다(장치를 뽑음).
    pub stream_lost: bool,
    pub starts: u32,
    pub stops: u32,
}

struct FakeRecorder {
    feed: Arc<Mutex<SessionFeed>>,
    script: Arc<Mutex<Script>>,
}

impl FakeRecorder {
    fn feed(&self, signal: &[f32]) {
        for piece in signal.chunks(480) {
            self.feed.lock().unwrap().feed(piece);
        }
    }
}

impl Recorder for FakeRecorder {
    fn ensure_open(&mut self) -> Result<(), AudioError> {
        Ok(())
    }

    fn start(&mut self) -> Result<(), AudioError> {
        let on_start = {
            let mut script = self.script.lock().unwrap();
            script.starts += 1;
            script.on_start.clone()
        };
        self.feed(&on_start);
        Ok(())
    }

    fn stop(&mut self) -> Result<Vec<f32>, AudioError> {
        let (tail, delay, error, mut all) = {
            let mut script = self.script.lock().unwrap();
            script.stops += 1;
            (
                script.tail.clone(),
                script.stop_delay,
                script.stop_error.clone(),
                script.on_start.clone(),
            )
        };
        self.feed(&tail);
        std::thread::sleep(delay);
        match error {
            Some(message) => Err(AudioError::Device(message)),
            None => {
                all.extend(tail);
                Ok(all)
            }
        }
    }

    fn stream_lost(&self) -> bool {
        self.script.lock().unwrap().stream_lost
    }

    fn close(&mut self) {}
}

/// 합성 녹음기를 단 `AudioCapture`. 장치 이름은 `Synthetic`.
pub(crate) fn fake_capture(script: Script) -> (Arc<Mutex<AudioCapture>>, Arc<Mutex<Script>>) {
    let feed = Arc::new(Mutex::new(SessionFeed::new(energy_segmenter())));
    let script = Arc::new(Mutex::new(script));
    let recorder = FakeRecorder {
        feed: Arc::clone(&feed),
        script: Arc::clone(&script),
    };
    let capture = AudioCapture::with_recorder(Box::new(recorder), "Synthetic".into(), feed);
    (Arc::new(Mutex::new(capture)), script)
}
