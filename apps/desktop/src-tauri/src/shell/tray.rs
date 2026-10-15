//! 트레이(onboarding.md 「준비 상태와 다시 실행」): 맨 위에 준비 상태, 그 아래 설정 창 열기와 종료.
//!
//! 내용 디버그 모드가 켜져 있는 동안(logging.md 「내용 디버그 모드」) 메뉴 맨 위에 그 항목을 넣고, 풍선 도움말과
//! macOS 메뉴 막대의 아이콘 옆 글자로도 알린다. 끝 시각이 지나면 셋 다 걷는다.

use std::sync::Mutex;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Wry};

use crate::content_debug::{ContentDebugStatus, tray_text};
use crate::events::route;
use crate::readiness::{Readiness, tray_label};
use crate::shell::windows;

const STATUS: &str = "readiness";
const OPEN: &str = "open";
const HISTORY: &str = "history";
const QUIT: &str = "quit";
const CONTENT_DEBUG: &str = "content_debug";

const TOOLTIP: &str = "Talkloft";
/// macOS 메뉴 막대에서 아이콘 옆에 붙는 글자. Windows 는 이 글자를 보이지 않아 풍선 도움말·메뉴 항목으로 안다.
const CONTENT_DEBUG_TITLE: &str = "내용 기록";

pub struct Tray {
    status: MenuItem<Wry>,
    menu: Menu<Wry>,
    icon: TrayIcon<Wry>,
    content_debug: MenuItem<Wry>,
    /// 메뉴에 넣어 둔 문구. `None` 이면 항목이 메뉴에 없다.
    content_debug_shown: Mutex<Option<String>>,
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
        if let Some(icon) = app.default_window_icon() {
            builder = builder.icon(icon.clone());
        }
        let icon = builder.build(app)?;
        Ok(Self {
            status,
            menu,
            icon,
            content_debug,
            content_debug_shown: Mutex::new(None),
        })
    }

    pub fn update(&self, readiness: &Readiness) {
        if let Err(error) = self.status.set_text(tray_label(readiness)) {
            tracing::warn!(%error, "tray status not updated");
        }
    }

    /// 내용 디버그 모드 표시를 지금 상태에 맞춘다. 같으면 아무것도 하지 않는다.
    pub fn set_content_debug(&self, status: &ContentDebugStatus) {
        let text = tray_text(status);
        let mut shown = crate::shell::lock(&self.content_debug_shown);
        if *shown == text {
            return;
        }
        let result = match (&*shown, &text) {
            (None, Some(text)) => self
                .content_debug
                .set_text(text)
                .and_then(|()| self.menu.insert(&self.content_debug, 0)),
            (Some(_), Some(text)) => self.content_debug.set_text(text),
            (Some(_), None) => self.menu.remove(&self.content_debug),
            (None, None) => Ok(()),
        }
        .and_then(|()| {
            let active = text.is_some();
            self.icon.set_tooltip(Some(match &text {
                Some(text) => format!("{TOOLTIP} — {text}"),
                None => TOOLTIP.to_owned(),
            }))?;
            self.icon.set_title(active.then_some(CONTENT_DEBUG_TITLE))
        });
        match result {
            Ok(()) => *shown = text,
            Err(error) => tracing::warn!(%error, "tray content debug mark not updated"),
        }
    }
}
