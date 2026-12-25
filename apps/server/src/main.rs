//! `talkloft-server` 실행 파일(D-91).

mod account_limit;
mod cli;
mod settings;
mod usage_report;

use clap::Parser;

fn main() -> anyhow::Result<()> {
    cli::Cli::parse().run()
}
