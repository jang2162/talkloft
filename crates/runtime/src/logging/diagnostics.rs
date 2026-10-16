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
use zip::write::SimpleFileOptions;

use super::retention::{FileClass, classify};
use super::secrets::{ConfigCopy, sanitize_config};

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
    /// 설정 파일. 고를 때 읽어 평문 키를 가린 사본(`text`)을 넣는다([`sanitize_config`]).
    Config {
        path: PathBuf,
        text: String,
    },
    /// 평문 키가 없는지 확인할 수 없어 넣지 않은 설정 파일. 원래 경로 뒤에 `.withheld.txt` 를 붙인 이름으로
    /// 이유만 적은 안내를 넣는다.
    Withheld {
        path: PathBuf,
        reason: &'static str,
    },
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

/// 넣을 것을 고른다. 로그는 이름·크기만 보고, 설정 파일은 여기서 읽어 가린 사본을 목록에 담는다 — 앱이
/// 보여 주는 목록과 zip 에 들어가는 설정 내용이 같아야 한다.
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
            entries.push(config_entry(format!("config/{name}"), path)?);
        }
    }
    let prompts = input.config_dir.join("prompts");
    for (relative, path) in walk_visible(&prompts)? {
        let archive_path = format!("config/prompts/{relative}");
        // `styles.yaml`·`examples.yaml` 도 설정 파일과 같이 거른다.
        if relative.ends_with(".yaml") || relative.ends_with(".yml") {
            entries.push(config_entry(archive_path, path)?);
        } else {
            entries.push(file_entry(archive_path, EntrySource::File(path)));
        }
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

fn config_entry(archive_path: String, path: PathBuf) -> Result<PlanEntry, DiagnosticsError> {
    let bytes = fs::read(&path).map_err(io_error(&path))?;
    let copy = match String::from_utf8(bytes) {
        Ok(text) => sanitize_config(&text),
        Err(_) => ConfigCopy::Withheld("UTF-8 이 아니어서 평문 키가 없는지 확인할 수 없다"),
    };
    Ok(match copy {
        ConfigCopy::Masked(text) => file_entry(archive_path, EntrySource::Config { path, text }),
        ConfigCopy::Withheld(reason) => file_entry(
            format!("{archive_path}.withheld.txt"),
            EntrySource::Withheld { path, reason },
        ),
    })
}

fn withheld_notice(reason: &str) -> String {
    format!(
        "이 설정 파일은 넣지 않았다: {reason}.\n평문 API 키가 있으면 설정 창에서 보안 저장소로 옮기고 `keychain:<이름>` 으로 가리킨다.\n"
    )
}

fn file_entry(archive_path: String, source: EntrySource) -> PlanEntry {
    let bytes = match &source {
        EntrySource::File(path) => fs::metadata(path).map_or(0, |m| m.len()),
        EntrySource::Config { text, .. } | EntrySource::Generated(text) => text.len() as u64,
        EntrySource::Withheld { reason, .. } => withheld_notice(reason).len() as u64,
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

/// 목록 그대로 zip 을 만든다. 있는 파일은 덮어쓰지 않는다(CLI `--output`). 고른 뒤 사라진 파일은 건너뛰고 알린다.
pub fn write_diagnostics(
    plan: &DiagnosticsPlan,
    out: &Path,
) -> Result<ExportSummary, DiagnosticsError> {
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out)
        .map_err(io_error(out))?;
    write_zip(plan, file, out)
}

/// 앱의 저장 대화 상자에서 사용자가 고른 경로에 zip 을 만든다. 대화 상자가 돌려준 경로 그대로면 그것이 덮어쓰기
/// 승인이다(OS 저장 대화 상자가 있는 파일에 「바꾸기」를 묻고, 취소하면 경로를 돌려주지 않는다). 앱이 이름을 바꾼
/// 경로는 승인이 없으므로 [`write_diagnostics`] 로 쓴다. 같은 폴더의 임시 파일에 다 쓴 뒤 바꿔치기로 바꾸므로
/// 쓰는 도중 실패하면 원래 파일이 그대로 남는다.
pub fn replace_diagnostics(
    plan: &DiagnosticsPlan,
    out: &Path,
) -> Result<ExportSummary, DiagnosticsError> {
    replace_file(out, |file, tmp| write_zip(plan, file, tmp)).map(|summary| ExportSummary {
        path: out.to_owned(),
        ..summary
    })
}

/// `out` 과 같은 폴더의 임시 파일에 `write` 로 쓴 뒤 `out` 으로 바꿔친다. 실패하면 임시 파일만 지운다.
/// `write` 는 임시 파일과 그 경로를 받는다.
fn replace_file<T>(
    out: &Path,
    write: impl FnOnce(fs::File, &Path) -> Result<T, DiagnosticsError>,
) -> Result<T, DiagnosticsError> {
    let dir = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = out.file_name().unwrap_or_default().to_string_lossy();
    let tmp = dir.join(format!(".{name}.{}.part", std::process::id()));
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(io_error(&tmp))?;
    let result = write(file, &tmp).and_then(|value| {
        fs::rename(&tmp, out).map_err(io_error(out))?;
        Ok(value)
    });
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// zip 을 `file` 에 쓰고 디스크까지 동기화한다.
fn write_zip(
    plan: &DiagnosticsPlan,
    file: fs::File,
    out: &Path,
) -> Result<ExportSummary, DiagnosticsError> {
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
            EntrySource::Config { text, .. } => text.clone().into_bytes(),
            EntrySource::Withheld { reason, .. } => withheld_notice(reason).into_bytes(),
        };
        zip.start_file(entry.archive_path.as_str(), options)?;
        zip.write_all(&bytes).map_err(io_error(out))?;
        written += 1;
    }
    let file = zip.finish()?;
    file.sync_all().map_err(io_error(out))?;
    Ok(ExportSummary {
        path: out.to_owned(),
        written,
        skipped,
    })
}

#[cfg(test)]
mod replace_tests {
    use super::*;

    fn tmp_files(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".part"))
            .collect()
    }

    #[test]
    fn a_failed_write_leaves_the_original_file() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("diag.zip");
        fs::write(&out, "기존 파일").unwrap();

        let result = replace_file(&out, |mut file, tmp| {
            file.write_all(b"partial").unwrap();
            Err::<(), _>(io_error(tmp)(io::Error::other("disk full")))
        });

        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&out).unwrap(), "기존 파일");
        assert!(tmp_files(dir.path()).is_empty());
    }

    #[test]
    fn a_successful_write_replaces_the_original_file() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("diag.zip");
        fs::write(&out, "기존 파일").unwrap();

        replace_file(&out, |mut file, _| {
            file.write_all(b"new").unwrap();
            Ok(())
        })
        .unwrap();

        assert_eq!(fs::read_to_string(&out).unwrap(), "new");
        assert!(tmp_files(dir.path()).is_empty());
    }

    #[test]
    fn write_diagnostics_still_refuses_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("diag.zip");
        fs::write(&out, "기존 파일").unwrap();
        let plan = DiagnosticsPlan {
            entries: Vec::new(),
            available_content_logs: Vec::new(),
            excluded: Vec::new(),
        };

        assert!(write_diagnostics(&plan, &out).is_err());
        assert_eq!(fs::read_to_string(&out).unwrap(), "기존 파일");
    }
}
