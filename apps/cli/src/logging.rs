//! CLI 로그 초기화. 설정은 runtime 의 [`talkloft_runtime::logging`] 이 앱과 똑같이 한다(logging.md).
//!
//! 로그는 데이터 폴더의 `logs/cli-YYYYMMDD.log` 에 쓰고, `--verbose` 면 표준 오류에도 쓴다. 표준 출력에는 쓰지
//! 않는다(`--json` 출력, 규칙 13).
//!
//! 데이터 폴더가 아직 없으면(앱을 한 번도 띄우지 않았거나 설계에 없는 OS) 파일 로그를 걸지 않는다 — 폴더를
//! 만드는 것은 앱의 첫 실행이다. 로그를 걸지 못해도 명령은 그대로 돈다.
//!
//! 로그 설정은 설정 DB의 `logging` 이다(config.md 「CLI가 설정을 읽는 자리」). 설정 DB가 없거나 읽지 못하면 기본값 —
//! 그 사유는 설정을 쓰는 명령이 알린다.

use talkloft_config::Platform;
use talkloft_runtime::logging::{self, LogKind, LogOptions, Logging};

/// 버리면 남은 줄을 쓰고 닫는다. `main` 이 끝날 때까지 들고 있는다.
pub fn init(verbose: bool) -> Option<Logging> {
    let data_dir = talkloft_runtime::paths::data_dir().filter(|dir| dir.is_dir())?;
    let config = talkloft_runtime::settings::logging_config(&data_dir, Platform::current());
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
