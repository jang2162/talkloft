//! 설정 폴더 읽기, 파일 간 검증, 다시 읽기 판단.
//!
//! 동작 원본은 docs/guides/design/config.md 「불러오기, 검증, 변경 반영」. 파일 감시와 알림은
//! 앱(runtime) 몫이고, 여기는 읽은 결과로 무엇을 쓸지 정하는 순수 함수까지만 둔다.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::de::DeserializeOwned;

use crate::config_file::Config;
use crate::de::{FileContext, ParsedFile, read_typed};
use crate::defaults::default_text;
use crate::diagnostic::{Diagnostic, Diagnostics, KeyPath, Severity};
use crate::dictionary::Dictionary;
use crate::hotkey::{HotkeyAction, HotkeyOrigin, RegisteredHotkey};
use crate::platform::Platform;
use crate::profiles::ProfilesFile;
use crate::prompts::{ExamplesFile, Prompts, StylesFile};
use crate::validate;
use crate::version::FileKind;

/// 사용자 공통 지침 파일. YAML이 아니라 그대로 읽는다.
pub const RULES_FILE: &str = "prompts/rules.md";

/// 설정 폴더에서 읽은 원문. `None`은 파일이 없다는 뜻이다.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    pub dir: PathBuf,
    pub config: Option<String>,
    pub profiles: Option<String>,
    pub dictionary: Option<String>,
    pub rules: Option<String>,
    pub styles: Option<String>,
    pub examples: Option<String>,
}

impl Sources {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            ..Self::default()
        }
    }

    /// 시험과 도구용: 그 종류의 원문을 넣는다.
    pub fn with(mut self, kind: FileKind, text: impl Into<String>) -> Self {
        *self.slot(kind) = Some(text.into());
        self
    }

    pub fn with_rules(mut self, text: impl Into<String>) -> Self {
        self.rules = Some(text.into());
        self
    }

    /// 설정 폴더의 파일을 읽는다. 없는 파일은 `None`으로 둔다.
    pub fn read_dir(dir: &Path) -> Result<Self, LoadError> {
        let mut sources = Self::new(dir);
        for kind in FileKind::ALL {
            *sources.slot(kind) = read_optional(&dir.join(kind.file_name()))?;
        }
        sources.rules = read_optional(&dir.join(RULES_FILE))?;
        Ok(sources)
    }

    pub fn path(&self, kind: FileKind) -> PathBuf {
        self.dir.join(kind.file_name())
    }

    pub fn text(&self, kind: FileKind) -> Option<&str> {
        match kind {
            FileKind::Config => self.config.as_deref(),
            FileKind::Profiles => self.profiles.as_deref(),
            FileKind::Dictionary => self.dictionary.as_deref(),
            FileKind::Styles => self.styles.as_deref(),
            FileKind::Examples => self.examples.as_deref(),
        }
    }

    fn slot(&mut self, kind: FileKind) -> &mut Option<String> {
        match kind {
            FileKind::Config => &mut self.config,
            FileKind::Profiles => &mut self.profiles,
            FileKind::Dictionary => &mut self.dictionary,
            FileKind::Styles => &mut self.styles,
            FileKind::Examples => &mut self.examples,
        }
    }
}

fn read_optional(path: &Path) -> Result<Option<String>, LoadError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(LoadError::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// 읽기에 성공한 값과 함께 나온 경고.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded<T> {
    pub value: T,
    pub warnings: Vec<Diagnostic>,
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("{}: 읽지 못했다: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
    #[error("{0}")]
    Invalid(Diagnostics),
}

impl LoadError {
    /// 알림에 보일 진단 목록. 읽기 오류도 파일 이름이 붙은 진단 하나로 바꾼다.
    pub fn diagnostics(&self) -> Diagnostics {
        match self {
            Self::Io { path, source } => Diagnostics(vec![Diagnostic {
                severity: Severity::Error,
                file: path.clone(),
                location: None,
                path: KeyPath::root(),
                message: format!("읽지 못했다: {source}"),
            }]),
            Self::Invalid(diagnostics) => diagnostics.clone(),
        }
    }
}

/// 설정 폴더 전체.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigSet {
    pub config: Config,
    pub profiles: ProfilesFile,
    pub dictionary: Dictionary,
    pub prompts: Prompts,
}

/// 파일 간 검증이 진단 위치를 찾을 때 쓰는 파일별 문맥.
pub(crate) struct Contexts {
    pub config: FileContext,
    pub profiles: FileContext,
    pub examples: FileContext,
}

impl ConfigSet {
    /// 설정 폴더를 읽고 검증한다.
    pub fn load_dir(dir: &Path, platform: Platform) -> Result<Loaded<Self>, LoadError> {
        let sources = Sources::read_dir(dir)?;
        Self::from_sources(&sources, platform).map_err(LoadError::Invalid)
    }

    /// 원문에서 읽고 검증한다. 오류가 하나라도 있으면 모든 파일의 진단을 모아 돌려준다.
    ///
    /// `config.yaml`·`profiles.yaml`·`dictionary.yaml`이 없으면 그 OS의 기본 파일 내용을
    /// 쓰고 경고한다. `prompts/`는 선택이라 없어도 경고하지 않는다.
    pub fn from_sources(
        sources: &Sources,
        platform: Platform,
    ) -> Result<Loaded<Self>, Diagnostics> {
        let mut diagnostics = Vec::new();
        let config = read_kind::<Config>(sources, FileKind::Config, platform, &mut diagnostics);
        let profiles =
            read_kind::<ProfilesFile>(sources, FileKind::Profiles, platform, &mut diagnostics);
        let mut dictionary =
            read_kind::<Dictionary>(sources, FileKind::Dictionary, platform, &mut diagnostics);
        let styles = read_kind::<StylesFile>(sources, FileKind::Styles, platform, &mut diagnostics);
        let examples =
            read_kind::<ExamplesFile>(sources, FileKind::Examples, platform, &mut diagnostics);

        if let Some(file) = &config {
            validate::config(&file.value, &file.context, &mut diagnostics);
        }
        if let Some(file) = &profiles {
            validate::profiles(&file.value, &file.context, &mut diagnostics);
        }
        if let Some(file) = &mut dictionary {
            validate::dictionary(&mut file.value, &file.context, &mut diagnostics);
        }
        if let Some(file) = &styles {
            validate::styles(&file.value, &file.context, &mut diagnostics);
        }
        if let Some(file) = &examples {
            validate::examples(&file.value, &file.context, &mut diagnostics);
        }

        // 파일 간 검증은 다섯 파일을 모두 읽었을 때만 한다. 하나라도 못 읽었으면 참조
        // 오류가 그 파일의 오류를 따라 나온 거짓 오류일 수 있다.
        let (Some(config), Some(profiles), Some(dictionary), Some(styles), Some(examples)) =
            (config, profiles, dictionary, styles, examples)
        else {
            return Err(Diagnostics(diagnostics));
        };
        let contexts = Contexts {
            config: config.context,
            profiles: profiles.context,
            examples: examples.context,
        };
        let set = Self {
            config: config.value,
            profiles: profiles.value,
            dictionary: dictionary.value,
            prompts: Prompts {
                rules: sources.rules.clone(),
                styles: styles.value,
                examples: examples.value,
            },
        };
        validate::cross(&set, &contexts, &mut diagnostics);

        let diagnostics = Diagnostics(diagnostics);
        if diagnostics.has_errors() {
            return Err(diagnostics);
        }
        Ok(Loaded {
            value: set,
            warnings: diagnostics.0,
        })
    }
}

impl ConfigSet {
    /// 실제로 등록할 단축키 전부: 전역 단축키, 그다음 켜진 프로필의 전용 단축키(목록 순서).
    ///
    /// 프로필 전용 단축키는 config.yaml의 `hotkeys.profiles.<id>`가 있으면 그것을 쓴다
    /// (`null`이면 이 기기에서 없음). 같은 `id`가 두 번 나오면 앞의 프로필만 본다 —
    /// `ProfilesFile::get`과 같은 규칙이다.
    pub fn hotkeys(&self) -> Vec<RegisteredHotkey> {
        let mut hotkeys = self.config.hotkeys.registered();
        let overrides = &self.config.hotkeys.profiles;
        let mut seen = HashSet::new();
        for (i, profile) in self.profiles.profiles.iter().enumerate() {
            if !seen.insert(profile.id.as_str()) || !profile.enabled {
                continue;
            }
            let action = HotkeyAction::Profile(profile.id.clone());
            let registered = match overrides.get(&profile.id) {
                Some(binding) => RegisteredHotkey::from_binding(
                    action,
                    binding.as_ref(),
                    HotkeyOrigin {
                        file: FileKind::Config,
                        path: KeyPath::root()
                            .key("hotkeys")
                            .key("profiles")
                            .key(profile.id.clone()),
                    },
                ),
                None => RegisteredHotkey::from_binding(
                    action,
                    profile.hotkey.as_ref(),
                    HotkeyOrigin {
                        file: FileKind::Profiles,
                        path: KeyPath::root().key("profiles").index(i).key("hotkey"),
                    },
                ),
            };
            hotkeys.extend(registered);
        }
        hotkeys
    }
}

fn read_kind<T: DeserializeOwned + Default>(
    sources: &Sources,
    kind: FileKind,
    platform: Platform,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<ParsedFile<T>> {
    let path = sources.path(kind);
    let (text, missing) = match (sources.text(kind), default_text(kind, platform)) {
        (Some(text), _) => (text.to_owned(), false),
        (None, Some(default)) => (default.into_owned(), true),
        (None, None) => {
            return Some(ParsedFile {
                value: T::default(),
                context: FileContext {
                    path,
                    spans: Default::default(),
                },
                warnings: Vec::new(),
                raw: serde_json::Value::Null,
                unknown: Vec::new(),
            });
        }
    };
    match read_typed::<T>(kind, &path, &text) {
        Ok(mut file) => {
            if missing {
                file.warnings.push(Diagnostic {
                    severity: Severity::Warning,
                    file: path,
                    location: None,
                    path: KeyPath::root(),
                    message: "파일이 없어 기본값을 쓴다".to_owned(),
                });
            }
            diagnostics.append(&mut file.warnings);
            Some(file)
        }
        Err(mut errors) => {
            diagnostics.append(&mut errors);
            None
        }
    }
}

macro_rules! parse_one {
    ($(#[$doc:meta])* $name:ident, $ty:ty, $kind:expr, $validate:path) => {
        $(#[$doc])*
        pub fn $name(path: &Path, text: &str) -> Result<Loaded<$ty>, Diagnostics> {
            let mut file = read_typed::<$ty>($kind, path, text).map_err(Diagnostics)?;
            let mut diagnostics = std::mem::take(&mut file.warnings);
            // `&mut`: 사전 검증은 건너뛸 규칙을 값에서 뺀다. 나머지 검증은 읽기만 한다.
            $validate(&mut file.value, &file.context, &mut diagnostics);
            let diagnostics = Diagnostics(diagnostics);
            if diagnostics.has_errors() {
                return Err(diagnostics);
            }
            Ok(Loaded {
                value: file.value,
                warnings: diagnostics.0,
            })
        }
    };
}

parse_one!(
    /// `config.yaml` 하나만 읽고 그 파일 안에서 검증한다.
    parse_config, Config, FileKind::Config, validate::config
);
parse_one!(
    /// `profiles.yaml` 하나만 읽고 그 파일 안에서 검증한다(제공자·스타일 참조는 보지 않는다).
    parse_profiles, ProfilesFile, FileKind::Profiles, validate::profiles
);
parse_one!(
    /// `dictionary.yaml` 하나만 읽고 검증한다.
    parse_dictionary, Dictionary, FileKind::Dictionary, validate::dictionary
);
parse_one!(
    /// `prompts/styles.yaml` 하나만 읽고 검증한다.
    parse_styles, StylesFile, FileKind::Styles, validate::styles
);
parse_one!(
    /// `prompts/examples.yaml` 하나만 읽고 검증한다.
    parse_examples, ExamplesFile, FileKind::Examples, validate::examples
);

/// 다시 읽은 결과로 무엇을 쓸지 정한 것.
#[derive(Debug, Clone)]
pub struct Reload {
    /// 앞으로 쓸 설정. 실패했으면 마지막으로 정상이던 설정이다.
    pub active: Arc<ConfigSet>,
    /// 새 설정으로 바꿨는가.
    pub applied: bool,
    /// 사용자에게 알릴 진단(오류와 경고).
    pub diagnostics: Diagnostics,
}

/// 파일이 바뀌어 다시 읽었을 때: 성공하면 새 설정, 실패하면 이전 설정을 유지한다.
pub fn reload(previous: &Arc<ConfigSet>, result: Result<Loaded<ConfigSet>, LoadError>) -> Reload {
    match result {
        Ok(loaded) => Reload {
            active: Arc::new(loaded.value),
            applied: true,
            diagnostics: Diagnostics(loaded.warnings),
        },
        Err(error) => Reload {
            active: Arc::clone(previous),
            applied: false,
            diagnostics: error.diagnostics(),
        },
    }
}
