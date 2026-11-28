//! YAML 가져오기 시험. 규칙 원본은 docs/guides/design/config.md 「YAML 가져오기·내보내기」 「가져오기」.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;
use talkloft_config::settings::{
    Change, ImportFile, ImportMode, ImportOptions, Imported, Part, Settings, import,
    initial_settings, read_import_files,
};
use talkloft_config::{Diagnostics, KeyPath, Location, Platform, Severity};

fn options(mode: ImportMode) -> ImportOptions {
    ImportOptions {
        mode,
        platform: Platform::MacOs,
        home: Some(home()),
    }
}

fn home() -> PathBuf {
    std::env::temp_dir().join("talkloft-home")
}

fn file(part: Part, text: &str) -> ImportFile {
    ImportFile {
        part,
        path: PathBuf::from(part.file_name()),
        text: text.to_owned(),
    }
}

fn run(current: &Settings, mode: ImportMode, files: &[ImportFile]) -> Imported {
    match import(files, current, &options(mode)) {
        Ok(imported) => imported,
        Err(errors) => panic!("{errors}"),
    }
}

fn fail(current: &Settings, mode: ImportMode, files: &[ImportFile]) -> Diagnostics {
    match import(files, current, &options(mode)) {
        Ok(imported) => panic!("expected errors, got {:?}", imported.preview),
        Err(errors) => errors,
    }
}

fn keys(entries: &[talkloft_config::settings::Entry]) -> Vec<&str> {
    entries.iter().map(|e| e.key.as_str()).collect()
}

/// 1단계부터 쓰던 설정 DB: 처음 값에 1단계 기본 사전 네 줄이 사용자 행으로 있다(D-76 「기존 사용자」).
fn base() -> Settings {
    let initial = initial_settings(Platform::MacOs);
    let phase1 = file(
        Part::Dictionary,
        include_str!("fixtures/phase1-dictionary.yaml"),
    );
    run(&initial, ImportMode::Replace, &[phase1]).settings
}

/// 처음 값의 프로필이 가리키는 제공자(STT `local`, LLM `local`·`openai-fast`·`anthropic-fast`)만 둔 config.yaml 꼬리.
const PROVIDERS: &str = "stt:
  providers:
    local: { type: transcribe_cpp, model: whisper-small }
llm:
  providers:
    local: { type: openai_compatible, base_url: http://localhost:11434/v1, model: m }
";

fn abs_model() -> String {
    std::env::temp_dir()
        .join("x.gguf")
        .to_string_lossy()
        .into_owned()
}

const PROFILES_B_D: &str = "version: 1
profiles:
  - id: messenger
    name: 메신저(바뀜)
    llm: { style: casual }
  - id: notes
    name: 메모
";

// --- 바꾸기·합치기 ------------------------------------------------------------------

/// 바꾸기: 그 몫 전체를 파일 내용으로 바꾼다. 항목 몫은 파일에 없는 항목을 지움으로 표시한다.
#[test]
fn replace_removes_items_missing_from_the_file() {
    let imported = run(
        &base(),
        ImportMode::Replace,
        &[file(Part::Profiles, PROFILES_B_D)],
    );
    assert_eq!(
        keys(&imported.settings.profiles.items),
        ["messenger", "notes"]
    );
    assert_eq!(
        imported.settings.profiles.document,
        serde_json::Map::new(),
        "목록 밖 키(`default`)도 파일대로: 파일에 없으면 지운다"
    );
    let preview = &imported.preview.parts[0];
    assert_eq!(preview.part, Part::Profiles);
    assert_eq!(preview.profiles.added, ["notes"]);
    assert_eq!(preview.profiles.changed, ["messenger"]);
    assert_eq!(preview.profiles.removed, ["ai_coding", "document"]);
    assert_eq!(preview.keys.removed, [KeyPath::parse("default")]);
    assert_eq!(preview.counts(), (1, 1, 3));
    // 다른 몫은 그대로다.
    assert_eq!(imported.settings.config, base().config);
    assert_eq!(imported.settings.dictionary, base().dictionary);
}

/// 합치기: 자연 키가 같은 항목은 파일의 것으로 바꾸고(자리는 그대로), 새 항목은 끝에 더하고, 지우지 않는다.
/// `default`는 파일에 있을 때만 바꾼다.
#[test]
fn merge_replaces_by_natural_key_appends_new_and_removes_nothing() {
    let imported = run(
        &base(),
        ImportMode::Merge,
        &[file(Part::Profiles, PROFILES_B_D)],
    );
    let profiles = &imported.settings.profiles;
    assert_eq!(
        keys(&profiles.items),
        ["ai_coding", "messenger", "document", "notes"]
    );
    assert_eq!(profiles.items[1].body["name"], json!("메신저(바뀜)"));
    assert_eq!(profiles.document["default"], json!("messenger"));
    let preview = &imported.preview.parts[0];
    assert_eq!(preview.profiles.added, ["notes"]);
    assert_eq!(preview.profiles.changed, ["messenger"]);
    assert!(preview.profiles.removed.is_empty());
    assert_eq!(preview.counts(), (1, 1, 0));

    let with_default = run(
        &base(),
        ImportMode::Merge,
        &[file(
            Part::Profiles,
            "version: 1\ndefault: ai_coding\nprofiles: []\n",
        )],
    );
    assert_eq!(
        with_default.settings.profiles.document["default"],
        json!("ai_coding"),
        "파일의 `default`가 지금 값의 프로필을 가리켜도 된다"
    );
    assert_eq!(
        with_default.preview.parts[0].keys.changed,
        [KeyPath::parse("default")]
    );
}

#[test]
fn merge_dictionary_by_term_and_match() {
    let text = "version: 1
vocabulary: [Kubernetes, Svelte]
replacements:
  - match: 리액트
    to: React.js
  - match: 스벨트
    to: Svelte
";
    let imported = run(&base(), ImportMode::Merge, &[file(Part::Dictionary, text)]);
    let dictionary = &imported.settings.dictionary;
    assert_eq!(
        dictionary.vocabulary,
        ["React", "useEffect", "Kubernetes", "talkloft", "Svelte"]
    );
    assert_eq!(
        keys(&dictionary.replacements),
        [
            "리액트",
            "유즈 이펙트",
            "쿠버(네티스|네티즈)",
            "톡 로프트",
            "스벨트"
        ]
    );
    assert_eq!(dictionary.replacements[0].body["to"], json!("React.js"));
    let preview = &imported.preview.parts[0];
    assert_eq!(preview.vocabulary.added, ["Svelte"]);
    assert!(preview.vocabulary.changed.is_empty());
    assert_eq!(preview.replacements.added, ["스벨트"]);
    assert_eq!(preview.replacements.changed, ["리액트"]);
    assert_eq!(preview.counts(), (2, 1, 0));

    let replaced = run(
        &base(),
        ImportMode::Replace,
        &[file(Part::Dictionary, text)],
    );
    let preview = &replaced.preview.parts[0];
    assert_eq!(
        preview.vocabulary.removed,
        ["React", "useEffect", "talkloft"]
    );
    assert_eq!(
        preview.replacements.removed,
        ["유즈 이펙트", "쿠버(네티스|네티즈)", "톡 로프트"]
    );
    assert_eq!(preview.counts(), (2, 1, 6));
}

/// 합치기는 프로필과 사전만이다.
#[test]
fn merge_is_only_for_profiles_and_dictionary() {
    let errors = fail(
        &base(),
        ImportMode::Merge,
        &[file(Part::Config, "version: 1\nvad:\n  pause_ms: 300\n")],
    );
    let error = errors.errors().next().unwrap();
    assert_eq!(error.file, PathBuf::from("config.yaml"));
}

/// 기기 설정의 미리보기는 바뀐 키 경로다. 바꾸기라 파일에 없는 키는 앱 기본값이 된다(지움).
#[test]
fn config_preview_lists_changed_key_paths() {
    let mut text =
        talkloft_config::defaults::default_text(talkloft_config::FileKind::Config, Platform::MacOs)
            .unwrap()
            .into_owned();
    text = text.replace("pause_ms: 400", "pause_ms: 300");
    text = text.replace("      quant: q8_0\n      device: auto", "      quant: q4_k");
    text = text.replace("  chain: [anthropic-fast, local]", "  chain: [local]");
    let imported = run(&base(), ImportMode::Replace, &[file(Part::Config, &text)]);
    let preview = &imported.preview.parts[0];
    // 처음 값은 내장 기본값과 같은 키를 저장하지 않았으므로, 파일의 그 키들은 더함이다.
    assert!(preview.keys.added.contains(&KeyPath::parse("vad")));
    assert!(preview.keys.added.contains(&KeyPath::parse("stt.default")));
    assert!(!preview.keys.added.contains(&KeyPath::parse("stt")));
    assert_eq!(
        preview.keys.changed,
        [
            KeyPath::parse("llm.chain"),
            KeyPath::parse("stt.providers.local.quant"),
        ]
    );
    assert_eq!(
        preview.keys.removed,
        [KeyPath::parse("stt.providers.local.device")]
    );
    // 내장 기본값과 같은 값도 가져온 파일에 있으면 사용자 값으로 저장한다(처음 값 거르기는 새 DB에만).
    assert_eq!(imported.settings.config["vad"]["backend"], json!("silero"));
}

/// 쓰기 경로는 트랜잭션 안에서 지금 행을 다시 읽고 얹는다. 가져오기의 바꿀 것을 그 사이 바뀐 값에 다시 얹을 수 있다.
#[test]
fn import_change_reapplies_onto_newer_values() {
    let imported = run(
        &base(),
        ImportMode::Merge,
        &[file(Part::Profiles, PROFILES_B_D)],
    );
    let mut newer = base();
    newer.apply(&Change::AddTerm("Svelte".into())).unwrap();
    newer.profiles.items.remove(0);
    newer.apply(&imported.change).unwrap();
    assert_eq!(
        keys(&newer.profiles.items),
        ["messenger", "document", "notes"]
    );
    assert!(newer.dictionary.vocabulary.contains(&"Svelte".to_owned()));
}

// --- 모르는 키, 판 ---------------------------------------------------------------

/// 모르는 키는 경고하고 저장하지 않는다.
#[test]
fn unknown_keys_are_warned_and_not_stored() {
    let text = format!(
        "version: 1\nvad:\n  pause_ms: 300\n  pasue_ms: 500\nprofiles_typo: 1\n{PROVIDERS}"
    );
    let config = run(&base(), ImportMode::Replace, &[file(Part::Config, &text)]);
    assert_eq!(config.settings.config["vad"], json!({ "pause_ms": 300 }));
    assert!(!config.settings.config.contains_key("profiles_typo"));
    let paths: Vec<_> = config.warnings.iter().map(|w| w.path.to_string()).collect();
    assert_eq!(paths, ["profiles_typo", "vad.pasue_ms"]);
    assert!(
        config
            .warnings
            .iter()
            .all(|w| w.severity == Severity::Warning)
    );
    assert_eq!(
        config.warnings[1].location,
        Some(Location { line: 4, column: 3 })
    );

    let profiles = run(
        &base(),
        ImportMode::Replace,
        &[file(
            Part::Profiles,
            "version: 1\nprofiles:\n  - id: a\n    colour: red\n    output: { mdoe: auto }\n",
        )],
    );
    assert_eq!(
        profiles.settings.profiles.items[0].body,
        json!({ "output": {} }).as_object().unwrap().clone()
    );
    assert_eq!(profiles.warnings.len(), 2);
}

/// `version`이 앱이 아는 것보다 새것이면 경고하고 아는 키만 읽는다.
#[test]
fn newer_version_warns_and_keeps_known_keys_only() {
    let text = "version: 99\ndefault: a\nprofiles:\n  - id: a\n    future_option: 1\n";
    let imported = run(&base(), ImportMode::Replace, &[file(Part::Profiles, text)]);
    assert_eq!(imported.warnings[0].path, KeyPath::parse("version"));
    assert_eq!(imported.warnings.len(), 2);
    assert_eq!(
        imported.settings.profiles.items[0].body,
        serde_json::Map::new()
    );
    assert!(!imported.settings.profiles.document.contains_key("version"));
}

#[test]
fn missing_or_bad_version_is_an_error() {
    for text in ["profiles: []\n", "version: 0\n", "version: x\n"] {
        fail(&base(), ImportMode::Replace, &[file(Part::Profiles, text)]);
    }
}

// --- model_path ---------------------------------------------------------------

fn with_custom_model(path: &str) -> String {
    let text =
        talkloft_config::defaults::default_text(talkloft_config::FileKind::Config, Platform::MacOs)
            .unwrap()
            .into_owned();
    text.replace(
        "    # my-model:              # 카탈로그 밖 모델: model 대신 model_path (D-22)\n    #   type: transcribe_cpp\n    #   model_path: /path/to/model.gguf",
        &format!("    my-model:\n      type: transcribe_cpp\n      model_path: {path}"),
    )
}

/// `model_path`의 맨 앞 `~`는 홈 폴더로 펼쳐 절대 경로로 저장한다.
#[test]
fn tilde_in_model_path_expands_to_home() {
    let text = with_custom_model("~/models/mine.gguf");
    assert!(
        text.contains("my-model:"),
        "기본 YAML 의 주석 예시를 찾지 못했다"
    );
    let imported = run(&base(), ImportMode::Replace, &[file(Part::Config, &text)]);
    let expected = home().join("models/mine.gguf");
    assert_eq!(
        imported.settings.config["stt"]["providers"]["my-model"]["model_path"],
        json!(expected.to_string_lossy())
    );

    let bare = run(
        &base(),
        ImportMode::Replace,
        &[file(Part::Config, &with_custom_model("\"~\""))],
    );
    assert_eq!(
        bare.settings.config["stt"]["providers"]["my-model"]["model_path"],
        json!(home().to_string_lossy())
    );
}

/// 상대 경로는 검증 오류라 가져오기를 거부한다. 오류에는 줄·열과 키 경로가 붙는다.
#[test]
fn relative_model_path_is_rejected_with_its_location() {
    for path in ["models/mine.gguf", "~someone/mine.gguf"] {
        let text = with_custom_model(path);
        let errors = fail(&base(), ImportMode::Replace, &[file(Part::Config, &text)]);
        let error = errors.errors().next().unwrap();
        assert_eq!(
            error.path,
            KeyPath::parse("stt.providers.my-model.model_path"),
            "{path}"
        );
        let line = text
            .lines()
            .position(|l| l.contains("model_path:"))
            .unwrap()
            + 1;
        assert_eq!(error.location.map(|l| l.line), Some(line), "{path}");
        assert_eq!(error.file, PathBuf::from("config.yaml"));
    }
}

#[test]
fn tilde_without_a_known_home_is_an_error() {
    let mut opts = options(ImportMode::Replace);
    opts.home = None;
    let text = with_custom_model("~/mine.gguf");
    let errors = import(&[file(Part::Config, &text)], &base(), &opts).unwrap_err();
    assert_eq!(
        errors.errors().next().unwrap().path,
        KeyPath::parse("stt.providers.my-model.model_path")
    );
}

// --- 파일 간 검증, 오류 ------------------------------------------------------------

/// 파일 간 검증은 가져오는 몫과 지금 값의 나머지 몫을 합쳐 본다.
#[test]
fn cross_file_checks_use_the_current_values_for_other_parts() {
    let missing = "version: 1\nprofiles:\n  - id: a\n    stt: { provider: nope }\n";
    let errors = fail(
        &base(),
        ImportMode::Replace,
        &[file(Part::Profiles, missing)],
    );
    let error = errors.errors().next().unwrap();
    assert_eq!(error.file, PathBuf::from("profiles.yaml"));
    assert_eq!(error.path, KeyPath::parse("profiles[0].stt.provider"));
    assert_eq!(error.location.map(|l| l.line), Some(4));

    let present = "version: 1\nprofiles:\n  - id: a\n    stt: { provider: local-whisper }\n    llm: { chain: [openai-fast] }\n";
    run(
        &base(),
        ImportMode::Replace,
        &[file(Part::Profiles, present)],
    );

    // config.yaml 만 가져오면서 지금 프로필이 쓰는 제공자를 없애면 오류다.
    let text = with_custom_model(&abs_model()).replace("    local-whisper:\n      type: transcribe_cpp\n      model: whisper-large-v3-turbo\n      quant: q8_0\n", "");
    let mut current = base();
    current.profiles.items[0]
        .body
        .insert("stt".into(), json!({ "provider": "local-whisper" }));
    let errors = fail(&current, ImportMode::Replace, &[file(Part::Config, &text)]);
    let error = errors.errors().next().unwrap();
    assert_eq!(error.file, PathBuf::from("profiles"));
    assert_eq!(error.path, KeyPath::parse("profiles[0].stt.provider"));
}

#[test]
fn files_imported_together_are_checked_together() {
    let config = with_custom_model(&abs_model()).replace("my-model:", "mine:");
    let profiles = "version: 1\nprofiles:\n  - id: a\n    stt: { provider: mine }\n";
    run(
        &base(),
        ImportMode::Replace,
        &[file(Part::Config, &config), file(Part::Profiles, profiles)],
    );
}

#[test]
fn type_errors_carry_line_and_column_and_skip_cross_checks() {
    let errors = fail(
        &base(),
        ImportMode::Replace,
        &[
            file(Part::Config, "version: 1\nvad:\n  pause_ms: abc\n"),
            file(
                Part::Profiles,
                "version: 1\nprofiles:\n  - id: a\n    stt: { provider: nope }\n    display: { color: red }\n",
            ),
        ],
    );
    let found: Vec<_> = errors
        .errors()
        .map(|e| (e.file.clone(), e.path.to_string()))
        .collect();
    assert_eq!(
        found,
        [
            (PathBuf::from("config.yaml"), "vad.pause_ms".to_owned()),
            (
                PathBuf::from("profiles.yaml"),
                "profiles[0].display.color".to_owned()
            ),
        ],
        "읽지 못한 파일이 있으면 파일 간 검증(없는 제공자)은 건너뛰고, 다른 파일의 파일별 오류는 그대로 보고한다"
    );
    assert_eq!(
        errors.errors().next().unwrap().location,
        Some(Location {
            line: 3,
            column: 13
        })
    );
}

#[test]
fn plaintext_api_keys_are_rejected() {
    let text = "version: 1\nllm:\n  providers:\n    x: { type: anthropic, model: m, api_key: sk-ant-CANARY }\n";
    let errors = fail(&base(), ImportMode::Replace, &[file(Part::Config, text)]);
    assert!(!errors.to_string().contains("CANARY"), "{errors}");
}

#[test]
fn the_same_part_twice_is_an_error() {
    fail(
        &base(),
        ImportMode::Replace,
        &[
            file(Part::Dictionary, "version: 1\n"),
            ImportFile {
                part: Part::Dictionary,
                path: PathBuf::from("other/dictionary.yaml"),
                text: "version: 1\n".into(),
            },
        ],
    );
}

/// 같은 `match`가 두 번 나오면 경고하고 앞의 것만 저장한다.
#[test]
fn duplicate_dictionary_entries_keep_the_first() {
    let text = "version: 1\nvocabulary: [A, B, A]\nreplacements:\n  - { match: x, to: one }\n  - { match: x, to: two }\n";
    let imported = run(
        &base(),
        ImportMode::Replace,
        &[file(Part::Dictionary, text)],
    );
    assert_eq!(imported.settings.dictionary.vocabulary, ["A", "B"]);
    assert_eq!(imported.settings.dictionary.replacements.len(), 1);
    assert_eq!(
        imported.settings.dictionary.replacements[0].body["to"],
        json!("one")
    );
    assert_eq!(imported.warnings.len(), 2);
}

#[test]
fn prompt_parts_are_imported() {
    let imported = run(
        &base(),
        ImportMode::Replace,
        &[
            file(Part::PromptRules, "존댓말을 쓴다.\n"),
            file(
                Part::PromptStyles,
                "version: 1\nstyles:\n  formal:\n    base: polished\n    extra_rules: [존댓말]\n",
            ),
            file(
                Part::Profiles,
                "version: 1\nprofiles:\n  - id: a\n    llm: { style: formal }\n",
            ),
        ],
    );
    assert_eq!(
        imported.settings.prompt_rules.as_deref(),
        Some("존댓말을 쓴다.\n")
    );
    assert_eq!(
        imported.settings.prompt_styles["styles"]["formal"]["base"],
        json!("polished")
    );
    assert_eq!(imported.preview.parts.len(), 3);
}

// --- 파일 고르기 ----------------------------------------------------------------

fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// 파일 이름으로 몫을 안다. 폴더를 고르면 그 안의 이 이름 파일들을 고른 것으로 본다.
#[test]
fn files_are_recognised_by_name_and_folders_are_expanded() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "config.yaml", "version: 1\n");
    write(dir.path(), "prompts/rules.md", "규칙\n");
    write(dir.path(), "notes.txt", "무시");
    let files = read_import_files(&[dir.path().to_path_buf()]).unwrap();
    let parts: Vec<_> = files.iter().map(|f| f.part).collect();
    assert_eq!(parts, [Part::Config, Part::PromptRules]);
    assert_eq!(files[1].text, "규칙\n");
    assert_eq!(files[1].path, dir.path().join("prompts/rules.md"));

    let single = dir.path().join("elsewhere/styles.yaml");
    write(dir.path(), "elsewhere/styles.yaml", "version: 1\n");
    let files = read_import_files(&[single]).unwrap();
    assert_eq!(files[0].part, Part::PromptStyles);
}

#[test]
fn unknown_file_names_empty_folders_and_duplicates_are_errors() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "settings.yaml", "version: 1\n");
    assert!(read_import_files(&[dir.path().join("settings.yaml")]).is_err());
    let empty = tempfile::tempdir().unwrap();
    assert!(read_import_files(&[empty.path().to_path_buf()]).is_err());
    write(dir.path(), "a/config.yaml", "version: 1\n");
    write(dir.path(), "b/config.yaml", "version: 1\n");
    assert!(read_import_files(&[dir.path().join("a/config.yaml"), dir.path().join("b")]).is_err());
    assert!(read_import_files(&[dir.path().join("missing.yaml")]).is_err());
}

// --- 합치기의 파일별 검증 ---------------------------------------------------------

/// 합치기는 합친 몫의 몫별 검증을 파일만으로 한다. 파일 안의 잘못된 정규식·단축키 표기·색·겹친 `id`는 파일 줄·열로
/// 거부되고 아무것도 바뀌지 않는다(그대로 저장하면 다음 시작 때 설정 DB를 읽지 못한다).
#[test]
fn merge_rejects_per_file_errors_with_file_locations() {
    let text = "version: 1
profiles:
  - id: bad
    match: { window_title: ['(unclosed'] }
    hotkey: 'notakey+++'
    display: { color: red }
  - id: bad
";
    let errors = fail(&base(), ImportMode::Merge, &[file(Part::Profiles, text)]);
    let found: Vec<_> = errors
        .errors()
        .map(|e| (e.path.to_string(), e.location.map(|l| l.line)))
        .collect();
    for (path, line) in [
        ("profiles[0].match.window_title[0]", 4),
        ("profiles[0].hotkey", 5),
        ("profiles[0].display.color", 6),
        ("profiles[1].id", 7),
    ] {
        assert!(
            found.contains(&(path.to_owned(), Some(line))),
            "{path}:{line} 이 없다: {found:?}"
        );
    }
    assert!(
        errors
            .errors()
            .all(|e| e.file.as_path() == std::path::Path::new("profiles.yaml"))
    );
}

#[test]
fn merge_rejects_empty_dictionary_match_with_its_location() {
    let text = "version: 1\nreplacements:\n  - match: ''\n    to: x\n";
    let errors = fail(&base(), ImportMode::Merge, &[file(Part::Dictionary, text)]);
    let error = errors.errors().next().unwrap();
    assert_eq!(error.path, KeyPath::parse("replacements[0].match"));
    assert_eq!(error.location.map(|l| l.line), Some(3));
    assert_eq!(error.file, PathBuf::from("dictionary.yaml"));
}

/// 합치기의 `default`는 합친 목록에서 찾지만, 합친 목록에도 없으면 파일 자리의 오류다.
#[test]
fn merge_rejects_a_default_missing_from_the_merged_list() {
    let errors = fail(
        &base(),
        ImportMode::Merge,
        &[file(
            Part::Profiles,
            "version: 1\ndefault: nope\nprofiles: []\n",
        )],
    );
    let error = errors.errors().next().unwrap();
    assert_eq!(error.path, KeyPath::parse("default"));
    assert_eq!(error.location.map(|l| l.line), Some(2));
}

// --- 순서 바뀜 -------------------------------------------------------------------

/// 프로필 순서는 매칭 순서, 용어 순서는 우선순위다. 항목이 같고 순서만 바뀐 목록도 미리보기가 비지 않는다.
/// 순서 바뀜은 「바뀜」 수에 넣지 않고 따로 표시한다 — 본문은 그대로라 「바뀜」 목록에 넣으면 무엇이 바뀌었는지 오해한다.
#[test]
fn preview_shows_a_reordered_list() {
    let before = base();
    let mut after = before.clone();
    after.profiles.items.reverse();
    after.dictionary.vocabulary.swap(0, 1);
    let preview =
        talkloft_config::settings::preview(&before, &after, &[Part::Profiles, Part::Dictionary]);
    let profiles = &preview.parts[0];
    assert!(profiles.profiles.reordered);
    assert_eq!(profiles.counts(), (0, 0, 0));
    assert!(!profiles.is_empty());
    let dictionary = &preview.parts[1];
    assert!(dictionary.vocabulary.reordered);
    assert!(!dictionary.replacements.reordered);
    assert!(!dictionary.is_empty());

    // 끝에 더하거나 지우기만 하면 남은 항목의 순서는 그대로다.
    let imported = run(
        &before,
        ImportMode::Merge,
        &[file(Part::Profiles, PROFILES_B_D)],
    );
    assert!(!imported.preview.parts[0].profiles.reordered);
    let replaced = run(
        &before,
        ImportMode::Replace,
        &[file(Part::Profiles, PROFILES_B_D)],
    );
    assert!(!replaced.preview.parts[0].profiles.reordered);
}

// --- 입력 키 단축키 (D-36) ---------------------------------------------------------

/// D-36 「결정」: 가져오기 검증에도 입력 키 규칙을 건다. 거부되면 그 키 경로와 이유를 보이고 아무것도 바꾸지 않는다.
#[test]
fn import_refuses_typing_keys_for_always_registered_hotkeys() {
    let text = format!(
        "version: 1\nhotkeys:\n  record: a\n  paste_last: shift+a\n  profiles:\n    ai_coding: space\n{PROVIDERS}"
    );
    let errors = fail(&base(), ImportMode::Replace, &[file(Part::Config, &text)]);
    let mut paths: Vec<_> = errors.errors().map(|e| e.path.to_string()).collect();
    paths.sort();
    assert_eq!(
        paths,
        [
            "hotkeys.paste_last",
            "hotkeys.profiles.ai_coding",
            "hotkeys.record"
        ]
    );
    assert!(
        errors
            .errors()
            .all(|e| e.file == Path::new("config.yaml") && e.message.contains("수정 키")),
        "{errors}"
    );

    let profiles = "version: 1\nprofiles:\n  - id: messenger\n    hotkey: space\n";
    let errors = fail(
        &base(),
        ImportMode::Merge,
        &[file(Part::Profiles, profiles)],
    );
    let error = errors.errors().next().unwrap();
    assert_eq!(error.path, KeyPath::parse("profiles[0].hotkey"));
}

#[test]
fn import_accepts_cancel_escape_function_keys_and_combinations() {
    let text = format!(
        "version: 1\nhotkeys:\n  record: f5\n  cancel: escape\n  paste_last: ctrl+alt+space\n{PROVIDERS}"
    );
    let imported = run(&base(), ImportMode::Replace, &[file(Part::Config, &text)]);
    assert_eq!(
        imported.settings.config["hotkeys"],
        json!({ "record": "f5", "cancel": "escape", "paste_last": "ctrl+alt+space" })
    );
}
