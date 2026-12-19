//! 트레이(onboarding.md 「준비 상태와 다시 실행」): 맨 위에 준비 상태, 그 아래 설정 창 열기와 종료.
//!
//! 내용 디버그 모드가 켜져 있는 동안(logging.md 「내용 디버그 모드」) 트레이 아이콘에 빨간 점을 붙이고, 메뉴 맨 위에
//! 그 항목을 넣고, 풍선 도움말과 macOS 메뉴 막대의 아이콘 옆 글자로도 알린다. 끝 시각이 지나면 넷 다 걷는다.
//!
//! Secure Input 이 일반 조합 단축키를 막는 동안에는 준비 상태 바로 아래에 경고 한 줄이 생긴다(`secure_input`).
//! 메뉴 맨 위 차례는 [내용 디버그] → 준비 상태 → [Secure Input 경고]다([`warning_index`]).

use std::sync::Mutex;

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Wry};

use crate::content_debug::{ContentDebugStatus, badge_rgba, tray_text};
use crate::events::route;
use crate::readiness::{Readiness, tray_label};
use crate::shell::{lock, windows};
use crate::ui_language::{Lang, Text};

const STATUS: &str = "readiness";
const WARNING: &str = "secure_input";
const OPEN: &str = "open";
const HISTORY: &str = "history";
const QUIT: &str = "quit";
const CONTENT_DEBUG: &str = "content_debug";

const TOOLTIP: &str = "Talkloft";

/// 메뉴 막대에 그릴 마크(검정과 투명만). 밝은 막대와 어두운 막대의 색은 macOS 가 바꾼다.
#[cfg(target_os = "macos")]
const MENU_BAR_MARK: Image<'_> = tauri::include_image!("icons/tray-template.png");

/// 평소 아이콘이 템플릿 이미지인가. 점을 붙인 아이콘은 늘 아니다([`tray_icons`]).
const NORMAL_IS_TEMPLATE: bool = cfg!(target_os = "macos");

/// 평소 아이콘과, 내용 디버그 모드의 빨간 점을 붙인 아이콘. 점은 macOS 에서도 마크가 아니라 앱 아이콘에 붙인다 —
/// 템플릿 이미지는 색을 버리므로 거기 붙이면 빨간 점이 막대 글자색이 되어 마크와 구별되지 않는다.
fn tray_icons(app_icon: &Image<'_>) -> (Image<'static>, Image<'static>) {
    let (width, height) = (app_icon.width(), app_icon.height());
    let badged = Image::new_owned(badge_rgba(app_icon.rgba(), width, height), width, height);
    #[cfg(target_os = "macos")]
    let normal = MENU_BAR_MARK;
    #[cfg(not(target_os = "macos"))]
    let normal = app_icon.clone().to_owned();
    (normal, badged)
}

pub struct Tray {
    status: MenuItem<Wry>,
    menu: Menu<Wry>,
    icon: TrayIcon<Wry>,
    content_debug: MenuItem<Wry>,
    /// 글자가 화면 언어만 따르는 항목(설정 열기·기록·종료). 언어가 바뀌면 [`Tray::relabel`] 이 다시 쓴다.
    open: MenuItem<Wry>,
    history: MenuItem<Wry>,
    quit: MenuItem<Wry>,
    /// 평소 아이콘과 점을 붙인 아이콘. 앱 아이콘이 없으면 둘 다 `None`(점을 붙이지 않는다).
    icons: Option<(Image<'static>, Image<'static>)>,
    /// 메뉴 맨 위 줄들을 넣고 빼는 일은 이 잠금 안에서 한다(경고 줄 자리가 내용 디버그 줄에 달려 있다).
    content_debug_state: Mutex<MarkState>,
    /// 누를 수 없는 Secure Input 경고 줄. 보일 때만 메뉴에 들어 있다.
    warning: MenuItem<Wry>,
    shown_warning: Mutex<Option<String>>,
}

/// Secure Input 경고 줄을 넣을 자리: 준비 상태 바로 아래. 준비 상태 위에 내용 디버그 줄이 있으면 한 칸 밀린다.
fn warning_index(content_debug_in_menu: bool) -> usize {
    usize::from(content_debug_in_menu) + 1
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
        let lang = crate::ui_language::current();
        let item =
            |id: &str, text: Text| MenuItem::with_id(app, id, text.get(lang), true, None::<&str>);
        let status = item(STATUS, Text::TrayChecking)?;
        let content_debug = item(CONTENT_DEBUG, Text::ContentDebugOn)?;
        let warning = MenuItem::with_id(app, WARNING, "", false, None::<&str>)?;
        let open = item(OPEN, Text::TrayOpen)?;
        let history = item(HISTORY, Text::TrayHistory)?;
        let quit = item(QUIT, Text::TrayQuit)?;
        let menu = Menu::with_items(
            app,
            &[
                &status,
                &PredefinedMenuItem::separator(app)?,
                &open,
                &history,
                &PredefinedMenuItem::separator(app)?,
                &quit,
            ],
        )?;
        let mut builder = TrayIconBuilder::with_id("main")
            .tooltip(TOOLTIP)
            .menu(&menu)
            .show_menu_on_left_click(true)
            .on_menu_event(move |app, event| match event.id().as_ref() {
                STATUS => windows::open_main(app, &first_todo()),
                QUIT => app.exit(0),
                id => {
                    if let Some(route) = menu_route(id) {
                        windows::open_main(app, route);
                    }
                }
            });
        let icons = app.default_window_icon().map(tray_icons);
        if let Some((normal, _)) = &icons {
            builder = builder
                .icon(normal.clone())
                .icon_as_template(NORMAL_IS_TEMPLATE);
        }
        let icon = builder.build(app)?;
        Ok(Self {
            status,
            menu,
            icon,
            content_debug,
            open,
            history,
            quit,
            icons,
            content_debug_state: Mutex::new(MarkState::default()),
            warning,
            shown_warning: Mutex::new(None),
        })
    }

    pub fn update(&self, readiness: &Readiness) {
        let lang = crate::ui_language::current();
        if let Err(error) = self.status.set_text(tray_label(readiness, lang)) {
            tracing::warn!(%error, "tray status not updated");
        }
    }

    /// 화면 언어가 바뀐 뒤 고정 항목과 맨 위 준비 상태를 새 언어로 다시 쓴다(D-70: 다시 시작하지 않는다). 내용 디버그
    /// 항목과 Secure Input 경고는 글자가 바뀌므로 다음 반영([`Tray::set_content_debug`]·[`Tray::set_warning`])이 다시 쓴다.
    pub fn relabel(&self, lang: Lang, readiness: Option<&Readiness>) {
        let rows = [
            (&self.open, Text::TrayOpen),
            (&self.history, Text::TrayHistory),
            (&self.quit, Text::TrayQuit),
        ];
        for (item, text) in rows {
            if let Err(error) = item.set_text(text.get(lang)) {
                tracing::warn!(%error, "tray item not relabeled");
            }
        }
        let status = match readiness {
            Some(readiness) => tray_label(readiness, lang),
            None => Text::TrayChecking.get(lang).to_owned(),
        };
        if let Err(error) = self.status.set_text(status) {
            tracing::warn!(%error, "tray status not relabeled");
        }
    }

    /// 내용 디버그 모드 표시를 지금 상태에 맞춘다. 1초마다 불러도 되고, 이미 반영했으면 아무것도 하지 않는다.
    /// 한 단계가 실패하면 반영하지 않은 것으로 남겨 다음 호출이 다시 시도한다(메뉴 항목은 실제로 넣고 뺀 대로 센다).
    pub fn set_content_debug(&self, status: &ContentDebugStatus) {
        let text = tray_text(status, crate::ui_language::current());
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
            let (icon, is_template) = if text.is_some() {
                (badged, false)
            } else {
                (normal, NORMAL_IS_TEMPLATE)
            };
            self.icon
                .set_icon_with_as_template(Some(icon.clone()), is_template)?;
        }
        self.icon.set_tooltip(Some(match text {
            Some(text) => format!("{TOOLTIP} — {text}"),
            None => TOOLTIP.to_owned(),
        }))?;
        self.icon.set_title(
            text.is_some()
                .then(|| Text::ContentDebugTitle.get(crate::ui_language::current())),
        )
    }

    /// Secure Input 경고 줄을 보이거나 내린다. 같은 문구면 아무것도 하지 않는다.
    pub fn set_warning(&self, warning: Option<String>) {
        // 내용 디버그 줄을 넣고 빼는 것과 겹치지 않게 같은 잠금을 먼저 잡는다(자리 계산이 그 줄에 달려 있다).
        let layout = lock(&self.content_debug_state);
        let mut shown = lock(&self.shown_warning);
        if *shown == warning {
            return;
        }
        let result = match (&*shown, &warning) {
            (None, Some(text)) => self.warning.set_text(text).and_then(|()| {
                self.menu
                    .insert(&self.warning, warning_index(layout.in_menu))
            }),
            (Some(_), Some(text)) => self.warning.set_text(text),
            (Some(_), None) => self.menu.remove(&self.warning),
            (None, None) => Ok(()),
        };
        match result {
            Ok(()) => *shown = warning,
            Err(error) => tracing::warn!(%error, "tray warning not updated"),
        }
    }
}

/// 설정 창의 정해진 화면을 여는 메뉴 항목과 그 경로. 준비 상태(첫 할 일로 감)와 종료는 여기 없다.
fn menu_route(id: &str) -> Option<&'static str> {
    match id {
        // 내용 디버그 상태와 끄는 방법은 「문제 해결」에 있다.
        CONTENT_DEBUG => Some(route::TROUBLESHOOT),
        OPEN => Some(route::HOME),
        HISTORY => Some(route::HISTORY),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_badge_keeps_its_color_next_to_the_normal_icon() {
        let app_icon = tauri::include_image!("icons/32x32.png");
        let (normal, badged) = tray_icons(&app_icon);
        let reddish = |image: &Image<'_>| {
            image
                .rgba()
                .chunks(4)
                .filter(|p| p[3] == 255 && p[0] > 200 && p[1] < 100 && p[2] < 100)
                .count()
        };
        assert_eq!(reddish(&normal), 0);
        assert!(reddish(&badged) > 50);
    }

    /// 템플릿 이미지는 알파만 쓴다. 색이 들어 있으면 잘못된 원본에서 만든 것이다.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_menu_bar_mark_is_black_and_clear_only() {
        let mark = MENU_BAR_MARK;
        assert_eq!((mark.width(), mark.height()), (36, 36));
        let pixels = || mark.rgba().chunks(4);
        assert!(pixels().all(|p| p[..3] == [0, 0, 0]));
        assert!(pixels().any(|p| p[3] == 255));
        assert!(pixels().any(|p| p[3] == 0));
    }

    #[test]
    fn content_debug_menu_opens_troubleshooting() {
        assert_eq!(menu_route(CONTENT_DEBUG), Some(route::TROUBLESHOOT));
        assert_eq!(menu_route(OPEN), Some(route::HOME));
        assert_eq!(menu_route(HISTORY), Some(route::HISTORY));
        assert_eq!(menu_route(STATUS), None);
        assert_eq!(menu_route(QUIT), None);
    }

    /// 메뉴 맨 위를 이름 목록으로 흉내 내고, `Tray` 와 같은 자리에 넣고 뺀다.
    #[derive(Default)]
    struct Top {
        rows: Vec<&'static str>,
    }

    impl Top {
        fn new() -> Self {
            Self {
                rows: vec!["status"],
            }
        }
        fn has(&self, row: &str) -> bool {
            self.rows.contains(&row)
        }
        fn content_debug(&mut self, on: bool) {
            // `apply_content_debug`: 늘 맨 위(0)에 넣는다.
            match (on, self.has("content_debug")) {
                (true, false) => self.rows.insert(0, "content_debug"),
                (false, true) => self.rows.retain(|r| *r != "content_debug"),
                _ => {}
            }
        }
        fn warning(&mut self, on: bool) {
            match (on, self.has("warning")) {
                (true, false) => self
                    .rows
                    .insert(warning_index(self.has("content_debug")), "warning"),
                (false, true) => self.rows.retain(|r| *r != "warning"),
                _ => {}
            }
        }
    }

    #[test]
    fn both_top_rows_live_together_in_order() {
        // 내용 디버그가 먼저 켜진 뒤 Secure Input 경고.
        let mut top = Top::new();
        top.content_debug(true);
        top.warning(true);
        assert_eq!(top.rows, ["content_debug", "status", "warning"]);
        top.content_debug(false);
        assert_eq!(top.rows, ["status", "warning"]);
        top.warning(false);
        assert_eq!(top.rows, ["status"]);

        // 반대 차례.
        let mut top = Top::new();
        top.warning(true);
        top.content_debug(true);
        assert_eq!(top.rows, ["content_debug", "status", "warning"]);
        top.warning(false);
        assert_eq!(top.rows, ["content_debug", "status"]);
    }
}
