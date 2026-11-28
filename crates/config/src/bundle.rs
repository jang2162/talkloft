//! 설정 묶음(D-74 「설정 묶음」): 기기가 통합 처리 세션을 열 때 실어 보내는, 그 발화에 쓸 해석된 값. 와이어에서는
//! `talkloft-relay-proto` 의 `ConfigBundle { schema, value }` 이고 `value` 의 꼴이 [`Bundle`] 이다. 기기(`talkloft-host`)가
//! 만들고 릴레이(`apps/relay`)가 같은 타입·같은 검증으로 읽는다 — 꼴은 docs/guides/design/relay.md 「설정 묶음의 꼴」이
//! 원본이다.
//!
//! 칸은 이 크레이트의 타입 그대로다: 프로필(말투·지시문·`skip_llm_max_words`·`llm.enabled`), 언어 팩 층을 얹은 사전과
//! 그 언어 층(D-76), 프롬프트 사용자 층, STT 용어 쓰기, 발화 예산, 그 발화의 선택 텍스트 맥락. 제공자 정의·API 키·기기 설정은 싣지 않는다 —
//! 어느 STT·LLM 서버를 쓸지는 릴레이의 `relay.yaml` 이 정한다. 프로필의 `llm.chain` 같은 제공자 이름도 릴레이는 쓰지 않는다.
//!
//! 이 크레이트는 와이어 크레이트를 모르므로 `schema` 와 JSON 값으로 주고받는다([`Bundle::from_json`]·[`Bundle::to_json`]).
//! 사용자가 쓴 말(용어·지시문·선택 텍스트)이 들어 있어 이 타입의 `Debug` 는 개수만 낸다.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::dictionary::Dictionary;
use crate::packs::{LanguageLayer, default_layer};
use crate::profiles::Profile;
use crate::prompts::{ExamplesFile, Prompts, StylesFile};

/// 가장 새 묶음 스키마 판. 설정 DB 스키마 판(`talkloft_store::SETTINGS_SCHEMA_VERSION`)과 같다 — 설정 값의 꼴은 설정
/// DB 스키마 판이 정한다(`version.rs`). 이 크레이트는 store 를 모르므로 값을 옮겨 적고, 시험(릴레이·host)이 둘이 같은지
/// 본다(설정 DB 판이 오르면 시험이 실패해 이 값과 묶음 꼴을 함께 보게 한다).
///
/// 3판(D-76 작업 B): `language` 칸을 더하고 `dictionary` 가 합친 사전이 됐다. 2판 묶음은 `language` 가 없어 내장 기본 층
/// (`ko` + `[en]`)으로 읽는다 — 그때 기기의 정리 프롬프트가 그 층이었다.
pub const BUNDLE_SCHEMA: u32 = 3;

/// 발화 예산(`budget_ms`)의 상한. 기기 `finish_timeout_ms` 의 상한(120초, [`crate::pipeline::MAX_RELAY_FINISH_TIMEOUT_MS`])과
/// 같다 — 그보다 긴 예산은 기기가 기다리지 못한다.
pub const MAX_BUDGET_MS: u32 = crate::pipeline::MAX_RELAY_FINISH_TIMEOUT_MS;

/// 묶음의 꼴. JSON 은 모르는 칸을 거부한다(기기가 새 칸을 더했으면 `schema` 를 올린다).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    /// 그 발화의 프로필. 프로필이 없는 발화는 기본값 프로필(`{"id": ""}`)이다.
    pub profile: Profile,
    /// 사용자 사전에 언어 팩 사전을 얹은 합친 사전(D-76 「팩 항목과 사용자 항목 합치기」). 치환·STT 용어·프롬프트 용어가
    /// 이것을 쓴다.
    pub dictionary: Dictionary,
    /// 그 발화의 언어 층(주 언어 팩 + 고른 혼용 칸, 3판). 정리 프롬프트의 언어 자리·치환의 붙는 꼴 방식·트레이스의 팩
    /// 판이 이것을 쓴다. 없으면(2판 묶음) 내장 기본 층이다.
    #[serde(default = "default_language")]
    pub language: LanguageLayer,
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
            .field("language_pack", &self.language.pack_id)
            .field("vocabulary", &self.dictionary.vocabulary.len())
            .field("replacements", &self.dictionary.replacements.len())
            .field(
                "selected_text",
                &self.selected_text.as_ref().map(|t| t.chars().count()),
            )
            .finish_non_exhaustive()
    }
}

fn default_language() -> LanguageLayer {
    default_layer().clone()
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
    /// 와이어 묶음(`schema`, JSON 값)을 읽고 검증한다.
    pub fn from_json(schema: u32, value: &serde_json::Value) -> Result<Self, BundleError> {
        if schema > BUNDLE_SCHEMA {
            return Err(BundleError::NewerSchema { found: schema });
        }
        if schema == 0 {
            return Err(BundleError::ZeroSchema);
        }
        // serde 의 문구는 받은 값을 되읊을 수 있어(용어·지시문) 종류와 자리만 싣는다.
        let bundle = Self::deserialize(value)
            .map_err(|e| BundleError::Invalid(format!("{:?} error", e.classify())))?;
        if bundle.llm.budget_ms == 0 || bundle.llm.budget_ms > MAX_BUDGET_MS {
            return Err(BundleError::Invalid(format!(
                "llm.budget_ms must be 1 to {MAX_BUDGET_MS}"
            )));
        }
        Ok(bundle)
    }

    /// 와이어에 실을 JSON 값. 스키마 판은 [`BUNDLE_SCHEMA`] 다.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).expect("config types serialize to JSON")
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
            language: default_layer().clone(),
            prompts: BundlePrompts::default(),
            stt: BundleStt {
                use_vocabulary: true,
            },
            llm: BundleLlm { budget_ms: 3500 },
            selected_text: Some("SELECTED-CANARY".into()),
        }
    }

    #[test]
    fn bundles_round_trip_and_newer_schemas_are_refused() {
        let value = sample().to_json();
        assert_eq!(Bundle::from_json(BUNDLE_SCHEMA, &value).unwrap(), sample());
        assert_eq!(
            Bundle::from_json(BUNDLE_SCHEMA + 1, &value),
            Err(BundleError::NewerSchema {
                found: BUNDLE_SCHEMA + 1
            })
        );
        assert_eq!(Bundle::from_json(0, &value), Err(BundleError::ZeroSchema));
    }

    /// 2판 묶음(D-76 B 전 기기)에는 `language` 가 없다. 그때 기기 정리기의 층이던 내장 기본 층으로 읽는다.
    #[test]
    fn a_version_two_bundle_reads_the_built_in_language_layer() {
        let mut value = sample().to_json();
        value.as_object_mut().unwrap().remove("language");
        let bundle = Bundle::from_json(2, &value).unwrap();
        assert_eq!(&bundle.language, default_layer());
        let mut other = sample();
        other.language.mixed.clear();
        assert_eq!(
            Bundle::from_json(BUNDLE_SCHEMA, &other.to_json()).unwrap(),
            other,
            "the layer travels as is"
        );
    }

    #[test]
    fn invalid_bundles_do_not_echo_their_content() {
        let mut value = sample().to_json();
        value["selected_text"] = serde_json::json!(42);
        value["profile"]["llm"]["instructions"] = serde_json::json!(["INSTRUCTION-CANARY"]);
        let error = Bundle::from_json(BUNDLE_SCHEMA, &value)
            .unwrap_err()
            .to_string();
        assert!(!error.contains("CANARY"), "{error}");
        let mut value = sample().to_json();
        value["llm"]["budget_ms"] = serde_json::json!(0);
        assert!(matches!(
            Bundle::from_json(BUNDLE_SCHEMA, &value),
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
