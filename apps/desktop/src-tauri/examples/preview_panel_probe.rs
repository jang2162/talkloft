//! 미리보기 패널이 실제 키보드를 받는지 앱 없이 가르는 프로브(macOS). 판단 기록
//! `docs/superpowers/reports/2026-11-02-preview-a.md` 「실제 앱 확인 1회차에서 찾은 것 (2026-11-11)」.
//!
//! ```sh
//! # 화면에 아무것도 띄우지 않는다. 창을 만들기만 하고 AppKit 의 활성화 방지 값(`_preventsActivation`)을 비교한다.
//! cargo run -p talkloft-app --example preview_panel_probe -- flags
//! # 화면에 패널을 띄우고 HID 단계에 ↓ 키를 넣는다(실제 키보드와 같은 길). 사람이 돌린다.
//! # 다른 앱(예: 빈 TextEdit 문서)을 맨 앞에 두고 3초 안에 돌아간다. unfixed 는 그 ↓ 가 맨 앞 앱으로 갈 수 있다.
//! cargo run -p talkloft-app --example preview_panel_probe -- keys-fixed
//! cargo run -p talkloft-app --example preview_panel_probe -- keys-unfixed
//! # 처음부터 NonactivatingPanel 로 만든 NSPanel(AppKit 이 뜻한 그대로의 기준). 이것도 못 받으면 원인은 창 변환이 아니다.
//! cargo run -p talkloft-app --example preview_panel_probe -- keys-reference
//! ```
//!
//! `keys-*` 의 통과(`verdict=pass`): 패널이 keyDown 을 받고(`key_down_received_by_panel>=1`) 이 프로세스가 활성 앱이
//! 아니다(`app_active=false`, 메뉴 막대 앱도 이 프로세스가 아니다). 프로브 앱이 스스로 활성 앱이 되어 받은 것
//! (`app_active=true`)은 실제 앱의 길(대상 앱이 활성 그대로)이 아니라 `verdict=fail_activated` 다(2회차, 2026-11-11).
//!
//! 한계: 프로브 창에는 웹뷰가 없다. 창까지 오는지만 보고, 웹뷰·JS 가 받는지는 실제 앱의 진단 로그
//! (`preview panel key event` 의 `first_responder`)로 본다. 또 프로브는 터미널에서 막 실행된 앱이라 실제 앱(전역 단축키
//! 로 패널을 띄운다)과 활성화 허용 조건이 다를 수 있다.
//!
//! `flags` 가 비교하는 창(고친 방식만 `true` 가 기준과 같다):
//! - `init-nonactivating`: `NonactivatingPanel` 을 처음부터 주고 만든 `NSPanel`(기준).
//! - `added-after`: 보통 `NSPanel` 을 만든 뒤 `setStyleMask:` 로 `NonactivatingPanel` 을 더한 것(고치기 전 방식).
//! - `converted`: tao 창과 같은 모양의 창을 앱 코드 `convert_to_key_panel` 로 바꾼 것(고친 방식).

#[cfg(target_os = "macos")]
fn main() {
    probe::main();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("preview_panel_probe: macOS only");
}

#[cfg(target_os = "macos")]
mod probe {
    use std::time::{Duration, Instant};

    use objc2::encode::{Encode, Encoding};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder};
    use objc2::{ClassType, MainThreadMarker, MainThreadOnly, class, msg_send};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSEvent, NSEventType,
        NSPanel, NSWindow, NSWindowStyleMask, NSWorkspace,
    };
    use talkloft_app::shell::preview_panel::{convert_to_key_panel, prevents_activation};

    const DOWN_ARROW: u16 = 125;

    pub fn main() {
        let mode = std::env::args().nth(1).unwrap_or_else(|| "flags".into());
        let mtm = MainThreadMarker::new().expect("main thread");
        let app = NSApplication::sharedApplication(mtm);
        // 앱처럼 Dock 아이콘이 없고 스스로 활성화되지 않는다(실제 앱의 Accessory 정책).
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();
        match mode.as_str() {
            "flags" => flags(mtm),
            "keys-fixed" => keys(mtm, &app, Kind::Fixed),
            "keys-unfixed" => keys(mtm, &app, Kind::Unfixed),
            "keys-reference" => keys(mtm, &app, Kind::Reference),
            other => {
                eprintln!(
                    "unknown mode {other}: flags | keys-fixed | keys-unfixed | keys-reference"
                );
                std::process::exit(2);
            }
        }
    }

    fn flags(mtm: MainThreadMarker) {
        let reference = panel(mtm, NSWindowStyleMask::NonactivatingPanel);
        report("init-nonactivating", &reference);
        let added = panel(mtm, NSWindowStyleMask::Borderless);
        added.setStyleMask(added.styleMask() | NSWindowStyleMask::NonactivatingPanel);
        report("added-after", &added);
        let converted_window = tao_like(mtm);
        // SAFETY: `tao_like` 는 ivar `focusable` 하나만 더한 `NSWindow` 하위 클래스다. 메인 스레드다.
        let converted = unsafe { convert_to_key_panel(&converted_window) };
        println!(
            "converted: prevents_activation_set={}",
            converted.prevents_activation_set
        );
        report("converted", &converted_window);
    }

    fn report(name: &str, window: &NSWindow) {
        println!(
            "{name}: prevents_activation={:?} style_mask={:#x}",
            prevents_activation(window),
            window.styleMask().0
        );
    }

    #[derive(Clone, Copy)]
    enum Kind {
        /// tao 모양 창을 앱 코드 `convert_to_key_panel` 로 바꾼 것(실제 앱과 같은 길).
        Fixed,
        /// 보통 `NSPanel` 에 `NonactivatingPanel` 을 나중에 더한 것(1회차 이전 방식).
        Unfixed,
        /// 처음부터 `NonactivatingPanel` 로 만든 `NSPanel`.
        Reference,
    }

    fn keys(mtm: MainThreadMarker, app: &NSApplication, kind: Kind) {
        let window: Retained<NSWindow> = match kind {
            Kind::Fixed => {
                let window = tao_like(mtm);
                // SAFETY: 위 `flags` 와 같다.
                let converted = unsafe { convert_to_key_panel(&window) };
                println!("converted: {converted:?}");
                window
            }
            Kind::Unfixed => {
                let panel = panel(mtm, NSWindowStyleMask::Borderless);
                panel.setStyleMask(panel.styleMask() | NSWindowStyleMask::NonactivatingPanel);
                key_panel(panel)
            }
            Kind::Reference => key_panel(panel(mtm, NSWindowStyleMask::NonactivatingPanel)),
        };
        report("panel", &window);
        println!("bring another app to the front; showing the panel in 3s");
        pump(app, Duration::from_secs(3), &window);
        state("before", app, &window);
        window.orderFrontRegardless();
        window.makeKeyWindow();
        pump(app, Duration::from_millis(500), &window);
        let app_active = state("shown", app, &window);
        post_hid_key(DOWN_ARROW);
        let received = pump(app, Duration::from_secs(1), &window);
        window.orderOut(None);
        println!("key_down_received_by_panel={received}");
        let verdict = match (received > 0, app_active) {
            (true, false) => "pass",
            (true, true) => "fail_activated",
            (false, _) => "fail_no_key",
        };
        println!("verdict={verdict}");
    }

    fn key_panel(panel: Retained<NSPanel>) -> Retained<NSWindow> {
        panel.setFloatingPanel(true);
        panel.setBecomesKeyOnlyIfNeeded(false);
        Retained::into_super(panel)
    }

    /// 키 윈도·활성 앱·맨 앞 앱·메뉴 막대 앱을 적고, 이 프로세스가 활성 앱인지(메뉴 막대 앱이 이 프로세스인 것도
    /// 활성으로 본다) 돌려준다.
    fn state(moment: &str, app: &NSApplication, window: &NSWindow) -> bool {
        let own = i32::try_from(std::process::id()).unwrap_or(-1);
        let workspace = NSWorkspace::sharedWorkspace();
        let front = workspace
            .frontmostApplication()
            .map(|app| app.processIdentifier());
        let menu_bar = workspace
            .menuBarOwningApplication()
            .map(|app| app.processIdentifier());
        let active = app.isActive();
        println!(
            "{moment}: is_key={} app_active={active} key_window_is_panel={} own_pid={own} \
             frontmost_pid={front:?} menu_bar_pid={menu_bar:?}",
            window.isKeyWindow(),
            app.keyWindow()
                .is_some_and(|key| std::ptr::eq(&*key, window)),
        );
        active || menu_bar == Some(own)
    }

    /// 이벤트를 꺼내 보내며 `window` 로 온 keyDown 수를 센다.
    fn pump(app: &NSApplication, duration: Duration, window: &NSWindow) -> usize {
        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            static kCFRunLoopDefaultMode: *const AnyObject;
        }
        let mut received = 0;
        let end = Instant::now() + duration;
        while Instant::now() < end {
            // SAFETY: `NSDate` 클래스 메서드, 인자는 `NSTimeInterval`.
            let until: Retained<AnyObject> =
                unsafe { msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.05_f64] };
            // SAFETY: `-[NSApplication nextEventMatchingMask:untilDate:inMode:dequeue:]`. 모드는 Foundation 의
            // `NSDefaultRunLoopMode` 와 같은 CF 상수다(toll-free bridged).
            let event: Option<Retained<NSEvent>> = unsafe {
                msg_send![app, nextEventMatchingMask: u64::MAX, untilDate: &*until,
                    inMode: kCFRunLoopDefaultMode, dequeue: true]
            };
            let Some(event) = event else { continue };
            if event.r#type() == NSEventType::KeyDown {
                let to_panel = event
                    .window(MainThreadMarker::from(app))
                    .is_some_and(|target| std::ptr::eq(&*target, window));
                println!(
                    "keyDown keycode={} to_panel={to_panel} event_window={} panel_window={}",
                    event.keyCode(),
                    event.windowNumber(),
                    window.windowNumber()
                );
                received += usize::from(to_panel);
            }
            app.sendEvent(&event);
        }
        received
    }

    fn post_hid_key(keycode: u16) {
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGEventCreateKeyboardEvent(
                source: *const std::ffi::c_void,
                key: u16,
                down: bool,
            ) -> *mut std::ffi::c_void;
            fn CGEventPost(tap: u32, event: *mut std::ffi::c_void);
        }
        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            fn CFRelease(object: *mut std::ffi::c_void);
        }
        const HID_EVENT_TAP: u32 = 0;
        for down in [true, false] {
            // SAFETY: 원본 없는 키보드 이벤트를 만들어 HID 단계에 넣고 놓는다.
            unsafe {
                let event = CGEventCreateKeyboardEvent(std::ptr::null(), keycode, down);
                if !event.is_null() {
                    CGEventPost(HID_EVENT_TAP, event);
                    CFRelease(event);
                }
            }
        }
    }

    /// `CGRect`(= `NSRect`). 이 크레이트는 objc2-foundation 에 직접 기대지 않아 같은 모양을 여기 둔다.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }

    // SAFETY: `CGRect { CGPoint origin; CGSize size; }` 와 같은 배치·인코딩이다(64비트에서 `CGFloat` 는 `double`).
    unsafe impl Encode for Rect {
        const ENCODING: Encoding = Encoding::Struct(
            "CGRect",
            &[
                Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]),
                Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]),
            ],
        );
    }

    const FRAME: Rect = Rect {
        x: 200.0,
        y: 200.0,
        width: 320.0,
        height: 120.0,
    };

    fn panel(mtm: MainThreadMarker, style: NSWindowStyleMask) -> Retained<NSPanel> {
        // SAFETY: 지정 초기화 메서드. `defer: false` 라 WindowServer 창이 바로 생긴다(실제 앱의 tao 창과 같다).
        let panel: Retained<NSPanel> = unsafe {
            msg_send![NSPanel::alloc(mtm), initWithContentRect: FRAME, styleMask: style,
                backing: NSBackingStoreType::Buffered, defer: false]
        };
        // SAFETY: 창을 닫아도 놓지 않게 한다(Retained 가 쥔다).
        unsafe { panel.setReleasedWhenClosed(false) };
        panel
    }

    /// tao 의 `TaoWindow` 와 같은 모양: `NSWindow` 하위 클래스에 ivar `focusable`(`BOOL`) 하나.
    fn tao_like(_mtm: MainThreadMarker) -> Retained<NSWindow> {
        use std::sync::OnceLock;
        static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
        let class = CLASS.get_or_init(|| {
            let mut builder = ClassBuilder::new(c"ProbeTaoWindow", NSWindow::class())
                .expect("ProbeTaoWindow is declared once");
            builder.add_ivar::<Bool>(c"focusable");
            builder.register()
        });
        // SAFETY: `NSWindow` 하위 클래스의 `alloc` 과 지정 초기화 메서드.
        let window: Retained<NSWindow> = unsafe {
            let allocated: objc2::rc::Allocated<NSWindow> = msg_send![*class, alloc];
            msg_send![allocated, initWithContentRect: FRAME,
                styleMask: NSWindowStyleMask::Borderless,
                backing: NSBackingStoreType::Buffered, defer: false]
        };
        // SAFETY: 위 `panel` 과 같다.
        unsafe { window.setReleasedWhenClosed(false) };
        window
    }
}
