//! 미리보기 패널 창(floating-ui.md 「미리보기 패널」·「포커스 처리」·「위치」, D-19·D-38·D-51).
//!
//! 패널은 키 입력을 받아야 하지만 붙여넣을 대상 앱은 활성 앱으로 남아야 한다. macOS 는 tao 가 만든 창을 활성화되지
//! 않는 키 패널(`NSPanel` + `NSWindowStyleMaskNonactivatingPanel`)로 바꾼다 — Spotlight 처럼 앱을 앞으로 가져오지 않고
//! 키 입력만 받는다. 띄울 때는 `orderFrontRegardless` + `makeKeyWindow` 만 쓰고 Tauri `show()`·`set_focus()` 는 쓰지
//! 않는다(`set_focus` 는 앱을 활성화한다). 알약과 같은 `CanJoinAllSpaces`·`FullScreenAuxiliary`·창 레벨로 다른 앱의 전체
//! 화면 Space 위에도 뜬다(앱이 Accessory 정책일 때, D-38).
//!
//! 창 클래스 바꾸기: tao 의 창은 `TaoWindow`(`NSWindow` 의 하위 클래스, 덧붙인 ivar `focusable` 하나)다. 같은 ivar 를
//! 가진 `NSPanel` 하위 클래스를 런타임에 만들어 `object_setClass` 로 바꾼다(tauri-nspanel 과 같은 방법). `NSPanel` 은
//! `NSWindow` 에 ivar 를 더하지 않아 객체 크기가 그대로다. 만든 뒤에 `NonactivatingPanel` 을 더하면 활성화 방지가 켜지지
//! 않아 비공개 `_setPreventsActivation:` 을 함께 부른다([`convert_to_key_panel`]).
//!
//! 위치: 띄울 때 캐럿을 한 번 읽어 그 아래(넘치면 위)에 놓는다. 못 읽으면 마우스 커서가 있는 화면 가운데. 사용자가
//! 옮긴 위치를 앱별로 기억하지 않는다(D-51).
//!
//! Windows 는 Windows 지원 단계(D-40)에서 만든다. 지금은 컴파일만 되고 Tauri `show`/`hide` 로 띄운다(포커스를 가져간다 —
//! floating-ui.md 의 Windows 방식인 대상 창 되돌리기는 아직 없다).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use talkloft_platform::SystemCaret;
use talkloft_store::UtteranceId;
use tauri::{
    AppHandle, Manager, PhysicalPosition, Position, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use tauri_specta::Event;

use super::pill;
use crate::events::PreviewPanelState;

pub const LABEL: &str = "preview";
/// 논리 픽셀. 화면(`ui/src/styles.css` 「미리보기 패널」)이 창을 가득 채운다. 조각이 많으면 패널 안에서 스크롤한다.
const WIDTH: f64 = 560.0;
const HEIGHT: f64 = 360.0;

pub struct PreviewPanel {
    app: AppHandle,
    last: Mutex<PreviewPanelState>,
    /// 띄우기·닫기가 엇갈려 늦게 끝난 띄우기가 닫힌 패널을 다시 띄우지 않게 센다.
    generation: AtomicU64,
}

impl PreviewPanel {
    /// 숨긴 창을 미리 만든다.
    pub fn create(app: &AppHandle) -> tauri::Result<Arc<Self>> {
        let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
            .title("talkloft")
            .inner_size(WIDTH, HEIGHT)
            .resizable(false)
            .decorations(false)
            .always_on_top(true)
            .visible_on_all_workspaces(true)
            .skip_taskbar(true)
            .focused(false)
            .visible(false)
            .build()?;
        make_key_panel(&window);
        Ok(Arc::new(Self {
            app: app.clone(),
            last: Mutex::new(PreviewPanelState::Hidden),
            generation: AtomicU64::new(0),
        }))
    }

    /// `Some` 이면 그 발화의 패널을 띄우고, `None` 이면 닫는다.
    pub fn set(self: &Arc<Self>, open: Option<UtteranceId>) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let state = match open {
            Some(id) => PreviewPanelState::Open {
                utterance_id: id.to_string(),
            },
            None => PreviewPanelState::Hidden,
        };
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = state.clone();
        if let Err(error) = state.clone().emit_to(&self.app, LABEL) {
            tracing::warn!(%error, "preview state not delivered");
        }
        let Some(window) = self.app.get_webview_window(LABEL) else {
            return;
        };
        match state {
            PreviewPanelState::Hidden => {
                let target = window.clone();
                if let Err(error) = window.run_on_main_thread(move || hide(&target)) {
                    tracing::warn!(%error, "preview not hidden");
                }
            }
            PreviewPanelState::Open { .. } => {
                let this = Arc::clone(self);
                tauri::async_runtime::spawn(async move {
                    this.place_and_show(window, generation).await;
                });
            }
        }
    }

    async fn place_and_show(self: Arc<Self>, window: WebviewWindow, generation: u64) {
        let caret = pill::caret_within(Arc::new(SystemCaret), pill::CARET_BUDGET).await;
        let position = caret
            .and_then(|caret| pill::near_caret(&self.app, &caret, WIDTH, HEIGHT))
            .or_else(|| screen_center(&self.app));
        let this = Arc::clone(&self);
        let target = window.clone();
        let result = window.run_on_main_thread(move || {
            if this.generation.load(Ordering::SeqCst) != generation {
                return;
            }
            if let Some(position) = position {
                pill::move_now(&target, position);
            }
            show_as_key(&target);
        });
        if let Err(error) = result {
            tracing::warn!(%error, "preview not shown");
        }
    }

    /// 패널 화면이 새로 뜬(다시 읽힌) 뒤 지금 상태를 다시 받는다.
    pub fn current(&self) -> PreviewPanelState {
        self.last
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// 마우스 커서가 있는 화면의 작업 영역 가운데.
fn screen_center(app: &AppHandle) -> Option<Position> {
    let monitor = pill::active_monitor(app)?;
    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    let (width, height) = (WIDTH * scale, HEIGHT * scale);
    let x = f64::from(area.position.x) + (f64::from(area.size.width) - width) / 2.0;
    let y = f64::from(area.position.y) + (f64::from(area.size.height) - height) / 2.0;
    Some(PhysicalPosition::new(x.round(), y.round()).into())
}

/// 창을 활성화되지 않는 키 패널로 바꾼다. 창을 만든 직후 한 번 부른다.
#[cfg(target_os = "macos")]
fn make_key_panel(window: &WebviewWindow) {
    use objc2_app_kit::NSWindow;
    let Ok(ptr) = window.ns_window() else {
        tracing::warn!("preview panel not converted");
        return;
    };
    // 포인터는 Send 가 아니라 주소로 넘긴다. 창은 앱이 끝날 때까지 살아 있다.
    let address = ptr as usize;
    let result = window.run_on_main_thread(move || {
        // SAFETY: tao 가 만든 `TaoWindow`(ivar `focusable` 을 가진 `NSWindow` 하위 클래스)다. 메인 스레드다.
        let ns_window = unsafe { &*(address as *const NSWindow) };
        // SAFETY: 위와 같다 — `convert_to_key_panel` 이 요구하는 `TaoWindow` 이고 메인 스레드다.
        let converted = unsafe { convert_to_key_panel(ns_window) };
        tracing::info!(
            style_mask = %format_args!("{:#x}", ns_window.styleMask().0),
            collection_behavior = %format_args!("{:#x}", ns_window.collectionBehavior().0),
            window_level = ns_window.level(),
            prevents_activation_set = converted.prevents_activation_set,
            prevents_activation = ?converted.prevents_activation,
            "preview panel converted"
        );
    });
    if let Err(error) = result {
        tracing::warn!(%error, "preview panel not converted");
    }
}

/// [`convert_to_key_panel`] 이 한 일. 실제 앱 로그와 프로브(`examples/preview_panel_probe.rs`)가 같은 값을 적는다.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug)]
pub struct Converted {
    /// 활성화 방지를 켜는 `_setPreventsActivation:` 을 불렀는가(그 선택자가 없으면 `false`).
    pub prevents_activation_set: bool,
    /// 바꾼 뒤 AppKit 이 이 창을 활성화를 막는 창으로 다루는가([`prevents_activation`]). 못 읽으면 `None`.
    pub prevents_activation: Option<bool>,
}

/// `ns_window` 를 활성화되지 않는 키 패널(`TalkloftPreviewPanel`)로 바꾼다.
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
/// `TaoWindow`)의 객체여야 한다 — 클래스를 같은 ivar 를 가진 `NSPanel` 하위 클래스로 바꾼다.
#[cfg(target_os = "macos")]
pub unsafe fn convert_to_key_panel(ns_window: &objc2_app_kit::NSWindow) -> Converted {
    use objc2::runtime::{AnyObject, NSObjectProtocol};
    use objc2::{msg_send, sel};
    use objc2_app_kit::{NSPanel, NSWindowStyleMask};

    let object = std::ptr::from_ref(ns_window).cast_mut().cast::<AnyObject>();
    // SAFETY: 바꿀 클래스는 `NSPanel`(ivar 를 더하지 않는 `NSWindow` 하위 클래스)의 하위 클래스이고 호출자가 보장한
    // 원래 클래스와 같은 ivar(`focusable`)를 가진다. 메인 스레드다.
    unsafe {
        objc2::ffi::object_setClass(object, panel_class());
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
    panel.setBecomesKeyOnlyIfNeeded(false);
    ns_window.setHidesOnDeactivate(false);
    ns_window.setCollectionBehavior(pill::pill_collection_behavior(
        ns_window.collectionBehavior(),
    ));
    ns_window.setLevel(pill::pill_window_level());
    Converted {
        prevents_activation_set,
        prevents_activation: prevents_activation(ns_window),
    }
}

/// AppKit 이 이 창을 「활성화를 막는 창」으로 다루는가(비공개 `-[NSWindow _preventsActivation]`). 진단(로그·프로브)에만
/// 쓴다. 선택자가 없으면 `None`.
#[cfg(target_os = "macos")]
pub fn prevents_activation(ns_window: &objc2_app_kit::NSWindow) -> Option<bool> {
    use objc2::runtime::NSObjectProtocol;
    use objc2::{msg_send, sel};
    if !ns_window.respondsToSelector(sel!(_preventsActivation)) {
        return None;
    }
    // SAFETY: 선택자가 있음을 위에서 확인했다. 인자 없음, 반환 `BOOL`.
    Some(unsafe { msg_send![ns_window, _preventsActivation] })
}

/// 키 윈도가 될 수 있고 메인 윈도는 될 수 없는 `NSPanel` 하위 클래스. tao 가 읽는 ivar `focusable` 을 둔다.
#[cfg(target_os = "macos")]
fn panel_class() -> &'static objc2::runtime::AnyClass {
    use std::sync::OnceLock;

    use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
    use objc2::{class, sel};

    extern "C-unwind" fn yes(_: &AnyObject, _: Sel) -> Bool {
        Bool::YES
    }
    extern "C-unwind" fn no(_: &AnyObject, _: Sel) -> Bool {
        Bool::NO
    }

    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    CLASS.get_or_init(|| {
        let mut builder = ClassBuilder::new(c"TalkloftPreviewPanel", class!(NSPanel))
            .expect("TalkloftPreviewPanel is declared once");
        // SAFETY: 선택자와 함수의 인자·반환 형식이 맞다(`BOOL canBecomeKeyWindow`).
        unsafe {
            builder.add_method(
                sel!(canBecomeKeyWindow),
                yes as extern "C-unwind" fn(_, _) -> _,
            );
            builder.add_method(
                sel!(canBecomeMainWindow),
                no as extern "C-unwind" fn(_, _) -> _,
            );
        }
        builder.add_ivar::<Bool>(c"focusable");
        builder.register()
    })
}

#[cfg(target_os = "macos")]
fn show_as_key(window: &WebviewWindow) {
    use objc2_app_kit::NSWindow;
    let Ok(ptr) = window.ns_window() else {
        return;
    };
    // SAFETY: tao 가 만든 창이다. 메인 스레드에서 부른다(`run_on_main_thread` 안).
    let ns_window = unsafe { &*(ptr as *const NSWindow) };
    ns_window.orderFrontRegardless();
    ns_window.makeKeyWindow();
    // 키 입력이 웹뷰로 가게 한다. wry 는 웹뷰를 콘텐츠 뷰의 하위 뷰로 둔다.
    if let Some(webview) = ns_window
        .contentView()
        .and_then(|content| content.subviews().firstObject())
    {
        ns_window.makeFirstResponder(Some(&webview));
    }
}

#[cfg(target_os = "macos")]
fn hide(window: &WebviewWindow) {
    use objc2_app_kit::NSWindow;
    let Ok(ptr) = window.ns_window() else {
        return;
    };
    // SAFETY: tao 가 만든 창이다. 메인 스레드에서 부른다.
    let ns_window = unsafe { &*(ptr as *const NSWindow) };
    ns_window.orderOut(None);
}

#[cfg(not(target_os = "macos"))]
fn make_key_panel(_window: &WebviewWindow) {}

#[cfg(not(target_os = "macos"))]
fn show_as_key(window: &WebviewWindow) {
    if let Err(error) = window.show() {
        tracing::warn!(%error, "preview not shown");
    }
}

#[cfg(not(target_os = "macos"))]
fn hide(window: &WebviewWindow) {
    if let Err(error) = window.hide() {
        tracing::warn!(%error, "preview not hidden");
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn panel_class_can_become_key_but_not_main() {
        use objc2::runtime::{AnyClass, Bool, Sel};
        use objc2::sel;
        let class = super::panel_class();
        assert_eq!(class.superclass().map(AnyClass::name), Some(c"NSPanel"));
        assert!(class.instance_variable(c"focusable").is_some());
        let key: Sel = sel!(canBecomeKeyWindow);
        let main: Sel = sel!(canBecomeMainWindow);
        assert!(class.instance_method(key).is_some());
        assert!(class.instance_method(main).is_some());
        let _ = Bool::YES;
    }

    /// 만든 뒤 붙인 `NonactivatingPanel` 을 실제로 켜는 비공개 메서드가 이 macOS 에 있다. 없어지면
    /// `convert_to_key_panel` 은 조용히 건너뛰고(로그 `prevents_activation_set=false`) 패널이 다시 키를 못 받는다.
    #[test]
    fn appkit_has_the_private_prevents_activation_methods() {
        use objc2::runtime::{AnyClass, Sel};
        use objc2::sel;
        let window = AnyClass::get(c"NSWindow").expect("AppKit is linked");
        let set: Sel = sel!(_setPreventsActivation:);
        let get: Sel = sel!(_preventsActivation);
        assert!(window.instance_method(set).is_some());
        assert!(window.instance_method(get).is_some());
    }
}
