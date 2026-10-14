//! VAD 백엔드를 설정(`vad`)으로 조립한다.

use std::path::PathBuf;

use talkloft_config::config_file::{VadBackend, VadConfig};

use crate::error::AudioError;
use crate::handy::vad::{frames_for_duration_ms, SmoothedVad, VAD_ONSET_MS, VAD_PREFILL_MS};
use crate::handy::{EarshotVad, SileroVad};

pub use crate::handy::vad::{VadError, VadFrame, VoiceActivityDetector};

/// Handy `managers/audio.rs` 의 값. 설정에 두지 않는다 — D-13 이 평가로 정하는 것은 쉼 길이와
/// 최대 조각 길이이고, 판정 문턱값은 Handy 가 조정해 둔 값을 그대로 쓴다.
pub const SILERO_THRESHOLD: f32 = 0.3;
pub const EARSHOT_THRESHOLD: f32 = 0.5;

/// 설정 파일 밖에서 받아야 하는 VAD 자원.
#[derive(Debug, Clone, Default)]
pub struct VadResources {
    /// Silero VAD v4 ONNX 모델(`silero_vad_v4.onnx`). 앱 리소스에 들어간다(models.md). Earshot 은 필요 없다.
    pub silero_model: Option<PathBuf>,
}

/// 설정의 백엔드에 Handy 의 스무딩(프리롤·시작 판정)을 씌운다. 말끝 유지 길이는 `pause_ms` 다.
pub fn build_detector(
    config: &VadConfig,
    resources: &VadResources,
) -> Result<Box<dyn VoiceActivityDetector>, AudioError> {
    let inner: Box<dyn VoiceActivityDetector> = match config.backend {
        VadBackend::Silero => {
            let model = resources
                .silero_model
                .as_ref()
                .ok_or(AudioError::MissingSileroModel)?;
            Box::new(SileroVad::new(model, SILERO_THRESHOLD)?)
        }
        VadBackend::Earshot => Box::new(EarshotVad::new(EARSHOT_THRESHOLD)?),
    };
    smooth(inner, config.pause_ms)
}

/// 쉼 판정을 스무딩의 말끝 유지(hangover)에 싣는다. 유지가 `h` 프레임이면 `h + 1` 번째 무음
/// 프레임에서 말이 끝난 것으로 보므로, `pause_ms` 를 덮는 프레임 수에서 하나를 뺀다.
/// 그래야 `pause_ms` 이상 쉬었을 때 바로 자르고, 그보다 짧은 쉼에서는 자르지 않는다.
pub(crate) fn smooth(
    inner: Box<dyn VoiceActivityDetector>,
    pause_ms: u32,
) -> Result<Box<dyn VoiceActivityDetector>, AudioError> {
    if pause_ms == 0 {
        return Err(AudioError::InvalidVadSetting("pause_ms must be positive"));
    }
    let frame = inner.frame_samples();
    let pause_frames = frames_for_duration_ms(u64::from(pause_ms), frame);
    Ok(Box::new(SmoothedVad::new(
        inner,
        frames_for_duration_ms(VAD_PREFILL_MS, frame),
        pause_frames - 1,
        frames_for_duration_ms(VAD_ONSET_MS, frame),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silero_without_model_path_is_rejected() {
        let config = VadConfig::default();
        assert!(matches!(
            build_detector(&config, &VadResources::default()),
            Err(AudioError::MissingSileroModel)
        ));
    }

    #[test]
    fn earshot_builds_without_resources() {
        let config = VadConfig {
            backend: VadBackend::Earshot,
            ..VadConfig::default()
        };
        let detector = build_detector(&config, &VadResources::default()).unwrap();
        assert_eq!(detector.frame_samples(), 256);
    }

    #[test]
    fn zero_pause_is_rejected() {
        let config = VadConfig {
            backend: VadBackend::Earshot,
            pause_ms: 0,
            ..VadConfig::default()
        };
        assert!(matches!(
            build_detector(&config, &VadResources::default()),
            Err(AudioError::InvalidVadSetting(_))
        ));
    }
}
