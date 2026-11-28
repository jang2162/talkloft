//! 저장된 값 → `ConfigSet`. 앱 내장 기본값을 채워 YAML과 같은 타입으로 읽고 같은 검증(파일 간 검증 포함)을 돌린다.
//!
//! 「기본 설정」(config.md): 내장 기본값이 없는 것은 STT·LLM 제공자 정의, `llm.chain`, 프로필 목록, 사전이다.
//! `Config::default()`는 기본 YAML을 읽은 결과와 같도록 설계 예시의 제공자·체인을 갖고 있으므로(원문 묶음 길
//! `ConfigSet::from_sources`의 키 생략 기본값, `tests/defaults.rs`),
//! 값을 읽을 때의 내장 기본값은 거기서 그 셋을 비운 것이다. 그래서 저장된 값에 제공자가 없으면 제공자가 없다.

use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::{Document, Entry, Part, Settings};
use crate::config_file::Config;
use crate::de::{FileContext, decode};
use crate::diagnostic::{Diagnostic, Diagnostics};
use crate::dictionary::Dictionary;
use crate::load::{ConfigSet, Contexts, Loaded};
use crate::platform::Platform;
use crate::profiles::ProfilesFile;
use crate::prompts::{ExamplesFile, Prompts, StylesFile};
use crate::validate;
use crate::version::CURRENT_VERSION;

/// 내장 기본값이 없는 기기 설정 키. 처음 값 거르기도 이 키들은 정의째로 둔다.
pub(crate) const NO_BUILT_IN_DEFAULT: [&[&str]; 3] = [
    &["stt", "providers"],
    &["llm", "providers"],
    &["llm", "chain"],
];

/// 값을 읽을 때 채우는 기기 설정의 내장 기본값(`version` 없음).
pub(crate) fn built_in_config(platform: Platform) -> Document {
    let mut value =
        serde_json::to_value(Config::for_platform(platform)).expect("Config 는 JSON 으로 바뀐다");
    let map = value.as_object_mut().expect("Config 는 맵이다");
    map.remove("version");
    for path in NO_BUILT_IN_DEFAULT {
        let (last, parents) = path.split_last().expect("빈 경로가 아니다");
        let mut node = &mut *map;
        for key in parents {
            node = node[*key].as_object_mut().expect("구조체 칸이다");
        }
        let empty = match node[*last] {
            Value::Array(_) => Value::Array(Vec::new()),
            _ => Value::Object(Map::new()),
        };
        node.insert((*last).to_owned(), empty);
    }
    value.as_object().expect("맵이다").clone()
}

/// 저장된 값을 기본값 위에 얹는다. 맵끼리는 키마다 내려가고, 그 밖에는 저장된 값이 이긴다(`null` 포함).
pub(crate) fn overlay(base: &mut Document, stored: &Document) {
    for (key, value) in stored {
        match (base.get_mut(key), value) {
            (Some(Value::Object(base)), Value::Object(stored)) => overlay(base, stored),
            _ => {
                base.insert(key.clone(), value.clone());
            }
        }
    }
}

/// 몫별 값 트리. 문서 몫은 YAML 파일과 같은 모양(`version` 포함)으로 다시 짠다.
pub(crate) struct Trees {
    pub config: Value,
    pub profiles: Value,
    pub dictionary: Value,
    pub styles: Value,
    pub examples: Value,
}

pub(crate) fn trees(settings: &Settings, platform: Platform) -> Trees {
    let mut config = built_in_config(platform);
    overlay(&mut config, &settings.config);
    let mut profiles = settings.profiles.document.clone();
    profiles.insert(
        "profiles".into(),
        items(&settings.profiles.items, "id").into(),
    );
    let mut dictionary = Map::new();
    if !settings.dictionary.language.is_empty() {
        dictionary.insert(
            "language".into(),
            Value::Object(settings.dictionary.language.clone()),
        );
    }
    dictionary.insert(
        "vocabulary".into(),
        settings
            .dictionary
            .vocabulary
            .iter()
            .cloned()
            .map(Value::String)
            .collect::<Vec<_>>()
            .into(),
    );
    dictionary.insert(
        "replacements".into(),
        items(&settings.dictionary.replacements, "match").into(),
    );
    Trees {
        config: versioned(config),
        profiles: versioned(profiles),
        dictionary: versioned(dictionary),
        styles: versioned(settings.prompt_styles.clone()),
        examples: versioned(settings.prompt_examples.clone()),
    }
}

/// 항목을 YAML 목록의 모양(자연 키를 첫 칸에)으로 되돌린다.
pub(crate) fn items(entries: &[Entry], key_name: &str) -> Vec<Value> {
    entries
        .iter()
        .map(|entry| {
            let mut item = Map::new();
            item.insert(key_name.to_owned(), Value::String(entry.key.clone()));
            item.extend(entry.body.clone());
            Value::Object(item)
        })
        .collect()
}

fn versioned(mut document: Document) -> Value {
    document.insert("version".into(), CURRENT_VERSION.into());
    Value::Object(document)
}

/// 설정 DB 값의 진단 문맥. 파일 자리에 몫 이름을 쓰고 줄·열은 없다(config.md 「검증과 오류 위치」).
pub(crate) fn part_context(part: Part) -> FileContext {
    FileContext {
        path: PathBuf::from(part.name()),
        spans: Default::default(),
    }
}

/// 몫별 진단 문맥. 가져오기는 파일에서 온 몫만 파일 문맥으로 바꿔 넣는다.
pub(crate) struct PartContexts {
    pub config: FileContext,
    pub profiles: FileContext,
    pub dictionary: FileContext,
    pub styles: FileContext,
    pub examples: FileContext,
}

impl PartContexts {
    pub fn stored() -> Self {
        Self {
            config: part_context(Part::Config),
            profiles: part_context(Part::Profiles),
            dictionary: part_context(Part::Dictionary),
            styles: part_context(Part::PromptStyles),
            examples: part_context(Part::PromptExamples),
        }
    }
}

/// 몫별 검증을 돌릴 몫과 파일 간 검증 여부.
pub(crate) struct Plan {
    pub contexts: PartContexts,
    pub config: bool,
    pub profiles: bool,
    pub dictionary: bool,
    pub styles: bool,
    pub examples: bool,
    pub cross: bool,
}

impl Plan {
    /// 설정 DB의 값: 모든 몫을 몫 이름 문맥으로 검증한다.
    pub fn stored() -> Self {
        Self {
            contexts: PartContexts::stored(),
            config: true,
            profiles: true,
            dictionary: true,
            styles: true,
            examples: true,
            cross: true,
        }
    }
}

fn read<T: DeserializeOwned>(
    tree: &Value,
    context: &FileContext,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<T> {
    let mut warnings = Vec::new();
    match decode::<T>(context, tree, &mut warnings) {
        Ok((value, _unknown)) => {
            diagnostics.append(&mut warnings);
            Some(value)
        }
        Err(mut errors) => {
            diagnostics.append(&mut errors);
            None
        }
    }
}

/// 값을 타입으로 읽고 몫별 검증과 파일 간 검증을 돌린다. 읽지 못한 몫이 있으면 파일 간 검증은 건너뛴다.
pub(crate) fn check(
    settings: &Settings,
    platform: Platform,
    plan: Plan,
    mut diagnostics: Vec<Diagnostic>,
) -> Result<Loaded<ConfigSet>, Diagnostics> {
    let contexts = plan.contexts;
    // 가져온 언어 팩(D-76 작업 C)은 설정 DB 에 쓸 본문을 가져올 때와 같은 로더로 다시 읽어 본다. 쓰기 경로가 이 검증을 지나므로
    // 검증하지 않은 팩 값(`Change::PutLanguagePack` 을 손으로 만든 것)이 저장돼 다음 열기가 「읽지 못함」이 되는 일이 없다.
    for pack in &settings.language_packs {
        if let Err(errors) =
            crate::packs::import::parse_stored(&pack.id, &crate::packs::import::stored_body(pack))
        {
            diagnostics.extend(errors);
        }
    }
    let trees = trees(settings, platform);
    let config = read::<Config>(&trees.config, &contexts.config, &mut diagnostics);
    let profiles = read::<ProfilesFile>(&trees.profiles, &contexts.profiles, &mut diagnostics);
    let mut dictionary =
        read::<Dictionary>(&trees.dictionary, &contexts.dictionary, &mut diagnostics);
    let styles = read::<StylesFile>(&trees.styles, &contexts.styles, &mut diagnostics);
    let examples = read::<ExamplesFile>(&trees.examples, &contexts.examples, &mut diagnostics);

    if let (Some(config), true) = (&config, plan.config) {
        validate::config(config, platform, &contexts.config, &mut diagnostics);
    }
    if let (Some(profiles), true) = (&profiles, plan.profiles) {
        validate::profiles(profiles, platform, &contexts.profiles, &mut diagnostics);
    }
    if let (Some(dictionary), true) = (&mut dictionary, plan.dictionary) {
        validate::dictionary(
            dictionary,
            &settings.language_packs,
            &contexts.dictionary,
            &mut diagnostics,
        );
    }
    if let (Some(styles), true) = (&styles, plan.styles) {
        validate::styles(styles, &contexts.styles, &mut diagnostics);
    }
    if let (Some(examples), true) = (&examples, plan.examples) {
        validate::examples(examples, &contexts.examples, &mut diagnostics);
    }

    let (Some(config), Some(profiles), Some(mut dictionary), Some(styles), Some(examples), true) =
        (config, profiles, dictionary, styles, examples, plan.cross)
    else {
        return Err(Diagnostics(diagnostics));
    };
    // 사전 검증을 건너뛴 몫(합친 사전)도 같은 `match`는 앞의 것만 쓰고 읽을 수 없는 정규식 규칙은 뺀다. 가져오기는
    // 중복을 앞의 것만 저장한다.
    validate::drop_unusable_rules(&mut dictionary.replacements);
    let set = ConfigSet {
        config,
        profiles,
        dictionary,
        prompts: Prompts {
            rules: settings.prompt_rules.clone(),
            styles,
            examples,
        },
        language_packs: settings.language_packs.clone(),
    };
    let cross_contexts = Contexts {
        config: contexts.config,
        profiles: contexts.profiles,
        examples: contexts.examples,
    };
    validate::cross(&set, platform, &cross_contexts, &mut diagnostics);

    let diagnostics = Diagnostics(diagnostics);
    if diagnostics.has_errors() {
        return Err(diagnostics);
    }
    Ok(Loaded {
        value: set,
        warnings: diagnostics.0,
    })
}

impl Settings {
    /// 저장된 값에 앱 내장 기본값을 채워 읽고, 가져오기와 같은 검증을 돌린다. 오류는 몫 이름과 키 경로로 알린다.
    pub fn to_config_set(&self, platform: Platform) -> Result<Loaded<ConfigSet>, Diagnostics> {
        check(self, platform, Plan::stored(), Vec::new())
    }
}
