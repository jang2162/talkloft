//! YAML 내보내기와 평가 스냅숏. 규칙 원본은 docs/guides/design/config.md 「내보내기」, 평가 스냅숏은
//! docs/guides/design/evaluation.md `config.snapshot.yaml` 문장.

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};

use serde::Serialize;
use serde_json::{Map, Value};

use super::edit::normalize_profile;
use super::emit::{self, Order};
use super::fill::{built_in_config, items};
use super::{Document, Part, Settings};
use crate::apps::AppSet;
use crate::config_file::{
    AnthropicEffort, Config, LlmProviderConfig, LlmProviderType, Price, ReasoningEffort,
    SttProviderConfig, SttProviderType,
};
use crate::de::{is_plaintext, is_secret_name};
use crate::dictionary::{Dictionary, DictionaryLanguage, PackHide, Replacement};
use crate::hotkey::{HotkeyBinding, HotkeyMode};
use crate::load::ConfigSet;
use crate::pipeline::RelayConfig;
use crate::platform::Platform;
use crate::profiles::{Profile, ProfilesFile};
use crate::prompts::{Example, ExampleScope, ExamplesFile, StyleDef, StylesFile};
use crate::redact::{Redacted, mask_url_secrets};
use crate::schema::schema_header;
use crate::secret::SecretRef;
use crate::version::CURRENT_VERSION;

const FORMAT_LINE: &str = "# 형식 설명: talkloft 저장소 docs/guides/design/config.md\n";
const REDACTED: &str = "<redacted>";

/// 내보낸 몫 파일 하나. 쓸 자리는 고른 폴더 아래 `part.file_name()`이다. `Debug`는 `text`를 가린다.
#[derive(Clone, PartialEq, Eq)]
pub struct ExportFile {
    pub part: Part,
    pub text: String,
}

impl fmt::Debug for ExportFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { part, text } = self;
        f.debug_struct("ExportFile")
            .field("part", part)
            .field("text", &Redacted(text))
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportOptions {
    /// 주석으로 쓰는 앱 기본값(녹음 단축키)의 OS.
    pub platform: Platform,
    /// 진단 정보의 설정 사본용(logging.md 「충돌 기록과 진단 정보 내보내기」): API 키 자리로 보이는 이름의 평문 값,
    /// URL의 userinfo·쿼리, 파일 경로(`model_path`, 사용자 이름이 든다)를 가린다. 가린 파일은 다시 가져와도 원래 값이
    /// 되지 않는다.
    pub redact: bool,
}

/// 고른 몫의 저장된 값만 YAML로 쓴다. 기기 설정에서 저장되지 않은 키는 앱 기본값을 주석 줄로 쓴다.
///
/// YAML 몫은 맨 위에 에디터가 JSON Schema 를 찾는 줄과 스키마 파일을 얻는 방법(`schema::schema_header`)을 단다.
/// `prompts/rules.md`는 저장된 본문이 있을 때만 쓰고 머리 주석을 달지 않는다 — 마크다운 본문이라 주석도 내용이 된다.
pub fn export(settings: &Settings, parts: &[Part], options: &ExportOptions) -> Vec<ExportFile> {
    let mut files = Vec::new();
    for &part in Part::ALL.iter().filter(|part| parts.contains(part)) {
        let header = format!(
            "{}# talkloft {} — talkloft에서 내보낸 설정입니다. 수정한 뒤 가져오기로 적용하세요.\n{FORMAT_LINE}{}\n",
            part.file_kind().map(schema_header).unwrap_or_default(),
            part.file_name(),
            if options.redact {
                "# 진단용 사본: API 키 자리의 평문 값, URL의 userinfo·쿼리, 파일 경로를 가렸습니다.\n"
            } else {
                ""
            }
        );
        let text = match part {
            Part::PromptRules => match &settings.prompt_rules {
                Some(rules) if options.redact => mask_url_secrets(rules),
                Some(rules) => rules.clone(),
                None => continue,
            },
            Part::Config => {
                let mut stored = Value::Object(settings.config.clone());
                let mut defaults = Value::Object(built_in_config(options.platform));
                // 내장 기본값의 `stt.language` 는 생략(주 언어 팩을 따름)이라 기본값 맵에 없다. 키를 찾을 수 있게 지금
                // 고른 주 언어 팩이 정하는 값을 기본값 주석으로 쓴다(config.md 「stt.language」).
                if let Some(Value::Object(stt)) = defaults.get_mut("stt") {
                    stt.entry("language")
                        .or_insert_with(|| Value::String(pack_stt_language(settings)));
                }
                if options.redact {
                    redact(&mut stored, false);
                    redact(&mut defaults, false);
                }
                document(
                    header,
                    as_map(stored),
                    &config_order(),
                    Some(&as_map(defaults)),
                )
            }
            _ => {
                let mut tree = Value::Object(stored_tree(settings, part));
                if options.redact {
                    redact(&mut tree, false);
                }
                document(header, as_map(tree), &order(part), None)
            }
        };
        files.push(ExportFile { part, text });
    }
    files
}

/// 사전 몫의 `language.primary`(없으면 내장 기본값) 팩의 STT 언어. 이 기기에 없는 팩이면 내장 기본 팩의 것이다.
fn pack_stt_language(settings: &Settings) -> String {
    settings
        .dictionary
        .language
        .get("primary")
        .and_then(Value::as_str)
        .and_then(crate::packs::bundled_pack)
        .map_or_else(
            || crate::packs::default_layer().stt_language.clone(),
            |pack| pack.stt.language.clone(),
        )
}

/// 평가 스냅숏: 실행에 쓴 설정(저장된 값에 앱 기본값을 채운 것)을 몫별 YAML로 쓴다. 내보내기와 달리 기본값까지
/// 채워, 앱 판이 내장 기본값을 바꿔도 두 실행의 차이가 보이게 한다. `config.yaml`의 URL userinfo·쿼리만 가린다
/// (`base_url`에 키를 넣는 서버가 있다). 다른 몫은 그대로다.
pub fn snapshot(set: &ConfigSet) -> Vec<ExportFile> {
    let header = |part: Part| {
        format!(
            "# talkloft {} — 이 실행에 쓴 설정입니다(저장된 값에 앱 기본값을 채운 것).\n{FORMAT_LINE}\n",
            part.file_name()
        )
    };
    let mut files = Vec::new();
    for part in Part::ALL {
        let value = match part {
            Part::Config => {
                let mut value = to_value(&set.config);
                mask_strings(&mut value);
                value
            }
            Part::Profiles => to_value(&set.profiles),
            Part::Dictionary => to_value(&set.dictionary),
            Part::PromptStyles => to_value(&set.prompts.styles),
            Part::PromptExamples => to_value(&set.prompts.examples),
            Part::PromptRules => {
                if let Some(rules) = &set.prompts.rules {
                    files.push(ExportFile {
                        part,
                        text: rules.clone(),
                    });
                }
                continue;
            }
            Part::LanguagePacks => unreachable!("Part::ALL 에 없다"),
        };
        let mut map = as_map(value);
        map.insert("version".into(), CURRENT_VERSION.into());
        files.push(ExportFile {
            part,
            text: document(header(part), map, &order(part), None),
        });
    }
    files
}

fn to_value<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("설정 타입은 JSON 으로 바뀐다")
}

fn as_map(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => unreachable!("몫 값은 맵이다"),
    }
}

/// 몫의 저장된 값을 YAML 파일 모양으로(`version` 포함, 항목은 자연 키를 첫 칸에).
fn stored_tree(settings: &Settings, part: Part) -> Document {
    let mut tree = match part {
        Part::Config => settings.config.clone(),
        Part::Profiles => {
            let mut tree = settings.profiles.document.clone();
            let mut profiles = items(&settings.profiles.items, "id");
            for profile in profiles.iter_mut().filter_map(Value::as_object_mut) {
                normalize_profile(profile);
            }
            tree.insert("profiles".into(), profiles.into());
            tree
        }
        Part::Dictionary => {
            let mut tree = Map::new();
            if !settings.dictionary.language.is_empty() {
                tree.insert(
                    "language".into(),
                    Value::Object(settings.dictionary.language.clone()),
                );
            }
            tree.insert(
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
            tree.insert(
                "replacements".into(),
                items(&settings.dictionary.replacements, "match").into(),
            );
            tree
        }
        Part::PromptStyles => settings.prompt_styles.clone(),
        Part::PromptExamples => settings.prompt_examples.clone(),
        Part::PromptRules => unreachable!("본문 그대로 쓴다"),
        Part::LanguagePacks => unreachable!("YAML 몫 파일이 아니다"),
    };
    tree.insert("version".into(), CURRENT_VERSION.into());
    tree
}

fn document(
    mut header: String,
    mut tree: Map<String, Value>,
    order: &Order,
    defaults: Option<&Map<String, Value>>,
) -> String {
    let version = tree.remove("version").unwrap_or(CURRENT_VERSION.into());
    let _ = writeln!(header, "version: {version}");
    let mut body = String::new();
    emit::map(&mut body, &tree, Some(order), defaults, 0);
    if !body.is_empty() {
        header.push('\n');
        header.push_str(&body);
    }
    header
}

/// 진단 사본의 가림(logging.md): API 키 자리로 보이는 이름 아래의 참조가 아닌 스칼라와, 모든 문자열 속 URL의
/// userinfo·쿼리.
fn redact(value: &mut Value, under_secret: bool) {
    match value {
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                // 경로 가림 규칙: 사용자 이름이 들 수 있는 파일 경로는 로그(`Debug`)와 진단 정보에 싣지 않는다.
                // 사용자 앞에 바로 보이는 오류 위치에는 싣는다(redact.rs 머리).
                if key == "model_path" && child.is_string() {
                    *child = Value::String(REDACTED.into());
                    continue;
                }
                redact(child, under_secret || is_secret_name(key));
            }
        }
        Value::Array(items) => {
            for item in items {
                redact(item, under_secret);
            }
        }
        _ if under_secret && is_plaintext(value) => *value = Value::String(REDACTED.into()),
        Value::String(text) => *text = mask_url_secrets(text),
        _ => {}
    }
}

fn mask_strings(value: &mut Value) {
    match value {
        Value::Object(map) => map.values_mut().for_each(mask_strings),
        Value::Array(items) => items.iter_mut().for_each(mask_strings),
        Value::String(text) => *text = mask_url_secrets(text),
        _ => {}
    }
}

// --- 스키마 순서 표본 --------------------------------------------------------------
// 표본의 Option 칸은 모두 채운다. 비어 있으면(`null`) 그 아래 순서를 알 수 없다. 맵 칸에는 키 `*` 항목 하나를 둔다.

fn binding() -> HotkeyBinding {
    HotkeyBinding::new("x", HotkeyMode::Hybrid)
}

fn config_order() -> Order {
    let mut sample = Config::for_platform(Platform::MacOs);
    let hotkeys = &mut sample.hotkeys;
    for slot in [
        &mut hotkeys.record,
        &mut hotkeys.cancel,
        &mut hotkeys.preview_once,
        &mut hotkeys.finish_recording,
        &mut hotkeys.paste_last,
        &mut hotkeys.retry_last,
        &mut hotkeys.fix_last,
        &mut hotkeys.edit_selection,
        &mut hotkeys.panel_edit_all,
        &mut hotkeys.panel_edit_selection,
        &mut hotkeys.panel_respeak,
    ] {
        *slot = Some(binding());
    }
    hotkeys.profiles = BTreeMap::from([("*".to_owned(), Some(binding()))]);
    sample.stt.language = Some(Some("x".into()));
    sample.stt.remote = Some("x".into());
    sample.stt.providers = BTreeMap::from([(
        "*".to_owned(),
        SttProviderConfig {
            kind: SttProviderType::TranscribeCpp,
            model: Some("x".into()),
            model_path: Some("x".into()),
            quant: Some("x".into()),
            device: Some(Default::default()),
            timeout_ms: Some(1),
            base_url: Some("x".into()),
            api_key: Some(SecretRef::Keychain("x".into())),
            vocabulary: Some(true),
            language: Some("x".into()),
            zero_retention: Some(true),
        },
    )]);
    sample.logging.content_debug_until = Some("x".into());
    sample.llm.providers = BTreeMap::from([(
        "*".to_owned(),
        LlmProviderConfig {
            kind: LlmProviderType::OpenaiCompatible,
            base_url: Some("x".into()),
            model: "x".into(),
            api_key: Some(SecretRef::Keychain("x".into())),
            timeout_ms: Some(1),
            effort: Some(AnthropicEffort::Low),
            reasoning_effort: Some(ReasoningEffort::Low),
        },
    )]);
    sample.pipeline.relay = Some("x".into());
    sample.pipeline.relays = BTreeMap::from([(
        "*".to_owned(),
        RelayConfig {
            base_url: "x".into(),
            token: SecretRef::Keychain("x".into()),
            timeout_ms: Some(1),
            finish_timeout_ms: Some(1),
            opus_kbps: Some(1),
        },
    )]);
    sample.history.retention_days = Some(1);
    sample.stats.prices = BTreeMap::from([(
        "*".to_owned(),
        Price {
            input_per_mtok: 1.0,
            output_per_mtok: 1.0,
            currency: Some("x".into()),
        },
    )]);
    Order::of(&sample)
}

fn order(part: Part) -> Order {
    match part {
        Part::Config => config_order(),
        Part::Profiles => {
            let mut profile: Profile = serde_json::from_value(serde_json::json!({ "id": "x" }))
                .expect("id 만 있는 프로필");
            profile.name = Some("x".into());
            profile.hotkey = Some(binding());
            profile.stt.provider = Some("x".into());
            profile.stt.mode = Some(Default::default());
            profile.stt.remote = Some("x".into());
            profile.language.primary = Some("x".into());
            profile.language.mixed = Some(vec!["x".into()]);
            profile.stt.language = Some(Some("x".into()));
            profile.pipeline.mode = Some(Default::default());
            profile.llm.chain = Some(vec!["x".into()]);
            profile.llm.command_chain = Some(vec!["x".into()]);
            profile.llm.style = Some("x".into());
            profile.llm.instructions = Some("x".into());
            profile.display.color = Some("x".into());
            profile.display.icon = Some("x".into());
            profile.context.exclude_apps = AppSet::default();
            profile.output.paste_keys = Some("x".into());
            Order::of(&ProfilesFile {
                version: CURRENT_VERSION,
                default: Some("x".into()),
                profiles: vec![profile],
            })
        }
        Part::Dictionary => Order::of(&Dictionary {
            version: CURRENT_VERSION,
            language: DictionaryLanguage {
                primary: "x".into(),
                mixed: vec!["x".into()],
                pack_dictionary: true,
                hide: PackHide {
                    vocabulary: vec!["x".into()],
                    replacements: vec!["x".into()],
                },
            },
            vocabulary: vec!["x".into()],
            replacements: vec![Replacement {
                pattern: "x".into(),
                to: "x".into(),
                regex: false,
                particles: true,
            }],
        }),
        Part::PromptStyles => Order::of(&StylesFile {
            version: CURRENT_VERSION,
            styles: BTreeMap::from([(
                "*".to_owned(),
                StyleDef {
                    base: Some("x".into()),
                    extra_rules: vec!["x".into()],
                },
            )]),
        }),
        Part::PromptExamples => Order::of(&ExamplesFile {
            version: CURRENT_VERSION,
            examples: vec![Example {
                id: "x".into(),
                scope: ExampleScope {
                    style: Some("x".into()),
                    profile: Some("x".into()),
                },
                input: "x".into(),
                output: "x".into(),
                source: Some("x".into()),
            }],
        }),
        Part::PromptRules | Part::LanguagePacks => Order::default(),
    }
}
