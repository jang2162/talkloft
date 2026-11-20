//! WAV 재생 오디오 입력 (evaluation.md 「채점 도구」 실행 모드).
//!
//! 녹음된 PCM 을 마이크 대신 흘려 core 의 [`AudioSource`] 로 낸다. 조각 나누기는 [`Segmenter`] 로 받는다 —
//! 앱과 같은 `talkloft_audio::ChunkSegmenter` 를 CLI 가 넣는다. eval 은 core 만 알고 audio(cpal)를
//! 모른다(workspace.md 의존 화살표, Linux CI).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use talkloft_core::{AudioChunk, AudioError, AudioSource, async_trait};
use tokio::sync::{Mutex, Notify, mpsc, oneshot};
use tokio::time::Instant;

use crate::audio::SAMPLE_RATE;

/// 16 kHz PCM 을 VAD 조각으로 나누는 것. 녹음 하나에 하나를 새로 만든다.
pub trait Segmenter: Send {
    /// 길이와 상관없이 이어 넣는다. 조각이 끝날 때마다 `emit` 을 부른다.
    fn push(&mut self, pcm: &[f32], emit: &mut dyn FnMut(AudioChunk));
    /// 녹음 끝. 만들던 조각을 내보낸다.
    fn finish(&mut self, emit: &mut dyn FnMut(AudioChunk));
}

/// 실행 모드. `items.jsonl` 의 `run.mode` 값은 [`PlaybackMode::as_str`] 와 같다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackMode {
    /// 한 번에 넣는다. 정확도만 볼 때 쓴다.
    Fast,
    /// 실제 시간 속도로 흘린다. 녹음 중 조각 전사와 꼬리 지연을 재현한다.
    Realtime,
}

impl PlaybackMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Realtime => "realtime",
        }
    }
}

/// 한 번에 넣는 PCM 길이. 마이크 콜백 한 번 분량쯤이다. 실시간 모드의 시간 해상도가 이 길이다.
pub const FEED_MS: u64 = 10;
const FEED_SAMPLES: usize = (SAMPLE_RATE as u64 * FEED_MS / 1000) as usize;

/// 재생 하나. [`PlaybackSource::start`] 로 만든다.
pub struct PlaybackSource {
    rx: Mutex<mpsc::UnboundedReceiver<AudioChunk>>,
    stop: Arc<Stop>,
}

#[derive(Default)]
struct Stop {
    set: AtomicBool,
    notify: Notify,
}

impl Stop {
    fn set(&self) {
        self.set.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    fn is_set(&self) -> bool {
        self.set.load(Ordering::SeqCst)
    }

    async fn wait(&self) {
        loop {
            let notified = self.notify.notified();
            if self.is_set() {
                return;
            }
            notified.await;
        }
    }
}

impl PlaybackSource {
    /// 재생을 시작한다. 돌려주는 수신기는 오디오를 끝까지 흘린 시각을 받는다 — 앱에서 키를 뗀 순간에
    /// 해당한다. 그 뒤 [`AudioSource::stop`] 이 오면 남은 조각을 내보내고 닫는다.
    pub fn start(
        pcm: Arc<[f32]>,
        segmenter: Box<dyn Segmenter>,
        mode: PlaybackMode,
    ) -> (Arc<Self>, oneshot::Receiver<Instant>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let (played_tx, played_rx) = oneshot::channel();
        let stop = Arc::new(Stop::default());
        tokio::spawn(feed(pcm, segmenter, mode, tx, Arc::clone(&stop), played_tx));
        let source = Arc::new(Self {
            rx: Mutex::new(rx),
            stop,
        });
        (source, played_rx)
    }
}

#[async_trait]
impl AudioSource for PlaybackSource {
    fn input_device(&self) -> Option<String> {
        None
    }

    async fn next_chunk(&self) -> Result<Option<AudioChunk>, AudioError> {
        Ok(self.rx.lock().await.recv().await)
    }

    fn stop(&self) {
        self.stop.set();
    }
}

async fn feed(
    pcm: Arc<[f32]>,
    mut segmenter: Box<dyn Segmenter>,
    mode: PlaybackMode,
    tx: mpsc::UnboundedSender<AudioChunk>,
    stop: Arc<Stop>,
    played: oneshot::Sender<Instant>,
) {
    let mut emit = |chunk: AudioChunk| {
        let _ = tx.send(chunk);
    };
    let started = Instant::now();
    let mut fed = 0u64;
    for block in pcm.chunks(FEED_SAMPLES) {
        if stop.is_set() {
            break;
        }
        fed += block.len() as u64;
        if mode == PlaybackMode::Realtime {
            // 블록은 그 길이만큼 녹음된 뒤에 들어온다. 시작 시각 기준으로 재야 잠이 밀려도 쌓이지 않는다.
            let at = Duration::from_micros(fed * 1_000_000 / u64::from(SAMPLE_RATE));
            tokio::time::sleep_until(started + at).await;
            // 그 사이 멈췄으면 이 블록은 녹음되지 않은 것이다.
            if stop.is_set() {
                break;
            }
        }
        segmenter.push(block, &mut emit);
    }
    let _ = played.send(Instant::now());
    stop.wait().await;
    segmenter.finish(&mut emit);
}

/// 시험용: 정해진 길이마다 자르는 조각 나누기.
#[cfg(test)]
pub(crate) struct FixedSegmenter {
    pub chunk_samples: usize,
    pub current: Vec<f32>,
    pub start: u64,
}

#[cfg(test)]
impl Segmenter for FixedSegmenter {
    fn push(&mut self, pcm: &[f32], emit: &mut dyn FnMut(AudioChunk)) {
        for &s in pcm {
            self.current.push(s);
            if self.current.len() == self.chunk_samples {
                self.flush(emit);
            }
        }
    }

    fn finish(&mut self, emit: &mut dyn FnMut(AudioChunk)) {
        if !self.current.is_empty() {
            self.flush(emit);
        }
    }
}

#[cfg(test)]
impl FixedSegmenter {
    fn flush(&mut self, emit: &mut dyn FnMut(AudioChunk)) {
        let pcm: Arc<[f32]> = std::mem::take(&mut self.current).into();
        let len = pcm.len() as u64;
        let start_ms = crate::audio::samples_to_ms(self.start);
        self.start += len;
        emit(AudioChunk {
            pcm,
            start_ms,
            end_ms: crate::audio::samples_to_ms(self.start),
            weak: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segmenter(chunk_ms: u64) -> Box<dyn Segmenter> {
        Box::new(FixedSegmenter {
            chunk_samples: (chunk_ms * 16) as usize,
            current: Vec::new(),
            start: 0,
        })
    }

    async fn drain(source: &PlaybackSource) -> Vec<(u64, u64, Instant)> {
        let mut out = Vec::new();
        while let Some(c) = source.next_chunk().await.unwrap() {
            out.push((c.start_ms, c.end_ms, Instant::now()));
        }
        out
    }

    #[tokio::test(start_paused = true)]
    async fn realtime_releases_chunks_as_the_audio_plays() {
        let pcm: Arc<[f32]> = vec![0.1; 16 * 2_500].into();
        let t0 = Instant::now();
        let (source, played) = PlaybackSource::start(pcm, segmenter(1_000), PlaybackMode::Realtime);

        let first = source.next_chunk().await.unwrap().unwrap();
        assert_eq!((first.start_ms, first.end_ms), (0, 1_000));
        assert_eq!(Instant::now() - t0, Duration::from_secs(1));

        let played_at = played.await.unwrap();
        assert_eq!(played_at - t0, Duration::from_millis(2_500));
        // 키를 떼기 전에는 꼬리 조각을 내지 않는다.
        let second = source.next_chunk().await.unwrap().unwrap();
        assert_eq!((second.start_ms, second.end_ms), (1_000, 2_000));
        source.stop();
        let rest = drain(&source).await;
        assert_eq!(
            rest.iter().map(|c| (c.0, c.1)).collect::<Vec<_>>(),
            vec![(2_000, 2_500)]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn fast_mode_does_not_wait_for_the_clock() {
        let pcm: Arc<[f32]> = vec![0.1; 16 * 2_500].into();
        let t0 = Instant::now();
        let (source, played) = PlaybackSource::start(pcm, segmenter(1_000), PlaybackMode::Fast);

        let played_at = played.await.unwrap();
        source.stop();
        let chunks = drain(&source).await;

        assert_eq!(played_at, t0);
        assert_eq!(
            chunks.iter().map(|c| (c.0, c.1)).collect::<Vec<_>>(),
            vec![(0, 1_000), (1_000, 2_000), (2_000, 2_500)]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn stop_during_playback_ends_early() {
        let pcm: Arc<[f32]> = vec![0.1; 16 * 10_000].into();
        let t0 = Instant::now();
        let (source, played) = PlaybackSource::start(pcm, segmenter(1_000), PlaybackMode::Realtime);
        tokio::time::sleep(Duration::from_millis(1_505)).await;
        source.stop();

        let played_at = played.await.unwrap();
        let chunks = drain(&source).await;

        assert!(played_at - t0 < Duration::from_millis(1_600));
        assert_eq!(
            chunks.iter().map(|c| (c.0, c.1)).collect::<Vec<_>>(),
            vec![(0, 1_000), (1_000, 1_500)]
        );
    }
}
