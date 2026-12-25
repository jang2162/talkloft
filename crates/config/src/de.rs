//! 파일 하나를 읽어 타입으로 바꾼다: YAML 읽기 → `version` 확인·변환 → 역직렬화.
//! 모르는 키는 경고로, 문법·타입 오류는 위치가 붙은 오류로 돌려준다.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::diagnostic::{Diagnostic, DiagnosticKind, KeyPath, Location, Segment, Severity};
use crate::secret::SecretRef;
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
        let location = self.spans.value(&path);
        self.diagnostic(severity, location, &path, &message)
    }

    /// 키 이름의 위치를 가리키는 진단.
    pub fn at_key(&self, severity: Severity, path: KeyPath, message: String) -> Diagnostic {
        let location = self.spans.key(&path);
        self.diagnostic(severity, location, &path, &message)
    }

    /// 위치는 원래 경로로 찾고, 보여 줄 경로와 문구에서는 비밀처럼 보이는 낱말을 가린다. 맵 키(제공자 ID, 모르는 키
    /// 이름)에 붙여 넣은 API 키가 경로와 참조 오류 문구(「제공자 `…`가 없다」)로 나가지 않게 한다 — 진단은 알림과
    /// 로그로 나간다(구현 안내 규칙 3·5).
    fn diagnostic(
        &self,
        severity: Severity,
        location: Option<Location>,
        path: &KeyPath,
        message: &str,
    ) -> Diagnostic {
        Diagnostic {
            severity,
            kind: DiagnosticKind::General,
            file: self.path.clone(),
            location,
            path: mask_secret_like_keys(path),
            message: mask_secret_like_words(message),
        }
    }
}

#[derive(Debug)]
pub(crate) struct ParsedFile<T> {
    pub value: T,
    pub context: FileContext,
    /// 모르는 키, 새 버전 파일 등.
    pub warnings: Vec<Diagnostic>,
    /// 버전 변환을 마친 값 트리. 모르는 키도 그대로 들어 있다.
    pub raw: Value,
    /// 모르는 키의 원래 경로(진단에서처럼 가리지 않은 것). 가져오기가 `raw`에서 뺀다.
    pub unknown: Vec<KeyPath>,
}

pub(crate) fn read_typed<T: DeserializeOwned>(
    kind: FileKind,
    path: &Path,
    text: &str,
) -> Result<ParsedFile<T>, Vec<Diagnostic>> {
    // 파싱 오류(같은 키 두 번 등)도 경로에 키가 든다. 검증 진단과 같이 가린다.
    let document = yaml::parse(text).map_err(|error| {
        vec![Diagnostic {
            severity: Severity::Error,
            kind: DiagnosticKind::General,
            file: path.to_path_buf(),
            location: error.location,
            path: mask_secret_like_keys(&error.path),
            message: mask_secret_like_words(&error.message),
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
                "이 앱이 아는 형식(version {CURRENT_VERSION})보다 새 파일입니다. 아는 키만 읽습니다"
            ),
        ));
    }
    let raw = version::migrate(kind, version, document.value);
    let (value, unknown) = decode(&context, &raw, &mut warnings)?;
    Ok(ParsedFile {
        value,
        context,
        warnings,
        raw,
        unknown,
    })
}

/// 값 트리를 타입으로 읽는다. 모르는 키는 `warnings`에 경고로 더하고 그 원래 경로를 돌려준다. 오류가 있으면
/// 오류 뒤에 그때까지의 경고를 붙여 돌려준다. YAML 파일과 설정 DB의 값이 같이 쓴다.
pub(crate) fn decode<T: DeserializeOwned>(
    context: &FileContext,
    raw: &Value,
    warnings: &mut Vec<Diagnostic>,
) -> Result<(T, Vec<KeyPath>), Vec<Diagnostic>> {
    let mut ignored = Vec::new();
    let mut on_ignored = |path: serde_ignored::Path<'_>| ignored.push(ignored_path(&path));
    let result =
        serde_path_to_error::deserialize(serde_ignored::Deserializer::new(raw, &mut on_ignored));
    let value: T = result.map_err(|error| {
        let path = error_path(error.path());
        let message = mask_values(&error.into_inner().to_string());
        let mut errors = vec![context.at_value(Severity::Error, path, message)];
        errors.append(warnings);
        errors
    })?;

    let mut errors = Vec::new();
    for path in &ignored {
        let plaintext_secret = path
            .segments()
            .last()
            .is_some_and(|last| matches!(last, Segment::Key(name) if is_secret_name(name)))
            && lookup(raw, path).is_some_and(is_plaintext);
        let diagnostic = if plaintext_secret {
            context.at_key(
                Severity::Error,
                path.clone(),
                "알 수 없는 키지만 API 키 자리로 보이고 값이 참조가 아닙니다. 평문 키는 거부합니다. 키는 보안 저장소에 저장하고 `keychain:<이름>`·`env:<변수>`로 지정하세요".to_owned(),
            )
        } else {
            context.at_key(
                Severity::Warning,
                path.clone(),
                "알 수 없는 키입니다. 무시합니다".to_owned(),
            )
        };
        if diagnostic.is_error() {
            errors.push(diagnostic);
        } else {
            warnings.push(diagnostic);
        }
    }
    if !errors.is_empty() {
        errors.append(warnings);
        return Err(errors);
    }
    Ok((value, ignored))
}

/// 설정 몫이 아닌 YAML(플레이그라운드 변형 파일 등)을 타입으로 읽는다. 몫 파일과 같은 위치 붙은 진단을 내되 `version`
/// 을 보지 않고, 모르는 키는 경고가 아니라 오류다 — 실험 파일의 오타가 조용히 무시되면 비교하지 않은 것을 비교한
/// 것처럼 보인다. 빈 문서는 빈 맵으로 읽는다.
pub fn read_yaml_typed<T: DeserializeOwned>(path: &Path, text: &str) -> Result<T, Vec<Diagnostic>> {
    let document = yaml::parse(text).map_err(|error| {
        vec![Diagnostic {
            severity: Severity::Error,
            kind: DiagnosticKind::General,
            file: path.to_path_buf(),
            location: error.location,
            path: mask_secret_like_keys(&error.path),
            message: mask_secret_like_words(&error.message),
        }]
    })?;
    let context = FileContext {
        path: path.to_path_buf(),
        spans: document.spans,
    };
    let raw = match document.value {
        Value::Null => Value::Object(serde_json::Map::new()),
        other => other,
    };
    let mut warnings = Vec::new();
    let (value, _) = decode(&context, &raw, &mut warnings)?;
    if !warnings.is_empty() {
        return Err(warnings
            .into_iter()
            .map(|d| Diagnostic {
                severity: Severity::Error,
                ..d
            })
            .collect());
    }
    Ok(value)
}

/// 모르는 키 이름이 API 키·토큰 자리로 보이는가. `keys`(단축키)·`hotkey`·`keychain` 같은
/// 이름은 걸리지 않게 낱말 단위로 본다.
pub(crate) fn is_secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name == "key"
        || name.ends_with("_key")
        || name.ends_with("-key")
        || [
            "apikey", "api_key", "api-key", "token", "secret", "password",
        ]
        .iter()
        .any(|word| name.contains(word))
}

/// 참조(`keychain:`·`env:`)도 `null`도 목록·맵도 아닌 값.
pub(crate) fn is_plaintext(value: &Value) -> bool {
    match value {
        Value::String(text) => SecretRef::parse(text).is_err(),
        Value::Number(_) | Value::Bool(_) => true,
        Value::Null | Value::Array(_) | Value::Object(_) => false,
    }
}

fn lookup<'a>(value: &'a Value, path: &KeyPath) -> Option<&'a Value> {
    path.segments()
        .iter()
        .try_fold(value, |value, segment| match segment {
            Segment::Key(key) => value.get(key),
            Segment::Index(index) => value.get(index),
        })
}

/// 키 자리에 붙여 넣은 비밀(`sk-ant-...: x`)이 경고의 키 경로로 나가지 않게 가린다.
fn mask_secret_like_keys(path: &KeyPath) -> KeyPath {
    path.segments()
        .iter()
        .fold(KeyPath::root(), |masked, segment| match segment {
            Segment::Key(key) if looks_like_secret(key) => {
                masked.key(format!("<redacted len={}>", key.chars().count()))
            }
            Segment::Key(key) => masked.key(key.clone()),
            Segment::Index(index) => masked.index(*index),
        })
}

/// 문구 속 낱말(영숫자·`_`·`-`·`.`가 이어진 것) 중 비밀처럼 보이는 것을 가린다.
fn mask_secret_like_words(message: &str) -> String {
    let is_word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.');
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(start) = rest.find(is_word) {
        out.push_str(&rest[..start]);
        let word = &rest[start..];
        let end = word.find(|c: char| !is_word(c)).unwrap_or(word.len());
        let (word, after) = word.split_at(end);
        if looks_like_secret(word) {
            out.push_str(&format!("<redacted len={}>", word.chars().count()));
        } else {
            out.push_str(word);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// 알려진 키 접두사(`sk-` 등), UUID, 또는 공백 없이 글자와 숫자가 섞인 24자 이상의 토큰. 토큰 중 `_`·`-`·`.`로 나눈
/// 조각이 모두 낱말처럼 보이는 것만 뺀다 — `anthropic-claude-sonnet-4-5-20250929` 같은 제공자 ID 를 살리려는 것이다.
/// 무작위 토큰은 `-`로 끊겨 있어도 글자·숫자가 뒤섞인 긴 조각이 남으므로 가려진다. 헷갈리면 가리는 쪽이다.
fn looks_like_secret(key: &str) -> bool {
    let groups: Vec<&str> = key.split('-').collect();
    if groups.iter().map(|g| g.len()).eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|g| g.chars().all(|c| c.is_ascii_hexdigit()))
    {
        return true;
    }
    const PREFIXES: [&str; 9] = [
        "sk-",
        "sk_",
        "pk-",
        "rk-",
        "xox",
        "ghp_",
        "github_pat_",
        "AIza",
        "hf_",
    ];
    // 경로를 이은 낱말(`stats.prices.sk-…`)도 조각마다 접두사를 본다.
    if key
        .split('.')
        .any(|part| PREFIXES.iter().any(|prefix| part.starts_with(prefix)))
    {
        return true;
    }
    key.chars().count() >= 24
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        && key.chars().any(|c| c.is_ascii_digit())
        && key.chars().any(|c| c.is_ascii_alphabetic())
        && !key.split(['_', '-', '.']).all(is_wordlike_piece)
}

/// 제공자 ID 의 조각처럼 보이는가: 글자만, 숫자만, 4자 이하(`4o`·`8x7b`), 또는 8자 이하에 글자·숫자가 한 번만
/// 바뀌는 것(`api03`·`qwen2`·`llama3`).
fn is_wordlike_piece(piece: &str) -> bool {
    let changes = piece
        .as_bytes()
        .windows(2)
        .filter(|pair| pair[0].is_ascii_digit() != pair[1].is_ascii_digit())
        .count();
    piece.bytes().all(|b| b.is_ascii_alphabetic())
        || piece.bytes().all(|b| b.is_ascii_digit())
        || piece.len() <= 4
        || (piece.len() <= 8 && changes <= 1)
}

fn check_version(context: &FileContext, value: &Value) -> Result<u32, Vec<Diagnostic>> {
    let root = KeyPath::root();
    let Value::Object(entries) = value else {
        let message = if value.is_null() {
            "파일이 비어 있습니다. 맨 위에 `version: 1`이 있어야 합니다"
        } else {
            "파일 최상위는 키: 값 맵이어야 합니다"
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
            "`version`이 없습니다. 맨 위에 `version: 1`을 추가하세요".to_owned(),
        )]);
    };
    match version.as_u64().map(u32::try_from) {
        Some(Ok(version)) if version >= 1 => Ok(version),
        _ => Err(vec![context.at_value(
            Severity::Error,
            root.key("version"),
            "`version`은 1 이상의 정수여야 합니다".to_owned(),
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

/// serde 오류 문구 속 사용자 값을 가린다. 진단은 알림·로그로 나가기 때문이다(구현 안내 규칙 3·5).
///
/// - 큰따옴표 값: `invalid type: string "..."`.
/// - 첫 백틱 값: `invalid type: integer `5``, `unknown variant `x``. 숫자·불리언과 모르는
///   열거값은 백틱으로 나온다. `expected` 뒤의 백틱 목록(고를 수 있는 값)은 남긴다.
fn mask_values(message: &str) -> String {
    static BACKTICKED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?s)((?:invalid (?:type|value): [^`,]*|unknown (?:variant|field) ))`.*?`(, expected|, there are no|$)",
        )
        .expect("고정 정규식")
    });
    BACKTICKED
        .replace_all(&mask_quoted(message), "$1`…`$2")
        .into_owned()
}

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

    /// 몫 파일이 아닌 YAML: 모르는 키(`deny_unknown_fields` 가 아닌 타입에서도)와 타입 오류가 줄·열이 붙은 오류다.
    #[test]
    fn typed_yaml_errors_carry_locations_and_unknown_keys_are_errors() {
        #[derive(Debug, Default, PartialEq, serde::Deserialize)]
        #[serde(default)]
        struct Small {
            name: Option<String>,
            items: Vec<String>,
        }
        let path = Path::new("v.yaml");
        assert_eq!(
            read_yaml_typed::<Small>(path, "").unwrap(),
            Small::default()
        );
        assert_eq!(
            read_yaml_typed::<Small>(path, "name: a\n")
                .unwrap()
                .name
                .as_deref(),
            Some("a")
        );

        let unknown = only(read_yaml_typed::<Small>(path, "name: a\nnmae: b\n").unwrap_err());
        assert!(unknown.is_error());
        assert_eq!(unknown.location.map(|l| l.line), Some(2));
        assert_eq!(unknown.path.to_string(), "nmae");

        let typed = only(read_yaml_typed::<Small>(path, "name: a\nitems: 3\n").unwrap_err());
        assert_eq!(typed.location.map(|l| l.line), Some(2));
        assert_eq!(typed.path.to_string(), "items");

        let syntax = only(read_yaml_typed::<Small>(path, "items: [a\n").unwrap_err());
        assert!(syntax.location.is_some());
        assert!(syntax.to_string().starts_with("v.yaml:"), "{syntax}");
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

    fn assert_no_echo(text: &str, canary: &str) -> Diagnostic {
        let error = only(read(text).unwrap_err());
        assert!(error.is_error());
        assert!(!error.to_string().contains(canary), "{error}");
        error
    }

    #[test]
    fn non_string_api_keys_are_rejected_without_echo() {
        for value in [
            "9876543210123",
            "98765.4321e3",
            "true",
            "[9876543210123]",
            "{k: 9876543210123}",
        ] {
            let text = format!(
                "version: 1\nllm:\n  providers:\n    x:\n      type: anthropic\n      model: m\n      api_key: {value}\n"
            );
            let error = assert_no_echo(&text, "98765");
            assert_eq!(
                error.path,
                KeyPath::parse("llm.providers.x.api_key"),
                "{value}"
            );
        }
    }

    #[test]
    fn unknown_enum_values_are_masked_but_choices_stay() {
        let error = assert_no_echo("version: 1\nvad:\n  backend: CANARY-ENUM\n", "CANARY");
        assert!(error.message.contains("silero"), "{}", error.message);
        assert_no_echo(
            "version: 1\nllm:\n  providers:\n    x: { type: CANARY-TYPE, model: m }\n",
            "CANARY",
        );
        assert_no_echo(
            "version: 1\nhotkeys:\n  record: { keys: f1, mode: CANARY-MODE }\n",
            "CANARY",
        );
    }

    #[test]
    fn invalid_type_values_in_backticks_are_masked() {
        assert_no_echo("version: 1\nvad:\n  pause_ms: -4242424242\n", "4242424242");
        assert_no_echo("version: 1\nvad:\n  pause_ms: 42.4242\n", "42.4242");
        assert_no_echo(
            "version: 1\nhistory:\n  enabled: 4242424242\n",
            "4242424242",
        );
    }

    fn stt_provider_with(extra: &str) -> String {
        format!(
            "version: 1\nstt:\n  providers:\n    local:\n      type: transcribe_cpp\n      model: m\n      {extra}\n"
        )
    }

    #[test]
    fn plaintext_secrets_under_unknown_key_names_are_errors() {
        for extra in [
            "api_key: sk-ant-CANARY-1",
            "apikey: sk-CANARY-2",
            "access_token: 9876543210",
            "client_secret: CANARY-3",
        ] {
            let errors = read(&stt_provider_with(extra)).unwrap_err();
            let error = only(errors);
            assert!(error.is_error(), "{extra}");
            assert_eq!(error.location.map(|l| l.line), Some(7), "{extra}");
            assert!(!error.to_string().contains("CANARY"), "{error}");
            assert!(!error.to_string().contains("98765"), "{error}");
        }
    }

    #[test]
    fn references_and_ordinary_unknown_keys_stay_warnings() {
        for extra in [
            "auth_key: keychain:x",
            "token: null",
            "hotkeys: f1",
            "keys: f1",
        ] {
            let parsed = read(&stt_provider_with(extra)).unwrap();
            let warning = only(parsed.warnings);
            assert_eq!(warning.severity, Severity::Warning, "{extra}");
        }
    }

    #[test]
    fn key_names_that_look_like_secrets_are_masked_in_paths() {
        let parsed = read(&stt_provider_with("sk-ant-api03-LEAK7abc: x")).unwrap();
        let warning = only(parsed.warnings);
        assert!(!warning.to_string().contains("LEAK7"), "{warning}");
        assert_eq!(warning.location.map(|l| (l.line, l.column)), Some((7, 7)));

        let long = "AbCdEf0123456789GhIjKlMn0123";
        let parsed = read(&stt_provider_with(&format!("{long}: x"))).unwrap();
        assert!(!only(parsed.warnings).to_string().contains(long));

        let parsed = read(&stt_provider_with("quant_level: x")).unwrap();
        assert!(only(parsed.warnings).to_string().contains("quant_level"));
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
