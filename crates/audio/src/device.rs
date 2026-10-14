//! 입력 장치 목록과 설정(`audio.input_device`)의 장치 찾기.

use cpal::traits::{DeviceTrait, HostTrait};
use talkloft_config::config_file::AudioConfig;

use crate::error::AudioError;
use crate::handy;

/// `audio.input_device` 에서 시스템 기본 장치를 뜻하는 값(config.md).
pub const DEFAULT_INPUT_DEVICE: &str = "default";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputDeviceInfo {
    /// 설정 파일 `audio.input_device` 에 그대로 쓰는 이름. 기록(D-15)에도 이 이름이 남는다.
    pub name: String,
    pub is_default: bool,
}

/// 입력 장치 목록. 장치를 여는 것이 아니라서 macOS 마이크 권한 창이 뜨지 않는다.
pub fn list_input_devices() -> Result<Vec<InputDeviceInfo>, AudioError> {
    Ok(handy::list_input_devices()
        .map_err(AudioError::from_recorder)?
        .into_iter()
        .map(|d| InputDeviceInfo {
            name: d.name,
            is_default: d.is_default,
        })
        .collect())
}

/// 설정의 장치를 찾는다. 이름이 목록에 없으면(뽑혔거나 덮개를 닫은 내장 마이크, D-15) 경고를 남기고
/// 시스템 기본 장치로 녹음한다 — 녹음이 아예 안 되는 것보다 낫고, 실제로 쓴 장치 이름은
/// 돌려주는 이름으로 기록에 남는다. Handy 도 장치가 사라지면 기본 장치로 돌아간다.
pub(crate) fn resolve_input_device(
    config: &AudioConfig,
) -> Result<(cpal::Device, String), AudioError> {
    if config.input_device != DEFAULT_INPUT_DEVICE {
        let devices = handy::list_input_devices().map_err(AudioError::from_recorder)?;
        if let Some(found) = devices.into_iter().find(|d| d.name == config.input_device) {
            return Ok((found.device, found.name));
        }
        tracing::warn!(
            input_device = %config.input_device,
            "configured input device not found; using the system default"
        );
    }
    let device = handy::get_cpal_host()
        .default_input_device()
        .ok_or(AudioError::NoInputDevice)?;
    let name = device.name().unwrap_or_else(|_| "Unknown".into());
    Ok((device, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 사람이 확인하는 시험: `cargo test -p talkloft-audio -- --ignored --nocapture list_devices`.
    /// 장치를 열지 않으므로 권한 창은 뜨지 않는다. CI 러너에는 입력 장치가 없을 수 있어 기본은 건너뛴다.
    #[test]
    #[ignore = "depends on the machine's audio devices"]
    fn list_devices_prints_what_cpal_sees() {
        let devices = list_input_devices().expect("device listing");
        for device in &devices {
            println!(
                "input device: {:?} default={}",
                device.name, device.is_default
            );
        }
        println!("{} input device(s)", devices.len());
    }
}
