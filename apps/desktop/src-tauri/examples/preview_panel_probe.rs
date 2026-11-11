//! 미리보기 패널의 활성화 방지가 켜지는지 앱 없이 보는 프로브(macOS). 판단 기록
//! `docs/superpowers/reports/2026-11-02-preview-a.md` 「실제 앱 확인 1회차에서 찾은 것 (2026-11-11)」.
//!
//! ```sh
//! # 화면에 아무것도 띄우지 않는다. 창을 만들기만 하고 AppKit 의 활성화 방지 값(`_preventsActivation`)을 비교한다.
//! cargo run -p talkloft-app --example preview_panel_probe -- flags
//! ```
//!
//! `convert_to_key_panel` 의 `_setPreventsActivation:` 호출이 빠져도 `cargo test` 는 통과한다(메인 스레드 창이 필요해
//! 시험으로 두지 않았다). 그것을 잡는 것은 이 프로브의 `converted: prevents_activation=Some(true)` 와 앱 로그
//! `preview panel converted … prevents_activation=Some(true)` 뿐이다. 실제 키보드를 넣어 보던 `keys-*` 는 6회차에
//! 걷었다(판단 기록 「6회차」).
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
    use objc2::encode::{Encode, Encoding};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, Bool, ClassBuilder};
    use objc2::{ClassType, MainThreadMarker, MainThreadOnly, msg_send};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSPanel, NSWindow,
        NSWindowStyleMask,
    };
    use talkloft_app::shell::preview_panel::{convert_to_key_panel, prevents_activation};

    pub fn main() {
        let mode = std::env::args().nth(1).unwrap_or_else(|| "flags".into());
        let mtm = MainThreadMarker::new().expect("main thread");
        let app = NSApplication::sharedApplication(mtm);
        // 앱처럼 Dock 아이콘이 없고 스스로 활성화되지 않는다(실제 앱의 Accessory 정책).
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();
        match mode.as_str() {
            "flags" => flags(mtm),
            other => {
                eprintln!("unknown mode {other}: flags");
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
