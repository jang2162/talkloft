//! `talkloft skill install`: 에이전트용 스킬 패키지 설치(playground.md 「에이전트 스킬」).
//!
//! 패키지의 원본은 저장소의 `skills/talkloft-tuning/` 이고, 빌드할 때 [`FILES`] 로 실행 파일에 들어간다. 원본에
//! 파일을 더하거나 빼면 [`FILES`] 도 고친다 — `tests/skill.rs` 가 원본 폴더의 파일 목록과 견준다.
//!
//! 쓰는 것은 대상 폴더 안의 패키지 파일뿐이다. 다른 내용으로 이미 있는 파일은 `--force` 없이 하나도 쓰지 않고
//! 거부하고(사람이 고친 스킬을 말없이 덮지 않는다), 패키지에 없는 파일은 지우지 않는다. 대상 안의 쓸 자리가
//! 심볼릭 링크면 거부한다 — 링크를 따라가 대상 밖에 쓰지 않는다.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow, bail};
use clap::{Args, Subcommand};
use serde_json::json;

use crate::output;

/// 패키지 파일(대상 폴더 기준 경로, 내용).
pub const FILES: &[(&str, &str)] = &[
    (
        "SKILL.md",
        include_str!("../../../skills/talkloft-tuning/SKILL.md"),
    ),
    (
        "examples/patch-keep-endings.yaml",
        include_str!("../../../skills/talkloft-tuning/examples/patch-keep-endings.yaml"),
    ),
    (
        "examples/variant-keep-endings.yaml",
        include_str!("../../../skills/talkloft-tuning/examples/variant-keep-endings.yaml"),
    ),
    (
        "examples/session.md",
        include_str!("../../../skills/talkloft-tuning/examples/session.md"),
    ),
];

/// 기본 대상: Claude Code 의 사용자 스킬 폴더 아래(사용자 폴더 기준).
const DEFAULT_TARGET: &str = ".claude/skills/talkloft-tuning";

#[derive(Subcommand)]
pub enum SkillCommand {
    /// 스킬 패키지(SKILL.md + 예시)를 설치합니다. 기본 위치는 ~/.claude/skills/talkloft-tuning/입니다
    Install(InstallArgs),
}

#[derive(Args)]
pub struct InstallArgs {
    /// 설치할 폴더(다른 에이전트의 스킬·지침 폴더). 생략하면 ~/.claude/skills/talkloft-tuning/
    #[arg(long)]
    target: Option<PathBuf>,
    /// 내용이 다른 기존 패키지 파일을 덮어씁니다
    #[arg(long)]
    force: bool,
    /// 결과를 JSON으로 표준 출력에 출력합니다
    #[arg(long)]
    json: bool,
}

pub fn run(command: SkillCommand) -> ExitCode {
    let SkillCommand::Install(args) = command;
    match install(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("talkloft skill install: {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Missing,
    Same,
    Different,
}

fn install(args: InstallArgs) -> Result<()> {
    let target = match args.target {
        Some(target) => target,
        None => default_target()?,
    };
    // 쓰기 전에 모두 본다: 하나라도 거부할 것이 있으면 아무것도 쓰지 않는다.
    refuse_link(&target.join("examples"))?;
    let mut plan = Vec::with_capacity(FILES.len());
    for (rel, text) in FILES {
        let path = target.join(rel);
        refuse_link(&path)?;
        let state = match fs::read(&path) {
            Ok(bytes) if bytes == text.as_bytes() => State::Same,
            Ok(_) => State::Different,
            Err(e) if e.kind() == io::ErrorKind::NotFound => State::Missing,
            Err(e) => {
                return Err(e).with_context(|| format!("`{}`를 읽을 수 없습니다", path.display()));
            }
        };
        plan.push((rel, *text, path, state));
    }
    let different: Vec<&str> = plan
        .iter()
        .filter(|(_, _, _, s)| *s == State::Different)
        .map(|(rel, ..)| **rel)
        .collect();
    if !different.is_empty() && !args.force {
        bail!(
            "`{}`에 내용이 다른 파일이 있어 아무것도 저장하지 않았습니다: {}. 수정한 것을 버려도 되면 `--force`",
            target.display(),
            different.join(", ")
        );
    }

    let mut files = Vec::with_capacity(plan.len());
    for (rel, text, path, state) in &plan {
        let status = match state {
            State::Same => "unchanged",
            State::Missing | State::Different => {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)
                        .with_context(|| format!("`{}`를 만들 수 없습니다", parent.display()))?;
                }
                fs::write(path, text)
                    .with_context(|| format!("`{}`를 쓸 수 없습니다", path.display()))?;
                if *state == State::Missing {
                    "written"
                } else {
                    "replaced"
                }
            }
        };
        files.push((**rel, status));
    }
    tracing::info!(
        written = files.iter().filter(|(_, s)| *s != "unchanged").count(),
        "skill installed"
    );
    if args.json {
        let value = json!({
            "target": target.display().to_string(),
            "files": files.iter().map(|(path, status)| json!({ "path": path, "status": status })).collect::<Vec<_>>(),
        });
        output::print(&format!("{}\n", serde_json::to_string_pretty(&value)?))?;
        return Ok(());
    }
    let mut text = format!(
        "{}에 스킬 talkloft-tuning을 설치했습니다\n",
        target.display()
    );
    for (path, status) in &files {
        let label = match *status {
            "written" => "생성",
            "replaced" => "교체",
            _ => "변경 없음",
        };
        text.push_str(&format!("  {path}: {label}\n"));
    }
    output::print(&text)?;
    Ok(())
}

/// 쓸 자리가 심볼릭 링크면 거부한다. 따라가면 대상 폴더 밖에 쓸 수 있다.
fn refuse_link(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(anyhow!(
            "`{}`가 심볼릭 링크라 저장하지 않았습니다(대상 폴더 밖에 쓰지 않습니다). 링크를 치우거나 다른 `--target`을 지정하세요",
            path.display()
        )),
        _ => Ok(()),
    }
}

/// `HOME`(Windows `USERPROFILE`) 아래 [`DEFAULT_TARGET`].
fn default_target() -> Result<PathBuf> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = std::env::var_os(key)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| anyhow!("사용자 폴더(`{key}`)를 모릅니다. `--target`으로 지정하세요"))?;
    Ok(PathBuf::from(home).join(DEFAULT_TARGET))
}
