//! 그 OS의 기본 YAML. 새 설정 DB의 처음 값이다 — 앱이 설정 DB를 만들 때 가져오기 길로 넣고, 앱 내장 기본값과
//! 같은 값은 거른다(`settings::initial_settings`, docs/guides/design/config.md 「기본 설정」). 내용은 config.md의
//! 예시 YAML을 그대로 옮긴 것이다(`defaults/*.yaml`). 문서와 갈라지면 `tests/doc_examples.rs`가 깨진다.
//!
//! `create_default_files`는 설정 DB로 옮기는 작업이 걷을 때까지 남긴 옛 설정 폴더 길이다. 없는 파일만 만들고,
//! 이미 있는 파일은 내용과 상관없이 건드리지 않는다.

use std::borrow::Cow;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::platform::Platform;
use crate::version::FileKind;

const CONFIG: &str = include_str!("../defaults/config.yaml");
const PROFILES: &str = include_str!("../defaults/profiles.yaml");
const DICTIONARY: &str = include_str!("../defaults/dictionary.yaml");

/// 첫 실행 때 만드는 파일. `prompts/`는 선택이라 만들지 않는다.
pub const DEFAULT_FILES: [FileKind; 3] =
    [FileKind::Config, FileKind::Profiles, FileKind::Dictionary];

/// 그 OS의 기본 파일 내용. 기본 파일이 없는 종류(`prompts/`)는 `None`.
pub fn default_text(kind: FileKind, platform: Platform) -> Option<Cow<'static, str>> {
    match kind {
        FileKind::Config => Some(match platform {
            Platform::MacOs => Cow::Borrowed(CONFIG),
            Platform::Windows => Cow::Owned(windows_config()),
        }),
        FileKind::Profiles => Some(Cow::Borrowed(PROFILES)),
        FileKind::Dictionary => Some(Cow::Borrowed(DICTIONARY)),
        FileKind::Styles | FileKind::Examples => None,
    }
}

/// 설계 예시는 macOS 기준이다. Windows는 녹음 단축키 기본값만 다르다(D-16).
fn windows_config() -> String {
    let mac = format!("keys: {}", Platform::MacOs.default_record_keys());
    let windows = format!("keys: {}", Platform::Windows.default_record_keys());
    debug_assert_eq!(CONFIG.matches(&mac).count(), 1);
    CONFIG.replacen(&mac, &windows, 1)
}

/// `dir`에 없는 기본 파일만 만든다. 만든 파일 경로를 돌려준다.
///
/// 있는지 확인한 뒤 쓰는 사이에 다른 프로세스가 파일을 만들어도 덮어쓰지 않도록
/// `create_new`로 연다.
pub fn create_default_files(dir: &Path, platform: Platform) -> io::Result<Vec<PathBuf>> {
    fs::create_dir_all(dir)?;
    let mut created = Vec::new();
    for kind in DEFAULT_FILES {
        let path = dir.join(kind.file_name());
        let Some(text) = default_text(kind, platform) else {
            continue;
        };
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(text.as_bytes())?;
                created.push(path);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Ok(created)
}
