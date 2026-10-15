//! macOS: 앞 앱의 `AXFocusedUIElement` → `AXSelectedTextRange` → `AXBoundsForRange`.
//!
//! 접근성 좌표는 전역 포인트(주 화면 왼쪽 위 원점, y 아래로)라 따로 뒤집지 않는다.

use std::ffi::c_void;

use core_foundation::base::{CFType, CFTypeID, CFTypeRef, TCFType};
use core_foundation::string::{CFString, CFStringRef};
use objc2_app_kit::NSWorkspace;

use super::ScreenRect;

type AXUIElementRef = *const c_void;
type AXValueRef = *const c_void;
type AXError = i32;
const AX_ERROR_SUCCESS: AXError = 0;
/// `kAXValueCGRectType`.
const AX_VALUE_CG_RECT_TYPE: u32 = 3;

/// 요청 하나의 상한. 응답 없는 앱이면 기본 6초를 기다린다. 요청이 앱·요소에 걸쳐 셋이라 최악 약 0.3초이고,
/// 그보다 짧은 전체 상한은 앱(알약)이 따로 건다 — 넘으면 대체 위치로 띄운다.
const AX_MESSAGING_TIMEOUT_S: f32 = 0.1;

#[repr(C)]
#[derive(Default)]
struct CGRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> AXError;
    fn AXUIElementCopyParameterizedAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        parameter: CFTypeRef,
        value: *mut CFTypeRef,
    ) -> AXError;
    fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, timeout: f32) -> AXError;
    fn AXValueGetTypeID() -> CFTypeID;
    fn AXValueGetValue(value: AXValueRef, value_type: u32, out: *mut c_void) -> u8;
}

/// 권한이 없으면 묻지 않고 `None`. 요소가 텍스트 범위를 지원하지 않아도 `None`.
pub(super) fn caret_rect() -> Option<ScreenRect> {
    if !handy_keys::check_accessibility() {
        return None;
    }
    let pid = NSWorkspace::sharedWorkspace()
        .frontmostApplication()?
        .processIdentifier();
    // SAFETY: AXUIElementCreateApplication follows the Create Rule; wrapping hands the
    // reference to CFType, which releases it on drop.
    let raw = unsafe { AXUIElementCreateApplication(pid) };
    if raw.is_null() {
        return None;
    }
    let app = unsafe { CFType::wrap_under_create_rule(raw) };
    set_timeout(&app);
    let focused = copy_attribute(&app, "AXFocusedUIElement")?;
    // 돌려받은 요소에는 앱 요소의 상한이 따라오지 않는다.
    set_timeout(&focused);
    let range = copy_attribute(&focused, "AXSelectedTextRange")?;
    let bounds = copy_parameterized(&focused, "AXBoundsForRange", &range)?;
    cg_rect(&bounds)
}

fn set_timeout(element: &CFType) {
    // SAFETY: `element` is a live AXUIElement.
    unsafe { AXUIElementSetMessagingTimeout(element.as_CFTypeRef(), AX_MESSAGING_TIMEOUT_S) };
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

fn copy_parameterized(element: &CFType, attribute: &str, parameter: &CFType) -> Option<CFType> {
    let attribute = CFString::new(attribute);
    let mut value: CFTypeRef = std::ptr::null();
    // SAFETY: as in `copy_attribute`; `parameter` is a live CF object owned by the caller.
    let error = unsafe {
        AXUIElementCopyParameterizedAttributeValue(
            element.as_CFTypeRef(),
            attribute.as_concrete_TypeRef(),
            parameter.as_CFTypeRef(),
            &mut value,
        )
    };
    if error != AX_ERROR_SUCCESS || value.is_null() {
        return None;
    }
    Some(unsafe { CFType::wrap_under_create_rule(value) })
}

/// `AXValue` 가 아닌 것을 `AXValueGetValue` 에 넘기면 안 되므로 형부터 본다.
fn cg_rect(value: &CFType) -> Option<ScreenRect> {
    // SAFETY: AXValueGetTypeID has no preconditions.
    if value.type_of() != unsafe { AXValueGetTypeID() } {
        return None;
    }
    let mut rect = CGRect::default();
    // SAFETY: `value` is an AXValue; AXValueGetValue writes a CGRect only when the type matches.
    let ok = unsafe {
        AXValueGetValue(
            value.as_CFTypeRef(),
            AX_VALUE_CG_RECT_TYPE,
            (&mut rect as *mut CGRect).cast(),
        )
    };
    (ok != 0).then_some(ScreenRect {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    })
}
