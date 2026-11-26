//! JSON Schema 출력 시험. 스키마를 실제로 파일로 써 보고, 그 파일로 YAML을 검증한다.

use std::fs;

use serde_json::Value;
use talkloft_config::defaults::{DEFAULT_FILES, default_text};
use talkloft_config::schema::{json_schema, schema_file_name, yaml_to_json};
use talkloft_config::{FileKind, Platform};

fn validator(kind: FileKind) -> jsonschema::Validator {
    // 디스크에 쓴 스키마를 다시 읽어 검증한다. 에디터가 받는 것과 같은 경로다.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(schema_file_name(kind));
    fs::write(
        &path,
        serde_json::to_string_pretty(&json_schema(kind)).unwrap(),
    )
    .unwrap();
    let schema: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    jsonschema::validator_for(&schema).unwrap()
}

fn errors(kind: FileKind, yaml: &str) -> Vec<String> {
    let instance = yaml_to_json(yaml).unwrap();
    validator(kind)
        .iter_errors(&instance)
        .map(|e| format!("{} at {}", e, e.instance_path()))
        .collect()
}

#[test]
fn every_file_kind_has_a_draft_2020_12_schema_with_version() {
    for kind in FileKind::ALL {
        let schema = json_schema(kind);
        assert_eq!(
            schema["$schema"], "https://json-schema.org/draft/2020-12/schema",
            "{kind:?}"
        );
        assert!(schema["properties"]["version"].is_object(), "{kind:?}");
        assert!(schema_file_name(kind).ends_with(".schema.json"));
    }
}

#[test]
fn default_files_validate_against_their_schemas() {
    for platform in [Platform::MacOs, Platform::Windows, Platform::Android] {
        for kind in DEFAULT_FILES {
            let text = default_text(kind, platform).unwrap();
            assert_eq!(errors(kind, &text), Vec::<String>::new(), "{kind:?}");
        }
    }
}

#[test]
fn schema_rejects_plaintext_api_keys() {
    let yaml = "version: 1\nllm:\n  providers:\n    x: { type: anthropic, model: m, api_key: sk-ant-123 }\n";
    assert_eq!(errors(FileKind::Config, yaml).len(), 1);
    let ok = "version: 1\nllm:\n  providers:\n    x: { type: anthropic, model: m, api_key: 'env:KEY' }\n";
    assert_eq!(errors(FileKind::Config, ok), Vec::<String>::new());
}

#[test]
fn schema_rejects_unknown_enum_values() {
    let yaml = "version: 1\nhotkeys:\n  record: { keys: f1, mode: hold }\n";
    assert!(!errors(FileKind::Config, yaml).is_empty());
    let yaml = "version: 1\nprofiles:\n  - id: a\n    output: { mode: instant }\n";
    assert!(!errors(FileKind::Profiles, yaml).is_empty());
}

#[test]
fn schema_allows_unknown_keys_like_the_loader() {
    let yaml = "version: 1\nfuture_section: { a: 1 }\n";
    assert_eq!(errors(FileKind::Config, yaml), Vec::<String>::new());
}

#[test]
fn schema_requires_profile_id() {
    let yaml = "version: 1\nprofiles:\n  - name: no id\n";
    assert!(!errors(FileKind::Profiles, yaml).is_empty());
}

#[test]
#[ignore = "수동 확인용: 스키마를 TALKLOFT_SCHEMA_DIR에 쓴다"]
fn dump_schemas() {
    let dir = std::env::var("TALKLOFT_SCHEMA_DIR").unwrap();
    for kind in FileKind::ALL {
        let path = std::path::Path::new(&dir).join(schema_file_name(kind));
        fs::write(
            path,
            serde_json::to_string_pretty(&json_schema(kind)).unwrap(),
        )
        .unwrap();
    }
}
