//! YAML 문서를 `serde_json::Value` 로 바꾼다. 타입 오류의 키 경로는 `serde_path_to_error` 가 붙인다.
//!
//! talkloft-config 의 YAML 읽기는 crate 내부(`pub(crate)`)라 쓸 수 없어 매니페스트에 필요한 만큼만 둔다.

use serde_json::{Map, Number, Value};
use yaml_rust2::{Yaml, YamlLoader};

#[derive(Debug)]
pub(crate) enum YamlError {
    Syntax {
        line: usize,
        column: usize,
        message: String,
    },
    /// 문서 구조 문제. `path` 는 `items[0].audio` 꼴.
    Invalid { path: String, message: String },
}

pub(crate) fn parse(text: &str) -> Result<Value, YamlError> {
    let docs = YamlLoader::load_from_str(text).map_err(|e| YamlError::Syntax {
        line: e.marker().line(),
        column: e.marker().col() + 1,
        message: e.info().to_owned(),
    })?;
    match docs.as_slice() {
        [] => Ok(Value::Null),
        [doc] => convert(doc, &mut String::new()),
        _ => Err(YamlError::Invalid {
            path: String::new(),
            message: "expected a single YAML document".to_owned(),
        }),
    }
}

fn convert(node: &Yaml, path: &mut String) -> Result<Value, YamlError> {
    let invalid = |path: &str, message: &str| YamlError::Invalid {
        path: path.to_owned(),
        message: message.to_owned(),
    };
    Ok(match node {
        Yaml::Null => Value::Null,
        Yaml::Boolean(b) => Value::Bool(*b),
        Yaml::Integer(i) => Value::Number((*i).into()),
        Yaml::Real(s) => s
            .parse::<f64>()
            .ok()
            .and_then(Number::from_f64)
            .map(Value::Number)
            .ok_or_else(|| invalid(path, "invalid number"))?,
        Yaml::String(s) => Value::String(s.clone()),
        Yaml::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                let len = path.len();
                path.push_str(&format!("[{i}]"));
                out.push(convert(item, path)?);
                path.truncate(len);
            }
            Value::Array(out)
        }
        Yaml::Hash(entries) => {
            let mut out = Map::new();
            for (key, value) in entries {
                let Yaml::String(key) = key else {
                    return Err(invalid(path, "mapping keys must be strings"));
                };
                let len = path.len();
                if !path.is_empty() {
                    path.push('.');
                }
                path.push_str(key);
                out.insert(key.clone(), convert(value, path)?);
                path.truncate(len);
            }
            Value::Object(out)
        }
        // 로더가 별칭을 펼쳐 주므로 여기 오는 것은 펼치지 못한 별칭뿐이다.
        Yaml::Alias(_) => return Err(invalid(path, "unresolved YAML alias")),
        Yaml::BadValue => return Err(invalid(path, "invalid YAML value")),
    })
}
