//! 설정 폴더와 데이터 폴더(config.md 「위치」). 앱과 CLI 가 이 함수로 같은 폴더를 찾는다 — 모델
//! (models.md 「모델 파일」의 위치)과 기록 DB 를 둘이 함께 쓰기 때문이다.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::device::DEVICE_ID_FILE;

/// 기록 DB 파일 이름. 데이터 폴더 바로 아래에 둔다(storage.md 의 `data/talkloft.db`).
pub const DB_FILE: &str = "talkloft.db";

/// 이 실행에서 쓸 두 폴더. 시험과 도구는 [`Paths::new`] 로 임시 폴더를 넣는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// `config.yaml`·`profiles.yaml`·`dictionary.yaml`·`prompts/`.
    pub config_dir: PathBuf,
    /// 기록 DB, `models/`, `device_id`.
    pub data_dir: PathBuf,
}

impl Paths {
    pub fn new(config_dir: impl Into<PathBuf>, data_dir: impl Into<PathBuf>) -> Self {
        Self {
            config_dir: config_dir.into(),
            data_dir: data_dir.into(),
        }
    }

    /// 이 OS 의 기본 위치. 설계에 없는 OS 나 환경 변수가 비어 있으면 `None`. 이유는 [`Paths::resolve`].
    pub fn current() -> Option<Self> {
        Self::resolve().ok()
    }

    pub fn for_os(os: &str, env: impl Fn(&str) -> Option<OsString>) -> Option<Self> {
        Self::resolve_for(os, env).ok()
    }

    /// 이 OS 의 기본 위치. 못 정하면 그 이유(설계에 없는 OS, 비어 있는 환경 변수).
    pub fn resolve() -> Result<Self, PathsError> {
        Self::resolve_for(std::env::consts::OS, |key| std::env::var_os(key))
    }

    pub fn resolve_for(
        os: &str,
        env: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Self, PathsError> {
        let (config_var, data_var) = match os {
            "macos" => ("HOME", "HOME"),
            "windows" => ("APPDATA", "LOCALAPPDATA"),
            _ => return Err(PathsError::UnsupportedOs(os.to_owned())),
        };
        let missing = |var: &str| PathsError::MissingVariable(var.to_owned());
        Ok(Self::new(
            config_dir_for(os, &env).ok_or_else(|| missing(config_var))?,
            data_dir_for(os, &env).ok_or_else(|| missing(data_var))?,
        ))
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join(DB_FILE)
    }

    pub fn device_id_path(&self) -> PathBuf {
        self.data_dir.join(DEVICE_ID_FILE)
    }
}

/// 폴더 위치를 정하지 못한 이유.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathsError {
    #[error("이 OS({0})의 설정·데이터 폴더 위치가 설계에 없다(macOS·Windows 만)")]
    UnsupportedOs(String),
    #[error("환경 변수 `{0}` 가 비어 있어 설정·데이터 폴더 위치를 정할 수 없다")]
    MissingVariable(String),
}

/// 이 OS 의 설정 폴더. 설계에 없는 OS 나 환경 변수가 비어 있으면 `None`.
pub fn config_dir() -> Option<PathBuf> {
    config_dir_for(std::env::consts::OS, |key| std::env::var_os(key))
}

/// macOS 는 `~/Library/Application Support/talkloft/`, Windows 는 `%APPDATA%\talkloft\` 이다.
pub fn config_dir_for(os: &str, env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    match os {
        "macos" => Some(non_empty(&env, "HOME")?.join("Library/Application Support/talkloft")),
        "windows" => Some(non_empty(&env, "APPDATA")?.join("talkloft")),
        _ => None,
    }
}

/// 이 OS 의 데이터 폴더. 설계에 없는 OS 나 환경 변수가 비어 있으면 `None`.
pub fn data_dir() -> Option<PathBuf> {
    data_dir_for(std::env::consts::OS, |key| std::env::var_os(key))
}

/// macOS 는 `~/Library/Application Support/talkloft/data/`, Windows 는 `%LOCALAPPDATA%\talkloft\` 이다.
/// 설계에 없는 OS(Linux 등)는 경로를 지어내지 않고 `None` 이다.
pub fn data_dir_for(os: &str, env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    match os {
        "macos" => Some(non_empty(&env, "HOME")?.join("Library/Application Support/talkloft/data")),
        "windows" => Some(non_empty(&env, "LOCALAPPDATA")?.join("talkloft")),
        _ => None,
    }
}

fn non_empty(env: &impl Fn(&str) -> Option<OsString>, key: &str) -> Option<PathBuf> {
    env(key).filter(|v| !v.is_empty()).map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(key: &str) -> Option<OsString> {
        match key {
            "HOME" => Some(OsString::from("/Users/me")),
            "APPDATA" => Some(OsString::from(r"C:\Users\me\AppData\Roaming")),
            "LOCALAPPDATA" => Some(OsString::from(r"C:\Users\me\AppData\Local")),
            _ => None,
        }
    }

    #[test]
    fn folders_follow_config_md_locations() {
        assert_eq!(
            Paths::for_os("macos", env),
            Some(Paths::new(
                "/Users/me/Library/Application Support/talkloft",
                "/Users/me/Library/Application Support/talkloft/data",
            ))
        );
        assert_eq!(
            Paths::for_os("windows", env),
            Some(Paths::new(
                PathBuf::from(r"C:\Users\me\AppData\Roaming").join("talkloft"),
                PathBuf::from(r"C:\Users\me\AppData\Local").join("talkloft"),
            ))
        );
    }

    #[test]
    fn unknown_os_and_empty_variables_give_no_folder() {
        assert_eq!(Paths::for_os("linux", env), None);
        assert_eq!(data_dir_for("linux", env), None);
        let empty = |_: &str| Some(OsString::new());
        assert_eq!(config_dir_for("macos", empty), None);
        assert_eq!(data_dir_for("windows", empty), None);
    }

    #[test]
    fn the_reason_names_the_empty_variable_not_the_os() {
        let empty = |_: &str| Some(OsString::new());
        assert_eq!(
            Paths::resolve_for("macos", empty),
            Err(PathsError::MissingVariable("HOME".into()))
        );
        let no_local = |key: &str| (key != "LOCALAPPDATA").then(|| env(key)).flatten();
        assert_eq!(
            Paths::resolve_for("windows", no_local),
            Err(PathsError::MissingVariable("LOCALAPPDATA".into()))
        );
        let no_roaming = |key: &str| (key != "APPDATA").then(|| env(key)).flatten();
        assert_eq!(
            Paths::resolve_for("windows", no_roaming),
            Err(PathsError::MissingVariable("APPDATA".into()))
        );
        assert_eq!(
            Paths::resolve_for("linux", env),
            Err(PathsError::UnsupportedOs("linux".into()))
        );
        assert!(
            PathsError::MissingVariable("HOME".into())
                .to_string()
                .contains("HOME")
        );
    }

    #[test]
    fn db_and_device_files_live_in_the_data_folder() {
        let paths = Paths::new("/c", "/d");
        assert_eq!(paths.db_path(), PathBuf::from("/d/talkloft.db"));
        assert_eq!(paths.device_id_path(), PathBuf::from("/d/device_id"));
    }
}
