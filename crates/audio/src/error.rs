use crate::handy::vad::VadError;
#[cfg(feature = "capture")]
use crate::handy::{is_microphone_access_denied, is_no_input_device_error};

/// 녹음·VAD 실패. 메시지에는 장치 이름과 크기만 들어가고 오디오 샘플은 들어가지 않는다.
#[derive(Debug, Clone, thiserror::Error)]
pub enum AudioError {
    #[error("no input device found")]
    NoInputDevice,
    /// macOS 마이크 권한, Windows 마이크 개인정보 설정이 막은 경우.
    #[error("microphone access denied: {0}")]
    PermissionDenied(String),
    #[error("audio device error: {0}")]
    Device(String),
    #[error("silero VAD needs a model file path (VadResources::silero_model)")]
    MissingSileroModel,
    #[error("invalid vad setting: {0}")]
    InvalidVadSetting(&'static str),
    #[error("no recording in progress")]
    NotRecording,
    #[error("a recording is already in progress")]
    AlreadyRecording,
    #[error(transparent)]
    Vad(#[from] VadError),
}

#[cfg(feature = "capture")]
impl AudioError {
    /// 가져온 Handy 녹음기는 `Box<dyn Error>` 를 돌려준다. 분류는 Handy 의 문자열 판정을 그대로 쓴다.
    pub(crate) fn from_recorder(error: Box<dyn std::error::Error>) -> Self {
        let message = error.to_string();
        if is_microphone_access_denied(&message) {
            Self::PermissionDenied(message)
        } else if is_no_input_device_error(&message) {
            Self::NoInputDevice
        } else {
            Self::Device(message)
        }
    }
}

#[cfg(all(test, feature = "capture"))]
mod tests {
    use super::*;

    #[test]
    fn recorder_errors_are_classified() {
        let denied: Box<dyn std::error::Error> = "Access is denied. (0x80070005)".into();
        assert!(matches!(
            AudioError::from_recorder(denied),
            AudioError::PermissionDenied(_)
        ));
        let missing: Box<dyn std::error::Error> = "No input device found".into();
        assert!(matches!(
            AudioError::from_recorder(missing),
            AudioError::NoInputDevice
        ));
        let other: Box<dyn std::error::Error> = "stream config rejected".into();
        assert!(matches!(
            AudioError::from_recorder(other),
            AudioError::Device(_)
        ));
    }
}
