//! 설정 파일 타입·검증·버전 변환. 다른 talkloft 크레이트에 의존하지 않는다.
//!
//! 형식의 원본은 docs/guides/design/config.md. 진입점:
//!
//! - [`ConfigSet::from_sources`]: 몫 원문 묶음을 읽고 파일 간까지 검증한다(시험·도구용).
//! - [`parse_config`] 등: 파일 하나만 읽고 그 파일 안에서 검증한다.
//! - [`defaults`]: 그 OS의 기본 YAML(새 설정 DB의 처음 값).
//! - [`schema::json_schema`]: 에디터 자동 완성용 JSON Schema.
//! - [`settings`]: 설정 DB의 값(몫별로 사용자가 정한 키만 담은 트리)과 YAML 가져오기·내보내기.

pub mod apps;
pub mod bundle;
pub mod config_file;
mod de;
pub mod defaults;
pub mod diagnostic;
pub mod dictionary;
pub mod hotkey;
mod load;
pub mod packs;
pub mod pipeline;
pub mod platform;
pub mod profiles;
pub mod prompts;
mod redact;
pub mod sanitize;
pub mod schema;
pub mod secret;
pub mod settings;
mod validate;
pub mod version;
mod yaml;

pub use apps::AppSet;
pub use config_file::Config;
pub use de::read_yaml_typed;
pub use diagnostic::{
    Diagnostic, DiagnosticKind, Diagnostics, KeyPath, Location, Segment, Severity,
};
pub use dictionary::{Dictionary, DictionaryLanguage, PackHide, Replacement};
pub use hotkey::{
    DROP_SELECTION_KEYS, HotkeyAction, HotkeyBinding, HotkeyMode, HotkeyOrigin, PanelAction,
    PanelHotkey, PanelHotkeys, RegisteredHotkey, YieldedHotkey, YieldedPanelHotkey, YieldedTo,
};
pub use load::{
    ConfigSet, Loaded, RULES_FILE, ResolvedLanguage, Sources, parse_config, parse_dictionary,
    parse_examples, parse_profiles, parse_styles,
};
pub use platform::Platform;
pub use profiles::{Profile, ProfileLanguage, ProfilesFile, command_chain};
pub use prompts::{ExamplesFile, Prompts, StylesFile};
pub use secret::SecretRef;
pub use version::{CURRENT_VERSION, FileKind};
