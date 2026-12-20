//! 데스크톱 OS 연동: 단축키·포커스 앱·캐럿 위치·선택 텍스트·붙여넣기·권한·녹음 중 미디어 처리. core에 의존하지 않는다(D-21).
//!
//! 결과는 평범한 구조체로 돌려주고, 이를 core의 녹음 세션에 넘기는 일은 데스크톱 앱이 한다
//! (workspace.md 「크레이트 의존 관계」). 받아쓴 텍스트·클립보드 내용·창 제목은 어떤 로그에도
//! 남기지 않는다(구현 안내 규칙 3).
//!
//! Handy에서 가져온 코드(`paste/`, `secure_input.rs`)의 출처와 바꾼 점은 `UPSTREAM.md`에 있다.

pub mod apps;
#[cfg(target_os = "macos")]
mod ax;
pub mod caret;
pub mod focus;
pub mod hotkey;
pub mod insert;
pub mod main_thread;
pub mod media;
pub mod paste;
pub mod permissions;
pub mod secure_input;
pub mod selection;
pub mod window;

pub use apps::{installed_apps, InstalledApp};
pub use caret::{place_near_caret, Caret, CaretProbe, Screen, ScreenRect, SystemCaret};
pub use focus::{activate, FocusError, FocusProbe, FocusedApp, SystemFocus, WindowTitle};
pub use hotkey::{
    capture_keys, Captured, CommandKind, HeldHotkey, HotkeyBusy, HotkeyCommand, HotkeyError,
    HotkeyService, KeyEdge, RegisterError, RegistrationReport,
};
pub use insert::{
    CancelCheck, ClipboardOnlyReason, InsertBackend, InsertError, InsertOptions, InsertOutcome,
    TextInserter,
};
pub use main_thread::{MainThread, MainThreadError};
pub use paste::{
    ClipboardMark, ClipboardOutcome, KeepSelection, NoGuard, PasteChord, PasteError, PasteGuard,
    PasteInFlight, PasteOptions, PasteSettlement, Paster, ReceiptStatus,
};
pub use permissions::{check_permissions, PermissionState, PermissionStatus};
pub use selection::{classify as classify_selection, read_selection, RefusedReason, SelectionRead};
