//! 포커스 앱 감지(D-11, text-insertion.md 「포커스 앱 감지」).
//!
//! 녹음을 시작할 때 한 번 읽어 프로필을 고르고, 붙여넣기 직전에 다시 읽어 같은 앱이 아직
//! 앞에 있는지 본다. 처리 중에 계속 감시하지 않는다.

use std::fmt;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

/// 창 제목. 프로필 매칭(`match.window_title`)에만 쓴다.
///
/// 어떤 로그에도 남기지 않는다(구현 안내 규칙 3, logging.md). 그래서 `Display`가 없고
/// `Debug`는 길이만 보인다. 내용은 [`expose`](Self::expose)로만 꺼낸다.
#[derive(Clone, PartialEq, Eq)]
pub struct WindowTitle(String);

impl WindowTitle {
    pub fn new(title: impl Into<String>) -> Self {
        Self(title.into())
    }

    /// 프로필 매칭에만 쓴다. 기록·로그·LLM에 넘기지 않는다.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for WindowTitle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<redacted len={}>", self.0.chars().count())
    }
}

/// 녹음을 시작할 때(또는 붙여넣기 직전에) 앞에 있던 앱.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FocusedApp {
    /// macOS 번들 ID(`com.apple.Terminal`), Windows 실행 파일 이름(`WindowsTerminal.exe`).
    /// 프로필 매칭과 기록에 쓴다. 로그에 남겨도 된다(logging.md).
    pub app_id: Option<String>,
    /// 접근성 권한이 없거나(macOS) 창에 제목이 없으면 `None`.
    pub window_title: Option<WindowTitle>,
    /// 같은 앱 판정용 프로세스 ID.
    pub pid: Option<u32>,
    /// 같은 앱 판정용 창 핸들(Windows). macOS는 `None`.
    pub window: Option<isize>,
    /// 대상이 우리보다 높은 권한(관리자)의 프로세스라 OS가 입력을 막는다(Windows UIPI).
    pub input_blocked: bool,
}

impl FocusedApp {
    /// `now`가 녹음을 시작한 그 대상인가.
    ///
    /// macOS는 프로세스 ID, Windows는 창 핸들과 프로세스 ID로 본다(text-insertion.md 표).
    /// 어느 쪽이든 알 수 없으면 다른 대상으로 본다 — 엉뚱한 앱에 붙여넣는 것보다 클립보드에만
    /// 남기는 쪽이 안전하다(D-11).
    pub fn is_same_target(&self, now: &FocusedApp) -> bool {
        self.pid.is_some() && self.pid == now.pid && self.window == now.window
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FocusError {
    #[error("앞에 있는 앱이 없습니다")]
    NoForegroundApp,
    #[error("이 OS에서는 포커스 앱을 읽을 수 없습니다")]
    Unsupported,
    #[error("포커스 앱을 읽지 못했습니다: {0}")]
    Os(String),
}

/// 지금 앞에 있는 앱을 읽는 쪽. 시험은 가짜로 바꾼다.
pub trait FocusProbe {
    fn focused_app(&self) -> Result<FocusedApp, FocusError>;

    /// 같은 대상인지([`FocusedApp::is_same_target`])와 입력 차단만 볼 때 쓴다. 프로세스 ID·창 핸들·
    /// `input_blocked`만 채우고 앱 ID와 창 제목은 읽지 않는다.
    ///
    /// 붙여넣기 키 직전 확인은 메인 스레드에서 돈다. macOS 창 제목은 접근성 API로 읽어 응답하지 않는 앱에
    /// 최대 0.25초씩 두 번 걸린다.
    fn focused_target(&self) -> Result<FocusedApp, FocusError> {
        self.focused_app()
    }
}

/// `target`(녹음을 시작한 앱)을 앞으로 가져온다. 미리보기 중 사용자가 다른 앱으로 간 뒤 「원래 앱에 넣기」를 골랐을 때만
/// 쓴다(floating-ui.md 「포커스 처리」 끝 문단). 요청만 보내고 기다리지 않는다 — 앞에 왔는지는 붙여넣기 직전의 같은 앱
/// 확인(D-11)이 다시 본다. macOS 14 부터는 앞의 앱이 양보하지 않으면 활성화가 무시될 수 있고, 그러면 클립보드에만 남는다.
///
/// Windows 는 Windows 지원 단계(D-40)에서 만든다. 지금은
/// [`FocusError::Unsupported`].
pub fn activate(target: &FocusedApp) -> Result<(), FocusError> {
    let Some(pid) = target.pid else {
        return Err(FocusError::NoForegroundApp);
    };
    #[cfg(target_os = "macos")]
    {
        macos::activate(pid)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = pid;
        Err(FocusError::Unsupported)
    }
}

/// OS에서 실제로 읽는다. 읽기만 하고 화면·포커스를 바꾸지 않는다.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemFocus;

impl FocusProbe for SystemFocus {
    fn focused_app(&self) -> Result<FocusedApp, FocusError> {
        #[cfg(target_os = "macos")]
        {
            macos::focused_app()
        }
        #[cfg(target_os = "windows")]
        {
            windows::focused_app()
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            Err(FocusError::Unsupported)
        }
    }

    fn focused_target(&self) -> Result<FocusedApp, FocusError> {
        #[cfg(target_os = "macos")]
        {
            macos::focused_target()
        }
        #[cfg(target_os = "windows")]
        {
            windows::focused_target()
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            Err(FocusError::Unsupported)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mac_app(pid: u32) -> FocusedApp {
        FocusedApp {
            app_id: Some("com.apple.Terminal".into()),
            window_title: Some(WindowTitle::new("claude code — ~/work")),
            pid: Some(pid),
            window: None,
            input_blocked: false,
        }
    }

    fn win_app(pid: u32, window: isize) -> FocusedApp {
        FocusedApp {
            app_id: Some("WindowsTerminal.exe".into()),
            window_title: None,
            pid: Some(pid),
            window: Some(window),
            input_blocked: false,
        }
    }

    #[test]
    fn macos_same_process_is_same_target_even_with_another_window() {
        let start = mac_app(42);
        let mut now = mac_app(42);
        now.window_title = Some(WindowTitle::new("다른 창"));
        assert!(start.is_same_target(&now));
        assert!(!start.is_same_target(&mac_app(43)));
    }

    #[test]
    fn windows_needs_same_window_and_process() {
        assert!(win_app(7, 100).is_same_target(&win_app(7, 100)));
        assert!(!win_app(7, 100).is_same_target(&win_app(7, 101)));
        assert!(!win_app(7, 100).is_same_target(&win_app(8, 100)));
    }

    #[test]
    fn unknown_identity_is_never_the_same_target() {
        let unknown = FocusedApp {
            pid: None,
            ..mac_app(1)
        };
        assert!(!unknown.is_same_target(&unknown.clone()));
        assert!(!mac_app(1).is_same_target(&unknown));
        // 한쪽만 창 핸들을 아는 경우도 같다고 하지 않는다.
        let half = FocusedApp {
            window: None,
            ..win_app(7, 100)
        };
        assert!(!win_app(7, 100).is_same_target(&half));
    }

    /// 지금 앞에 있는 앱을 실제로 읽는다. 읽기만 하고 포커스·화면을 바꾸지 않는다.
    /// 창 제목은 출력하지 않는다(길이만).
    ///
    /// `cargo test -p talkloft-platform -- --ignored --nocapture reads_the_real_focused_app`
    #[test]
    #[ignore = "실제 OS의 포커스 앱을 읽는다. 수동 확인용"]
    fn reads_the_real_focused_app() {
        println!("{:?}", SystemFocus.focused_app());
        println!("{:?}", SystemFocus.focused_target());
    }

    #[test]
    fn debug_never_shows_the_window_title() {
        let app = mac_app(42);
        let printed = format!("{app:?}");
        assert!(!printed.contains("claude"), "{printed}");
        assert!(printed.contains("<redacted len=20>"), "{printed}");
        assert!(printed.contains("com.apple.Terminal"));
    }
}
