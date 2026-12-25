//! 받아쓰기 언어 팩(D-76). 형식과 규칙의 원본은 docs/guides/design/language-packs.md.
//!
//! - [`parse_pack`]: `pack.yaml` 한 파일을 읽고 검증한다(모르는 키·빈 줄·팩 안 중복 키·한도·정규식은 모두 오류).
//! - [`bundled`]: 앱에 내장한 팩(저장소 `packs/<id>/pack.yaml` 을 빌드가 넣은 것).
//! - [`LanguagePack::layer`]: 주 언어 팩 하나와 고른 혼용 칸으로 그 발화의 언어 층을 만든다.
//! - [`default_layer`]: 사용자가 고르는 설정이 생기기 전(작업 B)까지 늘 쓰는 `ko` + `[en]`.
//!
//! - [`import`]: 파일로 가져오는 팩의 미리보기와 설정 DB 본문 다시 읽기(작업 C). [`view`]: 사전 화면 「팩에서」 묶음의 값.
//!
//! 이 모듈은 값만 만든다. 프롬프트 조립·치환·말투 분류는 talkloft-core 가 이 값으로 한다.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::de::{FileContext, decode};
use crate::diagnostic::{Diagnostic, DiagnosticKind, KeyPath, Severity};
use crate::dictionary::{Dictionary, Replacement};
use crate::yaml;

pub mod import;
pub mod view;

/// 이 앱이 읽는 팩 파일 형식의 판. 이보다 새 `format` 은 읽지 않는다 — 모르는 키가 프롬프트에 들어갈 내용일 수 있어,
/// 반쯤 읽은 팩으로 받아쓰지 않는다(설정 YAML 의 「아는 키만 읽는다」와 다르다).
pub const PACK_FORMAT: u32 = 1;

/// 한 발화에 고를 수 있는 혼용 언어 수의 상한(phase2 「주 언어 + 혼용 언어 1~2개」).
pub const MAX_MIXED: usize = 2;

/// 사용자가 고르는 설정이 생기기 전까지(작업 B) 늘 쓰는 주 언어 팩과 혼용 언어. 새 설치의 기본값도 같다(D-76
/// 「사용자 결정」).
pub const DEFAULT_PRIMARY: &str = "ko";
pub const DEFAULT_MIXED: [&str; 1] = ["en"];

/// 팩 크기 한도. 팩 전체(바탕 칸 + 모든 혼용 칸)의 합으로 잰다 — 어느 혼용 조합을 골라도 한도 안에 든다.
pub mod limits {
    /// 용어. STT 요청과 정리 프롬프트에 매번 실려 작게 둔다.
    pub const VOCABULARY: usize = 100;
    /// 치환 규칙. 요청에 실리지 않는다.
    pub const REPLACEMENTS: usize = 2_000;
    /// 프롬프트 규칙 줄(`prompt.rules`). 스타일 뒤 줄(`prompt.style_rules`)은 스타일마다 따로 센다.
    pub const RULES: usize = 12;
    /// 규칙 줄 하나의 글자(char) 수.
    pub const RULE_CHARS: usize = 400;
    /// 고정 예시(`prompt.examples.common`).
    pub const COMMON_EXAMPLES: usize = 6;
    /// 스타일 예시, 스타일마다.
    pub const STYLE_EXAMPLES: usize = 3;
    /// 용어 하나의 글자(char) 수. 용어는 매 STT 요청(문맥)과 정리 프롬프트의 용어 목록에 실리므로 개발 용어 하나에 넉넉한
    /// 길이로 묶는다 — 한도 100개를 다 채워도 6,400자다.
    pub const TERM_CHARS: usize = 64;
    /// 치환 규칙의 `match`·`to` 하나의 글자 수. 요청에 실리지 않지만 치환기가 매 발화 돌린다(정규식 포함).
    pub const REPLACEMENT_CHARS: usize = 200;
    /// 예시 `input`·`output`, 치환 시험 `input`·`expect` 하나의 글자 수. 예시는 정리 프롬프트에 매번 실린다.
    pub const EXAMPLE_CHARS: usize = 1_000;
    /// 가져오는 팩 파일의 바이트 수. 위 한도를 모두 채운 팩(치환 2,000개)도 들어가는 크기이고, 읽기 전에 본다(CLI 는 파일을
    /// 열기 전 메타데이터로). 설정 DB 에 둔 본문은 칸마다의 한도로 묶이므로 다시 읽을 때 이 한도는 보지 않는다.
    pub const FILE_BYTES: u64 = 1024 * 1024;
}

/// 팩 한 파일(`pack.yaml`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LanguagePack {
    /// 팩 파일 형식의 판. 지금은 1.
    pub format: u32,
    /// BCP 47 언어 코드(`ko`, `en`, `ja` …).
    pub id: String,
    /// 내용의 판. 1부터, 내용이 바뀌는 병합마다 1씩 올린다.
    pub revision: u32,
    pub name: PackName,
    pub status: PackStatus,
    /// SPDX 식별자. 저장소 안의 팩은 `MIT`.
    pub license: String,
    pub authors: Vec<String>,
    /// 판마다 한 줄. 지금 `revision` 의 줄이 있어야 한다.
    pub changelog: Vec<ChangelogEntry>,
    pub stt: PackStt,
    pub text: PackText,
    #[serde(default)]
    pub prompt: PackPrompt,
    #[serde(default)]
    pub dictionary: PackDictionary,
    /// 혼용 언어 칸. 키는 섞어 쓰는 언어의 코드, 그 짝(이 언어 화자가 섞는 그 언어)에서만 맞는 것을 담는다.
    #[serde(default)]
    pub mixed: BTreeMap<String, MixedSection>,
    #[serde(default)]
    pub tests: PackTests,
}

/// 표시 이름. 화면 언어(D-70)로 `ko`·`en` 중 하나를 고른다.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackName {
    pub ko: String,
    pub en: String,
    /// 그 언어로 쓴 그 언어의 이름.
    pub native: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PackStatus {
    Stable,
    Experimental,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangelogEntry {
    pub revision: u32,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackStt {
    /// STT 요청의 `language` 값. 사용자의 `stt.language` 가 있으면 그것이 이긴다(작업 B).
    pub language: String,
    /// 모델 카탈로그 ID. 안내로만 보인다.
    #[serde(default)]
    pub recommended_models: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackText {
    pub suffixes: SuffixMethod,
    pub formality: FormalityMethod,
}

/// 사전 치환이 뒤에 붙는 꼴을 허용하는 내장 방식. 판정은 talkloft-core `replace` 가 한다 — 팩은 이름만 고른다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SuffixMethod {
    /// 한국어 조사·복수 접미사 `들`·`하다` 활용형. 규칙마다 `particles: false` 로 끌 수 있다.
    KoParticles,
    /// 붙는 꼴을 허용하지 않는다. 뒤가 늘 단어 경계여야 한다(규칙의 `particles` 를 보지 않는다).
    None,
}

impl SuffixMethod {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::KoParticles => "ko_particles",
            Self::None => "none",
        }
    }
}

/// 말투 등급 분류의 내장 방식. 분류는 talkloft-core `tone` 이 한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FormalityMethod {
    /// 한국어 합쇼체·해요체·해체.
    KoSpeechLevels,
    /// 말투 등급이 없다. 모든 문장이 판단 불가이고 말투 변화를 보지 않는다.
    None,
}

impl FormalityMethod {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::KoSpeechLevels => "ko_speech_levels",
            Self::None => "none",
        }
    }
}

/// 프롬프트 언어 층. 지시문은 영어, 예시는 그 언어로 쓴다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackPrompt {
    /// 기본 템플릿 `<RULES>` 의 언어 자리(첫 줄 뒤, 답변 금지 줄 앞)에 들어갈 줄.
    #[serde(default)]
    pub rules: Vec<String>,
    /// 내장 스타일 규칙 뒤에 붙는 줄.
    #[serde(default)]
    pub style_rules: StyleRules,
    #[serde(default)]
    pub examples: PackExamples,
}

/// 내장 스타일마다의 줄. 키는 내장 스타일 이름(`crate::prompts::BUILTIN_STYLES`)뿐이다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StyleRules {
    #[serde(default)]
    pub minimal: Vec<String>,
    #[serde(default)]
    pub casual: Vec<String>,
    #[serde(default)]
    pub polished: Vec<String>,
}

impl StyleRules {
    /// 내장 스타일 이름의 줄. 모르는 이름이면 빈 목록.
    pub fn get(&self, style: &str) -> &[String] {
        match style {
            "minimal" => &self.minimal,
            "casual" => &self.casual,
            "polished" => &self.polished,
            _ => &[],
        }
    }

    fn entries(&self) -> [(&'static str, &Vec<String>); 3] {
        [
            ("minimal", &self.minimal),
            ("casual", &self.casual),
            ("polished", &self.polished),
        ]
    }

    fn extend(&mut self, other: &Self) {
        self.minimal.extend(other.minimal.iter().cloned());
        self.casual.extend(other.casual.iter().cloned());
        self.polished.extend(other.polished.iter().cloned());
    }
}

/// 고정 예시(`common`, 모든 스타일)와 내장 스타일마다의 스타일 예시.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackExamples {
    #[serde(default)]
    pub common: Vec<PackExample>,
    #[serde(default)]
    pub minimal: Vec<PackExample>,
    #[serde(default)]
    pub casual: Vec<PackExample>,
    #[serde(default)]
    pub polished: Vec<PackExample>,
}

impl PackExamples {
    /// 내장 스타일 이름의 스타일 예시. 모르는 이름이면 빈 목록.
    pub fn style(&self, style: &str) -> &[PackExample] {
        match style {
            "minimal" => &self.minimal,
            "casual" => &self.casual,
            "polished" => &self.polished,
            _ => &[],
        }
    }

    fn styles(&self) -> [(&'static str, &Vec<PackExample>); 3] {
        [
            ("minimal", &self.minimal),
            ("casual", &self.casual),
            ("polished", &self.polished),
        ]
    }

    fn extend(&mut self, other: &Self) {
        self.common.extend(other.common.iter().cloned());
        self.minimal.extend(other.minimal.iter().cloned());
        self.casual.extend(other.casual.iter().cloned());
        self.polished.extend(other.polished.iter().cloned());
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackExample {
    pub input: String,
    pub output: String,
}

/// `dictionary.yaml` 과 같은 항목 꼴.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackDictionary {
    #[serde(default)]
    pub vocabulary: Vec<String>,
    #[serde(default)]
    pub replacements: Vec<Replacement>,
}

/// 혼용 언어 칸. 바탕 칸의 사전·프롬프트와 같은 꼴이다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MixedSection {
    #[serde(default)]
    pub prompt: PackPrompt,
    #[serde(default)]
    pub dictionary: PackDictionary,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackTests {
    /// 입력 → 치환 뒤 기대 글. LLM 없이 core 치환기로 돈다.
    #[serde(default)]
    pub replacements: Vec<ReplacementTest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReplacementTest {
    /// 이 시험에서 고른 혼용 언어. 생략하면 바탕 칸만.
    #[serde(default)]
    pub mixed: Vec<String>,
    pub input: String,
    pub expect: String,
}

/// 주 언어 팩 하나와 고른 혼용 칸을 겹친 한 발화의 언어 층. 겹치는 순서는 바탕 칸 → 혼용 칸(고른 순서)이고, 사전만
/// 혼용 칸이 앞선다(아래 [`LanguageLayer::dictionary`]).
///
/// 통합 처리의 설정 묶음(`bundle::Bundle::language`)에 그대로 실린다. 릴레이에 없는 팩(가져온 팩)도 같은 층으로 정리하게
/// 하려는 것이다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguageLayer {
    pub pack_id: String,
    pub revision: u32,
    /// 팩이 어디서 왔는가. 트레이스에 남는다(D-76 「팩 갱신 때 사용자가 고친 것 지키기」).
    pub source: PackSource,
    /// 고른 혼용 언어, 고른 순서.
    pub mixed: Vec<String>,
    pub stt_language: String,
    pub suffixes: SuffixMethod,
    pub formality: FormalityMethod,
    /// `<RULES>` 의 언어 자리에 들어갈 줄: 바탕 칸 → 혼용 칸.
    pub rules: Vec<String>,
    pub style_rules: StyleRules,
    pub examples: PackExamples,
    /// 팩의 사전: 혼용 칸(고른 순서) → 바탕 칸. D-76 「팩 항목과 사용자 항목 합치기」의 순서다. 사용자 사전과는
    /// [`merge_dictionary`] 가 합친다.
    pub dictionary: Dictionary,
}

/// 팩의 출처. 트레이스의 `language_pack.source` 값이다. JSON 꼴은 [`PackSource::as_str`] 와 같다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackSource {
    /// 앱 내장(저장소 `packs/`).
    Bundled,
    /// 파일로 가져온 팩(D-76 작업 C).
    Imported,
    /// 가져오지 않고 그 실행에만 쓴 팩 파일(`talkloft prompt show --pack`, `talkloft eval --pack`). 앱의 받아쓰기에는 없다.
    File,
}

impl PackSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bundled => "bundled",
            Self::Imported => "imported",
            Self::File => "file",
        }
    }
}

/// 실행 중 쓰는 사전: 사용자 사전 위에 팩 사전을 얹는다(D-76 「팩 항목과 사용자 항목 합치기」). 설정 DB 에 쓰지 않는다.
///
/// - 같은 자연 키(용어 문자열, 치환 `match`)는 사용자 > 혼용 칸(고른 순서) > 팩 바탕 칸 순서로 앞의 것 하나만 쓴다.
///   팩 안의 순서는 `layer.dictionary` 가 이미 혼용 칸 → 바탕 칸이다.
/// - 용어 순서는 사용자 → 팩. 치환은 치환기가 긴 `match` 먼저로 다시 줄 세우고, 길이가 같으면 이 순서를 지킨다.
/// - `user.language.pack_dictionary` 가 거짓이면 팩 항목을 하나도 얹지 않고, `hide` 의 키는 팩 항목에서만 뺀다(사용자
///   항목은 `hide` 와 무관하다).
/// - 돌려준 사전의 `language` 는 사용자 사전의 것 그대로다.
pub fn merge_dictionary(user: &Dictionary, layer: &LanguageLayer) -> Dictionary {
    let mut merged = user.clone();
    let language = &user.language;
    if !language.pack_dictionary {
        return merged;
    }
    let mut terms: HashSet<String> = merged.vocabulary.iter().cloned().collect();
    for term in &layer.dictionary.vocabulary {
        if !language.hide.vocabulary.contains(term) && terms.insert(term.clone()) {
            merged.vocabulary.push(term.clone());
        }
    }
    let mut matches: HashSet<String> = merged
        .replacements
        .iter()
        .map(|r| r.pattern.clone())
        .collect();
    for rule in &layer.dictionary.replacements {
        if !language.hide.replacements.contains(&rule.pattern)
            && matches.insert(rule.pattern.clone())
        {
            merged.replacements.push(rule.clone());
        }
    }
    merged
}

/// 혼용 언어를 고른 값이 그 팩에 맞지 않는다.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LayerError {
    #[error("언어 팩 `{pack}`에 혼용 언어 칸 `{mixed}`가 없습니다")]
    UnknownMixed { pack: String, mixed: String },
    #[error("혼용 언어 `{0}`를 두 번 선택했습니다")]
    DuplicateMixed(String),
    #[error("혼용 언어는 {MAX_MIXED}개까지입니다")]
    TooManyMixed,
}

impl LanguagePack {
    /// 바탕 칸과 고른 혼용 칸으로 언어 층을 만든다. 출처는 [`PackSource::Bundled`] 로 두므로 가져온 팩은 부르는 쪽이
    /// `source` 를 바꾼다.
    pub fn layer<S: AsRef<str>>(&self, mixed: &[S]) -> Result<LanguageLayer, LayerError> {
        if mixed.len() > MAX_MIXED {
            return Err(LayerError::TooManyMixed);
        }
        let mut sections = Vec::with_capacity(mixed.len());
        let mut chosen: Vec<String> = Vec::with_capacity(mixed.len());
        for code in mixed {
            let code = code.as_ref();
            if chosen.iter().any(|c| c == code) {
                return Err(LayerError::DuplicateMixed(code.to_owned()));
            }
            let section = self
                .mixed
                .get(code)
                .ok_or_else(|| LayerError::UnknownMixed {
                    pack: self.id.clone(),
                    mixed: code.to_owned(),
                })?;
            sections.push(section);
            chosen.push(code.to_owned());
        }

        let mut rules = self.prompt.rules.clone();
        let mut style_rules = self.prompt.style_rules.clone();
        let mut examples = self.prompt.examples.clone();
        let mut dictionary = Dictionary::default();
        for section in &sections {
            rules.extend(section.prompt.rules.iter().cloned());
            style_rules.extend(&section.prompt.style_rules);
            examples.extend(&section.prompt.examples);
            dictionary
                .vocabulary
                .extend(section.dictionary.vocabulary.iter().cloned());
            dictionary
                .replacements
                .extend(section.dictionary.replacements.iter().cloned());
        }
        dictionary
            .vocabulary
            .extend(self.dictionary.vocabulary.iter().cloned());
        dictionary
            .replacements
            .extend(self.dictionary.replacements.iter().cloned());

        Ok(LanguageLayer {
            pack_id: self.id.clone(),
            revision: self.revision,
            source: PackSource::Bundled,
            mixed: chosen,
            stt_language: self.stt.language.clone(),
            suffixes: self.text.suffixes,
            formality: self.text.formality,
            rules,
            style_rules,
            examples,
            dictionary,
        })
    }
}

/// 저장소 `packs/<id>/pack.yaml`. 빌드가 실행 파일에 넣는다(정본은 저장소 맨 위 `packs/`, D-76 「검토한 대안」).
/// `id` 순이다(화면·`packs list` 가 이 순서를 그대로 쓴다).
const BUNDLED_SOURCES: [(&str, &str); 2] = [
    ("en", include_str!("../../../packs/en/pack.yaml")),
    ("ko", include_str!("../../../packs/ko/pack.yaml")),
];

static BUNDLED: LazyLock<Vec<LanguagePack>> = LazyLock::new(|| {
    BUNDLED_SOURCES
        .iter()
        .map(|(id, text)| {
            let path = format!("packs/{id}/pack.yaml");
            match parse_pack(Path::new(&path), text) {
                Ok(pack) => pack,
                // 내장 팩은 시험(`tests/packs.rs`)이 늘 읽어 보므로 여기서 실패하면 빌드가 잘못된 것이다.
                Err(errors) => panic!("bundled language pack {id} is invalid: {errors:?}"),
            }
        })
        .collect()
});

/// 내장 팩 전부.
pub fn bundled() -> &'static [LanguagePack] {
    &BUNDLED
}

/// 그 `id` 의 내장 팩.
pub fn bundled_pack(id: &str) -> Option<&'static LanguagePack> {
    bundled().iter().find(|p| p.id == id)
}

/// 내장 팩 원문(`packs/<id>/pack.yaml` 그대로).
pub fn bundled_text(id: &str) -> Option<&'static str> {
    BUNDLED_SOURCES
        .iter()
        .find(|(i, _)| *i == id)
        .map(|(_, t)| *t)
}

/// 이 기기에서 그 `id` 로 쓰는 팩과 출처. 가져온 팩(`imported`, 설정 DB `language_pack`)이 같은 `id` 의 내장 팩보다
/// 앞선다(D-76 「어디서 받는가」: 내장 팩과 `id` 가 같으면 이 기기에서 내장 팩 대신 쓴다).
pub fn find<'a>(imported: &'a [LanguagePack], id: &str) -> Option<(&'a LanguagePack, PackSource)> {
    imported
        .iter()
        .find(|p| p.id == id)
        .map(|p| (p, PackSource::Imported))
        .or_else(|| bundled_pack(id).map(|p| (p, PackSource::Bundled)))
}

/// 이 기기에서 고를 수 있는 팩 전부(`id` 순). 같은 `id` 는 가져온 팩 하나만 든다.
pub fn available(imported: &[LanguagePack]) -> Vec<(&LanguagePack, PackSource)> {
    let mut ids: Vec<&str> = bundled()
        .iter()
        .map(|p| p.id.as_str())
        .chain(imported.iter().map(|p| p.id.as_str()))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter()
        .filter_map(|id| find(imported, id))
        .collect()
}

static DEFAULT_LAYER: LazyLock<LanguageLayer> = LazyLock::new(|| {
    bundled_pack(DEFAULT_PRIMARY)
        .expect("bundled default pack")
        .layer(&DEFAULT_MIXED)
        .expect("default mixed languages exist in the default pack")
});

/// 내장 기본값 `ko` + `[en]` 의 언어 층.
pub fn default_layer() -> &'static LanguageLayer {
    &DEFAULT_LAYER
}

/// `packs/pack.schema.json` 에 쓰는 글: [`json_schema`] 를 들여 쓴 JSON 과 끝 줄바꿈(`talkloft packs schema`).
pub fn schema_text() -> String {
    format!(
        "{}\n",
        serde_json::to_string_pretty(&json_schema()).expect("schema is JSON")
    )
}

/// 팩 파일의 JSON Schema(Draft 2020-12). 저장소 `packs/pack.schema.json` 이 이것과 같아야 한다.
pub fn json_schema() -> Value {
    let mut value = schemars::schema_for!(LanguagePack).to_value();
    if let Value::Object(map) = &mut value {
        map.insert("title".into(), "talkloft language pack".into());
    }
    value
}

static LANGUAGE_CODE: LazyLock<Regex> = LazyLock::new(|| {
    // BCP 47 의 흔한 꼴: 언어(2~3자 소문자) + 선택 부분(문자·스크립트·지역 2~8자). 전체 문법은 보지 않는다.
    Regex::new(r"^[a-z]{2,3}(-[A-Za-z0-9]{2,8})*$").expect("valid regex")
});

/// `pack.yaml` 한 파일을 읽고 검증한다. 오류는 모아서 돌려준다.
pub fn parse_pack(path: &Path, text: &str) -> Result<LanguagePack, Vec<Diagnostic>> {
    let document = yaml::parse(text).map_err(|error| {
        vec![Diagnostic {
            severity: Severity::Error,
            kind: DiagnosticKind::General,
            file: path.to_path_buf(),
            location: error.location,
            path: error.path,
            message: error.message,
        }]
    })?;
    let context = FileContext {
        path: path.to_path_buf(),
        spans: document.spans,
    };
    let raw = document.value;
    check_format(&context, &raw)?;

    // 모르는 키는 설정 파일과 달리 오류다 — 팩은 여러 사람에게 가는 파일이다. `decode` 의 경고는 모르는 키뿐이라
    // (`dictionary.yaml` 항목 꼴처럼 `deny_unknown_fields` 가 없는 타입 안) 오류로 올리고 문구도 팩에 맞게 바꾼다.
    let mut warnings = Vec::new();
    let (pack, _) = decode::<LanguagePack>(&context, &raw, &mut warnings).map_err(|errors| {
        errors
            .into_iter()
            .map(|d| Diagnostic {
                severity: Severity::Error,
                message: pack_message(&d.message),
                ..d
            })
            .collect::<Vec<_>>()
    })?;
    let mut errors: Vec<Diagnostic> = warnings
        .into_iter()
        .map(|d| Diagnostic {
            severity: Severity::Error,
            message: UNKNOWN_KEY.to_owned(),
            ..d
        })
        .collect();
    validate(&context, &pack, &mut errors);
    if errors.is_empty() {
        Ok(pack)
    } else {
        Err(errors)
    }
}

/// 팩의 모르는 키 문구. 설정 파일의 「모르는 키다. 무시한다」와 달리 팩은 거부된다.
const UNKNOWN_KEY: &str = "알 수 없는 키입니다. 팩은 알 수 없는 키가 있으면 읽지 않습니다(반쯤 읽은 팩으로 받아쓰지 않습니다)";

/// 역직렬화 오류 문구를 팩에 맞게. serde 의 `unknown field `…`, expected one of …`(`deny_unknown_fields`)는
/// [`UNKNOWN_KEY`] 와 쓸 수 있는 키로 바꾸고, 나머지는 그대로 둔다.
fn pack_message(message: &str) -> String {
    if !message.starts_with("unknown field") {
        return message.to_owned();
    }
    match message.split_once("expected ") {
        Some((_, expected)) => format!("{UNKNOWN_KEY}. 쓸 수 있는 키: {expected}"),
        None => UNKNOWN_KEY.to_owned(),
    }
}

fn check_format(context: &FileContext, raw: &Value) -> Result<(), Vec<Diagnostic>> {
    let path = KeyPath::root().key("format");
    let message = match raw.get("format") {
        None => "`format`이 없습니다. 팩 파일 형식의 버전(현재 1)을 입력하세요".to_owned(),
        Some(value) => match value.as_u64() {
            Some(n) if n == u64::from(PACK_FORMAT) => return Ok(()),
            Some(n) if n > u64::from(PACK_FORMAT) => format!(
                "이 앱이 아는 팩 형식(format {PACK_FORMAT})보다 새 팩입니다. 반쯤 읽은 팩으로 받아쓰지 않도록 읽지 않습니다. 앱을 업데이트하세요"
            ),
            _ => format!("`format`은 {PACK_FORMAT}이어야 합니다"),
        },
    };
    Err(vec![context.at_value(Severity::Error, path, message)])
}

struct Checker<'a> {
    context: &'a FileContext,
    errors: &'a mut Vec<Diagnostic>,
}

impl Checker<'_> {
    fn error(&mut self, path: KeyPath, message: impl Into<String>) {
        self.errors
            .push(self.context.at_value(Severity::Error, path, message.into()));
    }

    fn key_error(&mut self, path: KeyPath, message: impl Into<String>) {
        self.errors
            .push(self.context.at_key(Severity::Error, path, message.into()));
    }

    fn not_blank(&mut self, path: KeyPath, text: &str) {
        if text.trim().is_empty() {
            self.error(path, "빈 값입니다");
        }
    }

    fn lines(&mut self, path: &KeyPath, lines: &[String]) {
        for (i, line) in lines.iter().enumerate() {
            let at = path.index(i);
            if line.trim().is_empty() {
                self.error(at, "빈 줄입니다");
            } else if line.chars().count() > limits::RULE_CHARS {
                self.error(
                    at,
                    format!("규칙 줄 하나는 {}자까지입니다", limits::RULE_CHARS),
                );
            }
        }
    }

    fn examples(&mut self, path: &KeyPath, examples: &[PackExample]) {
        for (i, ex) in examples.iter().enumerate() {
            self.not_blank(path.index(i).key("input"), &ex.input);
            self.not_blank(path.index(i).key("output"), &ex.output);
            self.max_chars(path.index(i).key("input"), &ex.input, limits::EXAMPLE_CHARS);
            self.max_chars(
                path.index(i).key("output"),
                &ex.output,
                limits::EXAMPLE_CHARS,
            );
        }
    }

    /// 글자 수 한도. 값은 진단에 싣지 않는다(키 경로와 한도만).
    fn max_chars(&mut self, path: KeyPath, text: &str, limit: usize) {
        if text.chars().count() > limit {
            self.error(path, format!("{limit}자까지입니다"));
        }
    }

    fn prompt(&mut self, path: &KeyPath, prompt: &PackPrompt) {
        self.lines(&path.key("rules"), &prompt.rules);
        for (style, lines) in prompt.style_rules.entries() {
            self.lines(&path.key("style_rules").key(style), lines);
        }
        let examples = path.key("examples");
        self.examples(&examples.key("common"), &prompt.examples.common);
        for (style, list) in prompt.examples.styles() {
            self.examples(&examples.key(style), list);
        }
    }

    fn dictionary(&mut self, path: &KeyPath, dictionary: &PackDictionary) {
        for (i, term) in dictionary.vocabulary.iter().enumerate() {
            self.not_blank(path.key("vocabulary").index(i), term);
            self.max_chars(path.key("vocabulary").index(i), term, limits::TERM_CHARS);
        }
        for (i, r) in dictionary.replacements.iter().enumerate() {
            let at = path.key("replacements").index(i);
            self.max_chars(at.key("match"), &r.pattern, limits::REPLACEMENT_CHARS);
            self.max_chars(at.key("to"), &r.to, limits::REPLACEMENT_CHARS);
            if r.pattern.trim().is_empty() {
                self.error(at.key("match"), "빈 값입니다");
            } else if r.regex
                && let Err(error) = Regex::new(&r.pattern)
            {
                // 패턴은 팩 내용이라 그대로 보여도 된다(사람이 고칠 곳).
                self.error(
                    at.key("match"),
                    format!("정규식을 컴파일하지 못했습니다: {error}"),
                );
            }
        }
    }
}

/// 팩 안의 모든 사전·프롬프트 칸: (경로, 칸). 바탕 칸이 먼저, 혼용 칸은 키 순서.
fn sections(pack: &LanguagePack) -> Vec<(KeyPath, &PackPrompt, &PackDictionary)> {
    let mut out = vec![(KeyPath::root(), &pack.prompt, &pack.dictionary)];
    for (code, section) in &pack.mixed {
        out.push((
            KeyPath::root().key("mixed").key(code.as_str()),
            &section.prompt,
            &section.dictionary,
        ));
    }
    out
}

fn validate(context: &FileContext, pack: &LanguagePack, errors: &mut Vec<Diagnostic>) {
    let mut c = Checker { context, errors };
    let root = KeyPath::root();

    if !LANGUAGE_CODE.is_match(&pack.id) {
        c.error(
            root.key("id"),
            "BCP 47 언어 코드(`ko`, `en`, `pt-BR` …)여야 합니다",
        );
    }
    if pack.revision == 0 {
        c.error(root.key("revision"), "1부터 셉니다");
    }
    c.not_blank(root.key("name").key("ko"), &pack.name.ko);
    c.not_blank(root.key("name").key("en"), &pack.name.en);
    c.not_blank(root.key("name").key("native"), &pack.name.native);
    c.not_blank(root.key("license"), &pack.license);
    if pack.authors.is_empty() {
        c.error(root.key("authors"), "한 사람 이상 입력하세요");
    }
    for (i, author) in pack.authors.iter().enumerate() {
        c.not_blank(root.key("authors").index(i), author);
    }
    for (i, entry) in pack.changelog.iter().enumerate() {
        let at = root.key("changelog").index(i);
        if entry.revision == 0 || entry.revision > pack.revision {
            c.error(
                at.key("revision"),
                format!("1 이상 `revision`({}) 이하여야 합니다", pack.revision),
            );
        }
        c.not_blank(at.key("note"), &entry.note);
    }
    if !pack.changelog.iter().any(|e| e.revision == pack.revision) {
        c.error(
            root.key("changelog"),
            format!("현재 버전(revision {})의 줄이 없습니다", pack.revision),
        );
    }
    c.not_blank(root.key("stt").key("language"), &pack.stt.language);
    for (i, model) in pack.stt.recommended_models.iter().enumerate() {
        c.not_blank(root.key("stt").key("recommended_models").index(i), model);
    }

    for code in pack.mixed.keys() {
        let at = root.key("mixed").key(code.as_str());
        if !LANGUAGE_CODE.is_match(code) {
            c.key_error(at, "혼용 언어 칸의 키는 BCP 47 언어 코드여야 합니다");
        } else if *code == pack.id {
            c.key_error(at, "혼용 언어가 주 언어와 같습니다");
        }
    }

    let all = sections(pack);
    let mut vocabulary = 0;
    let mut replacements = 0;
    let mut rules = 0;
    let mut common = 0;
    let mut style_rules: BTreeMap<&str, usize> = BTreeMap::new();
    let mut style_examples: BTreeMap<&str, usize> = BTreeMap::new();
    // 자연 키 → 처음 나온 경로. 바탕 칸과 혼용 칸 사이도 중복이다.
    let mut terms: BTreeMap<&str, KeyPath> = BTreeMap::new();
    let mut matches: BTreeMap<&str, KeyPath> = BTreeMap::new();
    for (path, prompt, dictionary) in &all {
        c.prompt(&path.key("prompt"), prompt);
        c.dictionary(&path.key("dictionary"), dictionary);

        vocabulary += dictionary.vocabulary.len();
        replacements += dictionary.replacements.len();
        rules += prompt.rules.len();
        common += prompt.examples.common.len();
        for (style, lines) in prompt.style_rules.entries() {
            *style_rules.entry(style).or_default() += lines.len();
        }
        for (style, list) in prompt.examples.styles() {
            *style_examples.entry(style).or_default() += list.len();
        }

        for (i, term) in dictionary.vocabulary.iter().enumerate() {
            let at = path.key("dictionary").key("vocabulary").index(i);
            match terms.get(term.as_str()) {
                Some(first) => {
                    let message = format!("같은 용어가 `{first}`에도 있습니다");
                    c.error(at, message);
                }
                None => {
                    terms.insert(term, at);
                }
            }
        }
        for (i, r) in dictionary.replacements.iter().enumerate() {
            let at = path
                .key("dictionary")
                .key("replacements")
                .index(i)
                .key("match");
            match matches.get(r.pattern.as_str()) {
                Some(first) => {
                    let message = format!("같은 `match`가 `{first}`에도 있습니다");
                    c.error(at, message);
                }
                None => {
                    matches.insert(&r.pattern, at);
                }
            }
        }
    }

    let over = |n: usize, limit: usize| n > limit;
    if over(vocabulary, limits::VOCABULARY) {
        c.error(
            root.key("dictionary").key("vocabulary"),
            format!(
                "용어는 팩 전체(바탕 + 혼용 칸)에서 {}개까지입니다(현재 {vocabulary}개). 용어는 STT 요청과 정리 프롬프트에 매번 실립니다",
                limits::VOCABULARY
            ),
        );
    }
    if over(replacements, limits::REPLACEMENTS) {
        c.error(
            root.key("dictionary").key("replacements"),
            format!(
                "치환은 팩 전체에서 {}개까지입니다(현재 {replacements}개)",
                limits::REPLACEMENTS
            ),
        );
    }
    if over(rules, limits::RULES) {
        c.error(
            root.key("prompt").key("rules"),
            format!(
                "프롬프트 규칙 줄은 팩 전체에서 {}개까지입니다(현재 {rules}개)",
                limits::RULES
            ),
        );
    }
    for (style, n) in style_rules {
        if over(n, limits::RULES) {
            c.error(
                root.key("prompt").key("style_rules").key(style),
                format!(
                    "스타일 뒤 줄은 스타일마다 팩 전체에서 {}개까지입니다(현재 {n}개)",
                    limits::RULES
                ),
            );
        }
    }
    if over(common, limits::COMMON_EXAMPLES) {
        c.error(
            root.key("prompt").key("examples").key("common"),
            format!(
                "고정 예시는 팩 전체에서 {}개까지입니다(현재 {common}개)",
                limits::COMMON_EXAMPLES
            ),
        );
    }
    for (style, n) in style_examples {
        if over(n, limits::STYLE_EXAMPLES) {
            c.error(
                root.key("prompt").key("examples").key(style),
                format!(
                    "스타일 예시는 스타일마다 팩 전체에서 {}개까지입니다(현재 {n}개)",
                    limits::STYLE_EXAMPLES
                ),
            );
        }
    }

    for (i, test) in pack.tests.replacements.iter().enumerate() {
        let at = root.key("tests").key("replacements").index(i);
        c.not_blank(at.key("input"), &test.input);
        c.max_chars(at.key("input"), &test.input, limits::EXAMPLE_CHARS);
        c.max_chars(at.key("expect"), &test.expect, limits::EXAMPLE_CHARS);
        if let Err(error) = pack.layer(&test.mixed) {
            c.error(at.key("mixed"), error.to_string());
        }
    }
}
