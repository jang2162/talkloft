//! macOS: `NSWorkspace.frontmostApplication`의 번들 ID·프로세스 ID와 접근성 API 창 제목.

use std::ffi::c_void;

use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::string::{CFString, CFStringRef};
use objc2_app_kit::NSWorkspace;

use super::{FocusError, FocusedApp, WindowTitle};

type AXUIElementRef = *const c_void;
type AXError = i32;
const AX_ERROR_SUCCESS: AXError = 0;

/// 응답하지 않는 앱에 접근성 요청이 걸리면 기본 6초를 기다린다. 녹음 시작 경로라 짧게 끊고
/// 창 제목 없이 간다(제목은 `window_title` 프로필 매칭에만 쓰인다).
const AX_MESSAGING_TIMEOUT_S: f32 = 0.25;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> AXError;
    fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, timeout: f32) -> AXError;
}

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
    // SAFETY: AXUIElementCreateApplication follows the Create Rule; wrapping hands the
    // reference to CFType, which releases it on drop.
    let raw = unsafe { AXUIElementCreateApplication(pid) };
    if raw.is_null() {
        return None;
    }
    let app = unsafe { CFType::wrap_under_create_rule(raw) };
    unsafe { AXUIElementSetMessagingTimeout(app.as_CFTypeRef(), AX_MESSAGING_TIMEOUT_S) };
    let window = copy_attribute(&app, "AXFocusedWindow")?;
    let title = copy_attribute(&window, "AXTitle")?.downcast_into::<CFString>()?;
    let title = title.to_string();
    (!title.is_empty()).then(|| WindowTitle::new(title))
}

fn copy_attribute(element: &CFType, attribute: &str) -> Option<CFType> {
    let attribute = CFString::new(attribute);
    let mut value: CFTypeRef = std::ptr::null();
    // SAFETY: `element` is a live AXUIElement; on success `value` is a +1 reference we own.
    let error = unsafe {
        AXUIElementCopyAttributeValue(
            element.as_CFTypeRef(),
            attribute.as_concrete_TypeRef(),
            &mut value,
        )
    };
    if error != AX_ERROR_SUCCESS || value.is_null() {
        return None;
    }
    Some(unsafe { CFType::wrap_under_create_rule(value) })
}
