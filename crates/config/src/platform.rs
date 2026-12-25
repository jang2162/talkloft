//! 기본값이 OS마다 다른 자리를 고르는 값. OS API는 쓰지 않는다.

/// 기본 파일과 기본값, 검증을 고를 대상 OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Windows,
    /// Android 앱(D-72·D-75). 전역 단축키가 없고 이 기기 STT 모델이 없다(STT 는 원격·클라우드뿐, D-73).
    Android,
}

impl Platform {
    /// 빌드 대상 OS. Windows·Android 가 아니면 macOS 기본값을 쓴다(Linux는 CI용 빌드뿐이다).
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "android") {
            Self::Android
        } else {
            Self::MacOs
        }
    }

    /// 전역 단축키가 있는 OS 인가. Android 는 키보드의 마이크 단추로 녹음한다(D-72 「저장소」, D-75).
    pub const fn has_global_hotkeys(self) -> bool {
        !matches!(self, Self::Android)
    }

    /// 이 기기 STT 모델(`transcribe_cpp`)이 있는 OS 인가. Android 는 원격·클라우드 STT 만 쓴다(D-72 사용자 결정 3,
    /// D-73). 그래서 `stt.default`·프로필 `stt.provider` 를 읽지 않는다.
    pub const fn has_local_stt(self) -> bool {
        !matches!(self, Self::Android)
    }

    /// 에디터와 미리보기 패널의 단축키에 쓰는 수정 키(`⌘C` 자리).
    pub const fn primary_modifier(self) -> &'static str {
        match self {
            Self::MacOs => "cmd",
            Self::Windows | Self::Android => "ctrl",
        }
    }

    /// 녹음 단축키 기본값(D-16). 전역 단축키가 있는 OS([`Self::has_global_hotkeys`])에서만 부른다.
    ///
    /// # Panics
    ///
    /// Android 에서 부르면 패닉한다 — 전역 단축키가 없어 기본값도 없다(D-72).
    pub const fn default_record_keys(self) -> &'static str {
        match self {
            Self::MacOs => "right_option",
            // 결정 기록은 수정 키 단독이 아닌 조합을 둔다(한국어 키보드의 우측 Alt 는 한/영 키 VK_HANGUL 로 올 수 있다).
            // Ctrl+Win 처럼 Windows 시스템 단축키의 앞부분이 되는 조합은 피한다. 다른 앱이 같은 조합을
            // 쓰는지는 확인하지 않았다. AltGr 배열에서는 Ctrl+Alt 가 AltGr 로 읽힐 수 있다.
            Self::Windows => "ctrl+alt+space",
            Self::Android => {
                panic!("Android 에는 전역 단축키가 없다(D-72). has_global_hotkeys 를 먼저 본다")
            }
        }
    }
}
