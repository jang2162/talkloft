//! 진단 정보 내보내기 (logging.md 「충돌 기록과 진단 정보 내보내기」).
//!
//! [`plan_diagnostics`] 가 넣을 것을 먼저 고르고(앱은 이 목록을 사용자에게 보여 준다), [`write_diagnostics`]
//! 가 그 목록 그대로 zip 하나를 만든다. 넣는 것을 허용 목록으로 고르므로 기록 DB·오디오·키체인은 처음부터
//! 목록에 오르지 않는다. 업로드는 하지 않는다.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use jiff::Span;
use jiff::civil::Date;
use talkloft_config::secret::SecretRef;
use zip::write::SimpleFileOptions;

use super::retention::{FileClass, classify};

/// 넣는 일반 로그의 날짜 수(오늘 포함). 설계의 「최근 7일」이고 `retention_days` 와는 따로다.
pub const LOG_DAYS: u32 = 7;

const CONFIG_FILES: [&str; 3] = ["config.yaml", "profiles.yaml", "dictionary.yaml"];

#[derive(Debug, Clone)]
pub struct DiagnosticsInput {
    pub logs_dir: PathBuf,
    /// `config.yaml`·`profiles.yaml`·`dictionary.yaml`·`prompts/` 가 있는 설정 폴더.
    pub config_dir: PathBuf,
    /// `system.txt` 에 `이름: 값` 으로 쓴다. OS·앱 버전·하드웨어·GPU 백엔드·받은 모델과 해시·권한 상태·단축키
    /// 등록 결과처럼 부르는 쪽이 아는 것을 넣는다. 내용·창 제목·키는 넣지 않는다.
    pub system: Vec<(String, String)>,
    /// 내용 디버그 로그를 넣는다. 사용자가 따로 골랐을 때만 켠다.
    pub include_content_logs: bool,
    pub today: Date,
}

#[derive(Debug, Clone)]
pub struct DiagnosticsPlan {
    /// zip 안 경로 순.
    pub entries: Vec<PlanEntry>,
    /// 있는 내용 디버그 로그. 넣지 않을 때도 채워, 앱이 「포함」 선택지를 보여 줄지 정하게 한다.
    pub available_content_logs: Vec<PathBuf>,
    /// 넣지 않는 것(사용자에게 보여 줄 설명).
    pub excluded: Vec<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanEntry {
    /// zip 안 경로. 구분자는 `/`.
    pub archive_path: String,
    pub source: EntrySource,
    /// 고를 때의 크기. 만든 내용(`system.txt`)은 그 길이.
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntrySource {
    /// 그대로 넣는다.
    File(PathBuf),
    /// API 키 자리의 평문 값을 가려 넣는다([`mask_plaintext_secrets`]).
    Config(PathBuf),
    Generated(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportSummary {
    pub path: PathBuf,
    pub written: usize,
    /// 고른 뒤 만들기 전에 사라진 파일(교체·보존으로 지워진 로그 등)의 zip 안 경로.
    pub skipped: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum DiagnosticsError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("zip 을 쓸 수 없다: {0}")]
    Zip(#[from] zip::result::ZipError),
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> DiagnosticsError + '_ {
    move |source| DiagnosticsError::Io {
        path: path.to_owned(),
        source,
    }
}

/// 넣을 것을 고른다. 파일을 읽지 않고 이름·크기만 본다.
pub fn plan_diagnostics(input: &DiagnosticsInput) -> Result<DiagnosticsPlan, DiagnosticsError> {
    let mut entries = Vec::new();
    let mut available_content_logs = Vec::new();

    // 이 날짜 이하는 넣지 않는다.
    let cutoff = Span::new()
        .try_days(i64::from(LOG_DAYS))
        .ok()
        .and_then(|span| input.today.checked_sub(span).ok());
    for (name, path) in list_files(&input.logs_dir)? {
        let Some((class, date)) = classify(&name) else {
            continue;
        };
        let include = match class {
            FileClass::General => cutoff.is_none_or(|cutoff| date > cutoff),
            FileClass::Crash => true,
            FileClass::Content => {
                available_content_logs.push(path.clone());
                input.include_content_logs
            }
        };
        if include {
            entries.push(file_entry(format!("logs/{name}"), EntrySource::File(path)));
        }
    }

    for name in CONFIG_FILES {
        let path = input.config_dir.join(name);
        if path.is_file() {
            entries.push(file_entry(
                format!("config/{name}"),
                EntrySource::Config(path),
            ));
        }
    }
    let prompts = input.config_dir.join("prompts");
    for (relative, path) in walk_visible(&prompts)? {
        entries.push(file_entry(
            format!("config/prompts/{relative}"),
            EntrySource::File(path),
        ));
    }

    let mut system = String::new();
    for (key, value) in &input.system {
        system.push_str(&format!("{key}: {value}\n"));
    }
    entries.push(PlanEntry {
        archive_path: "system.txt".to_owned(),
        bytes: system.len() as u64,
        source: EntrySource::Generated(system),
    });

    entries.sort_by(|a, b| a.archive_path.cmp(&b.archive_path));
    let mut excluded = vec![
        "기록 DB(받아쓴 내용·트레이스)",
        "오디오",
        "키체인(보안 저장소) 내용",
        "prompts/.history(이전 프롬프트 버전)",
    ];
    if !input.include_content_logs {
        excluded.push("내용 디버그 로그(따로 고르면 넣는다)");
    }
    Ok(DiagnosticsPlan {
        entries,
        available_content_logs,
        excluded,
    })
}

fn file_entry(archive_path: String, source: EntrySource) -> PlanEntry {
    let bytes = match &source {
        EntrySource::File(path) | EntrySource::Config(path) => {
            fs::metadata(path).map_or(0, |m| m.len())
        }
        EntrySource::Generated(text) => text.len() as u64,
    };
    PlanEntry {
        archive_path,
        source,
        bytes,
    }
}

/// 폴더 바로 아래 파일(이름, 경로). 폴더가 없으면 빈 목록.
fn list_files(dir: &Path) -> Result<Vec<(String, PathBuf)>, DiagnosticsError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_error(dir)(e)),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(io_error(dir))?;
        if entry.file_type().is_ok_and(|t| t.is_file()) {
            files.push((
                entry.file_name().to_string_lossy().into_owned(),
                entry.path(),
            ));
        }
    }
    files.sort();
    Ok(files)
}

/// `.` 으로 시작하는 파일·폴더(`prompts/.history` 등)를 건너뛰고 아래 파일을 모두 모은다.
fn walk_visible(dir: &Path) -> Result<Vec<(String, PathBuf)>, DiagnosticsError> {
    let mut out = Vec::new();
    let mut stack = vec![(String::new(), dir.to_owned())];
    while let Some((prefix, dir)) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(io_error(&dir)(e)),
        };
        for entry in entries {
            let entry = entry.map_err(io_error(&dir))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let relative = format!("{prefix}{name}");
            match entry.file_type() {
                Ok(t) if t.is_dir() => stack.push((format!("{relative}/"), entry.path())),
                Ok(t) if t.is_file() => out.push((relative, entry.path())),
                _ => {}
            }
        }
    }
    out.sort();
    Ok(out)
}

/// 목록 그대로 zip 을 만든다. 있는 파일은 덮어쓰지 않는다. 고른 뒤 사라진 파일은 건너뛰고 알린다.
pub fn write_diagnostics(
    plan: &DiagnosticsPlan,
    out: &Path,
) -> Result<ExportSummary, DiagnosticsError> {
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out)
        .map_err(io_error(out))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut written = 0;
    let mut skipped = Vec::new();
    for entry in &plan.entries {
        let bytes = match &entry.source {
            EntrySource::Generated(text) => text.clone().into_bytes(),
            EntrySource::File(path) => match fs::read(path) {
                Ok(bytes) => bytes,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    skipped.push(entry.archive_path.clone());
                    continue;
                }
                Err(e) => return Err(io_error(path)(e)),
            },
            EntrySource::Config(path) => match fs::read(path) {
                Ok(bytes) => mask_plaintext_secrets(&String::from_utf8_lossy(&bytes)).into_bytes(),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    skipped.push(entry.archive_path.clone());
                    continue;
                }
                Err(e) => return Err(io_error(path)(e)),
            },
        };
        zip.start_file(entry.archive_path.as_str(), options)?;
        zip.write_all(&bytes).map_err(io_error(out))?;
        written += 1;
    }
    zip.finish()?;
    Ok(ExportSummary {
        path: out.to_owned(),
        written,
        skipped,
    })
}

const REDACTED: &str = "<redacted>";

/// YAML 에서 API 키 자리로 보이는 키의 값이 `keychain:`·`env:` 참조가 아니면 `<redacted>` 로 바꾼다.
///
/// 설정 검증이 평문 키를 거부하지만 거부된 파일도 디스크에는 그대로 있어, 그대로 zip 에 넣으면 키가 나간다.
/// 줄 단위로 보는 가벼운 검사라 흐름 표기(`{api_key: ...}`)는 보지 않는다.
pub fn mask_plaintext_secrets(yaml: &str) -> String {
    let mut out = String::with_capacity(yaml.len());
    // 블록 스칼라(`api_key: |`) 값을 가리는 중이면 그 키의 들여쓰기.
    let mut block_indent: Option<usize> = None;
    for line in yaml.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let newline = &line[body.len()..];
        let indent = body.len() - body.trim_start().len();
        if let Some(key_indent) = block_indent {
            if body.trim().is_empty() || indent > key_indent {
                if !body.trim().is_empty() {
                    out.push_str(&body[..indent]);
                    out.push_str(REDACTED);
                }
                out.push_str(newline);
                continue;
            }
            block_indent = None;
        }
        match secret_value(body) {
            Some((key_end, value)) if !is_safe_value(value) => {
                out.push_str(&body[..key_end]);
                out.push_str(": ");
                out.push_str(REDACTED);
                out.push_str(newline);
                if value.starts_with('|') || value.starts_with('>') {
                    block_indent = Some(indent);
                }
            }
            _ => out.push_str(line),
        }
    }
    out
}

/// `키: 값` 줄에서 키가 API 키 자리면 (키가 끝나는 바이트 위치, 다듬은 값).
fn secret_value(line: &str) -> Option<(usize, &str)> {
    let (key_part, value) = line.split_once(':')?;
    let key = key_part.trim_start().trim_start_matches("- ").trim();
    let key = key.trim_matches(|c| c == '"' || c == '\'');
    if key.is_empty() || key.starts_with('#') || !is_secret_name(key) {
        return None;
    }
    Some((key_part.trim_end().len(), value.trim()))
}

/// 참조·빈 값·`null`·목록·맵·주석은 가리지 않는다.
fn is_safe_value(value: &str) -> bool {
    let value = match value.find(" #") {
        Some(i) => value[..i].trim_end(),
        None => value,
    };
    if value.is_empty() || value.starts_with('#') || matches!(value, "null" | "~" | "Null" | "NULL")
    {
        return true;
    }
    if value.starts_with('|') || value.starts_with('>') {
        return false;
    }
    let unquoted = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
        .unwrap_or(value);
    SecretRef::parse(unquoted).is_ok()
}

/// API 키·토큰 자리로 보이는 키 이름. talkloft-config 의 평문 키 거부(`de.rs` 「is_secret_name」)와 같은 규칙이다 —
/// `keys`(단축키)·`hotkey` 는 걸리지 않는다.
fn is_secret_name(name: &str) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_plaintext_values_of_secret_like_keys_only() {
        let yaml = "\
llm:
  providers:
    a:
      api_key: keychain:openai
    b:
      api_key: \"env:OPENAI_KEY\" # 참조
    c:
      api_key: sk-plain-1111
    d:
      'access_token': 'tok-2222'
    e:
      - password: hunter3333
    f:
      api_key: null
    g:
      secret: |
        line-4444
        line-5555
      model: gpt
hotkeys:
  record:
    keys: cmd+shift+space
";
        let masked = mask_plaintext_secrets(yaml);
        for leaked in ["1111", "2222", "3333", "4444", "5555"] {
            assert!(!masked.contains(leaked), "{leaked}:\n{masked}");
        }
        for kept in [
            "api_key: keychain:openai",
            "api_key: \"env:OPENAI_KEY\" # 참조",
            "api_key: null",
            "model: gpt",
            "keys: cmd+shift+space",
            "      api_key: <redacted>\n",
            "      'access_token': <redacted>\n",
            "      - password: <redacted>\n",
            "        <redacted>\n        <redacted>\n",
        ] {
            assert!(masked.contains(kept), "{kept:?}:\n{masked}");
        }
        assert_eq!(masked.lines().count(), yaml.lines().count());
    }
}
