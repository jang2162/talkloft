//! 녹음·리샘플링·VAD. core의 `AudioSource` 구현.
//!
//! - [`AudioCapture`]: 마이크를 열고 녹음 하나를 [`SpeechChunk`] 스트림으로 내보낸다.
//! - [`ChunkSegmenter`]: 16 kHz PCM 을 VAD 조각으로 나눈다. 마이크 없이 PCM 을 넣어도 된다.
//! - [`list_input_devices`]: 설정 `audio.input_device` 에 쓸 장치 이름.
//!
//! 녹음·리샘플링·VAD 본체는 Handy 에서 가져온 `handy` 모듈이다(`src/handy/UPSTREAM.md`).

mod capture;
mod device;
mod error;
// 가져온 코드는 상류와 비교하기 쉽게 그대로 두므로, talkloft 가 아직 안 쓰는 Handy API 가 남는다.
#[allow(dead_code)]
mod handy;
pub mod segment;
mod source;
pub mod vad;

#[cfg(test)]
mod backend_tests;
#[cfg(test)]
mod resample_tests;
#[cfg(test)]
mod test_support;

pub use capture::{ActiveRecording, AudioCapture, ChunkStream, FinishedRecording, LevelCallback};
pub use device::{list_input_devices, InputDeviceInfo, DEFAULT_INPUT_DEVICE};
pub use error::AudioError;
pub use segment::{
    judge_chunk, judge_chunk_below, peak_rms_dbfs, ChunkBoundary, ChunkSegmenter, SpeechChunk,
    STT_SAMPLE_RATE, WEAK_CHUNK_MIN_PEAK_DBFS,
};
pub use source::{RecordingSource, ReplaySource};
pub use vad::VadResources;
