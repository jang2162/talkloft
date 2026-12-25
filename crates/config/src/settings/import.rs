//! YAML 가져오기: 몫 파일을 읽어 값으로 바꾸고, 지금 값에 얹어 검증하고, 미리보기를 만든다.
//!
//! 규칙 원본은 docs/guides/design/config.md 「가져오기」. 결과는 「새 값 + 미리보기 + 경고」이고 쓰기는 쓰기 경로가
//! 한다. 쓰기 경로가 트랜잭션 안에서 다시 읽은 값에 얹을 수 있도록 바꿀 것([`Change`])도 함께 돌려준다.

use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde_json::Value;

use super::fill::{PartContexts, Plan, check};
use super::preview::{Preview, preview};
use super::{Change, DictionaryValue, Document, Entry, Part, PartValue, ProfilesValue, Settings};
use crate::config_file::Config;
use crate::de::{FileContext, ParsedFile, read_typed};
use crate::diagnostic::{Diagnostic, DiagnosticKind, Diagnostics, KeyPath, Segment, Severity};
use crate::dictionary::Dictionary;
use crate::platform::Platform;
use crate::profiles::ProfilesFile;
use crate::prompts::{ExamplesFile, StylesFile};
use crate::redact::Redacted;
use crate::validate;
use crate::version::FileKind;

/// 가져올 파일 하나. 몫은 파일 이름으로 정한다([`read_import_files`]). `Debug`는 `text`를 가린다.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportFile {
    pub part: Part,
    /// 진단에 보일 경로.
    pub path: PathBuf,
    pub text: String,
}

// 경로도 가린다(redact.rs 머리의 경로 규칙): 사용자가 고른 파일 경로에는 사용자 이름이 든다. 진단(`Diagnostic::file`)은
// 사용자 앞에 바로 보이는 오류 위치라 경로를 그대로 싣는다.
impl fmt::Debug for ImportFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { part, path, text } = self;
        f.debug_struct("ImportFile")
            .field("part", part)
            .field("path", &Redacted(&path.to_string_lossy()))
            .field("text", &Redacted(text))
            .finish()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ImportMode {
    /// 그 몫 전체를 파일 내용으로 바꾼다. 항목 몫은 파일에 없는 항목을 지운다.
    #[default]
    Replace,
    /// 프로필과 사전만. 자연 키로 합치고 지우지 않는다.
    Merge,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ImportOptions {
    pub mode: ImportMode,
    /// 내장 기본값(녹음 단축키)과 단축키 겹침 검사의 기준 OS.
    pub platform: Platform,
    /// `model_path`의 `~`를 펼칠 홈 폴더. 없으면 `~`로 시작하는 경로는 오류다.
    pub home: Option<PathBuf>,
}

impl fmt::Debug for ImportOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            mode,
            platform,
            home,
        } = self;
        let home = home.as_ref().map(|home| home.to_string_lossy());
        f.debug_struct("ImportOptions")
            .field("mode", mode)
            .field("platform", platform)
            .field("home", &home.as_deref().map(Redacted))
            .finish()
    }
}

impl ImportOptions {
    /// 이 프로세스의 홈 폴더를 쓴다.
    pub fn new(mode: ImportMode, platform: Platform) -> Self {
        Self {
            mode,
            platform,
            home: std::env::home_dir(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    /// 쓰기 경로가 트랜잭션 안에서 다시 읽은 값에 얹을 바꿀 것.
    pub change: Change,
    /// 지금 값에 `change`를 얹은 결과. 검증을 통과했다.
    pub settings: Settings,
    pub preview: Preview,
    /// 모르는 키, 새 `version`, 사전 중복 등. 쓰고 알린다.
    pub warnings: Vec<Diagnostic>,
}

fn error(file: &Path, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        severity: Severity::Error,
        kind: DiagnosticKind::General,
        file: file.to_path_buf(),
        location: None,
        path: KeyPath::root(),
        message: message.into(),
    }
}

/// 고른 경로를 몫 파일로 읽는다. 파일은 이름으로 몫을 알고, 폴더는 그 안의 몫 파일 이름(`prompts/` 포함)을 고른
/// 것으로 본다. 모르는 이름, 몫 파일이 없는 폴더, 같은 몫의 파일 둘은 오류다.
pub fn read_import_files(paths: &[PathBuf]) -> Result<Vec<ImportFile>, Diagnostics> {
    let mut files = Vec::new();
    let mut errors = Vec::new();
    for path in paths {
        if path.is_dir() {
            let mut found = false;
            for part in Part::ALL {
                let candidate = path.join(part.file_name());
                if candidate.is_file() {
                    found = true;
                    read_one(part, &candidate, &mut files, &mut errors);
                }
            }
            if !found {
                errors.push(error(path, "이 폴더에는 가져올 설정 파일이 없습니다"));
            }
            continue;
        }
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        match name.as_deref().and_then(Part::from_file_name) {
            Some(part) => read_one(part, path, &mut files, &mut errors),
            None => errors.push(error(
                path,
                format!(
                    "설정 파일 이름이 아닙니다. {} 중 하나여야 합니다",
                    Part::ALL.map(|part| part.file_name()).join(", ")
                ),
            )),
        }
    }
    errors.extend(duplicate_parts(&files));
    if errors.is_empty() {
        Ok(files)
    } else {
        Err(Diagnostics(errors))
    }
}

fn read_one(part: Part, path: &Path, files: &mut Vec<ImportFile>, errors: &mut Vec<Diagnostic>) {
    match fs::read_to_string(path) {
        Ok(text) => files.push(ImportFile {
            part,
            path: path.to_path_buf(),
            text,
        }),
        Err(source) => errors.push(error(path, format!("읽지 못했습니다: {source}"))),
    }
}

fn duplicate_parts(files: &[ImportFile]) -> Vec<Diagnostic> {
    let mut seen = HashSet::new();
    files
        .iter()
        .filter(|file| !seen.insert(file.part))
        .map(|file| {
            error(
                &file.path,
                format!(
                    "`{}` 항목의 파일을 둘 이상 선택했습니다",
                    file.part.file_name()
                ),
            )
        })
        .collect()
}

/// 파일 하나를 읽은 결과.
struct Parsed {
    part: Part,
    context: FileContext,
    /// 저장할 값(모르는 키·`version`을 빼고 `~`를 펼친 것).
    value: PartValue,
    /// 합치기 때 파일만으로 돌릴 몫별 검증을 위한 타입 값.
    typed: Typed,
}

enum Typed {
    Profiles(ProfilesFile),
    Dictionary(Dictionary),
    Other,
}

/// 몫 파일들을 값으로 바꾸고 지금 값의 나머지 몫과 함께 검증한다. 오류가 하나라도 있으면 아무것도 바꾸지 않은 채
/// 모든 진단을 돌려준다.
pub fn import(
    files: &[ImportFile],
    current: &Settings,
    options: &ImportOptions,
) -> Result<Imported, Diagnostics> {
    let mut diagnostics = duplicate_parts(files);
    if options.mode == ImportMode::Merge {
        for file in files.iter().filter(|file| !file.part.can_merge()) {
            diagnostics.push(error(
                &file.path,
                "병합은 프로필(profiles.yaml)과 사전(dictionary.yaml)만 쓸 수 있습니다. 이 항목은 덮어쓰기로 가져오세요",
            ));
        }
    }
    if !diagnostics.is_empty() {
        return Err(Diagnostics(diagnostics));
    }

    let mut parsed = Vec::new();
    let mut unreadable = false;
    for file in files {
        match parse(file, options.home.as_deref(), &mut diagnostics) {
            Some(file) => parsed.push(file),
            None => unreadable = true,
        }
    }

    let merge = options.mode == ImportMode::Merge;
    let mut assembled = current.clone();
    let mut contexts = PartContexts::stored();
    let mut plan_parts: HashSet<Part> = HashSet::new();
    for file in &parsed {
        if merge {
            assembled
                .apply(&merge_change(std::slice::from_ref(&file.value)))
                .expect("합치기는 실패하지 않는다");
            validate_merged_file(file, &assembled, options.platform, &mut diagnostics);
            continue;
        }
        assembled.set_part(file.value.clone());
        plan_parts.insert(file.part);
        let context = file.context.clone();
        match file.part {
            Part::Config => contexts.config = context,
            Part::Profiles => contexts.profiles = context,
            Part::Dictionary => contexts.dictionary = context,
            Part::PromptStyles => contexts.styles = context,
            Part::PromptExamples => contexts.examples = context,
            Part::PromptRules | Part::LanguagePacks => {}
        }
    }

    // 읽지 못한 파일이 있으면 파일 간 검증은 건너뛰고 읽은 파일의 몫별 검증만 한다(config.md 「검증과 오류 위치」).
    // 합친 몫은 파일만으로 이미 검증했다. 가져오지 않은 몫도 설정 전체를 보는 검증에 들어간다(그 몫의 문제도 알린다).
    let validate_part = |part: Part| {
        if unreadable {
            plan_parts.contains(&part)
        } else {
            !(merge && files.iter().any(|f| f.part == part))
        }
    };
    let plan = Plan {
        contexts,
        config: validate_part(Part::Config),
        profiles: validate_part(Part::Profiles),
        dictionary: validate_part(Part::Dictionary),
        styles: validate_part(Part::PromptStyles),
        examples: validate_part(Part::PromptExamples),
        cross: !unreadable,
    };
    let loaded = check(&assembled, options.platform, plan, diagnostics)?;

    let values: Vec<PartValue> = parsed.into_iter().map(|file| dedupe(file.value)).collect();
    let change = if merge {
        merge_change(&values)
    } else {
        Change::ReplaceParts(values)
    };
    let mut settings = current.clone();
    settings
        .apply(&change)
        .expect("몫 바꾸기와 합치기는 실패하지 않는다");
    let parts: Vec<Part> = files.iter().map(|file| file.part).collect();
    Ok(Imported {
        preview: preview(current, &settings, &parts),
        change,
        settings,
        warnings: loaded.warnings,
    })
}

fn merge_change(values: &[PartValue]) -> Change {
    let mut profiles = None;
    let mut dictionary = None;
    for value in values {
        match value {
            PartValue::Profiles(value) => profiles = Some(value.clone()),
            PartValue::Dictionary(value) => {
                dictionary = Some(match dedupe(PartValue::Dictionary(value.clone())) {
                    PartValue::Dictionary(value) => value,
                    _ => unreachable!(),
                })
            }
            _ => {}
        }
    }
    Change::MergeItems {
        profiles,
        dictionary,
    }
}

/// 합치기: 파일만으로 몫별 검증을 하되, 파일의 `default`는 합친 목록에서 찾는다(지금 값의 프로필을 가리켜도 된다).
fn validate_merged_file(
    file: &Parsed,
    merged: &Settings,
    platform: Platform,
    out: &mut Vec<Diagnostic>,
) {
    match &file.typed {
        Typed::Profiles(profiles) => {
            let mut alone = profiles.clone();
            if let Some(default) = &alone.default
                && merged
                    .profiles
                    .items
                    .iter()
                    .any(|item| item.key == *default)
            {
                alone.default = None;
            }
            validate::profiles(&alone, platform, &file.context, out);
        }
        Typed::Dictionary(dictionary) => {
            validate::dictionary(
                &mut dictionary.clone(),
                &merged.language_packs,
                &file.context,
                out,
            );
        }
        Typed::Other => {}
    }
}

/// 같은 자연 키가 다시 나오면 앞의 것만 남긴다. 사전 검증이 그 자리에 경고를 낸다.
fn dedupe(value: PartValue) -> PartValue {
    match value {
        PartValue::Dictionary(mut dictionary) => {
            let mut terms = HashSet::new();
            dictionary
                .vocabulary
                .retain(|term| terms.insert(term.clone()));
            let mut matches = HashSet::new();
            dictionary
                .replacements
                .retain(|entry| matches.insert(entry.key.clone()));
            PartValue::Dictionary(dictionary)
        }
        other => other,
    }
}

fn parse(file: &ImportFile, home: Option<&Path>, out: &mut Vec<Diagnostic>) -> Option<Parsed> {
    let Some(kind) = file.part.file_kind() else {
        return Some(Parsed {
            part: file.part,
            context: FileContext {
                path: file.path.clone(),
                spans: Default::default(),
            },
            value: PartValue::PromptRules(Some(file.text.clone())),
            typed: Typed::Other,
        });
    };
    let parsed = match kind {
        FileKind::Config => typed::<Config>(kind, file, out).map(|(p, _)| (p, Typed::Other)),
        FileKind::Profiles => {
            typed::<ProfilesFile>(kind, file, out).map(|(p, v)| (p, Typed::Profiles(v)))
        }
        FileKind::Dictionary => {
            typed::<Dictionary>(kind, file, out).map(|(p, v)| (p, Typed::Dictionary(v)))
        }
        FileKind::Styles => typed::<StylesFile>(kind, file, out).map(|(p, _)| (p, Typed::Other)),
        FileKind::Examples => {
            typed::<ExamplesFile>(kind, file, out).map(|(p, _)| (p, Typed::Other))
        }
    };
    let ((context, mut raw), typed) = parsed?;
    if kind == FileKind::Config {
        expand_model_paths(&mut raw, home, &context, out);
    }
    let Value::Object(mut document) = raw else {
        unreachable!("최상위가 맵인지는 `version` 확인이 봤다")
    };
    document.remove("version");
    let value = match file.part {
        Part::Config => PartValue::Config(document),
        Part::Profiles => {
            let items = take_items(&mut document, "profiles", "id");
            PartValue::Profiles(ProfilesValue { document, items })
        }
        Part::Dictionary => {
            let vocabulary = match document.remove("vocabulary") {
                Some(Value::Array(terms)) => terms
                    .into_iter()
                    .filter_map(|term| term.as_str().map(str::to_owned))
                    .collect(),
                _ => Vec::new(),
            };
            let replacements = take_items(&mut document, "replacements", "match");
            // `language:` 은 타입 읽기가 맵인지 봤다. `null` 이나 빈 맵은 「정하지 않음」이라 행이 없다.
            let language = match document.remove("language") {
                Some(Value::Object(language)) => language,
                _ => Document::new(),
            };
            PartValue::Dictionary(DictionaryValue {
                language,
                vocabulary,
                replacements,
            })
        }
        Part::PromptStyles => PartValue::PromptStyles(document),
        Part::PromptExamples => PartValue::PromptExamples(document),
        Part::PromptRules => unreachable!("위에서 돌려줬다"),
        Part::LanguagePacks => unreachable!("파일 이름으로 고를 수 없다(Part::ALL 에 없다)"),
    };
    Some(Parsed {
        part: file.part,
        context,
        value,
        typed,
    })
}

/// 파일을 그 몫의 타입으로 읽어 타입·문법 오류와 모르는 키를 찾는다. 저장할 값은 모르는 키를 뺀 값 트리다.
fn typed<T: DeserializeOwned>(
    kind: FileKind,
    file: &ImportFile,
    out: &mut Vec<Diagnostic>,
) -> Option<((FileContext, Value), T)> {
    match read_typed::<T>(kind, &file.path, &file.text) {
        Ok(ParsedFile {
            value,
            context,
            mut warnings,
            mut raw,
            unknown,
        }) => {
            out.append(&mut warnings);
            for path in &unknown {
                remove_path(&mut raw, path);
            }
            Some(((context, raw), value))
        }
        Err(mut errors) => {
            out.append(&mut errors);
            None
        }
    }
}

/// 목록 몫을 꺼내 (자연 키, 나머지) 항목으로 바꾼다. 타입 읽기가 모양을 이미 확인했다.
fn take_items(document: &mut Document, list: &str, key_name: &str) -> Vec<Entry> {
    let Some(Value::Array(items)) = document.remove(list) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|item| match item {
            Value::Object(mut body) => {
                let key = match body.remove(key_name) {
                    Some(Value::String(key)) => key,
                    _ => return None,
                };
                Some(Entry { key, body })
            }
            _ => None,
        })
        .collect()
}

/// 모르는 키 하나를 값에서 뺀다. 부모는 남긴다(`output: { mdoe: auto }` → `output: {}`).
fn remove_path(value: &mut Value, path: &KeyPath) {
    let Some((last, parents)) = path.segments().split_last() else {
        return;
    };
    let mut node = value;
    for segment in parents {
        let next = match segment {
            Segment::Key(key) => node.get_mut(key.as_str()),
            Segment::Index(index) => node.get_mut(*index),
        };
        match next {
            Some(next) => node = next,
            None => return,
        }
    }
    if let (Segment::Key(key), Value::Object(map)) = (last, node) {
        map.remove(key);
    }
}

/// `stt.providers.*.model_path`의 맨 앞 `~`(`~`, `~/…`)를 홈 폴더로 펼친다. 상대 경로는 그대로 두고
/// 검증(`validate::config`)이 거부한다.
fn expand_model_paths(
    raw: &mut Value,
    home: Option<&Path>,
    context: &FileContext,
    out: &mut Vec<Diagnostic>,
) {
    let Some(providers) = raw
        .get_mut("stt")
        .and_then(|stt| stt.get_mut("providers"))
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    for (id, provider) in providers {
        let Some(slot) = provider.get_mut("model_path") else {
            continue;
        };
        let Some(path) = slot.as_str() else { continue };
        let Some(rest) = path.strip_prefix('~') else {
            continue;
        };
        let rest = match rest.chars().next() {
            None => "",
            Some('/' | '\\') => &rest[1..],
            // `~user/…`는 펼치지 않는다. 상대 경로라 검증이 거부한다.
            Some(_) => continue,
        };
        let key = KeyPath::root()
            .key("stt")
            .key("providers")
            .key(id.clone())
            .key("model_path");
        match home {
            Some(home) => {
                let expanded = if rest.is_empty() {
                    home.to_path_buf()
                } else {
                    home.join(rest)
                };
                *slot = Value::String(expanded.to_string_lossy().into_owned());
            }
            None => out.push(context.at_value(
                Severity::Error,
                key,
                "홈 폴더를 알 수 없어 `~`를 펼치지 못했습니다. 절대 경로를 사용하세요".to_owned(),
            )),
        }
    }
}
