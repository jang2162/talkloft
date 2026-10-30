//! 진단 정보 내보내기(logging.md 「충돌 기록과 진단 정보 내보내기」). 고르기·zip 쓰기·설정 사본 가리기는
//! runtime 의 [`plan_diagnostics`]·[`replace_diagnostics`]·[`write_diagnostics`] 가 하고, 앱은 `system.txt` 에 앱만 아는 줄(RAM·GPU 장치·
//! 권한 상태·단축키 등록 결과)을 더하고 저장 위치를 받는다. 저장 위치는 화면이 대화 상자로 고르고, 이 모듈은 경로를
//! 받기만 한다(시험이 임시 경로를 넣는다).
//!
//! 경로는 `system.txt` 에 넣지 않는다(사용자 이름이 들어 있다). 저장한 zip 경로도 로그에 남기지 않는다.

use std::path::{Path, PathBuf};

use jiff::civil::Date;
use serde::Serialize;
use specta::Type;
use talkloft_config::Platform;
use talkloft_platform::{PermissionState, PermissionStatus};
use talkloft_runtime::logging::{
    DiagnosticsError, DiagnosticsInput, SystemInfo, plan_diagnostics, replace_diagnostics,
    write_diagnostics,
};
use talkloft_runtime::settings::diagnostics_settings;
use talkloft_runtime::{Paths, Runtime};

use crate::commands::CommandError;

use crate::model_setup::DeviceSpec;
use crate::readiness::HotkeyState;

/// `system.txt` 에 앱이 더하는 것. runtime 의 `SystemInfo` 는 이것들을 모른다.
#[derive(Debug, Clone)]
pub struct AppFacts {
    pub spec: DeviceSpec,
    pub permissions: PermissionStatus,
    pub hotkeys: HotkeyState,
}

/// `system.txt` 의 줄: runtime 의 [`SystemInfo`](실행 파일·OS·STT 제공자·받은 모델·불러온 모델) 뒤에 앱만 아는
/// 줄([`app_lines`])을 붙인다. 데이터 폴더·모델 파일 경로는 어느 줄에도 넣지 않는다.
pub fn system_lines(runtime: &Runtime, facts: &AppFacts) -> Vec<(String, String)> {
    let assembly = runtime.assembly();
    let mut lines = SystemInfo {
        executable: "talkloft-app",
        version: env!("CARGO_PKG_VERSION"),
        data_dir: &runtime.paths().data_dir,
        config: Some(&assembly.config().config),
        engine: Some(runtime.engine()),
    }
    .collect();
    lines.extend(app_lines(facts));
    lines
}

/// `SystemInfo::collect` 뒤에 붙일 `이름: 값` 줄.
pub fn app_lines(facts: &AppFacts) -> Vec<(String, String)> {
    let mut out = vec![
        ("ram".to_owned(), bytes_text(facts.spec.ram_bytes)),
        ("gpu_device".to_owned(), gpu_device(&facts.spec)),
        (
            "permission.accessibility".to_owned(),
            permission_name(facts.permissions.accessibility).to_owned(),
        ),
        (
            "permission.microphone".to_owned(),
            permission_name(facts.permissions.microphone).to_owned(),
        ),
    ];
    match &facts.hotkeys {
        HotkeyState::Running { failures } => {
            out.push((
                "hotkeys".to_owned(),
                if failures.is_empty() {
                    "등록됨".to_owned()
                } else {
                    format!("일부 실패({}개)", failures.len())
                },
            ));
            for failure in failures {
                out.push((
                    format!("hotkey.{}", failure.action),
                    format!("실패 keys={} error={}", failure.keys, failure.error),
                ));
            }
        }
        HotkeyState::NotStarted { detail, .. } => {
            out.push(("hotkeys".to_owned(), format!("시작 못 함: {detail}")));
        }
    }
    out
}

fn bytes_text(bytes: Option<u64>) -> String {
    match bytes {
        Some(bytes) => format!("{bytes} bytes ({:.1} GiB)", bytes as f64 / GIB),
        None => "unknown".to_owned(),
    }
}

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// GPU 장치. 앱이 이미 재는 값(`model_setup::device_spec`)만 쓴다. 엔진이 실제로 붙은 장치는 runtime 의
/// `engine.loaded` 줄에 있다.
fn gpu_device(spec: &DeviceSpec) -> String {
    match (spec.os, spec.arch) {
        ("macos", "aarch64") => "Apple Silicon 통합 GPU".to_owned(),
        ("windows", _) => match spec.nvidia_vram_bytes {
            Some(0) => "NVIDIA 없음".to_owned(),
            Some(vram) => format!("NVIDIA VRAM {}", bytes_text(Some(vram))),
            None => "unknown".to_owned(),
        },
        _ => "unknown".to_owned(),
    }
}

fn permission_name(state: PermissionState) -> &'static str {
    match state {
        PermissionState::Granted => "granted",
        PermissionState::Denied => "denied",
        PermissionState::NotDetermined => "not_determined",
        PermissionState::Restricted => "restricted",
        PermissionState::NotRequired => "not_required",
        PermissionState::Unknown => "unknown",
    }
}

/// runtime 에 넘길 입력. 로그는 데이터 폴더의 `logs/`, 설정은 설정 DB를 가려 내보낸 사본이다(설정 DB 파일은 넣지
/// 않는다). 그사이 설정 DB를 읽지 못하게 됐으면 사본 대신 사유의 종류만 싣는다.
pub fn input(
    paths: &Paths,
    platform: Platform,
    system: Vec<(String, String)>,
    include_content_logs: bool,
    today: Date,
) -> DiagnosticsInput {
    DiagnosticsInput {
        logs_dir: paths.data_dir.join("logs"),
        settings: diagnostics_settings(&paths.settings_db_path(), platform).copy,
        system,
        include_content_logs,
        today,
    }
}

/// 만들기 전에 보여 줄 목록(logging.md: 「만들기 전에 포함 목록을 보여 주고」).
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct DiagnosticsPreview {
    pub entries: Vec<PreviewEntry>,
    pub excluded: Vec<String>,
    /// 있는 내용 디버그 로그 파일 수. 0 이면 화면이 「포함」 선택지를 숨긴다.
    pub content_logs: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct PreviewEntry {
    /// zip 안 경로(`logs/app-20261014.log`, `config/config.yaml`, `system.txt`).
    pub path: String,
    pub bytes: f64,
    /// 넣지 않고 이유만 적는 설정 사본(평문 키가 없는지 확인할 수 없거나 설정 DB를 읽지 못함).
    pub withheld: bool,
}

pub fn preview(input: &DiagnosticsInput) -> Result<DiagnosticsPreview, CommandError> {
    use talkloft_runtime::logging::diagnostics::EntrySource;
    let plan = plan_diagnostics(input).map_err(unreadable)?;
    Ok(DiagnosticsPreview {
        entries: plan
            .entries
            .iter()
            .map(|entry| PreviewEntry {
                path: entry.archive_path.clone(),
                bytes: entry.bytes as f64,
                withheld: matches!(entry.source, EntrySource::Withheld { .. }),
            })
            .collect(),
        excluded: plan.excluded.iter().map(|s| (*s).to_owned()).collect(),
        content_logs: u32::try_from(plan.available_content_logs.len()).unwrap_or(u32::MAX),
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct DiagnosticsExported {
    /// 사용자가 고른 경로. 화면에만 보이고 로그에는 남기지 않는다.
    pub path: String,
    pub written: u32,
    /// 고른 뒤 만들기 전에 사라진 파일(보존 정리로 지워진 로그 등).
    pub skipped: Vec<String>,
}

/// 넣을 것을 고르지 못했다. 오류 문장(데이터 폴더 안 경로와 OS 오류)은 화면에 붙인다.
fn unreadable(error: DiagnosticsError) -> CommandError {
    CommandError::DiagnosticsUnreadable {
        detail: error.to_string(),
    }
}

/// zip 을 쓸 경로와, 그 이름의 파일을 바꿔도 되는지.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveTarget {
    pub path: PathBuf,
    /// 저장 대화 상자가 이 이름 그대로 「바꾸기」를 물었다.
    pub replace_approved: bool,
}

impl SaveTarget {
    /// 대화 상자가 돌려준 경로. `.zip` 이 없으면 붙인다. 대화 상자의 「바꾸기」 확인은 붙이기 전 이름에 대한
    /// 것이라, 붙였으면 승인이 없는 것으로 본다(Windows 는 다른 확장자를 친 이름을, Linux 는 확장자 없는 이름을
    /// 그대로 돌려준다).
    pub fn from_dialog(chosen: PathBuf) -> Self {
        if chosen
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        {
            Self {
                path: chosen,
                replace_approved: true,
            }
        } else {
            let mut path = chosen.into_os_string();
            path.push(".zip");
            Self {
                path: PathBuf::from(path),
                replace_approved: false,
            }
        }
    }
}

/// 목록을 고르고 `target` 에 zip 을 쓴다. 바꾸기를 승인한 이름이면 같은 폴더의 임시 파일에 다 쓴 뒤 바꿔치기로
/// 바꾸므로 실패하면 원래 파일이 남는다(logging.md). 승인이 없으면 있는 파일을 덮어쓰지 않고
/// [`CommandError::DiagnosticsExists`] 다. 쓰기 오류의 문장에는 사용자가 고른 경로가 들어 있어 로그에 남기지 않고
/// 화면에만 붙인다.
pub fn export(
    input: &DiagnosticsInput,
    target: &SaveTarget,
) -> Result<DiagnosticsExported, CommandError> {
    let plan = plan_diagnostics(input).map_err(unreadable)?;
    let summary = if target.replace_approved {
        replace_diagnostics(&plan, &target.path)
    } else {
        write_diagnostics(&plan, &target.path)
    }
    .map_err(|e| match e {
        DiagnosticsError::Io { source, .. }
            if source.kind() == std::io::ErrorKind::AlreadyExists =>
        {
            CommandError::DiagnosticsExists
        }
        e => CommandError::FileWrite {
            detail: e.to_string(),
        },
    })?;
    tracing::info!(
        written = summary.written,
        skipped = summary.skipped.len(),
        content_logs = input.include_content_logs,
        "diagnostics exported"
    );
    Ok(DiagnosticsExported {
        path: summary.path.display().to_string(),
        written: u32::try_from(summary.written).unwrap_or(u32::MAX),
        skipped: summary.skipped,
    })
}

/// 대화 상자에 미리 넣을 파일 이름. 사용자 시간대 기준.
pub fn default_file_name(now: &jiff::Zoned) -> String {
    format!("talkloft-diagnostics-{}.zip", now.strftime("%Y%m%d-%H%M%S"))
}

/// 만든 zip 을 파일 관리자에서 골라 보인다(logging.md: 「만든 뒤 파일 위치를 연다」).
#[cfg(windows)]
pub fn reveal(path: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    // explorer 는 인자 전체를 감싼 따옴표(`"/select,C:\a b\c.zip"`, std 가 공백 있는 인자에 붙인다)를 읽지 못해 다른
    // 폴더를 연다. 경로만 따옴표로 감싸 그대로 넘긴다. Windows 경로에는 따옴표가 들어갈 수 없다.
    std::process::Command::new("explorer")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map(drop)
}

/// 만든 zip 을 파일 관리자에서 골라 보인다(logging.md: 「만든 뒤 파일 위치를 연다」).
#[cfg(not(windows))]
pub fn reveal(path: &Path) -> std::io::Result<()> {
    std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests;
