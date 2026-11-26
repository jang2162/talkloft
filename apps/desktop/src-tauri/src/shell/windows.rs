//! 설정 창(첫 실행 안내·기록·편집 창을 한 창의 경로로 둔다, workspace.md 「데스크톱 UI」)과 macOS 활성화 정책.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_specta::Event;

use crate::events::Navigate;

pub const MAIN: &str = "main";

/// macOS 활성화 정책. 녹음 알약이 다른 앱의 전체 화면 Space 위에 뜨려면 Accessory 여야 한다 — 애플 DTS
/// (developer.apple.com/forums/thread/826308): 「macOS doesn't layer regular foreground apps above other apps'
/// full-screen Spaces」, Electron `SetVisibleOnAllWorkspaces` 도 같은 이유로 Dock 을 숨긴다. 대가로 Dock 아이콘·앱 메뉴
/// 막대·Cmd+Tab 항목이 없다(사용자 결정 「2 + A」). 앱 메뉴는 보이지 않아도 Tauri 기본 메뉴의 Edit 항목이 설정 창
/// Cmd+C/V 의 키 등가로 남아 있다.
///
/// 두 곳에 건다. ⚠ 하나만으로는 안 된다.
/// - `Info.plist` `LSUIElement`: 실행 전에 적용돼 시작 때 Dock 아이콘이 보이지 않는다.
/// - 이 값(`run` 앞에서 `App::set_activation_policy`): tao 0.37 은 실행 직후(`applicationDidFinishLaunching`) 정책을
///   다시 적용하고 기본값이 Regular 라(`app_state.rs` `apply_activation_policy`), 이것이 없으면 `LSUIElement` 를 덮어쓴다.
#[cfg(target_os = "macos")]
pub const ACTIVATION_POLICY: tauri::ActivationPolicy = tauri::ActivationPolicy::Accessory;

/// 수동 확인용: 실제로 적용된 정책을 info 로그 한 줄로 남긴다. `setup` 안(메인 스레드)에서 로그를 연 뒤 부른다.
#[cfg(target_os = "macos")]
pub fn log_activation_policy() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApp, NSApplicationActivationPolicy as P};
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let policy = match NSApp(mtm).activationPolicy() {
        P::Regular => "regular",
        P::Accessory => "accessory",
        P::Prohibited => "prohibited",
        _ => "unknown",
    };
    tracing::info!(activation_policy = policy, "app activation policy");
}

#[cfg(not(target_os = "macos"))]
pub fn log_activation_policy() {}

/// 설정 창을 `route` 로 연다. 이미 열려 있으면 앞으로 가져와 경로만 옮긴다.
///
/// 사람이 연 창(트레이·`fix_last`)이라 포커스를 가져온다. 녹음 알약과 달리 여기서는 그것이 맞다.
pub fn open_main(app: &AppHandle, route: &str) {
    // 설정 창을 열 때 한 번 동기화한다(D-71 「언제 도는가」). 연결하지 않았으면 서버에 묻지 않는다.
    if let Some(shell) = app.try_state::<super::Shell>()
        && let Ok(services) = shell.services()
    {
        services.request_sync();
    }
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
    // 창을 새로 만들면 그 안의 연결 흐름(화면 상태)은 없다. 닫힌 창에 남은 「④ 기다림」을 풀어 타이머를 다시 켠다.
    if let Some(shell) = app.try_state::<super::Shell>()
        && let Ok(services) = shell.services()
    {
        services
            .sync_first_pending
            .store(false, std::sync::atomic::Ordering::SeqCst);
    }
    let url = WebviewUrl::App(format!("index.html#{route}").into());
    let built = WebviewWindowBuilder::new(app, MAIN, url)
        .title("Talkloft")
        .inner_size(820.0, 620.0)
        .min_inner_size(560.0, 420.0)
        .build();
    match built {
        // 새 창도 앱을 활성화한다. tao 는 만들 때 `makeKeyAndOrderFront` 만 해 앱이 활성화되지 않고, 트레이 메뉴를 눌러도
        // 앱은 활성화되지 않아(Accessory 정책) 창이 다른 앱 창 뒤에 뜰 수 있다. `set_focus` 가 `activateIgnoringOtherApps`
        // 를 부른다(tao `util::set_focus`). 다른 OS 는 D-40 의 Windows 지원 단계에서 본다.
        #[cfg(target_os = "macos")]
        Ok(window) => {
            let _ = window.set_focus();
        }
        #[cfg(not(target_os = "macos"))]
        Ok(_) => {}
        Err(error) => tracing::warn!(%error, "settings window not opened"),
    }
}

#[cfg(test)]
mod tests {
    /// `ACTIVATION_POLICY` 와 짝인 실행 전 설정. 번들러가 이 파일을 번들의 Info.plist 에 합친다.
    #[cfg(target_os = "macos")]
    #[test]
    fn info_plist_hides_the_dock_icon_before_launch() {
        let plist = include_str!("../../Info.plist");
        let compact: String = plist.split_whitespace().collect();
        assert!(compact.contains("<key>LSUIElement</key><true/>"), "{plist}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn activation_policy_keeps_the_app_out_of_the_dock() {
        assert!(matches!(
            super::ACTIVATION_POLICY,
            tauri::ActivationPolicy::Accessory
        ));
    }
}
