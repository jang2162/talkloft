// Copied from Handy (https://github.com/cjpais/Handy, MIT, Copyright (c) 2025 CJ Pais).
// Origin, commit and talkloft changes: crates/platform/UPSTREAM.md.
//! Paste chord and Enter injection (Handy `src-tauri/src/input.rs`, `clipboard.rs::send_return_key`).

use enigo::{Direction, Enigo, Key, Keyboard};
use handy_keys::{Hotkey, Modifiers};
use talkloft_config::Platform;

use crate::hotkey::{parse_keys, KeysError};

/// Which keys to send to paste: the OS default (Cmd+V / Ctrl+V) or the profile's `output.paste_keys`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PasteChord {
    #[default]
    Default,
    Custom(Hotkey),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChordError {
    #[error(transparent)]
    Keys(#[from] KeysError),
    /// Only letters, digits, space and (Windows) Insert are mapped to injected keys.
    #[error("붙여넣기 키로 보낼 수 없는 키입니다: {0}")]
    Unsupported(String),
}

impl PasteChord {
    /// Reads `output.paste_keys` (`null` = OS default). Rejects keys we cannot inject, so a
    /// typo surfaces when the profile loads instead of as a silently failed paste.
    pub fn from_keys(keys: Option<&str>, platform: Platform) -> Result<Self, ChordError> {
        let Some(keys) = keys else {
            return Ok(Self::Default);
        };
        let hotkey = parse_keys(keys, platform)?;
        let Some(key) = hotkey.key else {
            return Err(ChordError::Unsupported(keys.to_owned()));
        };
        if hotkey.modifiers.contains(Modifiers::FN) || chord_key(key, platform).is_none() {
            return Err(ChordError::Unsupported(keys.to_owned()));
        }
        Ok(Self::Custom(hotkey))
    }
}

/// Injectable keys, as a platform-independent description so `from_keys` can be tested for
/// either OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChordKey {
    Char(char),
    Space,
    Insert,
}

fn chord_key(key: handy_keys::Key, platform: Platform) -> Option<ChordKey> {
    use handy_keys::Key as K;
    let text = key.to_string().to_lowercase();
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphanumeric() => return Some(ChordKey::Char(c)),
        _ => {}
    }
    match key {
        K::Space => Some(ChordKey::Space),
        // macOS keyboards have no Insert key and enigo has no macOS keycode for it.
        K::Insert if platform == Platform::Windows => Some(ChordKey::Insert),
        _ => None,
    }
}

/// Modifier hold for the receipt-sequenced chord, kept at parity with the
/// legacy path (100ms) for the beta: that hold was added in #165 because real
/// users' systems dropped chords released too quickly, and the beta should
/// validate the receipt mechanism without changing a second variable.
///
/// Once receipts are proven in the field this becomes a safe tuning knob — a
/// chord the target never recognizes produces no receipt and is logged ("no
/// read within timeout") rather than failing silently, so a shorter hold
/// (measured working at 10ms on a fast machine, cutting visible latency from
/// ~110ms to ~20ms) can be tried as its own experiment later.
pub(crate) const CHORD_HOLD_MS: u64 = 100;

/// Sends the paste chord. Must run on the macOS main thread (keyboard layout lookup).
pub(crate) fn send_chord(enigo: &mut Enigo, chord: PasteChord) -> Result<(), String> {
    match chord {
        PasteChord::Default => send_paste_ctrl_v(enigo, CHORD_HOLD_MS),
        PasteChord::Custom(hotkey) => send_custom(enigo, hotkey, CHORD_HOLD_MS),
    }
}

/// Sends a Ctrl+V or Cmd+V paste command using platform-specific virtual key codes.
/// This ensures the paste works regardless of keyboard layout (e.g., Russian, AZERTY, DVORAK).
///
/// `hold_ms` is how long the modifier stays held after the V click before being
/// released. Most applications read the modifier from the V event's flags and
/// need no hold at all, but applications that poll global keyboard state when
/// handling the key need the modifier to still be down.
fn send_paste_ctrl_v(enigo: &mut Enigo, hold_ms: u64) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let (modifier_key, v_key_code) = (Key::Meta, macos::command_v_key());
    #[cfg(target_os = "windows")]
    let (modifier_key, v_key_code) = (Key::Control, Key::Other(0x56)); // VK_V
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let (modifier_key, v_key_code) = (Key::Control, Key::Unicode('v'));

    enigo
        .key(modifier_key, Direction::Press)
        .map_err(|e| format!("Failed to press modifier key: {}", e))?;
    enigo
        .key(v_key_code, Direction::Click)
        .map_err(|e| format!("Failed to click V key: {}", e))?;

    std::thread::sleep(std::time::Duration::from_millis(hold_ms));

    enigo
        .key(modifier_key, Direction::Release)
        .map_err(|e| format!("Failed to release modifier key: {}", e))?;

    Ok(())
}

/// talkloft: a profile's `output.paste_keys` (e.g. `ctrl+shift+v`). Side-specific modifiers
/// are sent as the generic modifier.
fn send_custom(enigo: &mut Enigo, hotkey: Hotkey, hold_ms: u64) -> Result<(), String> {
    let platform = Platform::current();
    let key = hotkey
        .key
        .and_then(|k| chord_key(k, platform))
        .ok_or_else(|| format!("unsupported paste chord: {hotkey}"))?;
    let key = match key {
        ChordKey::Char(c) => Key::Unicode(c),
        ChordKey::Space => Key::Space,
        #[cfg(target_os = "windows")]
        ChordKey::Insert => Key::Insert,
        #[cfg(not(target_os = "windows"))]
        ChordKey::Insert => return Err("Insert is not available on this platform".into()),
    };
    let modifiers: Vec<Key> = [
        (Modifiers::CTRL, Key::Control),
        (Modifiers::OPT, Key::Alt),
        (Modifiers::SHIFT, Key::Shift),
        (Modifiers::CMD, Key::Meta),
    ]
    .into_iter()
    .filter(|(group, _)| hotkey.modifiers.intersects(*group))
    .map(|(_, key)| key)
    .collect();

    for m in &modifiers {
        enigo
            .key(*m, Direction::Press)
            .map_err(|e| format!("Failed to press modifier key: {}", e))?;
    }
    let clicked = enigo
        .key(key, Direction::Click)
        .map_err(|e| format!("Failed to click paste key: {}", e));
    std::thread::sleep(std::time::Duration::from_millis(hold_ms));
    // Release even when the click failed so no modifier stays stuck down.
    for m in modifiers.iter().rev() {
        enigo
            .key(*m, Direction::Release)
            .map_err(|e| format!("Failed to release modifier key: {}", e))?;
    }
    clicked
}

/// talkloft: sends the OS copy chord (Cmd+C) to read a selection through the clipboard
/// (selection-context.md 「선택 텍스트 읽기」 fallback). macOS only; Windows does not use it.
#[cfg(target_os = "macos")]
pub(crate) fn send_copy(enigo: &mut Enigo) -> Result<(), String> {
    let c = macos::command_c_key();
    enigo
        .key(Key::Meta, Direction::Press)
        .map_err(|e| format!("Failed to press modifier key: {}", e))?;
    let clicked = enigo
        .key(c, Direction::Click)
        .map_err(|e| format!("Failed to click C key: {}", e));
    enigo
        .key(Key::Meta, Direction::Release)
        .map_err(|e| format!("Failed to release modifier key: {}", e))?;
    clicked
}

/// talkloft: one Right Arrow, which collapses a text selection to its end (selection-context.md
/// 「맥락 방식의 입력 위치」 fallback).
pub(crate) fn send_right_arrow(enigo: &mut Enigo) -> Result<(), String> {
    enigo
        .key(Key::RightArrow, Direction::Click)
        .map_err(|e| format!("Failed to click Right Arrow: {}", e))
}

/// Presses Enter once (Handy `send_return_key` with `AutoSubmitKey::Enter`).
pub(crate) fn send_enter(enigo: &mut Enigo) -> Result<(), String> {
    enigo
        .key(Key::Return, Direction::Press)
        .map_err(|e| format!("Failed to press Return key: {}", e))?;
    enigo
        .key(Key::Return, Direction::Release)
        .map_err(|e| format!("Failed to release Return key: {}", e))?;
    Ok(())
}

#[cfg(target_os = "macos")]
mod macos {
    use super::Key;
    use std::ffi::c_void;
    use tracing::{debug, warn};

    type TisInputSourceRef = *const c_void;
    type CfDataRef = *const c_void;
    type CfStringRef = *const c_void;

    /// talkloft: kVK_ANSI_C, the fallback for Cmd+C (selection-context.md copy fallback).
    const ANSI_C_KEYCODE: u16 = 8;
    // kVK_ANSI_V. This is the behavior Handy used before layout-aware
    // resolution and remains the safest fallback if macOS cannot expose the
    // active layout.
    const ANSI_V_KEYCODE: u16 = 9;
    const KEYCODE_COUNT: u16 = 128;
    const UC_KEY_ACTION_DISPLAY: u16 = 3;
    const UC_KEY_TRANSLATE_NO_DEAD_KEYS_MASK: u32 = 1;
    // Carbon's cmdKey is bit 8. UCKeyTranslate expects Carbon modifiers shifted
    // right by 8, so Command is represented by bit 0 here.
    const COMMAND_MODIFIER_STATE: u32 = 1;

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn TISCopyCurrentKeyboardLayoutInputSource() -> TisInputSourceRef;
        fn TISGetInputSourceProperty(
            input_source: TisInputSourceRef,
            property_key: CfStringRef,
        ) -> CfDataRef;
        static kTISPropertyUnicodeKeyLayoutData: CfStringRef;
        fn UCKeyTranslate(
            key_layout: *const u8,
            virtual_key_code: u16,
            key_action: u16,
            modifier_key_state: u32,
            keyboard_type: u32,
            key_translate_options: u32,
            dead_key_state: *mut u32,
            max_string_length: usize,
            actual_string_length: *mut usize,
            unicode_string: *mut u16,
        ) -> i32;
        fn LMGetKbdType() -> u8;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFDataGetBytePtr(data: CfDataRef) -> *const u8;
        fn CFRelease(value: *const c_void);
    }

    struct InputSource(TisInputSourceRef);

    impl Drop for InputSource {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: TISCopyCurrentKeyboardLayoutInputSource returned this
                // retained reference, so this balances that ownership.
                unsafe { CFRelease(self.0) };
            }
        }
    }

    fn find_keycode(mut matches: impl FnMut(u16) -> bool) -> Option<u16> {
        (0..KEYCODE_COUNT).find(|&keycode| matches(keycode))
    }

    /// Resolves the physical key that macOS interprets as `v` while Command is
    /// held. Including Command is important: non-Latin layouts commonly map
    /// Cmd shortcuts to their ANSI equivalents, while standard Dvorak does not.
    ///
    /// TIS APIs must run on the main thread. `Paster::paste` enters through
    /// `MainThread::run` before reaching this function.
    fn resolve_command_keycode(letter: u8) -> Result<u16, String> {
        // SAFETY: This function is called on the macOS main thread. The returned
        // source follows the Create Rule and is released by InputSource::drop.
        let source = InputSource(unsafe { TISCopyCurrentKeyboardLayoutInputSource() });
        if source.0.is_null() {
            return Err("macOS returned no current keyboard layout input source".into());
        }

        // SAFETY: The source remains retained for the duration of the scan and
        // the property constant is provided by Carbon.
        let layout_data =
            unsafe { TISGetInputSourceProperty(source.0, kTISPropertyUnicodeKeyLayoutData) };
        if layout_data.is_null() {
            return Err("current macOS keyboard layout has no Unicode layout data".into());
        }

        // SAFETY: layout_data is a CFData owned by the retained input source and
        // remains valid until source is dropped after the scan.
        let layout = unsafe { CFDataGetBytePtr(layout_data) };
        if layout.is_null() {
            return Err("current macOS keyboard layout data is empty".into());
        }

        // SAFETY: LMGetKbdType has no arguments and returns the current physical
        // keyboard type used by UCKeyTranslate.
        let keyboard_type = unsafe { LMGetKbdType() } as u32;
        let keycode = find_keycode(|keycode| {
            let mut dead_key_state = 0;
            let mut chars = [0_u16; 4];
            let mut length = 0_usize;

            // SAFETY: layout points to valid UCKeyboardLayout bytes while source
            // is retained. All output pointers reference initialized local
            // storage of the declared sizes.
            let status = unsafe {
                UCKeyTranslate(
                    layout,
                    keycode,
                    UC_KEY_ACTION_DISPLAY,
                    COMMAND_MODIFIER_STATE,
                    keyboard_type,
                    UC_KEY_TRANSLATE_NO_DEAD_KEYS_MASK,
                    &mut dead_key_state,
                    chars.len(),
                    &mut length,
                    chars.as_mut_ptr(),
                )
            };

            status == 0 && length == 1 && chars[0] == u16::from(letter)
        })
        .ok_or_else(|| {
            format!(
                "could not map Cmd+{} in the current macOS keyboard layout",
                char::from(letter).to_ascii_uppercase()
            )
        })?;

        Ok(keycode)
    }

    pub(super) fn command_v_key() -> Key {
        match resolve_command_keycode(b'v') {
            Ok(keycode) => {
                debug!("Resolved Cmd+V for the active macOS layout to keycode {keycode}");
                Key::Other(u32::from(keycode))
            }
            Err(error) => {
                warn!(
                    "Could not resolve Cmd+V for the active macOS layout ({error}); using ANSI V keycode {ANSI_V_KEYCODE}"
                );
                Key::Other(u32::from(ANSI_V_KEYCODE))
            }
        }
    }

    /// talkloft: Cmd+C for the active layout, resolved like [`command_v_key`].
    pub(super) fn command_c_key() -> Key {
        match resolve_command_keycode(b'c') {
            Ok(keycode) => Key::Other(u32::from(keycode)),
            Err(error) => {
                warn!("Could not resolve Cmd+C ({error}); using ANSI C keycode {ANSI_C_KEYCODE}");
                Key::Other(u32::from(ANSI_C_KEYCODE))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use handy_keys::Key as K;

    use super::*;

    #[test]
    fn null_paste_keys_is_the_os_default() {
        assert_eq!(
            PasteChord::from_keys(None, Platform::MacOs),
            Ok(PasteChord::Default)
        );
    }

    #[test]
    fn custom_paste_keys_read_through_the_hotkey_notation() {
        assert_eq!(
            PasteChord::from_keys(Some("ctrl+shift+v"), Platform::Windows),
            Ok(PasteChord::Custom(
                Hotkey::new(Modifiers::CTRL | Modifiers::SHIFT, K::V).unwrap()
            ))
        );
        assert!(PasteChord::from_keys(Some("cmd+1"), Platform::MacOs).is_ok());
    }

    #[test]
    fn insert_is_windows_only() {
        assert!(PasteChord::from_keys(Some("shift+insert"), Platform::Windows).is_ok());
        assert!(matches!(
            PasteChord::from_keys(Some("shift+insert"), Platform::MacOs),
            Err(ChordError::Unsupported(_))
        ));
    }

    #[test]
    fn rejects_chords_we_cannot_inject() {
        for keys in ["ctrl", "fn+v", "ctrl+f5", "cmd+escape"] {
            assert!(
                matches!(
                    PasteChord::from_keys(Some(keys), Platform::MacOs),
                    Err(ChordError::Unsupported(_))
                ),
                "{keys}"
            );
        }
        assert!(matches!(
            PasteChord::from_keys(Some("ctrl++v"), Platform::MacOs),
            Err(ChordError::Keys(KeysError::EmptyPart))
        ));
    }
}
