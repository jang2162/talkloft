//! 마이크 경로의 리샘플링(Handy `FrameResampler`)이 STT 입력 형식(16 kHz)을 내는지 확인한다.

use std::time::Duration;

use crate::handy::audio::FrameResampler;
use crate::segment::STT_SAMPLE_RATE;

const OUT: usize = STT_SAMPLE_RATE as usize;
/// talkloft 녹음기는 VAD 없이 열어 30 ms 프레임을 받는다(`capture.rs`).
const FRAME: usize = 480;

fn sine(rate: usize, freq: f64, seconds: f64) -> Vec<f32> {
    (0..(rate as f64 * seconds) as usize)
        .map(|i| (2.0 * std::f64::consts::PI * freq * i as f64 / rate as f64).sin() as f32 * 0.5)
        .collect()
}

/// 마이크 콜백처럼 10 ms 씩 넣고 녹음 끝에 비운다.
fn resample(input: &[f32], in_hz: usize) -> Vec<f32> {
    let mut resampler = FrameResampler::new(in_hz, OUT, Duration::from_millis(30));
    let mut out = Vec::new();
    for piece in input.chunks(in_hz / 100) {
        resampler.push(piece, |frame| {
            assert_eq!(frame.len(), FRAME);
            out.extend_from_slice(frame);
        });
    }
    resampler.finish(|frame| {
        assert_eq!(frame.len(), FRAME);
        out.extend_from_slice(frame);
    });
    out
}

fn zero_crossings(samples: &[f32]) -> usize {
    samples
        .windows(2)
        .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
        .count()
}

#[test]
fn resampled_length_follows_the_rate_ratio() {
    for in_hz in [48_000, 44_100, 32_000, 16_000] {
        let out = resample(&sine(in_hz, 440.0, 2.0), in_hz);
        // 2초 = 32 000 샘플. 그 위로 rubato 지연(최대 수백 샘플)과 마지막 프레임 채움만 붙는다.
        assert!(
            (2 * OUT..=2 * OUT + 2 * FRAME).contains(&out.len()),
            "{in_hz} Hz -> {} samples",
            out.len()
        );
        assert_eq!(out.len() % FRAME, 0);
    }
}

#[test]
fn resampled_tone_keeps_its_pitch_at_16_khz() {
    for in_hz in [48_000, 44_100] {
        let out = resample(&sine(in_hz, 1000.0, 1.0), in_hz);
        // 앞뒤의 지연·채움 구간을 빼고 0.8초에서 센다. 1 kHz 면 초당 2000 번 0을 지난다.
        let body = &out[OUT / 10..OUT * 9 / 10];
        let hz = zero_crossings(body) as f64 / 2.0 / 0.8;
        assert!((hz - 1000.0).abs() < 10.0, "{in_hz} Hz input -> {hz} Hz");
    }
}
