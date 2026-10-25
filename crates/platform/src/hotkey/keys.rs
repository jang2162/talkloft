//! 설정 파일의 단축키 표기를 handy-keys `Hotkey`로 바꾼다.
//!
//! 설정 파일은 `right_option`처럼 좌우를 앞에 쓰지만(hotkeys-profiles.md, config.md) handy-keys는
//! `option_right`처럼 뒤에 쓰는 표기만 읽는다(`Modifiers::parse_single`, handy-keys 0.3.4).
//! 앞에 쓴 좌우를 뒤로 옮기는 것 말고는 handy-keys 파서에 맡긴다.

use handy_keys::{Hotkey, Modifiers};
use talkloft_config::Platform;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeysError {
    #[error("단축키 표기가 비었다")]
    Empty,
    #[error("`+`로 나눈 단축키 표기에 빈 칸이 있다")]
    EmptyPart,
    #[error("`fn` 키는 macOS에서만 쓸 수 있다")]
    FnUnsupported,
    #[error("handy-keys가 읽지 못하는 단축키 표기다: {0}")]
    Unknown(String),
}

/// 설정 파일 표기 하나를 handy-keys `Hotkey`로 읽는다.
///
/// 대소문자와 `+` 앞뒤 공백은 무시한다. `fn`은 macOS 밖에서는 눌림이 오지 않으므로 오류로 돌려
/// 「등록은 됐는데 영영 안 눌리는」 단축키를 만들지 않는다.
pub fn parse_keys(keys: &str, platform: Platform) -> Result<Hotkey, KeysError> {
    let notation = to_handy_notation(keys)?;
    let hotkey: Hotkey = notation
        .parse()
        .map_err(|e: handy_keys::Error| KeysError::Unknown(e.to_string()))?;
    if hotkey.modifiers.contains(Modifiers::FN) && platform != Platform::MacOs {
        return Err(KeysError::FnUnsupported);
    }
    Ok(hotkey)
}

/// `right_option` → `option_right`처럼 handy-keys가 읽는 표기로 옮긴다. 수정 키가 아닌 칸은 그대로 둔다.
pub fn to_handy_notation(keys: &str) -> Result<String, KeysError> {
    let keys = keys.trim();
    if keys.is_empty() {
        return Err(KeysError::Empty);
    }
    let mut parts = Vec::new();
    for part in keys.split('+') {
        let part = part.trim().to_lowercase();
        if part.is_empty() {
            return Err(KeysError::EmptyPart);
        }
        parts.push(move_side_suffix(part));
    }
    Ok(parts.join("+"))
}

fn move_side_suffix(part: String) -> String {
    match part.split_once('_') {
        Some((side @ ("left" | "right"), name)) if is_modifier_name(name) => {
            format!("{name}_{side}")
        }
        _ => part,
    }
}

/// 좌우를 가르는 수정 키 이름. handy-keys `Modifiers::parse_single`이 `<이름>_left`·`<이름>_right`로
/// 받는 것만 둔다.
fn is_modifier_name(name: &str) -> bool {
    matches!(
        name,
        "cmd"
            | "command"
            | "super"
            | "win"
            | "windows"
            | "meta"
            | "shift"
            | "ctrl"
            | "control"
            | "opt"
            | "option"
            | "alt"
    )
}

#[cfg(test)]
mod tests {
    use handy_keys::Key;

    use super::*;

    fn mac(keys: &str) -> Hotkey {
        parse_keys(keys, Platform::MacOs).unwrap_or_else(|e| panic!("{keys}: {e}"))
    }

    fn win(keys: &str) -> Hotkey {
        parse_keys(keys, Platform::Windows).unwrap_or_else(|e| panic!("{keys}: {e}"))
    }

    #[test]
    fn default_record_keys_parse_to_the_intended_hotkeys() {
        let mac_expected = Hotkey::new(Modifiers::OPT_RIGHT, None).unwrap();
        assert_eq!(mac(Platform::MacOs.default_record_keys()), mac_expected);
        let win_expected = Hotkey::new(Modifiers::CTRL | Modifiers::OPT, Key::Space).unwrap();
        assert_eq!(win(Platform::Windows.default_record_keys()), win_expected);
    }

    #[test]
    fn side_prefix_moves_behind_the_modifier() {
        let cases = [
            ("right_option", Modifiers::OPT_RIGHT),
            ("right_opt", Modifiers::OPT_RIGHT),
            ("right_alt", Modifiers::OPT_RIGHT),
            ("left_alt", Modifiers::OPT_LEFT),
            ("right_cmd", Modifiers::CMD_RIGHT),
            ("right_command", Modifiers::CMD_RIGHT),
            ("left_cmd", Modifiers::CMD_LEFT),
            ("right_ctrl", Modifiers::CTRL_RIGHT),
            ("right_control", Modifiers::CTRL_RIGHT),
            ("left_shift", Modifiers::SHIFT_LEFT),
            ("right_shift", Modifiers::SHIFT_RIGHT),
        ];
        for (keys, modifiers) in cases {
            assert_eq!(mac(keys), Hotkey::new(modifiers, None).unwrap(), "{keys}");
        }
    }

    #[test]
    fn windows_right_cmd_is_the_right_windows_key() {
        // handy-keys는 Windows의 VK_RWIN을 CMD_RIGHT로 읽는다(platform/windows/keycode.rs).
        assert_eq!(
            win("right_cmd"),
            Hotkey::new(Modifiers::CMD_RIGHT, None).unwrap()
        );
        assert_eq!(win("right_win"), win("right_cmd"));
    }

    #[test]
    fn combinations_and_aliases() {
        let ctrl_alt_space = Hotkey::new(Modifiers::CTRL | Modifiers::OPT, Key::Space).unwrap();
        assert_eq!(mac("ctrl+alt+space"), ctrl_alt_space);
        assert_eq!(mac("Control + Option + Space"), ctrl_alt_space);
        assert_eq!(mac("cmd+space"), mac("command+space"));
        assert_eq!(
            mac("escape"),
            Hotkey::new(Modifiers::empty(), Key::Escape).unwrap()
        );
        assert_eq!(mac("esc"), mac("escape"));
        assert_eq!(
            mac("right_cmd+ctrl+e"),
            Hotkey::new(Modifiers::CMD_RIGHT | Modifiers::CTRL, Key::E).unwrap()
        );
    }

    #[test]
    fn mouse_buttons_are_keys() {
        assert_eq!(
            mac("mouse4"),
            Hotkey::new(Modifiers::empty(), Key::MouseX1).unwrap()
        );
    }

    #[test]
    fn handy_keys_native_suffix_form_also_reads() {
        assert_eq!(mac("option_right"), mac("right_option"));
    }

    #[test]
    fn fn_is_macos_only() {
        assert_eq!(mac("fn"), Hotkey::new(Modifiers::FN, None).unwrap());
        assert_eq!(
            parse_keys("fn", Platform::Windows),
            Err(KeysError::FnUnsupported)
        );
        assert_eq!(
            parse_keys("fn+e", Platform::Windows),
            Err(KeysError::FnUnsupported)
        );
    }

    #[test]
    fn rejects_malformed() {
        assert_eq!(parse_keys("  ", Platform::MacOs), Err(KeysError::Empty));
        // handy-keys는 빈 칸을 조용히 건너뛰어 `ctrl++e`를 `ctrl+e`로 읽는다. 오타를 등록하지 않는다.
        assert_eq!(
            parse_keys("ctrl++e", Platform::MacOs),
            Err(KeysError::EmptyPart)
        );
        assert_eq!(
            parse_keys("ctrl+", Platform::MacOs),
            Err(KeysError::EmptyPart)
        );
        assert!(matches!(
            parse_keys("hyper+e", Platform::MacOs),
            Err(KeysError::Unknown(_))
        ));
        assert!(matches!(
            parse_keys("a+b", Platform::MacOs),
            Err(KeysError::Unknown(_))
        ));
    }

    #[test]
    fn notation_moves_only_side_prefixes() {
        assert_eq!(to_handy_notation("right_option").unwrap(), "option_right");
        assert_eq!(
            to_handy_notation("Ctrl+Left_Alt+E").unwrap(),
            "ctrl+alt_left+e"
        );
        // 수정 키가 아닌 `right`(오른쪽 화살표)는 그대로 둔다.
        assert_eq!(to_handy_notation("cmd+right").unwrap(), "cmd+right");
    }

    #[test]
    fn config_aliases_agree_with_handy_keys() {
        // config의 겹침 검사가 같은 키로 보는 표기는 handy-keys에서도 같은 키여야 한다(config 리뷰 F3).
        let pairs = [
            ("right_option", "right_alt"),
            ("left_opt", "left_alt"),
            ("cmd+space", "command+space"),
            ("ctrl+alt+e", "control+option+e"),
            ("esc", "escape"),
            ("Ctrl+Alt+E", "alt + control + e"),
            ("win+a", "cmd+a"),
            ("super+a", "meta+a"),
            ("right_win", "right_cmd"),
            ("cmd_right", "right_cmd"),
            ("ropt", "right_alt"),
            ("altgr", "right_alt"),
            ("lshift+f13", "left_shift+f13"),
            ("left_alt+right_alt+e", "alt+e"),
            ("ctrl+return", "ctrl+enter"),
            ("ctrl+backspace", "ctrl+delete"),
            ("ctrl+=", "ctrl+equal"),
            ("ctrl+num1", "ctrl+1"),
            ("ctrl+del", "ctrl+forwarddelete"),
            ("ctrl+mouse4", "ctrl+back"),
            ("ctrl+globe", "ctrl+dictation"),
            ("function+a", "fn+a"),
        ];
        for (a, b) in pairs {
            assert_eq!(
                talkloft_config::hotkey::canonical_keys(a),
                talkloft_config::hotkey::canonical_keys(b),
                "config: {a} / {b}"
            );
            assert_eq!(mac(a), mac(b), "handy-keys: {a} / {b}");
        }
    }
}
