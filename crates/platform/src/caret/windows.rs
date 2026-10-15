//! Windows: 앞 창 스레드의 `GetGUIThreadInfo` `rcCaret`(캐럿 창의 클라이언트 좌표)을 `ClientToScreen` 으로 화면 좌표로.
//!
//! 앱이 모니터별 DPI 인식이라 결과는 물리 픽셀이다. 시스템 캐럿(`CreateCaret`)을 쓰지 않는 앱은 `hwndCaret` 이
//! 비어 `None` 이다. 둘 다 메시지를 보내지 않는 조회라 응답 없는 앱에도 걸리지 않는다.

use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO,
};

use super::ScreenRect;

pub(super) fn caret_rect() -> Option<ScreenRect> {
    // SAFETY: plain Win32 queries on the foreground window's thread; no state is changed.
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_invalid() {
            return None;
        }
        let thread = GetWindowThreadProcessId(foreground, None);
        if thread == 0 {
            return None;
        }
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        GetGUIThreadInfo(thread, &mut info).ok()?;
        if info.hwndCaret.is_invalid() {
            return None;
        }
        let rc = info.rcCaret;
        let mut top_left = POINT {
            x: rc.left,
            y: rc.top,
        };
        let mut bottom_right = POINT {
            x: rc.right,
            y: rc.bottom,
        };
        if !ClientToScreen(info.hwndCaret, &mut top_left).as_bool()
            || !ClientToScreen(info.hwndCaret, &mut bottom_right).as_bool()
        {
            return None;
        }
        Some(ScreenRect {
            x: f64::from(top_left.x),
            y: f64::from(top_left.y),
            width: f64::from(bottom_right.x - top_left.x),
            height: f64::from(bottom_right.y - top_left.y),
        })
    }
}
