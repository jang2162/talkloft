//! 타입으로 읽은 뒤의 검증. 규칙 원본은 docs/guides/design/config.md 「config.yaml」 규칙 목록과
//! hotkeys-profiles.md. 파일 하나 안에서 볼 수 있는 규칙은 파일별 함수에, 다른 파일을
//! 봐야 하는 규칙은 `cross`에 둔다.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use crate::config_file::{
    Config, LlmProviderType, MAX_EDIT_TIMEOUT_MS, RAW_PROVIDER, SttConfig, SttMode, SttProviderType,
};
use crate::de::FileContext;
use crate::diagnostic::{Diagnostic, DiagnosticKind, KeyPath, Severity};
use crate::dictionary::{Dictionary, Replacement};
use crate::hotkey::{
    Chord, DROP_SELECTION_KEYS, HotkeyAction, HotkeyBinding, HotkeyOrigin, Overlap, YieldedTo,
    panel_key_refusal, split_yielded, typing_key_refusal,
};
use crate::load::{ConfigSet, Contexts};
use crate::packs::{self, LanguagePack, MAX_MIXED};
use crate::pipeline::{
    MAX_RELAY_FINISH_TIMEOUT_MS, MAX_RELAY_TIMEOUT_MS, OPUS_KBPS_RANGE, PipelineConfig,
    PipelineMode, RELAY_SECRET_PREFIX, relay_id_problem, relay_url_problem,
};
use crate::platform::Platform;
use crate::profiles::ProfilesFile;
use crate::prompts::{BUILTIN_STYLES, ExamplesFile, StylesFile};
use crate::secret::SecretRef;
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

/// `platform` 이 Android 면 이 기기 STT 모델(`stt.default`)과 전역 단축키를 보지 않고, 원격 방식에 `stt.remote` 가
/// 없어도 오류로 보지 않는다(D-72 「Android 기본 설정」). Android 첫 실행에는 아직 원격 서버가 없고, 그때는 받아쓰기를
/// 시작할 때 「STT 가 없음」으로 막는다(D-75 「시작할 때 막는 것」).
pub(crate) fn config(
    config: &Config,
    platform: Platform,
    context: &FileContext,
    out: &mut Vec<Diagnostic>,
) {
    let mut sink = Sink { context, out };

    android_packages(
        &mut sink,
        &root()
            .key("context")
            .key("exclude_apps")
            .key("android_package"),
        &config.context.exclude_apps.android_package,
    );

    let stt = root().key("stt");
    match config.stt.providers.get(&config.stt.default) {
        _ if !platform.has_local_stt() => {}
        None => sink.error(
            stt.key("default"),
            format!(
                "STT 제공자 `{}`가 `stt.providers`에 없습니다",
                config.stt.default
            ),
        ),
        Some(provider) if provider.kind != SttProviderType::TranscribeCpp => sink.error(
            stt.key("default"),
            "`stt.default`는 이 기기 모델(`transcribe_cpp`) 제공자여야 합니다. 원격 서버는 `stt.remote`와 `stt.mode`로 지정하세요",
        ),
        Some(_) => {}
    }
    for (id, provider) in &config.stt.providers {
        let path = stt.key("providers").key(id.clone());
        match provider.kind {
            SttProviderType::TranscribeCpp => {
                if provider.model.is_some() == provider.model_path.is_some() {
                    sink.error(
                        path.clone(),
                        "`model`(카탈로그 ID)과 `model_path` 중 하나만 사용하세요",
                    );
                }
                for (key, present) in [
                    ("base_url", provider.base_url.is_some()),
                    ("api_key", provider.api_key.is_some()),
                    ("vocabulary", provider.vocabulary.is_some()),
                ] {
                    if present {
                        sink.error(
                            path.key(key),
                            format!(
                                "`{key}`는 원격 종류(`openai_compatible`·`deepgram`·`elevenlabs`) STT 제공자에만 사용합니다"
                            ),
                        );
                    }
                }
            }
            SttProviderType::OpenaiCompatible => {
                if provider.base_url.is_none() {
                    sink.error(
                        path.clone(),
                        "`openai_compatible` STT 제공자에는 `base_url`이 필요합니다",
                    );
                }
                if provider.model.is_none() {
                    sink.error(
                        path.clone(),
                        "`openai_compatible` STT 제공자에는 `model`(서버의 모델 이름)이 필요합니다",
                    );
                }
            }
            SttProviderType::Deepgram | SttProviderType::Elevenlabs => {
                if provider.api_key.is_none() {
                    sink.error(
                        path.clone(),
                        format!(
                            "`{}` STT 제공자에는 `api_key`(`keychain:` 또는 `env:` 참조)가 필요합니다",
                            provider.kind.as_str()
                        ),
                    );
                }
            }
        }
        if provider.kind.is_remote() {
            for (key, present) in [
                ("model_path", provider.model_path.is_some()),
                ("quant", provider.quant.is_some()),
                ("device", provider.device.is_some()),
            ] {
                if present {
                    sink.error(
                        path.key(key),
                        format!(
                            "`{key}`는 이 기기 모델(`transcribe_cpp`) STT 제공자에만 사용합니다"
                        ),
                    );
                }
            }
        }
        // 그 회사에 없는 키는 바로 거부한다(D-73 「근거」: `type` 을 회사마다 두는 까닭).
        if !provider.kind.is_cloud() && provider.language.is_some() {
            sink.error(
                path.key("language"),
                "`language`는 클라우드(`deepgram`·`elevenlabs`) STT 제공자에만 사용합니다. 요청 언어는 `stt.language`입니다",
            );
        }
        if provider.kind != SttProviderType::Elevenlabs && provider.zero_retention.is_some() {
            sink.error(
                path.key("zero_retention"),
                "`zero_retention`은 `elevenlabs` STT 제공자에만 사용합니다",
            );
        }
        // 상대 경로는 어디를 기준으로 읽느냐(앱·CLI의 작업 폴더, 가져온 파일의 자리)에 따라 다른 파일을 가리킨다(D-27).
        if let Some(model_path) = &provider.model_path
            && !Path::new(model_path).is_absolute()
        {
            sink.error(
                path.key("model_path"),
                "`model_path`는 절대 경로여야 합니다. 가져오는 YAML에서는 맨 앞의 `~`를 홈 폴더로 펼칩니다",
            );
        }
        if provider.timeout_ms == Some(0) {
            sink.error(
                path.key("timeout_ms"),
                "`timeout_ms`는 1 이상이어야 합니다(생략하면 기본값)",
            );
        }
    }
    if let Some(remote) = &config.stt.remote {
        match config.stt.providers.get(remote) {
            None => sink.error(
                stt.key("remote"),
                format!("STT 제공자 `{remote}`가 `stt.providers`에 없습니다"),
            ),
            Some(provider) if !provider.kind.is_remote() => sink.error(
                stt.key("remote"),
                "`stt.remote`는 원격 종류(`openai_compatible`·`deepgram`·`elevenlabs`) STT 제공자여야 합니다",
            ),
            Some(_) => {}
        }
    }
    if let Some(problem) = stt_mode_problem(
        &config.stt,
        platform,
        config.stt.mode,
        config.stt.remote.as_deref(),
        &config.stt.default,
    ) {
        sink.error(stt.key("mode"), problem);
    }

    let llm = root().key("llm");
    for (id, provider) in &config.llm.providers {
        let path = llm.key("providers").key(id.clone());
        if id == RAW_PROVIDER {
            sink.error_at_key(
                path.clone(),
                "`raw`는 체인 끝에 자동으로 붙는 원문 폴백의 이름이라 제공자 ID로 쓸 수 없습니다",
            );
        }
        if provider.kind == LlmProviderType::OpenaiCompatible && provider.base_url.is_none() {
            sink.error(
                path.clone(),
                "`openai_compatible` 제공자에는 `base_url`이 필요합니다",
            );
        }
        // 다른 종류의 칸은 제공자가 읽지 않아 보내지 않는다. 설정한 값이 조용히 무시되지 않게 알린다.
        if provider.kind != LlmProviderType::Anthropic && provider.effort.is_some() {
            sink.error(
                path.key("effort"),
                "`effort`는 `anthropic` 제공자에만 사용합니다. `openai_compatible`은 `reasoning_effort`를 사용합니다",
            );
        }
        if provider.kind != LlmProviderType::OpenaiCompatible && provider.reasoning_effort.is_some()
        {
            sink.error(
                path.key("reasoning_effort"),
                "`reasoning_effort`는 `openai_compatible` 제공자에만 사용합니다. `anthropic`은 `effort`를 사용합니다",
            );
        }
    }
    for (key, value) in [
        ("edit_timeout_ms", config.llm.edit_timeout_ms),
        ("edit_budget_ms", config.llm.edit_budget_ms),
    ] {
        if !(1..=MAX_EDIT_TIMEOUT_MS).contains(&value) {
            sink.error(
                llm.key(key),
                format!("`{key}`는 1 이상 {MAX_EDIT_TIMEOUT_MS} 이하여야 합니다"),
            );
        }
    }
    check_chain(
        &mut sink,
        &llm.key("chain"),
        &config.llm.chain,
        &config.llm.providers.keys().collect(),
    );

    pipeline(&mut sink, &config.pipeline);

    // 절약 시간 식이 타이핑 속도로 나눈다(stats-dashboard.md 「지표」).
    if config.stats.typing_cpm == 0 {
        sink.error_at_key(
            root().key("stats").key("typing_cpm"),
            "`typing_cpm`(분당 글자 수)은 1 이상이어야 합니다",
        );
    }
    for (id, price) in &config.stats.prices {
        for (field, value) in [
            ("input_per_mtok", price.input_per_mtok),
            ("output_per_mtok", price.output_per_mtok),
        ] {
            if !value.is_finite() || value < 0.0 {
                sink.error_at_key(
                    root().key("stats").key("prices").key(id.clone()).key(field),
                    format!("`{field}`는 0 이상의 수여야 합니다"),
                );
            }
        }
    }
    for id in config.stats.prices.keys() {
        if !config.llm.providers.contains_key(id) {
            sink.warn_at_key(
                root().key("stats").key("prices").key(id.clone()),
                format!("LLM 제공자 `{id}`가 `llm.providers`에 없어 이 단가는 쓰이지 않습니다"),
            );
        }
    }

    if platform.has_global_hotkeys() {
        global_hotkeys(&mut sink, config);
        panel_hotkeys(&mut sink, config, platform);
    }

    let vad = root().key("vad");
    for (key, value) in [
        ("pause_ms", config.vad.pause_ms),
        ("max_chunk_ms", config.vad.max_chunk_ms),
    ] {
        if value == 0 {
            sink.error(vad.key(key), "1 이상이어야 합니다");
        }
    }

    if let Some(until) = &config.logging.content_debug_until
        && until.trim().parse::<jiff::Timestamp>().is_err()
    {
        // 앱(runtime)은 읽지 못하는 값을 꺼진 것으로 본다. 설정 전체를 거부할 일은 아니라 경고다.
        sink.warn(
            root().key("logging").key("content_debug_until"),
            "RFC 3339 시각(예: 2026-10-14T15:00:00+09:00)으로 읽을 수 없어 내용 디버그 모드는 꺼진 것으로 처리합니다",
        );
    }
}

/// 기기 전역 단축키(`hotkeys.*`)의 표기·입력 키 규칙·서로 겹침. 전역 단축키가 없는 OS(Android)는 부르지 않는다 —
/// Android 는 그 칸을 읽지 않는다(D-72).
fn global_hotkeys(sink: &mut Sink<'_>, config: &Config) {
    let hotkeys = root().key("hotkeys");
    for (id, binding) in &config.hotkeys.profiles {
        check_keys(
            sink,
            hotkeys.key("profiles").key(id.clone()),
            binding.as_ref(),
        );
    }
    let mut seen = Vec::new();
    // 진 단축키는 등록하지 않으므로 겹침을 보지 않는다. 경고는 프로필 단축키까지 아는 `yielded_hotkeys` 가 낸다.
    let (registered, _) = split_yielded(config.hotkeys.registered());
    for hotkey in registered {
        match Chord::parse(&hotkey.keys) {
            Err(error) => sink.error(hotkey.origin.path, error.to_string()),
            Ok(chord) => {
                // 녹음·처리 중에만 등록되는 것(`cancel` 등)은 단독 키(`escape`)를 받는다(D-36).
                if !hotkey.action.only_while_busy()
                    && let Some(reason) = typing_key_refusal(&hotkey.keys)
                {
                    sink.error(hotkey.origin.path.clone(), reason);
                }
                report_collision(
                    &mut seen,
                    chord,
                    hotkey.origin,
                    |severity, path, message| match severity {
                        Severity::Error => sink.error(path, message),
                        Severity::Warning => sink.warn(path, message),
                    },
                )
            }
        }
    }
}

/// 미리보기 패널 단축키(D-92)의 표기와 받는 키. 겹침은 프로필 단축키까지 아는 `yielded_hotkeys` 가 경고로 낸다.
fn panel_hotkeys(sink: &mut Sink<'_>, config: &Config, platform: Platform) {
    for hotkey in config.hotkeys.panel() {
        let path = hotkey.action.origin().path;
        if let Err(error) = Chord::parse(&hotkey.keys) {
            sink.error(path, error.to_string());
        } else if let Some(reason) = panel_key_refusal(&hotkey.keys, platform) {
            sink.error(path, reason);
        }
    }
}

/// 통합 처리(D-74, config.md 「config.yaml」 규칙). 프로필의 `pipeline.mode` 는 여기서 보지 않는다 — 릴레이 없는 기기에 온
/// `integrated` 프로필은 오류가 아니라 단계별로 처리한다.
fn pipeline(sink: &mut Sink<'_>, pipeline: &PipelineConfig) {
    let path = root().key("pipeline");
    match &pipeline.relay {
        None if pipeline.mode == PipelineMode::Integrated => sink.error(
            path.key("mode"),
            "`integrated` 방식은 `pipeline.relay`(쓸 릴레이 ID)가 필요합니다",
        ),
        Some(id) if !pipeline.relays.contains_key(id) => sink.error(
            path.key("relay"),
            format!("릴레이 `{id}`가 `pipeline.relays`에 없습니다"),
        ),
        _ => {}
    }
    for (id, relay) in &pipeline.relays {
        let at = path.key("relays").key(id.clone());
        if let Some(problem) = relay_id_problem(id) {
            // 경고만 낸다: 이 규칙 전에 들어온 ID 가 있는 설정도 읽고 쓴다(pipeline.rs `relay_id_problem`).
            sink.warn_at_key(at.clone(), problem);
        }
        if let Some(problem) = relay_url_problem(&relay.base_url) {
            sink.error(at.key("base_url"), problem);
        }
        if !matches!(relay.token, SecretRef::Keychain(_)) {
            sink.error(
                at.key("token"),
                format!(
                    "릴레이 토큰은 `keychain:` 참조만 사용합니다(화면이 만드는 이름은 `keychain:{RELAY_SECRET_PREFIX}{id}`)"
                ),
            );
        }
        for (key, value, max) in [
            ("timeout_ms", relay.timeout_ms, MAX_RELAY_TIMEOUT_MS),
            (
                "finish_timeout_ms",
                relay.finish_timeout_ms,
                MAX_RELAY_FINISH_TIMEOUT_MS,
            ),
        ] {
            if let Some(value) = value
                && value > max
            {
                sink.error(
                    at.key(key),
                    format!("`{key}`는 {max} 이하여야 합니다(생략하면 기본값)"),
                );
            }
            if value == Some(0) {
                sink.error(
                    at.key(key),
                    format!("`{key}`는 1 이상이어야 합니다(생략하면 기본값)"),
                );
            }
        }
        if let Some(kbps) = relay.opus_kbps
            && !OPUS_KBPS_RANGE.contains(&kbps)
        {
            sink.error(
                at.key("opus_kbps"),
                format!(
                    "`opus_kbps`는 {}~{} 사이여야 합니다(생략하면 기본값)",
                    OPUS_KBPS_RANGE.start(),
                    OPUS_KBPS_RANGE.end()
                ),
            );
        }
    }
}

/// 방식 `mode`·원격 ID `remote`(프로필 `stt.remote`, 없으면 기기 `stt.remote`)·이 기기 모델 `local`로 고른 경로가
/// 풀리지 않으면 그 이유(D-55·D-73). 원격 방식인데 원격 ID 가 없거나, 원격 경로 이름이 어떤 STT 제공자 ID와 글자까지
/// 같으면(경로 이름으로 체인을 고르므로 그 제공자 하나로 풀린다) 오류다. Android 는 원격 ID 가 없어도 오류로 보지
/// 않는다 — 첫 실행에 서버가 없는 것이 보통이고, 받아쓰기를 시작할 때 막는다(D-75 「시작할 때 막는 것」).
fn stt_mode_problem(
    stt: &SttConfig,
    platform: Platform,
    mode: SttMode,
    remote: Option<&str>,
    local: &str,
) -> Option<String> {
    if !mode.uses_remote() {
        return None;
    }
    if remote.is_none() {
        return platform.has_local_stt().then(|| format!(
            "`{}` 방식은 원격 STT 제공자를 사용합니다. `stt.remote`(또는 프로필 `stt.remote`)에 원격 종류(`openai_compatible`·`deepgram`·`elevenlabs`) 제공자를 지정하세요",
            mode.as_str()
        ));
    }
    let route = stt.route_name_with(mode, remote, local);
    (mode == SttMode::RemoteFirst && stt.providers.contains_key(&route)).then(|| {
        format!(
            "원격 경로 이름 `{route}`가 같은 이름의 STT 제공자와 겹칩니다. 그 제공자의 ID를 변경하세요"
        )
    })
}

/// 프로필 단축키. 늘 등록되므로 입력 키 규칙(D-36)도 건다. 꺼진 프로필도 본다 — 켜는 순간 등록되기 때문이다.
fn check_keys(sink: &mut Sink<'_>, path: KeyPath, binding: Option<&HotkeyBinding>) {
    let Some(keys) = binding.and_then(|b| b.keys.as_deref()) else {
        return;
    };
    if let Err(error) = Chord::parse(keys) {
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
            sink.error(item, "`raw`는 체인 끝에 자동으로 붙으므로 적지 않습니다");
        } else if !defined.contains(id) {
            sink.error(
                item,
                format!("LLM 제공자 `{id}`가 `llm.providers`에 없습니다"),
            );
        } else if !seen.insert(id) {
            sink.warn(
                item,
                format!("`{id}`가 체인에 두 번 나옵니다. 두 번째는 시도하지 않습니다"),
            );
        }
    }
}

// --- 단축키 겹침 ----------------------------------------------------------------

/// 앞에 겹치는 단축키가 있으면 뒤에 나온 자리에 알린다. 함께 눌리면 오류, 수정 키만 쓴 단축키가 다른 단축키의
/// 앞부분이면 경고다(hotkeys-profiles.md 「녹음 단축키 동작 방식」).
fn report_collision(
    seen: &mut Vec<(Chord, HotkeyOrigin)>,
    chord: Chord,
    origin: HotkeyOrigin,
    mut report: impl FnMut(Severity, KeyPath, String),
) {
    // 오류가 경고보다 먼저다: 한 자리에 하나만 알린다.
    let mut found: Option<(Overlap, &HotkeyOrigin)> = None;
    for (other, first) in seen.iter() {
        match chord.overlap(other) {
            Some(Overlap::Same) => {
                found = Some((Overlap::Same, first));
                break;
            }
            Some(Overlap::Prefix) if found.is_none() => found = Some((Overlap::Prefix, first)),
            _ => {}
        }
    }
    if let Some((overlap, first)) = found {
        let (file, path) = (first.file.file_name(), &first.path);
        let (severity, message) = match overlap {
            Overlap::Same => (
                Severity::Error,
                format!(
                    "{file}의 `{path}`와 함께 눌리는 단축키입니다. 단축키는 서로 겹치면 안 됩니다(좌우를 쓰지 않은 수정 키는 왼쪽·오른쪽 키에 모두 맞습니다)"
                ),
            ),
            Overlap::Prefix => (
                Severity::Warning,
                format!(
                    "{file}의 `{path}`와 수정 키가 겹칩니다. 수정 키만 쓴 쪽은 다른 쪽을 누르는 도중에 먼저 눌립니다"
                ),
            ),
        };
        report(severity, origin.path.clone(), message);
    }
    seen.push((chord, origin));
}

/// 등록할 단축키 전부(`ConfigSet::hotkeys`)로 겹침을 본다. 전역 단축키끼리의 겹침은
/// `config`가 이미 보고했으므로 여기서는 기준으로만 넣는다.
fn hotkey_collisions(set: &ConfigSet, contexts: &Contexts, out: &mut Vec<Diagnostic>) {
    let mut seen = Vec::new();
    for hotkey in set.hotkeys() {
        // 표기가 틀린 단축키는 파일별 검증이 이미 오류로 보고했다.
        let Ok(chord) = Chord::parse(&hotkey.keys) else {
            continue;
        };
        if !matches!(hotkey.action, HotkeyAction::Profile(_)) {
            seen.push((chord, hotkey.origin));
            continue;
        }
        let context = match hotkey.origin.file {
            FileKind::Config => &contexts.config,
            _ => &contexts.profiles,
        };
        report_collision(
            &mut seen,
            chord,
            hotkey.origin,
            |severity, path, message| {
                out.push(context.at_value(severity, path, message));
            },
        );
    }
}

/// 다른 단축키와 겹쳐 쓰지 않는 `preview_once`·`finish_recording` 과 패널 단축키를 알린다. 이미 저장된 설정이 새 기본 키와 겹쳐도
/// 읽을 수 있어야 하므로 오류가 아니라 경고다.
fn yielded_hotkeys(set: &ConfigSet, context: &FileContext, out: &mut Vec<Diagnostic>) {
    let place = |origin: &HotkeyOrigin| format!("{}의 `{}`", origin.file.file_name(), origin.path);
    let mut warn = |name: &str, keys: &str, winner: String| {
        out.push(Diagnostic {
            kind: DiagnosticKind::YieldedHotkey,
            ..context.at_value(
                Severity::Warning,
                root().key("hotkeys").key(name),
                format!("`{keys}`는 {winner}와 함께 눌려 이 단축키는 쓰지 않습니다"),
            )
        });
    };
    for hotkey in set.yielded_hotkeys() {
        let name = match hotkey.action {
            HotkeyAction::Preview => "preview_once",
            HotkeyAction::Finish => "finish_recording",
            _ => continue,
        };
        let winner = match &hotkey.to {
            YieldedTo::Hotkey(origin) => place(origin),
            YieldedTo::DropSelection => {
                format!("녹음 중 선택 텍스트를 빼는 고정 키 `{DROP_SELECTION_KEYS}`")
            }
        };
        warn(name, &hotkey.keys, winner);
    }
    for hotkey in set.panel_hotkeys().yielded {
        warn(hotkey.action.key(), &hotkey.keys, place(&hotkey.to));
    }
}

// --- profiles.yaml -------------------------------------------------------------

/// `platform` 이 Android 면 프로필 전용 단축키를 보지 않는다 — 동기화로 받은 프로필의 전용 단축키는 Android 에서 검증
/// 대상이 아니다(D-72 「Android 기본 설정」).
pub(crate) fn profiles(
    file: &ProfilesFile,
    platform: Platform,
    context: &FileContext,
    out: &mut Vec<Diagnostic>,
) {
    let mut sink = Sink { context, out };
    let mut ids = HashSet::new();
    for (i, profile) in file.profiles.iter().enumerate() {
        let path = root().key("profiles").index(i);
        if profile.id.trim().is_empty() {
            sink.error(path.key("id"), "프로필 `id`가 비었습니다");
        } else if !ids.insert(profile.id.as_str()) {
            sink.error(
                path.key("id"),
                format!(
                    "프로필 `id` `{}`가 이미 있습니다. `id`는 기록과 동기화의 키라 겹치면 안 됩니다",
                    profile.id
                ),
            );
        }
        if platform.has_global_hotkeys() {
            check_keys(&mut sink, path.key("hotkey"), profile.hotkey.as_ref());
        }
        if let Some(keys) = &profile.output.paste_keys
            && let Some(problem) = paste_keys_problem(keys)
        {
            sink.error(path.key("output").key("paste_keys"), problem);
        }
        for (j, pattern) in profile.app_match.window_title.iter().enumerate() {
            if let Some(problem) = regex_problem(pattern) {
                sink.error(
                    path.key("match").key("window_title").index(j),
                    format!("정규식으로 읽을 수 없습니다: {problem}"),
                );
            }
        }
        android_packages(
            &mut sink,
            &path.key("match").key("android_package"),
            &profile.app_match.android_package,
        );
        android_packages(
            &mut sink,
            &path
                .key("context")
                .key("exclude_apps")
                .key("android_package"),
            &profile.context.exclude_apps.android_package,
        );
        if let Some(color) = &profile.display.color
            && !is_hex_color(color)
        {
            sink.error(
                path.key("display").key("color"),
                "색은 `#rrggbb` 또는 `#rgb` 형식이어야 합니다",
            );
        }
    }
    if let Some(default) = &file.default
        && file.get(default).is_none()
    {
        sink.error(
            root().key("default"),
            format!("기본 프로필 `{default}`가 `profiles`에 없습니다"),
        );
    }
}

/// 붙여넣기 키로 보낼 수 없는 표기면 그 이유. 보내는 쪽(talkloft-platform `PasteChord::from_keys`)이 받는 것과 같다:
/// 글자·숫자·`space`·`insert` 하나와 `fn` 밖의 수정 키. `insert`는 Windows만 보낼 수 있지만 OS를 가리지 않고 받는다 —
/// macOS에서는 platform이 붙여넣기 설정을 만들 때 거부한다.
fn paste_keys_problem(keys: &str) -> Option<String> {
    let chord = match Chord::parse(keys) {
        Ok(chord) => chord,
        Err(error) => return Some(error.to_string()),
    };
    let sendable = chord.key().is_some_and(|key| {
        matches!(key, "space" | "insert")
            || (key.len() == 1 && key.bytes().all(|b| b.is_ascii_alphanumeric()))
    });
    (!sendable || chord.has_fn()).then(|| {
        "붙여넣기 키는 글자·숫자·`space`(Windows는 `insert`도) 하나와 수정 키(`fn` 제외)의 조합만 사용합니다".to_owned()
    })
}

/// Android 패키지 이름 목록(D-75). 꼴만 본다: 점으로 나뉜 두 마디 이상, 마디마다 영문자로 시작하고 영문자·숫자·`_`
/// 만(Android `applicationId` 규칙). 대소문자는 그대로 둔다(패키지 이름은 대소문자를 가린다).
fn android_packages(sink: &mut Sink<'_>, path: &KeyPath, names: &[String]) {
    for (i, name) in names.iter().enumerate() {
        if !is_android_package(name) {
            sink.error(
                path.index(i),
                "Android 패키지 이름은 `com.example.app` 형식이어야 합니다(점으로 나뉜 두 마디 이상, 마디는 영문자로 시작하고 영문자·숫자·`_`만)",
            );
        }
    }
}

fn is_android_package(name: &str) -> bool {
    let mut segments = 0;
    for segment in name.split('.') {
        let mut chars = segment.chars();
        let starts = chars.next().is_some_and(|c| c.is_ascii_alphabetic());
        if !starts || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return false;
        }
        segments += 1;
    }
    segments >= 2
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

/// 같은 `match`가 다시 나오거나 정규식으로 읽을 수 없는 규칙은 경고하고 `dict`에서 뺀다. 사전 쪽 문제는 그 규칙만
/// 건너뛰고 경고한다는 설계(config.md 「dictionary.yaml」)를 따른다 — 규칙 하나로 설정 전체를 거부해 마지막 정상
/// 설정으로 돌아가지 않게 하기 위해서다. 빼는 것은 읽은 값에서뿐이고 설정 DB의 행은 그대로다(규칙 6).
///
/// `imported` 는 이 기기에 가져온 언어 팩이다. 받아쓰기 언어 고르기는 그것과 내장 팩 중에서만 고를 수 있다.
pub(crate) fn dictionary(
    dict: &mut Dictionary,
    imported: &[LanguagePack],
    context: &FileContext,
    out: &mut Vec<Diagnostic>,
) {
    let mut sink = Sink { context, out };
    let language = root().key("language");
    for (key, message) in
        language_problems(imported, Some(&dict.language.primary), &dict.language.mixed)
    {
        sink.error(key.under(&language), message);
    }
    let mut words = HashSet::new();
    for (i, word) in dict.vocabulary.iter().enumerate() {
        if !words.insert(word.as_str()) {
            sink.warn(
                root().key("vocabulary").index(i),
                "같은 용어가 이미 있습니다",
            );
        }
    }
    let mut patterns = HashSet::new();
    let mut dropped = HashSet::new();
    for (i, rule) in dict.replacements.iter().enumerate() {
        let path = root().key("replacements").index(i).key("match");
        if rule.pattern.is_empty() {
            sink.error(path, "`match`가 비었습니다");
            continue;
        }
        if !patterns.insert(rule.pattern.as_str()) {
            sink.warn(
                path,
                "같은 `match`의 규칙이 이미 있습니다. 앞의 규칙만 쓰고 이 규칙은 건너뜁니다",
            );
            dropped.insert(i);
            continue;
        }
        if rule.regex
            && let Some(problem) = regex_problem(&rule.pattern)
        {
            sink.warn(
                path,
                format!("정규식으로 읽을 수 없어 이 규칙은 건너뜁니다: {problem}"),
            );
            dropped.insert(i);
        }
    }
    let mut index = 0;
    dict.replacements.retain(|_| {
        let keep = !dropped.contains(&index);
        index += 1;
        keep
    });
}

/// 받아쓰기 언어 고르기(D-76)의 문제가 난 칸.
enum LanguageKey {
    Primary,
    Mixed(Option<usize>),
}

impl LanguageKey {
    fn under(&self, language: &KeyPath) -> KeyPath {
        match self {
            Self::Primary => language.key("primary"),
            Self::Mixed(None) => language.key("mixed"),
            Self::Mixed(Some(i)) => language.key("mixed").index(*i),
        }
    }
}

/// 주 언어 팩과 혼용 언어 고르기를 본다. `primary` 가 `None` 이면 주 언어 팩은 보지 않고 혼용 언어만 본다(팩이 없어
/// 볼 수 없을 때). 팩은 이 기기에 있는 것만 고를 수 있다 — 앱 내장 팩과 가져온 팩(`imported`). 같은 `id` 면 가져온 팩이다.
fn language_problems(
    imported: &[LanguagePack],
    primary: Option<&str>,
    mixed: &[String],
) -> Vec<(LanguageKey, String)> {
    let mut problems = Vec::new();
    if mixed.len() > MAX_MIXED {
        problems.push((
            LanguageKey::Mixed(None),
            format!("혼용 언어는 {MAX_MIXED}개까지입니다"),
        ));
    }
    let pack = match primary {
        Some(id) if id.trim().is_empty() => {
            problems.push((LanguageKey::Primary, "주 언어 팩이 비었습니다".to_owned()));
            None
        }
        Some(id) => match packs::find(imported, id) {
            Some((pack, _)) => Some(pack),
            None => {
                let known: Vec<&str> = packs::available(imported)
                    .iter()
                    .map(|(p, _)| p.id.as_str())
                    .collect();
                problems.push((
                    LanguageKey::Primary,
                    format!(
                        "언어 팩 `{id}`이 이 기기에 없습니다. 이 기기의 팩: {}",
                        known.join(", ")
                    ),
                ));
                None
            }
        },
        None => None,
    };
    let mut seen = HashSet::new();
    for (i, code) in mixed.iter().enumerate() {
        if !seen.insert(code.as_str()) {
            problems.push((
                LanguageKey::Mixed(Some(i)),
                format!("혼용 언어 `{code}`를 두 번 선택했습니다"),
            ));
        } else if let Some(pack) = pack
            && !pack.mixed.contains_key(code)
        {
            let codes: Vec<&str> = pack.mixed.keys().map(String::as_str).collect();
            let available = if codes.is_empty() {
                "없음".to_owned()
            } else {
                codes.join(", ")
            };
            problems.push((
                LanguageKey::Mixed(Some(i)),
                format!(
                    "언어 팩 `{}`에 혼용 언어 칸 `{code}`가 없습니다. 선택할 수 있는 혼용 언어: {available}",
                    pack.id
                ),
            ));
        }
    }
    problems
}

/// 경고 없이 `dictionary`와 같은 규칙으로 규칙을 뺀다: 같은 `match`는 앞의 것만, 정규식으로 읽을 수 없는 규칙은 뺀다.
/// 사전 검증을 건너뛴 몫(합친 사전)이 쓴다.
pub(crate) fn drop_unusable_rules(rules: &mut Vec<Replacement>) {
    let mut seen = HashSet::new();
    rules.retain(|rule| {
        seen.insert(rule.pattern.clone()) && !(rule.regex && regex_problem(&rule.pattern).is_some())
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
                format!("내장 스타일 `{name}`에는 규칙만 더합니다. `base`를 쓰지 않습니다"),
            );
        } else if !BUILTIN_STYLES.contains(&base.as_str()) {
            sink.error(
                path,
                format!(
                    "`base`는 내장 스타일({}) 중 하나여야 합니다",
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
            sink.error(path, "예시 `id`가 비었습니다");
        } else if !ids.insert(example.id.as_str()) {
            sink.error(path, format!("예시 `id` `{}`가 이미 있습니다", example.id));
        }
    }
}

// --- 파일 간 -------------------------------------------------------------------

/// `platform` 이 Android 면 프로필 `stt.provider`(이 기기 모델)와 단축키 겹침을 보지 않고, 원격 방식에 원격 ID 가
/// 없어도 오류로 보지 않는다(`config` 와 같은 까닭, D-72). Android 에서 프로필의 `stt.mode: local` 은 검증이 아니라
/// 받아쓰기를 시작할 때 `no_local_stt` 로 막는다(D-73).
pub(crate) fn cross(
    set: &ConfigSet,
    platform: Platform,
    contexts: &Contexts,
    out: &mut Vec<Diagnostic>,
) {
    let llm_ids: BTreeSet<&String> = set.config.llm.providers.keys().collect();

    let mut sink = Sink {
        context: &contexts.profiles,
        out,
    };
    for (i, profile) in set.profiles.profiles.iter().enumerate() {
        let path = root().key("profiles").index(i);
        let stt = &set.config.stt;
        if let Some(provider) = &profile.stt.provider
            && platform.has_local_stt()
        {
            match stt.providers.get(provider) {
                None => sink.error(
                    path.key("stt").key("provider"),
                    format!("STT 제공자 `{provider}`가 config.yaml의 `stt.providers`에 없습니다"),
                ),
                Some(definition) if definition.kind != SttProviderType::TranscribeCpp => sink
                    .error(
                        path.key("stt").key("provider"),
                        "프로필 `stt.provider`는 이 기기 모델(`transcribe_cpp`) 제공자여야 합니다. 원격 서버는 `stt.mode`로 지정하세요",
                    ),
                Some(_) => {}
            }
        }
        if let Some(remote) = &profile.stt.remote {
            match stt.providers.get(remote) {
                None => sink.error(
                    path.key("stt").key("remote"),
                    format!("STT 제공자 `{remote}`가 config.yaml의 `stt.providers`에 없습니다"),
                ),
                Some(definition) if !definition.kind.is_remote() => sink.error(
                    path.key("stt").key("remote"),
                    "프로필 `stt.remote`는 원격 종류(`openai_compatible`·`deepgram`·`elevenlabs`) STT 제공자여야 합니다",
                ),
                Some(_) => {}
            }
        }
        // 기기 설정의 방식을 따르면서 원격 ID 가 없는 것(프로필 `stt.remote`·기기 `stt.remote` 모두 없음)은 config.yaml
        // 쪽(`stt.mode`)이 이미 보고했다. 꺼진 프로필도 본다 — 켜는 순간 쓰인다.
        let remote = profile.stt.remote.as_deref().or(stt.remote.as_deref());
        let inherits_missing_remote = profile.stt.mode.is_none() && remote.is_none();
        if (profile.stt.mode.is_some()
            || profile.stt.provider.is_some()
            || profile.stt.remote.is_some())
            && !inherits_missing_remote
        {
            let mode = profile.stt.mode.unwrap_or(stt.mode);
            let local = profile.stt.provider.as_deref().unwrap_or(&stt.default);
            if let Some(problem) = stt_mode_problem(stt, platform, mode, remote, local) {
                let key = if profile.stt.mode.is_some() {
                    "mode"
                } else if profile.stt.provider.is_some() {
                    "provider"
                } else {
                    "remote"
                };
                sink.error(path.key("stt").key(key), problem);
            }
        }
        if !profile.language.is_empty() {
            let language = path.key("language");
            let primary = profile
                .language
                .primary
                .as_deref()
                .unwrap_or(&set.dictionary.language.primary);
            let mixed = profile
                .language
                .mixed
                .as_deref()
                .unwrap_or(&set.dictionary.language.mixed);
            for (key, message) in language_problems(&set.language_packs, Some(primary), mixed) {
                // 사전 몫에서 물려받은 혼용 언어가 이 프로필의 주 언어 팩에 맞지 않으면 프로필의 `primary` 에 알린다 —
                // 고칠 곳은 이 프로필이다(`mixed` 를 적거나 주 언어를 바꾼다).
                let key = match key {
                    LanguageKey::Mixed(_) if profile.language.mixed.is_none() => {
                        sink.error(
                            language.key("primary"),
                            format!(
                                "{message} — 사전의 `language.mixed`를 물려받았습니다. 이 프로필에 `language.mixed`를 지정하세요"
                            ),
                        );
                        continue;
                    }
                    key => key,
                };
                sink.error(key.under(&language), message);
            }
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
                    "스타일 `{style}`이 없습니다. 내장 스타일({})이나 prompts/styles.yaml에 정의한 이름을 사용하세요",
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
                format!("프로필 `{id}`가 profiles.yaml에 없어 이 덮어쓰기는 쓰이지 않습니다"),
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
                format!("스타일 `{style}`이 없어 이 예시는 쓰이지 않습니다"),
            );
        }
        if let Some(profile) = &example.scope.profile
            && set.profiles.get(profile).is_none()
        {
            sink.warn(
                scope.key("profile"),
                format!("프로필 `{profile}`이 없어 이 예시는 쓰이지 않습니다"),
            );
        }
    }

    if platform.has_global_hotkeys() {
        hotkey_collisions(set, contexts, sink.out);
        yielded_hotkeys(set, &contexts.config, sink.out);
    }
}
