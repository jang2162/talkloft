//! 설정 창(첫 실행 안내·기록·편집 창을 한 창의 경로로 둔다, workspace.md 「데스크톱 UI」).

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_specta::Event;

use crate::events::Navigate;

pub const MAIN: &str = "main";

/// 설정 창을 `route` 로 연다. 이미 열려 있으면 앞으로 가져와 경로만 옮긴다.
///
/// 사람이 연 창(트레이·`fix_last`)이라 포커스를 가져온다. 녹음 알약과 달리 여기서는 그것이 맞다.
pub fn open_main(app: &AppHandle, route: &str) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        let _ = Navigate {
            route: route.to_owned(),
        }
        .emit_to(app, MAIN);
        return;
    }
    let url = WebviewUrl::App(format!("index.html#{route}").into());
    let built = WebviewWindowBuilder::new(app, MAIN, url)
        .title("Talkloft")
        .inner_size(820.0, 620.0)
        .min_inner_size(560.0, 420.0)
        .build();
    if let Err(error) = built {
        tracing::warn!(%error, "settings window not opened");
    }
}
