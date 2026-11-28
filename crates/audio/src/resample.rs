//! 마이크 밖에서 받은 PCM 을 STT 입력 형식(16 kHz 모노)으로 바꾸는 공개 리샘플러(D-72: Android 는 녹음을 Kotlin 이
//! 하고 PCM 을 `feed` 로 밀어 넣는다).
//!
//! 본체는 녹음기와 같은 Handy `FrameResampler` 다(`capture.rs`). 같은 부품을 써야 데스크톱 마이크 경로와 Android 의
//! 밀어 넣기 경로가 같은 16 kHz 를 낸다.

use std::time::Duration;

use crate::handy::audio::FrameResampler;
use crate::segment::STT_SAMPLE_RATE;

/// 받는 샘플레이트의 범위. `AudioRecord` 가 주는 값(8~48 kHz)과 흔한 장치 값(최대 192 kHz)을 덮는다. 0 은 rubato 가
/// 패닉하므로 미리 막는다.
pub const MIN_INPUT_SAMPLE_RATE: u32 = 8_000;
pub const MAX_INPUT_SAMPLE_RATE: u32 = 192_000;

/// 리샘플러가 한 번에 내보내는 16 kHz 프레임 길이. 녹음기와 같은 30 ms(480 샘플, Silero 프레임과 같다)다.
const FRAME: Duration = Duration::from_millis(30);

/// 받을 수 없는 입력 샘플레이트. [`crate::AudioError`] 에 넣지 않는다 — 녹음 장치 오류를 모두 가르는 데스크톱 쪽
/// `match` 가 늘지 않게 하려는 것이다(이 리샘플러는 밀어 넣기 경로만 쓴다).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("unsupported input sample rate: {0} Hz")]
pub struct InvalidSampleRate(pub u32);

/// 녹음 하나의 PCM 을 16 kHz 모노로 바꾼다. 입력이 이미 16 kHz 면 손대지 않고 그대로 내보낸다 — 같은 PCM 을
/// [`crate::ChunkSegmenter`] 에 바로 넣은 것과 조각 경계가 같아야 해서(D-72 「결과가 같은지 보는 방법」), 끝을 0 으로
/// 채우지도 않는다.
pub struct StreamResampler {
    /// 16 kHz 가 아닌 입력일 때만 있다.
    inner: Option<FrameResampler>,
    input_rate: u32,
}

impl std::fmt::Debug for StreamResampler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamResampler")
            .field("input_rate", &self.input_rate)
            .finish()
    }
}

impl StreamResampler {
    /// `input_rate` 가 [`MIN_INPUT_SAMPLE_RATE`]..=[`MAX_INPUT_SAMPLE_RATE`] 밖이면 [`InvalidSampleRate`].
    pub fn new(input_rate: u32) -> Result<Self, InvalidSampleRate> {
        if !(MIN_INPUT_SAMPLE_RATE..=MAX_INPUT_SAMPLE_RATE).contains(&input_rate) {
            return Err(InvalidSampleRate(input_rate));
        }
        let inner = (input_rate != STT_SAMPLE_RATE)
            .then(|| FrameResampler::new(input_rate as usize, STT_SAMPLE_RATE as usize, FRAME));
        Ok(Self { inner, input_rate })
    }

    pub fn input_rate(&self) -> u32 {
        self.input_rate
    }

    /// 길이와 상관없이 이어 넣는다. 16 kHz 샘플이 생길 때마다 `emit` 을 부른다(리샘플할 때는 30 ms 프레임 단위).
    pub fn push(&mut self, samples: &[f32], mut emit: impl FnMut(&[f32])) {
        match &mut self.inner {
            Some(inner) => inner.push(samples, &mut emit),
            None if samples.is_empty() => {}
            None => emit(samples),
        }
    }

    /// 녹음 끝. 리샘플러 지연선에 남은 소리를 내보내고(마지막 프레임은 0 으로 채움) 다음 녹음을 받을 상태가 된다.
    /// 16 kHz 입력이면 남은 것이 없다.
    pub fn finish(&mut self, mut emit: impl FnMut(&[f32])) {
        if let Some(inner) = &mut self.inner {
            inner.finish(&mut emit);
            inner.reset();
        }
    }

    /// 녹음 취소. 아무것도 내보내지 않고 지운다.
    pub fn reset(&mut self) {
        if let Some(inner) = &mut self.inner {
            inner.reset();
        }
    }
}
