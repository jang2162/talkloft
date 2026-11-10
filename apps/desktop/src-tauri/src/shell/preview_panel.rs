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
//! 진단(실제 앱 확인 2회차, 2026-11-11): 실제 키보드가 패널에 오지 않는 자리를 가르려고 상태만 로그로 남긴다
//! ([`diag`]). 띄운 직후·0.3초 뒤의 키 윈도·활성 앱·첫 응답자, 앱(`NSApp sendEvent:`)과 패널 창(`sendEvent:`)에 온 키
//! 이벤트의 키 코드, 키를 얻고 잃은 시각. 받아쓴 내용과 키 글자는 남기지 않는다(규칙 3).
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
/// 띄운 뒤 상태를 한 번 더 적기까지 기다리는 시간(진단).
const SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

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
            return;
        }
        // 키 윈도·활성 앱은 띄운 뒤 비동기로 바뀔 수 있어 조금 뒤 한 번 더 적는다(진단).
        tokio::time::sleep(SETTLE).await;
        if self.generation.load(Ordering::SeqCst) != generation {
            return;
        }
        let target = window.clone();
        if let Err(error) = window.run_on_main_thread(move || log_state(&target, "settled")) {
            tracing::warn!(%error, "preview state not logged");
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
        diag::install_app_key_log(ns_window);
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
        // SAFETY: 세 함수 모두 선택자의 인자·반환 형식(`void sendEvent:(NSEvent *)`, `void becomeKeyWindow`,
        // `void resignKeyWindow`)과 맞고, 안에서 `NSPanel` 의 원래 구현을 부른다.
        unsafe {
            builder.add_method(
                sel!(sendEvent:),
                diag::panel_send_event as extern "C-unwind" fn(_, _, _),
            );
            builder.add_method(
                sel!(becomeKeyWindow),
                diag::panel_become_key as extern "C-unwind" fn(_, _),
            );
            builder.add_method(
                sel!(resignKeyWindow),
                diag::panel_resign_key as extern "C-unwind" fn(_, _),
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
    diag::set_shown(Some(ns_window));
    // 키 입력이 웹뷰로 가게 한다. wry 는 웹뷰를 콘텐츠 뷰의 하위 뷰로 둔다. tauri-nspanel `show_and_make_key` 처럼
    // 첫 응답자를 먼저 정하고 앞에 띄운 뒤 키 윈도로 만든다.
    if let Some(webview) = ns_window
        .contentView()
        .and_then(|content| content.subviews().firstObject())
    {
        ns_window.makeFirstResponder(Some(&webview));
    }
    ns_window.orderFrontRegardless();
    ns_window.makeKeyWindow();
    log_state(window, "shown");
}

#[cfg(target_os = "macos")]
fn log_state(window: &WebviewWindow, moment: &'static str) {
    use objc2_app_kit::NSWindow;
    let Ok(ptr) = window.ns_window() else {
        return;
    };
    // SAFETY: tao 가 만든 창이다. 메인 스레드에서 부른다(`run_on_main_thread` 안).
    diag::log_state(unsafe { &*(ptr as *const NSWindow) }, moment);
}

#[cfg(target_os = "macos")]
fn hide(window: &WebviewWindow) {
    use objc2_app_kit::NSWindow;
    let Ok(ptr) = window.ns_window() else {
        return;
    };
    // SAFETY: tao 가 만든 창이다. 메인 스레드에서 부른다.
    let ns_window = unsafe { &*(ptr as *const NSWindow) };
    diag::set_shown(None);
    input_context::release();
    ns_window.orderOut(None);
}

/// 패널 편집 칸에 포커스가 간 뒤(화면이 `preview_diag` `editor_focused` 로 알린다) 또는 편집 칸에 키가 온 뒤 부른다.
/// `activate` 면 웹뷰의 입력 문맥을 현재 문맥으로 만든다([`input_context::ensure`]). 그리고 입력기 상태를 한 줄 적는다
/// (`preview input context`, 진단).
#[cfg(target_os = "macos")]
pub fn check_input_context(app: &AppHandle, moment: &'static str, activate: bool) {
    use objc2_app_kit::NSWindow;
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    let target = window.clone();
    let result = window.run_on_main_thread(move || {
        let Ok(ptr) = target.ns_window() else {
            return;
        };
        // SAFETY: tao 가 만든 창이다. 메인 스레드에서 부른다(`run_on_main_thread` 안).
        let ns_window = unsafe { &*(ptr as *const NSWindow) };
        let outcome = activate.then(|| input_context::ensure(ns_window));
        diag::log_input_context(ns_window, moment, outcome);
    });
    if let Err(error) = result {
        tracing::warn!(%error, "preview input context not checked");
    }
}

#[cfg(not(target_os = "macos"))]
pub fn check_input_context(_app: &AppHandle, _moment: &'static str, _activate: bool) {}

/// 활성화하지 않는 패널의 편집 칸에서 입력기(한글 2벌식 등)가 조합하게 한다(실제 앱 확인 4회차).
///
/// AppKit 은 앱이 활성화될 때와 키 윈도·첫 응답자가 바뀔 때 키 윈도 첫 응답자의 입력 문맥을 「현재 문맥」으로
/// 활성화한다(`+[NSTextInputContext currentInputContext]` 문서: 「the current, activated, text input context」). 패널은
/// 앱을 활성화하지 않으므로 그 활성화가 일어나지 않을 수 있고, 그러면 웹뷰가 키를 입력 문맥에 넘겨도 입력기가 조합하지
/// 않아 자판 글자(`ghksls`)가 그대로 들어간다. 그래서 웹뷰의 문맥이 현재 문맥이 아니면 직접 `activate` 한다 — Apple
/// 문서는 직접 부르지 말라고 하지만 Qt(`qcocoainputcontext.mm`)·Mozilla(bug 875674)가 같은 까닭으로 부른다. 패널을
/// 닫을 때 우리가 활성화한 것을 `deactivate` 한다([`release`]). WKWebView 는 편집할 수 있는 요소에 포커스가 있을 때만
/// 입력 문맥을 돌려주므로(`WebViewImpl::inputContext`) 편집 칸이 열린 뒤에 부른다.
#[cfg(target_os = "macos")]
pub(crate) mod input_context {
    use std::cell::RefCell;

    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2_app_kit::{NSTextInputContext, NSView, NSWindow};

    thread_local! {
        /// 패널을 띄운 뒤 우리가 직접 활성화한 웹뷰의 입력 문맥. 메인 스레드에서만 쓴다. 닫을 때 끈다 — 그때는 편집
        /// 칸이 이미 사라져 웹뷰가 문맥을 돌려주지 않을 수 있어 여기 들고 있는다.
        static ACTIVATED: RefCell<Option<Retained<NSTextInputContext>>> = const { RefCell::new(None) };
    }

    /// [`ensure`] 가 본 것과 한 것.
    #[derive(Clone, Copy, Debug)]
    pub struct Outcome {
        /// 웹뷰가 입력 문맥을 돌려줬는가(편집 칸에 포커스가 없으면 `false`).
        pub webview_context: bool,
        /// 부르기 전에 그 문맥이 이미 현재 문맥이었는가.
        pub was_current: bool,
        /// 이번에 `activate` 를 불렀는가.
        pub activated: bool,
    }

    /// wry 의 웹뷰(콘텐츠 뷰의 첫 하위 뷰, [`super::show_as_key`] 와 같다).
    pub fn webview(window: &NSWindow) -> Option<Retained<NSView>> {
        window
            .contentView()
            .and_then(|content| content.subviews().firstObject())
    }

    pub fn same(a: &NSTextInputContext, b: &NSTextInputContext) -> bool {
        std::ptr::eq(a, b)
    }

    /// 웹뷰의 입력 문맥이 현재 문맥이 아니면 활성화한다. 편집 칸이 없으면(문맥이 없으면) 아무것도 하지 않는다. 메인
    /// 스레드에서 부른다 — 패널 창의 `sendEvent:` 가 키를 웹뷰에 보내기 전마다, 그리고 편집 칸이 열린 뒤 한 번.
    pub fn ensure(window: &NSWindow) -> Outcome {
        let context = webview(window).and_then(|view| view.inputContext());
        let Some(context) = context else {
            return Outcome {
                webview_context: false,
                was_current: false,
                activated: false,
            };
        };
        let current = MainThreadMarker::new().and_then(NSTextInputContext::currentInputContext);
        let was_current = current.is_some_and(|current| same(&current, &context));
        if !was_current {
            context.activate();
            ACTIVATED.with(|slot| *slot.borrow_mut() = Some(context));
        }
        Outcome {
            webview_context: true,
            was_current,
            activated: !was_current,
        }
    }

    /// 패널을 닫을 때. 우리가 활성화한 문맥의 남은 조합을 버리고 끈다.
    pub fn release() {
        if let Some(context) = ACTIVATED.with(|slot| slot.borrow_mut().take()) {
            context.discardMarkedText();
            context.deactivate();
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn make_key_panel(_window: &WebviewWindow) {}

#[cfg(not(target_os = "macos"))]
fn log_state(_window: &WebviewWindow, _moment: &'static str) {}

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

/// 실제 키보드가 패널까지 오는지 가르는 진단 로그(실제 앱 확인 2회차). 동작은 바꾸지 않는다 — 덮어쓴 메서드는 모두
/// 원래 구현을 그대로 부른다. 남기는 것은 상태·클래스 이름·키 코드뿐이고 글자·받아쓴 내용은 남기지 않는다(규칙 3).
/// 키 코드는 패널을 한 번 띄울 때마다 [`KEY_LOG_LIMIT`] 개까지만 남긴다 — 편집 칸에서 친 글이 키 코드 줄로 이어
/// 남지 않게 한다.
///
/// 갈래(판단 기록 「실제 앱 확인 2회차」):
/// - `preview app key event` 가 없다 → 키가 이 프로세스에 오지 않는다(WindowServer 가 다른 곳으로 보냈다).
/// - 앱 줄은 있고 `preview panel key event` 가 없다 → 앱이 받았지만 패널 창으로 보내지 않았다(`key_window_is_panel`).
/// - 패널 줄이 있다 → 창까지 왔다. `first_responder` 가 웹뷰(`WryWebView`)가 아니면 첫 응답자, 웹뷰면 웹뷰·JS 쪽이다.
#[cfg(target_os = "macos")]
pub(crate) mod diag {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::{ClassType, MainThreadMarker, msg_send, sel};
    use objc2_app_kit::{
        NSApplication, NSEvent, NSEventType, NSPanel, NSTextInputContext, NSView, NSWindow,
        NSWorkspace,
    };

    /// 패널을 한 번 띄울 때 남기는 키 이벤트 줄의 최대 수.
    pub const KEY_LOG_LIMIT: u32 = 40;

    /// 떠 있는 패널 창의 주소(없으면 0). 앱 단계 로그를 이때만 남기고, 이벤트가 이 창으로 가는지 비교한다.
    static SHOWN: AtomicUsize = AtomicUsize::new(0);
    static KEY_LOGS: AtomicU32 = AtomicU32::new(0);
    static APP_HOOKED: AtomicBool = AtomicBool::new(false);
    /// `NSApp` 클래스의 원래 `sendEvent:` 구현.
    static APP_SEND_EVENT: OnceLock<Imp> = OnceLock::new();

    pub fn set_shown(window: Option<&NSWindow>) {
        let address = window.map_or(0, |window| std::ptr::from_ref(window) as usize);
        SHOWN.store(address, Ordering::SeqCst);
        KEY_LOGS.store(0, Ordering::SeqCst);
        if window.is_none() {
            tracing::info!("preview panel hidden");
        }
    }

    fn shown() -> Option<usize> {
        Some(SHOWN.load(Ordering::SeqCst)).filter(|address| *address != 0)
    }

    fn is_shown(window: &AnyObject) -> bool {
        shown() == Some(std::ptr::from_ref(window) as usize)
    }

    fn class_name(object: &AnyObject) -> String {
        object.class().name().to_string_lossy().into_owned()
    }

    fn key_kind(event: &NSEvent) -> Option<&'static str> {
        match event.r#type() {
            NSEventType::KeyDown => Some("key_down"),
            NSEventType::KeyUp => Some("key_up"),
            NSEventType::FlagsChanged => Some("flags_changed"),
            NSEventType::LeftMouseDown => Some("left_mouse_down"),
            _ => None,
        }
    }

    /// 키 이벤트면 이번 패널에서 남길 수 있는 줄이 남았는지 센다. 마우스 누름은 세지 않는다.
    fn may_log(kind: &str) -> bool {
        kind == "left_mouse_down" || KEY_LOGS.fetch_add(1, Ordering::SeqCst) < KEY_LOG_LIMIT
    }

    fn key_code(event: &NSEvent) -> Option<u16> {
        matches!(
            event.r#type(),
            NSEventType::KeyDown | NSEventType::KeyUp | NSEventType::FlagsChanged
        )
        .then(|| event.keyCode())
    }

    fn first_responder(window: &NSWindow) -> String {
        window
            .firstResponder()
            .map_or_else(|| "none".into(), |responder| class_name(&responder))
    }

    /// 콘텐츠 뷰부터 두 단계 아래까지의 뷰 클래스. 예: `WryWebViewParent[WryWebView[WKFlippedView]]`.
    fn view_tree(view: &NSView, depth: u8) -> String {
        let mut out = class_name(view);
        let subviews = view.subviews();
        if depth > 0 && subviews.count() > 0 {
            let children: Vec<String> = subviews
                .iter()
                .map(|child| view_tree(&child, depth - 1))
                .collect();
            out.push('[');
            out.push_str(&children.join(","));
            out.push(']');
        }
        out
    }

    /// 띄운 패널의 키 상태 한 줄.
    pub fn log_state(window: &NSWindow, moment: &'static str) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        let key_window_is_panel = app
            .keyWindow()
            .is_some_and(|key| std::ptr::eq(&*key, window));
        let own_pid = std::process::id();
        let workspace = NSWorkspace::sharedWorkspace();
        let pid_of = |app: Option<objc2::rc::Retained<objc2_app_kit::NSRunningApplication>>| {
            app.map(|app| app.processIdentifier())
        };
        let frontmost_pid = pid_of(workspace.frontmostApplication());
        let menu_bar_pid = pid_of(workspace.menuBarOwningApplication());
        let input_client = NSTextInputContext::currentInputContext(mtm).map(|context| {
            // SAFETY: `-[NSTextInputContext client]`, 인자 없음, 객체 반환.
            let client: objc2::rc::Retained<AnyObject> = unsafe { msg_send![&context, client] };
            class_name(&client)
        });
        let views = window
            .contentView()
            .map_or_else(|| "none".into(), |view| view_tree(&view, 2));
        tracing::info!(
            moment,
            is_visible = window.isVisible(),
            is_key = window.isKeyWindow(),
            can_become_key = window.canBecomeKeyWindow(),
            app_active = app.isActive(),
            key_window_is_panel,
            prevents_activation = ?super::prevents_activation(window),
            first_responder = %first_responder(window),
            input_client = ?input_client,
            views = %views,
            window_number = window.windowNumber(),
            own_pid,
            frontmost_pid = ?frontmost_pid,
            menu_bar_pid = ?menu_bar_pid,
            "preview panel state"
        );
    }

    /// 입력기 상태 한 줄(`preview input context`, 4회차). 편집 칸이 열린 뒤·편집 칸에 키가 온 뒤 화면이 알리면 적는다.
    /// `ensured` 는 그 직전에 [`super::input_context::ensure`] 를 불렀으면 그 결과다. 입력 소스는 ID 만 적는다(예:
    /// `com.apple.inputmethod.Korean.2SetKorean`) — 내용이 아니다.
    pub fn log_input_context(
        window: &NSWindow,
        moment: &'static str,
        ensured: Option<super::input_context::Outcome>,
    ) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        let webview = super::input_context::webview(window);
        let webview_context = webview.as_ref().and_then(|view| view.inputContext());
        let content_context = window.contentView().and_then(|view| view.inputContext());
        let current = NSTextInputContext::currentInputContext(mtm);
        let current_client = current.as_ref().map(|context| {
            // SAFETY: `-[NSTextInputContext client]`, 인자 없음, 객체 반환.
            let client: objc2::rc::Retained<AnyObject> = unsafe { msg_send![context, client] };
            class_name(&client)
        });
        let current_is_webview = match (&current, &webview_context) {
            (Some(current), Some(context)) => super::input_context::same(current, context),
            _ => false,
        };
        let context_source = webview_context
            .as_ref()
            .and_then(|context| context.selectedKeyboardInputSource())
            .map(|id| ns_string(&id));
        tracing::info!(
            moment,
            app_active = app.isActive(),
            is_key = window.isKeyWindow(),
            first_responder = %first_responder(window),
            webview_context = webview_context.is_some(),
            content_view_context = content_context.is_some(),
            current_context = current.is_some(),
            current_client = ?current_client,
            current_is_webview,
            ensured_was_current = ?ensured.map(|o| o.was_current),
            ensured_activated = ?ensured.map(|o| o.activated),
            context_source = ?context_source,
            tis_source = ?current_input_source_id(),
            "preview input context"
        );
    }

    /// `NSString`(또는 무료 다리로 같은 `CFString`)을 Rust 문자열로.
    fn ns_string(string: &AnyObject) -> String {
        // SAFETY: `-[NSString UTF8String]`, 인자 없음, NUL 로 끝나는 C 문자열(객체가 살아 있는 동안 유효) 반환.
        let pointer: *const std::ffi::c_char = unsafe { msg_send![string, UTF8String] };
        if pointer.is_null() {
            return "?".into();
        }
        // SAFETY: 위에서 받은 NUL 로 끝나는 문자열이고 `string` 이 아직 살아 있다.
        unsafe { std::ffi::CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned()
    }

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn TISCopyCurrentKeyboardInputSource() -> *mut std::ffi::c_void;
        fn TISGetInputSourceProperty(
            source: *mut std::ffi::c_void,
            key: *const std::ffi::c_void,
        ) -> *const std::ffi::c_void;
        static kTISPropertyInputSourceID: *const std::ffi::c_void;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(object: *const std::ffi::c_void);
    }

    /// 지금 키보드 입력 소스 ID(`TISCopyCurrentKeyboardInputSource`). 못 읽으면 `None`.
    fn current_input_source_id() -> Option<String> {
        // SAFETY: HIToolbox 함수. 반환은 Copy 규칙이라 아래에서 놓는다. 메인 스레드다.
        let source = unsafe { TISCopyCurrentKeyboardInputSource() };
        if source.is_null() {
            return None;
        }
        // SAFETY: `source` 는 살아 있는 입력 소스다. 속성은 Get 규칙(놓지 않는다)이고 `CFStringRef` 다.
        let id = unsafe { TISGetInputSourceProperty(source, kTISPropertyInputSourceID) };
        let out = (!id.is_null()).then(|| {
            // SAFETY: `CFStringRef` 는 `NSString` 과 무료 다리로 같은 객체다. `source` 가 놓이기 전에 읽는다.
            ns_string(unsafe { &*id.cast::<AnyObject>() })
        });
        // SAFETY: Copy 규칙으로 받은 것을 한 번 놓는다.
        unsafe { CFRelease(source.cast_const()) };
        out
    }

    /// `TalkloftPreviewPanel` 의 `sendEvent:`. 키 누름이면 먼저 편집 칸의 입력 문맥을 현재 문맥으로 만들고
    /// ([`super::input_context::ensure`], 4회차 고침), 패널 창까지 온 키 이벤트를 적은 뒤 `NSPanel` 의 것을 부른다.
    pub extern "C-unwind" fn panel_send_event(this: &NSWindow, _: Sel, event: &NSEvent) {
        let ensured = (event.r#type() == NSEventType::KeyDown && is_shown(this))
            .then(|| super::input_context::ensure(this));
        if let Some(kind) = key_kind(event)
            && is_shown(this)
            && may_log(kind)
        {
            let active = MainThreadMarker::new()
                .is_some_and(|mtm| NSApplication::sharedApplication(mtm).isActive());
            tracing::info!(
                event = kind,
                key_code = ?key_code(event),
                // 수정 키 묶음(장치 독립 비트만). ⌘ 가 눌린 채 남았는지 가른다(⌘E 뒤 글자가 사라지는 갈래).
                modifier_flags = %format_args!("{:#x}", event.modifierFlags().0 & 0xffff_0000),
                is_key = this.isKeyWindow(),
                app_active = active,
                first_responder = %first_responder(this),
                webview_context = ?ensured.map(|o| o.webview_context),
                was_current = ?ensured.map(|o| o.was_current),
                activated = ?ensured.map(|o| o.activated),
                "preview panel key event"
            );
        }
        // SAFETY: 이 클래스의 상위 클래스는 `NSPanel` 이고 같은 선택자·인자로 부른다.
        let () = unsafe { msg_send![super(this, NSPanel::class()), sendEvent: event] };
    }

    pub extern "C-unwind" fn panel_become_key(this: &NSWindow, _: Sel) {
        // SAFETY: 위와 같다.
        let () = unsafe { msg_send![super(this, NSPanel::class()), becomeKeyWindow] };
        tracing::info!(first_responder = %first_responder(this), "preview panel became key");
    }

    pub extern "C-unwind" fn panel_resign_key(this: &NSWindow, _: Sel) {
        tracing::info!(shown = is_shown(this), "preview panel resigned key");
        // SAFETY: 위와 같다.
        let () = unsafe { msg_send![super(this, NSPanel::class()), resignKeyWindow] };
    }

    /// 앱(`NSApp`, tao 의 `TaoApp`)의 `sendEvent:` 앞에 로그를 끼운다. 패널이 떠 있을 때 이 프로세스에 온 키 이벤트를
    /// 적어, 키가 프로세스까지 오는지와 앱이 그것을 패널로 보내는지를 가른다. 한 번만 끼운다. 메인 스레드에서 부른다.
    pub fn install_app_key_log(_panel: &NSWindow) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        if APP_HOOKED.swap(true, Ordering::SeqCst) {
            return;
        }
        let app = NSApplication::sharedApplication(mtm);
        let class = original_class(app.class());
        let selector = sel!(sendEvent:);
        // 그 클래스가 직접 가진 구현만 바꾼다. 물려받은 것이면 `NSApplication` 의 것을 바꾸게 되므로 건너뛴다.
        let own = class
            .instance_methods()
            .iter()
            .any(|method| method.name() == selector);
        let Some(method) = class.instance_method(selector).filter(|_| own) else {
            tracing::info!(app_class = %class.name().to_string_lossy(), "preview app key log not installed");
            return;
        };
        let hook: extern "C-unwind" fn(&NSApplication, Sel, &NSEvent) = app_send_event;
        // SAFETY: `Imp` 는 형식을 지운 메서드 구현이다. `hook` 은 `void sendEvent:(NSEvent *)` 와 같은 형식이다.
        let hook: Imp = unsafe { std::mem::transmute(hook) };
        // 원래 구현을 먼저 담는다 — 바꾼 직후 다른 스레드가 아닌 메인 스레드에서만 이벤트가 오지만 순서를 지킨다.
        let _ = APP_SEND_EVENT.set(method.implementation());
        // SAFETY: 같은 형식의 구현으로 바꾼다. 원래 구현은 위에 담았고 `app_send_event` 가 그것을 부른다.
        unsafe { method.set_implementation(hook) };
        tracing::info!(app_class = %class.name().to_string_lossy(), "preview app key log installed");
    }

    /// KVO 가 객체를 관찰하면 런타임이 객체의 클래스를 `NSKVONotifying_<원래>` 하위 클래스로 바꾼다(3회차 로그의
    /// `NSKVONotifying_TaoApp`). 그 하위 클래스는 `sendEvent:` 를 갖지 않으므로 원래 클래스(`TaoApp`)를 고른다.
    pub(super) fn original_class(class: &AnyClass) -> &AnyClass {
        let kvo = class.name().to_bytes().starts_with(b"NSKVONotifying_");
        match class.superclass() {
            Some(superclass) if kvo => superclass,
            _ => class,
        }
    }

    extern "C-unwind" fn app_send_event(this: &NSApplication, sel: Sel, event: &NSEvent) {
        if let Some(panel) = shown()
            && let Some(kind) = key_kind(event)
            && may_log(kind)
        {
            let key_window_is_panel = this
                .keyWindow()
                .is_some_and(|key| std::ptr::from_ref(&*key) as usize == panel);
            // SAFETY: `shown` 은 떠 있는 패널 창의 주소다. 창은 앱이 끝날 때까지 살아 있다. 메인 스레드다.
            let panel_number = unsafe { &*(panel as *const NSWindow) }.windowNumber();
            tracing::info!(
                event = kind,
                key_code = ?key_code(event),
                to_panel = event.windowNumber() == panel_number,
                event_window = event.windowNumber(),
                key_window_is_panel,
                app_active = this.isActive(),
                "preview app key event"
            );
        }
        if let Some(original) = APP_SEND_EVENT.get() {
            // SAFETY: 원래 `sendEvent:` 구현을 같은 형식으로 되돌려 부른다.
            let original: extern "C-unwind" fn(&NSApplication, Sel, &NSEvent) =
                unsafe { std::mem::transmute(*original) };
            original(this, sel, event);
        }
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

    /// 진단 로그(실제 앱 확인 2회차)를 남기는 덮어쓴 메서드를 이 클래스가 직접 가진다.
    #[test]
    fn panel_class_overrides_the_diagnostic_methods() {
        use objc2::runtime::Sel;
        use objc2::sel;
        let class = super::panel_class();
        let methods = class.instance_methods();
        let own = |selector: Sel| methods.iter().any(|method| method.name() == selector);
        assert!(own(sel!(sendEvent:)));
        assert!(own(sel!(becomeKeyWindow)));
        assert!(own(sel!(resignKeyWindow)));
    }

    /// 앱 단계 진단은 KVO 하위 클래스(`NSKVONotifying_TaoApp`, 3회차 로그)가 아니라 원래 클래스에 끼운다.
    #[test]
    fn app_key_log_targets_the_class_under_a_kvo_subclass() {
        use objc2::runtime::{AnyClass, ClassBuilder};
        let base = AnyClass::get(c"NSObject").expect("Foundation is linked");
        let kvo = ClassBuilder::new(c"NSKVONotifying_TalkloftDiagTest", base)
            .expect("declared once")
            .register();
        let plain = ClassBuilder::new(c"TalkloftDiagTestPlain", base)
            .expect("declared once")
            .register();
        assert_eq!(super::diag::original_class(kvo).name(), c"NSObject");
        assert_eq!(
            super::diag::original_class(plain).name(),
            c"TalkloftDiagTestPlain"
        );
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
