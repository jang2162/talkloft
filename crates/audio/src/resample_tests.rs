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

// --- 공개 리샘플러(`StreamResampler`, D-72) ---------------------------------------

use crate::resample::{InvalidSampleRate, StreamResampler};

fn stream(input: &[f32], in_hz: u32, piece: usize) -> Vec<f32> {
    let mut resampler = StreamResampler::new(in_hz).unwrap();
    let mut out = Vec::new();
    for part in input.chunks(piece) {
        resampler.push(part, |s| out.extend_from_slice(s));
    }
    resampler.finish(|s| out.extend_from_slice(s));
    out
}

/// 16 kHz 입력은 한 샘플도 바뀌지 않고 끝을 채우지도 않는다 — 조각 나누기에 바로 넣은 것과 경계가 같아야 한다.
#[test]
fn stream_resampler_passes_16_khz_through_unchanged() {
    let input = sine(16_000, 440.0, 1.234);
    // Kotlin 이 넣는 덩이 크기(20~100 ms)와 맞지 않는 홀수 길이도 섞는다.
    for piece in [320, 1600, 777] {
        assert_eq!(stream(&input, 16_000, piece), input, "piece {piece}");
    }
}

#[test]
fn stream_resampler_converts_android_rates_to_16_khz() {
    for in_hz in [48_000, 44_100, 22_050, 8_000] {
        let out = stream(
            &sine(in_hz as usize, 440.0, 2.0),
            in_hz,
            in_hz as usize / 50,
        );
        // 끝에 rubato 지연과 마지막 프레임 채움이 붙는다. 8 kHz 는 올려 받으므로 지연이 길다(1024 입력 샘플 = 128 ms
        // 단위로 처리). 100 ms 안이면 된다.
        assert!(
            (2 * OUT..=2 * OUT + OUT / 10).contains(&out.len()),
            "{in_hz} Hz -> {} samples",
            out.len()
        );
    }
    let out = stream(&sine(48_000, 1000.0, 1.0), 48_000, 960);
    let body = &out[OUT / 10..OUT * 9 / 10];
    let hz = zero_crossings(body) as f64 / 2.0 / 0.8;
    assert!((hz - 1000.0).abs() < 10.0, "{hz} Hz");
}

/// 녹음 둘을 이어 받아도 앞 녹음의 지연선이 뒤 녹음 앞에 새지 않는다.
#[test]
fn stream_resampler_starts_clean_after_finish() {
    let mut resampler = StreamResampler::new(48_000).unwrap();
    resampler.push(&sine(48_000, 440.0, 0.5), |_| {});
    resampler.finish(|_| {});
    let mut out = Vec::new();
    resampler.push(&vec![0.0; 48_000], |s| out.extend_from_slice(s));
    resampler.finish(|s| out.extend_from_slice(s));
    assert!(out.iter().all(|s| s.abs() < 1e-6), "stale audio leaked");
}

#[test]
fn stream_resampler_rejects_unusable_rates() {
    for rate in [0, 7_999, 192_001] {
        assert_eq!(
            StreamResampler::new(rate).unwrap_err(),
            InvalidSampleRate(rate)
        );
    }
}
