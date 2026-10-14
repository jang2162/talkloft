//! 첫 실행 기본 파일. 내용은 docs/guides/design/config.md의 예시 YAML을 그대로 옮긴 것이다
//! (`defaults/*.yaml`). 문서와 갈라지면 `tests/doc_examples.rs`가 깨진다.
//!
//! 앱은 설정 파일을 고쳐 쓰지 않는다(구현 안내 규칙 6). 여기서 하는 것은 없는 파일을
//! 만드는 것뿐이고, 이미 있는 파일은 내용과 상관없이 건드리지 않는다.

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
