use std::process::ExitCode;

use clap::{Parser, Subcommand};

mod eval;
mod models;
mod output;
mod traces;

/// 한국어·영어 개발 용어가 섞인 발화를 받아쓰는 talkloft의 CLI.
#[derive(Parser)]
#[command(name = "talkloft", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
// 프로세스마다 한 번 파싱하는 값이라 변형 크기 차이(eval 인자가 크다)는 비용이 없다.
#[allow(clippy::large_enum_variant)]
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
}

fn main() -> ExitCode {
    // 엔진 워커로 다시 띄운 호출이면 CLI 를 해석하지 않고 워커로 돈다(workspace.md 「실행 파일」).
    if talkloft_engine::is_worker_invocation() {
        std::process::exit(talkloft_engine::run_worker());
    }
    match Cli::parse().command {
        Command::Eval(args) => eval::run(*args),
        Command::Traces(args) => traces::run(args),
        Command::Models { command } => match models::run(command) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Error: {error:?}");
                ExitCode::FAILURE
            }
        },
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
        ] {
            Cli::try_parse_from(args).unwrap_or_else(|e| panic!("{args:?}: {e}"));
        }
    }
}
