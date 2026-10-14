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

    #[test]
    fn canonical_keys_rejects_malformed() {
        assert_eq!(canonical_keys("  "), Err(KeysError::Empty));
        assert_eq!(canonical_keys("ctrl++e"), Err(KeysError::EmptyPart));
        assert_eq!(canonical_keys("ctrl+control+e"), Err(KeysError::Repeated));
    }
}
