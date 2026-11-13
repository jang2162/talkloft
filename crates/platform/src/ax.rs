//! macOS 접근성(AX) API 선언과 공용 도우미. 포커스 앱의 창 제목(`focus`)·캐럿 위치(`caret`)·선택 텍스트(`selection`)가
//! 같이 쓴다.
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
/// `kAXValueCFRangeType`.
const AX_VALUE_CF_RANGE_TYPE: u32 = 4;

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
    fn AXUIElementIsAttributeSettable(
        element: AXUIElementRef,
        attribute: CFStringRef,
        settable: *mut u8,
    ) -> AXError;
    fn AXUIElementSetAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: CFTypeRef,
    ) -> AXError;
    fn AXValueCreate(value_type: u32, value: *const c_void) -> AXValueRef;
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

/// `CFRange`(위치와 길이, UTF-16 단위).
#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CFRange {
    pub location: isize,
    pub length: isize,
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

/// 문자열 속성(`AXRole`, `AXSelectedText` 등). 속성이 없거나 문자열이 아니면 `None`.
pub(crate) fn copy_string(element: &CFType, attribute: &str) -> Option<String> {
    copy_attribute(element, attribute)?
        .downcast::<CFString>()
        .map(|s| s.to_string())
}

/// 속성을 바꿀 수 있는가. 묻지 못하면 `false`.
pub(crate) fn is_settable(element: &CFType, attribute: &str) -> bool {
    let attribute = CFString::new(attribute);
    let mut settable: u8 = 0;
    // SAFETY: `element` is a live AXUIElement; `settable` is a valid out pointer.
    let error = unsafe {
        AXUIElementIsAttributeSettable(
            element.as_CFTypeRef(),
            attribute.as_concrete_TypeRef(),
            &mut settable,
        )
    };
    error == AX_ERROR_SUCCESS && settable != 0
}

/// `AXValue` 의 `CFRange`. 형이 다르면 `None`.
pub(crate) fn cf_range(value: &CFType) -> Option<CFRange> {
    // SAFETY: AXValueGetTypeID has no preconditions.
    if value.type_of() != unsafe { AXValueGetTypeID() } {
        return None;
    }
    let mut range = CFRange::default();
    // SAFETY: `value` is an AXValue; AXValueGetValue writes a CFRange only when the type matches.
    let ok = unsafe {
        AXValueGetValue(
            value.as_CFTypeRef(),
            AX_VALUE_CF_RANGE_TYPE,
            (&mut range as *mut CFRange).cast(),
        )
    };
    (ok != 0).then_some(range)
}

/// `attribute` 를 `range` 로 바꾼다(`AXSelectedTextRange`). 바꿨으면 `true`.
pub(crate) fn set_range(element: &CFType, attribute: &str, range: CFRange) -> bool {
    // SAFETY: AXValueCreate copies the CFRange; the result follows the Create Rule.
    let raw = unsafe { AXValueCreate(AX_VALUE_CF_RANGE_TYPE, (&range as *const CFRange).cast()) };
    if raw.is_null() {
        return false;
    }
    let value = unsafe { CFType::wrap_under_create_rule(raw) };
    let attribute = CFString::new(attribute);
    // SAFETY: `element` is a live AXUIElement and `value` a live AXValue.
    let error = unsafe {
        AXUIElementSetAttributeValue(
            element.as_CFTypeRef(),
            attribute.as_concrete_TypeRef(),
            value.as_CFTypeRef(),
        )
    };
    error == AX_ERROR_SUCCESS
}
