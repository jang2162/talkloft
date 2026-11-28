//! 설정 DB의 값: 몫별로 사용자가 정한 키만 담은 트리와 그 변환.
//!
//! 원본은 docs/guides/design/config.md 「불러오기, 검증, 변경 반영」·「YAML 가져오기·내보내기」·「기본 설정」과
//! docs/guides/design/storage.md 「설정 DB」. 행 읽기·쓰기와 트랜잭션은 store 몫이고, 여기는 값의 모양과 변환까지만
//! 둔다. 저장 층이 주고받기 쉽도록 본문은 `serde_json` 값, 항목은 저장 순서대로 둔다.
//!
//! - [`Settings::to_config_set`]: 저장된 값에 앱 내장 기본값을 채워 YAML과 같은 타입·같은 검증으로 읽는다.
//! - [`import`]: YAML 몫 파일을 값으로 바꾸고 미리보기를 만든다(쓰기는 쓰기 경로가 한다).
//! - [`export`]: 저장된 값만 YAML로 쓴다. [`snapshot`]은 평가용으로 기본값까지 채워 쓴다.
//! - [`initial_settings`]: 새 설정 DB의 처음 값. [`phase1_language`]: 1·2판 DB 를 3판으로 올린 뒤 적는 언어 문서.
//! - [`Change`]: 쓰기 경로가 트랜잭션 안에서 다시 읽은 값에 얹는 바꿀 것.

mod edit;
mod emit;
mod export;
mod fill;
mod import;
mod initial;
mod preview;
mod upgrade;

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::packs::LanguagePack;
use crate::redact::{RedactedMap, RedactedOption};
use crate::version::FileKind;

pub use edit::{Change, EditError, PackItemKind, SttModel};
pub use emit::to_yaml;
pub use export::{ExportFile, ExportOptions, export, snapshot};
pub use import::{ImportFile, ImportMode, ImportOptions, Imported, import, read_import_files};
pub use initial::initial_settings;
pub use preview::{Changes, PartPreview, Preview, preview};
pub use upgrade::{PHASE1_REPLACEMENTS, PHASE1_VOCABULARY, phase1_language};

/// 문서 몫의 본문, 항목의 본문. 키 → 값 맵이다.
pub type Document = Map<String, Value>;

/// 가져오기·내보내기의 단위. 몫 하나가 파일 하나다(config.md 「YAML 가져오기·내보내기」).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Config,
    Profiles,
    Dictionary,
    PromptRules,
    PromptStyles,
    PromptExamples,
    /// 파일로 가져온 언어 팩(D-76, 설정 DB `language_pack` 표). YAML 몫 파일이 아니라 [`Part::ALL`] 에 없다 — 가져오기·
    /// 내보내기·동기화하지 않고, 변경 기록과 되돌리기의 몫 이름으로만 쓴다(`talkloft packs import·remove`).
    LanguagePacks,
}

impl Part {
    /// YAML 몫 파일 여섯. 가져온 언어 팩([`Part::LanguagePacks`])은 파일 몫이 아니라 넣지 않는다.
    pub const ALL: [Self; 6] = [
        Self::Config,
        Self::Profiles,
        Self::Dictionary,
        Self::PromptRules,
        Self::PromptStyles,
        Self::PromptExamples,
    ];

    /// 몫 이름. 설정 DB 값의 진단에서 파일 자리에 쓰고, 변경 기록의 바뀐 몫 이름으로 쓴다.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Config => "config",
            Self::Profiles => "profiles",
            Self::Dictionary => "dictionary",
            Self::PromptRules => "prompt_rules",
            Self::PromptStyles => "prompt_styles",
            Self::PromptExamples => "prompt_examples",
            Self::LanguagePacks => "language_packs",
        }
    }

    /// 내보내는 폴더 기준 상대 경로. 가져온 언어 팩은 파일 몫이 아니라 몫 이름을 돌려준다(쓰이지 않는다).
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Config => "config.yaml",
            Self::Profiles => "profiles.yaml",
            Self::Dictionary => "dictionary.yaml",
            Self::PromptRules => "prompts/rules.md",
            Self::PromptStyles => "prompts/styles.yaml",
            Self::PromptExamples => "prompts/examples.yaml",
            Self::LanguagePacks => "language_packs",
        }
    }

    /// 파일 이름으로 몫을 안다. `prompts/` 아래 파일은 이름만 써도 된다(`styles.yaml`).
    pub fn from_file_name(name: &str) -> Option<Self> {
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        Self::ALL
            .into_iter()
            .find(|part| part.file_name().rsplit('/').next() == Some(base))
    }

    /// 합치기를 쓸 수 있는 몫: 프로필과 사전.
    pub const fn can_merge(self) -> bool {
        matches!(self, Self::Profiles | Self::Dictionary)
    }

    pub(crate) const fn file_kind(self) -> Option<FileKind> {
        match self {
            Self::Config => Some(FileKind::Config),
            Self::Profiles => Some(FileKind::Profiles),
            Self::Dictionary => Some(FileKind::Dictionary),
            Self::PromptRules | Self::LanguagePacks => None,
            Self::PromptStyles => Some(FileKind::Styles),
            Self::PromptExamples => Some(FileKind::Examples),
        }
    }
}

/// 항목 몫의 항목 하나. `key`는 D-09의 자연 키(프로필 `id`, 치환 `match`)이고 `body`에는 그 키가 없다.
///
/// 이 모듈의 값 타입은 `Debug`를 손으로 쓴다: 본문의 문자열(지시문, 창 제목 정규식, 프롬프트)은 `<redacted len=N>`이고
/// 몫 이름·자연 키·키 이름·수는 보인다(`src/redact.rs` 머리의 관례, 구현 안내 규칙 3).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub key: String,
    pub body: Document,
}

/// 프로필 몫: 목록 밖 키(`default`)의 문서와 프로필 항목.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfilesValue {
    pub document: Document,
    pub items: Vec<Entry>,
}

/// 사전 몫: 받아쓰기 언어 고르기의 문서(`language`, D-76), 용어(자연 키뿐이라 본문이 없다)와 치환 규칙.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DictionaryValue {
    /// 문서 행 `language`(`dictionary.yaml` 의 `language:` 맵). 비면 행이 없고 내장 기본값(`ko` + `[en]`)을 쓴다.
    #[serde(default, skip_serializing_if = "Document::is_empty")]
    pub language: Document,
    pub vocabulary: Vec<String>,
    pub replacements: Vec<Entry>,
}

/// 설정 DB에 저장된 값 전부. 사용자가 정한 키만 있다. 문서 몫의 행이 없으면 빈 문서다.
///
/// 문서 몫에는 `version`을 두지 않는다. 값의 판은 설정 DB의 스키마 판이 정한다.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub config: Document,
    pub profiles: ProfilesValue,
    pub dictionary: DictionaryValue,
    /// `prompts/rules.md` 본문. 없으면 파일이 없는 것과 같다.
    pub prompt_rules: Option<String>,
    pub prompt_styles: Document,
    pub prompt_examples: Document,
    /// 파일로 가져온 언어 팩(`language_pack` 표, D-76). `id` 순. 내장 팩과 `id` 가 같으면 이 기기에서 내장 팩 대신 쓴다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub language_packs: Vec<LanguagePack>,
}

/// 몫 하나의 값. 변경 기록이 바꾸기 전 값을 담고 되돌리기가 그것으로 바꾼다.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "part", content = "value", rename_all = "snake_case")]
pub enum PartValue {
    Config(Document),
    Profiles(ProfilesValue),
    Dictionary(DictionaryValue),
    PromptRules(Option<String>),
    PromptStyles(Document),
    PromptExamples(Document),
    LanguagePacks(Vec<LanguagePack>),
}

impl PartValue {
    pub fn part(&self) -> Part {
        match self {
            Self::Config(_) => Part::Config,
            Self::Profiles(_) => Part::Profiles,
            Self::Dictionary(_) => Part::Dictionary,
            Self::PromptRules(_) => Part::PromptRules,
            Self::PromptStyles(_) => Part::PromptStyles,
            Self::PromptExamples(_) => Part::PromptExamples,
            Self::LanguagePacks(_) => Part::LanguagePacks,
        }
    }
}

impl Settings {
    pub fn part(&self, part: Part) -> PartValue {
        match part {
            Part::Config => PartValue::Config(self.config.clone()),
            Part::Profiles => PartValue::Profiles(self.profiles.clone()),
            Part::Dictionary => PartValue::Dictionary(self.dictionary.clone()),
            Part::PromptRules => PartValue::PromptRules(self.prompt_rules.clone()),
            Part::PromptStyles => PartValue::PromptStyles(self.prompt_styles.clone()),
            Part::PromptExamples => PartValue::PromptExamples(self.prompt_examples.clone()),
            Part::LanguagePacks => PartValue::LanguagePacks(self.language_packs.clone()),
        }
    }

    /// 몫 하나를 통째로 바꾼다.
    pub fn set_part(&mut self, value: PartValue) {
        match value {
            PartValue::Config(value) => self.config = value,
            PartValue::Profiles(value) => self.profiles = value,
            PartValue::Dictionary(value) => self.dictionary = value,
            PartValue::PromptRules(value) => self.prompt_rules = value,
            PartValue::PromptStyles(value) => self.prompt_styles = value,
            PartValue::PromptExamples(value) => self.prompt_examples = value,
            PartValue::LanguagePacks(value) => self.language_packs = value,
        }
    }
}

impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { key, body } = self;
        f.debug_struct("Entry")
            .field("key", key)
            .field("body", &RedactedMap(body))
            .finish()
    }
}

impl fmt::Debug for ProfilesValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { document, items } = self;
        f.debug_struct("ProfilesValue")
            .field("document", &RedactedMap(document))
            .field("items", items)
            .finish()
    }
}

impl fmt::Debug for DictionaryValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            language,
            vocabulary,
            replacements,
        } = self;
        // 용어는 자연 키다(`Dictionary`의 `Debug`도 그대로 보인다). 언어 문서는 키 이름만 보인다(`hide` 에 용어가 있다).
        f.debug_struct("DictionaryValue")
            .field("language", &RedactedMap(language))
            .field("vocabulary", vocabulary)
            .field("replacements", replacements)
            .finish()
    }
}

impl fmt::Debug for Settings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            config,
            profiles,
            dictionary,
            prompt_rules,
            prompt_styles,
            prompt_examples,
            language_packs,
        } = self;
        f.debug_struct("Settings")
            .field("config", &RedactedMap(config))
            .field("profiles", profiles)
            .field("dictionary", dictionary)
            .field("prompt_rules", &RedactedOption(prompt_rules.as_deref()))
            .field("prompt_styles", &RedactedMap(prompt_styles))
            .field("prompt_examples", &RedactedMap(prompt_examples))
            .field("language_packs", &PackIds(language_packs))
            .finish()
    }
}

impl fmt::Debug for PartValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut tuple = f.debug_tuple(match self.part() {
            Part::Config => "Config",
            Part::Profiles => "Profiles",
            Part::Dictionary => "Dictionary",
            Part::PromptRules => "PromptRules",
            Part::PromptStyles => "PromptStyles",
            Part::PromptExamples => "PromptExamples",
            Part::LanguagePacks => "LanguagePacks",
        });
        match self {
            Self::Config(document)
            | Self::PromptStyles(document)
            | Self::PromptExamples(document) => tuple.field(&RedactedMap(document)),
            Self::Profiles(value) => tuple.field(value),
            Self::Dictionary(value) => tuple.field(value),
            Self::PromptRules(rules) => tuple.field(&RedactedOption(rules.as_deref())),
            Self::LanguagePacks(packs) => tuple.field(&PackIds(packs)),
        };
        tuple.finish()
    }
}

/// 가져온 팩은 `id`·`revision` 만 보인다. 본문(프롬프트 규칙 줄·예시)은 가린다(구현 안내 규칙 3).
struct PackIds<'a>(&'a [LanguagePack]);

impl fmt::Debug for PackIds<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|p| format!("{}@{}", p.id, p.revision)))
            .finish()
    }
}
