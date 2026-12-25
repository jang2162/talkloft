//! `talkloft packs` (D-76 「기여 안내와 기여 검증」·「어디서 받는가」, docs/guides/design/language-packs.md 「CLI」). 네트워크를
//! 쓰지 않는다. `import`·`remove` 만 설정 DB 에 쓰고(앱과 같은 쓰기 경로, 변경 기록 출처 `import`), `--yes` 없이는
//! 미리보기만 보인다(`talkloft settings import` 와 같다). 나머지는 팩 파일·내장 팩·설정 DB 를 읽기만 한다.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use talkloft_config::Platform;
use talkloft_config::packs::import::{
    PackPreview, Replaces, layer_text, preview_file as import_preview,
};
use talkloft_config::packs::{self, LanguageLayer, LanguagePack, PackSource};
use talkloft_config::settings::Change;
use talkloft_runtime::settings::{Edit, LoadedSettings, read_checked, write};
use talkloft_store::{SettingsChange, SettingsStore};

use crate::output;

#[derive(Args)]
pub struct PacksArgs {
    #[command(subcommand)]
    command: PacksCommand,
    /// 결과를 JSON으로 표준 출력에 출력합니다
    #[arg(long, global = true)]
    json: bool,
    /// 데이터 폴더(설정 DB의 위치). `list`·`import`·`remove`에서 사용합니다. 생략하면 이 OS의 기본 위치
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,
}

impl PacksArgs {
    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }
}

#[derive(Subcommand)]
enum PacksCommand {
    /// 이 기기의 언어 팩 목록: 앱 내장 팩과 가져온 팩(ID·버전·상태·이름·섞어 쓰는 언어·출처)
    List,
    /// 팩 파일을 이 기기의 설정 DB에 가져옵니다. 미리보기에 메타데이터·항목 수·언어 층 전문을 표시합니다. --yes가 없으면 저장하지 않습니다
    Import {
        /// `pack.yaml` 또는 팩 폴더
        path: PathBuf,
        /// 미리보기 뒤 실제로 저장합니다
        #[arg(long)]
        yes: bool,
    },
    /// 가져온 팩을 삭제합니다. ID가 같은 내장 팩이 있으면 이후 그 팩을 사용합니다. --yes가 없으면 삭제하지 않습니다
    Remove {
        /// 팩 ID
        id: String,
        /// 미리보기 뒤 실제로 삭제합니다
        #[arg(long)]
        yes: bool,
    },
    /// 팩 하나의 메타데이터·항목 수·언어 층. 내장 팩 ID나 팩 파일(폴더면 그 안의 pack.yaml)
    Show {
        /// 내장 팩 ID(`ko`) 또는 `pack.yaml`·팩 폴더 경로
        pack: String,
        /// 언어 층에 함께 넣을 섞어 쓰는 언어(쉼표로 구분). 생략하거나 `""`이면 바탕만
        #[arg(long, value_delimiter = ',')]
        mixed: Vec<String>,
    },
    /// 팩 파일을 앱과 같은 방식으로 읽어 검사합니다: 스키마·알 수 없는 키·한도·팩 안의 중복 키·정규식. 오류가 있으면 실패합니다
    Check {
        /// `pack.yaml` 또는 팩 폴더. 여러 개를 지정할 수 있습니다
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// 팩의 `license`가 이 SPDX와 다르면 실패합니다(저장소 팩은 `MIT`). 생략하면 표시만 합니다
        #[arg(long)]
        license: Option<String>,
    },
    /// 팩의 `tests.replacements`를 실제 치환으로 시험합니다(LLM 없이). 하나라도 다르면 실패합니다
    Test {
        /// `pack.yaml` 또는 팩 폴더. 여러 개를 지정할 수 있습니다
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    /// 팩 파일의 JSON Schema(저장소의 `packs/pack.schema.json`과 같은 내용)
    Schema {
        /// 저장할 파일. 생략하면 표준 출력
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
}

pub fn run(args: PacksArgs) -> ExitCode {
    let json = args.json;
    let data_dir = args.data_dir;
    let (name, result) = match args.command {
        PacksCommand::List => ("packs list", list(data_dir, json)),
        PacksCommand::Import { path, yes } => ("packs import", import(data_dir, &path, yes, json)),
        PacksCommand::Remove { id, yes } => ("packs remove", remove(data_dir, &id, yes, json)),
        PacksCommand::Show { pack, mixed } => ("packs show", show(&pack, &mixed, json)),
        PacksCommand::Check { paths, license } => {
            ("packs check", check(&paths, license.as_deref(), json))
        }
        PacksCommand::Test { paths } => ("packs test", test(&paths, json)),
        PacksCommand::Schema { output } => ("packs schema", schema(output.as_deref())),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("talkloft {name}: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// 팩 디렉터리면 그 안의 `pack.yaml`.
fn pack_file(path: &Path) -> PathBuf {
    if path.is_dir() {
        path.join("pack.yaml")
    } else {
        path.to_path_buf()
    }
}

/// 읽은 팩 또는 로더의 오류.
type Loaded = std::result::Result<LanguagePack, Vec<talkloft_config::Diagnostic>>;

fn load(path: &Path) -> Result<(PathBuf, Loaded)> {
    let file = pack_file(path);
    let text = std::fs::read_to_string(&file)
        .with_context(|| format!("{}을 읽을 수 없습니다", file.display()))?;
    let loaded = packs::parse_pack(&file, &text);
    Ok((file, loaded))
}

/// `packs show`·`prompt show --pack` 의 팩: 내장 팩 id 이거나 파일.
pub(crate) fn resolve_pack(spec: &str) -> Result<(LanguagePack, PackSource)> {
    if let Some(pack) = packs::bundled_pack(spec) {
        return Ok((pack.clone(), PackSource::Bundled));
    }
    let (file, loaded) = load(Path::new(spec)).with_context(|| {
        let known: Vec<&str> = packs::bundled().iter().map(|p| p.id.as_str()).collect();
        format!(
            "`{spec}`은 내장 팩 id({})도 읽을 수 있는 파일도 아닙니다",
            known.join(", ")
        )
    })?;
    match loaded {
        Ok(pack) => Ok((pack, PackSource::File)),
        Err(errors) => bail!(
            "{}은 언어 팩으로 읽을 수 없습니다 (`talkloft packs check`로 확인하세요):\n{}",
            file.display(),
            talkloft_config::Diagnostics(errors)
        ),
    }
}

/// [`resolve_pack`] 에 팩 원문을 함께 준다(`eval --pack` 이 원문 해시를 남긴다). 내장 팩은 실행 파일에 든 원문이다.
pub(crate) fn resolve_pack_text(spec: &str) -> Result<(LanguagePack, PackSource, String)> {
    if let Some(text) = packs::bundled_text(spec) {
        let (pack, source) = resolve_pack(spec)?;
        return Ok((pack, source, text.to_owned()));
    }
    let (pack, source) = resolve_pack(spec)?;
    // `resolve_pack` 이 읽은 그 파일이다(디렉터리면 그 안의 `pack.yaml`).
    let (file, _) = load(Path::new(spec))?;
    let text = std::fs::read_to_string(&file)
        .with_context(|| format!("{}을 읽을 수 없습니다", file.display()))?;
    Ok((pack, source, text))
}

/// 팩과 고른 혼용 언어로 언어 층을 만든다. 출처를 함께 단다.
pub(crate) fn layer_of(
    pack: &LanguagePack,
    source: PackSource,
    mixed: &[String],
) -> Result<LanguageLayer> {
    // `--mixed ""` 는 「혼용 없음」이다(쉼표로 가른 빈 칸을 버린다).
    let mixed: Vec<&str> = mixed
        .iter()
        .map(|code| code.trim())
        .filter(|code| !code.is_empty())
        .collect();
    let mut layer = pack
        .layer(&mixed)
        .with_context(|| format!("언어 팩 `{}`의 혼용 언어를 선택할 수 없습니다", pack.id))?;
    layer.source = source;
    Ok(layer)
}

/// 이 기기에 가져온 팩. 설정 DB 가 없거나 읽지 못하면 빈 목록과 그 까닭이다(`list` 는 내장 팩만이라도 보인다).
fn imported_packs(data_dir: Option<PathBuf>) -> (Vec<LanguagePack>, Option<String>) {
    let path = match crate::settings::data_dir(data_dir) {
        Ok(dir) => SettingsStore::path_in(dir),
        Err(error) => return (Vec::new(), Some(format!("{error:#}"))),
    };
    if !path.exists() {
        return (Vec::new(), None);
    }
    let read = SettingsStore::open_read_only(&path)
        .map_err(|e| crate::settings::open_error(&path, e))
        .and_then(|store| {
            read_checked(&store, Platform::current())
                .map_err(|u| crate::settings::refused(&path, &u))
        });
    match read {
        Ok(loaded) => (loaded.settings.language_packs, None),
        Err(error) => (Vec::new(), Some(format!("{error:#}"))),
    }
}

fn list(data_dir: Option<PathBuf>, json: bool) -> Result<bool> {
    let (imported, problem) = imported_packs(data_dir);
    let available = packs::available(&imported);
    if json {
        let packs: Vec<Value> = available
            .iter()
            .map(|(pack, source)| {
                let mut value = summary(pack);
                value["source"] = source.as_str().into();
                if *source == PackSource::Imported
                    && let Some(bundled) = packs::bundled_pack(&pack.id)
                {
                    value["bundled_revision"] = bundled.revision.into();
                }
                value
            })
            .collect();
        print_json(&json!({ "packs": packs, "settings_problem": problem }))?;
        return Ok(true);
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "| id | 버전 | 상태 | 이름 | 혼용 언어 | 라이선스 | 출처 |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- |");
    for (pack, source) in &available {
        let mixed: Vec<&str> = pack.mixed.keys().map(String::as_str).collect();
        let origin = match (source, packs::bundled_pack(&pack.id)) {
            (PackSource::Imported, Some(b)) if b.revision > pack.revision => {
                format!("가져온 팩 (앱에 새 버전 rev {})", b.revision)
            }
            (PackSource::Imported, Some(_)) => "가져온 팩 (내장 팩 대신)".to_owned(),
            (PackSource::Imported, None) => "가져온 팩".to_owned(),
            _ => "앱 내장".to_owned(),
        };
        let _ = writeln!(
            out,
            "| {} | rev {} | {} | {} ({}, {}) | {} | {} | {} |",
            pack.id,
            pack.revision,
            status(pack),
            pack.name.native,
            pack.name.ko,
            pack.name.en,
            if mixed.is_empty() {
                "-".to_owned()
            } else {
                mixed.join(", ")
            },
            pack.license,
            origin
        );
    }
    if let Some(problem) = problem {
        let _ = writeln!(
            out,
            "\n설정 DB를 읽지 못해 가져온 팩은 보이지 않습니다: {problem}"
        );
    }
    output::print(&out)?;
    Ok(true)
}

fn status(pack: &LanguagePack) -> &'static str {
    match pack.status {
        packs::PackStatus::Stable => "stable",
        packs::PackStatus::Experimental => "experimental",
    }
}

fn summary(pack: &LanguagePack) -> Value {
    json!({
        "id": pack.id,
        "revision": pack.revision,
        "status": status(pack),
        "name": { "ko": pack.name.ko, "en": pack.name.en, "native": pack.name.native },
        "license": pack.license,
        "mixed": pack.mixed.keys().collect::<Vec<_>>(),
        "stt_language": pack.stt.language,
    })
}

/// 팩 전체(바탕 칸 + 모든 혼용 칸)의 항목 수. 한도를 세는 범위와 같다(language-packs.md 「한도」).
fn counts(pack: &LanguagePack) -> Value {
    let mut vocabulary = pack.dictionary.vocabulary.len();
    let mut replacements = pack.dictionary.replacements.len();
    let mut rules = pack.prompt.rules.len();
    for section in pack.mixed.values() {
        vocabulary += section.dictionary.vocabulary.len();
        replacements += section.dictionary.replacements.len();
        rules += section.prompt.rules.len();
    }
    json!({
        "vocabulary": vocabulary,
        "replacements": replacements,
        "rules": rules,
        "tests": pack.tests.replacements.len(),
    })
}

fn show(spec: &str, mixed: &[String], json: bool) -> Result<bool> {
    let (pack, source) = resolve_pack(spec)?;
    let layer = layer_of(&pack, source, mixed)?;
    let mut value = summary(&pack);
    value["source"] = source.as_str().into();
    value["counts"] = counts(&pack);
    value["authors"] = json!(pack.authors);
    value["changelog"] = pack
        .changelog
        .iter()
        .map(|c| json!({ "revision": c.revision, "note": c.note }))
        .collect();
    value["layer"] = json!({
        "mixed": layer.mixed,
        "suffixes": layer.suffixes.as_str(),
        "formality": layer.formality.as_str(),
        "rules": layer.rules,
        "style_rules": {
            "minimal": layer.style_rules.minimal,
            "casual": layer.style_rules.casual,
            "polished": layer.style_rules.polished,
        },
        "examples": {
            "common": layer.examples.common.len(),
            "minimal": layer.examples.minimal.len(),
            "casual": layer.examples.casual.len(),
            "polished": layer.examples.polished.len(),
        },
        "vocabulary": layer.dictionary.vocabulary,
        "replacements": layer.dictionary.replacements.len(),
    });
    if json {
        print_json(&value)?;
        return Ok(true);
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} rev {} ({}) — {} / {} / {}",
        pack.id,
        pack.revision,
        status(&pack),
        pack.name.native,
        pack.name.ko,
        pack.name.en
    );
    let _ = writeln!(
        out,
        "출처: {} · 라이선스: {} · 만든 사람: {}",
        match source {
            PackSource::Bundled => "앱 내장",
            PackSource::Imported => "가져온 팩",
            PackSource::File => "파일(가져오지 않음)",
        },
        pack.license,
        pack.authors.join(", ")
    );
    let _ = writeln!(
        out,
        "STT 언어: {} · 붙는 꼴: {} · 말투: {}",
        pack.stt.language,
        pack.text.suffixes.as_str(),
        pack.text.formality.as_str()
    );
    let c = counts(&pack);
    let _ = writeln!(
        out,
        "팩 전체: 용어 {} · 치환 {} · 규칙 줄 {} · 치환 시험 {}",
        c["vocabulary"], c["replacements"], c["rules"], c["tests"]
    );
    let mixed_all: Vec<&str> = pack.mixed.keys().map(String::as_str).collect();
    let _ = writeln!(
        out,
        "혼용 언어 칸: {}",
        if mixed_all.is_empty() {
            "없음".to_owned()
        } else {
            mixed_all.join(", ")
        }
    );
    let _ = writeln!(
        out,
        "\n## 언어 층 (혼용: {})\n",
        if layer.mixed.is_empty() {
            "없음".to_owned()
        } else {
            layer.mixed.join(", ")
        }
    );
    let _ = writeln!(out, "언어 자리의 줄(<RULES> 첫 줄과 답변 금지 줄 사이):");
    for rule in &layer.rules {
        let _ = writeln!(out, "- {rule}");
    }
    for (style, rules) in [
        ("minimal", &layer.style_rules.minimal),
        ("casual", &layer.style_rules.casual),
        ("polished", &layer.style_rules.polished),
    ] {
        if !rules.is_empty() {
            let _ = writeln!(out, "\n{style} 스타일 뒤의 줄:");
            for rule in rules {
                let _ = writeln!(out, "- {rule}");
            }
        }
    }
    let _ = writeln!(
        out,
        "\n예시: 고정 {} · minimal {} · casual {} · polished {}",
        layer.examples.common.len(),
        layer.examples.minimal.len(),
        layer.examples.casual.len(),
        layer.examples.polished.len()
    );
    let _ = writeln!(
        out,
        "사전: 용어 {} ({}) · 치환 {}",
        layer.dictionary.vocabulary.len(),
        layer.dictionary.vocabulary.join(", "),
        layer.dictionary.replacements.len()
    );
    let _ = writeln!(
        out,
        "\n조립될 정리 프롬프트 전체는 `talkloft prompt show --pack {spec} --layers`로 확인하세요."
    );
    output::print(&out)?;
    Ok(true)
}

fn check(paths: &[PathBuf], license: Option<&str>, json: bool) -> Result<bool> {
    let mut all_ok = true;
    let mut results = Vec::new();
    let mut out = String::new();
    for path in paths {
        let (file, loaded) = load(path)?;
        let (errors, pack): (Vec<String>, Option<LanguagePack>) = match loaded {
            Ok(pack) => {
                let mut errors = Vec::new();
                if let Some(expected) = license
                    && pack.license != expected
                {
                    errors.push(format!(
                        "{}: license: `{}`입니다. 이 확인은 `{expected}`만 받습니다",
                        file.display(),
                        pack.license
                    ));
                }
                (errors, Some(pack))
            }
            Err(diagnostics) => (diagnostics.iter().map(ToString::to_string).collect(), None),
        };
        let ok = errors.is_empty();
        all_ok &= ok;
        if json {
            results.push(json!({
                "file": file.display().to_string(),
                "ok": ok,
                "errors": errors,
                "pack": pack.as_ref().map(|p| {
                    let mut s = summary(p);
                    s["counts"] = counts(p);
                    s
                }),
            }));
            continue;
        }
        match &pack {
            Some(p) if ok => {
                let c = counts(p);
                let _ = writeln!(
                    out,
                    "{}: 통과 — {} rev {} ({}), 라이선스 {}, 용어 {} · 치환 {} · 규칙 줄 {} · 치환 시험 {}",
                    file.display(),
                    p.id,
                    p.revision,
                    status(p),
                    p.license,
                    c["vocabulary"],
                    c["replacements"],
                    c["rules"],
                    c["tests"]
                );
            }
            _ => {
                let _ = writeln!(out, "{}: 오류 {}개", file.display(), errors.len());
                for error in &errors {
                    let _ = writeln!(out, "  {error}");
                }
            }
        }
    }
    if json {
        print_json(&json!({ "ok": all_ok, "packs": results }))?;
    } else {
        output::print(&out)?;
    }
    Ok(all_ok)
}

fn test(paths: &[PathBuf], json: bool) -> Result<bool> {
    let mut all_ok = true;
    let mut results = Vec::new();
    let mut out = String::new();
    for path in paths {
        let (file, loaded) = load(path)?;
        let pack = match loaded {
            Ok(pack) => pack,
            Err(errors) => bail!(
                "{}은 언어 팩으로 읽을 수 없습니다 (`talkloft packs check`로 확인하세요):\n{}",
                file.display(),
                talkloft_config::Diagnostics(errors)
            ),
        };
        let failures = talkloft_core::run_pack_tests(&pack);
        let total = pack.tests.replacements.len();
        all_ok &= failures.is_empty();
        if json {
            results.push(json!({
                "file": file.display().to_string(),
                "id": pack.id,
                "total": total,
                "failed": failures.iter().map(|f| {
                    let case = &pack.tests.replacements[f.index];
                    json!({ "index": f.index, "mixed": case.mixed, "input": case.input, "expect": case.expect, "got": f.got })
                }).collect::<Vec<_>>(),
            }));
            continue;
        }
        let _ = writeln!(
            out,
            "{} ({}): 치환 시험 {}개 중 {}개 통과",
            file.display(),
            pack.id,
            total,
            total - failures.len()
        );
        for failure in &failures {
            let case = &pack.tests.replacements[failure.index];
            let _ = writeln!(
                out,
                "  tests.replacements[{}] (혼용 {:?}): {:?}\n    기대: {:?}\n    결과: {:?}",
                failure.index, case.mixed, case.input, case.expect, failure.got
            );
        }
    }
    if json {
        print_json(&json!({ "ok": all_ok, "packs": results }))?;
    } else {
        output::print(&out)?;
    }
    Ok(all_ok)
}

fn schema(output_path: Option<&Path>) -> Result<bool> {
    let text = packs::schema_text();
    match output_path {
        Some(path) => {
            std::fs::write(path, &text)
                .with_context(|| format!("{}에 쓸 수 없습니다", path.display()))?;
            eprintln!("{}에 저장했습니다", path.display());
        }
        None => output::print(&text)?,
    }
    Ok(true)
}

// --- import·remove ------------------------------------------------------------------------

/// `import`·`remove` 가 연 설정 DB 와 그 값. `--yes` 일 때만 쓰기 연결로 연다. 읽지 못하는 설정 DB 에는 쓰지 않는다.
fn open_settings(
    data_dir: Option<PathBuf>,
    write: bool,
) -> Result<(PathBuf, Option<SettingsStore>, LoadedSettings)> {
    let data_dir = crate::settings::data_dir(data_dir)?;
    let path = SettingsStore::path_in(&data_dir);
    let platform = Platform::current();
    if write {
        let store = SettingsStore::open_existing(&path)
            .map_err(|e| crate::settings::open_error(&path, e))?;
        let loaded =
            read_checked(&store, platform).map_err(|u| crate::settings::refused(&path, &u))?;
        Ok((data_dir, Some(store), loaded))
    } else {
        let store = SettingsStore::open_read_only(&path)
            .map_err(|e| crate::settings::open_error(&path, e))?;
        let loaded =
            read_checked(&store, platform).map_err(|u| crate::settings::refused(&path, &u))?;
        Ok((data_dir, None, loaded))
    }
}

fn write_pack_change(
    data_dir: &Path,
    store: &mut SettingsStore,
    change: Change,
) -> Result<Option<SettingsChange>> {
    let written = write(
        store,
        crate::settings::device_id(data_dir)?,
        Platform::current(),
        Edit::Import(change),
    )?;
    Ok(written.change)
}

fn import(data_dir: Option<PathBuf>, path: &Path, yes: bool, json: bool) -> Result<bool> {
    let file = pack_file(path);
    // 읽기 전에 크기를 본다 — 큰 파일을 메모리에 올리지 않는다.
    let bytes = std::fs::metadata(&file)
        .with_context(|| format!("{}을 읽을 수 없습니다", file.display()))?
        .len();
    if let Some(error) = talkloft_config::packs::import::too_large(&file, bytes) {
        bail!("{error}");
    }
    let text = std::fs::read_to_string(&file)
        .with_context(|| format!("{}을 읽을 수 없습니다", file.display()))?;
    let (data_dir, mut store, current) = open_settings(data_dir, yes)?;
    let preview = match import_preview(&current.settings.language_packs, &file, &text) {
        Ok(preview) => preview,
        Err(errors) => bail!(
            "{}은 언어 팩으로 읽을 수 없습니다 (`talkloft packs check`로 확인하세요):\n{}",
            file.display(),
            talkloft_config::Diagnostics(errors)
        ),
    };
    let change = match (&mut store, preview.unchanged) {
        (Some(store), false) => write_pack_change(
            &data_dir,
            store,
            Change::PutLanguagePack(Box::new(preview.pack.clone())),
        )?,
        _ => None,
    };
    if json {
        print_json(&json!({
            "preview": preview,
            "written": change.is_some(),
            "change": change.as_ref().map(|c| c.id.to_string()),
        }))?;
        return Ok(true);
    }
    let mut out = render_import(&preview);
    match (&change, preview.unchanged, yes) {
        (_, true, _) => out.push_str("같은 팩이 이미 있어 저장하지 않았습니다\n"),
        (Some(change), _, _) => {
            let _ = writeln!(
                out,
                "가져왔습니다. 되돌리려면 `talkloft settings undo {}`. 앱이 켜져 있으면 2초 안에 반영합니다",
                change.id
            );
            let _ = writeln!(
                out,
                "주 언어로 선택하기 전에는 받아쓰기에 쓰이지 않습니다(설정 창 ‘기본 설정 → 입력 → 받아쓰기 언어’ 또는 dictionary.yaml `language.primary`)."
            );
        }
        (None, _, false) => out.push_str(
            "미리보기만 했습니다. 위 언어 층의 줄은 정리 프롬프트에 그대로 들어갑니다. 읽어 보고 쓰려면 --yes를 붙이세요\n",
        ),
        (None, _, true) => out.push_str("저장했습니다\n"),
    }
    output::print(&out)?;
    Ok(true)
}

fn render_import(preview: &PackPreview) -> String {
    let pack = &preview.pack;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} rev {} ({}) — {} / {} / {}",
        pack.id,
        pack.revision,
        status(pack),
        pack.name.native,
        pack.name.ko,
        pack.name.en
    );
    let _ = writeln!(
        out,
        "라이선스: {} · 만든 사람: {}",
        pack.license,
        pack.authors.join(", ")
    );
    match preview.replaces {
        Some(Replaces::Imported { revision }) => {
            let _ = writeln!(out, "이 기기에 가져온 같은 팩(rev {revision})을 교체합니다");
        }
        Some(Replaces::Bundled { revision }) => {
            let _ = writeln!(
                out,
                "앱 내장 팩 `{}`(rev {revision}) 대신 이 기기에서 사용합니다. 삭제하면 내장 팩으로 돌아갑니다",
                pack.id
            );
        }
        None => {}
    }
    let c = &preview.counts;
    let _ = writeln!(
        out,
        "팩 전체: 용어 {} · 치환 {} · 언어 자리 줄 {} · 스타일 뒤 줄 {} · 고정 예시 {} · 스타일 예시 {} · 치환 시험 {}",
        c.vocabulary,
        c.replacements,
        c.rules,
        c.style_rules,
        c.common_examples,
        c.style_examples,
        c.tests
    );
    let mixed: Vec<&str> = pack.mixed.keys().map(String::as_str).collect();
    let _ = writeln!(
        out,
        "혼용 언어 칸: {}",
        if mixed.is_empty() {
            "없음".to_owned()
        } else {
            mixed.join(", ")
        }
    );
    let _ = writeln!(
        out,
        "\n## 언어 층 전문 (정리 프롬프트의 시스템 줄에 그대로 들어갑니다)\n"
    );
    out.push_str(&layer_text(&preview.sections));
    out
}

fn remove(data_dir: Option<PathBuf>, id: &str, yes: bool, json: bool) -> Result<bool> {
    let (data_dir, mut store, current) = open_settings(data_dir, yes)?;
    let Some(pack) = current.settings.language_packs.iter().find(|p| p.id == id) else {
        bail!(
            "`{id}`은 이 기기에 가져온 팩이 아닙니다(`talkloft packs list`). 내장 팩은 삭제할 수 없습니다"
        );
    };
    let fallback = packs::bundled_pack(id).map(|b| b.revision);
    let change = match &mut store {
        Some(store) => {
            write_pack_change(&data_dir, store, Change::RemoveLanguagePack(id.to_owned()))?
        }
        None => None,
    };
    if json {
        print_json(&json!({
            "id": id,
            "revision": pack.revision,
            "bundled_revision": fallback,
            "written": change.is_some(),
            "change": change.as_ref().map(|c| c.id.to_string()),
        }))?;
        return Ok(true);
    }
    let mut out = String::new();
    let _ = writeln!(out, "가져온 팩 {id} rev {}", pack.revision);
    match fallback {
        Some(revision) => {
            let _ = writeln!(
                out,
                "삭제하면 앱 내장 팩 `{id}`(rev {revision})을 사용합니다"
            );
        }
        None => {
            let _ = writeln!(
                out,
                "이 팩을 주 언어로 선택한 설정(사전·프로필)이 있으면 삭제하지 못합니다. 먼저 다른 팩을 선택하세요"
            );
        }
    }
    match change {
        Some(change) => {
            let _ = writeln!(
                out,
                "삭제했습니다. 되돌리려면 `talkloft settings undo {}`",
                change.id
            );
        }
        None => out.push_str("미리보기만 했습니다. 삭제하려면 --yes를 붙이세요\n"),
    }
    output::print(&out)?;
    Ok(true)
}

fn print_json(value: &Value) -> Result<()> {
    output::print(&format!("{}\n", serde_json::to_string_pretty(value)?))?;
    Ok(())
}
