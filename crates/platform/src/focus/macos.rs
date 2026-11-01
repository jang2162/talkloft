//! macOS: `NSWorkspace.frontmostApplication`의 번들 ID·프로세스 ID와 접근성 API 창 제목.

use core_foundation::string::CFString;
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};

use super::{FocusError, FocusedApp, WindowTitle};
use crate::ax;

/// 응답하지 않는 앱에 접근성 요청이 걸리면 기본 6초를 기다린다. 녹음 시작 경로라 짧게 끊고
/// 창 제목 없이 간다(제목은 `window_title` 프로필 매칭에만 쓰인다).
const AX_MESSAGING_TIMEOUT_S: f32 = 0.25;

pub(super) fn focused_app() -> Result<FocusedApp, FocusError> {
    let workspace = NSWorkspace::sharedWorkspace();
    let app = workspace
        .frontmostApplication()
        .ok_or(FocusError::NoForegroundApp)?;
    let pid = app.processIdentifier();
    let app_id = app.bundleIdentifier().map(|id| id.to_string());
    let window_title = if handy_keys::check_accessibility() {
        focused_window_title(pid)
    } else {
        None
    };
    Ok(FocusedApp {
        app_id,
        window_title,
        pid: u32::try_from(pid).ok(),
        window: None,
        input_blocked: false,
    })
}

/// 프로세스 ID만 읽는다. 접근성 API를 부르지 않는다(`FocusProbe::focused_target`).
pub(super) fn focused_target() -> Result<FocusedApp, FocusError> {
    let app = NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .ok_or(FocusError::NoForegroundApp)?;
    Ok(FocusedApp {
        pid: u32::try_from(app.processIdentifier()).ok(),
        ..FocusedApp::default()
    })
}

/// `AXFocusedWindow`의 `AXTitle`. 권한이 없거나 창이 없으면 `None`. 권한 요청 창을 띄우지 않는다.
fn focused_window_title(pid: i32) -> Option<WindowTitle> {
    let app = ax::application(pid)?;
    ax::set_timeout(&app, AX_MESSAGING_TIMEOUT_S);
    let window = ax::copy_attribute(&app, "AXFocusedWindow")?;
    let title = ax::copy_attribute(&window, "AXTitle")?.downcast_into::<CFString>()?;
    let title = title.to_string();
    (!title.is_empty()).then(|| WindowTitle::new(title))
}

/// `NSRunningApplication.activateWithOptions`. 앱이 끝났거나 활성화를 거절하면 오류.
pub(super) fn activate(pid: u32) -> Result<(), FocusError> {
    let pid = i32::try_from(pid).map_err(|_| FocusError::NoForegroundApp)?;
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
        .ok_or(FocusError::NoForegroundApp)?;
    if app.activateWithOptions(NSApplicationActivationOptions::empty()) {
        Ok(())
    } else {
        Err(FocusError::Os("activation refused".into()))
    }
}
