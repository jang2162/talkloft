//! 녹음 알약 창(floating-ui.md 「상태와 화면」·「포커스 처리」·「위치」의 1단계 범위).
//!
//! 포커스를 빼앗지 않는다: 창을 `focusable(false)` 로 만들고(macOS 는 키·메인 창이 될 수 없고, Windows 는
//! `WS_EX_NOACTIVATE` 스타일), 띄울 때는 Tauri `show()` 를 쓰지 않고 OS 호출로 활성화 없이 띄운다 — macOS 는
//! `orderFrontRegardless`, Windows 는 `ShowWindow(SW_SHOWNOACTIVATE)`.
//!
//! ⚠ Windows 에서 `window.show()` 를 쓰면 안 된다: tao 0.37 은 창을 만든 직후에만 `SW_SHOWNOACTIVATE` 를 쓰고 그 뒤로는
//! `SW_SHOW`(활성화하고 보인다)다(`window_state.rs` `apply_diff`). 알약이 활성화되면 붙여넣기 직전 다시 읽은 포커스가
//! 알약이 되어 모든 받아쓰기가 클립보드에만 남는다(규칙 7). 그리고 OS 호출로 띄운 창은 tao 가 숨긴 줄로 알고 있어
//! `window.hide()` 가 아무것도 하지 않으므로(바뀐 플래그가 없으면 건너뛴다) 숨김도 같은 OS 호출로 한다.
//! 1단계 알약은 키 입력을 받지 않아 nonactivating `NSPanel` 로 바꾸지 않았다 — 키 입력이 필요한 미리보기 패널(5단계)
//! 때 바꾼다(보고서 「설계와 달라진 점」).
//!
//! 위치: 텍스트 커서 근처가 설계지만 캐럿 위치 API 가 platform 에 아직 없어, 설계의 대체 위치인 「활성 화면 아래쪽
//! 가운데」만 쓴다. 활성 화면은 마우스 커서가 있는 화면으로 본다.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tauri::{
    AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use tauri_specta::Event;

use crate::events::{Notice, PillState};

pub const LABEL: &str = "pill";
/// 논리 픽셀. 화면(app-ui)이 다듬을 때 함께 고친다.
const WIDTH: f64 = 260.0;
const HEIGHT: f64 = 44.0;
/// 화면 아래 끝에서 띄울 거리(논리 픽셀).
const BOTTOM_MARGIN: f64 = 72.0;
/// 알림을 보인 뒤 닫기까지.
const NOTICE_FOR: Duration = Duration::from_millis(2500);
/// 녹음을 시작하지 못한 알림. 사유(모델·VAD 모델 없음 등)를 읽을 시간을 더 준다. 같은 사유는 트레이 「할 일」에도 남는다.
const NOT_READY_FOR: Duration = Duration::from_secs(6);

/// 물리 픽셀 사각형.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// 작업 영역(메뉴 막대·작업 표시줄 제외) 아래쪽 가운데. 결과는 창 왼쪽 위 모서리(물리 픽셀).
pub fn bottom_center(work_area: Rect, scale: f64) -> (f64, f64) {
    let (width, height) = (WIDTH * scale, HEIGHT * scale);
    let x = work_area.x + (work_area.width - width) / 2.0;
    let y = work_area.y + work_area.height - height - BOTTOM_MARGIN * scale;
    (x.round(), y.max(work_area.y).round())
}

pub struct Pill {
    app: AppHandle,
    /// 알림 자동 닫기가 그 사이 바뀐 상태를 닫지 않게 센다.
    generation: AtomicU64,
    last: Mutex<PillState>,
}

impl Pill {
    /// 숨긴 창을 미리 만든다. 첫 녹음 때 웹뷰를 띄우는 시간을 아낀다.
    pub fn create(app: &AppHandle) -> tauri::Result<Arc<Self>> {
        let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
            .title("talkloft")
            .inner_size(WIDTH, HEIGHT)
            .resizable(false)
            .decorations(false)
            .always_on_top(true)
            .visible_on_all_workspaces(true)
            .skip_taskbar(true)
            .focusable(false)
            .focused(false)
            .visible(false)
            .build()?;
        window.set_ignore_cursor_events(true)?;
        Ok(Arc::new(Self {
            app: app.clone(),
            generation: AtomicU64::new(0),
            last: Mutex::new(PillState::Hidden),
        }))
    }

    pub fn set(self: &Arc<Self>, state: PillState) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = state.clone();
        if let Err(error) = state.clone().emit_to(&self.app, LABEL) {
            tracing::warn!(%error, "pill state not delivered");
        }
        let Some(window) = self.app.get_webview_window(LABEL) else {
            return;
        };
        let visible = !matches!(state, PillState::Hidden);
        if visible {
            place(&self.app, &window);
            show_without_focus(&window);
        } else {
            hide(&window);
        }
        if let PillState::Notice { notice } = &state {
            let shown_for = match notice {
                Notice::NotReady { .. } => NOT_READY_FOR,
                _ => NOTICE_FOR,
            };
            let this = Arc::clone(self);
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(shown_for).await;
                if this.generation.load(Ordering::SeqCst) == generation {
                    this.set(PillState::Hidden);
                }
            });
        }
    }

    /// 화면이 새로 뜬(다시 읽힌) 뒤 지금 상태를 다시 받는다.
    pub fn current(&self) -> PillState {
        self.last
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

fn place(app: &AppHandle, window: &WebviewWindow) {
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };
    let area = monitor.work_area();
    let (x, y) = bottom_center(
        Rect {
            x: f64::from(area.position.x),
            y: f64::from(area.position.y),
            width: f64::from(area.size.width),
            height: f64::from(area.size.height),
        },
        monitor.scale_factor(),
    );
    if let Err(error) = window.set_position(PhysicalPosition::new(x, y)) {
        tracing::warn!(%error, "pill not positioned");
    }
}

#[cfg(target_os = "macos")]
fn show_without_focus(window: &WebviewWindow) {
    use objc2_app_kit::NSWindow;
    let Ok(ptr) = window.ns_window() else {
        return;
    };
    // 포인터는 Send 가 아니라 주소로 넘긴다. 창은 앱이 끝날 때까지 살아 있다.
    let address = ptr as usize;
    let result = window.run_on_main_thread(move || {
        // SAFETY: tao 가 만든 NSWindow 다. AppKit 호출은 메인 스레드에서 한다.
        let ns_window = unsafe { &*(address as *const NSWindow) };
        ns_window.orderFrontRegardless();
    });
    if let Err(error) = result {
        tracing::warn!(%error, "pill not shown");
    }
}

#[cfg(target_os = "macos")]
fn hide(window: &WebviewWindow) {
    if let Err(error) = window.hide() {
        tracing::warn!(%error, "pill not hidden");
    }
}

#[cfg(windows)]
fn show_without_focus(window: &WebviewWindow) {
    show_window(
        window,
        windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE,
    );
}

#[cfg(windows)]
fn hide(window: &WebviewWindow) {
    show_window(window, windows::Win32::UI::WindowsAndMessaging::SW_HIDE);
}

/// 창을 만든 스레드(메인)에서 `ShowWindow` 를 부른다.
#[cfg(windows)]
fn show_window(
    window: &WebviewWindow,
    command: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD,
) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::ShowWindow;
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    // HWND 는 Send 가 아니라 주소로 넘긴다. 창은 앱이 끝날 때까지 살아 있다.
    let address = hwnd.0 as isize;
    let result = window.run_on_main_thread(move || {
        // SAFETY: tao 가 만든 창 핸들이다. 반환값은 「전에 보였는가」라 오류가 아니다.
        let _ = unsafe { ShowWindow(HWND(address as *mut core::ffi::c_void), command) };
    });
    if let Err(error) = result {
        tracing::warn!(%error, "pill visibility not changed");
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn show_without_focus(window: &WebviewWindow) {
    if let Err(error) = window.show() {
        tracing::warn!(%error, "pill not shown");
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn hide(window: &WebviewWindow) {
    if let Err(error) = window.hide() {
        tracing::warn!(%error, "pill not hidden");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pill_sits_at_the_bottom_center_of_the_work_area() {
        let area = Rect {
            x: 0.0,
            y: 50.0,
            width: 2000.0,
            height: 1000.0,
        };
        let (x, y) = bottom_center(area, 2.0);
        assert_eq!(x, (2000.0 - WIDTH * 2.0) / 2.0);
        assert_eq!(y, 50.0 + 1000.0 - HEIGHT * 2.0 - BOTTOM_MARGIN * 2.0);
    }

    #[test]
    fn second_monitor_offsets_are_kept() {
        let area = Rect {
            x: -1440.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        };
        let (x, _) = bottom_center(area, 1.0);
        assert_eq!(x, -1440.0 + (1440.0 - WIDTH) / 2.0);
    }

    #[test]
    fn tiny_work_area_keeps_the_pill_on_screen() {
        let area = Rect {
            x: 0.0,
            y: 100.0,
            width: 300.0,
            height: 60.0,
        };
        let (_, y) = bottom_center(area, 1.0);
        assert_eq!(y, 100.0);
    }
}
