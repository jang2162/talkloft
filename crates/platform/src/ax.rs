//! macOS 접근성(AX) API 선언과 공용 도우미. 포커스 앱의 창 제목(`focus`)과 캐럿 위치(`caret`)가 같이 쓴다.
//!
//! 권한을 묻지 않는다. 권한이 없으면 요청이 실패해 `None` 이 된다.

use std::ffi::c_void;

use core_foundation::base::{CFType, CFTypeID, CFTypeRef, TCFType};
use core_foundation::string::{CFString, CFStringRef};

type AXUIElementRef = *const c_void;
type AXValueRef = *const c_void;
type AXError = i32;
const AX_ERROR_SUCCESS: AXError = 0;
/// `kAXValueCGRectType`.
const AX_VALUE_CG_RECT_TYPE: u32 = 3;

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

#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct CGRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// 프로세스 `pid` 의 앱 요소.
pub(crate) fn application(pid: i32) -> Option<CFType> {
    // SAFETY: AXUIElementCreateApplication follows the Create Rule; wrapping hands the
    // reference to CFType, which releases it on drop.
    let raw = unsafe { AXUIElementCreateApplication(pid) };
    if raw.is_null() {
        return None;
    }
    Some(unsafe { CFType::wrap_under_create_rule(raw) })
}

/// 요청 하나의 상한. 응답 없는 앱이면 기본 6초를 기다린다. 돌려받은 요소에는 이 상한이 따라오지 않는다.
pub(crate) fn set_timeout(element: &CFType, seconds: f32) {
    // SAFETY: `element` is a live AXUIElement.
    unsafe { AXUIElementSetMessagingTimeout(element.as_CFTypeRef(), seconds) };
}

pub(crate) fn copy_attribute(element: &CFType, attribute: &str) -> Option<CFType> {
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

pub(crate) fn copy_parameterized(
    element: &CFType,
    attribute: &str,
    parameter: &CFType,
) -> Option<CFType> {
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
pub(crate) fn cg_rect(value: &CFType) -> Option<CGRect> {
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
    (ok != 0).then_some(rect)
}
