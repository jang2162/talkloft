//! CLI 시험 공용 샌드박스. `talkloft` 실행 파일은 **반드시** [`Sandbox::command`] 로 띄운다.
//!
//! CLI 는 데이터 폴더(`HOME`·`LOCALAPPDATA` 에서 찾는다)가 있으면 그 아래 `logs/` 에 로그를 쓰고, 걸 때 보존
//! 기준으로 오래된 로그를 지운다. 실제 환경으로 띄우면 개발 머신의 사용자 폴더에 쓰고 지운다. 그래서 데이터·
//! 설정 폴더를 정하는 환경 변수를 모두 빈 임시 폴더로 돌린다. 다른 자리에서 실행 파일을 바로 띄우면
//! `tests/sandbox.rs` 가 실패한다.

use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Sandbox {
    home: tempfile::TempDir,
}

impl Sandbox {
    pub fn new() -> Self {
        Self {
            home: tempfile::tempdir().unwrap(),
        }
    }

    /// 가짜 사용자 폴더(`HOME`) 아래에서 도는 `talkloft`. 이 샌드박스보다 오래 살리지 않는다.
    pub fn command(&self) -> Command {
        let home = self.home.path();
        let mut command = Command::new(env!("CARGO_BIN_EXE_talkloft"));
        command
            .env("HOME", home)
            .env("USERPROFILE", home)
            .env("LOCALAPPDATA", home.join("local"))
            .env("APPDATA", home.join("roaming"))
            .env("XDG_DATA_HOME", home.join("xdg-data"))
            .env("XDG_CONFIG_HOME", home.join("xdg-config"))
            .env_remove("TALKLOFT_LOG");
        command
    }

    // 폴더를 들여다보는 시험(diagnostics)만 쓴다. 다른 시험 바이너리에서는 안 쓰여 경고가 난다.
    #[allow(dead_code)]
    pub fn path(&self) -> &Path {
        self.home.path()
    }

    /// 이 OS 의 기본 데이터 폴더(`talkloft_runtime::paths::data_dir` 와 같은 규칙). 만들지는 않는다.
    #[allow(dead_code)]
    pub fn data_dir(&self) -> PathBuf {
        if cfg!(windows) {
            self.home.path().join("local").join("talkloft")
        } else {
            self.home
                .path()
                .join("Library/Application Support/talkloft/data")
        }
    }
}
