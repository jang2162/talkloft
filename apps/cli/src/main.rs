use clap::Parser;

/// 한국어·영어 개발 용어가 섞인 발화를 받아쓰는 talkloft의 CLI.
#[derive(Parser)]
#[command(name = "talkloft", version)]
struct Cli {}

fn main() {
    Cli::parse();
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
