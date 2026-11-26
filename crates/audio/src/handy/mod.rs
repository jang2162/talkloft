// Copied from Handy (https://github.com/cjpais/Handy, MIT, Copyright (c) 2025 CJ Pais).
// Origin, commit and talkloft changes: UPSTREAM.md in this directory.
pub mod audio;
pub mod constants;
pub mod utils;
pub mod vad;

// talkloft: cpal 에 닿는 것은 `capture` 기능 뒤에 둔다(UPSTREAM.md 「talkloft 변경」).
#[cfg(feature = "capture")]
pub use audio::{
    is_microphone_access_denied, is_no_input_device_error, list_input_devices, AudioRecorder,
    VadPolicy,
};
#[cfg(feature = "capture")]
pub use utils::get_cpal_host;
pub use vad::{EarshotVad, SileroVad, VoiceActivityDetector};
