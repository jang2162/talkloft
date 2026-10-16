//! 설정 파일 타입·검증·버전 변환. 다른 talkloft 크레이트에 의존하지 않는다.
//!
//! 형식의 원본은 docs/guides/design/config.md. 진입점:
//!
//! - [`ConfigSet::load_dir`] / [`ConfigSet::from_sources`]: 설정 폴더 전체를 읽고 파일 간까지 검증한다.
//! - [`reload`]: 다시 읽은 결과가 실패면 마지막 정상 설정을 유지한다.
//! - [`parse_config`] 등: 파일 하나만 읽고 그 파일 안에서 검증한다.
//! - [`create_default_files`]: 없는 기본 파일만 만든다.
//! - [`schema::json_schema`]: 에디터 자동 완성용 JSON Schema.
//! - [`settings`]: 설정 DB의 값(몫별로 사용자가 정한 키만 담은 트리)과 YAML 가져오기·내보내기.

pub mod apps;
pub mod config_file;
mod de;
pub mod defaults;
pub mod diagnostic;
pub mod dictionary;
pub mod hotkey;
mod load;
pub mod platform;
pub mod profiles;
pub mod prompts;
mod redact;
pub mod schema;
pub mod secret;
pub mod settings;
mod validate;
pub mod version;
mod yaml;

pub use apps::AppSet;
pub use config_file::Config;
pub use defaults::create_default_files;
pub use diagnostic::{Diagnostic, Diagnostics, KeyPath, Location, Segment, Severity};
pub use dictionary::{Dictionary, Replacement};
pub use hotkey::{HotkeyAction, HotkeyBinding, HotkeyMode, HotkeyOrigin, RegisteredHotkey};
pub use load::{
    ConfigSet, LoadError, Loaded, RULES_FILE, Reload, Sources, parse_config, parse_dictionary,
    parse_examples, parse_profiles, parse_styles, reload,
};
pub use platform::Platform;
pub use profiles::{Profile, ProfilesFile};
pub use prompts::{ExamplesFile, Prompts, StylesFile};
pub use secret::SecretRef;
pub use version::{CURRENT_VERSION, FileKind};
