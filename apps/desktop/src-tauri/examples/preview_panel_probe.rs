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
//! ```sh
//! # 화면 왼쪽 아래에 빈 창 두 개를 번갈아 다섯 번씩 띄우고 내린다(키 윈도로 만들지 않는다). D-64.
//! cargo run -p talkloft-app --example preview_panel_probe -- fade
//! ```
//!
//! `fade` 는 `convert_to_key_panel` 로 바꾼 창(`converted`)과, 바꾼 뒤 `animationBehavior` 만 기본값으로 되돌린
//! 창(`default`, 고치기 전 패널)을 비교한다. 줄마다 열 때 화면 목록에 오른 ms·알파가 1 이 된 ms·그동안 본 가장 낮은
//! 알파, 닫을 때 알파가 1 밑으로 내려간 ms·0 이 된 ms·화면 목록에서 빠진 ms 를 적는다. `cargo test` 는 애니메이션 설정을 볼 수
//! 없다(메인 스레드 창이 필요하다). 그것을 잡는 것은 이 프로브의 `converted` 줄과 앱 로그
//! `preview panel converted … animation_behavior=2` 다.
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
            "fade" => fade::run(mtm),
            other => {
                eprintln!("unknown mode {other}: flags | fade");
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
        println!(
            "converted: animation_behavior={}",
            converted_window.animationBehavior().0
        );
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

    /// 패널을 열고 닫을 때 윈도 서버가 보는 알파와 화면 목록을 잰다(D-64). 판단 기록
    /// `docs/superpowers/reports/2026-11-14-preview-hide-race.md` 「D-64」.
    ///
    /// 두 창을 번갈아 띄우고 내린다. `converted` 는 앱 코드 `convert_to_key_panel` 로 바꾼 그대로이고, `default` 는 바꾼 뒤
    /// `animationBehavior` 만 기본값으로 되돌린 것이다(고치기 전 패널). 런 루프를 1ms 씩 돌리며 본다 — 실제 앱에서
    /// 받아쓰기는 메인 스레드 밖에서 보고 메인 런 루프는 돈다. 키 윈도로 만들지 않는다(쓰는 사람의 키를 가져가지 않게).
    pub(super) mod fade {
        use std::ffi::c_void;
        use std::time::{Duration, Instant};

        use objc2::MainThreadMarker;
        use objc2::rc::Retained;
        use objc2_app_kit::{NSWindow, NSWindowAnimationBehavior};
        use talkloft_app::shell::preview_panel::convert_to_key_panel;
        use talkloft_platform::window::on_screen;

        type CfRef = *const c_void;

        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            static kCFRunLoopDefaultMode: CfRef;
            fn CFRunLoopRunInMode(mode: CfRef, seconds: f64, after_source: u8) -> i32;
            fn CFArrayGetCount(array: CfRef) -> isize;
            fn CFArrayGetValueAtIndex(array: CfRef, index: isize) -> CfRef;
            fn CFDictionaryGetValue(dictionary: CfRef, key: CfRef) -> CfRef;
            fn CFNumberGetValue(number: CfRef, kind: isize, out: *mut c_void) -> u8;
            fn CFRelease(object: CfRef);
        }

        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            static kCGWindowAlpha: CfRef;
            fn CGWindowListCopyWindowInfo(option: u32, relative_to_window: u32) -> CfRef;
        }

        const INCLUDING_WINDOW: u32 = 1 << 3;
        const CF_NUMBER_DOUBLE: isize = 13;
        const LIMIT: Duration = Duration::from_secs(1);
        const ROUNDS: usize = 5;

        /// 윈도 서버가 보는 그 창의 알파(`kCGWindowAlpha`). 못 읽으면 `None`.
        fn alpha(number: u32) -> Option<f64> {
            // SAFETY: 인자는 값뿐이다. 돌려받은 배열은 우리가 소유하고(Copy 규칙) 아래에서 한 번 놓는다. 배열의 값은
            // 사전이고, 사전의 값은 배열이 사는 동안 산다(Get 규칙).
            unsafe {
                let list = CGWindowListCopyWindowInfo(INCLUDING_WINDOW, number);
                if list.is_null() {
                    return None;
                }
                let mut value = None;
                if CFArrayGetCount(list) > 0 {
                    let info = CFArrayGetValueAtIndex(list, 0);
                    let number = CFDictionaryGetValue(info, kCGWindowAlpha);
                    let mut out = 0.0_f64;
                    if !number.is_null()
                        && CFNumberGetValue(number, CF_NUMBER_DOUBLE, (&raw mut out).cast()) != 0
                    {
                        value = Some(out);
                    }
                }
                CFRelease(list);
                value
            }
        }

        fn pump(seconds: f64) {
            // SAFETY: 메인 스레드에서 메인 런 루프를 기본 모드로 잠깐 돌린다.
            unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, seconds, 0) };
        }

        fn ms(since: Instant) -> f64 {
            since.elapsed().as_secs_f64() * 1000.0
        }

        /// 한 번 띄우고 내린 값(ms). 열 때: 화면 목록에 오른 때, 알파가 1 이 된 때, 그동안 본 가장 낮은 알파. 닫을 때:
        /// 알파가 처음 1 밑으로 내려간 때, 0 이 된 때, 화면 목록에서 빠진 때.
        struct Sample {
            listed: Option<f64>,
            opaque: Option<f64>,
            open_min_alpha: f64,
            fading: Option<f64>,
            clear: Option<f64>,
            off: Option<f64>,
        }

        fn measure(window: &NSWindow) -> Sample {
            let number = u32::try_from(window.windowNumber()).expect("window number");
            let start = Instant::now();
            window.orderFrontRegardless();
            let (mut listed, mut opaque, mut open_min_alpha) = (None, None, 1.0_f64);
            while start.elapsed() < LIMIT && (listed.is_none() || opaque.is_none()) {
                if on_screen(number) == Some(true) {
                    listed.get_or_insert_with(|| ms(start));
                    if let Some(value) = alpha(number) {
                        open_min_alpha = open_min_alpha.min(value);
                        if value >= 0.999 {
                            opaque.get_or_insert_with(|| ms(start));
                        }
                    }
                }
                pump(0.001);
            }
            pump(0.3);
            let start = Instant::now();
            window.orderOut(None);
            let (mut fading, mut clear, mut off) = (None, None, None);
            while start.elapsed() < LIMIT && off.is_none() {
                if on_screen(number) == Some(false) {
                    off = Some(ms(start));
                } else if let Some(value) = alpha(number) {
                    if value < 0.999 {
                        fading.get_or_insert_with(|| ms(start));
                    }
                    if value <= 0.001 {
                        clear.get_or_insert_with(|| ms(start));
                    }
                }
                pump(0.001);
            }
            pump(0.2);
            Sample {
                listed,
                opaque,
                open_min_alpha,
                fading,
                clear,
                off,
            }
        }

        fn show(value: Option<f64>) -> String {
            value.map_or_else(|| "-".into(), |value| format!("{value:.1}"))
        }

        pub fn run(mtm: MainThreadMarker) {
            let converted = super::tao_like(mtm);
            // SAFETY: `tao_like` 는 ivar `focusable` 하나만 더한 `NSWindow` 하위 클래스다. 메인 스레드다.
            unsafe { convert_to_key_panel(&converted) };
            let default = super::tao_like(mtm);
            // SAFETY: 위와 같다.
            unsafe { convert_to_key_panel(&default) };
            default.setAnimationBehavior(NSWindowAnimationBehavior::Default);
            let windows: [(&str, &Retained<NSWindow>); 2] =
                [("converted", &converted), ("default", &default)];
            for (name, window) in windows {
                println!(
                    "{name}: animation_behavior={}",
                    window.animationBehavior().0
                );
            }
            for round in 1..=ROUNDS {
                for (name, window) in windows {
                    let sample = measure(window);
                    println!(
                        "{name} #{round}: open listed={} opaque={} min_alpha={:.2} | close fading={} clear={} off_screen={}",
                        show(sample.listed),
                        show(sample.opaque),
                        sample.open_min_alpha,
                        show(sample.fading),
                        show(sample.clear),
                        show(sample.off),
                    );
                }
            }
        }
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
