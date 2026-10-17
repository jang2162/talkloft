//! `prompts/` 사용자 층 타입. 구조는 docs/guides/design/playground.md 「프롬프트 구조: 사용자별 층」.
//! 내용(규칙·예시 문장)은 프롬프트이므로 로그에 남기지 않는다(구현 안내 규칙 3).

use std::collections::BTreeMap;
use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::redact::{Redacted, RedactedList, RedactedOption};
use crate::version::CURRENT_VERSION;

/// 앱에 내장된 기본 스타일(D-12).
pub const BUILTIN_STYLES: [&str; 3] = ["minimal", "casual", "polished"];

/// `prompts/` 폴더 전체. 파일이 없으면 빈 값이다. `Debug`는 내용을 가린다.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Prompts {
    /// `prompts/rules.md` 내용(사용자 공통 지침).
    pub rules: Option<String>,
    pub styles: StylesFile,
    pub examples: ExamplesFile,
}

impl fmt::Debug for Prompts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            rules,
            styles,
            examples,
        } = self;
        f.debug_struct("Prompts")
            .field("rules", &RedactedOption(rules.as_deref()))
            .field("styles", styles)
            .field("examples", examples)
            .finish()
    }
}

impl Prompts {
    /// 내장 스타일과 사용자 스타일 이름에 있는가.
    pub fn has_style(&self, name: &str) -> bool {
        BUILTIN_STYLES.contains(&name) || self.styles.styles.contains_key(name)
    }
}

/// `prompts/styles.yaml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct StylesFile {
    pub version: u32,
    /// 이름이 내장 스타일이면 그 스타일에 규칙을 더하고, 아니면 새 스타일을 정의한다.
    pub styles: BTreeMap<String, StyleDef>,
}

impl Default for StylesFile {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            styles: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct StyleDef {
    /// 새 스타일이 바탕으로 삼을 내장 스타일. 내장 스타일 자체에는 쓰지 않는다.
    pub base: Option<String>,
    pub extra_rules: Vec<String>,
}

impl fmt::Debug for StyleDef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { base, extra_rules } = self;
        f.debug_struct("StyleDef")
            .field("base", base)
            .field("extra_rules", &RedactedList(extra_rules))
            .finish()
    }
}

/// `prompts/examples.yaml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct ExamplesFile {
    pub version: u32,
    pub examples: Vec<Example>,
}

impl Default for ExamplesFile {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            examples: Vec::new(),
        }
    }
}

/// 트레이스에서 만들면 받아쓴 문장 자체가 들어온다. `Debug`는 `input`·`output`을 가린다.
#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct Example {
    pub id: String,
    /// 비어 있으면 모든 스타일·프로필에 쓴다.
    #[serde(default)]
    pub scope: ExampleScope,
    pub input: String,
    pub output: String,
    /// 트레이스에서 만든 경우 원래 발화(`utterance/<id>`).
    #[serde(default)]
    pub source: Option<String>,
}

impl fmt::Debug for Example {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            id,
            scope,
            input,
            output,
            source,
        } = self;
        f.debug_struct("Example")
            .field("id", id)
            .field("scope", scope)
            .field("input", &Redacted(input))
            .field("output", &Redacted(output))
            .field("source", source)
            .finish()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct ExampleScope {
    pub style: Option<String>,
    pub profile: Option<String>,
}
