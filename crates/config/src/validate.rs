//! 타입으로 읽은 뒤의 검증. 규칙 원본은 docs/guides/design/config.md 「config.yaml」 규칙 목록과
//! hotkeys-profiles.md. 파일 하나 안에서 볼 수 있는 규칙은 파일별 함수에, 다른 파일을
//! 봐야 하는 규칙은 `cross`에 둔다.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use crate::config_file::{Config, LlmProviderType, RAW_PROVIDER};
use crate::de::FileContext;
use crate::diagnostic::{Diagnostic, KeyPath, Severity};
use crate::dictionary::Dictionary;
use crate::hotkey::{
    HotkeyAction, HotkeyBinding, HotkeyOrigin, canonical_keys, typing_key_refusal,
};
use crate::load::{ConfigSet, Contexts};
use crate::profiles::ProfilesFile;
use crate::prompts::{BUILTIN_STYLES, ExamplesFile, StylesFile};
use crate::version::FileKind;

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
        // 상대 경로는 어디를 기준으로 읽느냐(앱·CLI의 작업 폴더, 가져온 파일의 자리)에 따라 다른 파일을 가리킨다(D-27).
        if let Some(path) = &provider.model_path
            && !Path::new(path).is_absolute()
        {
            sink.error(
                stt.key("providers").key(id.clone()).key("model_path"),
                "`model_path`는 절대 경로여야 한다. 가져오는 YAML에서는 맨 앞의 `~`를 홈 폴더로 펼친다",
            );
        }
        if provider.timeout_ms == Some(0) {
            sink.error(
                stt.key("providers").key(id.clone()).key("timeout_ms"),
                "`timeout_ms`는 1 이상이어야 한다(생략하면 기본값)",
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
            sink.error(
                path.clone(),
                "`openai_compatible` 제공자에는 `base_url`이 필요하다",
            );
        }
        // 다른 종류의 칸은 제공자가 읽지 않아 보내지 않는다. 설정한 값이 조용히 무시되지 않게 알린다.
        if provider.kind != LlmProviderType::Anthropic && provider.effort.is_some() {
            sink.error(
                path.key("effort"),
                "`effort`는 `anthropic` 제공자에만 쓴다. `openai_compatible`은 `reasoning_effort`를 쓴다",
            );
        }
        if provider.kind != LlmProviderType::OpenaiCompatible && provider.reasoning_effort.is_some()
        {
            sink.error(
                path.key("reasoning_effort"),
                "`reasoning_effort`는 `openai_compatible` 제공자에만 쓴다. `anthropic`은 `effort`를 쓴다",
            );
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
    let mut seen = Vec::new();
    for hotkey in config.hotkeys.registered() {
        match canonical_keys(&hotkey.keys) {
            Err(error) => sink.error(hotkey.origin.path, error.to_string()),
            Ok(canonical) => {
                // `cancel`은 녹음·처리 중에만 등록되므로 단독 키(`escape`)를 받는다(D-36).
                if hotkey.action != HotkeyAction::Cancel
                    && let Some(reason) = typing_key_refusal(&hotkey.keys)
                {
                    sink.error(hotkey.origin.path.clone(), reason);
                }
                report_collision(&mut seen, canonical, hotkey.origin, |path, message| {
                    sink.error(path, message);
                })
            }
        }
    }
}

/// 프로필 단축키. 늘 등록되므로 입력 키 규칙(D-36)도 건다. 꺼진 프로필도 본다 — 켜는 순간 등록되기 때문이다.
fn check_keys(sink: &mut Sink<'_>, path: KeyPath, binding: Option<&HotkeyBinding>) {
    let Some(keys) = binding.and_then(|b| b.keys.as_deref()) else {
        return;
    };
    if let Err(error) = canonical_keys(keys) {
        sink.error(path, error.to_string());
    } else if let Some(reason) = typing_key_refusal(keys) {
        sink.error(path, reason);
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

/// 앞에 같은 단축키가 있으면 뒤에 나온 자리에 오류를 붙인다.
fn report_collision(
    seen: &mut Vec<(String, HotkeyOrigin)>,
    canonical: String,
    origin: HotkeyOrigin,
    mut report: impl FnMut(KeyPath, String),
) {
    if let Some((_, first)) = seen.iter().find(|(keys, _)| *keys == canonical) {
        report(
            origin.path.clone(),
            format!(
                "{}의 `{}`와 같은 단축키다. 단축키는 서로 겹치면 안 된다",
                first.file.file_name(),
                first.path
            ),
        );
    }
    seen.push((canonical, origin));
}

/// 등록할 단축키 전부(`ConfigSet::hotkeys`)로 겹침을 본다. 전역 단축키끼리의 겹침은
/// `config`가 이미 보고했으므로 여기서는 기준으로만 넣는다.
fn hotkey_collisions(set: &ConfigSet, contexts: &Contexts, out: &mut Vec<Diagnostic>) {
    let mut seen = Vec::new();
    for hotkey in set.hotkeys() {
        // 표기가 틀린 단축키는 파일별 검증이 이미 오류로 보고했다.
        let Ok(canonical) = canonical_keys(&hotkey.keys) else {
            continue;
        };
        if !matches!(hotkey.action, HotkeyAction::Profile(_)) {
            seen.push((canonical, hotkey.origin));
            continue;
        }
        let context = match hotkey.origin.file {
            FileKind::Config => &contexts.config,
            _ => &contexts.profiles,
        };
        report_collision(&mut seen, canonical, hotkey.origin, |path, message| {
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

/// 같은 `match`가 다시 나오면 경고하고 뒤의 규칙을 `dict`에서 뺀다. 사전 쪽 문제는 그 규칙만
/// 건너뛰고 경고한다는 설계(config.md 「dictionary.yaml」)를 따른다 — 중복 하나로 설정 전체를
/// 거부해 마지막 정상 설정으로 돌아가지 않게 하기 위해서다.
pub(crate) fn dictionary(dict: &mut Dictionary, context: &FileContext, out: &mut Vec<Diagnostic>) {
    let mut sink = Sink { context, out };
    let mut words = HashSet::new();
    for (i, word) in dict.vocabulary.iter().enumerate() {
        if !words.insert(word.as_str()) {
            sink.warn(root().key("vocabulary").index(i), "같은 용어가 이미 있다");
        }
    }
    let mut patterns = HashSet::new();
    let mut duplicates = HashSet::new();
    for (i, rule) in dict.replacements.iter().enumerate() {
        let path = root().key("replacements").index(i).key("match");
        if rule.pattern.is_empty() {
            sink.error(path, "`match`가 비었다");
            continue;
        }
        if !patterns.insert(rule.pattern.as_str()) {
            sink.warn(
                path,
                "같은 `match`의 규칙이 이미 있다. 앞의 규칙만 쓰고 이 규칙은 건너뛴다",
            );
            duplicates.insert(i);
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
    let mut index = 0;
    dict.replacements.retain(|_| {
        let keep = !duplicates.contains(&index);
        index += 1;
        keep
    });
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
