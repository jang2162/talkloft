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
//! ```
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
        NSPanel, NSWindow, NSWindowStyleMask,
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
            "keys-fixed" => keys(mtm, &app, true),
            "keys-unfixed" => keys(mtm, &app, false),
            other => {
                eprintln!("unknown mode {other}: flags | keys-fixed | keys-unfixed");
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

    fn keys(mtm: MainThreadMarker, app: &NSApplication, fixed: bool) {
        let window: Retained<NSWindow> = if fixed {
            let window = tao_like(mtm);
            // SAFETY: 위 `flags` 와 같다.
            let converted = unsafe { convert_to_key_panel(&window) };
            println!("converted: {converted:?}");
            window
        } else {
            let panel = panel(mtm, NSWindowStyleMask::Borderless);
            panel.setStyleMask(panel.styleMask() | NSWindowStyleMask::NonactivatingPanel);
            panel.setFloatingPanel(true);
            panel.setBecomesKeyOnlyIfNeeded(false);
            Retained::into_super(panel)
        };
        println!("bring another app to the front; showing the panel in 3s");
        pump(app, Duration::from_secs(3), &window);
        window.orderFrontRegardless();
        window.makeKeyWindow();
        pump(app, Duration::from_millis(500), &window);
        println!(
            "is_key={} app_active={}",
            window.isKeyWindow(),
            app.isActive()
        );
        post_hid_key(DOWN_ARROW);
        let received = pump(app, Duration::from_secs(1), &window);
        window.orderOut(None);
        println!("key_down_received_by_panel={received}");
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
                println!("keyDown keycode={} to_panel={to_panel}", event.keyCode());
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
