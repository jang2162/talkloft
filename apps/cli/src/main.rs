use std::path::Path;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use talkloft_runtime::logging::LogKind;

mod diagnostics;
mod eval;
mod logging;
mod mcp;
mod models;
mod output;
mod packs;
mod playground;
mod proposal;
mod relay;
mod settings;
mod skill;
mod stats;
mod sync;
mod traces;

/// 한국어·영어 개발 용어가 섞인 발화를 받아쓰는 talkloft의 CLI.
#[derive(Parser)]
#[command(name = "talkloft", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// 로그를 표준 오류에도 쓴다 (파일 로그는 늘 데이터 폴더의 logs/ 에. --data-dir 을 받으면 그 폴더)
    #[arg(long, short, global = true)]
    verbose: bool,
}

#[derive(Subcommand)]
enum Command {
    /// 평가 세트 실행·채점·비교 (D-14)
    Eval(Box<eval::EvalArgs>),
    /// 받아쓰기 트레이스 보기 (읽기 전용, D-17)
    Traces(traces::TracesArgs),
    /// 사용 통계: 사용량·절약한 시간·품질·속도·안정성·비용·사전 (읽기 전용, D-18)
    Stats(stats::StatsArgs),
    /// STT 모델 목록·받기·검증 (D-22)
    Models {
        #[command(subcommand)]
        command: models::ModelsCommand,
    },
    /// 진단 정보 내보내기 (D-24)
    Diagnostics(diagnostics::DiagnosticsArgs),
    /// 설정 내보내기·가져오기·변경 기록·되돌리기 (D-27)
    Settings(settings::SettingsArgs),
    /// 동기화 상태 보기·지금 동기화 (D-71, 연결은 앱의 「동기화」 화면)
    Sync(sync::SyncArgs),
    /// 통합 처리 릴레이(D-74): 연결 확인
    Relay(relay::RelayArgs),
    /// 정리 프롬프트 보기·변경 제안·적용·이력·되돌리기·팩 (D-17)
    Prompt(playground::PromptArgs),
    /// 받아쓰기 언어 팩 목록·보기·검사·치환 시험·스키마 (D-76, 읽기 전용)
    Packs(packs::PacksArgs),
    /// 사용자 예시 추가 제안 (D-17, 적용은 `prompt apply`)
    Examples(proposal::ExamplesArgs),
    /// 사전 치환 규칙 추가 제안 (D-17, 적용은 `prompt apply`)
    Dict(proposal::DictArgs),
    /// 트레이스를 바꾼 설정으로 다시 돌려 원래 결과와 비교 (기록 DB 에 쓰지 않는다, D-17)
    Replay(playground::ReplayArgs),
    /// 여러 트레이스 × 여러 변형 비교표 (기록 DB 에 쓰지 않는다, D-17)
    Compare(playground::CompareArgs),
    /// stdio MCP 서버: 에이전트가 트레이스·프롬프트를 도구로 다룬다 (네트워크 포트를 열지 않는다, D-17)
    Mcp(mcp::McpArgs),
    /// 에이전트용 스킬 패키지 설치 (D-17)
    Skill {
        #[command(subcommand)]
        command: skill::SkillCommand,
    },
}

impl Command {
    /// 이 명령이 `--data-dir` 로 받은 데이터 폴더. 로그도 그 아래 `logs/` 에 쓴다(logging.md 「파일과 보존」).
    fn data_dir(&self) -> Option<&Path> {
        match self {
            Command::Settings(args) => args.data_dir(),
            Command::Sync(args) => args.data_dir(),
            Command::Relay(args) => args.data_dir(),
            Command::Diagnostics(args) => args.data_dir(),
            Command::Prompt(args) => args.data_dir(),
            Command::Replay(args) => args.data_dir(),
            Command::Compare(args) => args.data_dir(),
            Command::Examples(args) => args.data_dir(),
            Command::Dict(args) => args.data_dir(),
            Command::Mcp(args) => args.data_dir(),
            Command::Stats(args) => args.data_dir(),
            Command::Packs(args) => args.data_dir(),
            Command::Eval(_)
            | Command::Traces(_)
            | Command::Models { .. }
            | Command::Skill { .. } => None,
        }
    }

    /// 로그 파일 종류. `talkloft mcp` 는 `mcp-*.log` 에 쓰고 표준 오류로 내지 않는다(logging.md 「파일과 보존」).
    fn log_kind(&self) -> LogKind {
        match self {
            Command::Mcp(_) => LogKind::Mcp,
            _ => LogKind::Cli,
        }
    }
}

fn main() -> ExitCode {
    // 엔진 워커로 다시 띄운 호출이면 CLI 를 해석하지 않고 워커로 돈다(workspace.md 「실행 파일」).
    if talkloft_engine::is_worker_invocation() {
        std::process::exit(talkloft_engine::run_worker());
    }
    let cli = Cli::parse();
    let _logging = logging::init(cli.verbose, cli.command.log_kind(), cli.command.data_dir());
    match cli.command {
        Command::Eval(args) => eval::run(*args),
        Command::Traces(args) => traces::run(args),
        Command::Stats(args) => stats::run(args),
        Command::Models { command } => match models::run(command) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Error: {error:?}");
                ExitCode::FAILURE
            }
        },
        Command::Diagnostics(args) => diagnostics::run(args),
        Command::Settings(args) => settings::run(args),
        Command::Sync(args) => sync::run(args),
        Command::Relay(args) => relay::run(args),
        Command::Prompt(args) => playground::run_prompt(args),
        Command::Packs(args) => packs::run(args),
        Command::Replay(args) => playground::run_replay(args),
        Command::Compare(args) => playground::run_compare(args),
        Command::Examples(args) => proposal::run_examples(args),
        Command::Dict(args) => proposal::run_dict(args),
        Command::Mcp(args) => mcp::run(args),
        Command::Skill { command } => skill::run(command),
    }
}

#[cfg(test)]
mod tests {
    use super::Cli;
    use clap::{CommandFactory, Parser};

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn models_subcommands_parse() {
        for args in [
            &["talkloft", "models", "list", "--json"][..],
            &["talkloft", "models", "download", "whisper-small"],
            &[
                "talkloft",
                "models",
                "download",
                "whisper-small",
                "--quant",
                "Q4_K_M",
                "--json",
            ],
            &["talkloft", "models", "verify"],
            &["talkloft", "models", "verify", "whisper-small", "--json"],
            &["talkloft", "diagnostics", "export", "--dry-run", "--json"],
            &[
                "talkloft",
                "-v",
                "diagnostics",
                "export",
                "--include-content-logs",
            ],
            &[
                "talkloft", "settings", "export", "--output", "out", "--json",
            ],
            &[
                "talkloft",
                "settings",
                "export",
                "-o",
                "out",
                "--only",
                "config,profiles",
                "--db",
                "settings.db.unreadable-20261017-090000",
            ],
            &[
                "talkloft",
                "settings",
                "import",
                "a.yaml",
                "dir",
                "--merge",
                "--yes",
                "--data-dir",
                "d",
            ],
            &["talkloft", "settings", "history", "--json"],
            &[
                "talkloft",
                "relay",
                "check",
                "home",
                "--json",
                "--data-dir",
                "d",
            ],
            &["talkloft", "eval", "--pipeline", "home", "--audio-dir", "a"],
            &[
                "talkloft",
                "prompt",
                "show",
                "--profile",
                "code",
                "--layers",
                "--json",
            ],
            &["talkloft", "prompt", "--data-dir", "d", "show"],
            &[
                "talkloft",
                "replay",
                "01JAAAAAAAAAAAAAAAAAAAAAAA",
                "01JAAAAAAAAAAAAAAAAAAAAAAB",
                "--llm",
                "local",
                "--model",
                "gemma",
                "--style",
                "casual",
                "--rules-file",
                "rules.md",
                "--instructions",
                "그대로 둘 것",
                "--from",
                "replace",
                "--yes",
                "--json",
                "--data-dir",
                "d",
            ],
            &[
                "talkloft",
                "compare",
                "--traces",
                "since=1d,limit=5",
                "--variant",
                "a.yaml",
                "--variant",
                "b.yaml",
            ],
            &[
                "talkloft",
                "settings",
                "undo",
                "01JAAAAAAAAAAAAAAAAAAAAAAA",
                "--yes",
            ],
            &[
                "talkloft",
                "prompt",
                "propose",
                "patch.yaml",
                "--traces",
                "since=1d",
                "--eval-manifest",
                "eval/manifest.yaml",
                "--yes",
                "--json",
                "--data-dir",
                "d",
            ],
            &[
                "talkloft",
                "prompt",
                "apply",
                "01JAAAAAAAAAAAAAAAAAAAAAAA",
                "--force",
            ],
            &["talkloft", "prompt", "history", "--limit", "5", "--json"],
            &[
                "talkloft",
                "prompt",
                "rollback",
                "01JAAAAAAAAAAAAAAAAAAAAAAA",
                "--yes",
            ],
            &["talkloft", "prompt", "export", "--output", "pack.yaml"],
            &["talkloft", "prompt", "import", "pack.yaml", "--yes"],
            &[
                "talkloft",
                "examples",
                "add",
                "--from-trace",
                "01JAAAAAAAAAAAAAAAAAAAAAAA",
                "--output",
                "아 그거 고쳤거든.",
                "--scope",
                "profile=messenger",
                "--json",
            ],
            &["talkloft", "mcp", "--redact", "--data-dir", "d"],
            &[
                "talkloft", "skill", "install", "--target", "t", "--force", "--json",
            ],
            &[
                "talkloft",
                "dict",
                "add",
                "--match",
                "쿠버네티스",
                "--to",
                "Kubernetes",
                "--no-particles",
                "--data-dir",
                "d",
            ],
        ] {
            Cli::try_parse_from(args).unwrap_or_else(|e| panic!("{args:?}: {e}"));
        }
    }
}
