//! 타입으로 읽은 뒤의 검증. 규칙 원본은 docs/guides/design/config.md 「config.yaml」 규칙 목록과
//! hotkeys-profiles.md. 파일 하나 안에서 볼 수 있는 규칙은 파일별 함수에, 다른 파일을
//! 봐야 하는 규칙은 `cross`에 둔다.

use std::collections::{BTreeSet, HashSet};

use crate::config_file::{Config, LlmProviderType, RAW_PROVIDER};
use crate::de::FileContext;
use crate::diagnostic::{Diagnostic, KeyPath, Severity};
use crate::dictionary::Dictionary;
use crate::hotkey::HotkeyBinding;
use crate::load::{ConfigSet, Contexts};
use crate::profiles::ProfilesFile;
use crate::prompts::{BUILTIN_STYLES, ExamplesFile, StylesFile};

struct Sink<'a> {
    context: &'a FileContext,
    out: &'a mut Vec<Diagnostic>,
}

impl Sink<'_> {
    fn error(&mut self, path: KeyPath, message: impl Into<String>) {
        self.out
            .push(self.context.at_value(Severity::Error, path, message.into()));
    }

    fn warn(&mut self, path: KeyPath, message: impl Into<String>) {
        self.out.push(
            self.context
                .at_value(Severity::Warning, path, message.into()),
        );
    }

    fn error_at_key(&mut self, path: KeyPath, message: impl Into<String>) {
        self.out
            .push(self.context.at_key(Severity::Error, path, message.into()));
    }

    fn warn_at_key(&mut self, path: KeyPath, message: impl Into<String>) {
        self.out
            .push(self.context.at_key(Severity::Warning, path, message.into()));
    }
}

fn root() -> KeyPath {
    KeyPath::root()
}

// --- config.yaml ---------------------------------------------------------------

pub(crate) fn config(config: &Config, context: &FileContext, out: &mut Vec<Diagnostic>) {
    let mut sink = Sink { context, out };

    let stt = root().key("stt");
    if !config.stt.providers.contains_key(&config.stt.default) {
        sink.error(
            stt.key("default"),
            format!(
                "STT 제공자 `{}`가 `stt.providers`에 없다",
                config.stt.default
            ),
        );
    }
    for (id, provider) in &config.stt.providers {
        if provider.model.is_some() == provider.model_path.is_some() {
            sink.error(
                stt.key("providers").key(id.clone()),
                "`model`(카탈로그 ID)과 `model_path` 중 하나만 쓴다",
            );
        }
    }

    let llm = root().key("llm");
    for (id, provider) in &config.llm.providers {
        let path = llm.key("providers").key(id.clone());
        if id == RAW_PROVIDER {
            sink.error_at_key(
                path.clone(),
                "`raw`는 체인 끝에 자동으로 붙는 원문 폴백의 이름이라 제공자 ID로 쓸 수 없다",
            );
        }
        if provider.kind == LlmProviderType::OpenaiCompatible && provider.base_url.is_none() {
            sink.error(path, "`openai_compatible` 제공자에는 `base_url`이 필요하다");
        }
    }
    check_chain(
        &mut sink,
        &llm.key("chain"),
        &config.llm.chain,
        &config.llm.providers.keys().collect(),
    );

    for id in config.stats.prices.keys() {
        if !config.llm.providers.contains_key(id) {
            sink.warn_at_key(
                root().key("stats").key("prices").key(id.clone()),
                format!("LLM 제공자 `{id}`가 `llm.providers`에 없어 이 단가는 쓰이지 않는다"),
            );
        }
    }

    let hotkeys = root().key("hotkeys");
    for (id, binding) in &config.hotkeys.profiles {
        check_keys(
            &mut sink,
            hotkeys.key("profiles").key(id.clone()),
            binding.as_ref(),
        );
    }
    let globals = global_hotkeys(config);
    for (path, binding) in &globals {
        check_keys(&mut sink, path.clone(), Some(binding));
    }
    let mut seen = Vec::new();
    for (path, binding) in globals {
        if let Some(Ok(canonical)) = binding.canonical_keys() {
            report_collision(
                &mut seen,
                canonical,
                Owner::config(path),
                |path, message| {
                    sink.error(path, message);
                },
            );
        }
    }
}

/// 전역 단축키 목록. 순서는 겹침 오류를 어느 쪽에 붙일지 정한다(앞에 나온 것이 기준).
fn global_hotkeys(config: &Config) -> Vec<(KeyPath, &HotkeyBinding)> {
    let hotkeys = &config.hotkeys;
    let base = root().key("hotkeys");
    [
        ("record", &hotkeys.record),
        ("cancel", &hotkeys.cancel),
        ("paste_last", &hotkeys.paste_last),
        ("retry_last", &hotkeys.retry_last),
        ("fix_last", &hotkeys.fix_last),
        ("edit_selection", &hotkeys.edit_selection),
    ]
    .into_iter()
    .filter_map(|(name, binding)| binding.as_ref().map(|b| (base.key(name), b)))
    .collect()
}

fn check_keys(sink: &mut Sink<'_>, path: KeyPath, binding: Option<&HotkeyBinding>) {
    if let Some(Err(error)) = binding.and_then(HotkeyBinding::canonical_keys) {
        sink.error(path, error.to_string());
    }
}

fn check_chain(sink: &mut Sink<'_>, path: &KeyPath, chain: &[String], defined: &BTreeSet<&String>) {
    let mut seen = HashSet::new();
    for (i, id) in chain.iter().enumerate() {
        let item = path.index(i);
        if id == RAW_PROVIDER {
            sink.error(item, "`raw`는 체인 끝에 자동으로 붙으므로 적지 않는다");
        } else if !defined.contains(id) {
            sink.error(item, format!("LLM 제공자 `{id}`가 `llm.providers`에 없다"));
        } else if !seen.insert(id) {
            sink.warn(
                item,
                format!("`{id}`가 체인에 두 번 나온다. 두 번째는 시도하지 않는다"),
            );
        }
    }
}

// --- 단축키 겹침 ----------------------------------------------------------------

/// 단축키를 가진 자리. 메시지에 `config.yaml의 hotkeys.record`처럼 보인다.
struct Owner {
    file: &'static str,
    path: KeyPath,
}

impl Owner {
    fn config(path: KeyPath) -> Self {
        Self {
            file: "config.yaml",
            path,
        }
    }

    fn profiles(path: KeyPath) -> Self {
        Self {
            file: "profiles.yaml",
            path,
        }
    }
}

/// 앞에 같은 단축키가 있으면 뒤에 나온 자리에 오류를 붙인다.
fn report_collision(
    seen: &mut Vec<(String, Owner)>,
    canonical: String,
    owner: Owner,
    mut report: impl FnMut(KeyPath, String),
) {
    if let Some((_, first)) = seen.iter().find(|(keys, _)| *keys == canonical) {
        report(
            owner.path.clone(),
            format!(
                "{}의 `{}`와 같은 단축키다. 단축키는 서로 겹치면 안 된다",
                first.file, first.path
            ),
        );
    }
    seen.push((canonical, owner));
}

fn hotkey_collisions(set: &ConfigSet, contexts: &Contexts, out: &mut Vec<Diagnostic>) {
    let mut seen = Vec::new();
    // 전역 단축키끼리의 겹침은 `config`가 이미 보고했다. 여기서는 기준으로만 넣는다.
    for (path, binding) in global_hotkeys(&set.config) {
        if let Some(Ok(canonical)) = binding.canonical_keys() {
            seen.push((canonical, Owner::config(path)));
        }
    }
    let overrides = &set.config.hotkeys.profiles;
    for (i, profile) in set.profiles.profiles.iter().enumerate() {
        if !profile.enabled {
            continue;
        }
        let (owner, context, binding) = match overrides.get(&profile.id) {
            Some(binding) => (
                Owner::config(
                    root()
                        .key("hotkeys")
                        .key("profiles")
                        .key(profile.id.clone()),
                ),
                &contexts.config,
                binding.as_ref(),
            ),
            None => (
                Owner::profiles(root().key("profiles").index(i).key("hotkey")),
                &contexts.profiles,
                profile.hotkey.as_ref(),
            ),
        };
        let Some(Ok(canonical)) = binding.and_then(HotkeyBinding::canonical_keys) else {
            continue;
        };
        report_collision(&mut seen, canonical, owner, |path, message| {
            out.push(context.at_value(Severity::Error, path, message));
        });
    }
}

// --- profiles.yaml -------------------------------------------------------------

pub(crate) fn profiles(file: &ProfilesFile, context: &FileContext, out: &mut Vec<Diagnostic>) {
    let mut sink = Sink { context, out };
    let mut ids = HashSet::new();
    for (i, profile) in file.profiles.iter().enumerate() {
        let path = root().key("profiles").index(i);
        if profile.id.trim().is_empty() {
            sink.error(path.key("id"), "프로필 `id`가 비었다");
        } else if !ids.insert(profile.id.as_str()) {
            sink.error(
                path.key("id"),
                format!(
                    "프로필 `id` `{}`가 이미 있다. `id`는 기록과 동기화의 키라 겹치면 안 된다",
                    profile.id
                ),
            );
        }
        check_keys(&mut sink, path.key("hotkey"), profile.hotkey.as_ref());
        for (j, pattern) in profile.app_match.window_title.iter().enumerate() {
            if let Some(problem) = regex_problem(pattern) {
                sink.error(
                    path.key("match").key("window_title").index(j),
                    format!("정규식으로 읽을 수 없다: {problem}"),
                );
            }
        }
        if let Some(color) = &profile.display.color
            && !is_hex_color(color)
        {
            sink.error(
                path.key("display").key("color"),
                "색은 `#rrggbb` 또는 `#rgb` 형식이어야 한다",
            );
        }
    }
    if let Some(default) = &file.default
        && file.get(default).is_none()
    {
        sink.error(
            root().key("default"),
            format!("기본 프로필 `{default}`가 `profiles`에 없다"),
        );
    }
}

fn is_hex_color(color: &str) -> bool {
    color
        .strip_prefix('#')
        .is_some_and(|hex| matches!(hex.len(), 3 | 6) && hex.chars().all(|c| c.is_ascii_hexdigit()))
}

/// 컴파일에 실패하면 원인 한 줄. regex 오류 문구는 여러 줄이라 마지막 줄(원인)만 쓴다.
fn regex_problem(pattern: &str) -> Option<String> {
    let error = regex::Regex::new(pattern).err()?.to_string();
    let line = error
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim();
    Some(line.trim_start_matches("error: ").to_owned())
}

// --- dictionary.yaml -----------------------------------------------------------

pub(crate) fn dictionary(dict: &Dictionary, context: &FileContext, out: &mut Vec<Diagnostic>) {
    let mut sink = Sink { context, out };
    let mut words = HashSet::new();
    for (i, word) in dict.vocabulary.iter().enumerate() {
        if !words.insert(word.as_str()) {
            sink.warn(root().key("vocabulary").index(i), "같은 용어가 이미 있다");
        }
    }
    let mut patterns = HashSet::new();
    for (i, rule) in dict.replacements.iter().enumerate() {
        let path = root().key("replacements").index(i).key("match");
        if rule.pattern.is_empty() {
            sink.error(path, "`match`가 비었다");
            continue;
        }
        if !patterns.insert(rule.pattern.as_str()) {
            sink.error(
                path,
                "같은 `match`의 규칙이 이미 있다. `match`는 동기화의 키라 겹치면 안 된다",
            );
            continue;
        }
        if rule.regex
            && let Some(problem) = regex_problem(&rule.pattern)
        {
            sink.warn(
                path,
                format!("정규식으로 읽을 수 없어 이 규칙은 건너뛴다: {problem}"),
            );
        }
    }
}

// --- prompts/ -----------------------------------------------------------------

pub(crate) fn styles(file: &StylesFile, context: &FileContext, out: &mut Vec<Diagnostic>) {
    let mut sink = Sink { context, out };
    for (name, style) in &file.styles {
        let Some(base) = &style.base else { continue };
        let path = root().key("styles").key(name.clone()).key("base");
        if BUILTIN_STYLES.contains(&name.as_str()) {
            sink.error(
                path,
                format!("내장 스타일 `{name}`에는 규칙만 더한다. `base`를 쓰지 않는다"),
            );
        } else if !BUILTIN_STYLES.contains(&base.as_str()) {
            sink.error(
                path,
                format!(
                    "`base`는 내장 스타일({}) 중 하나여야 한다",
                    BUILTIN_STYLES.join(", ")
                ),
            );
        }
    }
}

pub(crate) fn examples(file: &ExamplesFile, context: &FileContext, out: &mut Vec<Diagnostic>) {
    let mut sink = Sink { context, out };
    let mut ids = HashSet::new();
    for (i, example) in file.examples.iter().enumerate() {
        let path = root().key("examples").index(i).key("id");
        if example.id.trim().is_empty() {
            sink.error(path, "예시 `id`가 비었다");
        } else if !ids.insert(example.id.as_str()) {
            sink.error(path, format!("예시 `id` `{}`가 이미 있다", example.id));
        }
    }
}

// --- 파일 간 -------------------------------------------------------------------

pub(crate) fn cross(set: &ConfigSet, contexts: &Contexts, out: &mut Vec<Diagnostic>) {
    let stt_ids: BTreeSet<&String> = set.config.stt.providers.keys().collect();
    let llm_ids: BTreeSet<&String> = set.config.llm.providers.keys().collect();

    let mut sink = Sink {
        context: &contexts.profiles,
        out,
    };
    for (i, profile) in set.profiles.profiles.iter().enumerate() {
        let path = root().key("profiles").index(i);
        if let Some(provider) = &profile.stt.provider
            && !stt_ids.contains(provider)
        {
            sink.error(
                path.key("stt").key("provider"),
                format!("STT 제공자 `{provider}`가 config.yaml의 `stt.providers`에 없다"),
            );
        }
        let llm = path.key("llm");
        if let Some(chain) = &profile.llm.chain {
            check_chain(&mut sink, &llm.key("chain"), chain, &llm_ids);
        }
        if let Some(chain) = &profile.llm.command_chain {
            check_chain(&mut sink, &llm.key("command_chain"), chain, &llm_ids);
        }
        if let Some(style) = &profile.llm.style
            && !set.prompts.has_style(style)
        {
            sink.error(
                llm.key("style"),
                format!(
                    "스타일 `{style}`이 없다. 내장 스타일({})이나 prompts/styles.yaml에 정의한 이름을 쓴다",
                    BUILTIN_STYLES.join(", ")
                ),
            );
        }
    }

    let mut sink = Sink {
        context: &contexts.config,
        out: sink.out,
    };
    for id in set.config.hotkeys.profiles.keys() {
        if set.profiles.get(id).is_none() {
            sink.warn_at_key(
                root().key("hotkeys").key("profiles").key(id.clone()),
                format!("프로필 `{id}`가 profiles.yaml에 없어 이 덮어쓰기는 쓰이지 않는다"),
            );
        }
    }

    let mut sink = Sink {
        context: &contexts.examples,
        out: sink.out,
    };
    for (i, example) in set.prompts.examples.examples.iter().enumerate() {
        let scope = root().key("examples").index(i).key("scope");
        if let Some(style) = &example.scope.style
            && !set.prompts.has_style(style)
        {
            sink.warn(
                scope.key("style"),
                format!("스타일 `{style}`이 없어 이 예시는 쓰이지 않는다"),
            );
        }
        if let Some(profile) = &example.scope.profile
            && set.profiles.get(profile).is_none()
        {
            sink.warn(
                scope.key("profile"),
                format!("프로필 `{profile}`이 없어 이 예시는 쓰이지 않는다"),
            );
        }
    }

    hotkey_collisions(set, contexts, sink.out);
}
