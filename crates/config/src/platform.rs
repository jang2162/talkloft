//! 기본값이 OS마다 다른 자리를 고르는 값. OS API는 쓰지 않는다.

/// 기본 파일과 기본값을 고를 대상 OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Windows,
}

impl Platform {
    /// 빌드 대상 OS. Windows가 아니면 macOS 기본값을 쓴다(Linux는 CI용 빌드뿐이다).
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else {
            Self::MacOs
        }
    }

    /// 녹음 단축키 기본값(D-16).
    pub const fn default_record_keys(self) -> &'static str {
        match self {
            Self::MacOs => "right_option",
            // 왼쪽 Ctrl + Windows 키. 수정 키 단독 조합이라 다른 앱 단축키와 겹치지 않는다(hotkeys-profiles.md).
            Self::Windows => "left_ctrl+cmd",
        }
    }
}
