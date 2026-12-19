//! 녹음 중 미디어 처리(D-89)에 쓰는 OS 호출: 재생 중인지 읽기, 일시 정지·재생 명령, 기본 출력 장치의 볼륨.
//!
//! 여기는 한 번의 읽기·쓰기만 한다. 언제 멈추고 되돌릴지는 데스크톱 앱의 `media` 모듈이 정한다. 모두 블로킹이고(재생
//! 상태 읽기는 자식 프로세스를 띄운다) 아무 스레드에서나 부른다.
//!
//! 재생 정보 가운데 읽는 것은 재생 여부와 앱 ID 둘뿐이다. 앱 ID 는 [`PlayingApp`] 으로 감싸 로그에 나가지 않게 한다.

#[cfg(target_os = "macos")]
mod macos;

/// 이 OS 에서 녹음 중 미디어 처리가 동작하는가. 아니면 설정 화면이 그 칸을 보이지 않는다(D-40).
pub const SUPPORTED: bool = cfg!(target_os = "macos");

/// 현재 미디어 앱의 ID(macOS 번들 ID). 같은 앱인지 견주는 데만 쓴다 — `{:?}` 로 찍혀도 값이 나오지 않는다.
#[derive(Clone, PartialEq, Eq)]
pub struct PlayingApp(String);

impl PlayingApp {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

impl std::fmt::Debug for PlayingApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PlayingApp(..)")
    }
}

/// 지금 시스템이 「현재 미디어」로 보는 것의 상태.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NowPlaying {
    pub playing: bool,
    /// 앱을 알 수 없으면 `None`.
    pub app: Option<PlayingApp>,
}

/// 볼륨을 읽고 쓸 수 있는 출력 장치 하나의 지금 상태.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputLevel {
    /// 장치를 다시 찾는 값(macOS 장치 UID).
    pub uid: String,
    /// 0~1.
    pub volume: f32,
    pub muted: bool,
}

/// 실패 사유. 재생 정보와 자식 프로세스의 출력은 싣지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MediaError {
    #[error("not supported on this OS")]
    Unsupported,
    #[error("{0} is not available on this OS version")]
    Missing(&'static str),
    #[error("{0} timed out")]
    Timeout(&'static str),
    #[error("{0} failed")]
    Failed(&'static str),
    #[error("{what} failed (status {code})")]
    Status { what: &'static str, code: i32 },
}

/// OS 호출 묶음. 실제 구현은 [`SystemMedia`], 시험은 가짜를 쓴다(자동 시험은 실제 재생·볼륨을 건드리지 않는다).
pub trait MediaOs: Send {
    /// 지금 재생 중인지와 그 앱. 읽지 못하면(시간 초과, 막힘) 오류이고 부르는 쪽은 「모름」으로 본다.
    fn now_playing(&self) -> Result<NowPlaying, MediaError>;
    /// 현재 미디어에 일시 정지 명령을 보낸다(토글이 아니다). 멈췄는지는 [`Self::now_playing`] 으로 본다.
    fn pause(&self) -> Result<(), MediaError>;
    /// 현재 미디어에 재생 명령을 보낸다(토글이 아니다).
    fn play(&self) -> Result<(), MediaError>;
    /// 기본 출력 장치. 장치가 없거나 볼륨을 읽고 쓸 수 없는 장치면 `None`.
    fn default_output(&self) -> Result<Option<OutputLevel>, MediaError>;
    /// 그 장치의 지금 볼륨. 장치가 없으면(뽑힘) `None`.
    fn output_volume(&self, uid: &str) -> Result<Option<f32>, MediaError>;
    fn set_output_volume(&self, uid: &str, volume: f32) -> Result<(), MediaError>;
}

/// 이 OS 의 실제 구현. macOS 밖에서는 모든 호출이 [`MediaError::Unsupported`] 다.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemMedia;

#[cfg(not(target_os = "macos"))]
impl MediaOs for SystemMedia {
    fn now_playing(&self) -> Result<NowPlaying, MediaError> {
        Err(MediaError::Unsupported)
    }

    fn pause(&self) -> Result<(), MediaError> {
        Err(MediaError::Unsupported)
    }

    fn play(&self) -> Result<(), MediaError> {
        Err(MediaError::Unsupported)
    }

    fn default_output(&self) -> Result<Option<OutputLevel>, MediaError> {
        Err(MediaError::Unsupported)
    }

    fn output_volume(&self, _uid: &str) -> Result<Option<f32>, MediaError> {
        Err(MediaError::Unsupported)
    }

    fn set_output_volume(&self, _uid: &str, _volume: f32) -> Result<(), MediaError> {
        Err(MediaError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 앱 ID 는 재생 정보라 디버그 출력에 나오지 않는다(구현 안내 규칙 3).
    #[test]
    fn the_playing_app_is_not_printed() {
        let now = NowPlaying {
            playing: true,
            app: Some(PlayingApp::new("com.example.player")),
        };
        assert!(!format!("{now:?}").contains("example"), "{now:?}");
    }
}
