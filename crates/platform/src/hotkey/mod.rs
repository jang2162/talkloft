//! 전역 단축키(D-16, hotkeys-profiles.md). handy-keys로 등록하고 동작 방식별로 녹음 시작·종료를 정한다.

pub mod keys;
pub mod record;
pub mod router;
pub mod service;
pub mod trigger;

pub use keys::{parse_keys, to_handy_notation, KeysError};
pub use record::{capture_keys, record_key_refusal, to_config_notation, Captured};
pub use router::{
    CommandKind, HeldHotkey, HotkeyBusy, HotkeyCommand, HotkeyRouter, KeyRegistrar, RegisterError,
    RegistrationReport, CHORD_GRACE, HELD_KEY_LIMIT,
};
pub use service::{HotkeyError, HotkeyService};
pub use trigger::{KeyEdge, RecordTrigger, TriggerCommand};
