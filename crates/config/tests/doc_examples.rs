//! 설계 문서의 예시 YAML이 그대로 읽히는지 본다(구현 안내 작업 2 완료 조건).
//!
//! 예시는 픽스처로 복사하지 않고 `docs/guides/` 문서에서 직접 뽑는다. 문서나 코드 한쪽만
//! 바뀌면 이 시험이 깨진다. 문서에 YAML 블록이 새로 생기면 `EXPECTED`에 분류를 더해야
//! `every_yaml_block_in_guides_is_classified`가 통과한다.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use talkloft_config::defaults::default_text;
use talkloft_config::schema::{json_schema, yaml_to_json};
use talkloft_config::settings::{
    ImportFile, ImportMode, ImportOptions, Part, Settings, import, initial_settings,
};
use talkloft_config::{
    ConfigSet, Diagnostics, FileKind, Platform, Sources, parse_config, parse_dictionary,
    parse_examples, parse_profiles, parse_styles,
};

/// 블록을 어떻게 읽는가.
#[derive(Debug, Clone, Copy)]
enum Use {
    /// 완전한 파일.
    File(FileKind),
    /// 파일 일부(`version` 없이 몇 개 섹션만). `version: 1`을 붙여 읽는다.
    Fragment(FileKind),
    /// 프로필 하나의 키 일부. 프로필 하나로 감싸 읽는다.
    ProfileFragment,
    /// 한 블록에 파일 여럿이 주석 머리(`# profiles.yaml` 등)로 나뉘어 있다.
    Split(&'static [(&'static str, Use)]),
    /// 언어 팩 파일(`pack.yaml`, D-76). 팩 로더와 팩 스키마로 읽는다.
    Pack,
    /// 설정 파일이 아니다. 이유.
    NotConfig(&'static str),
}

use Use::*;

const EXPECTED: &[(&str, &[Use])] = &[
    (
        "design/config.md",
        &[
            File(FileKind::Config),
            File(FileKind::Profiles),
            File(FileKind::Dictionary),
            Fragment(FileKind::Dictionary),
        ],
    ),
    ("design/hotkeys-profiles.md", &[File(FileKind::Profiles)]),
    (
        "design/language-packs.md",
        &[Pack, Fragment(FileKind::Dictionary), ProfileFragment],
    ),
    ("design/logging.md", &[Fragment(FileKind::Config)]),
    ("design/stats-dashboard.md", &[Fragment(FileKind::Config)]),
    (
        "design/playground.md",
        &[
            File(FileKind::Styles),
            File(FileKind::Examples),
            NotConfig("`talkloft prompt propose`의 변경안(patch.yaml). 설정 파일이 아니라 core 몫"),
            NotConfig("변경안 전체 문법. core `playground::Patch` 가 읽는다(core 시험)"),
        ],
    ),
    ("design/text-insertion.md", &[ProfileFragment]),
    (
        "design/relay.md",
        &[Fragment(FileKind::Config), ProfileFragment],
    ),
    (
        "design/selection-context.md",
        &[ProfileFragment, Fragment(FileKind::Config)],
    ),
    (
        "design/evaluation.md",
        &[NotConfig("평가 매니페스트. talkloft-eval 몫")],
    ),
    (
        "plan/mvp.md",
        &[Split(&[
            ("# config.yaml", Fragment(FileKind::Config)),
            ("# profiles.yaml", Fragment(FileKind::Profiles)),
        ])],
    ),
];

struct Block {
    doc: String,
    /// 문서에서 여는 펜스 다음 줄의 번호(1부터).
    first_line: usize,
    text: String,
}

fn guides_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/guides")
}

fn markdown_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            markdown_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "md") {
            out.push(path);
        }
    }
}

/// `docs/guides/` 아래 모든 ```yaml 블록. 문서 경로는 guides 기준 상대 경로.
fn yaml_blocks() -> BTreeMap<String, Vec<Block>> {
    let root = guides_dir();
    let mut files = Vec::new();
    markdown_files(&root, &mut files);
    let mut blocks: BTreeMap<String, Vec<Block>> = BTreeMap::new();
    for file in files {
        let doc = file
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let text = fs::read_to_string(&file).unwrap();
        let mut current: Option<Block> = None;
        for (i, line) in text.lines().enumerate() {
            match &mut current {
                None if line.trim_start().starts_with("```yaml") => {
                    current = Some(Block {
                        doc: doc.clone(),
                        first_line: i + 2,
                        text: String::new(),
                    });
                }
                Some(_) if line.trim_start().starts_with("```") => {
                    let block = current.take().unwrap();
                    blocks.entry(doc.clone()).or_default().push(block);
                }
                Some(block) => {
                    block.text.push_str(line);
                    block.text.push('\n');
                }
                None => {}
            }
        }
    }
    blocks
}

fn block<'a>(blocks: &'a BTreeMap<String, Vec<Block>>, doc: &str, index: usize) -> &'a Block {
    &blocks[doc][index]
}

/// 그 종류의 파일로 읽고 그 파일 안에서 검증한다. 경고도 실패로 본다.
fn parse_as(kind: FileKind, label: &str, text: &str) -> Result<(), Diagnostics> {
    let path = Path::new(label);
    let warnings = match kind {
        FileKind::Config => parse_config(path, text)?.warnings,
        FileKind::Profiles => parse_profiles(path, text)?.warnings,
        FileKind::Dictionary => parse_dictionary(path, text)?.warnings,
        FileKind::Styles => parse_styles(path, text)?.warnings,
        FileKind::Examples => parse_examples(path, text)?.warnings,
    };
    if warnings.is_empty() {
        Ok(())
    } else {
        Err(Diagnostics(warnings))
    }
}

fn schema_errors(kind: FileKind, text: &str) -> Vec<String> {
    let schema = json_schema(kind);
    let validator = jsonschema::validator_for(&schema).unwrap();
    let instance = yaml_to_json(text).unwrap();
    validator
        .iter_errors(&instance)
        .map(|e| format!("{} at {}", e, e.instance_path()))
        .collect()
}

fn as_fragment(text: &str) -> String {
    format!("version: 1\n{text}")
}

fn as_profile(text: &str) -> String {
    let mut out = String::from("version: 1\nprofiles:\n  - id: fragment\n");
    for line in text.lines() {
        if line.trim().is_empty() {
            out.push('\n');
        } else {
            out.push_str("    ");
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// 머리 주석으로 블록을 나눈다. 각 조각은 그 머리 줄부터 다음 머리 줄 전까지다.
fn split<'a>(text: &'a str, parts: &[(&str, Use)]) -> Vec<(String, Use)> {
    let lines: Vec<&'a str> = text.lines().collect();
    let starts: Vec<usize> = parts
        .iter()
        .map(|(marker, _)| {
            lines
                .iter()
                .position(|line| line.starts_with(marker))
                .unwrap_or_else(|| panic!("머리 `{marker}`가 블록에 없다"))
        })
        .collect();
    parts
        .iter()
        .enumerate()
        .map(|(i, (_, part_use))| {
            let end = starts.get(i + 1).copied().unwrap_or(lines.len());
            (lines[starts[i]..end].join("\n") + "\n", *part_use)
        })
        .collect()
}

/// 블록 하나를 분류대로 읽는다. 읽은 YAML 문서 수를 돌려준다.
fn check(block: &Block, block_use: Use) -> usize {
    let label = format!("docs/guides/{}:{}", block.doc, block.first_line);
    match block_use {
        File(kind) => check_file(kind, &label, &block.text),
        Fragment(kind) => check_file(kind, &label, &as_fragment(&block.text)),
        ProfileFragment => check_file(FileKind::Profiles, &label, &as_profile(&block.text)),
        Split(parts) => split(&block.text, parts)
            .into_iter()
            .map(|(text, part_use)| {
                let part = Block {
                    doc: block.doc.clone(),
                    first_line: block.first_line,
                    text,
                };
                check(&part, part_use)
            })
            .sum(),
        Pack => {
            if let Err(errors) = talkloft_config::packs::parse_pack(Path::new(&label), &block.text)
            {
                panic!("{label} (pack): {errors:#?}\n---\n{}", block.text);
            }
            let schema = talkloft_config::packs::json_schema();
            let validator = jsonschema::validator_for(&schema).unwrap();
            let instance = yaml_to_json(&block.text).unwrap();
            let errors: Vec<String> = validator
                .iter_errors(&instance)
                .map(|e| e.to_string())
                .collect();
            assert_eq!(errors, Vec::<String>::new(), "{label}");
            1
        }
        NotConfig(reason) => {
            assert!(!reason.is_empty());
            0
        }
    }
}

fn check_file(kind: FileKind, label: &str, text: &str) -> usize {
    if let Err(diagnostics) = parse_as(kind, label, text) {
        panic!("{label} ({kind:?}):\n{diagnostics}\n---\n{text}");
    }
    assert_eq!(schema_errors(kind, text), Vec::<String>::new(), "{label}");
    1
}

#[test]
fn every_yaml_block_in_guides_is_classified() {
    let blocks = yaml_blocks();
    let found: BTreeMap<&str, usize> = blocks
        .iter()
        .map(|(doc, b)| (doc.as_str(), b.len()))
        .collect();
    let expected: BTreeMap<&str, usize> = EXPECTED
        .iter()
        .map(|(doc, uses)| (*doc, uses.len()))
        .collect();
    assert_eq!(found, expected);
}

#[test]
fn design_yaml_examples_are_read_as_written() {
    let blocks = yaml_blocks();
    let mut total = 0;
    let mut read_blocks = 0;
    let mut documents = 0;
    for (doc, uses) in EXPECTED {
        for (i, block_use) in uses.iter().enumerate() {
            total += 1;
            let read = check(block(&blocks, doc, i), *block_use);
            if read > 0 {
                read_blocks += 1;
            }
            documents += read;
        }
    }
    // 보고서의 수와 맞춘다: 블록 21개 중 18개를 읽고(YAML 문서 19개, 언어 팩 문서의 팩·사전·프로필 예시 셋과 relay.md 의 기기·프로필 조각 둘
    // 포함), 3개는 설정이 아니다(변경안 두 블록은 core 시험 `the_patch_examples_in_the_design_doc_parse` 가 읽는다).
    assert_eq!((total, read_blocks, documents), (21, 18, 19));
}

fn config_md(index: usize) -> String {
    block(&yaml_blocks(), "design/config.md", index)
        .text
        .clone()
}

#[test]
fn config_md_examples_load_together_without_warnings() {
    let blocks = yaml_blocks();
    let playground = |i| block(&blocks, "design/playground.md", i).text.clone();
    let sources = Sources::new("/cfg")
        .with(FileKind::Config, config_md(0))
        .with(FileKind::Profiles, config_md(1))
        .with(FileKind::Dictionary, config_md(2))
        .with(FileKind::Styles, playground(0))
        .with(FileKind::Examples, playground(1));
    let loaded = ConfigSet::from_sources(&sources, Platform::MacOs).unwrap();
    assert_eq!(loaded.warnings, []);
    let profiles = &loaded.value.profiles;
    assert_eq!(profiles.default.as_deref(), Some("messenger"));
    assert_eq!(profiles.profiles.len(), 3);
    assert_eq!(profiles.profiles[0].display.icon.as_deref(), Some("⌘"));
}

#[test]
fn hotkeys_profiles_example_loads_with_config_md() {
    // 제공자(local-whisper, anthropic-fast)와 단축키(right_cmd, ctrl+alt+e)는 config.md 예시와 맞고,
    // `default: messenger`가 가리키는 프로필도 블록 안에 있다.
    let text = block(&yaml_blocks(), "design/hotkeys-profiles.md", 0)
        .text
        .clone();
    let sources = Sources::new("/cfg")
        .with(FileKind::Config, config_md(0))
        .with(FileKind::Profiles, text)
        .with(FileKind::Dictionary, config_md(2));
    let loaded = ConfigSet::from_sources(&sources, Platform::MacOs).unwrap();
    assert_eq!(loaded.warnings, []);
    assert_eq!(loaded.value.profiles.default.as_deref(), Some("messenger"));
    assert!(loaded.value.profiles.get("messenger").is_some());
}

#[test]
fn default_files_say_the_same_as_config_md() {
    for (index, kind) in [FileKind::Config, FileKind::Profiles, FileKind::Dictionary]
        .into_iter()
        .enumerate()
    {
        let default = default_text(kind, Platform::MacOs).unwrap();
        assert_eq!(
            yaml_to_json(&default).unwrap(),
            yaml_to_json(&config_md(index)).unwrap(),
            "{kind:?}"
        );
    }
}

fn import_options() -> ImportOptions {
    ImportOptions {
        mode: ImportMode::Replace,
        platform: Platform::MacOs,
        home: None,
    }
}

fn import_file(part: Part, label: &str, text: String) -> ImportFile {
    ImportFile {
        part,
        path: PathBuf::from(label),
        text,
    }
}

/// 구현 안내 작업 11: 설계 문서의 예시 YAML이 가져오기로 그대로 들어간다(경고 없이). 들어간 값을 읽으면 같은 파일을
/// 옛 파일 읽기 길로 읽은 것과 같은 설정이다.
#[test]
fn config_md_examples_import_as_written() {
    let blocks = yaml_blocks();
    let playground = |i| block(&blocks, "design/playground.md", i).text.clone();
    let files = [
        import_file(Part::Config, "config.md:config", config_md(0)),
        import_file(Part::Profiles, "config.md:profiles", config_md(1)),
        import_file(Part::Dictionary, "config.md:dictionary", config_md(2)),
        import_file(Part::PromptStyles, "playground.md:styles", playground(0)),
        import_file(
            Part::PromptExamples,
            "playground.md:examples",
            playground(1),
        ),
    ];
    let imported = import(&files, &Settings::default(), &import_options()).unwrap();
    assert_eq!(imported.warnings, []);
    let read = imported.settings.to_config_set(Platform::MacOs).unwrap();
    assert_eq!(read.warnings, []);

    let sources = Sources::new("/cfg")
        .with(FileKind::Config, config_md(0))
        .with(FileKind::Profiles, config_md(1))
        .with(FileKind::Dictionary, config_md(2))
        .with(FileKind::Styles, playground(0))
        .with(FileKind::Examples, playground(1));
    let from_files = ConfigSet::from_sources(&sources, Platform::MacOs).unwrap();
    assert_eq!(read.value, from_files.value);
}

/// 다른 설계 문서의 완전한 파일 예시(hotkeys-profiles.md의 profiles.yaml)도 처음 값 위에 가져오기로 들어간다.
#[test]
fn hotkeys_profiles_example_imports_onto_initial_values() {
    let text = block(&yaml_blocks(), "design/hotkeys-profiles.md", 0)
        .text
        .clone();
    let files = [import_file(Part::Profiles, "hotkeys-profiles.md", text)];
    let imported = import(
        &files,
        &initial_settings(Platform::MacOs),
        &import_options(),
    )
    .unwrap();
    assert_eq!(imported.warnings, []);
}

/// 블록 안의 주석 처리된 예시 중 `keys` 로 시작하는 것을 푼다. 키 줄(`# <키>:`)과, 그 바로 아래 같은 들여쓰기의 이어지는
/// 주석 줄(`#   <하위 키>`)을 함께 푼다.
fn uncomment(text: &str, keys: &[&str]) -> String {
    let mut out = String::new();
    let mut inside: Option<usize> = None;
    for line in text.lines() {
        let indent = line.len() - line.trim_start_matches(' ').len();
        let rest = &line[indent..];
        if let Some(body) = rest.strip_prefix("# ") {
            if keys.iter().any(|k| body.starts_with(&format!("{k}:"))) {
                out.push_str(&format!("{}{body}\n", " ".repeat(indent)));
                inside = Some(indent);
                continue;
            }
            if inside == Some(indent) && body.starts_with("  ") {
                out.push_str(&format!("{}{body}\n", " ".repeat(indent)));
                continue;
            }
        }
        inside = None;
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// config.md 예시의 주석 처리된 원격 STT 예(D-55 내 서버, D-73 클라우드 둘, 기기 `stt.mode`·`stt.remote`, 프로필
/// `stt.mode`·`stt.remote`)는 기본값과 같아야 하는 예시라 주석으로 남는다(`default_files_say_the_same_as_config_md`).
/// 그 주석을 풀어도 경고 없이 읽히는지 본다 — 문서의 예가 코드가 받는 꼴이다.
#[test]
fn config_md_commented_remote_stt_examples_load_when_uncommented() {
    let config = uncomment(&config_md(0), &["mode", "remote", "deepgram", "elevenlabs"])
        .replace("\n  mode: local ", "\n  mode: remote_first ");
    let profiles = uncomment(&config_md(1), &["mode", "remote"])
        .replace("\n      mode: local ", "\n      mode: remote_only ");
    for (needle, text) in [
        ("\n  mode: remote_first ", &config),
        ("\n  remote: remote ", &config),
        ("\n    deepgram: ", &config),
        ("\n      type: deepgram\n", &config),
        ("\n      zero_retention: true ", &config),
        ("\n      mode: remote_only ", &profiles),
        ("\n      remote: deepgram ", &profiles),
    ] {
        assert!(
            text.contains(needle),
            "{needle:?} 가 풀리지 않았다:\n{text}"
        );
    }
    assert_eq!(
        schema_errors(FileKind::Config, &config),
        Vec::<String>::new()
    );
    assert_eq!(
        schema_errors(FileKind::Profiles, &profiles),
        Vec::<String>::new()
    );
    let sources = Sources::new("/cfg")
        .with(FileKind::Config, config)
        .with(FileKind::Profiles, profiles)
        .with(FileKind::Dictionary, config_md(2));
    let loaded =
        ConfigSet::from_sources(&sources, Platform::MacOs).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded.warnings, []);
    let set = loaded.value;
    use talkloft_config::config_file::SttProviderType;
    let providers = &set.config.stt.providers;
    assert_eq!(providers["remote"].kind, SttProviderType::OpenaiCompatible);
    assert_eq!(providers["deepgram"].kind, SttProviderType::Deepgram);
    assert_eq!(providers["elevenlabs"].kind, SttProviderType::Elevenlabs);
    assert!(providers["elevenlabs"].zero_retention());
    let ai_coding = set.profiles.get("ai_coding").unwrap();
    assert_eq!(ai_coding.stt.remote.as_deref(), Some("deepgram"));
}

/// config.md 예시의 주석 처리된 통합 처리 예(D-74)는 기본값(단계별)과 같아야 하는 예시라 주석으로 남는다. 주석을 풀고
/// `mode` 를 `integrated` 로 바꾸면 경고 없이 읽히고 그 릴레이로 통합 처리한다.
#[test]
fn config_md_commented_pipeline_example_loads_when_uncommented() {
    let config = uncomment(&config_md(0), &["pipeline"])
        .replace("\n  mode: steps ", "\n  mode: integrated ");
    for needle in [
        "\npipeline:",
        "\n  mode: integrated ",
        "\n      token: keychain:relay-home ",
    ] {
        assert!(
            config.contains(needle),
            "{needle:?} 가 풀리지 않았다:\n{config}"
        );
    }
    assert_eq!(
        schema_errors(FileKind::Config, &config),
        Vec::<String>::new()
    );
    let sources = Sources::new("/cfg")
        .with(FileKind::Config, config)
        .with(FileKind::Profiles, config_md(1))
        .with(FileKind::Dictionary, config_md(2));
    let loaded =
        ConfigSet::from_sources(&sources, Platform::MacOs).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded.warnings, []);
    let pipeline = &loaded.value.config.pipeline;
    let (id, relay) = pipeline.integrated_relay(None).expect("통합 처리");
    assert_eq!(id, "home");
    assert_eq!(relay.base_url, "https://relay.home.ts.net");
}

/// relay.md 「기기 쪽 설정」의 기기 예시는 통합 처리로, 프로필 예시는 그 기기 값을 단계별로 덮어쓴다.
#[test]
fn relay_md_examples_choose_the_relay_and_the_profile_overrides_it() {
    let blocks = yaml_blocks();
    let device = format!("version: 1\n{}", block(&blocks, "design/relay.md", 0).text);
    let profile_body: String = block(&blocks, "design/relay.md", 1)
        .text
        .lines()
        .map(|l| format!("    {l}\n"))
        .collect();
    let profiles =
        format!("version: 1\nprofiles:\n  - id: steps_only\n{profile_body}  - id: inherit\n");
    let sources = Sources::new("/cfg")
        .with(FileKind::Config, device)
        .with(FileKind::Profiles, profiles)
        .with(FileKind::Dictionary, "version: 1\n");
    let set = ConfigSet::from_sources(&sources, Platform::MacOs)
        .unwrap_or_else(|e| panic!("{e}"))
        .value;
    let pipeline = &set.config.pipeline;
    assert_eq!(
        pipeline
            .integrated_relay(set.profiles.get("inherit"))
            .map(|(id, _)| id),
        Some("home")
    );
    assert_eq!(
        pipeline.integrated_relay(set.profiles.get("steps_only")),
        None
    );
}
