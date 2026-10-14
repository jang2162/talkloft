//! 에디터 자동 완성용 JSON Schema(Draft 2020-12).
//!
//! 스키마는 타입과 값 형식만 본다. 제공자 참조, 단축키 겹침, `version` 변환처럼 파일을
//! 넘나드는 규칙은 `ConfigSet` 검증만 본다. 모르는 키는 경고만 하는 설계라 스키마도
//! 추가 키를 막지 않는다.

use schemars::schema_for;
use serde_json::Value;

use crate::config_file::Config;
use crate::dictionary::Dictionary;
use crate::profiles::ProfilesFile;
use crate::prompts::{ExamplesFile, StylesFile};
use crate::version::FileKind;
use crate::yaml;

/// 그 파일 종류의 스키마.
pub fn json_schema(kind: FileKind) -> Value {
    let (schema, title) = match kind {
        FileKind::Config => (schema_for!(Config), "talkloft config.yaml"),
        FileKind::Profiles => (schema_for!(ProfilesFile), "talkloft profiles.yaml"),
        FileKind::Dictionary => (schema_for!(Dictionary), "talkloft dictionary.yaml"),
        FileKind::Styles => (schema_for!(StylesFile), "talkloft prompts/styles.yaml"),
        FileKind::Examples => (schema_for!(ExamplesFile), "talkloft prompts/examples.yaml"),
    };
    let mut value = schema.to_value();
    if let Value::Object(map) = &mut value {
        map.insert("title".into(), title.into());
        // `version`은 기본값이 있어도 파일에 꼭 적어야 한다(읽을 때도 없으면 오류다).
        let required = map
            .entry("required")
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Value::Array(required) = required
            && !required.iter().any(|key| key == "version")
        {
            required.push("version".into());
        }
    }
    value
}

/// 스키마 파일 이름(`config.schema.json` 등).
pub fn schema_file_name(kind: FileKind) -> String {
    let name = kind.file_name();
    let stem = name.rsplit('/').next().unwrap_or(name);
    format!("{}.schema.json", stem.trim_end_matches(".yaml"))
}

/// YAML 원문을 스키마 검증용 JSON 값으로 바꾼다. 스칼라 해석은 설정을 읽을 때와 같다.
pub fn yaml_to_json(text: &str) -> Result<Value, String> {
    yaml::parse(text)
        .map(|document| document.value)
        .map_err(|error| match error.location {
            Some(at) => format!("{}:{}: {}", at.line, at.column, error.message),
            None => error.message,
        })
}
