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

/// 1단계부터 쓰던 설정 DB 처럼 1단계 처음 사전 네 줄을 사용자 행으로 넣는다. 새 설정 DB 의 처음 사전은 비어 있어(D-76)
/// 「안 쓰인 규칙」·순서 바뀜 같은 사용자 사전 시험이 볼 행이 없다.
#[allow(dead_code)] // 이 모듈을 쓰는 시험 파일마다 따로 컴파일된다.
pub fn put_phase1_dictionary(data_dir: &Path) {
    use talkloft_config::settings::{Change, DictionaryValue, Entry};
    use talkloft_runtime::settings::{Edit, SettingsDb};

    let path = talkloft_store::SettingsStore::path_in(data_dir);
    let platform = talkloft_config::Platform::current();
    let device = "01JAAAAAAAAAAAAAAAAAAAAAAA";
    let mut db = SettingsDb::open(&path, platform, device.parse().unwrap())
        .unwrap()
        .db;
    let entry = |key: &str, body: serde_json::Value| Entry {
        key: key.to_owned(),
        body: body.as_object().unwrap().clone(),
    };
    // crates/config/tests/fixtures/phase1-dictionary.yaml 과 같은 행.
    let dictionary = Some(DictionaryValue {
        language: Default::default(),
        vocabulary: ["React", "useEffect", "Kubernetes", "talkloft"]
            .map(str::to_owned)
            .to_vec(),
        replacements: vec![
            entry("리액트", serde_json::json!({ "to": "React" })),
            entry("유즈 이펙트", serde_json::json!({ "to": "useEffect" })),
            entry(
                "쿠버(네티스|네티즈)",
                serde_json::json!({ "regex": true, "to": "Kubernetes" }),
            ),
            entry(
                "톡 로프트",
                serde_json::json!({ "to": "talkloft", "particles": false }),
            ),
        ],
    });
    db.write(Edit::Screen(Change::MergeItems {
        profiles: None,
        dictionary,
    }))
    .unwrap();
}
