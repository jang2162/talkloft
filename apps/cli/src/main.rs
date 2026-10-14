use std::process::ExitCode;

use clap::{Parser, Subcommand};

mod eval;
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
enum Command {
    /// 평가 세트 실행·채점·비교 (D-14)
    Eval(Box<eval::EvalArgs>),
    /// 받아쓰기 트레이스 보기 (읽기 전용, D-17)
    Traces(traces::TracesArgs),
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Eval(args) => eval::run(*args),
        Command::Traces(args) => traces::run(args),
    }
}

#[cfg(test)]
mod tests {
    use super::Cli;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
