//! 권한 확인(text-insertion.md 「권한과 Secure Input」, onboarding.md 「권한 (macOS)」).
//!
//! 여기 있는 확인 함수는 읽기만 한다. 권한 요청 창을 띄우는 API(`AXIsProcessTrustedWithOptions`의
//! 프롬프트, `AVCaptureDevice requestAccess`)는 부르지 않는다 — 언제 물을지는 첫 실행 안내가 정한다.
//!
//! 예외 하나: 접근성 판정의 이벤트 탭 시험([`accessibility_granted`])은 권한이 없을 때 접근성 요청 창을 띄울 수
//! 있다(Apple 개발자 포럼 122492 의 사용자 보고: 능동 탭은 접근성, 듣기 전용 탭은 입력 모니터링 요청이 뜬다.
//! 실증하지 못했다). 그래서 이 실행에서 사람이 접근성 「시스템 설정 열기」를 누른 뒤에만 탭을 만든다 — 창이
//! 뜨더라도 사람이 권한을 켜러 가는 순간에만 뜨고, 앱을 켜자마자는 뜨지 않는다.

use std::sync::atomic::{AtomicBool, Ordering};

/// 이 실행에서 [`open_accessibility_settings`] 를 불렀다. 그 뒤로만 탭 시험을 한다(머리 주석).
static ACCESSIBILITY_SETTINGS_OPENED: AtomicBool = AtomicBool::new(false);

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

/// 권한 상태 표시·준비 상태·단축키 다시 등록에 쓰는 접근성 판정. macOS가 아니면 늘 `true`.
///
/// `AXIsProcessTrusted()` 가 거짓이고 이 실행에서 접근성 설정 화면을 열었으면 이벤트 탭을 만들어 한 번 더 본다.
/// 실행 중에 시스템 설정에서 켠 권한을 `AXIsProcessTrusted()` 가 그 프로세스에 반영하지 않는 일이 있어서다(Darwin
/// 27 에서 4분 넘게 거짓, 다시 켜자 바로 참). 탭 생성은 만들 때마다 권한을 다시 묻는다고 알려져 있다(Apple 개발자
/// 포럼 727984: 「재시작 없이 바뀐 권한을 알아내는 믿을 만한 방법은 CGEventTapCreate 가 NULL 인지 보는 것뿐」).
/// 실행 중에 켠 권한이 이 길로 잡히는지는 사람이 확인한다(manual-check.md).
///
/// 이것이 참이어도 키 보내기가 먹는다는 뜻은 아니다 — 키를 보낼지는 [`accessibility_trusted_by_ax`] 로 정한다.
pub fn accessibility_granted() -> bool {
    #[cfg(target_os = "macos")]
    {
        trusted(
            handy_keys::check_accessibility,
            ACCESSIBILITY_SETTINGS_OPENED.load(Ordering::Relaxed),
            macos::event_tap_allowed,
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// `AXIsProcessTrusted()` 만 본 접근성 판정(탭 시험 없음). 붙여넣기 키 보내기에 쓴다 — 탭은 되는데 이것이 거짓인
/// 상태에서 `CGEventPost` 가 먹는지 확인한 적이 없다. macOS가 아니면 늘 `true`.
pub fn accessibility_trusted_by_ax() -> bool {
    #[cfg(target_os = "macos")]
    {
        handy_keys::check_accessibility()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// 1초마다 불리므로 탭 시험은 `ax` 가 거짓일 때만, 그리고 설정 화면을 연 뒤에만 한다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn trusted(ax: impl FnOnce() -> bool, settings_opened: bool, probe: impl FnOnce() -> bool) -> bool {
    ax() || (settings_opened && probe())
}

/// 시스템 설정의 접근성 화면을 연다(macOS). 다른 OS에서는 아무것도 하지 않는다.
pub fn open_accessibility_settings() -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        mark_opened_then(handy_keys::open_accessibility_settings)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

/// 여는 데 실패해도 표시는 남긴다. 사람은 이미 권한을 켜러 가려 했다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn mark_opened_then(open: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<()> {
    ACCESSIBILITY_SETTINGS_OPENED.store(true, Ordering::Relaxed);
    open()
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

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::c_void;

    type CfMachPortRef = *mut c_void;

    // CGEventTapLocation::kCGSessionEventTap, CGEventTapPlacement::kCGHeadInsertEventTap,
    // CGEventTapOptions::kCGEventTapOptionDefault, CGEventType::kCGEventKeyDown.
    const SESSION_EVENT_TAP: u32 = 1;
    const HEAD_INSERT_EVENT_TAP: u32 = 0;
    const TAP_OPTION_DEFAULT: u32 = 0;
    const KEY_DOWN: u64 = 10;

    type TapCallback = unsafe extern "C" fn(
        proxy: *mut c_void,
        event_type: u32,
        event: *mut c_void,
        user_info: *mut c_void,
    ) -> *mut c_void;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventTapCreate(
            tap: u32,
            place: u32,
            options: u32,
            events_of_interest: u64,
            callback: TapCallback,
            user_info: *mut c_void,
        ) -> CfMachPortRef;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFMachPortInvalidate(port: CfMachPortRef);
        fn CFRelease(value: *const c_void);
    }

    unsafe extern "C" fn pass_through(
        _proxy: *mut c_void,
        _event_type: u32,
        event: *mut c_void,
        _user_info: *mut c_void,
    ) -> *mut c_void {
        event
    }

    /// handy-keys 가 단축키에 쓰는 것과 같은 능동(`Default`) 키 탭을 만들 수 있는가. 만들면 런루프에 붙이지 않고
    /// 바로 해제한다.
    ///
    /// 듣기 전용(`ListenOnly`) 탭으로 보지 않는다 — 그것은 입력 모니터링 권한으로도 만들어져, 접근성 없이 단축키를
    /// 등록할 수 없는데도 참이 된다. 이 탭이 생기면 handy-keys 의 탭도 생긴다는 뜻이라 거짓 양성이 없다.
    pub(super) fn event_tap_allowed() -> bool {
        // SAFETY: plain C call with valid constants and a callback that never runs — the port is never added
        // to a run loop. A non-null result is an owned (+1) CFMachPort, released below exactly once.
        unsafe {
            let tap = CGEventTapCreate(
                SESSION_EVENT_TAP,
                HEAD_INSERT_EVENT_TAP,
                TAP_OPTION_DEFAULT,
                1 << KEY_DOWN,
                pass_through,
                std::ptr::null_mut(),
            );
            if tap.is_null() {
                return false;
            }
            CFMachPortInvalidate(tap);
            CFRelease(tap);
            true
        }
    }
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

    #[test]
    fn event_tap_is_tried_only_when_ax_says_no_after_settings_were_opened() {
        let probed = std::cell::Cell::new(false);
        let probed = &probed;
        let probe = |answer| {
            move || {
                probed.set(true);
                answer
            }
        };
        assert!(trusted(|| true, true, probe(false)));
        assert!(
            !probed.get(),
            "AXIsProcessTrusted 가 참이면 탭을 만들지 않는다"
        );
        assert!(!trusted(|| false, false, probe(true)));
        assert!(
            !probed.get(),
            "설정 화면을 열기 전에는 탭을 만들지 않는다(요청 창이 뜰 수 있다)"
        );
        assert!(trusted(|| false, true, probe(true)));
        assert!(probed.get());
        assert!(!trusted(|| false, true, probe(false)));
    }

    #[test]
    fn opening_accessibility_settings_marks_this_run() {
        // 실제 시스템 설정은 열지 않는다(사람 화면). 여는 함수가 실패해도 표시는 남는다.
        let result = mark_opened_then(|| Err(std::io::Error::other("no settings app")));
        assert!(result.is_err());
        assert!(ACCESSIBILITY_SETTINGS_OPENED.load(Ordering::Relaxed));
    }

    /// `AXIsProcessTrusted()` 와 탭 시험을 따로 읽어 출력한다. 돌리는 터미널 앱에 접근성이 없으면 탭 시험이
    /// 요청 창을 띄울 수 있다(머리 주석).
    ///
    /// `cargo test -p talkloft-platform -- --ignored --nocapture reads_real_event_tap_probe`
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "실제 OS 권한 상태를 읽는다. 수동 확인용"]
    fn reads_real_event_tap_probe() {
        println!(
            "AXIsProcessTrusted={} event_tap_allowed={}",
            handy_keys::check_accessibility(),
            macos::event_tap_allowed()
        );
    }
}
