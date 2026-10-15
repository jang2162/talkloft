//! 트레이(onboarding.md 「준비 상태와 다시 실행」): 맨 위에 준비 상태, 그 아래 설정 창 열기와 종료.
//!
//! 내용 디버그 모드가 켜져 있는 동안(logging.md 「내용 디버그 모드」) 트레이 아이콘에 빨간 점을 붙이고, 메뉴 맨 위에
//! 그 항목을 넣고, 풍선 도움말과 macOS 메뉴 막대의 아이콘 옆 글자로도 알린다. 끝 시각이 지나면 넷 다 걷는다.

use std::sync::Mutex;

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Wry};

use crate::content_debug::{ContentDebugStatus, badge_rgba, tray_text};
use crate::events::route;
use crate::readiness::{Readiness, tray_label};
use crate::shell::windows;

const STATUS: &str = "readiness";
const OPEN: &str = "open";
const HISTORY: &str = "history";
const QUIT: &str = "quit";
const CONTENT_DEBUG: &str = "content_debug";

const TOOLTIP: &str = "Talkloft";
/// macOS 메뉴 막대에서 아이콘 옆에 붙는 글자. Windows 는 이 글자를 보이지 않아 아이콘의 점·풍선 도움말·메뉴 항목으로 안다.
const CONTENT_DEBUG_TITLE: &str = "내용 기록";

pub struct Tray {
    status: MenuItem<Wry>,
    menu: Menu<Wry>,
    icon: TrayIcon<Wry>,
    content_debug: MenuItem<Wry>,
    /// 평소 아이콘과 점을 붙인 아이콘. 앱 아이콘이 없으면 둘 다 `None`(점을 붙이지 않는다).
    icons: Option<(Image<'static>, Image<'static>)>,
    content_debug_state: Mutex<MarkState>,
}

/// 트레이에 실제로 반영된 내용 디버그 표시.
#[derive(Default)]
struct MarkState {
    /// 항목이 메뉴에 들어 있다.
    in_menu: bool,
    /// 모두 반영한 문구(`Some(None)` 은 꺼짐을 반영함). `None` 이면 아직 한 번도 다 반영하지 못했다.
    applied: Option<Option<String>>,
    /// 이 문구로 실패를 이미 경고했다. 1초마다 다시 시도하지만 같은 실패를 되풀이해 남기지 않는다.
    warned: Option<Option<String>>,
}

impl Tray {
    /// `first_todo` 는 「할 일」을 눌렀을 때 갈 경로를 지금 준비 상태로 고른다.
    pub fn create(
        app: &AppHandle,
        first_todo: impl Fn() -> String + Send + Sync + 'static,
    ) -> tauri::Result<Self> {
        let status = MenuItem::with_id(app, STATUS, "준비 상태 확인 중", true, None::<&str>)?;
        let content_debug = MenuItem::with_id(
            app,
            CONTENT_DEBUG,
            "내용 디버그 모드 켜짐",
            true,
            None::<&str>,
        )?;
        let menu = Menu::with_items(
            app,
            &[
                &status,
                &PredefinedMenuItem::separator(app)?,
                &MenuItem::with_id(app, OPEN, "설정 열기", true, None::<&str>)?,
                &MenuItem::with_id(app, HISTORY, "기록", true, None::<&str>)?,
                &PredefinedMenuItem::separator(app)?,
                &MenuItem::with_id(app, QUIT, "Talkloft 종료", true, None::<&str>)?,
            ],
        )?;
        let mut builder = TrayIconBuilder::with_id("main")
            .tooltip(TOOLTIP)
            .menu(&menu)
            .show_menu_on_left_click(true)
            .on_menu_event(move |app, event| match event.id().as_ref() {
                STATUS => windows::open_main(app, &first_todo()),
                CONTENT_DEBUG => windows::open_main(app, route::HOME),
                OPEN => windows::open_main(app, route::HOME),
                HISTORY => windows::open_main(app, route::HISTORY),
                QUIT => app.exit(0),
                _ => {}
            });
        let icons = app.default_window_icon().map(|icon| {
            let normal = icon.clone().to_owned();
            let badged = Image::new_owned(
                badge_rgba(normal.rgba(), normal.width(), normal.height()),
                normal.width(),
                normal.height(),
            );
            (normal, badged)
        });
        if let Some((normal, _)) = &icons {
            builder = builder.icon(normal.clone());
        }
        let icon = builder.build(app)?;
        Ok(Self {
            status,
            menu,
            icon,
            content_debug,
            icons,
            content_debug_state: Mutex::new(MarkState::default()),
        })
    }

    pub fn update(&self, readiness: &Readiness) {
        if let Err(error) = self.status.set_text(tray_label(readiness)) {
            tracing::warn!(%error, "tray status not updated");
        }
    }

    /// 내용 디버그 모드 표시를 지금 상태에 맞춘다. 1초마다 불러도 되고, 이미 반영했으면 아무것도 하지 않는다.
    /// 한 단계가 실패하면 반영하지 않은 것으로 남겨 다음 호출이 다시 시도한다(메뉴 항목은 실제로 넣고 뺀 대로 센다).
    pub fn set_content_debug(&self, status: &ContentDebugStatus) {
        let text = tray_text(status);
        let mut state = crate::shell::lock(&self.content_debug_state);
        if state.applied.as_ref() == Some(&text) {
            return;
        }
        match self.apply_content_debug(&mut state, text.as_deref()) {
            Ok(()) => {
                state.applied = Some(text);
                state.warned = None;
            }
            Err(error) => {
                if state.warned.as_ref() != Some(&text) {
                    tracing::warn!(%error, "tray content debug mark not updated");
                    state.warned = Some(text);
                }
            }
        }
    }

    fn apply_content_debug(&self, state: &mut MarkState, text: Option<&str>) -> tauri::Result<()> {
        match text {
            Some(text) => {
                self.content_debug.set_text(text)?;
                if !state.in_menu {
                    self.menu.insert(&self.content_debug, 0)?;
                    state.in_menu = true;
                }
            }
            None if state.in_menu => {
                self.menu.remove(&self.content_debug)?;
                state.in_menu = false;
            }
            None => {}
        }
        if let Some((normal, badged)) = &self.icons {
            let icon = if text.is_some() { badged } else { normal };
            self.icon.set_icon(Some(icon.clone()))?;
        }
        self.icon.set_tooltip(Some(match text {
            Some(text) => format!("{TOOLTIP} — {text}"),
            None => TOOLTIP.to_owned(),
        }))?;
        self.icon
            .set_title(text.is_some().then_some(CONTENT_DEBUG_TITLE))
    }
}
