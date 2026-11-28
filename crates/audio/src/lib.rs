//! 녹음·리샘플링·VAD. core의 `AudioSource` 구현.
//!
//! - `AudioCapture`: 마이크를 열고 녹음 하나를 [`SpeechChunk`] 스트림으로 내보낸다(`capture` 기능).
//! - [`ChunkSegmenter`]: 16 kHz PCM 을 VAD 조각으로 나눈다. 마이크 없이 PCM 을 넣어도 된다.
//! - [`StreamResampler`]: 다른 샘플레이트의 PCM 을 16 kHz 로 바꾼다(Android 의 `feed`, D-72).
//! - `list_input_devices`: 설정 `audio.input_device` 에 쓸 장치 이름(`capture` 기능).
//!
//! cpal 에 닿는 것(녹음·장치 목록)은 `capture` 기능(기본 켜짐) 뒤에 있다. 끄면 조각 나누기·리샘플링·VAD 만
//! 남는다(D-72: Android 는 녹음을 Kotlin 이 한다).
//!
//! 녹음·리샘플링·VAD 본체는 Handy 에서 가져온 `handy` 모듈이다(`src/handy/UPSTREAM.md`).

#[cfg(feature = "capture")]
mod capture;
#[cfg(feature = "capture")]
mod device;
mod error;
// 가져온 코드는 상류와 비교하기 쉽게 그대로 두므로, talkloft 가 아직 안 쓰는 Handy API 가 남는다. `capture` 를 끄면
// 녹음기가 쓰던 다시 내보내기(리샘플러 등)도 쓰이지 않는다.
#[allow(dead_code)]
#[cfg_attr(not(feature = "capture"), allow(unused_imports))]
mod handy;
mod resample;
pub mod segment;
mod source;
pub mod vad;

#[cfg(test)]
mod backend_tests;
#[cfg(test)]
mod resample_tests;
#[cfg(all(test, feature = "capture"))]
mod test_support;

#[cfg(feature = "capture")]
pub use capture::{ActiveRecording, AudioCapture, ChunkStream, FinishedRecording, LevelCallback};
#[cfg(feature = "capture")]
pub use device::{list_input_devices, InputDeviceInfo, DEFAULT_INPUT_DEVICE};
pub use error::AudioError;
pub use resample::{
    InvalidSampleRate, StreamResampler, MAX_INPUT_SAMPLE_RATE, MIN_INPUT_SAMPLE_RATE,
};
pub use segment::{
    judge_chunk, judge_chunk_below, peak_rms_dbfs, ChunkBoundary, ChunkSegmenter, SpeechChunk,
    STT_SAMPLE_RATE, WEAK_CHUNK_MIN_PEAK_DBFS,
};
#[cfg(feature = "capture")]
pub use source::RecordingSource;
pub use source::ReplaySource;
pub use vad::VadResources;
