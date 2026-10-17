//! 단축키 값과 동작 방식(D-16). 동작은 docs/guides/design/hotkeys-profiles.md.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::diagnostic::KeyPath;
use crate::version::FileKind;

/// 녹음 단축키 동작 방식.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyMode {
    #[default]
    Hybrid,
    PushToTalk,
    Toggle,
    DoubleTap,
}

/// 단축키 하나. YAML에서는 `escape`처럼 키 표기만 쓰거나 `{ keys: right_cmd, mode: hybrid }`로 쓴다.
///
/// `keys`가 없으면 자리는 있지만 아직 지정하지 않은 단축키다(`edit_selection: { keys: null }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HotkeyBinding {
    /// handy-keys 표기(`right_option`, `ctrl+alt+space` 등).
    pub keys: Option<String>,
    pub mode: HotkeyMode,
}

impl HotkeyBinding {
    pub fn new(keys: impl Into<String>, mode: HotkeyMode) -> Self {
        Self {
            keys: Some(keys.into()),
            mode,
        }
    }

    /// 겹침 비교용 정규형. 키가 없으면 `None`.
    pub fn canonical_keys(&self) -> Option<Result<String, KeysError>> {
        self.keys.as_deref().map(canonical_keys)
    }
}

/// 단축키가 하는 일.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyAction {
    Record,
    Cancel,
    PasteLast,
    RetryLast,
    FixLast,
    EditSelection,
    /// 그 프로필을 강제로 써서 녹음한다. 값은 프로필 `id`.
    Profile(String),
}

/// 단축키가 적힌 자리. 설정 창·알림에서 「config.yaml의 hotkeys.record」처럼 보일 때 쓴다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyOrigin {
    pub file: FileKind,
    pub path: KeyPath,
}

/// 실제로 등록할 단축키 하나. `keys`는 파일에 적힌 표기 그대로다(handy-keys에 넘긴다).
///
/// 「단축키 없음」(`null`, `{ keys: null }`), 꺼진 프로필, 기기별 덮어쓰기는 이미 풀려 있다.
/// 목록은 `HotkeysConfig::registered`와 `ConfigSet::hotkeys`가 만든다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredHotkey {
    pub action: HotkeyAction,
    pub keys: String,
    pub mode: HotkeyMode,
    pub origin: HotkeyOrigin,
}

impl RegisteredHotkey {
    /// `binding`에 키가 있을 때만 만든다.
    pub(crate) fn from_binding(
        action: HotkeyAction,
        binding: Option<&HotkeyBinding>,
        origin: HotkeyOrigin,
    ) -> Option<Self> {
        let binding = binding?;
        Some(Self {
            action,
            keys: binding.keys.clone()?,
            mode: binding.mode,
            origin,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeysError {
    #[error("단축키 표기가 비었다")]
    Empty,
    #[error("`+`로 나눈 단축키 표기에 빈 칸이 있다")]
    EmptyPart,
    #[error("같은 키가 단축키 표기에 두 번 나온다")]
    Repeated,
}

/// 같은 키를 다르게 쓴 표기를 하나로 모은다: 소문자, 별칭 통일, `+` 조합은 순서 무시.
///
/// handy-keys 표기 전체 명세를 이 크레이트가 알지 못하므로 별칭은 확실한 것만 둔다.
/// macOS의 option과 Windows의 alt는 같은 물리 키라 같은 이름으로 모은다.
pub fn canonical_keys(keys: &str) -> Result<String, KeysError> {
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
        parts.push(canonical_part(&part));
    }
    parts.sort();
    let before = parts.len();
    parts.dedup();
    if parts.len() != before {
        return Err(KeysError::Repeated);
    }
    Ok(parts.join("+"))
}

fn canonical_part(part: &str) -> String {
    let (side, name) = match part.split_once('_') {
        Some((side @ ("left" | "right"), name)) => (Some(side), name),
        _ => (None, part),
    };
    let name = match name {
        "option" | "opt" => "alt",
        "command" => "cmd",
        "control" => "ctrl",
        "esc" => "escape",
        other => other,
    };
    match side {
        Some(side) => format!("{side}_{name}"),
        None => name.to_owned(),
    }
}

/// 마우스 왼쪽·오른쪽 단추를 수정 키 없이 쓸 때의 거부 이유.
const MOUSE_BUTTON_REFUSAL: &str = "마우스 왼쪽·오른쪽 단추는 수정 키(ctrl·option·cmd 등. shift 만으로는 안 된다) 없이 늘 등록되는 단축키로 쓸 수 없다";

/// 수정 키 없는 입력 키를 쓸 때의 거부 이유.
const TYPING_KEY_REFUSAL: &str = "수정 키(ctrl·option·cmd 등. shift 만으로는 안 된다) 없이 누르는 키는 F 키만 늘 등록되는 단축키로 쓸 수 있다. 그 키를 어느 앱에서도 칠 수 없게 되기 때문이다. 수정 키와 함께 쓴다";

/// `cancel`을 뺀 늘 등록되는 단축키(녹음, `paste_last`·`retry_last`·`fix_last`·`edit_selection`, 프로필 단축키)로
/// 받지 않으면 그 이유(D-36, hotkeys-profiles.md 「녹음 단축키 동작 방식」).
///
/// 판정은 여기 한 곳에 둔다. 설정 검증(가져오기·쓰기 경로)이 이것을 부르고, 설정 화면·첫 실행 안내가 쓰는
/// `talkloft_platform::hotkey::record_key_refusal`도 누른 키를 설정 표기로 옮겨 이것을 부른다.
///
/// 단축키 서비스는 등록한 키를 차단 모드로 가로채므로 `a`·`space` 같은 키를 홀로 쓰면 어느 앱에서도 그 키를 칠 수 없다.
/// Shift 만 붙인 키도 같다(`shift+a`면 대문자 `A`, `shift+enter`면 채팅 앱의 줄바꿈). 그래서 Shift는 수정 키로 치지
/// 않는다. 받는 것은 Shift 밖의 수정 키가 있는 조합, 수정 키 단독, F 키, 마우스 가운데·옆 단추다.
///
/// 이름은 handy-keys 0.3.4가 읽는 별칭(`Modifiers::parse_single`, `Key::from_str`)을 따르고, 모르는 이름은 입력 키로
/// 본다. platform의 `record_key_refusal_agrees_with_handy_keys_aliases` 시험이 별칭 목록이 handy-keys와 같은지 본다.
/// 표기가 틀렸으면(빈 칸, 키가 둘) `None`이다 — 그 오류는 표기 검사와 등록이 알린다.
pub fn typing_key_refusal(keys: &str) -> Option<&'static str> {
    let mut key = None;
    for part in keys.split('+') {
        let part = part.trim().to_lowercase();
        if part.is_empty() {
            return None;
        }
        match modifier_kind(&part) {
            Some(ModifierKind::Shift) => {}
            Some(ModifierKind::Other) => return None,
            None if key.is_some() => return None,
            None => key = Some(part),
        }
    }
    match key?.as_str() {
        "mouseleft" | "leftclick" | "lmb" | "mouse1" | "mouseright" | "rightclick" | "rmb"
        | "mouse2" => Some(MOUSE_BUTTON_REFUSAL),
        "mousemiddle" | "middleclick" | "mmb" | "mouse3" | "mousex1" | "mouse4" | "back"
        | "xbutton1" | "mousex2" | "mouse5" | "forward" | "xbutton2" => None,
        key if is_function_key(key) => None,
        _ => Some(TYPING_KEY_REFUSAL),
    }
}

enum ModifierKind {
    Shift,
    Other,
}

/// 수정 키 이름이면 그 종류. 설정 표기는 좌우를 앞에 쓰고(`right_option`), handy-keys 표기는 뒤에 쓴다(`option_right`).
fn modifier_kind(part: &str) -> Option<ModifierKind> {
    let name = match part.split_once('_') {
        Some(("left" | "right", name)) => name,
        _ => part,
    };
    match name {
        "shift" | "shiftleft" | "shift_left" | "lshift" | "shiftright" | "shift_right"
        | "rshift" => Some(ModifierKind::Shift),
        "cmd" | "command" | "meta" | "super" | "win" | "windows" | "ctrl" | "control" | "opt"
        | "option" | "alt" | "fn" | "function" | "cmdleft" | "cmd_left" | "lcmd"
        | "commandleft" | "command_left" | "lcommand" | "superleft" | "super_left" | "winleft"
        | "win_left" | "windowsleft" | "windows_left" | "metaleft" | "meta_left" | "ctrlleft"
        | "ctrl_left" | "lctrl" | "controlleft" | "control_left" | "lcontrol" | "optleft"
        | "opt_left" | "lopt" | "optionleft" | "option_left" | "loption" | "altleft"
        | "alt_left" | "lalt" | "cmdright" | "cmd_right" | "rcmd" | "commandright"
        | "command_right" | "rcommand" | "superright" | "super_right" | "winright"
        | "win_right" | "windowsright" | "windows_right" | "metaright" | "meta_right"
        | "ctrlright" | "ctrl_right" | "rctrl" | "controlright" | "control_right" | "rcontrol"
        | "optright" | "opt_right" | "ropt" | "optionright" | "option_right" | "roption"
        | "altright" | "alt_right" | "ralt" | "altgr" => Some(ModifierKind::Other),
        _ => None,
    }
}

/// `f1`…`f24`. handy-keys가 읽지 않는 번호(`f25`)는 등록이 알린다.
fn is_function_key(key: &str) -> bool {
    key.strip_prefix('f')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

impl<'de> Deserialize<'de> for HotkeyBinding {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Full {
            #[serde(default)]
            keys: Option<String>,
            #[serde(default)]
            mode: HotkeyMode,
        }

        struct BindingVisitor;

        impl<'de> Visitor<'de> for BindingVisitor {
            type Value = HotkeyBinding;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("단축키 표기 문자열 또는 { keys, mode } 맵")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<HotkeyBinding, E> {
                Ok(HotkeyBinding {
                    keys: Some(value.to_owned()),
                    mode: HotkeyMode::default(),
                })
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<HotkeyBinding, A::Error> {
                let full = Full::deserialize(de::value::MapAccessDeserializer::new(map))?;
                Ok(HotkeyBinding {
                    keys: full.keys,
                    mode: full.mode,
                })
            }
        }

        deserializer.deserialize_any(BindingVisitor)
    }
}

impl JsonSchema for HotkeyBinding {
    fn schema_name() -> Cow<'static, str> {
        "HotkeyBinding".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let mode = generator.subschema_for::<HotkeyMode>();
        json_schema!({
            "description": "단축키. handy-keys 표기 문자열(예: right_option, ctrl+alt+space) 또는 { keys, mode }.",
            "oneOf": [
                { "type": "string" },
                {
                    "type": "object",
                    "properties": {
                        "keys": { "type": ["string", "null"] },
                        "mode": mode
                    }
                }
            ]
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_string_and_map_forms() {
        let short: HotkeyBinding = serde_json::from_value(json!("escape")).unwrap();
        assert_eq!(short, HotkeyBinding::new("escape", HotkeyMode::Hybrid));

        let full: HotkeyBinding =
            serde_json::from_value(json!({"keys": "ctrl+alt+e", "mode": "toggle"})).unwrap();
        assert_eq!(full, HotkeyBinding::new("ctrl+alt+e", HotkeyMode::Toggle));

        let unset: HotkeyBinding =
            serde_json::from_value(json!({"keys": null, "mode": "hybrid"})).unwrap();
        assert_eq!(unset.keys, None);
    }

    #[test]
    fn rejects_unknown_mode() {
        assert!(serde_json::from_value::<HotkeyBinding>(json!({"mode": "hold"})).is_err());
    }

    #[test]
    fn canonical_keys_ignores_order_case_and_aliases() {
        assert_eq!(
            canonical_keys("Ctrl+Alt+E"),
            canonical_keys("alt + control + e")
        );
        assert_eq!(canonical_keys("right_option"), canonical_keys("right_alt"));
        assert_eq!(canonical_keys("cmd+space"), canonical_keys("command+space"));
        assert_ne!(canonical_keys("left_alt"), canonical_keys("right_alt"));
    }

    /// D-36 「결정」의 받는 것과 받지 않는 것. 별칭은 handy-keys가 읽는 이름이다.
    #[test]
    fn typing_key_refusal_follows_d36() {
        for ok in [
            "right_option",
            "option_right",
            "ropt",
            "altgr",
            "ctrl+alt+space",
            "cmd+a",
            "lcmd+a",
            "super+a",
            "fn",
            "fn+a",
            "f5",
            "F13",
            "shift+f13",
            "left_shift",
            "rshift",
            "ctrl+shift+a",
            "mousemiddle",
            "mouse4",
            "back",
            "xbutton2",
            "shift+mousemiddle",
            "ctrl+mouseleft",
        ] {
            assert_eq!(typing_key_refusal(ok), None, "{ok}");
        }
        for (no, reason) in [
            ("a", TYPING_KEY_REFUSAL),
            ("1", TYPING_KEY_REFUSAL),
            ("space", TYPING_KEY_REFUSAL),
            ("Enter", TYPING_KEY_REFUSAL),
            ("tab", TYPING_KEY_REFUSAL),
            ("backspace", TYPING_KEY_REFUSAL),
            ("escape", TYPING_KEY_REFUSAL),
            ("right", TYPING_KEY_REFUSAL),
            ("shift+a", TYPING_KEY_REFUSAL),
            ("right_shift + a", TYPING_KEY_REFUSAL),
            ("lshift+enter", TYPING_KEY_REFUSAL),
            ("mouseleft", MOUSE_BUTTON_REFUSAL),
            ("shift+rmb", MOUSE_BUTTON_REFUSAL),
        ] {
            assert_eq!(typing_key_refusal(no), Some(reason), "{no}");
        }
        // 표기 오류는 다른 검사의 몫이다.
        for malformed in ["", "a+b", "shift++a"] {
            assert_eq!(typing_key_refusal(malformed), None, "{malformed}");
        }
    }

    #[test]
    fn canonical_keys_rejects_malformed() {
        assert_eq!(canonical_keys("  "), Err(KeysError::Empty));
        assert_eq!(canonical_keys("ctrl++e"), Err(KeysError::EmptyPart));
        assert_eq!(canonical_keys("ctrl+control+e"), Err(KeysError::Repeated));
    }
}
