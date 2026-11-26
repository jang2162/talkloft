//! 설정 묶음(D-74 「설정 묶음」): 기기가 세션을 열 때 실어 보내는, 그 발화에 쓸 해석된 값. 와이어에서는
//! `ConfigBundle { schema, value }` 의 `value` 이고, 그 꼴이 이 모듈의 [`Bundle`] 이다. 기기(host, 작업 D)가 같은 꼴로
//! 만든다 — 꼴은 docs/guides/design/relay.md 「설정 묶음의 꼴」이 원본이다.
//!
//! 칸은 `talkloft-config` 의 타입 그대로다: 프로필(말투·지시문·`skip_llm_max_words`·`llm.enabled`), 언어 팩 층을 얹은
//! 사전, 프롬프트 사용자 층, STT 용어 쓰기, 발화 예산, 그 발화의 선택 텍스트 맥락. 제공자 정의·API 키·기기 설정은 싣지
//! 않는다 — 어느 STT·LLM 서버를 쓸지는 릴레이의 `relay.yaml` 이 정한다. 프로필의 `llm.chain` 같은 제공자 이름도 릴레이는
//! 쓰지 않는다.
//!
//! 사용자가 쓴 말(용어·지시문·선택 텍스트)이 들어 있어 이 타입의 `Debug` 는 개수만 낸다.

use std::fmt;

use serde::{Deserialize, Serialize};
use talkloft_config::{Dictionary, ExamplesFile, Profile, Prompts, StylesFile};

/// 릴레이가 읽는 가장 새 묶음 스키마 판. 설정 DB 스키마 판(`talkloft_store::SETTINGS_SCHEMA_VERSION`)과 같다 — 설정
/// 값의 꼴은 설정 DB 스키마 판이 정한다(config `version.rs`). 릴레이는 store 를 링크하지 않으므로 값을 옮겨 적고, 시험이
/// 둘이 같은지 본다(설정 DB 판이 오르면 시험이 실패해 이 값과 묶음 꼴을 함께 보게 한다).
pub const BUNDLE_SCHEMA: u32 = 2;

/// 발화 예산(`budget_ms`)의 상한. 기기 `finish_timeout_ms` 의 상한(120초)과 같다 — 그보다 긴 예산은 기기가 기다리지 못한다.
pub const MAX_BUDGET_MS: u32 = 120_000;

/// 묶음의 꼴. JSON 은 모르는 칸을 거부한다(기기가 새 칸을 더했으면 `schema` 를 올린다).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    /// 그 발화의 프로필. 프로필이 없는 발화는 기본값 프로필(`{"id": ""}`)이다.
    pub profile: Profile,
    /// 언어 팩 층(D-76)을 얹은 사전. 치환·STT 용어·프롬프트 용어가 이것을 쓴다.
    pub dictionary: Dictionary,
    /// 프롬프트 사용자 층.
    #[serde(default)]
    pub prompts: BundlePrompts,
    pub stt: BundleStt,
    pub llm: BundleLlm,
    /// 받아쓰기 방식의 선택 텍스트 맥락(D-20). 그 프로필이 쓰고 이번 발화에 있을 때만.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_text: Option<String>,
}

impl fmt::Debug for Bundle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Bundle")
            .field("profile_id", &self.profile.id)
            .field("vocabulary", &self.dictionary.vocabulary.len())
            .field("replacements", &self.dictionary.replacements.len())
            .field(
                "selected_text",
                &self.selected_text.as_ref().map(|t| t.chars().count()),
            )
            .finish_non_exhaustive()
    }
}

/// `prompts/` 의 세 층(`rules.md`, `styles.yaml`, `examples.yaml`).
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct BundlePrompts {
    pub rules: Option<String>,
    pub styles: StylesFile,
    pub examples: ExamplesFile,
}

impl BundlePrompts {
    pub fn to_prompts(&self) -> Prompts {
        Prompts {
            rules: self.rules.clone(),
            styles: self.styles.clone(),
            examples: self.examples.clone(),
        }
    }

    pub fn from_prompts(prompts: &Prompts) -> Self {
        Self {
            rules: prompts.rules.clone(),
            styles: prompts.styles.clone(),
            examples: prompts.examples.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleStt {
    /// 기기 `stt.use_vocabulary`. 켜져 있으면 사전의 `vocabulary` 를 STT 에 싣는다(업스트림이 받으면).
    pub use_vocabulary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleLlm {
    /// 키를 뗀 뒤부터 잰 정리 예산(기기 `llm.budget_ms`).
    pub budget_ms: u32,
}

/// 묶음을 읽지 못한 까닭. 받은 값은 싣지 않는다.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BundleError {
    #[error(
        "bundle schema {found} is newer than this relay reads ({BUNDLE_SCHEMA}); update the relay"
    )]
    NewerSchema { found: u32 },
    #[error("bundle schema 0 is not a schema")]
    ZeroSchema,
    #[error("invalid bundle ({0})")]
    Invalid(String),
}

impl Bundle {
    /// 와이어의 `ConfigBundle` 을 읽고 검증한다.
    pub fn from_wire(bundle: &talkloft_relay_proto::ConfigBundle) -> Result<Self, BundleError> {
        if bundle.schema > BUNDLE_SCHEMA {
            return Err(BundleError::NewerSchema {
                found: bundle.schema,
            });
        }
        if bundle.schema == 0 {
            return Err(BundleError::ZeroSchema);
        }
        // serde 의 문구는 받은 값을 되읊을 수 있어(용어·지시문) 종류와 자리만 싣는다.
        let value: Self = serde_json::from_value(bundle.value.clone())
            .map_err(|e| BundleError::Invalid(format!("{:?} error", e.classify())))?;
        if value.llm.budget_ms == 0 || value.llm.budget_ms > MAX_BUDGET_MS {
            return Err(BundleError::Invalid(format!(
                "llm.budget_ms must be 1 to {MAX_BUDGET_MS}"
            )));
        }
        Ok(value)
    }

    pub fn to_wire(&self) -> talkloft_relay_proto::ConfigBundle {
        talkloft_relay_proto::ConfigBundle {
            schema: BUNDLE_SCHEMA,
            value: serde_json::to_value(self).expect("config types serialize to JSON"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Bundle {
        Bundle {
            profile: serde_json::from_value(serde_json::json!({ "id": "coding" })).unwrap(),
            dictionary: Dictionary {
                vocabulary: vec!["React".into()],
                ..Dictionary::default()
            },
            prompts: BundlePrompts::default(),
            stt: BundleStt {
                use_vocabulary: true,
            },
            llm: BundleLlm { budget_ms: 3500 },
            selected_text: Some("SELECTED-CANARY".into()),
        }
    }

    #[test]
    fn the_bundle_schema_is_the_settings_db_schema() {
        assert_eq!(BUNDLE_SCHEMA, talkloft_store::SETTINGS_SCHEMA_VERSION);
    }

    #[test]
    fn bundles_round_trip_and_newer_schemas_are_refused() {
        let wire = sample().to_wire();
        assert_eq!(Bundle::from_wire(&wire).unwrap(), sample());
        let newer = talkloft_relay_proto::ConfigBundle {
            schema: BUNDLE_SCHEMA + 1,
            ..wire.clone()
        };
        assert_eq!(
            Bundle::from_wire(&newer),
            Err(BundleError::NewerSchema {
                found: BUNDLE_SCHEMA + 1
            })
        );
    }

    #[test]
    fn invalid_bundles_do_not_echo_their_content() {
        let mut value = sample().to_wire().value;
        value["selected_text"] = serde_json::json!(42);
        value["profile"]["llm"]["instructions"] = serde_json::json!(["INSTRUCTION-CANARY"]);
        let error = Bundle::from_wire(&talkloft_relay_proto::ConfigBundle {
            schema: BUNDLE_SCHEMA,
            value,
        })
        .unwrap_err()
        .to_string();
        assert!(!error.contains("CANARY"), "{error}");
        let mut value = sample().to_wire().value;
        value["llm"]["budget_ms"] = serde_json::json!(0);
        assert!(matches!(
            Bundle::from_wire(&talkloft_relay_proto::ConfigBundle {
                schema: BUNDLE_SCHEMA,
                value
            }),
            Err(BundleError::Invalid(_))
        ));
        // Debug 는 내용을 싣지 않는다.
        let shown = format!("{:?}", sample());
        assert!(
            !shown.contains("CANARY") && !shown.contains("React"),
            "{shown}"
        );
    }
}
