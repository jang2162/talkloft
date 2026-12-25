//! CLI 로그 초기화. 설정은 runtime 의 [`talkloft_runtime::logging`] 이 앱과 똑같이 한다(logging.md).
//!
//! 로그는 데이터 폴더의 `logs/cli-YYYYMMDD.log`(`talkloft mcp` 는 `logs/mcp-YYYYMMDD.log`)에 쓰고, `--verbose` 면
//! 표준 오류에도 쓴다(`mcp` 는 빼고). 표준 출력에는 쓰지 않는다(`--json` 출력·MCP 메시지, 규칙 13).
//!
//! 데이터 폴더는 명령이 `--data-dir` 로 받았으면 그것, 아니면 이 OS 의 기본 위치다. 받은 폴더를 두고 기본 폴더에
//! 쓰면 임시 폴더로 돌린 명령도 실제 데이터 폴더에 로그를 남기고 그 폴더의 오래된 로그를 지운다.
//!
//! 데이터 폴더가 아직 없으면(앱을 한 번도 띄우지 않았거나 설계에 없는 OS) 파일 로그를 걸지 않는다 — 폴더를
//! 만드는 것은 앱의 첫 실행이다. 로그를 걸지 못해도 명령은 그대로 돈다.
//!
//! 로그 설정은 설정 DB의 `logging` 이다(config.md 「CLI가 설정을 읽는 자리」). 설정 DB가 없거나 읽지 못하면 기본값 —
//! 그 사유는 설정을 쓰는 명령이 알린다.

use std::path::Path;

use talkloft_config::Platform;
use talkloft_runtime::logging::{self, LogKind, LogOptions, Logging};

/// 버리면 남은 줄을 쓰고 닫는다. `main` 이 끝날 때까지 들고 있는다. `data_dir` 는 명령이 받은 `--data-dir`.
/// `kind` 가 [`LogKind::Mcp`] 면 `--verbose` 여도 표준 오류로 내지 않는다(runtime 이 무시한다).
pub fn init(verbose: bool, kind: LogKind, data_dir: Option<&Path>) -> Option<Logging> {
    let data_dir = match data_dir {
        Some(dir) => dir.to_path_buf(),
        None => talkloft_runtime::paths::data_dir()?,
    };
    if !data_dir.is_dir() {
        return None;
    }
    let config = talkloft_runtime::settings::logging_config(&data_dir, Platform::current());
    let options = LogOptions::new(kind, data_dir.join("logs"), &config)
        .with_stderr(verbose)
        .with_env();
    match logging::init(options) {
        Ok(logging) => Some(logging),
        Err(error) => {
            if verbose {
                eprintln!("talkloft: 로그를 걸 수 없습니다: {error}");
            }
            None
        }
    }
}
