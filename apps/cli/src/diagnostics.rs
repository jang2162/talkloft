//! `talkloft diagnostics export` (logging.md 「충돌 기록과 진단 정보 내보내기」).
//!
//! 넣을 목록을 먼저 보여 주고 zip 하나를 만든다. `--dry-run` 이면 목록만 보여 준다. 업로드는 하지 않는다.
//! `--json` 이면 표준 출력에는 JSON 값 하나만 쓴다(규칙 13).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use serde_json::json;
use talkloft_runtime::logging::diagnostics::EntrySource;
use talkloft_runtime::logging::{
    DiagnosticsInput, DiagnosticsPlan, SystemInfo, plan_diagnostics, write_diagnostics,
};

use crate::output;

#[derive(Args)]
pub struct DiagnosticsArgs {
    #[command(subcommand)]
    command: DiagnosticsCommand,
}

#[derive(Subcommand)]
enum DiagnosticsCommand {
    /// 로그·충돌 기록·설정 파일·시스템 정보를 zip 하나로 만든다 (기록 DB·오디오·키체인은 넣지 않는다)
    Export(ExportArgs),
}

#[derive(Args)]
struct ExportArgs {
    /// 만들 zip 파일. 없으면 현재 폴더의 talkloft-diagnostics-<시각>.zip. 있는 파일은 덮어쓰지 않는다
    #[arg(long, short)]
    output: Option<PathBuf>,
    /// 내용 디버그 로그(받아쓴 내용이 들어 있다)도 넣는다
    #[arg(long)]
    include_content_logs: bool,
    /// 넣을 목록만 보여 주고 만들지 않는다
    #[arg(long)]
    dry_run: bool,
    /// 결과를 JSON 으로 표준 출력에 쓴다
    #[arg(long)]
    json: bool,
    /// 데이터 폴더. 없으면 이 OS 의 기본 위치
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// 설정 폴더. 없으면 이 OS 의 기본 위치
    #[arg(long)]
    config_dir: Option<PathBuf>,
}

pub fn run(args: DiagnosticsArgs) -> ExitCode {
    let DiagnosticsCommand::Export(export) = args.command;
    match run_export(export) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("talkloft diagnostics: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run_export(args: ExportArgs) -> Result<()> {
    let data_dir = match args.data_dir {
        Some(dir) => dir,
        None => talkloft_runtime::paths::data_dir()
            .context("이 OS 의 데이터 폴더가 정해져 있지 않다. `--data-dir` 로 준다")?,
    };
    let config_dir = match args.config_dir {
        Some(dir) => dir,
        None => talkloft_runtime::paths::config_dir()
            .context("이 OS 의 설정 폴더가 정해져 있지 않다. `--config-dir` 로 준다")?,
    };
    let now = jiff::Zoned::now();
    let input = DiagnosticsInput {
        logs_dir: data_dir.join("logs"),
        system: system_info(&data_dir, &config_dir),
        config_dir,
        include_content_logs: args.include_content_logs,
        today: now.date(),
    };
    let plan = plan_diagnostics(&input)?;

    let output = if args.dry_run {
        None
    } else {
        let path = args.output.unwrap_or_else(|| {
            PathBuf::from(format!(
                "talkloft-diagnostics-{}.zip",
                now.strftime("%Y%m%d-%H%M%S")
            ))
        });
        let summary = write_diagnostics(&plan, &path)?;
        tracing::info!(
            entries = summary.written,
            skipped = summary.skipped.len(),
            "diagnostics exported"
        );
        Some(summary)
    };

    if args.json {
        let value = json!({
            "entries": plan.entries.iter().map(|e| json!({
                "path": e.archive_path,
                "bytes": e.bytes,
                "source": source_json(&e.source),
            })).collect::<Vec<_>>(),
            "excluded": plan.excluded,
            "available_content_logs": plan.available_content_logs.len(),
            "output": output.as_ref().map(|o| o.path.display().to_string()),
            "skipped": output.as_ref().map(|o| o.skipped.clone()).unwrap_or_default(),
        });
        output::print(&format!("{value}\n"))?;
        return Ok(());
    }

    let mut text = render_plan(&plan);
    if let Some(output) = output {
        for skipped in &output.skipped {
            text.push_str(&format!("고른 뒤 사라져 넣지 못했다: {skipped}\n"));
        }
        text.push_str(&format!("\n만들었다: {}\n", output.path.display()));
    }
    output::print(&text)?;
    Ok(())
}

fn source_json(source: &EntrySource) -> serde_json::Value {
    match source {
        EntrySource::File(path) | EntrySource::Config { path, .. } => {
            json!({ "file": path.display().to_string() })
        }
        EntrySource::Withheld { path, reason } => {
            json!({ "file": path.display().to_string(), "withheld": reason })
        }
        EntrySource::Generated(_) => serde_json::Value::Null,
    }
}

fn render_plan(plan: &DiagnosticsPlan) -> String {
    let mut text = String::from("넣는 것:\n");
    for entry in &plan.entries {
        match &entry.source {
            EntrySource::Withheld { reason, .. } => {
                text.push_str(&format!(
                    "  {} (원본은 넣지 않음: {reason})\n",
                    entry.archive_path
                ));
            }
            _ => text.push_str(&format!(
                "  {} ({} bytes)\n",
                entry.archive_path, entry.bytes
            )),
        }
    }
    text.push_str("넣지 않는 것:\n");
    for excluded in &plan.excluded {
        text.push_str(&format!("  {excluded}\n"));
    }
    if !plan.available_content_logs.is_empty() {
        text.push_str(&format!(
            "내용 디버그 로그 {}개가 있다. 넣으려면 --include-content-logs\n",
            plan.available_content_logs.len()
        ));
    }
    text
}

/// runtime 이 아는 것(OS·하드웨어 일부·GPU 백엔드·STT 설정·받은 모델). CLI 는 엔진을 띄우지 않으므로 불러온
/// 모델은 없고, RAM·권한 상태·단축키 등록 결과는 앱만 안다(logging.md 「충돌 기록과 진단 정보 내보내기」).
fn system_info(data_dir: &Path, config_dir: &Path) -> Vec<(String, String)> {
    let (config, problem) = match read_config(config_dir) {
        Ok(config) => (Some(config), None),
        Err(problem) => (None, Some(problem)),
    };
    let mut entries = SystemInfo {
        executable: "talkloft (CLI)",
        version: env!("CARGO_PKG_VERSION"),
        data_dir,
        config: config.as_ref(),
        engine: None,
    }
    .collect();
    if let Some(problem) = problem {
        entries.push(("config".to_owned(), problem.to_owned()));
    }
    entries
}

/// `config.yaml` 을 읽기만 한다. 없거나 읽을 수 없으면 STT 설정 줄을 빼고 그 사유의 종류만 돌려준다 — 진단 정보는
/// 설정이 틀렸을 때 더 필요하고, 받는 쪽이 「설정이 없다」와 「깨졌다」를 구별해야 한다. 오류 내용은 싣지 않는다
/// (값이 들어 있을 수 있다).
fn read_config(config_dir: &Path) -> Result<talkloft_config::config_file::Config, &'static str> {
    let path = config_dir.join("config.yaml");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err("없음"),
        Err(_) => return Err("읽을 수 없음(파일 읽기 실패)"),
    };
    talkloft_config::parse_config(&path, &text)
        .map(|loaded| loaded.value)
        .map_err(|_| "읽을 수 없음(해석 실패)")
}
