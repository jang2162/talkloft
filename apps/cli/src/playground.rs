//! `talkloft prompt show`·`replay`·`compare` (playground.md 「CLI」, D-17·D-56). `prompt` 의 쓰기 쪽 하위 명령은
//! `proposal.rs` 로 넘긴다. core 의 플레이그라운드 서비스를 부르는
//! 얇은 껍데기다.
//!
//! 설정 DB·기록 DB 는 읽기 전용으로만 연다. 다시 돌린 결과는 기록 DB 가 아니라 데이터 폴더 `playground/runs/` 에
//! JSONL 로 남는다. `--json` 이면 표준 출력에는 JSON 값 하나만 쓰고, 예상 호출 수 같은 안내는 표준 오류에 쓴다
//! (규칙 13). 실패하면 표준 출력에는 아무것도 쓰지 않는다.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use clap::{Args, Subcommand};
use talkloft_config::{ConfigSet, Platform};
use talkloft_core::playground::SttReplay;
use talkloft_core::playground::{
    self, ExperimentKind, ExperimentRequest, PlaygroundError, PromptView, ReplayContext,
    ReplayFrom, ReplayOutcome, RunReport, RunResult, TraceQuery, Variant,
};
use talkloft_engine::supervisor::{EngineSupervisor, SupervisorOptions};
use talkloft_runtime::playground::{AssemblyChains, RunFiles};
use talkloft_runtime::replay_stt::AssemblySttReplay;
use talkloft_runtime::settings::{CliSettings, read_for_cli};
use talkloft_store::{ReadOnlyStore, SettingsStore, UtteranceId};

use crate::output;

/// 사람용 출력을 한 줄씩 문자열에 모은다.
macro_rules! w {
    ($out:expr, $($arg:tt)*) => {{
        $out.push_str(&format!($($arg)*));
        $out.push('\n');
    }};
}

#[derive(Args)]
pub struct PromptArgs {
    #[command(subcommand)]
    command: PromptCommand,
    /// 데이터 폴더(설정 DB의 위치). 생략하면 이 OS의 기본 위치
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,
    /// 결과를 JSON으로 표준 출력에 출력합니다
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Subcommand)]
enum PromptCommand {
    /// 현재 적용되는 정리 프롬프트(system)와 층별 출처
    Show(ShowArgs),
    /// 사용자 층 변경안(patch.yaml)을 검증하고, 최근 트레이스와 평가 세트의 답변 함정을 변경 전후로 다시 실행해 비교한 제안을 만듭니다. 설정은 변경하지 않습니다(적용은
    /// `prompt apply`)
    Propose {
        /// 변경안 YAML(rules·styles·profiles·examples·dictionary)
        file: PathBuf,
        #[command(flatten)]
        options: crate::proposal::ProposeOptions,
    },
    /// 제안을 설정 DB에 적용합니다(변경 기록은 `agent_apply`). 회귀 확인 경고가 있으면 --force 없이는 거부합니다
    Apply {
        /// 제안 ID(`prompt propose`의 출력)
        id: String,
        /// 회귀 확인 경고가 있어도 적용합니다
        #[arg(long)]
        force: bool,
    },
    /// 사용자 층 변경 기록(제안·프롬프트 버전 포함)과 프롬프트 버전 기록
    History {
        /// 표시할 프롬프트 버전 수
        #[arg(long, default_value_t = 50)]
        limit: u32,
    },
    /// 에이전트 적용(`agent_apply`) 기록 하나를 되돌립니다(`settings undo`와 같은 되돌리기). --yes가 없으면 변경될 내용만 표시합니다
    Rollback {
        /// 변경 기록 ID(`prompt history`)
        id: String,
        /// 미리보기 뒤 실제로 되돌립니다
        #[arg(long)]
        yes: bool,
    },
    /// 사용자 층 전체를 프롬프트 팩(변경안 파일 하나)으로 저장합니다. 같은 이름의 파일이 있으면 저장하지 않습니다
    Export {
        /// 저장할 파일
        #[arg(long, short)]
        output: PathBuf,
    },
    /// 프롬프트 팩을 가져오는 제안을 만듭니다(`propose`와 같은 회귀 확인. 이 설정에 없는 프로필의 지시문은 건너뜁니다)
    Import {
        /// 팩 파일(`prompt export`로 만든 파일)
        file: PathBuf,
        #[command(flatten)]
        options: crate::proposal::ProposeOptions,
    },
}

#[derive(Args)]
struct ShowArgs {
    /// 이 프로필의 프롬프트. 생략하면 맞는 앱이 없을 때 사용하는 프로필(`default`, 없으면 프로필 없음)
    #[arg(long)]
    profile: Option<String>,
    /// 층(기본 템플릿·언어 층·스타일·사용자 지침·용어·프로필 지시문·예시)과 출처를 함께 표시합니다
    #[arg(long)]
    layers: bool,
    /// 이 언어 팩(내장 팩 ID나 `pack.yaml`·팩 폴더)을 가져오지 않고 이 프롬프트에만 주 언어 팩으로 사용합니다. 팩을 수정하면서 완성될 프롬프트를 확인할 때 사용합니다
    #[arg(long)]
    pack: Option<String>,
    /// `--pack`과 함께: 섞어 쓰는 언어(쉼표로 구분). 생략하면 설정의 섞어 쓰는 언어 중 그 팩에 있는 것
    #[arg(long, value_delimiter = ',', requires = "pack")]
    mixed: Option<Vec<String>>,
}

/// `replay`·`compare` 공통.
#[derive(Args)]
struct RunOptions {
    /// 다시 실행을 시작할 단계: llm(치환한 텍스트로 LLM만), replace(STT 원문에 사전 치환부터), stt(보관된 오디오로 STT부터.
    /// `history.keep_recent_audio`를 켠 뒤의 최근 발화와 `replay`에서만)
    #[arg(long, default_value = "llm", value_parser = parse_from)]
    from: ReplayFrom,
    /// 예상 호출 수가 한 번에 100회를 넘어도 실행합니다
    #[arg(long)]
    yes: bool,
    /// 데이터 폴더(설정 DB·기록 DB의 위치). 결과도 그 아래 playground/runs/에 저장합니다. 생략하면 이 OS의 기본 위치
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// 결과를 JSON으로 표준 출력에 출력합니다
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
pub struct ReplayArgs {
    /// 다시 실행할 발화 ID(ULID). 여러 개를 지정할 수 있습니다
    #[arg(required = true)]
    ids: Vec<String>,
    /// 정리에 사용할 제공자 하나(`llm.providers`의 ID)
    #[arg(long)]
    llm: Option<String>,
    /// 모델 이름(`--llm`과 함께)
    #[arg(long, requires = "llm")]
    model: Option<String>,
    /// 스타일(minimal·casual·polished 또는 사용자 스타일)
    #[arg(long)]
    style: Option<String>,
    /// 사용자 공통 지침 대신 사용할 파일
    #[arg(long)]
    rules_file: Option<PathBuf>,
    /// 프로필 지시문 대신 사용할 내용
    #[arg(long)]
    instructions: Option<String>,
    #[command(flatten)]
    options: RunOptions,
}

#[derive(Args)]
pub struct CompareArgs {
    /// 비교할 트레이스: 쉼표로 구분한 발화 ID 또는 필터(since=1d, profile=<id>, limit=N, tone-changed, fallback, corrected). 빈
    /// 문자열은 최근 20개
    #[arg(long)]
    traces: String,
    /// 변형 YAML(name, llm, model, style, rules, rules_add, instructions). 빈 파일은 현재 설정과 같습니다. 여러 번 지정할 수 있습니다
    #[arg(long = "variant", required = true)]
    variants: Vec<PathBuf>,
    #[command(flatten)]
    options: RunOptions,
}

impl PromptArgs {
    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }
}

impl ReplayArgs {
    pub fn data_dir(&self) -> Option<&Path> {
        self.options.data_dir.as_deref()
    }
}

impl CompareArgs {
    pub fn data_dir(&self) -> Option<&Path> {
        self.options.data_dir.as_deref()
    }
}

fn parse_from(text: &str) -> Result<ReplayFrom, String> {
    ReplayFrom::parse(text).ok_or_else(|| format!("`{text}`: stt, replace, llm 중 하나입니다"))
}

fn finish(command: &str, result: Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("talkloft {command}: {error:#}");
            ExitCode::FAILURE
        }
    }
}

// --- prompt show ---

pub fn run_prompt(args: PromptArgs) -> ExitCode {
    use crate::proposal::PromptWrite;
    let write = match args.command {
        PromptCommand::Show(show) => {
            return finish("prompt show", prompt_show(args.data_dir, args.json, show));
        }
        PromptCommand::Propose { file, options } => PromptWrite::Propose { file, options },
        PromptCommand::Import { file, options } => PromptWrite::Import { file, options },
        PromptCommand::Apply { id, force } => PromptWrite::Apply { id, force },
        PromptCommand::History { limit } => PromptWrite::History { limit },
        PromptCommand::Rollback { id, yes } => PromptWrite::Rollback { id, yes },
        PromptCommand::Export { output } => PromptWrite::Export { output },
    };
    crate::proposal::run_prompt(write, args.data_dir, args.json)
}

fn prompt_show(data_dir: Option<PathBuf>, json: bool, args: ShowArgs) -> Result<()> {
    let view = match &args.pack {
        None => prompt_view_in(data_dir, args.profile.as_deref())?,
        Some(spec) => {
            let data_dir = crate::settings::data_dir(data_dir)?;
            let settings = read_settings(&data_dir)?;
            let (pack, source) = crate::packs::resolve_pack(spec)?;
            let mixed = match &args.mixed {
                Some(mixed) => mixed.clone(),
                None => {
                    let profile = args
                        .profile
                        .as_deref()
                        .and_then(|id| settings.profiles.get(id));
                    let (_, mixed) = settings.language_choice(profile);
                    mixed
                        .iter()
                        .filter(|code| pack.mixed.contains_key(*code))
                        .cloned()
                        .collect()
                }
            };
            let layer = crate::packs::layer_of(&pack, source, &mixed)?;
            playground::prompt_view_with_language(&settings, args.profile.as_deref(), Some(&layer))?
        }
    };
    if json {
        return print_json(&view.to_json(args.layers));
    }
    output::print(&render_prompt(&view, args.layers))?;
    Ok(())
}

/// `prompt show` 의 값(MCP `get_prompt` 도 이것의 `to_json`).
pub(crate) fn prompt_view_in(
    data_dir: Option<PathBuf>,
    profile: Option<&str>,
) -> Result<PromptView> {
    let data_dir = crate::settings::data_dir(data_dir)?;
    let settings = read_settings(&data_dir)?;
    Ok(playground::prompt_view(&settings, profile)?)
}

fn render_prompt(view: &PromptView, layers: bool) -> String {
    let mut out = String::new();
    let profile = match (&view.profile_id, view.profile_source) {
        (Some(id), playground::ProfileSource::Default) => {
            format!("{id} (맞는 앱이 없을 때 쓰는 기본 프로필)")
        }
        (Some(id), _) => id.clone(),
        (None, _) => "프로필 없음 (맞는 앱이 없고 기본 프로필이 없거나 꺼졌을 때)".to_owned(),
    };
    w!(out, "프로필: {profile}");
    w!(out, "프롬프트 버전: {}", view.version_id);
    w!(out, "스타일: {} (바탕 {})", view.style, view.base_style);
    w!(out, "");
    w!(out, "{}", view.system.expose());
    if layers {
        w!(out, "");
        w!(out, "## 층 (조립 순서)");
        w!(out, "");
        w!(out, "| 층 | 출처 | 내용 |");
        w!(out, "| --- | --- | --- |");
        for layer in view.layers.expose() {
            let origin = match layer["origin"].as_str().unwrap_or_default() {
                "builtin" => "앱 내장".to_owned(),
                "language_pack" => match layer["pack"]["source"].as_str().unwrap_or_default() {
                    "bundled" => "언어 팩(앱 내장)".to_owned(),
                    "imported" => "언어 팩(가져온 팩)".to_owned(),
                    _ => "언어 팩(파일, 가져오지 않음)".to_owned(),
                },
                other => format!("설정 DB `{other}`"),
            };
            w!(
                out,
                "| {} | {} | {} |",
                layer["layer"].as_str().unwrap_or_default(),
                origin,
                layer_summary(layer)
            );
        }
    }
    out
}

fn layer_summary(layer: &serde_json::Value) -> String {
    let count = |key: &str| layer[key].as_array().map_or(0, Vec::len);
    let text_len = |key: &str| {
        layer[key]
            .as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(|t| format!("{}자", t.chars().count()))
    };
    match layer["layer"].as_str().unwrap_or_default() {
        "base_template" => format!("버전 {}", layer["version"].as_str().unwrap_or("-")),
        "language" => {
            let pack = &layer["pack"];
            let mixed: Vec<&str> = pack["mixed"]
                .as_array()
                .map(|m| m.iter().filter_map(serde_json::Value::as_str).collect())
                .unwrap_or_default();
            format!(
                "{} rev {}, 혼용 {}, 규칙 줄 {}개",
                pack["id"].as_str().unwrap_or("-"),
                pack["revision"],
                if mixed.is_empty() {
                    "없음".to_owned()
                } else {
                    mixed.join(", ")
                },
                count("rules")
            )
        }
        "base_style" => format!(
            "{} 규칙 {}개",
            layer["name"].as_str().unwrap_or("-"),
            count("rules")
        ),
        "user_style" => match count("rules") {
            0 => "없음".to_owned(),
            n => format!("{} 추가 규칙 {n}개", layer["name"].as_str().unwrap_or("-")),
        },
        "user_rules" => text_len("text").unwrap_or_else(|| "없음".to_owned()),
        "vocabulary" => match count("terms") {
            0 => "없음".to_owned(),
            n => format!("용어 {n}개"),
        },
        "profile_instructions" => text_len("text").unwrap_or_else(|| "없음".to_owned()),
        "builtin_examples" | "user_examples" => match count("examples") {
            0 => "없음".to_owned(),
            n => format!("예시 {n}개"),
        },
        _ => "-".to_owned(),
    }
}

// --- replay·compare ---

pub fn run_replay(args: ReplayArgs) -> ExitCode {
    finish("replay", replay(args))
}

pub fn run_compare(args: CompareArgs) -> ExitCode {
    finish("compare", compare(args))
}

fn replay(args: ReplayArgs) -> Result<()> {
    let mut ids = Vec::with_capacity(args.ids.len());
    for id in &args.ids {
        let parsed: UtteranceId = id
            .parse()
            .map_err(|e| anyhow!("발화 ID `{id}`가 ULID가 아닙니다: {e}"))?;
        ids.push(parsed);
    }
    let rules = match &args.rules_file {
        Some(path) => Some(
            std::fs::read_to_string(path)
                .with_context(|| format!("`{}`를 읽을 수 없습니다", path.display()))?,
        ),
        None => None,
    };
    let variant = Variant {
        name: Some("replay".to_owned()),
        llm: args.llm.map(|p| vec![p]),
        model: args.model,
        style: args.style,
        rules,
        rules_add: Vec::new(),
        instructions: args.instructions,
    };
    experiment(
        ExperimentKind::Replay,
        TraceQuery::Ids(ids),
        vec![variant],
        args.options,
    )
}

fn compare(args: CompareArgs) -> Result<()> {
    let query = TraceQuery::parse(&args.traces)?;
    let mut variants = Vec::with_capacity(args.variants.len());
    for path in &args.variants {
        variants.push(read_variant(path)?);
    }
    experiment(ExperimentKind::Compare, query, variants, args.options)
}

/// 변형 YAML. 이름이 없으면 파일 이름에서 확장자를 뺀 것이다.
fn read_variant(path: &Path) -> Result<Variant> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("변형 파일 `{}`를 읽을 수 없습니다", path.display()))?;
    // 오류는 설정 YAML 과 같은 진단(`파일:줄:열: error: 키 경로: 문구`)이다.
    let mut variant: Variant =
        talkloft_config::read_yaml_typed(path, &text).map_err(|diagnostics| {
            let lines: Vec<String> = diagnostics.iter().map(ToString::to_string).collect();
            anyhow!("변형 파일을 읽을 수 없습니다:\n{}", lines.join("\n"))
        })?;
    if variant.name.is_none() {
        variant.name = path.file_stem().map(|s| s.to_string_lossy().into_owned());
    }
    Ok(variant)
}

fn experiment(
    kind: ExperimentKind,
    traces: TraceQuery,
    variants: Vec<Variant>,
    options: RunOptions,
) -> Result<()> {
    let report = run_experiment(
        options.data_dir,
        ExperimentRequest {
            kind,
            traces,
            variants,
            from: options.from,
        },
        options.yes,
        |estimated, limit| {
            anyhow!(
                "예상 호출 수 {estimated}회가 한 번에 허용하는 {limit}회를 넘습니다. 트레이스나 변형을 줄이거나, 비용을 확인했으면 `--yes`를 붙여 다시 실행하세요"
            )
        },
    )?;
    if options.json {
        return print_json(&report.to_json());
    }
    output::print(&render_report(&report))?;
    Ok(())
}

/// 예상 호출 수가 한도를 넘었을 때 껍데기의 확인 방법(CLI `--yes`, MCP `confirm_calls`)을 알리는 오류.
pub(crate) type TooManyCalls = fn(u64, u64) -> anyhow::Error;

/// `replay`·`compare` 의 실행(MCP `replay`·`compare_variants` 도 같다). 예상 호출 수와 경고는 표준 오류에 쓴다 —
/// 표준 출력은 결과(`--json`)나 MCP 프로토콜 몫이다(규칙 13).
pub(crate) fn run_experiment(
    data_dir: Option<PathBuf>,
    request: ExperimentRequest,
    confirmed: bool,
    too_many: TooManyCalls,
) -> Result<RunReport> {
    let kind = request.kind;
    let from = request.from;
    let data_dir = crate::settings::data_dir(data_dir)?;
    let settings = read_settings(&data_dir)?;
    let history = open_history(&data_dir)?;
    let experiment = playground::plan_experiment(&history, &settings, request)?;
    // 다시 돌리는 동안 기록 DB 를 열어 두지 않는다. 계획이 필요한 것을 모두 읽었다.
    drop(history);
    let estimate = experiment.estimate();
    eprintln!(
        "talkloft {}: 실행 {}회, 예상 LLM 호출 {}회(폴백이 끝까지 가면 최대 {}회)",
        kind.as_str(),
        estimate.runs,
        estimate.estimated_calls,
        estimate.max_calls
    );
    let chains = AssemblyChains::new(talkloft_runtime::secrets::system());
    // `--from stt` 만 STT 를 만든다. 엔진 워커는 이 실행 파일 자신이다(`talkloft eval` 과 같다). 이 기기 모델은
    // 데이터 폴더의 `models/` 에서 찾는다.
    let stt = (from == ReplayFrom::Stt).then(|| {
        AssemblySttReplay::new(
            &data_dir,
            talkloft_runtime::secrets::system(),
            EngineSupervisor::with_options(SupervisorOptions {
                gpu_allowed: true,
                ..SupervisorOptions::default()
            }),
            talkloft_runtime::audio::vad_resources(None),
        )
    });
    let sink = RunFiles::in_data_dir(&data_dir);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("비동기 런타임을 만들 수 없습니다")?;
    // 확인 검사는 core 의 실행 안에 있다 — 껍데기마다 따로 두면 빠뜨린 껍데기가 확인 없이 돈다.
    let report = runtime
        .block_on(experiment.run_with_stt(
            confirmed,
            &chains,
            stt.as_ref().map(|s| s as &dyn SttReplay),
            &sink,
        ))
        .map_err(|error| match error {
            PlaygroundError::TooManyCalls { estimated, limit } => too_many(estimated, limit),
            other => other.into(),
        })?;
    for warning in &report.warnings {
        eprintln!("talkloft {}: {warning}", kind.as_str());
    }
    Ok(report)
}

// --- 설정·기록 DB ---

/// 설정 DB 를 읽기 전용으로 읽는다. 없거나 읽지 못하면 오류다 — 다른 설정(그 OS 기본값)으로 돌면 앱과 다른 결과를
/// 앱의 결과처럼 보이게 된다.
pub(crate) fn read_settings(data_dir: &Path) -> Result<Arc<ConfigSet>> {
    let path = SettingsStore::path_in(data_dir);
    match read_for_cli(&path, Platform::current()) {
        CliSettings::Loaded(loaded) => Ok(loaded.set),
        CliSettings::Missing => bail!(
            "{}: 설정 DB가 없습니다. 설정 DB는 앱이 처음 뜰 때 만듭니다(다른 데이터 폴더면 `--data-dir`)",
            path.display()
        ),
        CliSettings::Unreadable(unreadable) => bail!(
            "{}: {unreadable}\n설정 DB를 읽지 못했습니다. 앱의 ‘설정을 읽지 못함’ 화면에서 초기화하거나 YAML을 가져오세요",
            path.display()
        ),
    }
}

pub(crate) fn open_history(data_dir: &Path) -> Result<ReadOnlyStore> {
    crate::traces::open(
        &data_dir.join(talkloft_runtime::paths::DB_FILE),
        crate::traces::DbHint::DataDir,
    )
}

fn print_json(value: &serde_json::Value) -> Result<()> {
    output::print(&format!("{}\n", serde_json::to_string_pretty(value)?))?;
    Ok(())
}

// --- 사람용 결과 ---

fn render_report(report: &RunReport) -> String {
    let mut out = String::new();
    w!(
        out,
        "실행 {} ({}, --from {}): 실행 {}회, 예상 LLM 호출 {}회",
        report.id,
        report.kind.as_str(),
        report.from.as_str(),
        report.estimate.runs,
        report.estimate.estimated_calls
    );
    if let Some(file) = &report.saved_to {
        w!(out, "기록: {file}");
    }
    if report.results.is_empty() {
        w!(out, "");
        w!(out, "조건에 맞는 받아쓰기가 없습니다.");
        return out;
    }
    if report.kind == ExperimentKind::Compare {
        w!(out, "");
        w!(
            out,
            "| 변형 | 실행 | LLM | raw | 건너뜀 | 원래와 다름 | 말투 변화 | 출력 검사 걸림 |"
        );
        w!(out, "| --- | --- | --- | --- | --- | --- | --- | --- |");
        for s in report.summary() {
            w!(
                out,
                "| {} | {} | {} | {} | {} | {} | {} | {} |",
                s["variant"].as_str().unwrap_or_default(),
                s["runs"],
                s["llm"],
                s["raw"],
                s["skipped"],
                s["changed"],
                s["tone_changed"],
                s["guard_rejections"]
            );
        }
    }
    let mut current: Option<&str> = None;
    for r in &report.results {
        if current != Some(r.subject()) {
            current = Some(r.subject());
            w!(out, "");
            let profile = match (&r.profile_id, r.profile_missing) {
                (_, true) => "프로필 없음(기록의 프로필이 현재 설정에 없습니다)".to_owned(),
                (Some(p), false) => p.clone(),
                (None, false) => "프로필 없음".to_owned(),
            };
            w!(out, "## {} · {profile}", r.subject());
            w!(
                out,
                "입력: {}",
                text_or_dash(r.input.as_ref().map(|t| t.expose().as_str()))
            );
            let o = &r.original;
            let original_by = match (&o.llm_provider, &o.llm_skipped_reason) {
                (Some(p), _) => p.clone(),
                (None, Some(reason)) => format!("({reason})"),
                (None, None) => "-".to_owned(),
            };
            w!(
                out,
                "원래: {} [{original_by}, 말투 {}]",
                text_or_dash(o.final_text.as_ref().map(|t| t.expose().as_str())),
                tone(o.tone_shift.as_deref(), o.ending_changes)
            );
            if report.from == ReplayFrom::Stt {
                w!(
                    out,
                    "원래 STT: {}",
                    text_or_dash(o.raw_text.as_ref().map(|t| t.expose().as_str()))
                );
            }
        }
        if let Some(stt) = &r.stt {
            w!(
                out,
                "{} STT: {} [{}, {}, 조각 {}]",
                r.variant,
                text_or_dash(Some(stt.transcript.text.expose())),
                stt.transcript.model.as_deref().unwrap_or("-"),
                stt.status(),
                stt.transcript.chunks.len()
            );
        }
        w!(out, "{}", render_result(r));
    }
    out
}

fn render_result(r: &RunResult) -> String {
    let p = &r.replay;
    let by = match p.outcome {
        ReplayOutcome::Llm => p.provider.clone().unwrap_or_default(),
        ReplayOutcome::Raw => format!("raw ({})", p.reason.as_deref().unwrap_or("-")),
        ReplayOutcome::Skipped => format!("건너뜀 ({})", p.reason.as_deref().unwrap_or("-")),
        ReplayOutcome::Cancelled => "취소".to_owned(),
    };
    let same = match r.same_as_original() {
        Some(true) => " — 원래와 같음",
        Some(false) => " — 원래와 다름",
        None => "",
    };
    // 맥락 방식 발화(D-20): 저장된 선택 텍스트로 재현했는지, 저장하지 않아 맥락 없이 돌았는지. 명령 방식 발화는 저장된
    // 선택 텍스트를 다시 썼는지, 저장하지 않아 건너뛰었는지(사유 `no_selection`).
    let command = p.reason.as_deref() == Some("no_selection");
    let context = match (r.context, command) {
        (Some(ReplayContext::SelectedText), _) => ", 선택 텍스트 포함",
        (Some(ReplayContext::NotStored), true) => ", 선택 텍스트를 저장하지 않아 다시 쓰지 않음",
        (Some(ReplayContext::NotStored), false) => ", 선택 텍스트를 저장하지 않아 맥락 없이",
        (None, _) => "",
    };
    format!(
        "{}: {} [{by}, 말투 {}{context}]{same}",
        r.variant,
        text_or_dash(p.text.as_ref().map(|t| t.expose().as_str())),
        tone(p.tone_shift.as_deref(), p.ending_changes.map(i64::from))
    )
}

fn tone(shift: Option<&str>, endings: Option<i64>) -> String {
    match (shift, endings) {
        (Some(shift), Some(n)) if n > 0 => format!("{shift}, 어미 {n}"),
        (Some(shift), _) => shift.to_owned(),
        (None, Some(n)) if n > 0 => format!("어미 {n}"),
        (None, Some(_)) => "변경 없음".to_owned(),
        (None, None) => "재지 않음".to_owned(),
    }
}

fn text_or_dash(text: Option<&str>) -> String {
    match text {
        Some(t) => t.replace('\n', " / "),
        None => "-".to_owned(),
    }
}
