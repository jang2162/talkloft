//! 16 kHz 모노 PCM 을 VAD 조각으로 나눈다(mvp.md 「스트리밍 (VAD 조각 전사)」).
//!
//! 마이크 녹음(`AudioCapture`)이 쓰고, 마이크 없이 PCM 을 넣어도 되므로 평가의 실시간 재생에도 쓴다.

use std::fmt;
use std::sync::Arc;

use talkloft_config::config_file::VadConfig;
use talkloft_core::WeakChunk;

use crate::error::AudioError;
use crate::handy::constants::WHISPER_SAMPLE_RATE;
use crate::vad::{build_detector, VadFrame, VadResources, VoiceActivityDetector};

/// STT 입력 형식의 샘플레이트. `SttRequest::pcm` 과 같다(providers.md).
pub const STT_SAMPLE_RATE: u32 = WHISPER_SAMPLE_RATE;

/// 조각이 왜 끝났는가. 트레이스와 D-13 평가에서 강제 분할 비율을 볼 때 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChunkBoundary {
    /// `pause_ms` 이상 쉬었다.
    Pause,
    /// 쉼 없이 `max_chunk_ms` 에 닿아 가장 조용한 지점에서 잘랐다.
    MaxLength,
    /// 녹음이 끝나 남은 것을 내보냈다.
    Stop,
}

/// VAD 조각 하나. 16 kHz 모노이고 앞에 프리롤, 뒤에 쉼 일부가 붙어 있다.
#[derive(Clone)]
pub struct SpeechChunk {
    /// 녹음 안에서 0부터 매기는 순서.
    pub index: u32,
    pub pcm: Arc<[f32]>,
    /// 녹음 시작부터 이 조각 첫 샘플까지의 시간.
    pub start_ms: u64,
    pub boundary: ChunkBoundary,
    /// 말소리가 아닌 약한 조각이면 그 판정([`judge_chunk`], D-67). 조각은 그대로 내고, STT 에 보내지 않는 것은
    /// core 의 전사기 몫이다.
    pub weak: Option<WeakChunk>,
}

impl SpeechChunk {
    pub fn duration_ms(&self) -> u64 {
        samples_to_ms(self.pcm.len() as u64)
    }
}

// 오디오는 어떤 로그에도 남기지 않는다(logging.md). derive 하면 `{:?}` 가 샘플을 전부 찍는다.
impl fmt::Debug for SpeechChunk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpeechChunk")
            .field("index", &self.index)
            .field("samples", &self.pcm.len())
            .field("start_ms", &self.start_ms)
            .field("boundary", &self.boundary)
            .field("weak", &self.weak)
            .finish()
    }
}

impl From<SpeechChunk> for talkloft_core::AudioChunk {
    fn from(chunk: SpeechChunk) -> Self {
        let end_ms = chunk.start_ms + chunk.duration_ms();
        Self {
            pcm: chunk.pcm,
            start_ms: chunk.start_ms,
            end_ms,
            weak: chunk.weak,
        }
    }
}

/// 조각의 가장 큰 30 ms RMS 가 이 값 미만이면 약한 조각이다(D-67). 마이크 스트림을 열 때의 과도음(-75~-118 dBFS)과
/// 말소리(-29~-30 dBFS, 작게 말한 필러 -41 dBFS) 사이에 둔다. 앱 내장값이다 — 설정에 두지 않는다(D-29 의 기준값 선례).
pub const WEAK_CHUNK_MIN_PEAK_DBFS: f32 = -60.0;

/// RMS 가 0 일 때의 dBFS. 로그(-∞)를 JSON 에 쓸 수 없어 바닥을 둔다.
const SILENT_DBFS: f32 = -200.0;

/// 조각을 STT 에 보낼지 가른다(D-67). `peak_rms_dbfs` 는 조각의 가장 큰 30 ms RMS([`peak_rms_dbfs`])다. 말소리면
/// `None`, [`WEAK_CHUNK_MIN_PEAK_DBFS`] 미만이면 그 수치를 담은 판정이다. VAD 확률은 보지 않는다 — 작게 말한 필러도
/// 확률이 0.5 아래일 수 있다(D-67 「검토한 대안」).
pub fn judge_chunk(peak_rms_dbfs: f32) -> Option<WeakChunk> {
    judge_chunk_below(peak_rms_dbfs, WEAK_CHUNK_MIN_PEAK_DBFS)
}

/// [`judge_chunk`] 와 같되 문턱을 받는다. 플레이그라운드의 약한 조각 문턱 실험(D-69)만 내장값이 아닌 값을 준다 — 설정
/// 키가 아니고 저장하지도 않는다(D-67 「설정 키 없음」).
pub fn judge_chunk_below(peak_rms_dbfs: f32, min_peak_dbfs: f32) -> Option<WeakChunk> {
    (peak_rms_dbfs < min_peak_dbfs).then_some(WeakChunk { peak_rms_dbfs })
}

/// 조각 앞에서부터 30 ms(480 샘플) 창으로 나눈 RMS 중 가장 큰 값(dBFS, 1.0 이 0 dBFS). 끝의 모자란 창은 있는
/// 샘플로 잰다. 빈 조각이나 디지털 무음이면 -200 이다.
pub fn peak_rms_dbfs(pcm: &[f32]) -> f32 {
    let peak = pcm
        .chunks(QUIET_WINDOW_SAMPLES)
        .map(|w| (w.iter().map(|s| s * s).sum::<f32>() / w.len() as f32).sqrt())
        .fold(0.0_f32, f32::max);
    if peak > 0.0 {
        (20.0 * peak.log10()).max(SILENT_DBFS)
    } else {
        SILENT_DBFS
    }
}

/// 강제 분할 지점을 찾을 때와 약한 조각을 가를 때(D-67) 음량을 재는 창. Silero 프레임(30 ms)과 같은 길이다.
const QUIET_WINDOW_SAMPLES: usize = 480;

/// 녹음 하나의 PCM 을 받아 조각을 내보낸다.
pub struct ChunkSegmenter {
    detector: Box<dyn VoiceActivityDetector>,
    frame_samples: usize,
    max_chunk_samples: usize,
    /// 아직 VAD 프레임 하나를 채우지 못한 입력.
    pending: Vec<f32>,
    /// 지금 만들고 있는 조각.
    current: Vec<f32>,
    current_start: u64,
    /// VAD 에 넣은 샘플 수(녹음 시작부터).
    fed: u64,
    next_index: u32,
    /// 이 녹음에서 VAD 가 판정하지 못한 프레임 수. 첫 오류 때 한 번, 녹음 끝에 합계를 한 번 기록한다.
    vad_errors: u32,
    /// 약한 조각 문턱(dBFS). 플레이그라운드 실험만 바꾼다([`ChunkSegmenter::with_weak_threshold`]).
    weak_min_dbfs: f32,
}

impl ChunkSegmenter {
    /// `detector` 는 쉼 판정까지 하는 스무딩된 VAD 다(`build_detector`).
    pub fn new(
        detector: Box<dyn VoiceActivityDetector>,
        max_chunk_ms: u32,
    ) -> Result<Self, AudioError> {
        if max_chunk_ms == 0 {
            return Err(AudioError::InvalidVadSetting(
                "max_chunk_ms must be positive",
            ));
        }
        let frame_samples = detector.frame_samples();
        Ok(Self {
            detector,
            frame_samples,
            max_chunk_samples: ms_to_samples(max_chunk_ms),
            pending: Vec::with_capacity(frame_samples),
            current: Vec::new(),
            current_start: 0,
            fed: 0,
            next_index: 0,
            vad_errors: 0,
            weak_min_dbfs: WEAK_CHUNK_MIN_PEAK_DBFS,
        })
    }

    /// 약한 조각 문턱을 바꾼다(D-69 플레이그라운드의 기기 칸). 받아쓰기·`retry_last`·평가는 부르지 않아 내장값
    /// [`WEAK_CHUNK_MIN_PEAK_DBFS`] 그대로다.
    pub fn with_weak_threshold(mut self, min_peak_dbfs: f32) -> Self {
        self.weak_min_dbfs = min_peak_dbfs;
        self
    }

    pub fn from_config(config: &VadConfig, resources: &VadResources) -> Result<Self, AudioError> {
        Self::new(build_detector(config, resources)?, config.max_chunk_ms)
    }

    /// 길이와 상관없이 PCM 을 이어 넣는다. 조각이 끝날 때마다 `emit` 을 부른다.
    pub fn push(&mut self, samples: &[f32], emit: &mut impl FnMut(SpeechChunk)) {
        self.pending.extend_from_slice(samples);
        let whole = self.pending.len() / self.frame_samples * self.frame_samples;
        let frames: Vec<f32> = self.pending.drain(..whole).collect();
        for frame in frames.chunks_exact(self.frame_samples) {
            self.push_frame(frame, emit);
        }
    }

    /// 녹음 끝. 남은 입력을 넣고 만들던 조각을 `Stop` 으로 내보낸 뒤 다음 녹음을 받을 상태가 된다.
    pub fn finish(&mut self, emit: &mut impl FnMut(SpeechChunk)) {
        // VAD 는 온전한 프레임만 받는다. Handy 녹음기처럼 마지막 조각을 0으로 채워 넣는다.
        if !self.pending.is_empty() {
            let mut last = std::mem::take(&mut self.pending);
            last.resize(self.frame_samples, 0.0);
            self.push_frame(&last, emit);
        }
        if !self.current.is_empty() {
            self.emit_current(ChunkBoundary::Stop, emit);
        }
        if let Some(report) = self.detector.tail_report() {
            // 끝에서 시작 판정을 못 받고 버려진 프레임 수. 진단용 수치만 남긴다.
            tracing::debug!(
                withheld_frames = report.withheld_frames,
                withheld_voiced_frames = report.withheld_voiced_frames,
                "vad tail at stop"
            );
        }
        if self.vad_errors > 0 {
            tracing::warn!(frames = self.vad_errors, "vad failed during recording");
        }
        self.reset();
    }

    /// 녹음 취소. 아무것도 내보내지 않고 상태를 지운다.
    pub fn reset(&mut self) {
        self.detector.reset();
        self.pending.clear();
        self.current.clear();
        self.current_start = 0;
        self.fed = 0;
        self.next_index = 0;
        self.vad_errors = 0;
    }

    fn push_frame(&mut self, frame: &[f32], emit: &mut impl FnMut(SpeechChunk)) {
        self.fed += frame.len() as u64;
        // Handy 녹음기와 같이 VAD 오류는 말소리로 본다. 소리를 버리는 것보다 낫다. 오류 문구에는 크기와
        // 백엔드 오류만 있다(샘플은 없다). 프레임마다 찍으면 백엔드가 고장 났을 때 30 ms 마다 쌓이므로 첫 번만.
        let detected = match self.detector.push_frame(frame) {
            Ok(detected) => detected,
            Err(error) => {
                self.vad_errors += 1;
                if self.vad_errors == 1 {
                    tracing::warn!(%error, "vad failed; treating frame as speech");
                }
                VadFrame::Speech(frame)
            }
        };
        match detected {
            VadFrame::Speech(out) => {
                if self.current.is_empty() {
                    // 스무딩 VAD 는 프리롤까지 이어진 소리를 한 번에 내므로 시작 위치를 거꾸로 센다.
                    self.current_start = self.fed - out.len() as u64;
                }
                self.current.extend_from_slice(out);
            }
            // 스무딩 VAD 는 말끝 유지가 다 끝난 뒤에만 무음을 낸다. 조각 중에 무음이 오면 쉼이다.
            VadFrame::Noise => {
                if !self.current.is_empty() {
                    self.emit_current(ChunkBoundary::Pause, emit);
                }
            }
        }
        while self.current.len() >= self.max_chunk_samples {
            let cut = quietest_cut(&self.current[..self.max_chunk_samples]);
            let rest = self.current.split_off(cut);
            let start = self.current_start;
            self.emit_current(ChunkBoundary::MaxLength, emit);
            self.current = rest;
            self.current_start = start + cut as u64;
        }
    }

    fn emit_current(&mut self, boundary: ChunkBoundary, emit: &mut impl FnMut(SpeechChunk)) {
        let weak = judge_chunk_below(peak_rms_dbfs(&self.current), self.weak_min_dbfs);
        let chunk = SpeechChunk {
            index: self.next_index,
            pcm: std::mem::take(&mut self.current).into(),
            start_ms: samples_to_ms(self.current_start),
            boundary,
            weak,
        };
        self.next_index += 1;
        // 수치와 분류만 남긴다(오디오는 남기지 않는다).
        tracing::debug!(
            index = chunk.index,
            duration_ms = chunk.duration_ms(),
            boundary = ?chunk.boundary,
            weak = weak.is_some(),
            "vad chunk"
        );
        emit(chunk);
    }
}

/// 강제로 자를 자리: 뒤쪽 절반에서 음량이 가장 작은 창의 가운데.
///
/// 설계(config.md `max_chunk_ms`)는 「가장 조용한 지점」만 정한다. 앞쪽 절반을 후보에서 빼는 것은
/// 조각이 너무 짧아지지 않게 하려는 것이다 — 짧은 조각은 STT 문맥이 끊기고 조각 수만 늘린다.
fn quietest_cut(chunk: &[f32]) -> usize {
    let len = chunk.len();
    if len < 2 * QUIET_WINDOW_SAMPLES {
        return len.max(1);
    }
    let first = (len / 2).div_ceil(QUIET_WINDOW_SAMPLES) * QUIET_WINDOW_SAMPLES;
    let mut best = (f32::INFINITY, len);
    let mut start = first;
    while start + QUIET_WINDOW_SAMPLES <= len {
        let energy: f32 = chunk[start..start + QUIET_WINDOW_SAMPLES]
            .iter()
            .map(|s| s * s)
            .sum();
        if energy < best.0 {
            best = (energy, start + QUIET_WINDOW_SAMPLES / 2);
        }
        start += QUIET_WINDOW_SAMPLES;
    }
    best.1
}

fn ms_to_samples(ms: u32) -> usize {
    (u64::from(ms) * u64::from(STT_SAMPLE_RATE) / 1000) as usize
}

fn samples_to_ms(samples: u64) -> u64 {
    samples * 1000 / u64::from(STT_SAMPLE_RATE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vad::smooth;

    /// 결정적인 시험용 VAD: 30 ms 프레임의 RMS 가 문턱을 넘으면 말소리다.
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

    const RATE: usize = STT_SAMPLE_RATE as usize;

    fn ms(n: u64) -> usize {
        n as usize * RATE / 1000
    }

    fn silence(duration_ms: u64) -> Vec<f32> {
        vec![0.0; ms(duration_ms)]
    }

    fn tone(duration_ms: u64, amplitude: f32) -> Vec<f32> {
        (0..ms(duration_ms))
            .map(|i| {
                amplitude * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / RATE as f32).sin()
            })
            .collect()
    }

    fn segmenter(pause_ms: u32, max_chunk_ms: u32) -> ChunkSegmenter {
        ChunkSegmenter::new(smooth(Box::new(EnergyVad), pause_ms).unwrap(), max_chunk_ms).unwrap()
    }

    /// 한 번에 넣지 않고 마이크처럼 잘게(10 ms) 나눠 넣는다.
    fn run(seg: &mut ChunkSegmenter, signal: &[f32]) -> Vec<SpeechChunk> {
        let mut out = Vec::new();
        for piece in signal.chunks(160) {
            seg.push(piece, &mut |c| out.push(c));
        }
        seg.finish(&mut |c| out.push(c));
        out
    }

    fn concat(parts: &[Vec<f32>]) -> Vec<f32> {
        parts.concat()
    }

    /// 정해 둔 프레임 번호에서 실패하고, 나머지는 `EnergyVad` 와 같이 판정한다.
    struct FailsOn {
        frames: std::ops::Range<usize>,
        seen: usize,
    }

    impl VoiceActivityDetector for FailsOn {
        fn push_frame<'a>(
            &'a mut self,
            frame: &'a [f32],
        ) -> crate::handy::vad::Result<VadFrame<'a>> {
            let index = self.seen;
            self.seen += 1;
            if self.frames.contains(&index) {
                return Err(crate::vad::VadError("backend down".into()));
            }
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

    const LOG_CHILD_ENV: &str = "TALKLOFT_AUDIO_LOG_CHILD";

    /// 로그를 보는 시험의 몸통 `child`(ignored)를 이 시험 바이너리의 자식 프로세스로 돌린다(runtime `settings/tests.rs`
    /// 와 같은 방식). 범위 구독자(`set_default`)로 보면, 병렬로 도는 다른 시험이 구독자 없이 같은 로그 자리를 먼저
    /// 지날 때 tracing 이 그 자리를 「받는 구독자 없음」으로 기억해 두어 줄이 가끔 빠진다.
    fn run_log_child(child: &str) {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                child,
                "--nocapture",
                "--test-threads=1",
            ])
            .env(LOG_CHILD_ENV, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains(&format!("test {child} ... ok")),
            "{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// 자식 프로세스에서 로그를 전역 구독자로 모은다. 돌려준 함수가 지금까지 모은 글을 낸다.
    /// 자식이 아니면(그냥 `--ignored` 로 돈 것) `None` 이다.
    fn capture_logs() -> Option<impl Fn() -> String> {
        std::env::var_os(LOG_CHILD_ENV)?;
        #[derive(Clone, Default)]
        struct Buf(Arc<std::sync::Mutex<Vec<u8>>>);
        impl std::io::Write for Buf {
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
        Some(move || String::from_utf8(buf.0.lock().unwrap().clone()).unwrap())
    }

    /// VAD 가 판정하지 못한 프레임은 말소리로 넘기고, 첫 오류와 녹음 끝의 합계만 기록한다.
    #[test]
    fn vad_errors_are_logged_once_and_counted_at_stop() {
        run_log_child("segment::tests::vad_errors_are_logged_once_and_counted_at_stop_child");
    }

    #[test]
    #[ignore = "자식 프로세스 전용: vad_errors_are_logged_once_and_counted_at_stop 이 띄운다"]
    fn vad_errors_are_logged_once_and_counted_at_stop_child() {
        let Some(logs) = capture_logs() else {
            return;
        };
        // 프레임 20~22(600~690 ms)는 무음 속이다. 실패한 프레임은 말소리로 넘어가 짧은 조각이 된다.
        let inner = FailsOn {
            frames: 20..23,
            seen: 0,
        };
        let mut seg = ChunkSegmenter::new(smooth(Box::new(inner), 400).unwrap(), 12_000).unwrap();
        let signal = concat(&[silence(1000), tone(1000, 0.5), silence(600)]);
        let chunks = run(&mut seg, &signal);
        assert_eq!(chunks[0].pcm.len(), 3 * 480);
        // 뒤의 말소리 조각 프리롤이 실패한 프레임을 다시 싣지 않는다(겹치지 않는다).
        assert_eq!(chunks.len(), 2);
        assert!(
            chunks[1].start_ms >= chunks[0].start_ms + chunks[0].duration_ms(),
            "{chunks:?}"
        );
        let text = logs();
        assert_eq!(
            text.matches("vad failed; treating frame as speech").count(),
            1,
            "{text}"
        );
        assert!(text.contains("error=backend down"), "{text}");
        assert!(
            text.contains("vad failed during recording frames=3"),
            "{text}"
        );
    }

    #[test]
    fn pause_longer_than_pause_ms_splits_into_two_chunks() {
        let signal = concat(&[
            silence(500),
            tone(1000, 0.5),
            silence(600),
            tone(1000, 0.5),
            silence(500),
        ]);
        let chunks = run(&mut segmenter(400, 12_000), &signal);

        assert_eq!(chunks.len(), 2, "{chunks:?}");
        assert_eq!(chunks[0].boundary, ChunkBoundary::Pause);
        assert_eq!(chunks[1].boundary, ChunkBoundary::Pause);
        assert_eq!(
            chunks.iter().map(|c| c.index).collect::<Vec<_>>(),
            vec![0, 1]
        );
        // 두 번째 말소리는 2100 ms 에 시작한다. 프리롤(450 ms) 만큼 앞에서 조각이 시작한다.
        assert!(
            chunks[1].start_ms >= 1600 && chunks[1].start_ms <= 2100,
            "{chunks:?}"
        );
    }

    #[test]
    fn pause_shorter_than_pause_ms_does_not_split() {
        let signal = concat(&[tone(1000, 0.5), silence(300), tone(1000, 0.5), silence(600)]);
        let chunks = run(&mut segmenter(400, 12_000), &signal);
        assert_eq!(chunks.len(), 1, "{chunks:?}");
        assert!(chunks[0].duration_ms() >= 2300, "{chunks:?}");
    }

    #[test]
    fn pause_threshold_is_the_configured_length() {
        // 쉼은 VAD 프레임(30 ms) 단위로 센다. 쉼 앞뒤 프레임에 소리가 섞이면 무음 프레임으로 안 치므로
        // 쉼이 pause_ms 보다 한 프레임 길어야 확실히 잘린다: 330 ms 쉼은 300 이면 자르고 400 이면 안 자른다.
        let signal = concat(&[tone(800, 0.5), silence(330), tone(800, 0.5), silence(600)]);
        assert_eq!(run(&mut segmenter(300, 12_000), &signal).len(), 2);
        assert_eq!(run(&mut segmenter(400, 12_000), &signal).len(), 1);
    }

    #[test]
    fn silence_only_yields_no_chunk() {
        let chunks = run(&mut segmenter(400, 12_000), &silence(3000));
        assert!(chunks.is_empty(), "{chunks:?}");
    }

    #[test]
    fn preroll_keeps_audio_before_speech_onset() {
        // 말소리 앞 450 ms 는 VAD 가 무음으로 본 소리(약한 숨소리)다. 조각에 그대로 들어가야 한다.
        let breath = vec![0.01f32; ms(450)];
        let signal = concat(&[silence(1000), breath, tone(600, 0.5), silence(600)]);
        let chunks = run(&mut segmenter(400, 12_000), &signal);

        assert_eq!(chunks.len(), 1, "{chunks:?}");
        let pcm = &chunks[0].pcm;
        assert!(
            pcm[..ms(400)].iter().all(|&s| s == 0.01),
            "pre-roll lost before onset"
        );
        assert!(
            chunks[0].start_ms >= 1000 && chunks[0].start_ms <= 1030,
            "{chunks:?}"
        );
    }

    #[test]
    fn chunks_do_not_repeat_audio_across_a_pause() {
        // 쉼 바로 뒤 말소리의 프리롤이 앞 조각의 말끝 유지 구간과 겹친다. 겹친 소리를 두 번 내면 안 된다.
        let ramp: Vec<f32> = (0..ms(3000))
            .map(|i| {
                let t = i * 1000 / RATE;
                let voiced = !(1000..1450).contains(&t);
                let level = if voiced { 0.5 } else { 0.0 };
                level + i as f32 * 1e-7
            })
            .collect();
        let chunks = run(&mut segmenter(400, 12_000), &ramp);
        assert_eq!(chunks.len(), 2, "{chunks:?}");
        let first_end = chunks[0].start_ms + chunks[0].duration_ms();
        assert!(chunks[1].start_ms >= first_end, "{chunks:?}");
        let last_of_first = *chunks[0].pcm.last().unwrap();
        assert!(chunks[1].pcm.iter().all(|&s| s > last_of_first));
    }

    #[test]
    fn long_speech_is_cut_at_the_quietest_point() {
        // 쉼 없는 3초 말소리, 1.8초 지점에 짧게(100 ms) 작아지는 곳. 최대 2초면 그 지점에서 자른다.
        let signal = concat(&[
            tone(1800, 0.5),
            tone(100, 0.06),
            tone(1100, 0.5),
            silence(600),
        ]);
        let chunks = run(&mut segmenter(400, 2000), &signal);

        assert_eq!(chunks.len(), 2, "{chunks:?}");
        assert_eq!(chunks[0].boundary, ChunkBoundary::MaxLength);
        assert!(chunks[0].duration_ms() <= 2000, "{chunks:?}");
        let cut_ms = chunks[0].start_ms + chunks[0].duration_ms();
        assert!((1800..=1900).contains(&cut_ms), "cut at {cut_ms} ms");
        // 강제로 자른 조각은 이어져 있어야 한다(잃는 샘플 없음).
        assert_eq!(chunks[1].start_ms, cut_ms);
    }

    #[test]
    fn stop_flushes_the_unfinished_chunk() {
        let signal = concat(&[silence(500), tone(800, 0.5)]);
        let chunks = run(&mut segmenter(400, 12_000), &signal);
        assert_eq!(chunks.len(), 1, "{chunks:?}");
        assert_eq!(chunks[0].boundary, ChunkBoundary::Stop);
    }

    #[test]
    fn reset_discards_and_restarts_numbering() {
        let mut seg = segmenter(400, 12_000);
        let mut out = Vec::new();
        seg.push(&concat(&[tone(800, 0.5)]), &mut |c| out.push(c));
        seg.reset();
        seg.finish(&mut |c| out.push(c));
        assert!(out.is_empty(), "{out:?}");

        let chunks = run(&mut seg, &concat(&[tone(800, 0.5), silence(600)]));
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].index, 0);
        assert!(chunks[0].start_ms <= 30, "{chunks:?}");
    }

    /// 공개 API 약속: `finish` 뒤에는 같은 조각 나누기로 다음 녹음(평가에서는 다음 파일)을 받는다.
    /// 번호·시각·VAD 상태가 앞 녹음에서 이어지면 안 된다(리뷰 F5-R2).
    #[test]
    fn finish_leaves_the_segmenter_ready_for_the_next_recording() {
        let mut seg = segmenter(400, 12_000);
        // 앞 녹음은 말하는 도중에 끝난다: VAD 는 말소리 상태, 프리롤 버퍼도 차 있다.
        let first = run(&mut seg, &concat(&[silence(2000), tone(800, 0.5)]));
        assert_eq!(first.len(), 1);

        let second = run(
            &mut seg,
            &concat(&[silence(1000), tone(800, 0.5), silence(600)]),
        );
        assert_eq!(second.len(), 1, "{second:?}");
        assert_eq!(second[0].index, 0);
        // 말소리는 1000 ms 에 시작하고 프리롤은 450 ms. 앞 녹음 길이(2800 ms)가 더해지면 안 된다.
        assert!((540..=1000).contains(&second[0].start_ms), "{second:?}");
        assert!(
            second[0].pcm[..ms(400)].iter().all(|&s| s == 0.0),
            "stale audio carried over"
        );
    }

    #[test]
    fn debug_output_has_no_samples() {
        let chunk = SpeechChunk {
            index: 3,
            pcm: vec![0.123_456_f32; 4].into(),
            start_ms: 10,
            boundary: ChunkBoundary::Pause,
            weak: None,
        };
        let text = format!("{chunk:?}");
        assert!(!text.contains("0.123"), "{text}");
        assert!(text.contains("samples: 4"), "{text}");
    }

    #[test]
    fn zero_max_chunk_is_rejected() {
        assert!(matches!(
            ChunkSegmenter::new(smooth(Box::new(EnergyVad), 400).unwrap(), 0),
            Err(AudioError::InvalidVadSetting(_))
        ));
    }
}

/// 약한 조각 판정(D-67). 실제 Silero 가 과도음을 말소리로 잡는 꼴은 합성 신호로 만들기 어려우므로, 프레임마다 정해 둔
/// 판정을 내는 VAD 로 조각을 만든다.
#[cfg(test)]
mod weak_tests {
    use super::*;
    use crate::vad::smooth;

    const FRAME: usize = 480;

    /// 프레임마다 정해 둔 대로 말소리·무음을 내는 VAD(음량을 보지 않는 Silero 흉내).
    struct Scripted {
        voiced: Vec<bool>,
        next: usize,
    }

    impl VoiceActivityDetector for Scripted {
        fn push_frame<'a>(
            &'a mut self,
            frame: &'a [f32],
        ) -> crate::handy::vad::Result<VadFrame<'a>> {
            let voiced = self.voiced.get(self.next).copied().unwrap_or(false);
            self.next += 1;
            Ok(if voiced {
                VadFrame::Speech(frame)
            } else {
                VadFrame::Noise
            })
        }

        fn frame_samples(&self) -> usize {
            FRAME
        }
    }

    /// 프레임 단위 신호: (프레임 수, RMS dBFS, VAD 가 말소리로 보는가). dBFS 가 `None` 이면 디지털 0 이다.
    fn chunks(parts: &[(usize, Option<f32>, bool)], max_chunk_ms: u32) -> Vec<SpeechChunk> {
        chunks_at(parts, max_chunk_ms, None)
    }

    /// [`chunks`] 와 같되 약한 조각 문턱을 준다(`None` 이면 내장값).
    fn chunks_at(
        parts: &[(usize, Option<f32>, bool)],
        max_chunk_ms: u32,
        threshold: Option<f32>,
    ) -> Vec<SpeechChunk> {
        let mut pcm = Vec::new();
        let mut voiced = Vec::new();
        for &(frames, dbfs, v) in parts {
            // 크기가 일정한 신호의 RMS 는 그 크기다.
            let level = dbfs.map_or(0.0, |db| 10f32.powf(db / 20.0));
            pcm.extend(std::iter::repeat_n(level, frames * FRAME));
            voiced.extend(std::iter::repeat_n(v, frames));
        }
        let vad = Scripted { voiced, next: 0 };
        let mut seg =
            ChunkSegmenter::new(smooth(Box::new(vad), 400).unwrap(), max_chunk_ms).unwrap();
        if let Some(dbfs) = threshold {
            seg = seg.with_weak_threshold(dbfs);
        }
        let mut out = Vec::new();
        for piece in pcm.chunks(160) {
            seg.push(piece, &mut |c| out.push(c));
        }
        seg.finish(&mut |c| out.push(c));
        out
    }

    /// 진단 기록의 가짜 첫 조각 꼴: 디지털 0 약 210 ms, 30 ms 과도음, 다시 디지털 0. VAD 가 과도음 직후 두 프레임을
    /// 말소리로 본다.
    #[test]
    fn a_stream_start_transient_is_weak() {
        let out = chunks(
            &[
                (7, None, false),
                (1, Some(-90.5), true),
                (1, None, true),
                (60, None, false),
            ],
            12_000,
        );
        assert_eq!(out.len(), 1, "{out:?}");
        let weak = out[0].weak.expect("weak");
        assert!((weak.peak_rms_dbfs + 90.5).abs() < 0.01, "{weak:?}");
    }

    /// 작게 말한 1초 발화(-45 dBFS)와 보통 말소리(-30 dBFS)는 버리지 않는다. -61 dBFS 는 버린다.
    #[test]
    fn soft_speech_is_kept_and_below_minus_60_dbfs_is_dropped() {
        for (dbfs, weak) in [(-30.0, false), (-45.0, false), (-61.0, true)] {
            let out = chunks(
                &[(5, None, false), (34, Some(dbfs), true), (60, None, false)],
                12_000,
            );
            assert_eq!(out.len(), 1, "{dbfs}: {out:?}");
            assert_eq!(out[0].weak.is_some(), weak, "{dbfs}: {out:?}");
        }
    }

    /// 쉼 없이 최대 길이를 넘어 잘린 조각도 말소리가 든 것은 모두 말소리다. 잘린 뒤 말끝 유지의 무음만 남은 조각은
    /// 약하다.
    #[test]
    fn chunks_cut_at_the_max_length_are_judged_one_by_one() {
        // 말소리는 150..2850 ms 다.
        let out = chunks(
            &[(5, None, false), (90, Some(-30.0), true), (60, None, false)],
            1_000,
        );
        assert!(out.len() >= 3, "{out:?}");
        for c in &out {
            assert_eq!(c.weak.is_none(), c.start_ms < 2850, "{c:?}");
        }
    }

    /// 플레이그라운드의 약한 조각 문턱 실험(D-69): 문턱을 주면 그것으로 가른다. 주지 않으면 내장값(-60 dBFS)이다.
    #[test]
    fn a_given_threshold_changes_which_chunks_are_weak() {
        let soft = [(5, None, false), (34, Some(-45.0), true), (60, None, false)];
        assert!(chunks_at(&soft, 12_000, None)[0].weak.is_none());
        assert!(chunks_at(&soft, 12_000, Some(-60.0))[0].weak.is_none());
        let weak = chunks_at(&soft, 12_000, Some(-40.0))[0]
            .weak
            .expect("weak at -40");
        assert!((weak.peak_rms_dbfs + 45.0).abs() < 0.01, "{weak:?}");
        let quiet = [(5, None, false), (34, Some(-61.0), true), (60, None, false)];
        assert!(chunks_at(&quiet, 12_000, Some(-70.0))[0].weak.is_none());
        assert_eq!(
            judge_chunk_below(-45.0, -40.0),
            Some(WeakChunk {
                peak_rms_dbfs: -45.0
            })
        );
        assert_eq!(judge_chunk_below(-45.0, -60.0), None);
    }

    #[test]
    fn the_boundary_is_minus_60_dbfs() {
        assert_eq!(judge_chunk(-60.0), None);
        assert_eq!(
            judge_chunk(-60.01),
            Some(WeakChunk {
                peak_rms_dbfs: -60.01
            })
        );
    }

    #[test]
    fn measured_fake_and_speech_chunks_are_told_apart() {
        // 진단 기록(2026-11-21)의 가짜 조각 두 개는 버린다.
        assert!(judge_chunk(-90.5).is_some());
        assert!(judge_chunk(-98.7).is_some());
        // 말소리 조각, dev 평가의 필러 조각(long-002, -40.8)과 정답에 말이 없던 첫 조각(term-004, -41.8)은 남긴다.
        assert!(judge_chunk(-29.5).is_none());
        assert!(judge_chunk(-40.8).is_none());
        assert!(judge_chunk(-41.8).is_none());
    }

    #[test]
    fn peak_rms_is_the_loudest_30ms_window() {
        assert_eq!(peak_rms_dbfs(&[]), -200.0);
        assert_eq!(peak_rms_dbfs(&[0.0; 960]), -200.0);
        let level = |db: f32| 10f32.powf(db / 20.0);
        let mut pcm = vec![level(-80.0); 3 * FRAME];
        pcm.extend(vec![level(-45.0); FRAME]);
        pcm.extend(vec![0.0; 2 * FRAME]);
        assert!((peak_rms_dbfs(&pcm) + 45.0).abs() < 0.01);
        // 끝의 모자란 창도 잰다.
        let mut tail = vec![0.0; 960];
        tail.extend([0.1_f32; 100]);
        assert!((peak_rms_dbfs(&tail) + 20.0).abs() < 0.01);
    }
}
