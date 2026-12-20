//! 검증 규칙 시험. 규칙 원본은 docs/guides/design/config.md 「config.yaml」 규칙 목록,
//! 「profiles.yaml」, 「dictionary.yaml」, hotkeys-profiles.md 「전역 단축키 목록」.

use std::path::Path;

use talkloft_config::defaults::default_text;
use talkloft_config::profiles::OutputMode;
use talkloft_config::{
    ConfigSet, Diagnostic, Diagnostics, FileKind, KeyPath, Loaded, Platform, Severity, Sources,
};

const MINIMAL: &str = "version: 1\n";

fn sources(config: &str, profiles: &str) -> Sources {
    Sources::new("/cfg")
        .with(FileKind::Config, config)
        .with(FileKind::Profiles, profiles)
        .with(FileKind::Dictionary, MINIMAL)
}

fn load(sources: &Sources) -> Result<Loaded<ConfigSet>, Diagnostics> {
    ConfigSet::from_sources(sources, Platform::MacOs)
}

fn errors(sources: &Sources) -> Vec<Diagnostic> {
    match load(sources) {
        Ok(loaded) => panic!("expected errors, got warnings {:#?}", loaded.warnings),
        Err(diagnostics) => diagnostics.errors().cloned().collect(),
    }
}

fn warnings(sources: &Sources) -> Vec<Diagnostic> {
    match load(sources) {
        Ok(loaded) => loaded.warnings,
        Err(diagnostics) => panic!("expected success, got {diagnostics}"),
    }
}

/// `file`의 `path`에 `severity` 진단이 하나 있는지 보고 그것을 돌려준다.
fn find<'a>(
    diagnostics: &'a [Diagnostic],
    file: &str,
    path: &str,
    severity: Severity,
) -> &'a Diagnostic {
    let path = KeyPath::parse(path);
    let found: Vec<_> = diagnostics
        .iter()
        .filter(|d| {
            d.file == Path::new("/cfg").join(file) && d.path == path && d.severity == severity
        })
        .collect();
    assert_eq!(found.len(), 1, "{file} {path}: {diagnostics:#?}");
    found[0]
}

fn profiles(body: &str) -> String {
    format!("version: 1\nprofiles:\n{body}")
}

#[test]
fn design_default_files_load_without_errors_or_warnings() {
    let sources = Sources::new("/cfg")
        .with(
            FileKind::Config,
            default_text(FileKind::Config, Platform::MacOs).unwrap(),
        )
        .with(
            FileKind::Profiles,
            default_text(FileKind::Profiles, Platform::MacOs).unwrap(),
        )
        .with(
            FileKind::Dictionary,
            default_text(FileKind::Dictionary, Platform::MacOs).unwrap(),
        );
    assert_eq!(warnings(&sources), []);
}

// --- config.yaml: 제공자 참조 -------------------------------------------------

#[test]
fn stt_default_must_name_a_defined_provider() {
    let errors = errors(&sources("version: 1\nstt:\n  default: nope\n", MINIMAL));
    let error = find(&errors, "config.yaml", "stt.default", Severity::Error);
    assert_eq!(error.location.map(|l| l.line), Some(3));
}

#[test]
fn llm_chain_entries_must_be_defined() {
    let errors = errors(&sources(
        "version: 1\nllm:\n  chain: [local, nope]\n",
        MINIMAL,
    ));
    let error = find(&errors, "config.yaml", "llm.chain[1]", Severity::Error);
    assert!(error.message.contains("nope"), "{}", error.message);
}

#[test]
fn raw_is_appended_automatically_and_cannot_be_written() {
    let errors = errors(&sources(
        "version: 1\nllm:\n  chain: [local, raw]\n",
        MINIMAL,
    ));
    let error = find(&errors, "config.yaml", "llm.chain[1]", Severity::Error);
    assert!(error.message.contains("자동"), "{}", error.message);
}

#[test]
fn raw_is_a_reserved_provider_id() {
    let text = "version: 1\nllm:\n  providers:\n    raw: { type: openai_compatible, base_url: http://x, model: m }\n  chain: []\n";
    let errors = errors(&sources(text, MINIMAL));
    find(&errors, "config.yaml", "llm.providers.raw", Severity::Error);
}

#[test]
fn openai_compatible_needs_base_url() {
    let text = "version: 1\nllm:\n  chain: [x]\n  providers:\n    x: { type: openai_compatible, model: m }\n";
    let errors = errors(&sources(text, MINIMAL));
    find(&errors, "config.yaml", "llm.providers.x", Severity::Error);
}

#[test]
fn effort_fields_are_optional_and_read_by_provider_type() {
    // 결정 3: `anthropic` 의 `effort`, `openai_compatible` 의 `reasoning_effort`. 생략하면 보내지 않는다.
    use talkloft_config::config_file::{AnthropicEffort, ReasoningEffort};
    let text = "version: 1\nllm:\n  chain: [a, o, plain]\n  providers:\n    a: { type: anthropic, model: m, effort: low }\n    o: { type: openai_compatible, base_url: http://x, model: m, reasoning_effort: none }\n    plain: { type: anthropic, model: m }\n";
    let loaded = load(&sources(text, MINIMAL)).unwrap();
    assert_eq!(loaded.warnings, []);
    let providers = &loaded.value.config.llm.providers;
    assert_eq!(providers["a"].effort, Some(AnthropicEffort::Low));
    assert_eq!(providers["a"].reasoning_effort, None);
    assert_eq!(providers["o"].reasoning_effort, Some(ReasoningEffort::None));
    assert_eq!(providers["o"].effort, None);
    assert_eq!(providers["plain"].effort, None);
}

/// 녹음 중 미디어(D-89): 세 값만 받고, 생략하면 그대로 두기다. 모르는 값은 다른 방식으로 바꾸지 않고 오류다.
#[test]
fn media_during_recording_takes_three_values() {
    use talkloft_config::config_file::MediaDuringRecording;
    let text = |value: &str| format!("version: 1\naudio: {{ media_during_recording: {value} }}\n");
    for (value, expected) in [
        ("keep", MediaDuringRecording::Keep),
        ("pause", MediaDuringRecording::Pause),
        ("lower_volume", MediaDuringRecording::LowerVolume),
    ] {
        let loaded = load(&sources(&text(value), MINIMAL)).unwrap();
        assert_eq!(loaded.value.config.audio.media_during_recording, expected);
    }
    let omitted = load(&sources(
        "version: 1\naudio: { input_device: USB }\n",
        MINIMAL,
    ))
    .unwrap();
    assert_eq!(
        omitted.value.config.audio.media_during_recording,
        MediaDuringRecording::Keep
    );
    for value in ["mute", "toggle", "20"] {
        let errors = errors(&sources(&text(value), MINIMAL));
        find(
            &errors,
            "config.yaml",
            "audio.media_during_recording",
            Severity::Error,
        );
    }
}

#[test]
fn effort_values_follow_the_provider_api() {
    use talkloft_config::config_file::{AnthropicEffort, ReasoningEffort};
    // Anthropic `output_config.effort`: low … max. OpenAI `reasoning_effort`: none … max.
    let anthropic: Vec<&str> = AnthropicEffort::ALL.iter().map(|e| e.as_str()).collect();
    assert_eq!(anthropic, ["low", "medium", "high", "xhigh", "max"]);
    let openai: Vec<&str> = ReasoningEffort::ALL.iter().map(|e| e.as_str()).collect();
    assert_eq!(
        openai,
        ["none", "minimal", "low", "medium", "high", "xhigh", "max"]
    );
    for value in anthropic {
        let text = format!(
            "version: 1\nllm:\n  chain: [a]\n  providers:\n    a: {{ type: anthropic, model: m, effort: {value} }}\n"
        );
        assert!(load(&sources(&text, MINIMAL)).is_ok(), "{value}");
    }
    for value in openai {
        let text = format!(
            "version: 1\nllm:\n  chain: [o]\n  providers:\n    o: {{ type: openai_compatible, base_url: http://x, model: m, reasoning_effort: {value} }}\n"
        );
        assert!(load(&sources(&text, MINIMAL)).is_ok(), "{value}");
    }
    // Anthropic 에는 `none`·`minimal` 이 없다.
    for value in ["none", "minimal", "extreme"] {
        let text = format!(
            "version: 1\nllm:\n  chain: [a]\n  providers:\n    a: {{ type: anthropic, model: m, effort: {value} }}\n"
        );
        let errors = errors(&sources(&text, MINIMAL));
        find(
            &errors,
            "config.yaml",
            "llm.providers.a.effort",
            Severity::Error,
        );
    }
    let text = "version: 1\nllm:\n  chain: [o]\n  providers:\n    o: { type: openai_compatible, base_url: http://x, model: m, reasoning_effort: extreme }\n";
    let errors = errors(&sources(text, MINIMAL));
    find(
        &errors,
        "config.yaml",
        "llm.providers.o.reasoning_effort",
        Severity::Error,
    );
}

#[test]
fn effort_fields_belong_to_their_provider_type() {
    // 다른 종류의 칸에 쓰면 보내지 않는 값이 조용히 남는다. 오류로 알린다.
    let text = "version: 1\nllm:\n  chain: [a, o]\n  providers:\n    a: { type: anthropic, model: m, reasoning_effort: low }\n    o: { type: openai_compatible, base_url: http://x, model: m, effort: low }\n";
    let errors = errors(&sources(text, MINIMAL));
    find(
        &errors,
        "config.yaml",
        "llm.providers.a.reasoning_effort",
        Severity::Error,
    );
    find(
        &errors,
        "config.yaml",
        "llm.providers.o.effort",
        Severity::Error,
    );
}

#[test]
fn stt_provider_needs_exactly_one_of_model_and_model_path() {
    let both = "version: 1\nstt:\n  default: a\n  providers:\n    a: { type: transcribe_cpp, model: m, model_path: /p }\n    b: { type: transcribe_cpp }\n";
    let errors = errors(&sources(both, MINIMAL));
    find(&errors, "config.yaml", "stt.providers.a", Severity::Error);
    find(&errors, "config.yaml", "stt.providers.b", Severity::Error);
}

/// 결정 7: STT 제공자마다 선택 `timeout_ms`. 없으면 `None`(runtime 이 기본값을 쓴다). 0 이면 그 칸을 부르기도
/// 전에 시간이 끝나므로 오류다.
#[test]
fn stt_provider_timeout_is_optional_and_positive() {
    let text = "version: 1\nstt:\n  default: a\n  providers:\n    a: { type: transcribe_cpp, model: m, timeout_ms: 45000 }\n    b: { type: transcribe_cpp, model: m }\n";
    let set = load(&sources(text, MINIMAL)).unwrap().value;
    assert_eq!(set.config.stt.providers["a"].timeout_ms, Some(45_000));
    assert_eq!(set.config.stt.providers["b"].timeout_ms, None);

    let zero = "version: 1\nstt:\n  default: a\n  providers:\n    a: { type: transcribe_cpp, model: m, timeout_ms: 0 }\n";
    let errors = errors(&sources(zero, MINIMAL));
    find(
        &errors,
        "config.yaml",
        "stt.providers.a.timeout_ms",
        Severity::Error,
    );
}

#[test]
fn unused_providers_are_allowed() {
    // 설계 예시의 openai-fast·local-whisper처럼 정의만 하고 안 쓰는 제공자.
    assert_eq!(warnings(&sources(MINIMAL, MINIMAL)), []);
}

#[test]
fn prices_for_unknown_providers_warn() {
    let text =
        "version: 1\nstats:\n  prices:\n    ghost: { input_per_mtok: 1.0, output_per_mtok: 2.0 }\n";
    let warnings = warnings(&sources(text, MINIMAL));
    find(
        &warnings,
        "config.yaml",
        "stats.prices.ghost",
        Severity::Warning,
    );
}

#[test]
fn typing_speed_must_be_positive() {
    let errors = errors(&sources("version: 1\nstats:\n  typing_cpm: 0\n", MINIMAL));
    find(&errors, "config.yaml", "stats.typing_cpm", Severity::Error);
    assert_eq!(
        warnings(&sources("version: 1\nstats:\n  typing_cpm: 1\n", MINIMAL)),
        []
    );
}

#[test]
fn prices_must_be_non_negative_numbers() {
    let text = "version: 1\nllm:\n  providers:\n    local: { type: openai_compatible, base_url: 'http://x/v1', model: m }\nstats:\n  prices:\n    local: { input_per_mtok: -1, output_per_mtok: -0.5 }\n";
    let errors = errors(&sources(text, MINIMAL));
    find(
        &errors,
        "config.yaml",
        "stats.prices.local.input_per_mtok",
        Severity::Error,
    );
    find(
        &errors,
        "config.yaml",
        "stats.prices.local.output_per_mtok",
        Severity::Error,
    );
}

// --- profiles.yaml -------------------------------------------------------------

#[test]
fn profile_ids_must_be_unique_and_non_empty() {
    let body = "  - id: a\n  - id: a\n  - id: ''\n";
    let errors = errors(&sources(MINIMAL, &profiles(body)));
    find(&errors, "profiles.yaml", "profiles[1].id", Severity::Error);
    find(&errors, "profiles.yaml", "profiles[2].id", Severity::Error);
}

#[test]
fn default_profile_must_exist() {
    let text = "version: 1\ndefault: ghost\nprofiles:\n  - id: a\n";
    let errors = errors(&sources(MINIMAL, text));
    let error = find(&errors, "profiles.yaml", "default", Severity::Error);
    assert_eq!(error.location.map(|l| (l.line, l.column)), Some((2, 10)));
}

#[test]
fn profile_references_must_name_defined_providers() {
    let body = "  - id: a\n    stt: { provider: ghost }\n    llm: { chain: [local, ghost2], command_chain: [ghost3] }\n";
    let errors = errors(&sources(MINIMAL, &profiles(body)));
    find(
        &errors,
        "profiles.yaml",
        "profiles[0].stt.provider",
        Severity::Error,
    );
    find(
        &errors,
        "profiles.yaml",
        "profiles[0].llm.chain[1]",
        Severity::Error,
    );
    find(
        &errors,
        "profiles.yaml",
        "profiles[0].llm.command_chain[0]",
        Severity::Error,
    );
}

#[test]
fn profile_style_must_be_builtin_or_user_defined() {
    let body = "  - id: a\n    llm: { style: terse_ko }\n";
    let errors = errors(&sources(MINIMAL, &profiles(body)));
    find(
        &errors,
        "profiles.yaml",
        "profiles[0].llm.style",
        Severity::Error,
    );

    let with_style = sources(MINIMAL, &profiles(body)).with(
        FileKind::Styles,
        "version: 1\nstyles:\n  terse_ko: { base: minimal }\n",
    );
    assert_eq!(warnings(&with_style), []);
}

#[test]
fn window_title_must_be_a_valid_regex() {
    let body = "  - id: a\n    match: { window_title: ['(unclosed'] }\n";
    let errors = errors(&sources(MINIMAL, &profiles(body)));
    find(
        &errors,
        "profiles.yaml",
        "profiles[0].match.window_title[0]",
        Severity::Error,
    );
}

#[test]
fn display_color_must_be_hex() {
    let body =
        "  - id: a\n    display: { color: purple }\n  - id: b\n    display: { color: '#abc' }\n";
    let errors = errors(&sources(MINIMAL, &profiles(body)));
    find(
        &errors,
        "profiles.yaml",
        "profiles[0].display.color",
        Severity::Error,
    );
    assert_eq!(errors.len(), 1, "{errors:#?}");
}

// --- 단축키 겹침 ----------------------------------------------------------------

#[test]
fn global_hotkeys_must_not_collide() {
    let text = "version: 1\nhotkeys:\n  cancel: f6\n  paste_last: F6\n";
    let errors = errors(&sources(text, MINIMAL));
    let error = find(
        &errors,
        "config.yaml",
        "hotkeys.paste_last",
        Severity::Error,
    );
    assert!(
        error.message.contains("hotkeys.cancel"),
        "{}",
        error.message
    );
}

#[test]
fn profile_hotkey_must_not_collide_with_global_hotkeys() {
    let body = "  - id: a\n    hotkey: { keys: Right_Option, mode: toggle }\n";
    let errors = errors(&sources(MINIMAL, &profiles(body)));
    let error = find(
        &errors,
        "profiles.yaml",
        "profiles[0].hotkey",
        Severity::Error,
    );
    assert!(
        error.message.contains("hotkeys.record"),
        "{}",
        error.message
    );
}

#[test]
fn profile_hotkeys_must_not_collide_with_each_other() {
    let body = "  - id: a\n    hotkey: ctrl+alt+e\n  - id: b\n    hotkey: { keys: Alt+Ctrl+E }\n";
    let errors = errors(&sources(MINIMAL, &profiles(body)));
    find(
        &errors,
        "profiles.yaml",
        "profiles[1].hotkey",
        Severity::Error,
    );
    assert_eq!(errors.len(), 1, "{errors:#?}");
}

#[test]
fn disabled_profiles_and_unset_keys_do_not_collide() {
    let body = "  - id: a\n    enabled: false\n    hotkey: right_option\n";
    let config = "version: 1\nhotkeys:\n  fix_last: { keys: null }\n  edit_selection: { keys: null, mode: hybrid }\n";
    assert_eq!(warnings(&sources(config, &profiles(body))), []);
}

#[test]
fn device_override_replaces_the_profile_hotkey() {
    let body = "  - id: a\n    hotkey: right_option\n";
    let moved = "version: 1\nhotkeys:\n  profiles:\n    a: f13\n";
    assert_eq!(warnings(&sources(moved, &profiles(body))), []);

    let disabled = "version: 1\nhotkeys:\n  profiles:\n    a: null\n";
    assert_eq!(warnings(&sources(disabled, &profiles(body))), []);

    let clash = "version: 1\nhotkeys:\n  profiles:\n    a: right_option\n";
    let errors = errors(&sources(clash, &profiles("  - id: a\n")));
    find(
        &errors,
        "config.yaml",
        "hotkeys.profiles.a",
        Severity::Error,
    );
}

#[test]
fn device_override_for_unknown_profile_warns() {
    let config = "version: 1\nhotkeys:\n  profiles:\n    ghost: f13\n";
    let warnings = warnings(&sources(config, MINIMAL));
    find(
        &warnings,
        "config.yaml",
        "hotkeys.profiles.ghost",
        Severity::Warning,
    );
}

// --- 입력 키 단축키 (D-36) ------------------------------------------------------

/// D-36 「결정」: `cancel`을 뺀 늘 등록되는 단축키는 수정 키 없는 입력 키와 Shift만 붙인 입력 키를 받지 않는다.
/// 프로필 전용 단축키(`profiles[].hotkey`, `hotkeys.profiles.<id>`)도 늘 등록된다.
#[test]
fn always_registered_hotkeys_refuse_typing_keys() {
    let config = "version: 1
hotkeys:
  record: a
  paste_last: shift+a
  retry_last: Space
  fix_last: right_shift+enter
  edit_selection: mouseleft
  profiles:
    b: tab
";
    let body = "  - id: a\n    hotkey: backspace\n  - id: b\n";
    let errors = errors(&sources(config, &profiles(body)));
    for path in [
        "hotkeys.record",
        "hotkeys.paste_last",
        "hotkeys.retry_last",
        "hotkeys.fix_last",
        "hotkeys.edit_selection",
        "hotkeys.profiles.b",
    ] {
        let error = find(&errors, "config.yaml", path, Severity::Error);
        assert!(
            error.message.contains("수정 키"),
            "{path}: {}",
            error.message
        );
        // 녹음 밖의 자리에도 보이는 문구라 「녹음 단축키」라 하지 않는다.
        assert!(!error.message.contains("녹음"), "{path}: {}", error.message);
    }
    find(
        &errors,
        "profiles.yaml",
        "profiles[0].hotkey",
        Severity::Error,
    );
    assert_eq!(errors.len(), 7, "{errors:#?}");
}

/// D-36 「결정」의 받는 것: 일반 조합, 수정 키 단독, 수정 키 없는 F 키, 마우스 가운데·옆 단추. `cancel`은
/// 녹음·처리 중에만 등록되므로 단독 키를 받는다.
#[test]
fn always_registered_hotkeys_accept_combinations_function_keys_and_side_buttons() {
    let config = "version: 1
hotkeys:
  record: f5
  cancel: end
  paste_last: ctrl+alt+space
  retry_last: shift+f13
  fix_last: mousemiddle
  edit_selection: ctrl+mouseleft
  profiles:
    b: { keys: mouse4, mode: toggle }
";
    let body = "  - id: a\n    hotkey: right_cmd\n  - id: b\n";
    assert_eq!(warnings(&sources(config, &profiles(body))), []);
    let escape = "version: 1\nhotkeys:\n  cancel: escape\n  record: left_shift\n";
    assert_eq!(warnings(&sources(escape, MINIMAL)), []);
}

#[test]
fn malformed_hotkey_keys_are_errors() {
    let errors = errors(&sources(
        "version: 1\nhotkeys:\n  fix_last: ctrl++\n",
        MINIMAL,
    ));
    find(&errors, "config.yaml", "hotkeys.fix_last", Severity::Error);
}

#[test]
fn hotkey_aliases_and_sideless_modifiers_collide() {
    // 별칭(`return`=`enter`)과 좌우 없는 수정 키(`alt`가 오른쪽 Alt에도 맞음)도 같은 단축키로 본다.
    let text = "version: 1\nhotkeys:\n  fix_last: ctrl+return\n  paste_last: Ctrl+Enter\n";
    let found = errors(&sources(text, MINIMAL));
    let error = find(&found, "config.yaml", "hotkeys.fix_last", Severity::Error);
    assert!(
        error.message.contains("hotkeys.paste_last"),
        "{}",
        error.message
    );

    let body = "  - id: a\n    hotkey: ctrl+alt+e\n  - id: b\n    hotkey: ctrl+right_option+e\n";
    let found = errors(&sources(MINIMAL, &profiles(body)));
    find(
        &found,
        "profiles.yaml",
        "profiles[1].hotkey",
        Severity::Error,
    );

    // 기본 녹음 단축키 `right_option`과 `altgr`는 같은 키다.
    let found = errors(&sources(
        MINIMAL,
        &profiles("  - id: a\n    hotkey: altgr\n"),
    ));
    find(
        &found,
        "profiles.yaml",
        "profiles[0].hotkey",
        Severity::Error,
    );
}

#[test]
fn modifier_only_hotkey_inside_another_combination_warns() {
    // 녹음 단축키 `right_option`은 `right_option+1`을 누르는 도중에 먼저 눌린다.
    let body = "  - id: a\n    hotkey: right_option+1\n";
    let found = warnings(&sources(MINIMAL, &profiles(body)));
    let warning = find(
        &found,
        "profiles.yaml",
        "profiles[0].hotkey",
        Severity::Warning,
    );
    assert!(
        warning.message.contains("hotkeys.record"),
        "{}",
        warning.message
    );

    // 좌우를 쓰지 않은 조합은 왼쪽 option으로 누르면 되므로 알리지 않는다.
    let body = "  - id: a\n    hotkey: ctrl+alt+e\n";
    assert_eq!(warnings(&sources(MINIMAL, &profiles(body))), []);
}

#[test]
fn hotkeys_that_registration_cannot_read_are_errors() {
    let text = "version: 1\nhotkeys:\n  fix_last: ctrl+plus\n  paste_last: right_fn\n  retry_last: ctrl+a+b\n";
    let found = errors(&sources(text, MINIMAL));
    for path in [
        "hotkeys.fix_last",
        "hotkeys.paste_last",
        "hotkeys.retry_last",
    ] {
        find(&found, "config.yaml", path, Severity::Error);
    }
    let found = errors(&sources(
        MINIMAL,
        &profiles("  - id: a\n    hotkey: ctrl+plus\n"),
    ));
    find(
        &found,
        "profiles.yaml",
        "profiles[0].hotkey",
        Severity::Error,
    );
}

// --- 값 형식 -------------------------------------------------------------------

#[test]
fn vad_lengths_must_be_positive() {
    let text = "version: 1\nvad:\n  pause_ms: 0\n  max_chunk_ms: 0\n";
    let found = errors(&sources(text, MINIMAL));
    find(&found, "config.yaml", "vad.pause_ms", Severity::Error);
    find(&found, "config.yaml", "vad.max_chunk_ms", Severity::Error);
    let ok = "version: 1\nvad:\n  pause_ms: 1\n  max_chunk_ms: 1\n";
    assert_eq!(warnings(&sources(ok, MINIMAL)), []);
}

#[test]
fn content_debug_until_must_be_rfc3339_or_warns() {
    let text = "version: 1\nlogging:\n  content_debug_until: tomorrow\n";
    let found = warnings(&sources(text, MINIMAL));
    find(
        &found,
        "config.yaml",
        "logging.content_debug_until",
        Severity::Warning,
    );
    let ok = "version: 1\nlogging:\n  content_debug_until: '2026-10-14T15:00:00+09:00'\n";
    assert_eq!(warnings(&sources(ok, MINIMAL)), []);
}

/// 옛 입력 방식 `preview_on_change` 는 진단 없이 `preview` 로 읽는다.
#[test]
fn preview_on_change_reads_as_preview() {
    let body = "  - id: a\n    output: { mode: preview_on_change }\n";
    let loaded = load(&sources(MINIMAL, &profiles(body))).unwrap();
    assert_eq!(loaded.warnings, []);
    assert_eq!(
        loaded.value.profiles.get("a").unwrap().output.mode,
        OutputMode::Preview
    );
}

#[test]
fn paste_keys_must_be_sendable() {
    for ok in [
        "ctrl+shift+v",
        "cmd+V",
        "shift+insert",
        "ctrl+space",
        "ctrl+num1",
    ] {
        let body = format!("  - id: a\n    output: {{ paste_keys: '{ok}' }}\n");
        assert_eq!(warnings(&sources(MINIMAL, &profiles(&body))), [], "{ok}");
    }
    for bad in [
        "ctrl+f5",
        "fn+v",
        "ctrl+v+x",
        "ctrl",
        "ctrl+enter",
        "ctrl++v",
    ] {
        let body = format!("  - id: a\n    output: {{ paste_keys: '{bad}' }}\n");
        let found = errors(&sources(MINIMAL, &profiles(&body)));
        find(
            &found,
            "profiles.yaml",
            "profiles[0].output.paste_keys",
            Severity::Error,
        );
    }
}

// --- 비밀 가리기 ---------------------------------------------------------------

#[test]
fn secrets_pasted_as_map_keys_are_masked_in_reference_errors() {
    // 제공자 ID 자리에 붙여 넣은 키가 참조 오류 문구와 경로로 나가지 않는다.
    let leak = "sk-ant-api03-LEAK7abc";
    let text = format!("version: 1\nstt:\n  default: {leak}\nllm:\n  chain: [{leak}]\n");
    let found = errors(&sources(&text, MINIMAL));
    assert!(found.len() >= 2, "{found:#?}");
    for error in &found {
        assert!(!error.to_string().contains("LEAK7"), "{error}");
    }
    let warn = format!(
        "version: 1\nstats:\n  prices:\n    {leak}: {{ input_per_mtok: 1, output_per_mtok: 1 }}\n"
    );
    let found = warnings(&sources(&warn, MINIMAL));
    assert!(!found.is_empty());
    for warning in &found {
        assert!(!warning.to_string().contains("LEAK7"), "{warning}");
        // 위치는 원래 키로 찾는다.
        assert!(warning.location.is_some(), "{warning}");
    }
    // 낱말을 이은 제공자 ID 는 그대로 보인다.
    for id in [
        "openrouter-claude-sonnet-4-5-20250929",
        "openrouter-qwen2.5-coder-32b-instruct",
        "anthropic-claude-3.5-sonnet-20241022",
    ] {
        let text = format!("version: 1\nstt:\n  default: {id}\n");
        let found = errors(&sources(&text, MINIMAL));
        assert!(found.iter().any(|e| e.message.contains(id)), "{found:#?}");
    }
}

#[test]
fn tokens_split_by_separators_are_still_masked() {
    // 알려진 접두사가 없어도 `-`·`_`·`.`로 끊긴 무작위 토큰은 가린다. 경로(모르는 키)와 문구(참조 오류) 둘 다다.
    for leak in [
        "Ab3dEf6hIj9kLm2n-Op5qRs8tUv1wXy4z",
        "Ab3dEf6hIj9kLm2n_Op5qRs8tUv1wXy4z",
        "Ab3dEf6hIj9kLm2n.Op5qRs8tUv1wXy4z",
        "sk-proj-Ab3dEf6hIj9kLm2n",
    ] {
        let found = warnings(&sources(&format!("version: 1\n{leak}: 1\n"), MINIMAL));
        assert!(!found.is_empty(), "{leak}");
        for warning in &found {
            let shown = warning.to_string();
            assert!(!shown.contains("Ab3dEf6h"), "{shown}");
            assert!(!shown.contains("Op5qRs8t"), "{shown}");
        }
        let text = format!("version: 1\nstt:\n  default: {leak}\n");
        let found = errors(&sources(&text, MINIMAL));
        assert!(!found.is_empty(), "{leak}");
        for error in &found {
            let shown = error.to_string();
            assert!(!shown.contains("Ab3dEf6h"), "{shown}");
            assert!(!shown.contains("Op5qRs8t"), "{shown}");
        }
    }
}

#[test]
fn yaml_parse_errors_mask_secret_like_keys() {
    // 같은 키를 두 번 쓰면 파싱 단계 오류가 그 키를 경로에 싣는다. 검증 진단과 같이 가린다.
    for leak in [
        "sk-ant-api03-LEAK7abcdefghijklmnop",
        "Ab3dEf6hIj9kLm2n-Op5qRs8tUv1wXy4z",
    ] {
        let price = "{ input_per_mtok: 1, output_per_mtok: 1 }";
        let text =
            format!("version: 1\nstats:\n  prices:\n    {leak}: {price}\n    {leak}: {price}\n");
        let found = errors(&sources(&text, MINIMAL));
        assert_eq!(found.len(), 1, "{found:#?}");
        let shown = found[0].to_string();
        assert!(shown.contains("같은 키"), "{shown}");
        assert!(!shown.contains("LEAK7"), "{shown}");
        assert!(!shown.contains("Op5qRs8t"), "{shown}");
        assert!(found[0].location.is_some(), "{shown}");
    }
}

// --- dictionary.yaml -----------------------------------------------------------

fn with_dictionary(text: &str) -> Sources {
    sources(MINIMAL, MINIMAL).with(FileKind::Dictionary, text)
}

#[test]
fn empty_replacement_match_is_an_error() {
    let text = "version: 1\nreplacements:\n  - { match: '', to: x }\n";
    let errors = errors(&with_dictionary(text));
    find(
        &errors,
        "dictionary.yaml",
        "replacements[0].match",
        Severity::Error,
    );
}

#[test]
fn duplicate_replacement_match_warns_and_keeps_the_first() {
    // config.md 「dictionary.yaml」: 사전 쪽 문제는 그 규칙만 건너뛰고 경고한다.
    let text = "version: 1\nreplacements:\n  - { match: 리액트, to: React }\n  - { match: 리액트, to: react }\n  - { match: 뷰, to: Vue }\n";
    let loaded = load(&with_dictionary(text)).unwrap();
    find(
        &loaded.warnings,
        "dictionary.yaml",
        "replacements[1].match",
        Severity::Warning,
    );
    let kept: Vec<_> = loaded
        .value
        .dictionary
        .replacements
        .iter()
        .map(|r| (r.pattern.as_str(), r.to.as_str()))
        .collect();
    assert_eq!(kept, [("리액트", "React"), ("뷰", "Vue")]);

    let single = talkloft_config::parse_dictionary(Path::new("dictionary.yaml"), text).unwrap();
    assert_eq!(single.value.replacements.len(), 2);
}

#[test]
fn invalid_regex_rules_warn_and_are_left_out() {
    // 중복 규칙처럼 config 가 값에서 뺀다. core 는 받은 규칙만 쓴다(처리 자리가 하나다).
    let text = "version: 1\nreplacements:\n  - { match: '쿠버(네', regex: true, to: Kubernetes }\n  - { match: 뷰, to: Vue }\n";
    let loaded = load(&with_dictionary(text)).unwrap();
    find(
        &loaded.warnings,
        "dictionary.yaml",
        "replacements[0].match",
        Severity::Warning,
    );
    let kept: Vec<_> = loaded
        .value
        .dictionary
        .replacements
        .iter()
        .map(|r| r.pattern.as_str())
        .collect();
    assert_eq!(kept, ["뷰"]);
}

#[test]
fn duplicate_vocabulary_warns() {
    let warnings = warnings(&with_dictionary("version: 1\nvocabulary: [React, React]\n"));
    find(
        &warnings,
        "dictionary.yaml",
        "vocabulary[1]",
        Severity::Warning,
    );
}

// --- prompts/ -----------------------------------------------------------------

#[test]
fn style_base_rules() {
    let text = "version: 1\nstyles:\n  casual: { base: minimal }\n  terse: { base: terse2 }\n";
    let sources = sources(MINIMAL, MINIMAL).with(FileKind::Styles, text);
    let errors = errors(&sources);
    find(
        &errors,
        "prompts/styles.yaml",
        "styles.casual.base",
        Severity::Error,
    );
    find(
        &errors,
        "prompts/styles.yaml",
        "styles.terse.base",
        Severity::Error,
    );
}

#[test]
fn example_ids_unique_and_scopes_checked() {
    let text = "version: 1\nexamples:\n  - { id: e1, input: a, output: b, scope: { style: nope } }\n  - { id: e1, input: a, output: b, scope: { profile: ghost } }\n";
    let sources = sources(MINIMAL, MINIMAL).with(FileKind::Examples, text);
    let diagnostics = load(&sources).unwrap_err().0;
    find(
        &diagnostics,
        "prompts/examples.yaml",
        "examples[1].id",
        Severity::Error,
    );
    find(
        &diagnostics,
        "prompts/examples.yaml",
        "examples[0].scope.style",
        Severity::Warning,
    );
    find(
        &diagnostics,
        "prompts/examples.yaml",
        "examples[1].scope.profile",
        Severity::Warning,
    );
}

// --- 모아 보고, 없는 파일, 다시 읽기 --------------------------------------------

#[test]
fn errors_from_several_files_are_reported_together() {
    let config = "version: 1\nstt:\n  default: nope\nllm:\n  chain: [ghost]\n";
    let body = "  - id: a\n  - id: a\n";
    let sources = sources(config, &profiles(body)).with(
        FileKind::Dictionary,
        "version: 1\nreplacements:\n  - { match: '', to: x }\n",
    );
    let errors = errors(&sources);
    assert!(errors.len() >= 4, "{errors:#?}");
    find(&errors, "config.yaml", "stt.default", Severity::Error);
    find(&errors, "config.yaml", "llm.chain[0]", Severity::Error);
    find(&errors, "profiles.yaml", "profiles[1].id", Severity::Error);
    find(
        &errors,
        "dictionary.yaml",
        "replacements[0].match",
        Severity::Error,
    );
}

#[test]
fn a_broken_file_does_not_hide_errors_in_other_files() {
    let sources = sources("version: 1\nvad: [\n", &profiles("  - id: a\n  - id: a\n"));
    let errors = errors(&sources);
    assert!(errors.iter().any(|e| e.file.ends_with("config.yaml")));
    find(&errors, "profiles.yaml", "profiles[1].id", Severity::Error);
}

#[test]
fn missing_files_use_defaults_with_a_warning() {
    let loaded = load(&Sources::new("/cfg")).unwrap();
    assert_eq!(loaded.value.profiles.profiles.len(), 3);
    let missing: Vec<_> = loaded.warnings.iter().map(|w| w.file.clone()).collect();
    assert_eq!(
        missing,
        ["config.yaml", "profiles.yaml", "dictionary.yaml"].map(|f| Path::new("/cfg").join(f))
    );
}

#[test]
fn rules_md_is_read_verbatim() {
    let loaded =
        load(&sources(MINIMAL, MINIMAL).with_rules("종결 어미를 바꾸지 말 것.\n")).unwrap();
    assert_eq!(
        loaded.value.prompts.rules.as_deref(),
        Some("종결 어미를 바꾸지 말 것.\n")
    );
}

#[test]
fn duplicate_profile_ids_do_not_collide_with_themselves() {
    // id 중복이 원인이다. 같은 덮어쓰기가 두 프로필에 걸려 생기는 겹침 오류를 따로 내지 않는다.
    let config = "version: 1\nhotkeys:\n  profiles:\n    a: f5\n";
    let errors = errors(&sources(config, &profiles("  - id: a\n  - id: a\n")));
    find(&errors, "profiles.yaml", "profiles[1].id", Severity::Error);
    assert_eq!(errors.len(), 1, "{errors:#?}");
}

// --- config.yaml: 원격 STT와 STT 방식 (D-55) ------------------------------------

/// 기본 제공자 둘(`local`·`local-whisper`)에 원격 제공자 `remote`를 더한 `stt` 절.
fn stt_with_remote(extra_stt: &str, remote_fields: &str) -> String {
    format!(
        "version: 1\nstt:\n{extra_stt}  providers:\n    local: {{ type: transcribe_cpp, model: qwen3-asr-1.7b }}\n    local-whisper: {{ type: transcribe_cpp, model: whisper-large-v3-turbo }}\n    remote:\n      type: openai_compatible\n{remote_fields}"
    )
}

const REMOTE_FIELDS: &str =
    "      base_url: http://127.0.0.1:18178/v1\n      model: whisper-large-v3-turbo\n";

#[test]
fn remote_stt_provider_and_modes_load() {
    let config = stt_with_remote(
        "  mode: remote_first\n  remote: remote\n",
        "      base_url: http://100.64.0.10:8080/v1\n      model: whisper-large-v3-turbo\n      api_key: keychain:remote-stt\n      timeout_ms: 8000\n      vocabulary: false\n",
    );
    let profiles = profiles(
        "  - id: a\n    stt: { mode: remote_only }\n  - id: b\n    stt: { mode: local, provider: local-whisper }\n",
    );
    let loaded = load(&sources(&config, &profiles)).expect("읽힌다");
    let set = loaded.value;
    use talkloft_config::config_file::{SttMode, SttProviderType};
    assert_eq!(set.config.stt.mode, SttMode::RemoteFirst);
    assert_eq!(set.config.stt.remote.as_deref(), Some("remote"));
    let remote = &set.config.stt.providers["remote"];
    assert_eq!(remote.kind, SttProviderType::OpenaiCompatible);
    assert_eq!(remote.timeout_ms, Some(8000));
    assert!(!remote.sends_vocabulary());
    assert_eq!(set.profiles.profiles[0].stt.mode, Some(SttMode::RemoteOnly));
    assert_eq!(set.profiles.profiles[1].stt.mode, Some(SttMode::Local));
    assert!(set.stt_remote_in_use());
}

/// 원격 STT 는 `vocabulary` 를 생략하면 용어를 싣지 않는다(D-55). 켜려면 `vocabulary: true`.
#[test]
fn remote_stt_vocabulary_is_off_unless_turned_on() {
    let omitted = load(&sources(&stt_with_remote("", REMOTE_FIELDS), MINIMAL))
        .expect("읽힌다")
        .value;
    assert!(!omitted.config.stt.providers["remote"].sends_vocabulary());
    let on = stt_with_remote("", &format!("{REMOTE_FIELDS}      vocabulary: true\n"));
    let on = load(&sources(&on, MINIMAL)).expect("읽힌다").value;
    assert!(on.config.stt.providers["remote"].sends_vocabulary());
}

#[test]
fn stt_mode_defaults_to_local_and_remote_is_unused() {
    let set = load(&sources(MINIMAL, MINIMAL)).expect("읽힌다").value;
    assert_eq!(
        set.config.stt.mode,
        talkloft_config::config_file::SttMode::Local
    );
    assert_eq!(set.config.stt.remote, None);
    assert!(!set.stt_remote_in_use());
}

#[test]
fn transcribe_cpp_providers_refuse_remote_fields() {
    let text = "version: 1\nstt:\n  providers:\n    local:\n      type: transcribe_cpp\n      model: qwen3-asr-1.7b\n      base_url: http://x/v1\n      api_key: keychain:x\n      vocabulary: true\n";
    let errors = errors(&sources(text, MINIMAL));
    for key in ["base_url", "api_key", "vocabulary"] {
        find(
            &errors,
            "config.yaml",
            &format!("stt.providers.local.{key}"),
            Severity::Error,
        );
    }
}

#[test]
fn openai_compatible_stt_needs_base_url_and_model_and_refuses_local_fields() {
    let text = stt_with_remote(
        "",
        "      quant: q8_0\n      device: auto\n      model_path: /m.gguf\n",
    );
    let errors = errors(&sources(&text, MINIMAL));
    let at_provider: Vec<_> = errors
        .iter()
        .filter(|d| d.path == KeyPath::parse("stt.providers.remote"))
        .map(|d| d.message.clone())
        .collect();
    assert!(
        at_provider.iter().any(|m| m.contains("base_url")),
        "{at_provider:?}"
    );
    assert!(
        at_provider.iter().any(|m| m.contains("model")),
        "{at_provider:?}"
    );
    for key in ["quant", "device", "model_path"] {
        find(
            &errors,
            "config.yaml",
            &format!("stt.providers.remote.{key}"),
            Severity::Error,
        );
    }
}

#[test]
fn remote_stt_api_key_must_be_a_reference() {
    let text = stt_with_remote("", &format!("{REMOTE_FIELDS}      api_key: sk-CANARY\n"));
    let errors = errors(&sources(&text, MINIMAL));
    let error = find(
        &errors,
        "config.yaml",
        "stt.providers.remote.api_key",
        Severity::Error,
    );
    assert!(!error.to_string().contains("sk-CANARY"), "{error}");
}

#[test]
fn stt_default_must_be_a_local_model() {
    let text = stt_with_remote("  default: remote\n", REMOTE_FIELDS);
    let errors = errors(&sources(&text, MINIMAL));
    let error = find(&errors, "config.yaml", "stt.default", Severity::Error);
    assert!(
        error.message.contains("transcribe_cpp"),
        "{}",
        error.message
    );
}

#[test]
fn profile_stt_provider_must_be_a_local_model() {
    let text = stt_with_remote("", REMOTE_FIELDS);
    let errors = errors(&sources(
        &text,
        &profiles("  - id: a\n    stt: { provider: remote }\n"),
    ));
    find(
        &errors,
        "profiles.yaml",
        "profiles[0].stt.provider",
        Severity::Error,
    );
}

#[test]
fn stt_remote_must_be_a_defined_remote_provider() {
    let errors = errors(&sources("version: 1\nstt:\n  remote: local\n", MINIMAL));
    let error = find(&errors, "config.yaml", "stt.remote", Severity::Error);
    assert!(
        error.message.contains("openai_compatible"),
        "{}",
        error.message
    );

    let errors = self::errors(&sources("version: 1\nstt:\n  remote: nope\n", MINIMAL));
    find(&errors, "config.yaml", "stt.remote", Severity::Error);
}

#[test]
fn remote_mode_needs_stt_remote() {
    for mode in ["remote_first", "remote_only"] {
        let errors = errors(&sources(
            &format!("version: 1\nstt:\n  mode: {mode}\n"),
            MINIMAL,
        ));
        let error = find(&errors, "config.yaml", "stt.mode", Severity::Error);
        assert!(error.message.contains("stt.remote"), "{}", error.message);
    }
}

#[test]
fn a_disabled_profile_in_a_remote_mode_still_needs_stt_remote() {
    let errors = errors(&sources(
        MINIMAL,
        &profiles("  - id: a\n    enabled: false\n    stt: { mode: remote_only }\n"),
    ));
    find(
        &errors,
        "profiles.yaml",
        "profiles[0].stt.mode",
        Severity::Error,
    );
    assert!(
        !errors.iter().any(|d| d.path == KeyPath::parse("stt.mode")),
        "기기 설정은 local 이다: {errors:#?}"
    );
}

#[test]
fn an_unused_stt_remote_is_allowed_and_a_local_profile_needs_nothing() {
    let text = stt_with_remote("  remote: remote\n", REMOTE_FIELDS);
    let set = load(&sources(
        &text,
        &profiles("  - id: a\n    stt: { mode: local }\n"),
    ))
    .expect("원격을 쓰는 방식이 없어도 stt.remote 는 남아 있어도 된다")
    .value;
    assert!(!set.stt_remote_in_use());
}

#[test]
fn a_remote_route_name_that_equals_a_provider_id_is_refused() {
    // `remote>local` 이라는 이름의 이 기기 제공자가 있으면 `remote_first` 의 경로 이름이 그 제공자 하나로 풀린다.
    let text = format!(
        "{}    remote>local: {{ type: transcribe_cpp, model: qwen3-asr-1.7b }}\n",
        stt_with_remote("  mode: remote_first\n  remote: remote\n", REMOTE_FIELDS)
    );
    let errors = errors(&sources(&text, MINIMAL));
    let error = find(&errors, "config.yaml", "stt.mode", Severity::Error);
    assert!(error.message.contains("remote>local"), "{}", error.message);

    // 프로필의 경로도 본다.
    let text = format!(
        "{}    remote>local-whisper: {{ type: transcribe_cpp, model: qwen3-asr-1.7b }}\n",
        stt_with_remote("  remote: remote\n", REMOTE_FIELDS)
    );
    let errors = self::errors(&sources(
        &text,
        &profiles("  - id: a\n    stt: { mode: remote_first, provider: local-whisper }\n"),
    ));
    find(
        &errors,
        "profiles.yaml",
        "profiles[0].stt.mode",
        Severity::Error,
    );

    // `local` 경로는 이름의 제공자를 먼저 찾으므로 `>` 가 든 ID 도 그대로 쓴다.
    let text = format!(
        "{}    remote>local: {{ type: transcribe_cpp, model: qwen3-asr-1.7b }}\n",
        stt_with_remote("  default: remote>local\n", REMOTE_FIELDS)
    );
    load(&sources(&text, MINIMAL)).expect("local 경로는 겹침을 보지 않는다");
}

// --- config.yaml: 클라우드 STT 와 프로필 원격 (D-73) ---------------------------------

/// 기본 제공자 둘에 원격 제공자 `remote`(내 서버)와 클라우드 `deepgram`·`elevenlabs` 를 더한 `stt` 절.
fn stt_with_cloud(extra_stt: &str, deepgram: &str, elevenlabs: &str) -> String {
    format!(
        "{}    deepgram:\n      type: deepgram\n{deepgram}    elevenlabs:\n      type: elevenlabs\n{elevenlabs}",
        stt_with_remote(extra_stt, REMOTE_FIELDS)
    )
}

const CLOUD_KEY: &str = "      api_key: keychain:cloud\n";

#[test]
fn cloud_stt_providers_load_with_only_a_key() {
    use talkloft_config::config_file::SttProviderType;
    let text = stt_with_cloud(
        "  mode: remote_only\n  remote: deepgram\n",
        CLOUD_KEY,
        CLOUD_KEY,
    );
    let set = load(&sources(&text, MINIMAL)).expect("읽힌다").value;
    let stt = &set.config.stt;
    let deepgram = &stt.providers["deepgram"];
    assert_eq!(deepgram.kind, SttProviderType::Deepgram);
    assert_eq!(
        (&deepgram.model, &deepgram.base_url, &deepgram.language),
        (&None, &None, &None),
        "모델·주소·언어는 생략할 수 있다"
    );
    assert!(!deepgram.sends_vocabulary());
    let elevenlabs = &stt.providers["elevenlabs"];
    assert_eq!(elevenlabs.kind, SttProviderType::Elevenlabs);
    assert!(!elevenlabs.zero_retention(), "생략하면 거짓");
    assert!(set.stt_remote_in_use());
}

#[test]
fn cloud_stt_providers_read_every_optional_field() {
    let deepgram = format!(
        "{CLOUD_KEY}      model: nova-3-general\n      base_url: https://api.eu.deepgram.com/v1\n      language: multi\n      timeout_ms: 8000\n      vocabulary: true\n"
    );
    let elevenlabs = format!("{CLOUD_KEY}      model: scribe_v3\n      zero_retention: true\n");
    let text = stt_with_cloud("  remote: elevenlabs\n", &deepgram, &elevenlabs);
    let set = load(&sources(&text, MINIMAL)).expect("읽힌다").value;
    let deepgram = &set.config.stt.providers["deepgram"];
    assert_eq!(deepgram.model.as_deref(), Some("nova-3-general"));
    assert_eq!(deepgram.language.as_deref(), Some("multi"));
    assert_eq!(deepgram.timeout_ms, Some(8000));
    assert!(deepgram.sends_vocabulary());
    assert!(set.config.stt.providers["elevenlabs"].zero_retention());
}

#[test]
fn every_kind_but_transcribe_cpp_is_remote() {
    use talkloft_config::config_file::SttProviderType;
    let remote: Vec<_> = SttProviderType::ALL
        .into_iter()
        .filter(|k| k.is_remote())
        .map(SttProviderType::as_str)
        .collect();
    assert_eq!(remote, ["openai_compatible", "deepgram", "elevenlabs"]);
    let cloud: Vec<_> = SttProviderType::ALL
        .into_iter()
        .filter(|k| k.is_cloud())
        .map(SttProviderType::as_str)
        .collect();
    assert_eq!(cloud, ["deepgram", "elevenlabs"]);
}

#[test]
fn cloud_stt_needs_an_api_key_reference() {
    let text = stt_with_cloud("", "", "      model: scribe_v2\n");
    let errors = errors(&sources(&text, MINIMAL));
    for id in ["deepgram", "elevenlabs"] {
        let error = find(
            &errors,
            "config.yaml",
            &format!("stt.providers.{id}"),
            Severity::Error,
        );
        assert!(error.message.contains("api_key"), "{}", error.message);
    }
    // 참조가 아닌 키(값을 그대로 적음)는 다른 원격과 같이 거부하고 값을 싣지 않는다.
    let text = stt_with_cloud("", "      api_key: sk-CANARY\n", CLOUD_KEY);
    let errors = self::errors(&sources(&text, MINIMAL));
    let error = find(
        &errors,
        "config.yaml",
        "stt.providers.deepgram.api_key",
        Severity::Error,
    );
    assert!(!error.to_string().contains("sk-CANARY"), "{error}");
}

#[test]
fn cloud_stt_refuses_local_fields() {
    let local =
        format!("{CLOUD_KEY}      quant: q8_0\n      device: auto\n      model_path: /m.gguf\n");
    let text = stt_with_cloud("", &local, &local);
    let errors = errors(&sources(&text, MINIMAL));
    for id in ["deepgram", "elevenlabs"] {
        for key in ["quant", "device", "model_path"] {
            find(
                &errors,
                "config.yaml",
                &format!("stt.providers.{id}.{key}"),
                Severity::Error,
            );
        }
    }
}

/// `zero_retention` 은 ElevenLabs 만, `language`(제공자의 언어)는 클라우드 둘만 받는다. 그 회사에 없는 키를 바로
/// 거부한다(D-73 「근거」).
#[test]
fn zero_retention_is_elevenlabs_only_and_language_is_cloud_only() {
    let deepgram = format!("{CLOUD_KEY}      zero_retention: true\n");
    let mut text = stt_with_cloud("", &deepgram, CLOUD_KEY);
    text = text.replace(
        REMOTE_FIELDS,
        &format!("{REMOTE_FIELDS}      zero_retention: false\n      language: ko\n"),
    );
    text = text.replace(
        "local: { type: transcribe_cpp, model: qwen3-asr-1.7b }",
        "local: { type: transcribe_cpp, model: qwen3-asr-1.7b, language: ko, zero_retention: true }",
    );
    let errors = errors(&sources(&text, MINIMAL));
    for path in [
        "stt.providers.deepgram.zero_retention",
        "stt.providers.remote.zero_retention",
        "stt.providers.local.zero_retention",
        "stt.providers.remote.language",
        "stt.providers.local.language",
    ] {
        find(&errors, "config.yaml", path, Severity::Error);
    }
    assert_eq!(errors.len(), 5, "{errors:#?}");
}

#[test]
fn stt_remote_may_be_any_remote_kind() {
    for remote in ["remote", "deepgram", "elevenlabs"] {
        let text = stt_with_cloud(
            &format!("  mode: remote_first\n  remote: {remote}\n"),
            CLOUD_KEY,
            CLOUD_KEY,
        );
        load(&sources(&text, MINIMAL)).unwrap_or_else(|e| panic!("{remote}: {e}"));
    }
}

#[test]
fn profile_stt_remote_loads_and_overrides_the_device_remote() {
    let text = stt_with_cloud(
        "  mode: remote_first\n  remote: remote\n",
        CLOUD_KEY,
        CLOUD_KEY,
    );
    let set = load(&sources(
        &text,
        &profiles("  - id: coding\n    stt: { remote: remote }\n  - id: messenger\n    stt: { remote: deepgram, mode: remote_only }\n"),
    ))
    .expect("읽힌다")
    .value;
    assert_eq!(
        set.profiles.profiles[0].stt.remote.as_deref(),
        Some("remote")
    );
    assert_eq!(
        set.profiles.profiles[1].stt.remote.as_deref(),
        Some("deepgram")
    );
    let stt = &set.config.stt;
    assert_eq!(
        stt.route_name_with(
            talkloft_config::config_file::SttMode::RemoteFirst,
            Some("deepgram"),
            "local"
        ),
        "deepgram>local"
    );
    assert_eq!(
        stt.route_name(talkloft_config::config_file::SttMode::RemoteFirst, "local"),
        "remote>local",
        "생략하면 기기 stt.remote"
    );
}

#[test]
fn profile_stt_remote_must_be_a_defined_remote_provider() {
    let text = stt_with_cloud("", CLOUD_KEY, CLOUD_KEY);
    for (remote, needle) in [("local", "원격 종류"), ("nope", "nope")] {
        let errors = errors(&sources(
            &text,
            &profiles(&format!("  - id: a\n    stt: {{ remote: {remote} }}\n")),
        ));
        let error = find(
            &errors,
            "profiles.yaml",
            "profiles[0].stt.remote",
            Severity::Error,
        );
        assert!(error.message.contains(needle), "{}", error.message);
        assert_eq!(errors.len(), 1, "{errors:#?}");
    }
}

/// 원격을 쓰는 프로필은 자기 `stt.remote` 가 있으면 기기 `stt.remote` 가 없어도 된다. 둘 다 없으면 오류다(꺼진 프로필도).
#[test]
fn a_remote_profile_needs_its_own_or_the_device_remote() {
    let text = stt_with_cloud("", CLOUD_KEY, CLOUD_KEY);
    load(&sources(
        &text,
        &profiles(
            "  - id: a\n    enabled: false\n    stt: { mode: remote_only, remote: deepgram }\n",
        ),
    ))
    .expect("프로필의 원격이 있다");

    let errors = errors(&sources(
        &text,
        &profiles("  - id: a\n    enabled: false\n    stt: { mode: remote_only }\n"),
    ));
    let error = find(
        &errors,
        "profiles.yaml",
        "profiles[0].stt.mode",
        Severity::Error,
    );
    assert!(error.message.contains("stt.remote"), "{}", error.message);

    // 기기 방식이 원격인데 기기 `stt.remote` 가 없으면 config.yaml 이 알린다. 자기 원격을 둔 프로필은 따로 알리지 않는다.
    let text = stt_with_cloud("  mode: remote_only\n", CLOUD_KEY, CLOUD_KEY);
    let errors = self::errors(&sources(
        &text,
        &profiles("  - id: a\n    stt: { remote: elevenlabs }\n  - id: b\n"),
    ));
    find(&errors, "config.yaml", "stt.mode", Severity::Error);
    assert_eq!(errors.len(), 1, "{errors:#?}");
}

/// 원격 경로 이름이 다른 제공자 ID 와 같으면 오류인 규칙도 프로필의 원격 ID 로 만든 이름에 건다(D-73).
#[test]
fn a_profile_remote_route_name_that_equals_a_provider_id_is_refused() {
    let text = format!(
        "{}    deepgram>local: {{ type: transcribe_cpp, model: qwen3-asr-1.7b }}\n",
        stt_with_cloud(
            "  mode: remote_first\n  remote: remote\n",
            CLOUD_KEY,
            CLOUD_KEY
        )
    );
    let errors = errors(&sources(
        &text,
        &profiles("  - id: a\n    stt: { remote: deepgram }\n"),
    ));
    let error = find(
        &errors,
        "profiles.yaml",
        "profiles[0].stt.remote",
        Severity::Error,
    );
    assert!(
        error.message.contains("deepgram>local"),
        "{}",
        error.message
    );
    assert_eq!(
        errors.len(),
        1,
        "기기 경로(remote>local)는 겹치지 않는다: {errors:#?}"
    );
}

// --- Android (D-72 「Android 기본 설정」) ----------------------------------------

/// 전역 단축키 칸을 모두 비우고 이 기기 모델 칸이 없는 기기 설정(Android 기본과 같은 꼴).
const ANDROID_LIKE: &str = "version: 1\nhotkeys: { record: null, cancel: null }\nstt:\n  mode: remote_only\n  providers: {}\n";

fn paths(diagnostics: &[Diagnostic]) -> Vec<String> {
    diagnostics.iter().map(|d| d.path.to_string()).collect()
}

/// Android 는 이 기기 STT 모델(`stt.default`·프로필 `stt.provider`), 원격 방식의 원격 ID 필수, 전역·프로필 전용 단축키를
/// 보지 않는다. 같은 파일을 데스크톱 규칙으로 읽으면 그 자리마다 걸린다.
#[test]
fn android_does_not_check_local_stt_missing_remotes_or_hotkeys() {
    // 기기 녹음 단축키 표기가 틀렸고(`ctrl+`), 원격 방식인데 `stt.remote` 가 없고, 이 기기 모델 칸이 없다.
    let config = "version: 1\nhotkeys: { record: 'ctrl+', cancel: null }\nstt:\n  mode: remote_only\n  providers: {}\n";
    let source = sources(
        config,
        &profiles(
            "  - id: a\n    hotkey: { keys: q }\n    stt: { provider: nowhere, mode: remote_first }\n  - id: b\n    hotkey: { keys: right_cmd }\n  - id: c\n    hotkey: { keys: right_cmd }\n",
        ),
    );

    let desktop = errors(&source);
    assert_eq!(
        paths(&desktop),
        [
            "stt.default",
            "stt.mode",
            "hotkeys.record",
            "profiles[0].hotkey",
            "profiles[0].stt.provider",
            "profiles[0].stt.mode",
            "profiles[2].hotkey",
        ],
        "{desktop:#?}"
    );

    let android = ConfigSet::from_sources(&source, Platform::Android)
        .unwrap_or_else(|errors| panic!("Android 규칙으로는 통과해야 한다: {errors}"));
    assert_eq!(android.warnings, []);
}

/// Android 도 이 기기 모델·단축키와 상관없는 규칙은 그대로 본다: 원격 ID 가 가리키는 제공자, 원격 종류, VAD 값.
#[test]
fn android_keeps_the_rules_that_are_not_about_local_stt_or_hotkeys() {
    let config = format!("{ANDROID_LIKE}  remote: home\nvad: {{ pause_ms: 0 }}\n");
    let source = sources(
        &config,
        &profiles("  - id: a\n    stt: { remote: nowhere, mode: remote_only }\n"),
    );
    let errors = match ConfigSet::from_sources(&source, Platform::Android) {
        Ok(loaded) => panic!("걸려야 한다(경고 {:?})", loaded.warnings),
        Err(diagnostics) => diagnostics.errors().cloned().collect::<Vec<_>>(),
    };
    assert_eq!(
        paths(&errors),
        ["stt.remote", "vad.pause_ms", "profiles[0].stt.remote"],
        "{errors:#?}"
    );
}

// --- 통합 처리 (D-74) ------------------------------------------------------------

fn pipeline_config(body: &str) -> String {
    format!("version: 1\npipeline:\n{body}")
}

const HOME_RELAY: &str = "  relays:\n    home:\n      base_url: http://100.64.0.10:8790\n      token: keychain:relay-home\n";

#[test]
fn integrated_mode_needs_a_relay() {
    let errs = errors(&sources(
        &pipeline_config(&format!("  mode: integrated\n{HOME_RELAY}")),
        MINIMAL,
    ));
    find(&errs, "config.yaml", "pipeline.mode", Severity::Error);
}

#[test]
fn pipeline_relay_must_name_a_defined_relay() {
    let errs = errors(&sources(
        &pipeline_config(&format!("  relay: other\n{HOME_RELAY}")),
        MINIMAL,
    ));
    find(&errs, "config.yaml", "pipeline.relay", Severity::Error);
}

#[test]
fn integrated_mode_with_a_defined_relay_loads() {
    let loaded = load(&sources(
        &pipeline_config(&format!(
            "  mode: integrated\n  relay: home\n{HOME_RELAY}      timeout_ms: 5000\n      opus_kbps: 24\n"
        )),
        MINIMAL,
    ))
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded.warnings, []);
    let pipeline = &loaded.value.config.pipeline;
    let (id, relay) = pipeline.integrated_relay(None).unwrap();
    assert_eq!(id, "home");
    assert_eq!(relay.timeout_ms(), 5000);
    assert_eq!(relay.finish_timeout_ms(), 30_000);
}

#[test]
fn relay_token_must_be_a_keychain_reference() {
    let errs = errors(&sources(
        &pipeline_config(
            "  relays:\n    home:\n      base_url: https://relay.home.ts.net\n      token: env:RELAY_TOKEN\n",
        ),
        MINIMAL,
    ));
    find(
        &errs,
        "config.yaml",
        "pipeline.relays.home.token",
        Severity::Error,
    );
}

#[test]
fn relay_plaintext_token_is_refused_without_echoing_it() {
    const TOKEN: &str = "AbCdEf0123456789_-plain";
    let diagnostics = load(&sources(
        &pipeline_config(&format!(
            "  relays:\n    home:\n      base_url: https://relay.home.ts.net\n      token: {TOKEN}\n"
        )),
        MINIMAL,
    ))
    .unwrap_err();
    let text = diagnostics.to_string();
    assert!(!text.contains(TOKEN), "{text}");
    assert!(diagnostics.errors().next().is_some());
}

#[test]
fn plain_http_relay_is_refused_outside_loopback_and_private_networks() {
    let errs = errors(&sources(
        &pipeline_config(
            "  relays:\n    home:\n      base_url: http://relay.example.com\n      token: keychain:relay-home\n",
        ),
        MINIMAL,
    ));
    find(
        &errs,
        "config.yaml",
        "pipeline.relays.home.base_url",
        Severity::Error,
    );
}

#[test]
fn relay_timeouts_and_bitrate_are_range_checked() {
    let errs = errors(&sources(
        &pipeline_config(&format!(
            "{HOME_RELAY}      timeout_ms: 0\n      finish_timeout_ms: 0\n      opus_kbps: 1000\n"
        )),
        MINIMAL,
    ));
    for key in ["timeout_ms", "finish_timeout_ms", "opus_kbps"] {
        find(
            &errs,
            "config.yaml",
            &format!("pipeline.relays.home.{key}"),
            Severity::Error,
        );
    }
}

#[test]
fn relay_timeouts_have_an_upper_bound() {
    let errs = errors(&sources(
        &pipeline_config(&format!(
            "{HOME_RELAY}      timeout_ms: 60001\n      finish_timeout_ms: 120001\n"
        )),
        MINIMAL,
    ));
    for key in ["timeout_ms", "finish_timeout_ms"] {
        find(
            &errs,
            "config.yaml",
            &format!("pipeline.relays.home.{key}"),
            Severity::Error,
        );
    }
    let at_max = load(&sources(
        &pipeline_config(&format!(
            "{HOME_RELAY}      timeout_ms: 60000\n      finish_timeout_ms: 120000\n"
        )),
        MINIMAL,
    ));
    assert!(at_max.is_ok());
}

/// 동기화로 온 `integrated` 프로필이 릴레이 없는 기기에 와도 오류가 아니다 — 그 기기에서는 단계별로 처리한다(D-74).
#[test]
fn integrated_profile_without_a_relay_on_this_device_loads_and_runs_in_steps() {
    let loaded = load(&sources(
        MINIMAL,
        &profiles("  - id: phone\n    pipeline:\n      mode: integrated\n"),
    ))
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded.warnings, []);
    let set = loaded.value;
    let phone = set.profiles.get("phone").unwrap();
    use talkloft_config::pipeline::PipelineMode;
    assert_eq!(phone.pipeline.mode, Some(PipelineMode::Integrated));
    assert_eq!(
        set.config.pipeline.mode_for(Some(phone)),
        PipelineMode::Integrated
    );
    assert_eq!(set.config.pipeline.integrated_relay(Some(phone)), None);
}

/// 프로필 `steps` 는 기기 `integrated` 를 덮어쓴다. 프로필이 생략하면 기기 값이다.
#[test]
fn profile_pipeline_mode_overrides_the_device_mode() {
    let set = load(&sources(
        &pipeline_config(&format!("  mode: integrated\n  relay: home\n{HOME_RELAY}")),
        &profiles("  - id: steps\n    pipeline:\n      mode: steps\n  - id: inherit\n"),
    ))
    .unwrap_or_else(|e| panic!("{e}"))
    .value;
    let pipeline = &set.config.pipeline;
    assert_eq!(pipeline.integrated_relay(set.profiles.get("steps")), None);
    assert_eq!(
        pipeline
            .integrated_relay(set.profiles.get("inherit"))
            .map(|(id, _)| id),
        Some("home")
    );
}

/// D-75 「프로필」·「제외 앱」: Android 패키지 이름은 꼴만 본다(점으로 나뉜 두 마디 이상, 마디는 영문자로 시작). 대소문자는
/// 가리지 않고 받는다(`com.Slack`). 데스크톱도 같은 규칙으로 본다 — 동기화된 프로필이 기기마다 다르게 읽히지 않게.
#[test]
fn android_package_names_must_look_like_package_names() {
    let good = sources(
        "version: 1\ncontext:\n  exclude_apps: { android_package: [com.x8bit.bitwarden] }\n",
        &profiles(
            "  - id: m\n    match: { android_package: [com.Slack, com.kakao.talk, a.b_c.D9] }\n",
        ),
    );
    assert_eq!(warnings(&good), []);
    for platform in [Platform::MacOs, Platform::Android] {
        assert!(
            ConfigSet::from_sources(&good, platform).is_ok(),
            "{platform:?}"
        );
    }

    let bad = sources(
        "version: 1\ncontext:\n  exclude_apps: { android_package: [Bitwarden] }\n",
        &profiles(concat!(
            "  - id: m\n    match: { android_package: [com.Slack, slack.exe.1, '.com.x', com..x, 'com.x y', 1com.x] }\n",
            "    context: { exclude_apps: { android_package: [vault] } }\n",
        )),
    );
    let errors = errors(&bad);
    find(
        &errors,
        "config.yaml",
        "context.exclude_apps.android_package[0]",
        Severity::Error,
    );
    for i in 1..=5 {
        find(
            &errors,
            "profiles.yaml",
            &format!("profiles[0].match.android_package[{i}]"),
            Severity::Error,
        );
    }
    find(
        &errors,
        "profiles.yaml",
        "profiles[0].context.exclude_apps.android_package[0]",
        Severity::Error,
    );
    assert_eq!(errors.len(), 7, "{errors:#?}");
}

/// 목록만 쓴 `exclude_apps` 는 데스크톱 두 OS 몫이라 패키지 검증에 걸리지 않는다(옛 설정이 그대로 읽힌다).
#[test]
fn list_form_exclusions_do_not_become_android_packages() {
    let list = sources(
        "version: 1\ncontext:\n  exclude_apps: [KeePassXC.exe]\n",
        &profiles("  - id: m\n"),
    );
    assert!(ConfigSet::from_sources(&list, Platform::Android).is_ok());
}

/// 릴레이 ID 꼴(D-74 작업 F)은 경고다: 대문자·점 ID 를 가진 설정도 읽힌다(이미 저장된 설정 DB 를 막지 않는다).
#[test]
fn a_relay_id_outside_the_shape_is_a_warning_and_still_loads() {
    for id in ["Home", "my.relay", "a b"] {
        let config = pipeline_config(&format!(
            "  relays:\n    '{id}':\n      base_url: http://100.64.0.10:8790\n      token: keychain:relay-home\n"
        ));
        let warns = warnings(&sources(&config, MINIMAL));
        assert_eq!(warns.len(), 1, "{id}: {warns:#?}");
        assert_eq!(warns[0].severity, Severity::Warning);
        assert_eq!(
            warns[0].path,
            KeyPath::root().key("pipeline").key("relays").key(id),
            "{id}"
        );
    }
    let ok = pipeline_config(&format!("  relay: home\n{HOME_RELAY}"));
    assert_eq!(warnings(&sources(&ok, MINIMAL)), []);
}
