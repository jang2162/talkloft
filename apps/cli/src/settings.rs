//! `talkloft settings export·import·history·undo` (config.md 「CLI가 설정을 읽는 자리」, 「YAML 가져오기·내보내기」).
//!
//! CLI 는 설정 DB를 만들지 않고 판을 올리지 않는다. `import`·`undo` 는 `--yes` 없이는 미리보기만 보이고 쓰지 않는다.
//! 쓰기는 앱과 같은 쓰기 경로(`talkloft_runtime::settings::write`)를 지나고, 앱이 켜져 있으면 2초 안에 알아챈다.
//! `--json` 이면 표준 출력에는 JSON 값 하나만 쓴다(규칙 13).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow, bail};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use talkloft_config::schema::{json_schema, schema_path};
use talkloft_config::settings::{
    Changes, ExportOptions, ImportMode, ImportOptions, Part, PartPreview, Preview, export, import,
    read_import_files,
};
use talkloft_config::{Diagnostic, Diagnostics, FileKind, Platform};
use talkloft_runtime::settings::{
    Edit, LoadedSettings, Unreadable, read_checked, read_stored, undo_preview, write,
};
use talkloft_store::{
    ReadOnlySettingsStore, SETTINGS_CHANGE_KEEP, SettingsChange, SettingsChangeId,
    SettingsOpenError, SettingsStore,
};

use crate::output;

#[derive(Args)]
pub struct SettingsArgs {
    #[command(subcommand)]
    command: SettingsCommand,
    /// 데이터 폴더(설정 DB의 위치). 생략하면 이 OS의 기본 위치
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,
}

#[derive(Subcommand)]
enum SettingsCommand {
    /// 저장된 설정을 항목별 파일(config.yaml 등)로 내보냅니다. 앱 기본값은 채우지 않습니다
    Export(ExportArgs),
    /// 편집기의 자동 완성과 검사에 사용할 JSON Schema 파일을 내보내기와 같은 위치(config.schema.json, prompts/styles.schema.json 등)에
    /// 저장합니다. 내보낸 YAML 맨 위의 `# yaml-language-server: $schema=…` 줄이 이 파일을 가리킵니다. 설정 DB는 열지 않습니다
    Schema(SchemaArgs),
    /// 설정 파일을 가져옵니다. --yes가 없으면 변경될 내용만 표시합니다
    Import(ImportArgs),
    /// 가져오기·에이전트 적용·플레이그라운드 저장·되돌리기의 변경 기록(최근 50개)
    History(HistoryArgs),
    /// 변경 기록 하나를 되돌립니다. --yes가 없으면 변경될 내용만 표시합니다
    Undo(UndoArgs),
}

#[derive(Args)]
struct ExportArgs {
    /// 저장할 폴더. 같은 이름의 파일이 하나라도 있으면 아무것도 저장하지 않습니다
    #[arg(long, short)]
    output: PathBuf,
    /// 내보낼 항목(쉼표로 구분): config, profiles, dictionary, prompt_rules, prompt_styles, prompt_examples. 생략하면 모두
    #[arg(long, value_delimiter = ',')]
    only: Vec<String>,
    /// 이 설정 DB 파일에서 내보냅니다(초기화할 때 남긴 settings.db.unreadable-… 등)
    #[arg(long)]
    db: Option<PathBuf>,
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct SchemaArgs {
    /// 저장할 폴더(보통 `settings export --output`의 폴더). 같은 이름의 파일이 하나라도 있으면 아무것도 저장하지 않습니다
    #[arg(long, short)]
    output: PathBuf,
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct ImportArgs {
    /// 설정 파일(config.yaml, profiles.yaml, dictionary.yaml, prompts/…) 또는 그 파일이 있는 폴더
    #[arg(required = true)]
    paths: Vec<PathBuf>,
    /// 프로필과 사전을 병합합니다(파일에 없는 항목은 삭제하지 않습니다). 생략하면 항목 전체를 덮어씁니다
    #[arg(long)]
    merge: bool,
    /// 미리보기 뒤 실제로 저장합니다
    #[arg(long)]
    yes: bool,
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct HistoryArgs {
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct UndoArgs {
    /// 변경 기록 ID(`talkloft settings history`)
    id: String,
    /// 미리보기 뒤 실제로 되돌립니다
    #[arg(long)]
    yes: bool,
    #[arg(long)]
    json: bool,
}

impl SettingsArgs {
    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }
}

pub fn run(args: SettingsArgs) -> ExitCode {
    let data_dir = args.data_dir;
    let result = match args.command {
        SettingsCommand::Export(export) => run_export(data_dir, export),
        SettingsCommand::Schema(schema) => run_schema(schema),
        SettingsCommand::Import(import) => run_import(data_dir, import),
        SettingsCommand::History(history) => run_history(data_dir, history),
        SettingsCommand::Undo(undo) => run_undo(data_dir, undo),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("talkloft settings: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// 데이터 폴더. 정해지지 않은 OS 에서는 `--data-dir` 로 받는다(config.md 「위치」).
pub fn data_dir(given: Option<PathBuf>) -> Result<PathBuf> {
    match given {
        Some(dir) => Ok(dir),
        None => talkloft_runtime::paths::data_dir()
            .context("이 OS의 데이터 폴더가 정해져 있지 않습니다. `--data-dir`로 지정하세요"),
    }
}

/// 열기 오류를 사람이 할 일과 함께 알린다. 더 새 판이면 실행 파일을, 옛 판이면 앱을 한 번 실행해 올리라고 한다
/// (store 의 오류 문구가 그 안내를 갖는다).
pub(crate) fn open_error(path: &Path, error: SettingsOpenError) -> anyhow::Error {
    match error {
        SettingsOpenError::Missing => anyhow!(
            "{}: 설정 DB가 없습니다. 설정 DB는 앱이 처음 뜰 때 만듭니다",
            path.display()
        ),
        other => anyhow!("{}: {other}", path.display()),
    }
}

fn open_read_only(path: &Path) -> Result<ReadOnlySettingsStore> {
    SettingsStore::open_read_only(path).map_err(|e| open_error(path, e))
}

/// `import`·`undo` 가 연 설정 DB. `--yes` 일 때만 쓰기 연결로 열고, 미리보기는 읽기 전용 연결로 본다.
enum Opened {
    ReadOnly(ReadOnlySettingsStore),
    Writable(SettingsStore),
}

impl Opened {
    fn open(path: &Path, write: bool) -> Result<Self> {
        if write {
            SettingsStore::open_existing(path)
                .map(Self::Writable)
                .map_err(|e| open_error(path, e))
        } else {
            open_read_only(path).map(Self::ReadOnly)
        }
    }

    /// 쓰기 연결이면 그것을, 미리보기면 `None`.
    fn writable(&mut self) -> Option<&mut SettingsStore> {
        match self {
            Self::ReadOnly(_) => None,
            Self::Writable(store) => Some(store),
        }
    }
}

impl std::ops::Deref for Opened {
    type Target = SettingsStore;

    fn deref(&self) -> &SettingsStore {
        match self {
            Self::ReadOnly(store) => store,
            Self::Writable(store) => store,
        }
    }
}

/// `import`·`undo` 의 바탕. 읽지 못하는 설정 DB(내용 오류 포함)에는 쓰지 않는다 — 바꿀 것을 얹을 바탕이 없다.
fn readable(store: &SettingsStore, path: &Path, platform: Platform) -> Result<LoadedSettings> {
    read_checked(store, platform).map_err(|unreadable| refused(path, &unreadable))
}

pub(crate) fn refused(path: &Path, unreadable: &Unreadable) -> anyhow::Error {
    anyhow!(
        "{}: {unreadable}\n설정 DB를 읽지 못해 거부했습니다. 앱의 ‘설정을 읽지 못함’ 화면에서 초기화하거나 YAML을 가져오세요(저장된 값은 `talkloft settings export`로 꺼낼 수 있습니다)",
        path.display()
    )
}

pub(crate) fn device_id(data_dir: &Path) -> Result<talkloft_store::DeviceId> {
    talkloft_runtime::device::read_device_id(data_dir)?.with_context(|| {
        format!(
            "{}: 이 기기 ID 파일이 없습니다. 앱을 한 번 실행하세요",
            data_dir
                .join(talkloft_runtime::device::DEVICE_ID_FILE)
                .display()
        )
    })
}

// --- export ----------------------------------------------------------------------------

/// 파일을 새로 쓴다. 같은 이름 파일이 하나라도 있으면 아무것도 쓰지 않는다(D-36 「덮어쓰지 않는다」). 확인과 쓰기
/// 사이에 생긴 파일은 `create_new` 가 막는다 — 그때는 앞서 쓴 파일이 남는다.
fn write_new_files(targets: &[(PathBuf, &str)]) -> Result<()> {
    let existing: Vec<String> = targets
        .iter()
        .filter(|(target, _)| target.exists())
        .map(|(target, _)| target.display().to_string())
        .collect();
    if !existing.is_empty() {
        bail!(
            "같은 이름 파일이 있어 아무것도 저장하지 않았습니다: {}",
            existing.join(", ")
        );
    }
    for (target, text) in targets {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).with_context(|| format!("{}", parent.display()))?;
        }
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target)
            .and_then(|mut file| std::io::Write::write_all(&mut file, text.as_bytes()))
            .with_context(|| format!("{}", target.display()))?;
    }
    Ok(())
}

/// JSON Schema 는 타입에서 만든다. 설정 DB·데이터 폴더를 읽지 않는다(`--data-dir` 도 보지 않는다).
fn run_schema(args: SchemaArgs) -> Result<()> {
    let texts: Vec<(PathBuf, String)> = FileKind::ALL
        .into_iter()
        .map(|kind| {
            let text = format!("{}\n", serde_json::to_string_pretty(&json_schema(kind))?);
            Ok((args.output.join(schema_path(kind)), text))
        })
        .collect::<Result<_>>()?;
    let targets: Vec<(PathBuf, &str)> = texts
        .iter()
        .map(|(target, text)| (target.clone(), text.as_str()))
        .collect();
    write_new_files(&targets)?;
    let files: Vec<String> = targets
        .iter()
        .map(|(target, _)| target.display().to_string())
        .collect();
    if args.json {
        return Ok(output::print(&format!("{}\n", json!({ "files": files })))?);
    }
    let text: String = files
        .iter()
        .map(|file| format!("저장했습니다: {file}\n"))
        .collect();
    Ok(output::print(&text)?)
}

fn run_export(data_dir_arg: Option<PathBuf>, args: ExportArgs) -> Result<()> {
    let platform = Platform::current();
    let path = match args.db {
        Some(path) => path,
        None => SettingsStore::path_in(data_dir(data_dir_arg)?),
    };
    let parts = parse_parts(&args.only)?;
    let store = open_read_only(&path)?;
    // 스키마 판이 같으면 검증에 실패한 DB도 저장된 값 그대로 내보낸다(복구용). 읽지 못한 행은 빼고 알린다.
    let (settings, problems) =
        read_stored(&store).map_err(|u| anyhow!("{}: {u}", path.display()))?;
    let check = settings.to_config_set(platform);
    let files = export(
        &settings,
        &parts,
        &ExportOptions {
            platform,
            redact: false,
        },
    );
    let targets: Vec<(PathBuf, &str)> = files
        .iter()
        .map(|file| (args.output.join(file.part.file_name()), file.text.as_str()))
        .collect();
    write_new_files(&targets)?;
    tracing::info!(files = targets.len(), "settings exported");

    let mut diagnostics = problems;
    match &check {
        Ok(loaded) => diagnostics.extend(loaded.warnings.iter().cloned()),
        Err(errors) => diagnostics.extend(errors.0.iter().cloned()),
    }
    if args.json {
        let value = json!({
            "files": targets.iter().map(|(t, _)| t.display().to_string()).collect::<Vec<_>>(),
            "valid": check.is_ok(),
            "diagnostics": diagnostics_json(&diagnostics),
        });
        return Ok(output::print(&format!("{value}\n"))?);
    }
    let mut text = String::new();
    for (target, _) in &targets {
        text.push_str(&format!("저장했습니다: {}\n", target.display()));
    }
    if targets.is_empty() {
        text.push_str("쓸 것이 없습니다(선택한 항목에 저장된 값이 없습니다)\n");
    }
    output::print(&text)?;
    if check.is_err() {
        eprintln!(
            "talkloft settings: 저장된 설정이 검증에 실패합니다. 내보낸 파일을 수정한 뒤 가져오세요:"
        );
    }
    for diagnostic in &diagnostics {
        eprintln!("  {diagnostic}");
    }
    Ok(())
}

fn parse_parts(names: &[String]) -> Result<Vec<Part>> {
    if names.is_empty() {
        return Ok(Part::ALL.to_vec());
    }
    names
        .iter()
        .map(|name| {
            Part::ALL
                .into_iter()
                .find(|part| part.name() == name.trim())
                .with_context(|| {
                    let known: Vec<_> = Part::ALL.iter().map(|p| p.name()).collect();
                    format!(
                        "알 수 없는 항목 `{name}`(쓸 수 있는 것: {})",
                        known.join(", ")
                    )
                })
        })
        .collect()
}

// --- import ----------------------------------------------------------------------------

fn run_import(data_dir_arg: Option<PathBuf>, args: ImportArgs) -> Result<()> {
    let platform = Platform::current();
    let data_dir = data_dir(data_dir_arg)?;
    let path = SettingsStore::path_in(&data_dir);
    let mut store = Opened::open(&path, args.yes)?;
    let current = readable(&store, &path, platform)?;
    let mode = if args.merge {
        ImportMode::Merge
    } else {
        ImportMode::Replace
    };
    let files = read_import_files(&args.paths).map_err(diagnostics_error)?;
    let imported = import(
        &files,
        &current.settings,
        &ImportOptions::new(mode, platform),
    )
    .map_err(diagnostics_error)?;
    // 쓰기 경로는 새로 들어오는 꼴 밖 릴레이 ID 를 거절한다. 미리보기(`--yes` 없음)에서도 같은 키·할 일을 먼저 알린다.
    let mut after = current.settings.clone();
    if after.apply(&imported.change).is_ok() {
        let problems = talkloft_runtime::settings::new_relay_id_problems(&current.settings, &after);
        if !problems.is_empty() {
            return Err(diagnostics_error(talkloft_config::Diagnostics(problems)));
        }
    }

    let written = if let Some(store) = store.writable() {
        let written = write(
            store,
            device_id(&data_dir)?,
            platform,
            Edit::Import(imported.change.clone()),
        )?;
        tracing::info!("settings imported");
        written.change
    } else {
        None
    };
    report(
        args.json,
        &imported.preview,
        &imported.warnings,
        args.yes,
        written.as_ref(),
    )
}

// --- history ---------------------------------------------------------------------------

fn run_history(data_dir_arg: Option<PathBuf>, args: HistoryArgs) -> Result<()> {
    let path = SettingsStore::path_in(data_dir(data_dir_arg)?);
    // 값을 해석하지 않으므로 내용 오류인 DB에서도 기록은 보인다.
    let store = open_read_only(&path)?;
    let changes = store.recent_changes(SETTINGS_CHANGE_KEEP)?;
    if args.json {
        let value = json!({ "changes": changes.iter().map(change_json).collect::<Vec<_>>() });
        return Ok(output::print(&format!("{value}\n"))?);
    }
    if changes.is_empty() {
        return Ok(output::print("변경 기록이 없습니다\n")?);
    }
    let mut text = String::new();
    for change in &changes {
        text.push_str(&format!(
            "{}  {}  {:<11}  {}\n",
            change.id,
            local_time(change),
            change.source.to_string(),
            change.kinds.join(", ")
        ));
    }
    Ok(output::print(&text)?)
}

pub(crate) fn local_time(change: &SettingsChange) -> String {
    jiff::Timestamp::from_millisecond(change.created_at.0)
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_default()
}

pub(crate) fn change_json(change: &SettingsChange) -> Value {
    json!({
        "id": change.id.to_string(),
        "created_at_ms": change.created_at.0,
        "created_at": local_time(change),
        "source": change.source.to_string(),
        "kinds": change.kinds,
    })
}

// --- undo ------------------------------------------------------------------------------

fn run_undo(data_dir_arg: Option<PathBuf>, args: UndoArgs) -> Result<()> {
    let platform = Platform::current();
    let data_dir = data_dir(data_dir_arg)?;
    let path = SettingsStore::path_in(&data_dir);
    let id: SettingsChangeId = args
        .id
        .parse()
        .map_err(|_| anyhow!("`{}`는 변경 기록 ID가 아닙니다", args.id))?;
    let mut store = Opened::open(&path, args.yes)?;
    let current = readable(&store, &path, platform)?;
    let record = store.get_change(&id)?.with_context(|| {
        format!("변경 기록 `{id}`이 없습니다(최근 {SETTINGS_CHANGE_KEEP}개만 남습니다)")
    })?;
    let preview = undo_preview(&current.settings, record, platform)?;
    let warnings = match &preview.check {
        Ok(loaded) => loaded.warnings.clone(),
        Err(errors) => {
            return Err(diagnostics_error(errors.clone()).context(
                "되돌리면 설정 검증에 실패해 되돌리지 않습니다(그 뒤 다른 항목이 변경되었습니다)",
            ));
        }
    };
    let written = if let Some(store) = store.writable() {
        let written = write(store, device_id(&data_dir)?, platform, Edit::Undo(id))?;
        tracing::info!("settings change undone");
        written.change
    } else {
        None
    };
    report(
        args.json,
        &preview.preview,
        &warnings,
        args.yes,
        written.as_ref(),
    )
}

// --- 출력 ------------------------------------------------------------------------------

fn diagnostics_error(diagnostics: Diagnostics) -> anyhow::Error {
    anyhow!("{diagnostics}")
}

pub(crate) fn diagnostics_json(diagnostics: &[Diagnostic]) -> Vec<Value> {
    diagnostics
        .iter()
        .map(|d| {
            json!({
                "severity": if d.is_error() { "error" } else { "warning" },
                "file": d.file.display().to_string(),
                "line": d.location.map(|l| l.line),
                "column": d.location.map(|l| l.column),
                "path": d.path.to_string(),
                "message": d.message,
            })
        })
        .collect()
}

/// 미리보기와 결과. 쓰지 않았으면 `--yes` 를 안내한다.
fn report(
    json: bool,
    preview: &Preview,
    warnings: &[Diagnostic],
    wrote: bool,
    change: Option<&SettingsChange>,
) -> Result<()> {
    if json {
        let value = json!({
            "preview": preview_json(preview),
            "warnings": diagnostics_json(warnings),
            "written": wrote,
            "change": change.map(change_json),
        });
        return Ok(output::print(&format!("{value}\n"))?);
    }
    let mut text = render_preview(preview);
    for warning in warnings {
        text.push_str(&format!("경고: {warning}\n"));
    }
    match change {
        Some(change) => text.push_str(&format!(
            "저장했습니다. 되돌리려면 `talkloft settings undo {}`. 앱이 켜져 있으면 2초 안에 반영합니다\n",
            change.id
        )),
        None if wrote => text.push_str("저장했습니다\n"),
        None => text.push_str("미리보기만 했습니다. 쓰려면 --yes를 붙이세요\n"),
    }
    Ok(output::print(&text)?)
}

pub fn render_preview(preview: &Preview) -> String {
    let mut text = String::new();
    for part in &preview.parts {
        let (added, changed, removed) = part.counts();
        text.push_str(&format!(
            "{}: 추가 {added}, 변경됨 {changed}, 삭제 {removed}",
            part.part.file_name()
        ));
        if reordered(part) {
            text.push_str(", 순서 변경됨");
        }
        if part.is_empty() {
            text.push_str(" (변경 없음)");
        }
        text.push('\n');
        let keys = |changes: &Changes<talkloft_config::KeyPath>| Changes {
            added: changes.added.iter().map(key_label).collect(),
            changed: changes.changed.iter().map(key_label).collect(),
            removed: changes.removed.iter().map(key_label).collect(),
            reordered: changes.reordered,
        };
        for (label, changes) in [
            ("키", &keys(&part.keys)),
            ("프로필", &part.profiles),
            ("용어", &part.vocabulary),
            ("치환", &part.replacements),
            ("언어 팩", &part.language_packs),
        ] {
            for (verb, items) in [
                ("추가", &changes.added),
                ("변경됨", &changes.changed),
                ("삭제", &changes.removed),
            ] {
                if !items.is_empty() {
                    text.push_str(&format!("  {label} {verb}: {}\n", items.join(", ")));
                }
            }
            if changes.reordered {
                text.push_str(&format!("  {label} 순서 변경됨\n"));
            }
        }
    }
    text
}

fn key_label(path: &talkloft_config::KeyPath) -> String {
    if path.is_root() {
        "(본문 전체)".to_owned()
    } else {
        path.to_string()
    }
}

fn reordered(part: &PartPreview) -> bool {
    part.profiles.reordered || part.vocabulary.reordered || part.replacements.reordered
}

pub(crate) fn preview_json(preview: &Preview) -> Value {
    let changes = |c: &Changes<String>| json!({ "added": c.added, "changed": c.changed, "removed": c.removed, "reordered": c.reordered });
    Value::Array(
        preview
            .parts
            .iter()
            .map(|part| {
                let (added, changed, removed) = part.counts();
                json!({
                    "part": part.part.name(),
                    "file": part.part.file_name(),
                    "counts": { "added": added, "changed": changed, "removed": removed },
                    "reordered": reordered(part),
                    "keys": {
                        "added": part.keys.added.iter().map(ToString::to_string).collect::<Vec<_>>(),
                        "changed": part.keys.changed.iter().map(ToString::to_string).collect::<Vec<_>>(),
                        "removed": part.keys.removed.iter().map(ToString::to_string).collect::<Vec<_>>(),
                    },
                    "profiles": changes(&part.profiles),
                    "vocabulary": changes(&part.vocabulary),
                    "replacements": changes(&part.replacements),
                    "language_packs": changes(&part.language_packs),
                })
            })
            .collect(),
    )
}
