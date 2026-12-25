//! 변경안(`patch.yaml`)과 프롬프트 팩 (playground.md 「CLI」 변경안, 「프롬프트 구조: 사용자별 층」 팩).
//!
//! 변경안은 사용자 층만 바꾼다: 공통 지침(`rules`), 스타일 추가·정의(`styles`), 프로필 지시문(`profiles`), 예시
//! (`examples`), 사전(`dictionary`). 모르는 키는 오류다 — 그래서 기본 템플릿·기본 스타일·출력 검사·체인을 바꾸는
//! 변경안은 문법에서 거부된다(규칙 9). 얹는 것은 설정 DB 의 저장된 값([`Settings`])이고, 결과는 바뀐 몫들이다.
//!
//! 프롬프트 팩은 변경안 파일 그 자체다(`version: 1`). 내보내기는 사용자 층 전체를 변경안으로 쓰고, 가져오기는 그것을
//! 제안(`propose`)으로 돌린다.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use talkloft_config::ConfigSet;
use talkloft_config::prompts::{BUILTIN_STYLES, Example, ExampleScope};
use talkloft_config::settings::{Entry, Part, Settings};
use talkloft_store::{ReadOnlyStore, SensitiveText, UtteranceId};

/// 변경안이 바꿀 수 있는 몫(사용자 층). 기기 설정(`config`)은 없다.
pub const USER_LAYER_PARTS: [Part; 5] = [
    Part::Profiles,
    Part::Dictionary,
    Part::PromptRules,
    Part::PromptStyles,
    Part::PromptExamples,
];

/// 변경안 파일의 모양. 모르는 키는 오류다.
#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    /// 팩·변경안 형식의 판. 없으면 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<RulesPatch>,
    /// 이름 → 바꿀 것. 내장 스타일 이름이면 추가 규칙, 아니면 새 스타일.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub styles: BTreeMap<String, StylePatch>,
    /// 프로필 `id` → 바꿀 것. 프로필 지시문만 바꾼다.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub profiles: BTreeMap<String, ProfilePatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub examples: Option<ExamplesPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dictionary: Option<DictionaryPatch>,
}

/// 공통 지침(`prompts/rules.md` 몫).
#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RulesPatch {
    /// 끝에 `- 줄` 로 더한다. 같은 줄이 이미 있으면 건너뛴다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add: Vec<String>,
    /// 본문 덩어리를 끝에 덧붙인다(팩). 같은 덩어리가 이미 있으면 건너뛴다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub append: Option<String>,
}

#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StylePatch {
    /// 새 스타일의 바탕(내장 스타일만). 내장 스타일 자체에는 쓰지 않는다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// 추가 규칙. 이미 있는 규칙은 건너뛴다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add: Vec<String>,
}

#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProfilePatch {
    /// 프로필 지시문(`llm.instructions`)을 이것으로 바꾼다.
    pub instructions: String,
}

#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExamplesPatch {
    #[serde(default)]
    pub add: Vec<ExampleAdd>,
}

/// 예시 하나. `from_trace`(그 발화의 LLM 입력을 `input` 으로)와 `input` 중 하나를 준다.
#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExampleAdd {
    /// 없으면 `ex-<ULID>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_trace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    pub output: String,
    #[serde(default, skip_serializing_if = "ScopePatch::is_empty")]
    pub scope: ScopePatch,
    /// 팩이 옮겨 오는 원래 출처(`utterance/<id>`). `from_trace` 면 그 발화다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ScopePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

impl ScopePatch {
    fn is_empty(&self) -> bool {
        self.style.is_none() && self.profile.is_none()
    }
}

#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DictionaryPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vocabulary: Option<TermsAdd>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replacements: Option<ReplacementsAdd>,
}

#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TermsAdd {
    /// 용어를 끝에 더한다. 이미 있으면 건너뛴다.
    #[serde(default)]
    pub add: Vec<String>,
}

#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReplacementsAdd {
    /// 같은 `match` 가 있으면 그 자리에서 바꾸고, 없으면 끝에 더한다.
    #[serde(default)]
    pub add: Vec<ReplacementAdd>,
}

/// `dictionary.yaml` 의 치환 규칙과 같은 꼴.
#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReplacementAdd {
    #[serde(rename = "match")]
    pub pattern: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub regex: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub particles: bool,
}

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

fn is_false(b: &bool) -> bool {
    !*b
}

// 변경안의 문자열은 사용자가 쓴 프롬프트·예시라 `Debug` 에 싣지 않는다(규칙 3). 수와 이름만 보인다.
impl fmt::Debug for Patch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Patch")
            .field("rules_add", &self.rules.as_ref().map_or(0, |r| r.add.len()))
            .field(
                "rules_append",
                &self.rules.as_ref().is_some_and(|r| r.append.is_some()),
            )
            .field("styles", &self.styles.keys().collect::<Vec<_>>())
            .field("profiles", &self.profiles.keys().collect::<Vec<_>>())
            .field(
                "examples_add",
                &self.examples.as_ref().map_or(0, |e| e.add.len()),
            )
            .field("dictionary", &self.dictionary.is_some())
            .finish()
    }
}

impl Patch {
    /// 값 트리에서(MCP 의 인자 등). 파일은 `talkloft_config::read_yaml_typed` 로 위치 붙은 진단과 함께 읽는다.
    pub fn from_value(value: Value) -> Result<Self, String> {
        serde_json::from_value(value).map_err(|e| e.to_string())
    }

    /// 바꿀 것이 하나도 적혀 있지 않다.
    pub fn is_empty(&self) -> bool {
        let rules = self
            .rules
            .as_ref()
            .is_none_or(|r| r.add.is_empty() && r.append.is_none());
        let examples = self.examples.as_ref().is_none_or(|e| e.add.is_empty());
        let dictionary = self.dictionary.as_ref().is_none_or(|d| {
            d.vocabulary.as_ref().is_none_or(|v| v.add.is_empty())
                && d.replacements.as_ref().is_none_or(|r| r.add.is_empty())
        });
        rules && self.styles.is_empty() && self.profiles.is_empty() && examples && dictionary
    }

    /// 예시의 `from_trace` 를 그 발화의 LLM 입력(치환 후 텍스트)으로 바꾸고 새 예시에 ID 를 붙인다. 없는 발화·톰스톤·
    /// 전사가 이어지지 않은 발화는 오류다. 결과는 기록 DB 없이 얹을 수 있다(제안에 저장해 적용 때 다시 얹는다).
    pub fn resolve(&self, store: &ReadOnlyStore) -> Result<ResolvedPatch, Vec<String>> {
        let mut problems = Vec::new();
        if let Some(version) = self.version
            && version != 1
        {
            problems.push(format!(
                "version: 버전 {version}은 읽을 수 없습니다(이 버전은 1만 읽습니다)"
            ));
        }
        let mut examples = Vec::new();
        for (i, add) in self
            .examples
            .as_ref()
            .map(|e| e.add.as_slice())
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            let at = |key: &str| format!("examples.add[{i}].{key}");
            if add.output.trim().is_empty() {
                problems.push(format!("{}: 비었습니다", at("output")));
            }
            let (input, source) = match (&add.from_trace, &add.input) {
                (Some(_), Some(_)) | (None, None) => {
                    problems.push(format!(
                        "examples.add[{i}]: `from_trace`와 `input` 중 하나만 지정하세요"
                    ));
                    continue;
                }
                (None, Some(input)) => (input.clone(), add.source.clone()),
                (Some(trace), None) => match trace_input(store, trace) {
                    Ok(input) => (input, Some(format!("utterance/{trace}"))),
                    Err(message) => {
                        problems.push(format!("{}: {message}", at("from_trace")));
                        continue;
                    }
                },
            };
            if input.trim().is_empty() {
                problems.push(format!("{}: 비었습니다", at("input")));
                continue;
            }
            let id = match add.id.as_deref().map(str::trim) {
                Some("") => {
                    problems.push(format!("{}: 비었습니다", at("id")));
                    continue;
                }
                Some(id) => id.to_owned(),
                None => format!(
                    "ex-{}",
                    ulid::Ulid::from_datetime(std::time::SystemTime::now())
                ),
            };
            examples.push(Example {
                id,
                scope: ExampleScope {
                    style: add.scope.style.clone(),
                    profile: add.scope.profile.clone(),
                },
                input,
                output: add.output.clone(),
                source,
            });
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        let dictionary = self.dictionary.clone().unwrap_or_default();
        Ok(ResolvedPatch {
            rules: self.rules.clone().unwrap_or_default(),
            styles: self.styles.clone(),
            profiles: self.profiles.clone(),
            examples,
            vocabulary: dictionary.vocabulary.map(|v| v.add).unwrap_or_default(),
            replacements: dictionary.replacements.map(|r| r.add).unwrap_or_default(),
        })
    }
}

fn trace_input(store: &ReadOnlyStore, id: &str) -> Result<String, String> {
    let parsed: UtteranceId = id
        .parse()
        .map_err(|_| "발화 ID(ULID)가 아닙니다".to_owned())?;
    let utterance = store
        .get_utterance(&parsed)
        .map_err(|e| format!("기록 DB: {e}"))?
        .ok_or_else(|| "그 받아쓰기가 없습니다(삭제했거나 다른 DB의 발화)".to_owned())?;
    utterance
        .fields
        .replaced_text
        .map(SensitiveText::into_inner)
        .filter(|t| !t.trim().is_empty())
        .ok_or_else(|| "전사가 이어지지 않은 발화라 LLM 입력이 없습니다".to_owned())
}

/// 프로필이 받는 쪽에 없을 때(팩 가져오기는 건너뛰고 경고, 변경안은 오류).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MissingProfile {
    Error,
    Skip,
}

/// `from_trace` 를 풀고 예시 ID 를 정한 변경안. 기록 DB 없이 저장된 값에 얹을 수 있다. 제안 행(`patch_json`)에
/// 이것을 저장하고 `apply` 가 쓰기 잠금 안에서 다시 읽은 값에 다시 얹는다.
#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct ResolvedPatch {
    #[serde(default)]
    pub rules: RulesPatch,
    #[serde(default)]
    pub styles: BTreeMap<String, StylePatch>,
    #[serde(default)]
    pub profiles: BTreeMap<String, ProfilePatch>,
    #[serde(default)]
    pub examples: Vec<Example>,
    #[serde(default)]
    pub vocabulary: Vec<String>,
    #[serde(default)]
    pub replacements: Vec<ReplacementAdd>,
}

impl fmt::Debug for ResolvedPatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResolvedPatch")
            .field("rules_add", &self.rules.add.len())
            .field("rules_append", &self.rules.append.is_some())
            .field("styles", &self.styles.keys().collect::<Vec<_>>())
            .field("profiles", &self.profiles.keys().collect::<Vec<_>>())
            .field(
                "examples",
                &self.examples.iter().map(|e| &e.id).collect::<Vec<_>>(),
            )
            .field("vocabulary", &self.vocabulary.len())
            .field("replacements", &self.replacements.len())
            .finish()
    }
}

/// 저장된 값에 얹은 결과.
#[derive(Clone, Debug)]
pub struct Applied {
    pub after: Settings,
    /// 값이 바뀐 몫(변경 기록의 `kinds`).
    pub parts: Vec<Part>,
    /// 건너뛴 것(팩의 없는 프로필, 이미 있는 예시·규칙). 이름·수만.
    pub notes: Vec<String>,
}

impl ResolvedPatch {
    /// 저장된 값에 얹는다. 잘못된 곳은 키 경로와 문구로 모두 모아 돌려준다. 설정 전체의 검증(파일 간 검증 포함)은
    /// 부르는 쪽이 `Settings::to_config_set` 으로 한다(쓰기 경로와 같은 함수).
    pub fn apply(
        &self,
        before: &Settings,
        missing: MissingProfile,
    ) -> Result<Applied, Vec<String>> {
        let mut after = before.clone();
        let mut problems = Vec::new();
        let mut notes = Vec::new();

        // 공통 지침.
        let mut rules = after.prompt_rules.clone().unwrap_or_default();
        for (i, line) in self.rules.add.iter().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                problems.push(format!("rules.add[{i}]: 비었습니다"));
                continue;
            }
            let bullet = format!("- {line}");
            if rules.lines().any(|l| l.trim() == bullet) {
                notes.push(format!("rules.add[{i}]: 이미 있는 줄이라 건너뜁니다"));
                continue;
            }
            push_block(&mut rules, &bullet);
        }
        if let Some(block) = &self.rules.append {
            let block = block.trim();
            if block.is_empty() {
                problems.push("rules.append: 비었습니다".to_owned());
            } else if contains_lines(&rules, block) {
                notes.push("rules.append: 이미 있는 본문이라 건너뜁니다".to_owned());
            } else {
                push_block(&mut rules, block);
            }
        }
        after.prompt_rules = (!rules.trim().is_empty()).then_some(rules);

        // 스타일.
        if !self.styles.is_empty() {
            let styles = object_entry(&mut after.prompt_styles, "styles");
            for (name, patch) in &self.styles {
                let at = format!("styles.{name}");
                let builtin = BUILTIN_STYLES.contains(&name.as_str());
                if name.trim().is_empty() {
                    problems.push("styles: 이름이 비었습니다".to_owned());
                    continue;
                }
                if builtin && patch.base.is_some() {
                    problems.push(format!("{at}.base: 내장 스타일에는 `base`를 쓰지 않습니다"));
                    continue;
                }
                if let Some(base) = &patch.base
                    && !BUILTIN_STYLES.contains(&base.as_str())
                {
                    problems.push(format!(
                        "{at}.base: 내장 스타일(minimal·casual·polished)만 사용합니다"
                    ));
                    continue;
                }
                let style = styles
                    .entry(name.clone())
                    .or_insert_with(|| Value::Object(Map::new()));
                let Value::Object(style) = style else {
                    problems.push(format!("{at}: 저장된 값이 맵이 아닙니다"));
                    continue;
                };
                if let Some(base) = &patch.base {
                    match style.get("base").and_then(Value::as_str) {
                        Some(existing) if existing != base => {
                            problems.push(format!(
                                "{at}.base: 이미 있는 스타일의 바탕(`{existing}`)과 다릅니다"
                            ));
                            continue;
                        }
                        _ => {
                            style.insert("base".into(), Value::from(base.as_str()));
                        }
                    }
                }
                let rules = object_list(style, "extra_rules");
                for (i, rule) in patch.add.iter().enumerate() {
                    let rule = rule.trim();
                    if rule.is_empty() {
                        problems.push(format!("{at}.add[{i}]: 비었습니다"));
                    } else if rules.iter().any(|r| r.as_str() == Some(rule)) {
                        notes.push(format!("{at}.add[{i}]: 이미 있는 규칙이라 건너뜁니다"));
                    } else {
                        rules.push(Value::from(rule));
                    }
                }
            }
        }

        // 프로필 지시문.
        for (id, patch) in &self.profiles {
            let Some(entry) = after.profiles.items.iter_mut().find(|e| &e.key == id) else {
                match missing {
                    MissingProfile::Error => problems.push(format!(
                        "profiles.{id}: 그 프로필이 없습니다(지시문은 있는 프로필에서만 변경합니다)"
                    )),
                    MissingProfile::Skip => notes.push(format!(
                        "profiles.{id}: 이 설정에 없는 프로필이라 지시문을 건너뜁니다"
                    )),
                }
                continue;
            };
            let instructions = patch.instructions.trim();
            let llm = object_entry(&mut entry.body, "llm");
            if instructions.is_empty() {
                llm.remove("instructions");
                if llm.is_empty() {
                    entry.body.remove("llm");
                }
            } else {
                llm.insert(
                    "instructions".into(),
                    Value::from(patch.instructions.clone()),
                );
            }
        }

        // 예시.
        if !self.examples.is_empty() {
            let list = object_list(&mut after.prompt_examples, "examples");
            for (i, example) in self.examples.iter().enumerate() {
                let value = serde_json::to_value(example).expect("예시는 JSON 으로 바뀐다");
                match list
                    .iter()
                    .find(|e| e.get("id").and_then(Value::as_str) == Some(example.id.as_str()))
                {
                    Some(existing) if same_example(existing, &value) => {
                        notes.push(format!(
                            "examples.add[{i}]: 같은 예시(`{}`)가 이미 있어 건너뜁니다",
                            example.id
                        ));
                    }
                    Some(_) => problems.push(format!(
                        "examples.add[{i}].id: `{}`가 이미 다른 내용으로 있습니다",
                        example.id
                    )),
                    None => list.push(example_value(example)),
                }
            }
        }

        // 사전.
        for (i, term) in self.vocabulary.iter().enumerate() {
            let term = term.trim();
            if term.is_empty() {
                problems.push(format!("dictionary.vocabulary.add[{i}]: 비었습니다"));
            } else if !after.dictionary.vocabulary.iter().any(|t| t == term) {
                after.dictionary.vocabulary.push(term.to_owned());
            }
        }
        for (i, rule) in self.replacements.iter().enumerate() {
            if rule.pattern.is_empty() {
                problems.push(format!(
                    "dictionary.replacements.add[{i}].match: 비었습니다"
                ));
                continue;
            }
            let mut body = Map::new();
            body.insert("to".into(), Value::from(rule.to.clone()));
            if rule.regex {
                body.insert("regex".into(), Value::Bool(true));
            }
            if !rule.particles {
                body.insert("particles".into(), Value::Bool(false));
            }
            let entry = Entry {
                key: rule.pattern.clone(),
                body,
            };
            match after
                .dictionary
                .replacements
                .iter_mut()
                .find(|e| e.key == entry.key)
            {
                Some(existing) => *existing = entry,
                None => after.dictionary.replacements.push(entry),
            }
        }

        if !problems.is_empty() {
            return Err(problems);
        }
        let parts: Vec<Part> = USER_LAYER_PARTS
            .into_iter()
            .filter(|&part| before.part(part) != after.part(part))
            .collect();
        if parts.is_empty() {
            return Err(vec![
                "변경할 것이 없습니다(모두 이미 있거나 같은 값입니다)".to_owned(),
            ]);
        }
        Ok(Applied {
            after,
            parts,
            notes,
        })
    }
}

fn push_block(text: &mut String, block: &str) {
    let trimmed = text.trim_end().len();
    text.truncate(trimmed);
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(block);
}

fn object_entry<'a>(map: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    let slot = map
        .entry(key.to_owned())
        .or_insert_with(|| Value::Object(Map::new()));
    if !slot.is_object() {
        *slot = Value::Object(Map::new());
    }
    slot.as_object_mut().expect("just made an object")
}

fn object_list<'a>(map: &'a mut Map<String, Value>, key: &str) -> &'a mut Vec<Value> {
    let slot = map
        .entry(key.to_owned())
        .or_insert_with(|| Value::Array(Vec::new()));
    if !slot.is_array() {
        *slot = Value::Array(Vec::new());
    }
    slot.as_array_mut().expect("just made an array")
}

/// 저장할 예시 값: 빈 범위·출처는 쓰지 않는다(가져온 YAML 과 같은 꼴).
fn example_value(example: &Example) -> Value {
    let mut value = Map::new();
    value.insert("id".into(), Value::from(example.id.as_str()));
    let mut scope = Map::new();
    if let Some(style) = &example.scope.style {
        scope.insert("style".into(), Value::from(style.as_str()));
    }
    if let Some(profile) = &example.scope.profile {
        scope.insert("profile".into(), Value::from(profile.as_str()));
    }
    if !scope.is_empty() {
        value.insert("scope".into(), Value::Object(scope));
    }
    value.insert("input".into(), Value::from(example.input.as_str()));
    value.insert("output".into(), Value::from(example.output.as_str()));
    if let Some(source) = &example.source {
        value.insert("source".into(), Value::from(source.as_str()));
    }
    Value::Object(value)
}

/// 같은 `id` 의 예시가 같은 내용인가: 입력·출력·범위(`scope`)가 모두 같다. 범위만 다른 것도 「다른 내용」이다 —
/// 건너뛰면 사람이 준 범위가 조용히 버려진다. 범위가 없는 것과 빈 범위는 같다.
fn same_example(existing: &Value, new: &Value) -> bool {
    let scope = |v: &Value, key: &str| {
        v.get("scope")
            .and_then(|s| s.get(key))
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    ["input", "output"]
        .iter()
        .all(|key| existing.get(*key) == new.get(*key))
        && ["style", "profile"]
            .iter()
            .all(|key| scope(existing, key) == scope(new, key))
}

/// `block` 의 줄들이 `text` 안에 연속한 줄로 있는가(줄 끝 공백은 보지 않는다). 부분 문자열로 보면 `- a` 가 `- ab`
/// 안에 있다고 판정한다.
fn contains_lines(text: &str, block: &str) -> bool {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let block: Vec<&str> = block.lines().map(str::trim_end).collect();
    !block.is_empty()
        && lines
            .windows(block.len())
            .any(|window| window == block.as_slice())
}

/// 바꾸는 몫들의 저장된 값의 해시(`sha256:<hex>`). 제안에 묶고, `apply` 가 쓰기 잠금 안에서 다시 읽은 값과 견준다
/// — 그사이 같은 몫이 바뀌었으면 제안의 미리보기가 그 값을 보지 않았다.
pub fn base_digest(settings: &Settings, parts: &[Part]) -> String {
    let mut hasher = Sha256::new();
    for &part in parts {
        hasher.update(part.name().as_bytes());
        hasher.update([0]);
        let value = serde_json::to_vec(&settings.part(part)).expect("값은 JSON 으로 바뀐다");
        hasher.update(&value);
        hasher.update([0]);
    }
    let mut hex = String::from("sha256:");
    for b in hasher.finalize() {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

/// 지금 사용자 층 전체를 팩(변경안)으로: 공통 지침 본문 → `rules.append`, 스타일 → `styles`, 예시 → `examples.add`
/// (원래 `id`·`source`), 지시문이 있는 프로필 → `profiles`, 사전 → `dictionary`. 내장 기본값은 싣지 않는다.
pub fn export_pack(settings: &ConfigSet) -> Patch {
    let prompts = &settings.prompts;
    let rules = prompts
        .rules
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(|r| RulesPatch {
            add: Vec::new(),
            append: Some(r.to_owned()),
        });
    let styles = prompts
        .styles
        .styles
        .iter()
        .map(|(name, def)| {
            (
                name.clone(),
                StylePatch {
                    base: def.base.clone(),
                    add: def.extra_rules.clone(),
                },
            )
        })
        .collect();
    let profiles = settings
        .profiles
        .profiles
        .iter()
        .filter_map(|p| {
            p.llm
                .instructions
                .as_deref()
                .filter(|i| !i.trim().is_empty())
                .map(|i| {
                    (
                        p.id.clone(),
                        ProfilePatch {
                            instructions: i.to_owned(),
                        },
                    )
                })
        })
        .collect();
    let examples = (!prompts.examples.examples.is_empty()).then(|| ExamplesPatch {
        add: prompts
            .examples
            .examples
            .iter()
            .map(|e| ExampleAdd {
                id: Some(e.id.clone()),
                from_trace: None,
                input: Some(e.input.clone()),
                output: e.output.clone(),
                scope: ScopePatch {
                    style: e.scope.style.clone(),
                    profile: e.scope.profile.clone(),
                },
                source: e.source.clone(),
            })
            .collect(),
    });
    let dictionary = &settings.dictionary;
    let dictionary = (!dictionary.vocabulary.is_empty() || !dictionary.replacements.is_empty())
        .then(|| DictionaryPatch {
            vocabulary: (!dictionary.vocabulary.is_empty()).then(|| TermsAdd {
                add: dictionary.vocabulary.clone(),
            }),
            replacements: (!dictionary.replacements.is_empty()).then(|| ReplacementsAdd {
                add: dictionary
                    .replacements
                    .iter()
                    .map(|r| ReplacementAdd {
                        pattern: r.pattern.clone(),
                        to: r.to.clone(),
                        regex: r.regex,
                        particles: r.particles,
                    })
                    .collect(),
            }),
        });
    Patch {
        version: Some(1),
        rules,
        styles,
        profiles,
        examples,
        dictionary,
    }
}

/// 팩 파일의 머리 주석.
pub const PACK_HEADER: &str = "# talkloft 프롬프트 팩: 사용자 층(공통 지침·스타일·예시·프로필 지시문·사전).\n# 받는 쪽은 `talkloft prompt import <파일>`로 미리보기와 회귀 확인을 거친 제안을 만들고 `talkloft prompt apply`로 적용합니다.\n# 형식: docs/guides/design/playground.md ‘CLI’ 변경안\n";

/// 제안 행(`patch_json`)의 값: 해석한 변경안, 바뀌는 몫, 그 몫들의 바탕 해시, 없는 프로필을 어떻게 했는가.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PatchRecord {
    pub version: u32,
    pub patch: ResolvedPatch,
    pub parts: Vec<Part>,
    pub base_digest: String,
    pub missing_profiles: MissingProfile,
}

impl PatchRecord {
    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).expect("제안 기록은 JSON 으로 바뀐다")
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| format!("제안의 변경안을 읽지 못했습니다: {e}"))
    }
}
