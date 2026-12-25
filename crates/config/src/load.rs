//! 몫 원문 묶음([`Sources`])을 읽어 파일 간까지 검증하는 길과 파일 하나 읽기.
//!
//! 동작 원본은 docs/guides/design/config.md 「검증과 오류 위치」. 설정의 원본은 설정 DB이고(D-27) 그 값은
//! `settings::Settings::to_config_set` 이 같은 검증으로 읽는다. 이 길은 원문을 메모리에서 바로 검증하는 시험·도구용이고,
//! 설정 폴더를 읽지 않는다.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;

use crate::config_file::Config;
use crate::de::{FileContext, ParsedFile, read_typed};
use crate::defaults::default_text;
use crate::diagnostic::{Diagnostic, DiagnosticKind, Diagnostics, KeyPath, Severity};
use crate::dictionary::Dictionary;
use crate::hotkey::{
    HotkeyAction, HotkeyOrigin, PanelHotkeys, RegisteredHotkey, YieldedHotkey, split_panel,
    split_yielded,
};
use crate::packs::{self, LanguageLayer};
use crate::platform::Platform;
use crate::profiles::{Profile, ProfilesFile};
use crate::prompts::{ExamplesFile, Prompts, StylesFile};
use crate::validate;
use crate::version::FileKind;

/// 사용자 공통 지침 파일. YAML이 아니라 그대로 읽는다.
pub const RULES_FILE: &str = "prompts/rules.md";

/// 몫 원문 묶음(시험·도구가 넣는다). `dir` 은 진단에 보일 파일 경로의 기준이다. `None`은 파일이 없다는 뜻이다.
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

/// 읽기에 성공한 값과 함께 나온 경고.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded<T> {
    pub value: T,
    pub warnings: Vec<Diagnostic>,
}

/// 몫 전체를 읽어 검증한 설정. 설정 DB의 값도 이 타입으로 읽는다(`settings::Settings::to_config_set`).
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigSet {
    pub config: Config,
    pub profiles: ProfilesFile,
    pub dictionary: Dictionary,
    pub prompts: Prompts,
    /// 이 기기에 파일로 가져온 언어 팩(설정 DB `language_pack`, D-76 작업 C). 원문 묶음 길([`ConfigSet::from_sources`])은
    /// 늘 비어 있다. 고르기·검증은 이것과 내장 팩을 함께 본다([`packs::find`]).
    pub language_packs: Vec<packs::LanguagePack>,
}

/// 파일 간 검증이 진단 위치를 찾을 때 쓰는 파일별 문맥.
pub(crate) struct Contexts {
    pub config: FileContext,
    pub profiles: FileContext,
    pub examples: FileContext,
}

impl ConfigSet {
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
            validate::config(&file.value, platform, &file.context, &mut diagnostics);
        }
        if let Some(file) = &profiles {
            validate::profiles(&file.value, platform, &file.context, &mut diagnostics);
        }
        if let Some(file) = &mut dictionary {
            validate::dictionary(&mut file.value, &[], &file.context, &mut diagnostics);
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
            language_packs: Vec::new(),
        };
        validate::cross(&set, platform, &contexts, &mut diagnostics);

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

/// 한 발화의 받아쓰기 언어: 언어 층과 그 위에 얹은 실행 중 사전(D-76).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedLanguage {
    pub layer: LanguageLayer,
    /// 사용자 사전 + 팩 사전([`packs::merge_dictionary`]). 치환·STT 용어·정리 프롬프트 용어 목록에 쓴다.
    pub dictionary: Dictionary,
}

impl ConfigSet {
    /// 그 프로필(없으면 사전 몫)이 고른 주 언어 팩 `id` 와 혼용 언어. 프로필 `language` 의 칸이 사전 몫의 것을 덮어쓴다.
    pub fn language_choice<'a>(&'a self, profile: Option<&'a Profile>) -> (&'a str, &'a [String]) {
        let global = &self.dictionary.language;
        let language = profile.map(|p| &p.language);
        let primary = language
            .and_then(|l| l.primary.as_deref())
            .unwrap_or(&global.primary);
        let mixed = language
            .and_then(|l| l.mixed.as_deref())
            .unwrap_or(&global.mixed);
        (primary, mixed)
    }

    /// 그 프로필이 쓰는 언어 층과 실행 중 사전. 고른 팩·혼용 언어는 검증(`language_problems`)이 봤으므로 맞지 않는 일이
    /// 없다 — 검증을 거치지 않고 만든 값(시험이 손으로 만든 `ConfigSet`)이면 내장 기본값 `ko` + `[en]` 을 쓴다.
    pub fn resolve_language(&self, profile: Option<&Profile>) -> ResolvedLanguage {
        let (primary, mixed) = self.language_choice(profile);
        let layer = packs::find(&self.language_packs, primary)
            .and_then(|(pack, source)| {
                let mut layer = pack.layer(mixed).ok()?;
                layer.source = source;
                Some(layer)
            })
            .unwrap_or_else(|| {
                debug_assert!(
                    false,
                    "the language choice was validated: {primary} {mixed:?}"
                );
                packs::default_layer().clone()
            });
        let dictionary = packs::merge_dictionary(&self.dictionary, &layer);
        ResolvedLanguage { layer, dictionary }
    }

    /// STT 요청의 언어: 프로필 `stt.language`, 없으면 기기 `stt.language`, 그것도 생략이면 그 발화의 주 언어 팩
    /// `stt.language`(D-76). `None` 은 자동 감지다.
    pub fn stt_language(&self, profile: Option<&Profile>, layer: &LanguageLayer) -> Option<String> {
        match profile.and_then(|p| p.stt.language.as_ref()) {
            Some(language) => language.clone(),
            None => match &self.config.stt.language {
                Some(language) => language.clone(),
                None => Some(layer.stt_language.clone()),
            },
        }
    }

    /// 기기 설정이나 어느 프로필(꺼진 프로필 포함)의 STT 방식이 원격을 쓰는가(D-55). 쓰지 않으면 `stt.remote`는
    /// 남아 있어도 쓰지 않는다(키를 읽지 않는다).
    pub fn stt_remote_in_use(&self) -> bool {
        self.config.stt.mode.uses_remote()
            || self
                .profiles
                .profiles
                .iter()
                .any(|p| p.stt.mode.is_some_and(|m| m.uses_remote()))
    }

    /// 원격을 쓰는 경로(기기 설정과 프로필마다, 꺼진 프로필 포함)가 가리키는 원격 STT 제공자 ID(D-55·D-73). 원격 ID 는
    /// 프로필 `stt.remote`, 없으면 기기 `stt.remote` 다. 구성을 만들 때 이것들만 미리 만들고 키를 읽는다 — 원격을 쓰지
    /// 않는 프로필의 `stt.remote` 나 쓰는 경로가 없는 기기 `stt.remote` 는 키를 읽지 않는다.
    pub fn stt_remotes_in_use(&self) -> BTreeSet<String> {
        let stt = &self.config.stt;
        let device = stt
            .mode
            .uses_remote()
            .then_some(stt.remote.as_deref())
            .flatten();
        let profiles = self.profiles.profiles.iter().filter_map(|p| {
            p.stt
                .mode
                .unwrap_or(stt.mode)
                .uses_remote()
                .then(|| p.stt.remote.as_deref().or(stt.remote.as_deref()))
                .flatten()
        });
        device
            .into_iter()
            .chain(profiles)
            .map(str::to_owned)
            .collect()
    }

    /// 실제로 등록할 단축키 전부: 전역 단축키, 그다음 켜진 프로필의 전용 단축키(목록 순서).
    ///
    /// 프로필 전용 단축키는 config.yaml의 `hotkeys.profiles.<id>`가 있으면 그것을 쓴다
    /// (`null`이면 이 기기에서 없음). 같은 `id`가 두 번 나오면 앞의 프로필만 본다 —
    /// `ProfilesFile::get`과 같은 규칙이다.
    ///
    /// 다른 단축키와 겹쳐서 진 것([`yielded_hotkeys`](Self::yielded_hotkeys))은 들어 있지 않다.
    pub fn hotkeys(&self) -> Vec<RegisteredHotkey> {
        split_yielded(self.bound_hotkeys()).0
    }

    /// 다른 단축키나 선택 텍스트 빼기의 고정 키와 겹쳐 등록하지 않는 `preview_once`·`finish_recording`.
    pub fn yielded_hotkeys(&self) -> Vec<YieldedHotkey> {
        split_yielded(self.bound_hotkeys()).1
    }

    /// 미리보기 패널이 처리할 단축키(D-92)와, 다른 단축키와 겹쳐 쓰지 않는 것. 전역으로 등록하지 않으므로
    /// [`hotkeys`](Self::hotkeys)에는 들어 있지 않다.
    pub fn panel_hotkeys(&self) -> PanelHotkeys {
        split_panel(self.config.hotkeys.panel(), &self.hotkeys())
    }

    /// 키가 있는 단축키 전부. 겹쳐서 진 것도 들어 있다.
    fn bound_hotkeys(&self) -> Vec<RegisteredHotkey> {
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
                    kind: DiagnosticKind::General,
                    file: path,
                    location: None,
                    path: KeyPath::root(),
                    message: "파일이 없어 기본값을 사용합니다".to_owned(),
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
    ($(#[$doc:meta])* $name:ident, $ty:ty, $kind:expr, $validate:expr) => {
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
    /// `config.yaml` 하나만 읽고 그 파일 안에서 검증한다. 규칙은 빌드 대상 OS(`Platform::current`)의 것이다.
    parse_config, Config, FileKind::Config,
    |c: &mut Config, context, out| validate::config(c, Platform::current(), context, out)
);
parse_one!(
    /// `profiles.yaml` 하나만 읽고 그 파일 안에서 검증한다(제공자·스타일 참조는 보지 않는다). 규칙은 빌드 대상 OS
    /// (`Platform::current`)의 것이다.
    parse_profiles, ProfilesFile, FileKind::Profiles,
    |p: &mut ProfilesFile, context, out| validate::profiles(p, Platform::current(), context, out)
);
parse_one!(
    /// `dictionary.yaml` 하나만 읽고 검증한다.
    parse_dictionary, Dictionary, FileKind::Dictionary,
    |d: &mut Dictionary, context, out| validate::dictionary(d, &[], context, out)
);
parse_one!(
    /// `prompts/styles.yaml` 하나만 읽고 검증한다.
    parse_styles, StylesFile, FileKind::Styles, validate::styles
);
parse_one!(
    /// `prompts/examples.yaml` 하나만 읽고 검증한다.
    parse_examples, ExamplesFile, FileKind::Examples, validate::examples
);
