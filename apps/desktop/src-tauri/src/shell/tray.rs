//! 트레이(onboarding.md 「준비 상태와 다시 실행」): 맨 위에 준비 상태, 그 아래 설정 창 열기와 종료.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Wry};

use crate::events::route;
use crate::readiness::{Readiness, tray_label};
use crate::shell::windows;

const STATUS: &str = "readiness";
const OPEN: &str = "open";
const HISTORY: &str = "history";
const QUIT: &str = "quit";

pub struct Tray {
    status: MenuItem<Wry>,
}

impl Tray {
    /// `first_todo` 는 「할 일」을 눌렀을 때 갈 경로를 지금 준비 상태로 고른다.
    pub fn create(
        app: &AppHandle,
        first_todo: impl Fn() -> String + Send + Sync + 'static,
    ) -> tauri::Result<Self> {
        let status = MenuItem::with_id(app, STATUS, "준비 상태 확인 중", true, None::<&str>)?;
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
            .tooltip("Talkloft")
            .menu(&menu)
            .show_menu_on_left_click(true)
            .on_menu_event(move |app, event| match event.id().as_ref() {
                STATUS => windows::open_main(app, &first_todo()),
                OPEN => windows::open_main(app, route::HOME),
                HISTORY => windows::open_main(app, route::HISTORY),
                QUIT => app.exit(0),
                _ => {}
            });
        if let Some(icon) = app.default_window_icon() {
            builder = builder.icon(icon.clone());
        }
        builder.build(app)?;
        Ok(Self { status })
    }

    pub fn update(&self, readiness: &Readiness) {
        if let Err(error) = self.status.set_text(tray_label(readiness)) {
            tracing::warn!(%error, "tray status not updated");
        }
    }
}
