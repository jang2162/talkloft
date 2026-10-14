//! 권한 확인(text-insertion.md 「권한과 Secure Input」, onboarding.md 「권한 (macOS)」).
//!
//! 여기 있는 확인 함수는 읽기만 한다. 권한 요청 창을 띄우는 API(`AXIsProcessTrustedWithOptions`의
//! 프롬프트, `AVCaptureDevice requestAccess`)는 부르지 않는다 — 언제 물을지는 첫 실행 안내가 정한다.

/// 권한 하나의 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionState {
    Granted,
    Denied,
    /// 아직 묻지 않았다(macOS 마이크).
    NotDetermined,
    /// 기기 관리 정책 등으로 사용자가 바꿀 수 없다(macOS 마이크).
    Restricted,
    /// 이 OS에는 그런 권한이 없다.
    NotRequired,
    /// 이 OS에서는 미리 알 수 없다. 장치를 열 때 실패로 드러난다(Windows 마이크 개인정보 설정).
    Unknown,
}

/// 첫 실행 안내와 진단 정보 내보내기(logging.md 「권한 상태」)에 쓰는 권한 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionStatus {
    /// 단축키·붙여넣기·창 제목에 필요하다(macOS).
    pub accessibility: PermissionState,
    pub microphone: PermissionState,
}

/// 지금 권한 상태를 읽는다. 요청 창을 띄우지 않는다.
pub fn check_permissions() -> PermissionStatus {
    PermissionStatus {
        accessibility: if cfg!(target_os = "macos") {
            if accessibility_granted() {
                PermissionState::Granted
            } else {
                PermissionState::Denied
            }
        } else {
            PermissionState::NotRequired
        },
        microphone: microphone_state(),
    }
}

/// 키 입력·단축키에 필요한 접근성 권한이 있는가. macOS가 아니면 늘 `true`.
pub fn accessibility_granted() -> bool {
    #[cfg(target_os = "macos")]
    {
        handy_keys::check_accessibility()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// 시스템 설정의 접근성 화면을 연다(macOS). 다른 OS에서는 아무것도 하지 않는다.
pub fn open_accessibility_settings() -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        handy_keys::open_accessibility_settings()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

/// 마이크 개인정보 설정 화면을 연다.
pub fn open_microphone_settings() -> std::io::Result<()> {
    let target = if cfg!(target_os = "macos") {
        "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
    } else if cfg!(windows) {
        "ms-settings:privacy-microphone"
    } else {
        return Ok(());
    };
    open_url(target)
}

fn open_url(target: &str) -> std::io::Result<()> {
    let mut command = if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", target]);
        c
    } else {
        let mut c = std::process::Command::new("open");
        c.arg(target);
        c
    };
    command.spawn()?.wait()?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn microphone_state() -> PermissionState {
    use objc2::msg_send;
    use objc2::runtime::AnyClass;
    use objc2_foundation::{NSInteger, NSString};

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVMediaTypeAudio: &'static NSString;
    }

    let Some(class) = AnyClass::get(c"AVCaptureDevice") else {
        return PermissionState::Unknown;
    };
    // SAFETY: `authorizationStatusForMediaType:` is a class method taking an AVMediaType
    // (NSString) and returning AVAuthorizationStatus (NSInteger). It only reads state.
    let status: NSInteger =
        unsafe { msg_send![class, authorizationStatusForMediaType: AVMediaTypeAudio] };
    match status {
        0 => PermissionState::NotDetermined,
        1 => PermissionState::Restricted,
        2 => PermissionState::Denied,
        3 => PermissionState::Granted,
        _ => PermissionState::Unknown,
    }
}

#[cfg(not(target_os = "macos"))]
fn microphone_state() -> PermissionState {
    PermissionState::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 실제 권한 상태를 읽어 출력한다. 읽기만 하고 요청 창을 띄우지 않는다.
    ///
    /// `cargo test -p talkloft-platform -- --ignored --nocapture reads_real_permission_status`
    #[test]
    #[ignore = "실제 OS 권한 상태를 읽는다. 수동 확인용"]
    fn reads_real_permission_status() {
        println!("{:?}", check_permissions());
    }
}
