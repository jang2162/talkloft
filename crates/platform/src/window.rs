//! 우리 창이 화면에 있는지 윈도 서버에 묻는다(D-63).
//!
//! 미리보기 패널을 닫은(`orderOut`) 뒤 붙여넣기 키를 보내기 전에 쓴다. AppKit 의 창 상태(`isVisible`·`isKeyWindow`)는
//! `orderOut` 을 부르는 즉시 바뀌지만, 윈도 서버가 그것을 반영해 키보드 포커스를 대상 앱에 돌려주는 것은 메인 런 루프가
//! 돈 뒤일 수 있다. 그래서 같은 프로세스의 상태가 아니라 윈도 서버의 화면 목록을 본다.

/// `window_number`(`NSWindow.windowNumber`)인 창이 윈도 서버의 화면 목록에 있는지. 목록을 받지 못하면(GUI 세션 없음
/// 등) `None`. 메인 스레드가 아니어도 된다.
#[cfg(target_os = "macos")]
pub fn on_screen(window_number: u32) -> Option<bool> {
    use core_foundation::array::{CFArrayGetCount, CFArrayGetValueAtIndex, CFArrayRef};
    use core_foundation::base::CFRelease;

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        /// 창 ID(`CGWindowID`)의 배열. 값은 포인터 자리에 ID 를 그대로 담는다(객체가 아니다).
        fn CGWindowListCreate(option: u32, relative_to_window: u32) -> CFArrayRef;
    }
    const ON_SCREEN_ONLY: u32 = 1 << 0;
    const NULL_WINDOW: u32 = 0;

    // SAFETY: 인자는 값뿐이다. 돌려받은 배열은 우리가 소유하고(Create 규칙) 아래에서 한 번 놓는다.
    let list = unsafe { CGWindowListCreate(ON_SCREEN_ONLY, NULL_WINDOW) };
    if list.is_null() {
        return None;
    }
    // SAFETY: `list` 는 위에서 받은 유효한 배열이고, 범위 안의 인덱스만 읽는다.
    let found = unsafe {
        (0..CFArrayGetCount(list))
            .any(|i| CFArrayGetValueAtIndex(list, i) as usize == window_number as usize)
    };
    // SAFETY: 위에서 받은 배열을 한 번만 놓는다.
    unsafe { CFRelease(list.cast()) };
    Some(found)
}

/// macOS 밖에서는 묻지 않는다(Windows 패널 동작은 D-40 단계).
#[cfg(not(target_os = "macos"))]
pub fn on_screen(_window_number: u32) -> Option<bool> {
    None
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// 없는 창 번호는 화면에 없다. GUI 세션이 없는 기계(목록이 `None`)에서는 판정하지 않는다.
    #[test]
    fn a_window_that_does_not_exist_is_not_on_screen() {
        if let Some(on) = on_screen(u32::MAX - 1) {
            assert!(!on);
        }
    }
}
