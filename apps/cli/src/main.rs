use std::process::ExitCode;

use clap::{Parser, Subcommand};

mod data_dir;
mod diagnostics;
mod eval;
mod logging;
mod models;
mod output;
mod traces;

/// 한국어·영어 개발 용어가 섞인 발화를 받아쓰는 talkloft의 CLI.
#[derive(Parser)]
#[command(name = "talkloft", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// 로그를 표준 오류에도 쓴다 (파일 로그는 늘 데이터 폴더의 logs/ 에)
    #[arg(long, short, global = true)]
    verbose: bool,
}

#[derive(Subcommand)]
enum Command {
    /// 평가 세트 실행·채점·비교 (D-14)
    Eval(Box<eval::EvalArgs>),
    /// 받아쓰기 트레이스 보기 (읽기 전용, D-17)
    Traces(traces::TracesArgs),
    /// STT 모델 목록·받기·검증 (D-22)
    Models {
        #[command(subcommand)]
        command: models::ModelsCommand,
    },
    /// 진단 정보 내보내기 (D-24)
    Diagnostics(diagnostics::DiagnosticsArgs),
}

fn main() -> ExitCode {
    // 엔진 워커로 다시 띄운 호출이면 CLI 를 해석하지 않고 워커로 돈다(workspace.md 「실행 파일」).
    if talkloft_engine::is_worker_invocation() {
        std::process::exit(talkloft_engine::run_worker());
    }
    let cli = Cli::parse();
    let _logging = logging::init(cli.verbose);
    match cli.command {
        Command::Eval(args) => eval::run(*args),
        Command::Traces(args) => traces::run(args),
        Command::Models { command } => match models::run(command) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Error: {error:?}");
                ExitCode::FAILURE
            }
        },
        Command::Diagnostics(args) => diagnostics::run(args),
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
        ] {
            Cli::try_parse_from(args).unwrap_or_else(|e| panic!("{args:?}: {e}"));
        }
    }
}
