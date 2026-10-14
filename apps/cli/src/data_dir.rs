//! 데이터 폴더·설정 폴더(config.md 「위치」). 기록 DB(`talkloft.db`)·모델(`models/`)·로그(`logs/`)가 데이터 폴더
//! 아래에 있고, `traces`·`models`·`diagnostics`·로그 초기화가 같은 함수로 찾는다. 데이터 폴더를 정하는 일은
//! runtime 몫이라, runtime 이 생기면 이 모듈은 그쪽으로 옮긴다.

use std::ffi::OsString;
use std::path::PathBuf;

/// 이 OS 의 데이터 폴더. 설계에 없는 OS 나 환경 변수가 비어 있으면 `None`.
pub fn data_dir() -> Option<PathBuf> {
    data_dir_for(std::env::consts::OS, |key| std::env::var_os(key))
}

/// macOS 는 `~/Library/Application Support/talkloft/data/`, Windows 는 `%LOCALAPPDATA%\talkloft\` 이다.
/// 설계에 없는 OS(Linux 등)는 경로를 지어내지 않고 `None` 이다.
pub fn data_dir_for(os: &str, env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let non_empty = |key| env(key).filter(|v| !v.is_empty()).map(PathBuf::from);
    match os {
        "macos" => Some(non_empty("HOME")?.join("Library/Application Support/talkloft/data")),
        "windows" => Some(non_empty("LOCALAPPDATA")?.join("talkloft")),
        _ => None,
    }
}

/// 이 OS 의 설정 폴더(`config.yaml`·`profiles.yaml`·`dictionary.yaml`·`prompts/`). 없는 OS 는 `None`.
pub fn config_dir() -> Option<PathBuf> {
    config_dir_for(std::env::consts::OS, |key| std::env::var_os(key))
}

/// macOS 는 `~/Library/Application Support/talkloft/`, Windows 는 `%APPDATA%\talkloft\` 이다.
pub fn config_dir_for(os: &str, env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let non_empty = |key| env(key).filter(|v| !v.is_empty()).map(PathBuf::from);
    match os {
        "macos" => Some(non_empty("HOME")?.join("Library/Application Support/talkloft")),
        "windows" => Some(non_empty("APPDATA")?.join("talkloft")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_dir_follows_config_md_locations() {
        let env = |key: &str| match key {
            "HOME" => Some(OsString::from("/Users/me")),
            "LOCALAPPDATA" => Some(OsString::from(r"C:\Users\me\AppData\Local")),
            _ => None,
        };
        assert_eq!(
            data_dir_for("macos", env),
            Some(PathBuf::from(
                "/Users/me/Library/Application Support/talkloft/data"
            ))
        );
        assert_eq!(
            data_dir_for("windows", env),
            Some(PathBuf::from(r"C:\Users\me\AppData\Local").join("talkloft"))
        );
        assert_eq!(data_dir_for("linux", env), None);
    }

    #[test]
    fn config_dir_follows_config_md_locations() {
        let env = |key: &str| match key {
            "HOME" => Some(OsString::from("/Users/me")),
            "APPDATA" => Some(OsString::from(r"C:\Users\me\AppData\Roaming")),
            _ => None,
        };
        assert_eq!(
            config_dir_for("macos", env),
            Some(PathBuf::from(
                "/Users/me/Library/Application Support/talkloft"
            ))
        );
        assert_eq!(
            config_dir_for("windows", env),
            Some(PathBuf::from(r"C:\Users\me\AppData\Roaming").join("talkloft"))
        );
        assert_eq!(config_dir_for("linux", env), None);
    }
}
