//! 설정 묶음(D-74 「설정 묶음」). 꼴은 기기와 같이 쓰는 `talkloft_config::bundle::Bundle` 이다(docs/guides/design/relay.md
//! 「설정 묶음의 꼴」) — 여기는 와이어의 `ConfigBundle` 과 옮기는 자리만 둔다.

pub use talkloft_config::bundle::{
    BUNDLE_SCHEMA, Bundle, BundleError, BundleLlm, BundlePrompts, BundleStt, MAX_BUDGET_MS,
};

/// 와이어의 `ConfigBundle` 과 [`Bundle`] 사이.
pub trait WireBundle: Sized {
    /// 와이어의 `ConfigBundle` 을 읽고 검증한다.
    fn from_wire(bundle: &talkloft_relay_proto::ConfigBundle) -> Result<Self, BundleError>;
    fn to_wire(&self) -> talkloft_relay_proto::ConfigBundle;
}

impl WireBundle for Bundle {
    fn from_wire(bundle: &talkloft_relay_proto::ConfigBundle) -> Result<Self, BundleError> {
        Bundle::from_json(bundle.schema, &bundle.value)
    }

    fn to_wire(&self) -> talkloft_relay_proto::ConfigBundle {
        talkloft_relay_proto::ConfigBundle {
            schema: BUNDLE_SCHEMA,
            value: self.to_json(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Bundle {
        Bundle {
            profile: serde_json::from_value(serde_json::json!({ "id": "coding" })).unwrap(),
            dictionary: talkloft_config::Dictionary {
                vocabulary: vec!["React".into()],
                ..talkloft_config::Dictionary::default()
            },
            language: talkloft_config::packs::default_layer().clone(),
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
    }
}
