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

/// 앱이 처음 뜰 때 만드는 것과 같은 설정 DB(그 OS 처음 값)와 `device_id` 를 `data_dir` 에 만들고, 기기 설정 키를
/// 설정 화면 한 칸처럼 바꾼다. CLI 는 설정 DB를 만들지 않으므로 시험이 앱 대신 만든다.
#[allow(dead_code)]
pub fn settings_db(data_dir: &Path, keys: &[(&str, serde_json::Value)]) -> PathBuf {
    use talkloft_config::settings::Change;
    use talkloft_runtime::settings::{Edit, SettingsDb};

    std::fs::create_dir_all(data_dir).unwrap();
    let device = "01JAAAAAAAAAAAAAAAAAAAAAAA";
    std::fs::write(
        data_dir.join(talkloft_runtime::device::DEVICE_ID_FILE),
        device,
    )
    .unwrap();
    let path = talkloft_store::SettingsStore::path_in(data_dir);
    let platform = talkloft_config::Platform::current();
    let mut db = SettingsDb::open(&path, platform, device.parse().unwrap())
        .unwrap()
        .db;
    for (key, value) in keys {
        db.write(Edit::Screen(Change::SetKey {
            path: talkloft_config::KeyPath::parse(key),
            value: value.clone(),
        }))
        .unwrap();
    }
    path
}
