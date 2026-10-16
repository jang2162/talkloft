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
            // 결정 기록은 수정 키 단독이 아닌 조합을 둔다(한국어 키보드의 우측 Alt 는 한/영 키 VK_HANGUL 로 올 수 있다).
            // Ctrl+Win 처럼 Windows 시스템 단축키의 앞부분이 되는 조합은 피한다. 다른 앱이 같은 조합을
            // 쓰는지는 확인하지 않았다. AltGr 배열에서는 Ctrl+Alt 가 AltGr 로 읽힐 수 있다.
            Self::Windows => "ctrl+alt+space",
        }
    }
}
