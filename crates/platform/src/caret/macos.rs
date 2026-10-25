//! macOS: 앞 앱의 `AXFocusedUIElement` → `AXSelectedTextRange` → `AXBoundsForRange`.
//!
//! 접근성 좌표는 전역 포인트(주 화면 왼쪽 위 원점, y 아래로)라 따로 뒤집지 않는다.

use objc2_app_kit::NSWorkspace;

use super::ScreenRect;
use crate::ax;

/// 요청 하나의 상한. 응답 없는 앱이면 기본 6초를 기다린다. 요청이 앱·요소에 걸쳐 셋이라 최악 약 0.3초이고,
/// 그보다 짧은 전체 상한은 앱(알약)이 따로 건다 — 넘으면 대체 위치로 띄운다.
const AX_MESSAGING_TIMEOUT_S: f32 = 0.1;

/// 권한이 없으면 묻지 않고 `None`. 요소가 텍스트 범위를 지원하지 않아도 `None`.
pub(super) fn caret_rect() -> Option<ScreenRect> {
    if !handy_keys::check_accessibility() {
        return None;
    }
    let pid = NSWorkspace::sharedWorkspace()
        .frontmostApplication()?
        .processIdentifier();
    let app = ax::application(pid)?;
    ax::set_timeout(&app, AX_MESSAGING_TIMEOUT_S);
    let focused = ax::copy_attribute(&app, "AXFocusedUIElement")?;
    // 돌려받은 요소에는 앱 요소의 상한이 따라오지 않는다.
    ax::set_timeout(&focused, AX_MESSAGING_TIMEOUT_S);
    let range = ax::copy_attribute(&focused, "AXSelectedTextRange")?;
    let bounds = ax::copy_parameterized(&focused, "AXBoundsForRange", &range)?;
    let rect = ax::cg_rect(&bounds)?;
    Some(ScreenRect {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    })
}
