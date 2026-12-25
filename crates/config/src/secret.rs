//! API 키 참조. 설정 파일에는 참조만 두고 평문 키는 거부한다(D-09, 구현 안내 규칙 5).
//!
//! 참조를 해석해 실제 키를 읽는 것은 talkloft-runtime이 한다. 이 크레이트는 형식만 검사한다.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// `keychain:<이름>` 또는 `env:<변수>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretRef {
    /// OS 보안 저장소의 항목. 서비스는 `talkloft`, 계정은 이 이름이다.
    Keychain(String),
    /// 환경 변수 이름.
    Env(String),
}

impl SecretRef {
    pub fn parse(text: &str) -> Result<Self, SecretRefError> {
        let (prefix, name, make): (_, _, fn(String) -> Self) =
            if let Some(name) = text.strip_prefix("keychain:") {
                ("keychain:", name, Self::Keychain)
            } else if let Some(name) = text.strip_prefix("env:") {
                ("env:", name, Self::Env)
            } else {
                return Err(SecretRefError::NotAReference);
            };
        let name = name.trim();
        if name.is_empty() {
            return Err(SecretRefError::EmptyName { prefix });
        }
        Ok(make(name.to_owned()))
    }
}

impl fmt::Display for SecretRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Keychain(name) => write!(f, "keychain:{name}"),
            Self::Env(name) => write!(f, "env:{name}"),
        }
    }
}

/// 오류 메시지에 원래 값을 넣지 않는다. 평문 키가 알림·로그로 새어 나가지 않게 하기 위해서다.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SecretRefError {
    #[error(
        "API 키는 `keychain:<이름>` 또는 `env:<변수>` 참조만 쓸 수 있습니다. 평문 키는 거부합니다. 키는 설정 창에서 보안 저장소에 저장하세요"
    )]
    NotAReference,
    #[error("`{prefix}` 뒤에 이름이 없습니다")]
    EmptyName { prefix: &'static str },
}

impl<'de> Deserialize<'de> for SecretRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SecretVisitor;

        impl<'de> Visitor<'de> for SecretVisitor {
            type Value = SecretRef;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("`keychain:<이름>` 또는 `env:<변수>` 문자열")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<SecretRef, E> {
                SecretRef::parse(value).map_err(E::custom)
            }

            // 아래는 serde 기본 구현이 값을 오류 문구에 넣으므로 값 없는 문구로 바꾼다.
            // 숫자만으로 된 키도 키다.
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<SecretRef, E> {
                Err(E::custom(SecretRefError::NotAReference))
            }

            fn visit_i64<E: de::Error>(self, _: i64) -> Result<SecretRef, E> {
                Err(E::custom(SecretRefError::NotAReference))
            }

            fn visit_u64<E: de::Error>(self, _: u64) -> Result<SecretRef, E> {
                Err(E::custom(SecretRefError::NotAReference))
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> Result<SecretRef, E> {
                Err(E::custom(SecretRefError::NotAReference))
            }

            fn visit_seq<A: de::SeqAccess<'de>>(self, _: A) -> Result<SecretRef, A::Error> {
                Err(de::Error::custom(SecretRefError::NotAReference))
            }

            fn visit_map<A: de::MapAccess<'de>>(self, _: A) -> Result<SecretRef, A::Error> {
                Err(de::Error::custom(SecretRefError::NotAReference))
            }
        }

        // `deserialize_str`이면 문자열이 아닌 값은 비지터를 거치지 않고 값이 든 오류가 난다.
        deserializer.deserialize_any(SecretVisitor)
    }
}

impl Serialize for SecretRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl JsonSchema for SecretRef {
    fn schema_name() -> Cow<'static, str> {
        "SecretRef".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "pattern": "^(keychain|env):\\s*\\S",
            "description": "API 키 참조. keychain:<이름>(OS 보안 저장소) 또는 env:<변수>. 평문 키는 거부한다."
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_keychain_and_env_references() {
        assert_eq!(
            SecretRef::parse("keychain:anthropic"),
            Ok(SecretRef::Keychain("anthropic".into()))
        );
        assert_eq!(
            SecretRef::parse("env:OPENAI_API_KEY"),
            Ok(SecretRef::Env("OPENAI_API_KEY".into()))
        );
    }

    #[test]
    fn rejects_plaintext_without_echoing_it() {
        let canary = "sk-ant-CANARY-0123456789";
        let error = SecretRef::parse(canary).unwrap_err();
        assert_eq!(error, SecretRefError::NotAReference);
        assert!(!error.to_string().contains("CANARY"));

        let de_error = serde_json::from_value::<SecretRef>(serde_json::json!(canary)).unwrap_err();
        assert!(!de_error.to_string().contains("CANARY"), "{de_error}");
    }

    #[test]
    fn rejects_non_string_values_without_echoing_them() {
        // 진단 가리기(de.rs)를 거치기 전, 비지터 자체가 값을 넣지 않는지 본다.
        for value in [
            serde_json::json!(9876543210123_u64),
            serde_json::json!(-9876543210123_i64),
            serde_json::json!(98765.4321),
            serde_json::json!(true),
            serde_json::json!([9876543210123_u64]),
            serde_json::json!({"k": 9876543210123_u64}),
        ] {
            let error = serde_json::from_value::<SecretRef>(value.clone()).unwrap_err();
            assert!(!error.to_string().contains("98765"), "{value}: {error}");
        }
    }

    #[test]
    fn rejects_empty_names() {
        assert!(SecretRef::parse("keychain:").is_err());
        assert!(SecretRef::parse("env:  ").is_err());
    }
}
