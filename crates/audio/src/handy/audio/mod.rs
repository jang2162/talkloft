// Copied from Handy (https://github.com/cjpais/Handy, MIT, Copyright (c) 2025 CJ Pais).
// Origin, commit and talkloft changes: UPSTREAM.md in this directory.
// Re-export all audio components
mod device;
mod recorder;
mod resampler;
mod visualizer;

pub use device::list_input_devices;
pub use recorder::{
    is_microphone_access_denied, is_no_input_device_error, AudioRecorder, VadPolicy,
};
pub use resampler::FrameResampler;
pub use visualizer::AudioVisualiser;
