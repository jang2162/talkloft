//! 앱을 가리키는 목록(macOS 번들 ID, Windows 실행 파일 이름).

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

/// 앱 집합. YAML에서는 `{ macos_bundle: [...], windows_exe: [...] }`로 쓴다.
///
/// 목록만 쓴 형식(`exclude_apps: []`, selection-context.md 예시)도 받는다. 이때 각 항목은
/// 번들 ID로도 실행 파일 이름으로도 비교한다. 두 표기는 모양이 달라(`com.x.y` 대 `X.exe`)
/// 서로 잘못 맞을 일이 없다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct AppSet {
    pub macos_bundle: Vec<String>,
    pub windows_exe: Vec<String>,
}

impl AppSet {
    pub fn is_empty(&self) -> bool {
        self.macos_bundle.is_empty() && self.windows_exe.is_empty()
    }
}

impl<'de> Deserialize<'de> for AppSet {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Full {
            #[serde(default)]
            macos_bundle: Vec<String>,
            #[serde(default)]
            windows_exe: Vec<String>,
        }

        struct AppSetVisitor;

        impl<'de> Visitor<'de> for AppSetVisitor {
            type Value = AppSet;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("{ macos_bundle, windows_exe } 맵 또는 앱 이름 목록")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<AppSet, A::Error> {
                let names = Vec::<String>::deserialize(de::value::SeqAccessDeserializer::new(seq))?;
                Ok(AppSet {
                    macos_bundle: names.clone(),
                    windows_exe: names,
                })
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<AppSet, A::Error> {
                let full = Full::deserialize(de::value::MapAccessDeserializer::new(map))?;
                Ok(AppSet {
                    macos_bundle: full.macos_bundle,
                    windows_exe: full.windows_exe,
                })
            }
        }

        deserializer.deserialize_any(AppSetVisitor)
    }
}

impl JsonSchema for AppSet {
    fn schema_name() -> Cow<'static, str> {
        "AppSet".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "앱 목록. { macos_bundle: [번들 ID], windows_exe: [실행 파일] } 또는 두 OS 공통 이름 목록.",
            "oneOf": [
                { "type": "array", "items": { "type": "string" } },
                {
                    "type": "object",
                    "properties": {
                        "macos_bundle": { "type": "array", "items": { "type": "string" } },
                        "windows_exe": { "type": "array", "items": { "type": "string" } }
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
    fn reads_map_form() {
        let set: AppSet = serde_json::from_value(
            json!({"macos_bundle": ["com.apple.mail"], "windows_exe": ["OUTLOOK.EXE"]}),
        )
        .unwrap();
        assert_eq!(set.macos_bundle, ["com.apple.mail"]);
        assert_eq!(set.windows_exe, ["OUTLOOK.EXE"]);
    }

    #[test]
    fn reads_list_form_for_both_platforms() {
        let set: AppSet = serde_json::from_value(json!(["KeePassXC.exe"])).unwrap();
        assert_eq!(set.macos_bundle, ["KeePassXC.exe"]);
        assert_eq!(set.windows_exe, ["KeePassXC.exe"]);
        let empty: AppSet = serde_json::from_value(json!([])).unwrap();
        assert!(empty.is_empty());
    }
}
