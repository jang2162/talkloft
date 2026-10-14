//! 파일 하나를 읽어 타입으로 바꾼다: YAML 읽기 → `version` 확인·변환 → 역직렬화.
//! 모르는 키는 경고로, 문법·타입 오류는 위치가 붙은 오류로 돌려준다.

use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::diagnostic::{Diagnostic, KeyPath, Severity};
use crate::version::{self, CURRENT_VERSION, FileKind};
use crate::yaml::{self, SpanIndex};

/// 읽은 파일의 경로와 위치 표. 검증이 진단에 위치를 붙일 때 쓴다.
#[derive(Debug, Clone)]
pub(crate) struct FileContext {
    pub path: PathBuf,
    pub spans: SpanIndex,
}

impl FileContext {
    /// 값의 위치를 가리키는 진단.
    pub fn at_value(&self, severity: Severity, path: KeyPath, message: String) -> Diagnostic {
        Diagnostic {
            severity,
            file: self.path.clone(),
            location: self.spans.value(&path),
            path,
            message,
        }
    }

    /// 키 이름의 위치를 가리키는 진단.
    pub fn at_key(&self, severity: Severity, path: KeyPath, message: String) -> Diagnostic {
        Diagnostic {
            severity,
            file: self.path.clone(),
            location: self.spans.key(&path),
            path,
            message,
        }
    }
}

#[derive(Debug)]
pub(crate) struct ParsedFile<T> {
    pub value: T,
    pub context: FileContext,
    /// 모르는 키, 새 버전 파일 등.
    pub warnings: Vec<Diagnostic>,
}

pub(crate) fn read_typed<T: DeserializeOwned>(
    kind: FileKind,
    path: &Path,
    text: &str,
) -> Result<ParsedFile<T>, Vec<Diagnostic>> {
    let document = yaml::parse(text).map_err(|error| {
        vec![Diagnostic {
            severity: Severity::Error,
            file: path.to_path_buf(),
            location: error.location,
            path: error.path,
            message: error.message,
        }]
    })?;
    let context = FileContext {
        path: path.to_path_buf(),
        spans: document.spans,
    };
    let mut warnings = Vec::new();

    let version = check_version(&context, &document.value)?;
    if version > CURRENT_VERSION {
        warnings.push(context.at_value(
            Severity::Warning,
            KeyPath::root().key("version"),
            format!(
                "이 앱이 아는 형식(version {CURRENT_VERSION})보다 새 파일이다. 아는 키만 읽는다"
            ),
        ));
    }
    let value = version::migrate(kind, version, document.value);

    let mut ignored = Vec::new();
    let mut on_ignored = |path: serde_ignored::Path<'_>| ignored.push(ignored_path(&path));
    let result =
        serde_path_to_error::deserialize(serde_ignored::Deserializer::new(&value, &mut on_ignored));
    let value: T = result.map_err(|error| {
        let path = error_path(error.path());
        let message = mask_quoted(&error.into_inner().to_string());
        vec![context.at_value(Severity::Error, path, message)]
    })?;

    for path in ignored {
        warnings.push(context.at_key(Severity::Warning, path, "모르는 키다. 무시한다".to_owned()));
    }
    Ok(ParsedFile {
        value,
        context,
        warnings,
    })
}

fn check_version(context: &FileContext, value: &Value) -> Result<u32, Vec<Diagnostic>> {
    let root = KeyPath::root();
    let Value::Object(entries) = value else {
        let message = if value.is_null() {
            "파일이 비어 있다. 맨 위에 `version: 1`이 있어야 한다"
        } else {
            "파일 최상위는 키: 값 맵이어야 한다"
        };
        return Err(vec![context.at_value(
            Severity::Error,
            root,
            message.to_owned(),
        )]);
    };
    let Some(version) = entries.get("version") else {
        return Err(vec![context.at_value(
            Severity::Error,
            root,
            "`version`이 없다. 맨 위에 `version: 1`을 둔다".to_owned(),
        )]);
    };
    match version.as_u64().map(u32::try_from) {
        Some(Ok(version)) if version >= 1 => Ok(version),
        _ => Err(vec![context.at_value(
            Severity::Error,
            root.key("version"),
            "`version`은 1 이상의 정수여야 한다".to_owned(),
        )]),
    }
}

fn ignored_path(path: &serde_ignored::Path<'_>) -> KeyPath {
    use serde_ignored::Path;
    match path {
        Path::Root => KeyPath::root(),
        Path::Seq { parent, index } => ignored_path(parent).index(*index),
        Path::Map { parent, key } => ignored_path(parent).key(key.clone()),
        Path::Some { parent }
        | Path::NewtypeStruct { parent }
        | Path::NewtypeVariant { parent } => ignored_path(parent),
    }
}

fn error_path(path: &serde_path_to_error::Path) -> KeyPath {
    use serde_path_to_error::Segment as S;
    path.iter()
        .fold(KeyPath::root(), |path, segment| match segment {
            S::Seq { index } => path.index(*index),
            S::Map { key } => path.key(key.clone()),
            S::Enum { .. } | S::Unknown => path,
        })
}

/// serde 오류 문구 속 큰따옴표 값(`invalid type: string "..."`)을 가린다. 사용자 값이
/// 알림·로그로 나가지 않게 하기 위해서다. 열거값 이름은 백틱으로 나오므로 남는다.
fn mask_quoted(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut inside = false;
    let mut chars = message.chars();
    while let Some(c) = chars.next() {
        match (c, inside) {
            ('"', false) => {
                inside = true;
                out.push_str("\"…\"");
            }
            ('"', true) => inside = false,
            ('\\', true) => {
                chars.next();
            }
            (_, true) => {}
            (c, false) => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config_file::Config;
    use crate::diagnostic::Location;

    fn read(text: &str) -> Result<ParsedFile<Config>, Vec<Diagnostic>> {
        read_typed(FileKind::Config, Path::new("config.yaml"), text)
    }

    fn only(diagnostics: Vec<Diagnostic>) -> Diagnostic {
        assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
        diagnostics.into_iter().next().unwrap()
    }

    #[test]
    fn reads_a_minimal_file_with_design_defaults() {
        let parsed = read("version: 1\n").unwrap();
        assert_eq!(parsed.value, Config::default());
        assert!(parsed.warnings.is_empty());
    }

    #[test]
    fn missing_version_is_an_error() {
        let error = only(read("vad:\n  pause_ms: 300\n").unwrap_err());
        assert!(error.is_error());
        assert!(error.path.is_root());
        assert_eq!(error.location, Some(Location { line: 1, column: 1 }));
        assert!(error.message.contains("version"), "{}", error.message);
    }

    #[test]
    fn version_must_be_a_positive_integer() {
        for text in ["version: one\n", "version: 0\n", "version: 1.5\n"] {
            let error = only(read(text).unwrap_err());
            assert_eq!(error.path, KeyPath::parse("version"), "{text}");
            assert_eq!(
                error.location,
                Some(Location {
                    line: 1,
                    column: 10
                })
            );
        }
    }

    #[test]
    fn newer_version_is_read_with_a_warning() {
        let parsed = read("version: 99\nvad:\n  pause_ms: 300\n").unwrap();
        assert_eq!(parsed.value.version, 99);
        assert_eq!(parsed.value.vad.pause_ms, 300);
        let warning = only(parsed.warnings);
        assert_eq!(warning.severity, Severity::Warning);
        assert_eq!(warning.path, KeyPath::parse("version"));
    }

    #[test]
    fn unknown_keys_are_warnings_with_key_location() {
        let parsed = read("version: 1\nhotkeys:\n  recrod: f1\n").unwrap();
        let warning = only(parsed.warnings);
        assert_eq!(warning.severity, Severity::Warning);
        assert_eq!(warning.path, KeyPath::parse("hotkeys.recrod"));
        assert_eq!(warning.location, Some(Location { line: 3, column: 3 }));
    }

    #[test]
    fn unknown_keys_inside_custom_forms_are_found() {
        let parsed = read("version: 1\nhotkeys:\n  record: { keys: f1, mdoe: toggle }\n").unwrap();
        let warning = only(parsed.warnings);
        assert_eq!(warning.path, KeyPath::parse("hotkeys.record.mdoe"));
    }

    #[test]
    fn type_errors_carry_path_and_location() {
        let error = only(read("version: 1\nvad:\n  pause_ms: abc\n").unwrap_err());
        assert!(error.is_error());
        assert_eq!(error.path, KeyPath::parse("vad.pause_ms"));
        assert_eq!(
            error.location,
            Some(Location {
                line: 3,
                column: 13
            })
        );
    }

    #[test]
    fn type_errors_do_not_echo_string_values() {
        let error = only(read("version: 1\nvad:\n  pause_ms: \"SECRET-ish\"\n").unwrap_err());
        assert!(!error.message.contains("SECRET-ish"), "{}", error.message);
    }

    #[test]
    fn plaintext_api_key_is_rejected_at_its_location() {
        let text = "version: 1\nllm:\n  providers:\n    x:\n      type: anthropic\n      model: m\n      api_key: sk-ant-CANARY-42\n";
        let error = only(read(text).unwrap_err());
        assert_eq!(error.path, KeyPath::parse("llm.providers.x.api_key"));
        assert_eq!(
            error.location,
            Some(Location {
                line: 7,
                column: 16
            })
        );
        assert!(!error.to_string().contains("CANARY"), "{error}");
    }

    #[test]
    fn missing_required_field_points_at_the_enclosing_map() {
        let text = "version: 1\nllm:\n  providers:\n    x:\n      type: anthropic\n";
        let error = only(read(text).unwrap_err());
        assert_eq!(error.path, KeyPath::parse("llm.providers.x"));
        assert_eq!(error.location, Some(Location { line: 5, column: 7 }));
        assert!(error.message.contains("model"), "{}", error.message);
    }

    #[test]
    fn yaml_syntax_errors_become_diagnostics() {
        let error = only(read("version: 1\nvad: [\n").unwrap_err());
        assert!(error.is_error());
        assert!(error.location.is_some());
    }

    #[test]
    fn top_level_must_be_a_map() {
        let error = only(read("- version\n").unwrap_err());
        assert!(error.path.is_root());
    }
}
