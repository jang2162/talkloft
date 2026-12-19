//! 미리보기 패널 창(floating-ui.md 「미리보기 패널」·「포커스 처리」·「위치」, D-19·D-38·D-51).
//!
//! 패널은 키 입력을 받아야 하지만 붙여넣을 대상 앱은 활성 앱으로 남아야 한다. macOS 는 tao 가 만든 창을 활성화되지
//! 않는 키 패널(`NSPanel` + `NSWindowStyleMaskNonactivatingPanel`)로 바꾼다 — Spotlight 처럼 앱을 앞으로 가져오지 않고
//! 키 입력만 받는다. 띄울 때는 `orderFrontRegardless` + `makeKeyWindow` 만 쓰고 Tauri `show()`·`set_focus()` 는 쓰지
//! 않는다(`set_focus` 는 앱을 활성화한다). 알약과 같은 `CanJoinAllSpaces`·`FullScreenAuxiliary`·창 레벨로 다른 앱의 전체
//! 화면 Space 위에도 뜬다(앱이 Accessory 정책일 때, D-38).
//!
//! 창 바꾸기는 알약과 함께 쓰는 [`super::nonactivating`] 이 하고, 키 윈도가 될 수 있다는 것과 아래의 입력기·키 알림
//! 훅은 이 패널의 클래스(`TalkloftPreviewPanel`)만 갖는다.
//!
//! 입력기: 패널은 앱을 활성화하지 않아 편집 칸의 입력 문맥이 저절로 켜지지 않는다. 편집 칸이 열릴 때와 패널 창에
//! 키가 올 때(`sendEvent:`) 켜고, 패널이 키를 잃을 때(`resignKeyWindow`)와 닫을 때 끈다([`input_context`]).
//!
//! 키 알림: 패널이 키를 얻고 잃을 때(`becomeKeyWindow`·`resignKeyWindow`) [`on_key_change`] 로 건 함수를 부른다 —
//! 받아쓰기가 전역 `cancel` 을 키를 잃은 동안에만 등록한다(D-59).
//!
//! 위치: 띄울 때 캐럿을 한 번 읽어 그 아래(넘치면 위)에 놓는다. 못 읽으면 마우스 커서가 있는 화면 가운데. 사용자가
//! 옮긴 위치를 앱별로 기억하지 않는다(D-51).
//!
//! Windows 는 Windows 지원 단계(D-40)에서 만든다. 지금은 컴파일만 되고 Tauri `show`/`hide` 로 띄운다(포커스를 가져간다 —
//! floating-ui.md 의 Windows 방식인 대상 창 되돌리기는 아직 없다).

use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use talkloft_platform::SystemCaret;
use talkloft_store::UtteranceId;
use tauri::{
    AppHandle, Manager, PhysicalPosition, Position, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use tauri_specta::Event;

#[cfg(target_os = "macos")]
use super::nonactivating;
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
    /// 띄운 패널의 창 번호(`NSWindow.windowNumber`). 띄운 적이 없으면 0. 닫은 뒤 윈도 서버의 화면에서 내려갔는지 볼 때
    /// 쓴다([`Self::off_screen`], D-63).
    window_number: AtomicIsize,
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
            window_number: AtomicIsize::new(0),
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
        let target = window.clone();
        let result = window.run_on_main_thread(move || {
            if self.generation.load(Ordering::SeqCst) != generation {
                return;
            }
            if let Some(position) = position {
                pill::move_now(&target, position);
            }
            let number = show_as_key(&target);
            self.window_number.store(number, Ordering::SeqCst);
        });
        if let Err(error) = result {
            tracing::warn!(%error, "preview not shown");
        }
    }

    /// 닫은 패널이 윈도 서버의 화면에서 내려갔는지 한 번 본다(D-63). 메인 스레드가 아니어도 되고 메인 스레드를 기다리지
    /// 않는다. 띄운 적이 없으면 내려간 것이다. 화면 목록을 받지 못하면 내려갔다고 보지 않는다 — 받아쓰기가 상한 뒤 키를
    /// 붙잡고 클립보드에만 남긴다.
    ///
    /// `orderOut` 을 불러도 AppKit 의 창 상태만 바로 바뀌고, 윈도 서버가 패널을 내리고 키 포커스를 대상 앱에 돌려주는
    /// 것은 메인 런 루프가 돈 뒤일 수 있다. 그래서 윈도 서버에 묻는다.
    pub fn off_screen(&self) -> bool {
        let number = self.window_number.load(Ordering::SeqCst);
        match u32::try_from(number) {
            Ok(0) | Err(_) => true,
            Ok(number) => window_off_screen(number),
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
            animation_behavior = ns_window.animationBehavior().0,
            prevents_activation_set = converted.prevents_activation_set,
            prevents_activation = ?converted.prevents_activation,
            "preview panel converted"
        );
    });
    if let Err(error) = result {
        tracing::warn!(%error, "preview panel not converted");
    }
}

/// `ns_window` 를 활성화되지 않는 키 패널(`TalkloftPreviewPanel`)로 바꾼다.
///
/// # Safety
///
/// 메인 스레드에서 부른다. `ns_window` 는 [`nonactivating::convert`] 가 요구하는 창(tao 의 `TaoWindow`)이어야 한다.
#[cfg(target_os = "macos")]
pub unsafe fn convert_to_key_panel(
    ns_window: &objc2_app_kit::NSWindow,
) -> nonactivating::Converted {
    // SAFETY: 호출자가 보장한 창과 스레드이고, 클래스는 `nonactivating::panel_class` 로 만들었다.
    let converted = unsafe { nonactivating::convert(ns_window, panel_class()) };
    // SAFETY: 위에서 `NSPanel` 하위 클래스로 바꾼 같은 객체다.
    let panel = unsafe { &*std::ptr::from_ref(ns_window).cast::<objc2_app_kit::NSPanel>() };
    panel.setBecomesKeyOnlyIfNeeded(false);
    converted
}

/// 패널이 키를 얻고(`true`) 잃을 때(`false`) 부를 함수(D-59). 메인 스레드에서 부르므로 오래 걸리는 일은 넘겨서 한다.
type KeyHook = Box<dyn Fn(bool) + Send + Sync>;

static KEY_HOOK: std::sync::RwLock<Option<KeyHook>> = std::sync::RwLock::new(None);

/// 패널이 키를 얻고 잃을 때 부를 함수를 건다(받아쓰기가 만들어진 뒤). 다시 걸면 바꾼다.
pub fn on_key_change(hook: impl Fn(bool) + Send + Sync + 'static) {
    *KEY_HOOK.write().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(hook));
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn key_changed(has_key: bool) {
    if let Some(hook) = KEY_HOOK
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
    {
        hook(has_key);
    }
}

/// 키 윈도가 될 수 있고 메인 윈도는 될 수 없는 `NSPanel` 하위 클래스.
#[cfg(target_os = "macos")]
fn panel_class() -> &'static objc2::runtime::AnyClass {
    use std::sync::OnceLock;

    use objc2::runtime::AnyClass;
    use objc2::sel;

    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    CLASS.get_or_init(|| {
        nonactivating::panel_class(c"TalkloftPreviewPanel", true, |builder| {
            // SAFETY: 세 함수 모두 선택자의 인자·반환 형식(`void sendEvent:(NSEvent *)`, `void becomeKeyWindow`,
            // `void resignKeyWindow`)과 맞고, 안에서 `NSPanel` 의 원래 구현을 부른다.
            unsafe {
                builder.add_method(
                    sel!(sendEvent:),
                    panel_send_event as extern "C-unwind" fn(_, _, _),
                );
                builder.add_method(
                    sel!(becomeKeyWindow),
                    panel_become_key as extern "C-unwind" fn(_, _),
                );
                builder.add_method(
                    sel!(resignKeyWindow),
                    panel_resign_key as extern "C-unwind" fn(_, _),
                );
            }
        })
    })
}

/// `TalkloftPreviewPanel` 의 `sendEvent:`. 키 누름이면 먼저 편집 칸의 입력 문맥을 현재 문맥으로 만들고
/// ([`input_context::ensure`], 실제 앱 확인 4회차 고침) `NSPanel` 의 것을 부른다. 편집 칸이 없으면 `ensure` 는 아무것도
/// 하지 않는다.
#[cfg(target_os = "macos")]
extern "C-unwind" fn panel_send_event(
    this: &objc2_app_kit::NSWindow,
    _: objc2::runtime::Sel,
    event: &objc2_app_kit::NSEvent,
) {
    use objc2::{ClassType, msg_send};
    use objc2_app_kit::{NSEventType, NSPanel};
    if event.r#type() == NSEventType::KeyDown {
        input_context::ensure(this);
    }
    // SAFETY: 이 클래스의 상위 클래스는 `NSPanel` 이고 같은 선택자·인자로 부른다.
    let () = unsafe { msg_send![super(this, NSPanel::class()), sendEvent: event] };
}

/// `TalkloftPreviewPanel` 의 `becomeKeyWindow`. `NSPanel` 의 것을 부른 뒤 키를 얻었다고 알린다([`on_key_change`], D-59).
#[cfg(target_os = "macos")]
extern "C-unwind" fn panel_become_key(this: &objc2_app_kit::NSWindow, _: objc2::runtime::Sel) {
    use objc2::{ClassType, msg_send};
    use objc2_app_kit::NSPanel;
    // SAFETY: 위와 같다.
    let () = unsafe { msg_send![super(this, NSPanel::class()), becomeKeyWindow] };
    key_changed(true);
}

/// `TalkloftPreviewPanel` 의 `resignKeyWindow`. 패널이 키를 잃으면(다른 앱으로 가면) 우리가 켠 입력 문맥을 끄고
/// ([`input_context::release`]) 키를 잃었다고 알린다([`on_key_change`], D-59). 다시 키를 얻으면 다음 키에서
/// `sendEvent:` 가 입력 문맥을 다시 켠다.
#[cfg(target_os = "macos")]
extern "C-unwind" fn panel_resign_key(this: &objc2_app_kit::NSWindow, _: objc2::runtime::Sel) {
    use objc2::{ClassType, msg_send};
    use objc2_app_kit::NSPanel;
    input_context::release();
    // SAFETY: 위와 같다.
    let () = unsafe { msg_send![super(this, NSPanel::class()), resignKeyWindow] };
    key_changed(false);
}

/// 띄운 창의 번호(`windowNumber`)를 돌려준다. 창을 얻지 못하면 0.
#[cfg(target_os = "macos")]
fn show_as_key(window: &WebviewWindow) -> isize {
    use objc2_app_kit::NSWindow;
    let Ok(ptr) = window.ns_window() else {
        return 0;
    };
    // SAFETY: tao 가 만든 창이다. 메인 스레드에서 부른다(`run_on_main_thread` 안).
    let ns_window = unsafe { &*(ptr as *const NSWindow) };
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
    ns_window.windowNumber()
}

#[cfg(target_os = "macos")]
fn window_off_screen(number: u32) -> bool {
    talkloft_platform::window::on_screen(number) == Some(false)
}

#[cfg(not(target_os = "macos"))]
fn window_off_screen(_number: u32) -> bool {
    true
}

#[cfg(target_os = "macos")]
fn hide(window: &WebviewWindow) {
    use objc2_app_kit::NSWindow;
    let Ok(ptr) = window.ns_window() else {
        return;
    };
    // SAFETY: tao 가 만든 창이다. 메인 스레드에서 부른다.
    let ns_window = unsafe { &*(ptr as *const NSWindow) };
    input_context::release();
    ns_window.orderOut(None);
}

/// 패널 편집 칸(조각 고치기·전체 편집)에 포커스가 간 뒤 화면이 부른다(`preview_editor_focused`). 웹뷰의 입력 문맥을
/// 현재 문맥으로 만든다([`input_context::ensure`]) — 편집 칸을 열자마자 첫 글자부터 조합되게 한다. 키마다 부르는
/// `sendEvent:` 쪽과 같은 일을 미리 한 번 한다. 실제 앱 확인 4회차(2026-11-11)에 두 길이 모두 있는 채로 첫 글자부터
/// 조합됨을 확인했다.
#[cfg(target_os = "macos")]
pub fn activate_input_context(app: &AppHandle) {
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
        input_context::ensure(unsafe { &*(ptr as *const NSWindow) });
    });
    if let Err(error) = result {
        tracing::warn!(%error, "preview input context not activated");
    }
}

#[cfg(not(target_os = "macos"))]
pub fn activate_input_context(_app: &AppHandle) {}

/// 활성화하지 않는 패널의 편집 칸에서 입력기(한글 2벌식 등)가 조합하게 한다(실제 앱 확인 4회차).
///
/// AppKit 은 앱이 활성화될 때와 키 윈도·첫 응답자가 바뀔 때 키 윈도 첫 응답자의 입력 문맥을 「현재 문맥」으로
/// 활성화한다(`+[NSTextInputContext currentInputContext]` 문서: 「the current, activated, text input context」). 패널은
/// 앱을 활성화하지 않으므로 그 활성화가 일어나지 않을 수 있고, 그러면 웹뷰가 키를 입력 문맥에 넘겨도 입력기가 조합하지
/// 않아 자판 글자(`ghksls`)가 그대로 들어간다. 그래서 웹뷰의 문맥이 현재 문맥이 아니면 직접 `activate` 한다 — Apple
/// 문서는 직접 부르지 말라고 하지만 Qt(`qcocoainputcontext.mm`)·Mozilla(bug 875674)가 같은 까닭으로 부른다. 패널이
/// 키를 잃거나 닫힐 때 우리가 활성화한 것을 `deactivate` 한다([`release`]). WKWebView 는 편집할 수 있는 요소에 포커스가
/// 있을 때만 입력 문맥을 돌려주므로(`WebViewImpl::inputContext`) 편집 칸이 없으면 아무것도 하지 않는다.
#[cfg(target_os = "macos")]
pub(crate) mod input_context {
    use std::cell::RefCell;

    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2_app_kit::{NSTextInputContext, NSView, NSWindow};

    thread_local! {
        /// 우리가 직접 활성화한 웹뷰의 입력 문맥. 메인 스레드에서만 쓴다. 키를 잃거나 닫을 때 끈다 — 그때는 편집
        /// 칸이 이미 사라져 웹뷰가 문맥을 돌려주지 않을 수 있어 여기 들고 있는다.
        static ACTIVATED: RefCell<Option<Retained<NSTextInputContext>>> = const { RefCell::new(None) };
    }

    /// wry 의 웹뷰(콘텐츠 뷰의 첫 하위 뷰, [`super::show_as_key`] 와 같다).
    fn webview(window: &NSWindow) -> Option<Retained<NSView>> {
        window
            .contentView()
            .and_then(|content| content.subviews().firstObject())
    }

    /// 웹뷰의 입력 문맥이 현재 문맥이 아니면 활성화한다. 편집 칸이 없으면(문맥이 없으면) 아무것도 하지 않는다. 앞서
    /// 활성화해 둔 것이 다른 문맥 객체면 그것을 먼저 끈다. 메인 스레드에서 부른다.
    pub fn ensure(window: &NSWindow) {
        let Some(context) = webview(window).and_then(|view| view.inputContext()) else {
            return;
        };
        let current = MainThreadMarker::new().and_then(NSTextInputContext::currentInputContext);
        if current.is_some_and(|current| std::ptr::eq(&*current, &*context)) {
            return;
        }
        let previous = ACTIVATED.with(|slot| slot.borrow_mut().replace(context.clone()));
        if let Some(previous) = previous.filter(|previous| !std::ptr::eq(&**previous, &*context)) {
            previous.deactivate();
        }
        context.activate();
    }

    /// 패널이 키를 잃거나 닫힐 때. 우리가 활성화한 문맥의 남은 조합을 버리고 끈다.
    pub fn release() {
        if let Some(context) = ACTIVATED.with(|slot| slot.borrow_mut().take()) {
            context.discardMarkedText();
            context.deactivate();
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn make_key_panel(_window: &WebviewWindow) {}

/// 창 번호를 쓰지 않는다(0, 윈도 서버 확인은 macOS 만).
#[cfg(not(target_os = "macos"))]
fn show_as_key(window: &WebviewWindow) -> isize {
    if let Err(error) = window.show() {
        tracing::warn!(%error, "preview not shown");
    }
    0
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
        use objc2::runtime::AnyClass;
        use objc2::sel;

        use crate::shell::nonactivating::answers;
        let class = super::panel_class();
        assert_eq!(class.superclass().map(AnyClass::name), Some(c"NSPanel"));
        assert!(class.instance_variable(c"focusable").is_some());
        assert!(answers(class, sel!(canBecomeKeyWindow)));
        assert!(!answers(class, sel!(canBecomeMainWindow)));
    }

    /// 입력 문맥을 켜고 끄는 `sendEvent:`·`resignKeyWindow` 와 키를 얻었다고 알리는 `becomeKeyWindow`(D-59)를 이
    /// 클래스가 직접 가진다.
    #[test]
    fn panel_class_overrides_send_event_and_key_changes() {
        use objc2::runtime::Sel;
        use objc2::sel;
        let class = super::panel_class();
        let methods = class.instance_methods();
        let own = |selector: Sel| methods.iter().any(|method| method.name() == selector);
        assert!(own(sel!(sendEvent:)));
        assert!(own(sel!(resignKeyWindow)));
        assert!(own(sel!(becomeKeyWindow)));
    }
}
