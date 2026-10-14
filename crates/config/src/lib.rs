//! 설정 파일 타입·검증·버전 변환. 다른 talkloft 크레이트에 의존하지 않는다.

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
pub mod schema;
pub mod secret;
mod validate;
pub mod version;
mod yaml;

pub use apps::AppSet;
pub use config_file::Config;
pub use defaults::create_default_files;
pub use diagnostic::{Diagnostic, Diagnostics, KeyPath, Location, Segment, Severity};
pub use dictionary::{Dictionary, Replacement};
pub use hotkey::{HotkeyBinding, HotkeyMode};
pub use load::{
    ConfigSet, LoadError, Loaded, RULES_FILE, Reload, Sources, parse_config, parse_dictionary,
    parse_examples, parse_profiles, parse_styles, reload,
};
pub use platform::Platform;
pub use profiles::{Profile, ProfilesFile};
pub use prompts::{ExamplesFile, Prompts, StylesFile};
pub use secret::SecretRef;
pub use version::{CURRENT_VERSION, FileKind};
