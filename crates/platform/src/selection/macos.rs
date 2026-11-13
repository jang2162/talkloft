//! macOS: 앞 앱의 `AXFocusedUIElement` 에서 선택 텍스트·편집 가능 여부를 읽고, 선택 범위를 끝으로 접는다.

use core_foundation::base::CFType;
use objc2_app_kit::NSWorkspace;

use super::{classify, RefusedReason, SelectionRead};
use crate::ax;

/// 요청 하나의 상한(caret 과 같다). 응답 없는 앱이면 기본 6초를 기다린다.
const AX_MESSAGING_TIMEOUT_S: f32 = 0.1;

/// 앞 앱의 포커스된 요소. 권한이 없거나 못 읽으면 `None`.
fn focused_element() -> Option<CFType> {
    let pid = NSWorkspace::sharedWorkspace()
        .frontmostApplication()?
        .processIdentifier();
    let app = ax::application(pid)?;
    ax::set_timeout(&app, AX_MESSAGING_TIMEOUT_S);
    let focused = ax::copy_attribute(&app, "AXFocusedUIElement")?;
    // 돌려받은 요소에는 앱 요소의 상한이 따라오지 않는다.
    ax::set_timeout(&focused, AX_MESSAGING_TIMEOUT_S);
    Some(focused)
}

pub(super) fn read() -> SelectionRead {
    if crate::secure_input::is_enabled_now() {
        return SelectionRead::Refused(RefusedReason::SecureInput);
    }
    // 권한이 없으면 복사 키도 보낼 수 없다(키 보내기도 접근성 권한이다).
    if !handy_keys::check_accessibility() {
        return SelectionRead::Nothing;
    }
    let Some(focused) = focused_element() else {
        return SelectionRead::Unsupported;
    };
    let role = ax::copy_string(&focused, "AXRole");
    let subrole = ax::copy_string(&focused, "AXSubrole");
    // 비밀번호 칸이면 선택 텍스트를 묻지도 않는다.
    if role.as_deref() == Some(super::SECURE_TEXT_FIELD)
        || subrole.as_deref() == Some(super::SECURE_TEXT_FIELD)
    {
        return SelectionRead::Refused(RefusedReason::SecureField);
    }
    let selected = ax::copy_string(&focused, "AXSelectedText");
    let editable = selected.is_some()
        && ax::is_settable(&focused, "AXSelectedTextRange")
        && ax::is_settable(&focused, "AXValue");
    classify(role.as_deref(), subrole.as_deref(), selected, editable)
}

/// 포커스된 요소의 선택 범위를 (끝, 0) 으로. 접었으면 `Some(true)`, 선택이 없었으면 `Some(false)`, 범위를 읽거나
/// 바꾸지 못했으면 `None`(부르는 쪽이 화살표 키를 보낸다).
pub(super) fn collapse_by_accessibility() -> Option<bool> {
    let focused = focused_element()?;
    let value = ax::copy_attribute(&focused, "AXSelectedTextRange")?;
    let range = ax::cf_range(&value)?;
    if range.length <= 0 {
        return Some(false);
    }
    let end = ax::CFRange {
        location: range.location + range.length,
        length: 0,
    };
    ax::set_range(&focused, "AXSelectedTextRange", end).then_some(true)
}
