//! 눌러도 앱을 활성화하지 않는 패널(macOS). 녹음 알약과 미리보기 패널이 tao 가 만든 창을 이것으로 바꾼다(D-38).
//!
//! 창 클래스 바꾸기: tao 의 창은 `TaoWindow`(`NSWindow` 의 하위 클래스, 덧붙인 ivar `focusable` 하나)다. 같은 ivar 를
//! 가진 `NSPanel` 하위 클래스를 런타임에 만들어([`panel_class`]) `object_setClass` 로 바꾼다(tauri-nspanel 과 같은 방법).
//! `NSPanel` 은 `NSWindow` 에 ivar 를 더하지 않아 객체 크기가 그대로다. `TaoWindow` 의 `sendEvent:` 는 창 배경을 끌어
//! 옮기는 일만 하고(tao 0.37 `send_event`) 두 창은 그것을 쓰지 않아, 클래스를 바꾸며 잃어도 된다.
//!
//! 키를 받을지는 클래스가 정한다. 미리보기 패널은 키 윈도가 될 수 있고(`preview_panel`), 알약은 될 수 없다(`pill`).

use std::ffi::CStr;

use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, NSObjectProtocol, Sel};
use objc2::{class, msg_send, sel};
use objc2_app_kit::{
    NSPanel, NSScreenSaverWindowLevel, NSWindow, NSWindowAnimationBehavior,
    NSWindowCollectionBehavior, NSWindowLevel, NSWindowStyleMask,
};

/// 창을 띄우고 내릴 때의 AppKit 자동 애니메이션. 끈다(D-64). 기본값이면 패널의 `orderOut` 이 약 170ms 페이드를 돌려 화면
/// 목록에서 빠지기까지 260~280ms 가 걸리고, 그만큼 미리보기 입력이 늦는다(D-63 은 빠질 때까지 키를 붙잡는다). 알약은 닫힌 뒤
/// 페이드로 남아 있지 않게 한다. 띄울 때는 기본값에서도 페이드가 없다(알파가 처음부터 1). 프로브 `fade` 로 다시 잰다.
const ANIMATION: NSWindowAnimationBehavior = NSWindowAnimationBehavior::None;

/// [`convert`] 가 한 일. 실제 앱 로그와 프로브(`examples/preview_panel_probe.rs`)가 같은 값을 적는다.
#[derive(Clone, Copy, Debug)]
pub struct Converted {
    /// 활성화 방지를 켜는 `_setPreventsActivation:` 을 불렀는가(그 선택자가 없으면 `false`).
    pub prevents_activation_set: bool,
    /// 바꾼 뒤 AppKit 이 이 창을 활성화를 막는 창으로 다루는가([`prevents_activation`]). 못 읽으면 `None`.
    pub prevents_activation: Option<bool>,
}

/// `ns_window` 를 `class` 의 활성화되지 않는 패널로 바꾸고, 다른 앱의 전체 화면 Space 위에도 뜨게 한다.
///
/// `styleMask` 에 `NonactivatingPanel` 을 더하는 것만으로는 「활성화를 막는 창」이 되지 않는다. AppKit 은 창을 만들 때의
/// 스타일로 활성화 방지(`_preventsActivation`)를 정하고, 만든 뒤 `setStyleMask:` 로 더하면 `_isNonactivatingPanel` 만
/// 켜지고 활성화 방지는 꺼진 채 남는다(macOS 27.2 에서 `examples/preview_panel_probe.rs flags` 로 본 값). 그러면
/// `makeKeyWindow` 로 패널이 키 윈도가 되어도(대상 앱 창 제목이 흐려진다) 실제 키보드 이벤트가 패널에 오지 않는다 —
/// 실제 앱 확인 1회차(2026-11-11)에 본 것이다. 비공개 `-[NSWindow _setPreventsActivation:]` 이 그것을 켠다(Wine
/// `winemac.drv` 가 같은 이유로 2022년부터 부른다). 비공개라 선택자가 있을 때만 부르고, 없으면
/// `prevents_activation_set = false` 로 알린다.
///
/// # Safety
///
/// 메인 스레드에서 부른다. `ns_window` 는 ivar 를 `focusable`(`BOOL`) 하나만 더한 `NSWindow` 하위 클래스(tao 의
/// `TaoWindow`)의 객체이고, `class` 는 [`panel_class`] 로 만든 것이어야 한다 — 같은 ivar 를 가진 클래스로 바꾼다.
pub unsafe fn convert(ns_window: &NSWindow, class: &'static AnyClass) -> Converted {
    let object = std::ptr::from_ref(ns_window).cast_mut().cast::<AnyObject>();
    // SAFETY: 바꿀 클래스는 `NSPanel`(ivar 를 더하지 않는 `NSWindow` 하위 클래스)의 하위 클래스이고 호출자가 보장한
    // 원래 클래스와 같은 ivar(`focusable`)를 가진다. 메인 스레드다.
    unsafe {
        objc2::ffi::object_setClass(object, class);
    }
    // SAFETY: 위에서 클래스를 바꾼 같은 객체다.
    let panel = unsafe { &*std::ptr::from_ref(ns_window).cast::<NSPanel>() };
    ns_window.setStyleMask(ns_window.styleMask() | NSWindowStyleMask::NonactivatingPanel);
    let selector = sel!(_setPreventsActivation:);
    let prevents_activation_set = ns_window.respondsToSelector(selector);
    if prevents_activation_set {
        // SAFETY: 선택자가 있음을 위에서 확인했다. 인자는 `BOOL` 하나, 반환은 없다(Wine `winemac.drv` 와 같은 형식).
        let () = unsafe { msg_send![ns_window, _setPreventsActivation: true] };
    }
    panel.setFloatingPanel(true);
    // 앱이 활성 앱이 아닌 것이 보통이라 켜져 있으면 패널이 보이지 않는다.
    ns_window.setHidesOnDeactivate(false);
    ns_window.setCollectionBehavior(collection_behavior(ns_window.collectionBehavior()));
    ns_window.setLevel(window_level());
    ns_window.setAnimationBehavior(ANIMATION);
    Converted {
        prevents_activation_set,
        prevents_activation: prevents_activation(ns_window),
    }
}

/// AppKit 이 이 창을 「활성화를 막는 창」으로 다루는가(비공개 `-[NSWindow _preventsActivation]`). 창을 바꿀 때의 로그와
/// 프로브에만 쓴다 — 시험으로는 이 값을 볼 수 없다(메인 스레드 창이 필요하다). 선택자가 없으면 `None`.
pub fn prevents_activation(ns_window: &NSWindow) -> Option<bool> {
    if !ns_window.respondsToSelector(sel!(_preventsActivation)) {
        return None;
    }
    // SAFETY: 선택자가 있음을 위에서 확인했다. 인자 없음, 반환 `BOOL`.
    Some(unsafe { msg_send![ns_window, _preventsActivation] })
}

/// `NSPanel` 하위 클래스 `name` 을 만들어 등록한다. 메인 윈도는 될 수 없고, 키 윈도는 `can_become_key` 를 따른다. tao 가
/// 읽는 ivar `focusable` 을 둔다. 다른 메서드는 `add` 에서 더한다. 이름마다 한 번만 부른다.
pub(super) fn panel_class(
    name: &CStr,
    can_become_key: bool,
    add: impl FnOnce(&mut ClassBuilder),
) -> &'static AnyClass {
    extern "C-unwind" fn yes(_: &AnyObject, _: Sel) -> Bool {
        Bool::YES
    }
    extern "C-unwind" fn no(_: &AnyObject, _: Sel) -> Bool {
        Bool::NO
    }

    let mut builder =
        ClassBuilder::new(name, class!(NSPanel)).expect("the panel class is declared once");
    let key: extern "C-unwind" fn(&AnyObject, Sel) -> Bool = if can_become_key { yes } else { no };
    // SAFETY: 선택자와 함수의 인자·반환 형식이 맞다(`BOOL canBecomeKeyWindow`).
    unsafe {
        builder.add_method(
            sel!(canBecomeKeyWindow),
            key as extern "C-unwind" fn(_, _) -> _,
        );
        builder.add_method(
            sel!(canBecomeMainWindow),
            no as extern "C-unwind" fn(_, _) -> _,
        );
    }
    add(&mut builder);
    builder.add_ivar::<Bool>(c"focusable");
    builder.register()
}

/// 창에 줄 `collectionBehavior`. 지금 값에 모든 Space(`CanJoinAllSpaces`)와 다른 앱의 전체 화면 Space
/// (`FullScreenAuxiliary`)를 더한다. 앱이 Accessory 정책일 때만 효과가 있다(`windows::ACTIVATION_POLICY`).
///
/// ⚠ `FullScreenPrimary`·`FullScreenAuxiliary`·`FullScreenNone` 은 하나만 줄 수 있어(AppKit 문서) 나머지 둘은 뺀다.
fn collection_behavior(current: NSWindowCollectionBehavior) -> NSWindowCollectionBehavior {
    use NSWindowCollectionBehavior as B;
    current.difference(B::FullScreenPrimary | B::FullScreenNone)
        | B::CanJoinAllSpaces
        | B::FullScreenAuxiliary
}

/// 창 레벨: `NSScreenSaverWindowLevel`(1000). tao `always_on_top` 은 `NSFloatingWindowLevel`(3)이다.
///
/// 근거가 갈려 높은 쪽을 골랐다(사람의 확인을 한 번에 끝내려고). 애플 DTS(developer.apple.com/forums/thread/826308)는
/// `.floating`(3)·`.statusBar`(25)가 다른 앱의 전체 화면 콘텐츠 아래라 `.screenSaver` 가 필요하다고 하고, Electron
/// `SetVisibleOnAllWorkspaces` 는 레벨을 바꾸지 않고 Dock 숨김과 `collectionBehavior` 만으로 띄운다.
///
/// ⚠ 대가: 메뉴 막대·Dock·시스템 대화 상자·알림 배너보다 위에 그려져 그 위를 가린다. 알약은 녹음·처리·알림 동안만
/// 보이고, 녹음 중이 아니면 클릭을 아래 창으로 통과시킨다.
fn window_level() -> NSWindowLevel {
    NSScreenSaverWindowLevel
}

/// 시험용: `class` 가 인자 없는 `BOOL` 메서드 `selector` 에 무엇으로 답하는가. 창은 메인 스레드에서만 만들 수 있어
/// [`panel_class`] 가 더한 구현을 아무 객체로 부른다. 그 구현은 받은 객체를 보지 않는다.
#[cfg(test)]
pub(super) fn answers(class: &AnyClass, selector: Sel) -> bool {
    let own = class.instance_methods();
    let method = own
        .iter()
        .find(|method| method.name() == selector)
        .expect("the class defines the method itself");
    // SAFETY: `panel_class` 가 이 형식의 함수로 더했다.
    let answer: extern "C-unwind" fn(&AnyObject, Sel) -> Bool =
        unsafe { std::mem::transmute(method.implementation()) };
    let anything = objc2::runtime::NSObject::new();
    answer(&anything, selector).as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_join_all_spaces_and_other_apps_full_screen_spaces() {
        use NSWindowCollectionBehavior as B;
        // tao 가 `visible_on_all_workspaces(true)` 로 만든 값.
        let behavior = collection_behavior(B::CanJoinAllSpaces);
        assert!(behavior.contains(B::CanJoinAllSpaces | B::FullScreenAuxiliary));
        assert!(
            collection_behavior(B::Default).contains(B::CanJoinAllSpaces | B::FullScreenAuxiliary)
        );
    }

    #[test]
    fn panels_keep_other_behavior_and_drop_conflicting_full_screen_flags() {
        use NSWindowCollectionBehavior as B;
        let behavior =
            collection_behavior(B::IgnoresCycle | B::FullScreenPrimary | B::FullScreenNone);
        assert!(behavior.contains(B::IgnoresCycle));
        assert!(!behavior.intersects(B::FullScreenPrimary | B::FullScreenNone));
    }

    #[test]
    fn panels_float_above_other_apps_full_screen_content() {
        // DTS: `.statusBar`(25) 까지는 다른 앱의 전체 화면 콘텐츠 아래다.
        assert!(window_level() > objc2_app_kit::NSStatusWindowLevel);
        assert_eq!(window_level(), NSScreenSaverWindowLevel);
    }

    /// 만든 뒤 붙인 `NonactivatingPanel` 을 실제로 켜는 비공개 메서드가 이 macOS 에 있다. 없어지면 [`convert`] 는 조용히
    /// 건너뛰고(로그 `prevents_activation_set=false`) 미리보기 패널이 키를 못 받고 알약을 누르면 앱이 활성화된다.
    #[test]
    fn appkit_has_the_private_prevents_activation_methods() {
        let window = AnyClass::get(c"NSWindow").expect("AppKit is linked");
        let set: Sel = sel!(_setPreventsActivation:);
        let get: Sel = sel!(_preventsActivation);
        assert!(window.instance_method(set).is_some());
        assert!(window.instance_method(get).is_some());
    }
}
