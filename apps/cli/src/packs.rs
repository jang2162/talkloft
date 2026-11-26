//! `talkloft packs` (D-76 「기여 안내와 기여 검증」, docs/guides/design/language-packs.md 「CLI」). 팩 파일과 앱 내장 팩을
//! 읽기만 한다 — 설정 DB 에 쓰지 않고 네트워크를 쓰지 않는다. 팩을 가져오는 `packs import`·`remove` 는 작업 C 다.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use talkloft_config::packs::{self, LanguageLayer, LanguagePack, PackSource};

use crate::output;

#[derive(Args)]
pub struct PacksArgs {
    #[command(subcommand)]
    command: PacksCommand,
    /// 결과를 JSON 으로 표준 출력에 쓴다
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Subcommand)]
enum PacksCommand {
    /// 앱 내장 언어 팩 목록(id·판·상태·이름·혼용 언어)
    List,
    /// 팩 하나의 메타데이터·항목 수·언어 층. 내장 팩 id 나 팩 파일(디렉터리면 그 안의 pack.yaml)
    Show {
        /// 내장 팩 id(`ko`) 또는 `pack.yaml`·팩 디렉터리 경로
        pack: String,
        /// 언어 층에 겹칠 혼용 언어(쉼표로). 생략하거나 `""` 면 바탕 칸만
        #[arg(long, value_delimiter = ',')]
        mixed: Vec<String>,
    },
    /// 팩 파일을 앱과 같은 로더로 읽는다: 스키마·모르는 키·한도·팩 안 중복 키·정규식. 오류가 있으면 실패한다
    Check {
        /// `pack.yaml` 또는 팩 디렉터리. 여럿을 줄 수 있다
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// 팩의 `license` 가 이 SPDX 와 다르면 실패한다(저장소 팩은 `MIT`). 생략하면 보이기만 한다
        #[arg(long)]
        license: Option<String>,
    },
    /// 팩의 `tests.replacements` 를 core 치환기로 돌린다(LLM 없이). 하나라도 다르면 실패한다
    Test {
        /// `pack.yaml` 또는 팩 디렉터리. 여럿을 줄 수 있다
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    /// 팩 파일의 JSON Schema(저장소 `packs/pack.schema.json` 과 같은 글)
    Schema {
        /// 쓸 파일. 생략하면 표준 출력
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
}

pub fn run(args: PacksArgs) -> ExitCode {
    let json = args.json;
    let (name, result) = match args.command {
        PacksCommand::List => ("packs list", list(json)),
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
        .with_context(|| format!("{} 을 읽을 수 없다", file.display()))?;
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
            "`{spec}` 은 내장 팩 id({})도 읽을 수 있는 파일도 아니다",
            known.join(", ")
        )
    })?;
    match loaded {
        Ok(pack) => Ok((pack, PackSource::File)),
        Err(errors) => bail!(
            "{} 은 언어 팩으로 읽을 수 없다 (`talkloft packs check` 로 본다):\n{}",
            file.display(),
            talkloft_config::Diagnostics(errors)
        ),
    }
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
        .with_context(|| format!("언어 팩 `{}` 의 혼용 언어를 고를 수 없다", pack.id))?;
    layer.source = source;
    Ok(layer)
}

fn list(json: bool) -> Result<bool> {
    let packs: Vec<Value> = packs::bundled().iter().map(summary).collect();
    if json {
        print_json(&json!({ "packs": packs }))?;
        return Ok(true);
    }
    let mut out = String::new();
    let _ = writeln!(out, "| id | 판 | 상태 | 이름 | 혼용 언어 | 라이선스 |");
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
    for pack in packs::bundled() {
        let mixed: Vec<&str> = pack.mixed.keys().map(String::as_str).collect();
        let _ = writeln!(
            out,
            "| {} | rev {} | {} | {} ({}, {}) | {} | {} |",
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
            pack.license
        );
    }
    let _ = writeln!(
        out,
        "\n앱 내장 팩이다. 파일로 가져온 팩은 아직 없다(D-76 작업 C)."
    );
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
        "\n조립될 정리 프롬프트 전체는 `talkloft prompt show --pack {spec} --layers` 로 본다."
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
                        "{}: license: `{}` 이다. 이 확인은 `{expected}` 만 받는다",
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
                "{} 은 언어 팩으로 읽을 수 없다 (`talkloft packs check` 로 본다):\n{}",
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
                .with_context(|| format!("{} 에 쓸 수 없다", path.display()))?;
            eprintln!("{} 에 썼다", path.display());
        }
        None => output::print(&text)?,
    }
    Ok(true)
}

fn print_json(value: &Value) -> Result<()> {
    output::print(&format!("{}\n", serde_json::to_string_pretty(value)?))?;
    Ok(())
}
