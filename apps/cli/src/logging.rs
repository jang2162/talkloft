//! CLI 로그 초기화. 설정은 runtime 의 [`talkloft_runtime::logging`] 이 앱과 똑같이 한다(logging.md).
//!
//! 로그는 데이터 폴더의 `logs/cli-YYYYMMDD.log` 에 쓰고, `--verbose` 면 표준 오류에도 쓴다. 표준 출력에는 쓰지
//! 않는다(`--json` 출력, 규칙 13).
//!
//! 데이터 폴더가 아직 없으면(앱을 한 번도 띄우지 않았거나 설계에 없는 OS) 파일 로그를 걸지 않는다 — 폴더를
//! 만드는 것은 앱의 첫 실행이다. 로그를 걸지 못해도 명령은 그대로 돈다.

use std::path::Path;

use talkloft_config::config_file::LoggingConfig;
use talkloft_runtime::logging::{self, LogKind, LogOptions, Logging};

/// 버리면 남은 줄을 쓰고 닫는다. `main` 이 끝날 때까지 들고 있는다.
pub fn init(verbose: bool) -> Option<Logging> {
    let data_dir = talkloft_runtime::paths::data_dir().filter(|dir| dir.is_dir())?;
    let config = talkloft_runtime::paths::config_dir()
        .map(|dir| logging_config(&dir))
        .unwrap_or_default();
    let options = LogOptions::new(LogKind::Cli, data_dir.join("logs"), &config)
        .with_stderr(verbose)
        .with_env();
    match logging::init(options) {
        Ok(logging) => Some(logging),
        Err(error) => {
            if verbose {
                eprintln!("talkloft: 로그를 걸 수 없다: {error}");
            }
            None
        }
    }
}

/// `config.yaml` 의 `logging`. 없거나 읽을 수 없으면 기본값 — 설정 오류는 그 설정을 쓰는 명령이 알린다.
fn logging_config(config_dir: &Path) -> LoggingConfig {
    let path = config_dir.join("config.yaml");
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| talkloft_config::parse_config(&path, &text).ok())
        .map(|loaded| loaded.value.logging)
        .unwrap_or_default()
}
