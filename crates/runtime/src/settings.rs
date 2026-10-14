//! 설정 폴더 읽기(config.md 「불러오기, 검증, 변경 반영」).
//!
//! 파일 감시는 앱이 하고, 여기는 시작할 때 읽기([`load_config`])와 다시 읽기([`reload_config`])만 둔다.
//! 판단(실패하면 이전 설정 유지)은 `talkloft_config::reload` 의 것을 그대로 쓴다.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use talkloft_config::{ConfigSet, Diagnostic, LoadError, Platform, Reload};

/// 시작할 때 읽은 설정.
#[derive(Debug, Clone)]
pub struct StartupConfig {
    pub set: Arc<ConfigSet>,
    /// 모르는 키 등 사용자에게 알릴 경고.
    pub warnings: Vec<Diagnostic>,
    /// 이번에 새로 만든 기본 파일. 비어 있으면 첫 실행이 아니다.
    pub created: Vec<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{}: 기본 설정 파일을 만들지 못했다: {source}", dir.display())]
    CreateDefaults { dir: PathBuf, source: io::Error },
    /// 진단에 파일·줄·키 경로가 있다. 앱은 이것을 알림으로 보인다.
    #[error(transparent)]
    Load(#[from] LoadError),
}

/// 없는 기본 파일만 만든 뒤(규칙 6: 첫 실행 기본 파일 생성) 설정 폴더를 읽는다.
///
/// 「첫 실행」은 파일마다 판단한다: 세 파일 중 없는 것만 만들고, 있는 파일은 내용과 상관없이 건드리지
/// 않는다(`create_default_files`). 시작할 때는 이전 설정이 없으므로 검증에 실패하면 오류다.
pub fn load_config(dir: &Path, platform: Platform) -> Result<StartupConfig, ConfigError> {
    let created = talkloft_config::create_default_files(dir, platform).map_err(|source| {
        ConfigError::CreateDefaults {
            dir: dir.to_path_buf(),
            source,
        }
    })?;
    let loaded = ConfigSet::load_dir(dir, platform)?;
    Ok(StartupConfig {
        set: Arc::new(loaded.value),
        warnings: loaded.warnings,
        created,
    })
}

/// 파일이 바뀌었을 때 다시 읽는다. 실패하면 `previous` 를 그대로 쓴다.
///
/// 기본 파일은 만들지 않는다 — 실행 중에 사용자가 지운 파일을 앱이 되살리면 규칙 6 을 어긴다. 지운
/// 파일은 `ConfigSet::load_dir` 가 기본값으로 읽고 경고한다.
pub fn reload_config(dir: &Path, platform: Platform, previous: &Arc<ConfigSet>) -> Reload {
    talkloft_config::reload(previous, ConfigSet::load_dir(dir, platform))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use talkloft_config::FileKind;

    use super::*;

    const PLATFORM: Platform = Platform::MacOs;

    #[test]
    fn first_run_creates_the_three_default_files_and_loads_them() {
        let dir = tempfile::tempdir().unwrap();
        let config_dir = dir.path().join("talkloft");

        let startup = load_config(&config_dir, PLATFORM).unwrap();

        let mut created = startup.created.clone();
        created.sort();
        let mut expected: Vec<_> = [FileKind::Config, FileKind::Dictionary, FileKind::Profiles]
            .iter()
            .map(|kind| config_dir.join(kind.file_name()))
            .collect();
        expected.sort();
        assert_eq!(created, expected);
        assert_eq!(startup.set.config.stt.default, "local");
        assert!(startup.warnings.is_empty(), "{:?}", startup.warnings);
    }

    #[test]
    fn second_run_leaves_existing_files_untouched() {
        let dir = tempfile::tempdir().unwrap();
        load_config(dir.path(), PLATFORM).unwrap();
        // 사람이 고친 파일. 기본 파일과 다른 내용이어야 덮어썼는지 알 수 있다.
        let config_path = dir.path().join(FileKind::Config.file_name());
        let edited =
            fs::read_to_string(&config_path)
                .unwrap()
                .replacen("pause_ms: 400", "pause_ms: 450", 1);
        fs::write(&config_path, &edited).unwrap();
        let profiles_path = dir.path().join(FileKind::Profiles.file_name());
        let profiles_before = fs::read(&profiles_path).unwrap();

        let startup = load_config(dir.path(), PLATFORM).unwrap();

        assert!(startup.created.is_empty(), "{:?}", startup.created);
        assert_eq!(fs::read_to_string(&config_path).unwrap(), edited);
        assert_eq!(fs::read(&profiles_path).unwrap(), profiles_before);
        assert_eq!(startup.set.config.vad.pause_ms, 450);
    }

    #[test]
    fn only_missing_files_are_created() {
        let dir = tempfile::tempdir().unwrap();
        load_config(dir.path(), PLATFORM).unwrap();
        let dictionary = dir.path().join(FileKind::Dictionary.file_name());
        fs::remove_file(&dictionary).unwrap();

        let startup = load_config(dir.path(), PLATFORM).unwrap();

        assert_eq!(startup.created, vec![dictionary]);
    }

    #[test]
    fn invalid_config_at_startup_is_an_error_with_its_location() {
        let dir = tempfile::tempdir().unwrap();
        load_config(dir.path(), PLATFORM).unwrap();
        let config_path = dir.path().join(FileKind::Config.file_name());
        let broken = fs::read_to_string(&config_path).unwrap().replacen(
            "chain: [anthropic-fast, local]",
            "chain: [nowhere]",
            1,
        );
        fs::write(&config_path, broken).unwrap();

        let Err(ConfigError::Load(error)) = load_config(dir.path(), PLATFORM) else {
            panic!("broken config must not load");
        };
        let diagnostics = error.diagnostics();
        assert!(diagnostics.has_errors());
        assert!(
            diagnostics.0.iter().any(|d| d.file == config_path),
            "{diagnostics}"
        );
    }

    #[test]
    fn failed_reload_keeps_the_previous_config() {
        let dir = tempfile::tempdir().unwrap();
        let startup = load_config(dir.path(), PLATFORM).unwrap();
        let config_path = dir.path().join(FileKind::Config.file_name());
        fs::write(&config_path, "version: 1\nvad: [this is not a map\n").unwrap();

        let reload = reload_config(dir.path(), PLATFORM, &startup.set);

        assert!(!reload.applied);
        assert!(Arc::ptr_eq(&reload.active, &startup.set));
        assert!(reload.diagnostics.has_errors());
    }

    #[test]
    fn successful_reload_applies_the_new_config() {
        let dir = tempfile::tempdir().unwrap();
        let startup = load_config(dir.path(), PLATFORM).unwrap();
        let config_path = dir.path().join(FileKind::Config.file_name());
        let edited =
            fs::read_to_string(&config_path)
                .unwrap()
                .replacen("pause_ms: 400", "pause_ms: 500", 1);
        fs::write(&config_path, edited).unwrap();

        let reload = reload_config(dir.path(), PLATFORM, &startup.set);

        assert!(reload.applied);
        assert_eq!(reload.active.config.vad.pause_ms, 500);
    }

    #[test]
    fn reload_does_not_recreate_deleted_files() {
        let dir = tempfile::tempdir().unwrap();
        let startup = load_config(dir.path(), PLATFORM).unwrap();
        let dictionary = dir.path().join(FileKind::Dictionary.file_name());
        fs::remove_file(&dictionary).unwrap();

        let reload = reload_config(dir.path(), PLATFORM, &startup.set);

        assert!(reload.applied);
        assert!(!dictionary.exists());
    }

    #[test]
    fn plaintext_api_key_is_rejected_without_echoing_it() {
        let canary = "sk-ant-CANARY-runtime-7d1f";
        let dir = tempfile::tempdir().unwrap();
        load_config(dir.path(), PLATFORM).unwrap();
        let config_path = dir.path().join(FileKind::Config.file_name());
        let leaked = fs::read_to_string(&config_path).unwrap().replacen(
            "api_key: keychain:anthropic",
            &format!("api_key: {canary}"),
            1,
        );
        fs::write(&config_path, leaked).unwrap();

        let Err(error) = load_config(dir.path(), PLATFORM) else {
            panic!("plaintext key must be rejected");
        };
        assert!(!error.to_string().contains("CANARY"), "{error}");
        assert!(!format!("{error:?}").contains("CANARY"));
    }
}
