//! 녹음 알약 창(floating-ui.md 「상태와 화면」·「포커스 처리」·「위치」).
//!
//! 클릭: 녹음 중에만 받는다([`PillState::accepts_clicks`], 「미리보기」·「완료」 단추). 나머지 상태에서는 아래 앱으로
//! 통과시킨다([`Pill::apply_clicks`]).
//!
//! 포커스를 빼앗지 않는다: 띄워도 눌러도 쓰던 앱이 활성 앱이고 그 커서가 그대로여야 한다(규칙 7).
//! - macOS 는 tao 가 만든 창을 키·메인 윈도가 될 수 없고 눌러도 앱을 활성화하지 않는 패널로 바꾼다
//!   ([`super::nonactivating`], `TalkloftPillPanel`). 일반 창은 키 윈도가 될 수 없어도 누르면 앱이 활성화된다.
//!   비활성 창의 첫 클릭은 원래 창을 앞으로 부르는 데 쓰이므로 `accept_first_mouse` 로 바로 단추에 가게 한다.
//! - Windows 는 창을 `focusable(false)`(`WS_EX_NOACTIVATE`)로 만든다.
//! - 띄울 때는 Tauri `show()` 를 쓰지 않고 OS 호출로 활성화 없이 띄운다 — macOS 는 `orderFrontRegardless`, Windows 는
//!   `ShowWindow(SW_SHOWNOACTIVATE)`.
//!
//! ⚠ Windows 에서 `window.show()` 를 쓰면 안 된다: tao 0.37 은 창을 만든 직후에만 `SW_SHOWNOACTIVATE` 를 쓰고 그 뒤로는
//! `SW_SHOW`(활성화하고 보인다)다(`window_state.rs` `apply_diff`). 알약이 활성화되면 붙여넣기 직전 다시 읽은 포커스가
//! 알약이 되어 모든 받아쓰기가 클립보드에만 남는다(규칙 7). 그리고 OS 호출로 띄운 창은 tao 가 숨긴 줄로 알고 있어
//! `window.hide()` 가 아무것도 하지 않으므로(바뀐 플래그가 없으면 건너뛴다) 숨김도 같은 OS 호출로 한다.
//!
//! 다른 앱의 전체 화면 Space: macOS 는 패널로 바꿀 때 `collectionBehavior` 에 `FullScreenAuxiliary` 를 더하고 창 레벨을
//! 올린다([`super::nonactivating::convert`]). Tauri `visible_on_all_workspaces` 는 `CanJoinAllSpaces` 만 켠다(tao 0.37
//! `set_visible_on_all_workspaces`). 적용된 값은 info 로그 「pill collection behavior」로 남긴다.
//!
//! 위치: 숨김에서 보이게 될 때 한 번 캐럿(텍스트 커서)을 읽어 그 아래(넘치면 위)에 놓고, 숨길 때까지 그 자리에 둔다.
//! 캐럿을 못 읽거나 [`CARET_BUDGET`] 안에 못 읽으면 대체 위치인 「활성 화면(마우스 커서가 있는 화면) 아래쪽 가운데」.
//! 캐럿 읽기는 마이크를 켠 뒤라 녹음 시작을 늦추지 않고, 알약이 뜨는 것만 그만큼 늦는다. 읽은 위치는 로그에 남기지
//! 않는다(구현 안내 규칙 3).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use talkloft_platform::{Caret, CaretProbe, Screen, ScreenRect, SystemCaret, place_near_caret};
use tauri::{
    AppHandle, LogicalPosition, Manager, Monitor, PhysicalPosition, Position, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder,
};
use tauri_specta::Event;

#[cfg(target_os = "macos")]
use super::nonactivating;
use crate::events::{Notice, PillState};

pub const LABEL: &str = "pill";
/// 논리 픽셀. 알약 화면(`ui/src/styles.css` 「녹음 알약」)이 창을 가득 채우므로 둘을 함께 고친다. 높이는 두 줄(프로필·음량·
/// 시간, 그리고 조각 텍스트)이 들어가는 만큼이다.
const WIDTH: f64 = 440.0;
const HEIGHT: f64 = 60.0;
/// 화면 아래 끝에서 띄울 거리(논리 픽셀).
const BOTTOM_MARGIN: f64 = 72.0;
/// 캐럿 아래(또는 위)로 띄울 거리(논리 픽셀).
const CARET_GAP: f64 = 8.0;
/// 캐럿 읽기 전체 상한. 그 안에 못 읽으면 대체 위치로 띄운다. 알약이 뜨는 것이 이만큼까지 늦을 수 있다 — 길게
/// 잡으면 녹음이 시작된 줄 모르고, 짧게 잡으면 느린 앱에서 늘 대체 위치가 된다. macOS 는 요청마다 0.1초 상한이 따로
/// 있다(`talkloft_platform::caret` macOS 구현).
pub(super) const CARET_BUDGET: Duration = Duration::from_millis(150);
/// 캐럿 좌표의 단위. macOS 접근성 좌표는 전역 포인트, Windows 는 물리 픽셀이다(`talkloft_platform::ScreenRect`).
const CARET_IN_POINTS: bool = cfg!(target_os = "macos");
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

/// 이 상태를 보고 바꾸는 쪽은 둘이다 — `set`, 그리고 메인 스레드에서 도는 위치 잡기 마무리.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Showing {
    Hidden,
    /// 캐럿을 읽는 중. 값은 그 위치 잡기를 시작한 `set` 의 세대 — 그 사이 숨겼다 다시 띄우면 옛 위치 잡기는 버린다.
    Placing(u64),
    Shown,
}

/// `set` 이 상태를 바꾼 뒤 창에 할 일.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// 메인 스레드에서 [`Showing::still_hidden`] 이면 숨긴다.
    Hide,
    /// 캐럿을 읽어 위치를 잡고, 메인 스레드에서 [`Showing::finish_placing`] 이면 띄운다.
    Place,
    /// 이미 떠 있거나 위치 잡기가 끝나면 뜬다. 자리는 숨길 때까지 그대로 둔다.
    Keep,
}

/// 전이는 창 없이 시험하려고 여기 모았다. 창을 다루는 쪽은 `Pill::set` 과 `Pill::place_and_show` 다.
impl Showing {
    /// `set` 이 받은 상태(`visible`)로 다음 상태와 할 일을 정한다. `generation` 은 그 `set` 의 세대.
    fn on_set(self, visible: bool, generation: u64) -> (Showing, Step) {
        match (self, visible) {
            (_, false) => (Showing::Hidden, Step::Hide),
            (Showing::Hidden, true) => (Showing::Placing(generation), Step::Place),
            (kept, true) => (kept, Step::Keep),
        }
    }

    /// 위치 잡기 마무리(메인 스레드). `token` 의 위치 잡기가 아직 유효하면 `Shown` 으로 바꾸고 `true` — 그때만 띄운다.
    /// 그 사이 숨겼거나(`Hidden`), 숨겼다 다시 띄워 새 위치 잡기가 시작됐으면(`Placing(다른 세대)`) 버린다.
    fn finish_placing(&mut self, token: u64) -> bool {
        if *self != Showing::Placing(token) {
            return false;
        }
        *self = Showing::Shown;
        true
    }

    /// 숨기기 마무리(메인 스레드). 그 사이 새 녹음이 시작됐으면(`Placing`·`Shown`) 숨기지 않는다.
    fn still_hidden(self) -> bool {
        self == Showing::Hidden
    }
}

pub struct Pill {
    app: AppHandle,
    /// 알림 자동 닫기가 그 사이 바뀐 상태를 닫지 않게 센다.
    generation: AtomicU64,
    last: Mutex<PillState>,
    /// 지금 알림이 닫히면 이어 보일 알림들([`Pill::set_sequence`]). 다른 상태가 오면 비운다.
    ///
    /// 상태를 바꾸는 쪽(`set`, `set_sequence`, 알림 닫기 타이머)은 모두 이 잠금을 쥔 채 [`Pill::show`] 를 부른다. 타이머가
    /// 세대를 확인한 뒤 숨기기 전에 새 녹음이 끼어들면, 새 녹음 알약을 숨겨 버리기 때문이다.
    queued: Mutex<VecDeque<PillState>>,
    showing: Mutex<Showing>,
    caret: Arc<dyn CaretProbe + Send + Sync>,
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
            .accept_first_mouse(true)
            .visible(false)
            .build()?;
        window.set_ignore_cursor_events(true)?;
        make_pill_panel(&window);
        Ok(Arc::new(Self {
            app: app.clone(),
            generation: AtomicU64::new(0),
            last: Mutex::new(PillState::Hidden),
            queued: Mutex::new(VecDeque::new()),
            showing: Mutex::new(Showing::Hidden),
            caret: Arc::new(SystemCaret),
        }))
    }

    pub fn set(self: &Arc<Self>, state: PillState) {
        let mut queued = self.queued.lock().unwrap_or_else(PoisonError::into_inner);
        queued.clear();
        self.show(state);
    }

    /// 알림을 차례로 보인다. 앞 알림이 제 시간만큼 보인 뒤 다음으로 바꾸고, 마지막이 닫히면 숨긴다. 그 사이 [`Pill::set`]
    /// (새 녹음 등)이 오면 남은 것은 버린다.
    pub fn set_sequence(self: &Arc<Self>, states: Vec<PillState>) {
        let mut states: VecDeque<PillState> = states.into();
        let Some(first) = states.pop_front() else {
            return;
        };
        let mut queued = self.queued.lock().unwrap_or_else(PoisonError::into_inner);
        *queued = states;
        self.show(first);
    }

    /// `queued` 를 쥔 채 부른다(그 필드의 ⚠).
    fn show(self: &Arc<Self>, state: PillState) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = state.clone();
        if let Err(error) = state.clone().emit_to(&self.app, LABEL) {
            tracing::warn!(%error, "pill state not delivered");
        }
        let Some(window) = self.app.get_webview_window(LABEL) else {
            return;
        };
        self.apply_clicks(&window);
        let visible = !matches!(state, PillState::Hidden);
        // 잠금 안에서는 상태만 바꾸고 창은 잠금 밖에서 다룬다(`place_and_show` 의 ⚠).
        let step = {
            let mut showing = self.showing.lock().unwrap_or_else(PoisonError::into_inner);
            let (next, step) = showing.on_set(visible, generation);
            *showing = next;
            step
        };
        match step {
            Step::Hide => {
                let this = Arc::clone(self);
                let target = window.clone();
                let result = window.run_on_main_thread(move || {
                    let showing = this.showing.lock().unwrap_or_else(PoisonError::into_inner);
                    if showing.still_hidden() {
                        hide(&target);
                    }
                });
                if let Err(error) = result {
                    tracing::warn!(%error, "pill not hidden");
                }
            }
            Step::Place => {
                let this = Arc::clone(self);
                tauri::async_runtime::spawn(async move {
                    this.place_and_show(window, generation).await;
                });
            }
            Step::Keep => {}
        }
        if let PillState::Notice { notice, .. } = &state {
            let shown_for = match notice {
                Notice::NotReady { .. } => NOT_READY_FOR,
                _ => NOTICE_FOR,
            };
            let this = Arc::clone(self);
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(shown_for).await;
                let mut queued = this.queued.lock().unwrap_or_else(PoisonError::into_inner);
                if this.generation.load(Ordering::SeqCst) == generation {
                    let next = queued.pop_front().unwrap_or(PillState::Hidden);
                    this.show(next);
                }
            });
        }
    }

    /// 지금 상태대로 클릭을 받거나 아래 앱으로 통과시킨다.
    ///
    /// ⚠ 상태는 메인 스레드에서 다시 읽는다. 메인 스레드에서 부른 것은 바로 돌고 다른 스레드에서 부른 것은 줄을 서므로,
    /// 부를 때의 상태를 넘기면 앞서 부른 것이 나중에 돌아 처리 중인 알약이 클릭을 계속 가로챌 수 있다.
    fn apply_clicks(self: &Arc<Self>, window: &WebviewWindow) {
        let this = Arc::clone(self);
        let target = window.clone();
        let result = window.run_on_main_thread(move || {
            let accepts = this.current().accepts_clicks();
            set_click_through(&target, !accepts);
        });
        if let Err(error) = result {
            tracing::warn!(%error, "pill clicks not changed");
        }
    }

    /// 캐럿을 읽어 위치를 정하고 띄운다.
    ///
    /// ⚠ 띄우기는 메인 스레드에서 `showing` 을 다시 보고 한다. 그 사이 `set(Hidden)` 이 왔는데 띄우면 숨김 상태인데
    /// 알약이 남는다. 잠금을 쥔 채 다른 스레드에서 창을 다루면 안 된다 — `ns_window()`·`hwnd()` 같은 조회는 메인
    /// 스레드 응답을 기다리므로, 메인 스레드가 `set` 에서 같은 잠금을 기다리면 서로 멈춘다.
    async fn place_and_show(self: Arc<Self>, window: WebviewWindow, token: u64) {
        let caret = caret_within(Arc::clone(&self.caret), CARET_BUDGET).await;
        // 모니터 조회는 메인 스레드를 기다리므로 마무리 밖에서 한다.
        let position = caret
            .and_then(|caret| near_caret(&self.app, &caret, WIDTH, HEIGHT))
            .or_else(|| fallback(&self.app));
        let this = Arc::clone(&self);
        let target = window.clone();
        let result = window.run_on_main_thread(move || {
            let mut showing = this.showing.lock().unwrap_or_else(PoisonError::into_inner);
            if !showing.finish_placing(token) {
                return;
            }
            if let Some(position) = position {
                move_now(&target, position);
            }
            show_without_focus(&target);
        });
        if let Err(error) = result {
            tracing::warn!(%error, "pill not shown");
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

/// `budget` 안에 읽은 캐럿. 넘으면 기다리지 않고 `None` — 읽는 스레드는 OS 요청 상한까지 혼자 돌다 끝난다.
pub(super) async fn caret_within(
    probe: Arc<dyn CaretProbe + Send + Sync>,
    budget: Duration,
) -> Option<Caret> {
    let read = tokio::task::spawn_blocking(move || probe.caret());
    tokio::time::timeout(budget, read).await.ok()?.ok()?
}

/// 캐럿 아래(넘치면 위)에 `width`×`height`(논리 픽셀) 창을 놓을 자리. 미리보기 패널도 쓴다.
pub(super) fn near_caret(
    app: &AppHandle,
    caret: &Caret,
    width: f64,
    height: f64,
) -> Option<Position> {
    let screens: Vec<Screen> = app
        .available_monitors()
        .ok()?
        .iter()
        .map(|m| monitor_screen(m, CARET_IN_POINTS))
        .collect();
    let (x, y) = place_near_caret(caret, &screens, width, height, CARET_GAP)?;
    Some(if CARET_IN_POINTS {
        LogicalPosition::new(x, y).into()
    } else {
        PhysicalPosition::new(x, y).into()
    })
}

fn monitor_screen(monitor: &Monitor, in_points: bool) -> Screen {
    let (position, size, area) = (monitor.position(), monitor.size(), monitor.work_area());
    to_screen(
        Rect {
            x: f64::from(position.x),
            y: f64::from(position.y),
            width: f64::from(size.width),
            height: f64::from(size.height),
        },
        Rect {
            x: f64::from(area.position.x),
            y: f64::from(area.position.y),
            width: f64::from(area.size.width),
            height: f64::from(area.size.height),
        },
        monitor.scale_factor(),
        in_points,
    )
}

/// Tauri 모니터 값(물리 픽셀)을 캐럿과 같은 단위의 화면으로.
///
/// macOS 의 Tauri 「물리 픽셀」은 전역 포인트에 **그 모니터의** 배율을 곱한 값이라(tao `MonitorHandle::position`),
/// 모니터마다 자기 배율로 나눠야 접근성 좌표(전역 포인트)와 맞는다. 배율이 다른 모니터를 한 배율로 나누면 두 번째
/// 모니터의 원점이 어긋난다.
fn to_screen(bounds: Rect, work_area: Rect, scale: f64, in_points: bool) -> Screen {
    let k = if in_points { 1.0 / scale } else { 1.0 };
    let convert = |r: Rect| ScreenRect {
        x: r.x * k,
        y: r.y * k,
        width: r.width * k,
        height: r.height * k,
    };
    Screen {
        bounds: convert(bounds),
        work_area: convert(work_area),
        scale: if in_points { 1.0 } else { scale },
    }
}

/// 마우스 커서가 있는 화면(없으면 주 화면).
pub(super) fn active_monitor(app: &AppHandle) -> Option<Monitor> {
    app.cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten())
}

fn fallback(app: &AppHandle) -> Option<Position> {
    let monitor = active_monitor(app)?;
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
    Some(PhysicalPosition::new(x, y).into())
}

/// 메인 스레드에서 부른다. 이 호출이 끝났을 때 창이 이미 그 자리에 있어야 바로 뒤의 띄우기가 새 자리에서 뜬다.
///
/// ⚠ macOS 에서 Tauri `set_position` 을 쓰면 안 된다: tao 0.37 `set_outer_position` 은 `setFrameTopLeftPoint` 를
/// 메인 디스패치 큐에 미뤄 두고(`set_frame_top_left_point_async`) 돌아오므로, 같은 클로저의 `orderFrontRegardless` 가
/// 먼저 돌아 알약이 지난 자리에서 앞으로 나온 뒤 옮겨진다. 그래서 같은 좌표 변환(창의 지금 배율로 논리 좌표, 주
/// 화면 높이로 뒤집기 — tao `set_outer_position`·`util::window_position`)을 여기서 하고 바로 옮긴다.
#[cfg(target_os = "macos")]
pub(super) fn move_now(window: &WebviewWindow, position: Position) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSScreen, NSWindow};
    let (Some(mtm), Ok(scale), Ok(ptr)) = (
        MainThreadMarker::new(),
        window.scale_factor(),
        window.ns_window(),
    ) else {
        tracing::warn!("pill not positioned");
        return;
    };
    let Some(main_screen) = NSScreen::screens(mtm).firstObject() else {
        tracing::warn!("pill not positioned");
        return;
    };
    let logical: LogicalPosition<f64> = position.to_logical(scale);
    // SAFETY: tao 가 만든 NSWindow 다. 메인 스레드다(MainThreadMarker 를 얻었다).
    let ns_window = unsafe { &*(ptr as *const NSWindow) };
    let mut top_left = ns_window.frame().origin;
    top_left.x = logical.x;
    top_left.y = main_screen.frame().size.height - logical.y;
    ns_window.setFrameTopLeftPoint(top_left);
}

/// Windows 의 `SetWindowPos` 는 같은 스레드에서 동기라 Tauri `set_position` 으로 충분하다.
#[cfg(not(target_os = "macos"))]
pub(super) fn move_now(window: &WebviewWindow, position: Position) {
    if let Err(error) = window.set_position(position) {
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

/// 클릭을 아래 창으로 통과시키거나(`through`) 받는다. 메인 스레드에서 부른다.
#[cfg(target_os = "macos")]
fn set_click_through(window: &WebviewWindow, through: bool) {
    use objc2_app_kit::NSWindow;
    let Ok(ptr) = window.ns_window() else {
        tracing::warn!("pill clicks not changed");
        return;
    };
    // SAFETY: tao 가 만든 창이다. 메인 스레드에서 부른다(`apply_clicks`).
    let ns_window = unsafe { &*(ptr as *const NSWindow) };
    ns_window.setIgnoresMouseEvents(through);
}

/// ⚠ Tauri `set_ignore_cursor_events` 를 쓰면 안 된다: tao 0.37 은 이 창을 숨긴 줄로 알고 있어(이 모듈 머리말) 플래그가
/// 바뀔 때마다 `ShowWindow(SW_HIDE)` 로 알약을 내린다(`window_state.rs` `apply_diff`). `WS_EX_LAYERED` 는 창을 만들 때
/// tao 가 켠 그대로 둔다.
#[cfg(windows)]
fn set_click_through(window: &WebviewWindow, through: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SetWindowLongW, SetWindowPos, WS_EX_TRANSPARENT,
    };
    let Ok(hwnd) = window.hwnd() else {
        tracing::warn!("pill clicks not changed");
        return;
    };
    // tauri 의 `HWND` 는 다른 판의 windows 크레이트 타입이라 값만 옮긴다.
    let hwnd = HWND(hwnd.0);
    let transparent = WS_EX_TRANSPARENT.0 as i32;
    // SAFETY: tao 가 만든 창 핸들이고 창을 만든 스레드(메인)다.
    let now = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) };
    let next = if through {
        now | transparent
    } else {
        now & !transparent
    };
    if next == now {
        return;
    }
    // SAFETY: 위와 같다. 스타일만 바꾸고 자리·크기·순서·활성 상태는 건드리지 않는다.
    let applied = unsafe {
        SetWindowLongW(hwnd, GWL_EXSTYLE, next);
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
    };
    if let Err(error) = applied {
        tracing::warn!(%error, "pill clicks not changed");
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn set_click_through(window: &WebviewWindow, through: bool) {
    if let Err(error) = window.set_ignore_cursor_events(through) {
        tracing::warn!(%error, "pill clicks not changed");
    }
}

/// 키·메인 윈도가 될 수 없는 `NSPanel` 하위 클래스. 키 입력과 입력기는 다루지 않는다.
#[cfg(target_os = "macos")]
fn panel_class() -> &'static objc2::runtime::AnyClass {
    use std::sync::OnceLock;
    static CLASS: OnceLock<&'static objc2::runtime::AnyClass> = OnceLock::new();
    CLASS.get_or_init(|| nonactivating::panel_class(c"TalkloftPillPanel", false, |_| {}))
}

/// 창을 활성화되지 않는 패널로 바꾼다. 창을 만든 직후 한 번 부른다.
#[cfg(target_os = "macos")]
fn make_pill_panel(window: &WebviewWindow) {
    use objc2_app_kit::NSWindow;
    let Ok(ptr) = window.ns_window() else {
        tracing::warn!("pill collection behavior not set");
        return;
    };
    // 포인터는 Send 가 아니라 주소로 넘긴다. 창은 앱이 끝날 때까지 살아 있다.
    let address = ptr as usize;
    let result = window.run_on_main_thread(move || {
        // SAFETY: tao 가 만든 `TaoWindow`(ivar `focusable` 을 가진 `NSWindow` 하위 클래스)다. 메인 스레드다.
        let ns_window = unsafe { &*(address as *const NSWindow) };
        // SAFETY: 위와 같고, 클래스는 `nonactivating::panel_class` 로 만들었다.
        let converted = unsafe { nonactivating::convert(ns_window, panel_class()) };
        // 수동 확인용: 다시 읽은 값. `collection_behavior` 에 0x1(CanJoinAllSpaces)과 0x100(FullScreenAuxiliary)이 켜져
        // 있고 레벨이 1000 이어야 한다. `prevents_activation` 이 `Some(true)` 가 아니면 알약을 누를 때 앱이 활성화된다.
        tracing::info!(
            style_mask = %format_args!("{:#x}", ns_window.styleMask().0),
            collection_behavior = %format_args!("{:#x}", ns_window.collectionBehavior().0),
            window_level = ns_window.level(),
            animation_behavior = ns_window.animationBehavior().0,
            prevents_activation_set = converted.prevents_activation_set,
            prevents_activation = ?converted.prevents_activation,
            "pill collection behavior"
        );
    });
    if let Err(error) = result {
        tracing::warn!(%error, "pill collection behavior not set");
    }
}

#[cfg(not(target_os = "macos"))]
fn make_pill_panel(_window: &WebviewWindow) {}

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

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn macos_monitors_are_converted_to_points_with_their_own_scale() {
        // 주 화면 1440×900 포인트 배율 2, 오른쪽에 1920×1080 포인트 배율 1. Tauri 는 각자 자기 배율을 곱해 준다.
        let main = to_screen(
            rect(0.0, 0.0, 2880.0, 1800.0),
            rect(0.0, 50.0, 2880.0, 1750.0),
            2.0,
            true,
        );
        let right = to_screen(
            rect(1440.0, 0.0, 1920.0, 1080.0),
            rect(1440.0, 25.0, 1920.0, 1055.0),
            1.0,
            true,
        );
        assert_eq!(
            main.bounds,
            ScreenRect {
                x: 0.0,
                y: 0.0,
                width: 1440.0,
                height: 900.0
            }
        );
        assert_eq!(main.work_area.y, 25.0);
        assert_eq!(main.scale, 1.0);
        // 두 화면이 포인트 공간에서 맞붙는다.
        assert_eq!(right.bounds.x, main.bounds.x + main.bounds.width);
        assert_eq!(right.scale, 1.0);
    }

    #[test]
    fn windows_monitors_stay_in_physical_pixels_with_their_scale() {
        let screen = to_screen(
            rect(-2560.0, 0.0, 2560.0, 1440.0),
            rect(-2560.0, 0.0, 2560.0, 1380.0),
            1.5,
            false,
        );
        assert_eq!(
            screen.bounds,
            ScreenRect {
                x: -2560.0,
                y: 0.0,
                width: 2560.0,
                height: 1440.0
            }
        );
        assert_eq!(screen.scale, 1.5);
    }

    #[test]
    fn showing_a_hidden_pill_starts_a_placement_of_that_generation() {
        assert_eq!(
            Showing::Hidden.on_set(true, 4),
            (Showing::Placing(4), Step::Place)
        );
    }

    #[test]
    fn later_visible_states_keep_the_pill_where_it_is() {
        // 녹음 → 정리 중 → 알림은 같은 자리. 위치 잡기를 다시 시작하지 않는다.
        assert_eq!(Showing::Shown.on_set(true, 9), (Showing::Shown, Step::Keep));
        assert_eq!(
            Showing::Placing(3).on_set(true, 9),
            (Showing::Placing(3), Step::Keep)
        );
    }

    #[test]
    fn hiding_always_hides() {
        for from in [Showing::Hidden, Showing::Placing(1), Showing::Shown] {
            assert_eq!(from.on_set(false, 9), (Showing::Hidden, Step::Hide));
        }
    }

    #[test]
    fn only_the_current_placement_shows_the_pill() {
        let mut showing = Showing::Placing(2);
        assert!(!showing.finish_placing(1));
        assert_eq!(showing, Showing::Placing(2));
        assert!(showing.finish_placing(2));
        assert_eq!(showing, Showing::Shown);
        // 숨긴 뒤 늦게 끝난 위치 잡기는 띄우지 않는다.
        let mut hidden = Showing::Hidden;
        assert!(!hidden.finish_placing(2));
        assert_eq!(hidden, Showing::Hidden);
    }

    #[test]
    fn hide_is_skipped_once_a_new_pill_is_on_its_way() {
        assert!(Showing::Hidden.still_hidden());
        assert!(!Showing::Placing(3).still_hidden());
        assert!(!Showing::Shown.still_hidden());
    }

    /// 녹음 → 숨김 → 바로 다음 녹음. 메인 스레드 마무리들이 늦게, 순서가 섞여 도착한다.
    #[test]
    fn hide_and_reshow_race_ends_with_the_new_pill_shown() {
        let mut showing = Showing::Hidden;
        let (next, _) = showing.on_set(true, 1);
        showing = next;
        let (next, _) = showing.on_set(false, 2);
        showing = next;
        let (next, step) = showing.on_set(true, 3);
        showing = next;
        assert_eq!(step, Step::Place);
        // 세대 1 의 위치 잡기가 늦게 끝남 → 버림.
        assert!(!showing.finish_placing(1));
        // 세대 2 의 숨기기가 늦게 돎 → 새 알약을 숨기지 않음.
        assert!(!showing.still_hidden());
        // 세대 3 의 위치 잡기 → 띄움.
        assert!(showing.finish_placing(3));
        assert_eq!(showing, Showing::Shown);
    }

    struct SlowCaret(Duration);

    impl CaretProbe for SlowCaret {
        fn caret(&self) -> Option<Caret> {
            std::thread::sleep(self.0);
            Caret::new(ScreenRect {
                x: 10.0,
                y: 10.0,
                width: 0.0,
                height: 20.0,
            })
        }
    }

    #[tokio::test]
    async fn caret_read_is_abandoned_after_the_budget() {
        let started = std::time::Instant::now();
        let caret = caret_within(
            Arc::new(SlowCaret(Duration::from_secs(2))),
            Duration::from_millis(50),
        )
        .await;
        assert!(caret.is_none());
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
    }

    #[tokio::test]
    async fn caret_read_within_the_budget_is_used() {
        let caret = caret_within(Arc::new(SlowCaret(Duration::ZERO)), Duration::from_secs(5)).await;
        assert!(caret.is_some());
    }

    /// 알약은 키 윈도도 메인 윈도도 될 수 없고, 미리보기 패널의 키·입력기 훅을 갖지 않는다.
    #[cfg(target_os = "macos")]
    #[test]
    fn pill_panel_never_becomes_key_or_main() {
        use objc2::runtime::AnyClass;
        use objc2::sel;
        let class = panel_class();
        assert_eq!(class.superclass().map(AnyClass::name), Some(c"NSPanel"));
        assert!(class.instance_variable(c"focusable").is_some());
        assert!(!nonactivating::answers(class, sel!(canBecomeKeyWindow)));
        assert!(!nonactivating::answers(class, sel!(canBecomeMainWindow)));
        let methods = class.instance_methods();
        for hook in [
            sel!(sendEvent:),
            sel!(becomeKeyWindow),
            sel!(resignKeyWindow),
        ] {
            assert!(methods.iter().all(|method| method.name() != hook));
        }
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
