//! 녹음 장치와 VAD 자원. Silero VAD 모델은 받지 않고 앱 리소스에 넣는다(models.md 「카탈로그」 아래
//! VAD 모델 항목) — 여기서는 그 파일을 어디서 찾을지만 정한다.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use talkloft_audio::{AudioCapture, AudioError, LevelCallback, VadResources};
use talkloft_config::ConfigSet;

/// 앱 리소스 안의 파일 이름(Handy 와 같은 Silero VAD v4).
pub const SILERO_MODEL_FILE: &str = "silero_vad_v4.onnx";
/// 개발·시험용: 이 경로의 모델을 먼저 쓴다. 앱 번들이 없는 `cargo run -p talkloft` 에서 쓴다.
pub const SILERO_MODEL_ENV: &str = "TALKLOFT_SILERO_MODEL";

/// Silero 모델 파일을 찾는다. 처음 있는 것을 쓴다:
///
/// 1. 환경 변수 [`SILERO_MODEL_ENV`].
/// 2. 앱이 넘긴 리소스 폴더(Tauri `resource_dir`).
/// 3. 실행 파일 옆, 그리고 macOS 앱 번들의 `Contents/Resources/` — CLI 는 앱 번들 안의 `talkloft` 를
///    가리키는 심볼릭 링크로 설치되므로(workspace.md 「실행 파일」) 링크를 따라간 실제 위치에서 찾는다.
///
/// 없으면 `None` 이다. 그때 `vad.backend: silero` 로 녹음을 열면 `AudioError::MissingSileroModel` 이다.
pub fn find_silero_model(
    resource_dir: Option<&Path>,
    exe: Option<&Path>,
    env: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    let from_env = env(SILERO_MODEL_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let exe_dir = exe
        .map(|exe| exe.canonicalize().unwrap_or_else(|_| exe.to_path_buf()))
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let candidates = from_env
        .into_iter()
        .chain(resource_dir.map(|dir| dir.join(SILERO_MODEL_FILE)))
        .chain(exe_dir.iter().flat_map(|dir| {
            [
                dir.join(SILERO_MODEL_FILE),
                dir.join("../Resources").join(SILERO_MODEL_FILE),
            ]
        }));
    candidates.into_iter().find(|path| path.is_file())
}

/// 이 프로세스의 VAD 자원.
pub fn vad_resources(resource_dir: Option<&Path>) -> VadResources {
    let exe = std::env::current_exe().ok();
    VadResources {
        silero_model: find_silero_model(resource_dir, exe.as_deref(), |key| std::env::var_os(key)),
    }
}

/// 설정의 장치로 마이크 스트림을 연다. 열면 macOS 마이크 권한 창이 뜰 수 있고 메뉴 막대에 마이크
/// 표시가 켜지므로, 언제 열지는 앱이 정한다(`AudioCapture` 주석).
pub fn open_capture(
    config: &ConfigSet,
    resources: &VadResources,
    levels: Option<LevelCallback>,
) -> Result<Arc<Mutex<AudioCapture>>, AudioError> {
    AudioCapture::open(&config.config.audio, &config.config.vad, resources, levels)
        .map(|capture| Arc::new(Mutex::new(capture)))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn no_env(_: &str) -> Option<OsString> {
        None
    }

    #[test]
    fn env_variable_wins_over_resources() {
        let dir = tempfile::tempdir().unwrap();
        let from_env = dir.path().join("dev.onnx");
        let resources = dir.path().join("resources");
        fs::create_dir_all(&resources).unwrap();
        fs::write(&from_env, b"onnx").unwrap();
        fs::write(resources.join(SILERO_MODEL_FILE), b"onnx").unwrap();
        let env = |key: &str| (key == SILERO_MODEL_ENV).then(|| from_env.clone().into_os_string());

        assert_eq!(
            find_silero_model(Some(&resources), None, env),
            Some(from_env.clone())
        );
        assert_eq!(
            find_silero_model(Some(&resources), None, no_env),
            Some(resources.join(SILERO_MODEL_FILE))
        );
    }

    #[test]
    fn macos_bundle_resources_are_found_from_the_executable() {
        let dir = tempfile::tempdir().unwrap();
        let contents = dir.path().join("Talkloft.app/Contents");
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        fs::create_dir_all(contents.join("Resources")).unwrap();
        let exe = contents.join("MacOS/talkloft");
        fs::write(&exe, b"").unwrap();
        fs::write(contents.join("Resources").join(SILERO_MODEL_FILE), b"onnx").unwrap();

        let found = find_silero_model(None, Some(&exe), no_env).unwrap();

        assert_eq!(
            found.canonicalize().unwrap(),
            contents
                .join("Resources")
                .join(SILERO_MODEL_FILE)
                .canonicalize()
                .unwrap()
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_cli_looks_next_to_the_real_executable() {
        let dir = tempfile::tempdir().unwrap();
        let real_dir = dir.path().join("app");
        fs::create_dir_all(&real_dir).unwrap();
        let real = real_dir.join("talkloft");
        fs::write(&real, b"").unwrap();
        fs::write(real_dir.join(SILERO_MODEL_FILE), b"onnx").unwrap();
        let link = dir.path().join("talkloft-link");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let found = find_silero_model(None, Some(&link), no_env).unwrap();

        assert_eq!(
            found,
            real_dir.canonicalize().unwrap().join(SILERO_MODEL_FILE)
        );
    }

    #[test]
    fn missing_model_gives_none() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("talkloft");
        fs::write(&exe, b"").unwrap();

        assert_eq!(
            find_silero_model(Some(dir.path()), Some(&exe), no_env),
            None
        );
    }
}
