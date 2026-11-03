//! `talkloft prompt propose·apply·history·rollback·export·import`, `talkloft examples add`, `talkloft dict add`
//! (playground.md 「CLI」·「안전장치」, D-17·D-56 B). core 의 제안 서비스와 runtime 의 적용·되돌리기를 부르는 얇은
//! 껍데기다.
//!
//! - `propose`·`import`·`examples add`·`dict add` 는 제안을 만든다: 설정 DB 는 읽기 전용으로, 기록 DB 는 제안 행 하나만
//!   쓰고(`PlaygroundStore`), 회귀 확인 결과는 `playground/runs/<실행 ID>-propose.jsonl` 에 남는다.
//! - `apply`·`rollback --yes` 만 설정 DB 에 쓴다(쓰기 경로, 앱이 켜져 있으면 2초 안에 알아챈다).
//! - `--json` 이면 표준 출력에는 JSON 값 하나만 쓰고, 예상 호출 수 같은 안내는 표준 오류에 쓴다(규칙 13). 실패하면
//!   표준 출력에는 아무것도 쓰지 않는다.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow, bail};
use clap::Args;
use serde_json::{Value, json};
use talkloft_config::settings::{Preview, preview, to_yaml};
use talkloft_config::{Platform, read_yaml_typed};
use talkloft_core::playground::{
    self, AFTER, BEFORE, EvalSet, ExampleAdd, ExamplesPatch, MissingProfile, PACK_HEADER, Patch,
    PlaygroundError, Probe, ProposalError, ProposalOutcome, ProposalRequest, ReplacementAdd,
    ReplacementsAdd, ScopePatch, Scorer, TraceQuery, VariantMetrics,
};
use talkloft_runtime::playground::{
    AppliedProposal, AssemblyChains, HistoryChange, HistoryVersion, RunFiles, apply_proposal,
    prompt_history, record_proposal, rollback, rollback_preview,
};
use talkloft_runtime::settings::{LoadedSettings, read_checked};
use talkloft_runtime::settings::{UndoPreview, Written};
use talkloft_store::{PlaygroundStore, ProposalId, SettingsChangeId, SettingsStore, Store};

use crate::output;

/// 사람용 출력을 한 줄씩 문자열에 모은다.
macro_rules! w {
    ($out:expr, $($arg:tt)*) => {{
        $out.push_str(&format!($($arg)*));
        $out.push('\n');
    }};
}

/// 평가 세트 매니페스트의 기본 자리(`talkloft eval` 과 같다, 작업 폴더 기준).
const DEFAULT_MANIFEST: &str = "eval/manifest.yaml";
/// 답변 함정 범주(evaluation.md 「구성」 첫 줄, 매니페스트 `category`).
const ANSWER_TRAP_CATEGORY: &str = "ai_coding_question";

/// 제안을 만드는 명령의 공통 인자.
#[derive(Args, Clone)]
pub struct ProposeOptions {
    /// 회귀 확인에 다시 돌릴 트레이스: `compare --traces` 와 같은 문법. 빈 문자열(기본)은 최근 20개
    #[arg(long, default_value = "")]
    traces: String,
    /// 평가 세트 매니페스트(답변 함정 범주의 dev 항목을 함께 돌린다). 없으면 작업 폴더의 eval/manifest.yaml, 그것도
    /// 없으면 건너뛴다
    #[arg(long)]
    eval_manifest: Option<PathBuf>,
    /// 예상 호출 수가 한 번에 100회를 넘어도 돌린다
    #[arg(long)]
    yes: bool,
}

impl ProposeOptions {
    /// MCP `propose_prompt_change` 의 인자. `yes` 는 `confirm_calls` 다.
    pub(crate) fn new(traces: String, eval_manifest: Option<PathBuf>, yes: bool) -> Self {
        Self {
            traces,
            eval_manifest,
            yes,
        }
    }
}

/// `talkloft examples add`.
#[derive(Args)]
pub struct ExamplesArgs {
    #[command(subcommand)]
    command: ExamplesCommand,
    /// 데이터 폴더(설정 DB·기록 DB가 있는 곳). 없으면 이 OS 의 기본 위치
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,
    /// 결과를 JSON 으로 표준 출력에 쓴다
    #[arg(long, global = true)]
    json: bool,
}

#[derive(clap::Subcommand)]
enum ExamplesCommand {
    /// 트레이스로 예시를 더하는 제안을 만든다(적용은 `talkloft prompt apply`)
    Add(ExampleAddArgs),
}

#[derive(Args)]
struct ExampleAddArgs {
    /// 예시 입력으로 쓸 발화 ID(그 발화의 LLM 입력)
    #[arg(long)]
    from_trace: String,
    /// 원하는 출력
    #[arg(long)]
    output: String,
    /// 예시를 쓸 범위: style=<스타일> 또는 profile=<프로필>. 없으면 모든 스타일·프로필
    #[arg(long)]
    scope: Option<String>,
    /// 예시 ID. 없으면 ex-<ULID>
    #[arg(long)]
    id: Option<String>,
    #[command(flatten)]
    options: ProposeOptions,
}

/// `talkloft dict add`.
#[derive(Args)]
pub struct DictArgs {
    #[command(subcommand)]
    command: DictCommand,
    /// 데이터 폴더(설정 DB·기록 DB가 있는 곳). 없으면 이 OS 의 기본 위치
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,
    /// 결과를 JSON 으로 표준 출력에 쓴다
    #[arg(long, global = true)]
    json: bool,
}

#[derive(clap::Subcommand)]
enum DictCommand {
    /// 사전 치환 규칙을 더하는 제안을 만든다(같은 match 면 바꾼다. 적용은 `talkloft prompt apply`)
    Add(DictAddArgs),
}

#[derive(Args)]
struct DictAddArgs {
    /// 찾을 문자열(STT 원문)
    #[arg(long = "match")]
    pattern: String,
    /// 바꿀 문자열
    #[arg(long)]
    to: String,
    /// match 를 정규식으로 읽는다
    #[arg(long)]
    regex: bool,
    /// 뒤에 붙은 조사를 살리지 않고 단어 경계에서만 바꾼다
    #[arg(long)]
    no_particles: bool,
    #[command(flatten)]
    options: ProposeOptions,
}

impl ExamplesArgs {
    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }
}

impl DictArgs {
    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }
}

/// `prompt` 의 쓰기 쪽 하위 명령(`playground.rs` 의 `PromptCommand` 가 넘긴다).
pub enum PromptWrite {
    Propose {
        file: PathBuf,
        options: ProposeOptions,
    },
    Import {
        file: PathBuf,
        options: ProposeOptions,
    },
    Apply {
        id: String,
        force: bool,
    },
    History {
        limit: u32,
    },
    Rollback {
        id: String,
        yes: bool,
    },
    Export {
        output: PathBuf,
    },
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

pub fn run_prompt(command: PromptWrite, data_dir: Option<PathBuf>, json: bool) -> ExitCode {
    let (name, result) = match command {
        PromptWrite::Propose { file, options } => (
            "prompt propose",
            read_patch(&file)
                .and_then(|patch| propose(data_dir, json, patch, MissingProfile::Error, options)),
        ),
        PromptWrite::Import { file, options } => (
            "prompt import",
            read_patch(&file)
                .and_then(|patch| propose(data_dir, json, patch, MissingProfile::Skip, options)),
        ),
        PromptWrite::Apply { id, force } => ("prompt apply", apply(data_dir, json, &id, force)),
        PromptWrite::History { limit } => ("prompt history", history(data_dir, json, limit)),
        PromptWrite::Rollback { id, yes } => {
            ("prompt rollback", run_rollback(data_dir, json, &id, yes))
        }
        PromptWrite::Export { output } => ("prompt export", export(data_dir, json, &output)),
    };
    finish(name, result)
}

pub fn run_examples(args: ExamplesArgs) -> ExitCode {
    let ExamplesCommand::Add(add) = args.command;
    let result = example_patch(&add).and_then(|patch| {
        propose(
            args.data_dir,
            args.json,
            patch,
            MissingProfile::Error,
            add.options,
        )
    });
    finish("examples add", result)
}

pub fn run_dict(args: DictArgs) -> ExitCode {
    let DictCommand::Add(add) = args.command;
    let patch = Patch {
        dictionary: Some(playground::DictionaryPatch {
            vocabulary: None,
            replacements: Some(ReplacementsAdd {
                add: vec![ReplacementAdd {
                    pattern: add.pattern,
                    to: add.to,
                    regex: add.regex,
                    particles: !add.no_particles,
                }],
            }),
        }),
        ..Patch::default()
    };
    finish(
        "dict add",
        propose(
            args.data_dir,
            args.json,
            patch,
            MissingProfile::Error,
            add.options,
        ),
    )
}

fn example_patch(args: &ExampleAddArgs) -> Result<Patch> {
    let scope = match args.scope.as_deref() {
        None => ScopePatch::default(),
        Some(text) => match text.split_once('=') {
            Some(("style", value)) if !value.trim().is_empty() => ScopePatch {
                style: Some(value.trim().to_owned()),
                profile: None,
            },
            Some(("profile", value)) if !value.trim().is_empty() => ScopePatch {
                style: None,
                profile: Some(value.trim().to_owned()),
            },
            _ => bail!("`--scope` 는 style=<스타일> 또는 profile=<프로필> 이다"),
        },
    };
    Ok(Patch {
        examples: Some(ExamplesPatch {
            add: vec![ExampleAdd {
                id: args.id.clone(),
                from_trace: Some(args.from_trace.clone()),
                input: None,
                output: args.output.clone(),
                scope,
                source: None,
            }],
        }),
        ..Patch::default()
    })
}

/// 변경안 파일. 오류는 설정 YAML 과 같은 진단(`파일:줄:열: error: 키 경로: 문구`)이다. 모르는 키(사용자 층 밖)도
/// 오류다(규칙 9).
fn read_patch(path: &Path) -> Result<Patch> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("변경안 파일 `{}` 를 읽을 수 없다", path.display()))?;
    read_yaml_typed::<Patch>(path, &text).map_err(|diagnostics| {
        let lines: Vec<String> = diagnostics.iter().map(ToString::to_string).collect();
        anyhow!(
            "변경안 파일을 읽을 수 없다(바꿀 수 있는 것은 사용자 층: rules·styles·profiles·examples·dictionary):\n{}",
            lines.join("\n")
        )
    })
}

// --- propose ---

fn propose(
    data_dir: Option<PathBuf>,
    json: bool,
    patch: Patch,
    missing: MissingProfile,
    options: ProposeOptions,
) -> Result<()> {
    let proposed = make_proposal(data_dir, patch, missing, options, |estimated, limit| {
        anyhow!(
            "예상 호출 수 {estimated}회가 한 번에 허용하는 {limit}회를 넘는다. `--traces` 로 줄이거나, 비용을 확인했으면 `--yes` 를 붙여 다시 실행한다"
        )
    })?;
    if json {
        return print_json(&proposal_json(&proposed));
    }
    let Proposed {
        outcome,
        proposal,
        settings_preview,
    } = &proposed;
    let mut text = String::new();
    w!(text, "제안 {} (열림)", proposal);
    text.push_str(&crate::settings::render_preview(settings_preview));
    render_outcome(&mut text, outcome);
    if outcome.warnings.is_empty() {
        w!(
            text,
            "적용하려면 사용자 확인 뒤 `talkloft prompt apply {}`",
            proposal
        );
    } else {
        w!(
            text,
            "경고가 있어 `talkloft prompt apply {}` 는 `--force` 없이 거부한다. 결과를 확인한 뒤 결정한다",
            proposal
        );
    }
    output::print(&text)?;
    Ok(())
}

/// 만든 제안: 회귀 확인 결과, 기록 DB 에 넣은 열린 제안의 ID, 몫별 미리보기.
pub(crate) struct Proposed {
    pub outcome: ProposalOutcome,
    pub proposal: ProposalId,
    pub settings_preview: Preview,
}

/// 제안 만들기(`prompt propose·import`, `examples add`, `dict add`, MCP `propose_prompt_change`). 회귀 확인을 돌리고
/// 그 결과로만 제안 행을 넣는다(runtime `record_proposal`) — 회귀 확인 없이 제안을 만드는 길은 없다.
pub(crate) fn make_proposal(
    data_dir: Option<PathBuf>,
    patch: Patch,
    missing: MissingProfile,
    options: ProposeOptions,
    too_many: crate::playground::TooManyCalls,
) -> Result<Proposed> {
    if patch.is_empty() {
        bail!("변경안에 바꿀 것이 없다");
    }
    let platform = Platform::current();
    let data_dir = crate::settings::data_dir(data_dir)?;
    let traces = TraceQuery::parse(&options.traces)?;
    let (probes, eval_set) = load_probes(options.eval_manifest.as_deref())?;
    let settings_path = SettingsStore::path_in(&data_dir);
    let loaded = read_settings(&settings_path, platform)?;
    // 제안 행을 쓸 재료(기기 ID, 기록 DB 쓰기 연결)는 회귀 확인(LLM 호출) 전에 확인한다 — 없으면 호출 비용만 쓰고
    // 제안 없이 실패한다. 쓰기 연결은 트랜잭션 없이 열어 둘 뿐이라 회귀 확인 중에 잠금을 잡지 않는다.
    let device_id = crate::settings::device_id(&data_dir)?;
    let store = open_playground(&data_dir)?;
    let history = open_history(&data_dir)?;
    let resolved = patch
        .resolve(&history)
        .map_err(|problems| anyhow!("변경안을 얹을 수 없다:\n{}", problems.join("\n")))?;
    let plan = playground::plan_proposal(
        &history,
        &loaded.settings,
        platform,
        ProposalRequest {
            patch: resolved,
            missing_profiles: missing,
            traces,
            probes,
            eval_set,
        },
    )
    .map_err(proposal_error)?;
    // 회귀 확인 중에 기록 DB 를 열어 두지 않는다. 계획이 필요한 것을 모두 읽었다.
    drop(history);
    let (before, after) = plan.settings();
    let settings_preview = preview(before, after, plan.parts());
    let estimate = plan.estimate();
    eprintln!(
        "talkloft prompt propose: 회귀 확인 실행 {}회(변경 전·후), 예상 LLM 호출 {}회(폴백이 끝까지 가면 최대 {}회)",
        estimate.runs, estimate.estimated_calls, estimate.max_calls
    );

    let chains = AssemblyChains::new(talkloft_runtime::Secrets::system());
    let sink = RunFiles::in_data_dir(&data_dir);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("비동기 런타임을 만들 수 없다")?;
    // 확인 검사는 core 의 실행 안에 있다.
    let outcome = runtime
        .block_on(plan.run(options.yes, &chains, &sink, &EvalScorer))
        .map_err(|error| match error {
            PlaygroundError::TooManyCalls { estimated, limit } => too_many(estimated, limit),
            other => other.into(),
        })?;
    for warning in &outcome.report.warnings {
        eprintln!("talkloft prompt propose: {warning}");
    }

    // 제안 행 하나만 쓴다. 기록 DB 의 다른 테이블과 설정 DB 에는 쓰지 않는다.
    let proposal =
        record_proposal(&store, device_id, &outcome).context("제안을 기록 DB 에 남기지 못했다")?;
    tracing::info!(
        proposal = %proposal.id,
        run = %outcome.report.id,
        parts = ?outcome.parts.iter().map(|p| p.name()).collect::<Vec<_>>(),
        warnings = outcome.warnings.len(),
        "prompt proposal created"
    );
    Ok(Proposed {
        outcome,
        proposal: proposal.id,
        settings_preview,
    })
}

/// `prompt propose --json`(MCP `propose_prompt_change` 도 같다).
pub(crate) fn proposal_json(proposed: &Proposed) -> Value {
    let mut value = proposed.outcome.to_json();
    value["proposal"] = json!({ "id": proposed.proposal.to_string(), "status": "open" });
    value["settings_preview"] = crate::settings::preview_json(&proposed.settings_preview);
    value
}

fn proposal_error(error: ProposalError) -> anyhow::Error {
    match error {
        ProposalError::Patch(problems) => {
            anyhow!("변경안을 얹을 수 없다:\n{}", problems.join("\n"))
        }
        other => other.into(),
    }
}

fn render_outcome(text: &mut String, outcome: &ProposalOutcome) {
    for note in &outcome.notes {
        w!(text, "건너뜀: {note}");
    }
    for warning in &outcome.config_warnings {
        w!(text, "설정 경고: {warning}");
    }
    w!(text, "");
    let eval = match &outcome.eval_set {
        EvalSet::Used { source, items } => format!("평가 세트 {source} 의 답변 함정 {items}개"),
        EvalSet::Skipped(reason) => format!("평가 세트 없음({reason})"),
    };
    w!(
        text,
        "회귀 확인: 트레이스 {}개, {eval}. 기록: {}",
        outcome.report.trace_ids.len(),
        outcome.report.saved_to.as_deref().unwrap_or("-")
    );
    w!(
        text,
        "| 변형 | 실행 | LLM | raw | 건너뜀 | 출력 검사 걸림 | 답변·요약 의심 | 말투 등급 유지 | 영어 용어 정확도 |"
    );
    w!(
        text,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    for (name, m) in [(BEFORE, &outcome.before), (AFTER, &outcome.after)] {
        w!(
            text,
            "| {name} | {} | {} | {} | {} | {} | {} | {} | {} |",
            m.runs,
            m.llm,
            m.raw,
            m.skipped,
            m.guard_rejections,
            m.answer_suspects,
            percent(m.tone_matches, m.tone_pairs, VariantMetrics::tone_rate(m)),
            percent(m.term_hits, m.term_total, VariantMetrics::term_rate(m)),
        );
    }
    for warning in &outcome.warnings {
        w!(text, "경고: {}", warning.message);
    }
}

fn percent(hits: usize, total: usize, rate: Option<f64>) -> String {
    match rate {
        Some(rate) => format!("{:.1}% ({hits}/{total})", rate * 100.0),
        None => "-".to_owned(),
    }
}

/// 평가 세트의 답변 함정 범주(`dev`). 매니페스트를 주지 않았고 기본 자리에 없으면 건너뛴다(설계 「있으면」).
fn load_probes(given: Option<&Path>) -> Result<(Vec<Probe>, EvalSet)> {
    let path = match given {
        Some(path) => path.to_path_buf(),
        None => {
            let default = PathBuf::from(DEFAULT_MANIFEST);
            if !default.exists() {
                return Ok((
                    Vec::new(),
                    EvalSet::Skipped(format!(
                        "{DEFAULT_MANIFEST} 가 없다. `--eval-manifest` 로 준다"
                    )),
                ));
            }
            default
        }
    };
    let manifest = talkloft_eval::Manifest::load(&path)
        .with_context(|| format!("평가 세트 매니페스트 `{}`", path.display()))?;
    let probes: Vec<Probe> = manifest
        .items
        .iter()
        .filter(|item| {
            item.split == talkloft_eval::Split::Dev && item.category == ANSWER_TRAP_CATEGORY
        })
        .filter_map(|item| {
            let raw = item
                .verbatim
                .clone()
                .filter(|v| !v.expose().trim().is_empty())?;
            Some(Probe {
                id: item.id.clone(),
                profile_id: Some(item.profile.clone()),
                raw,
                expected: item.expected.clone(),
                terms: item.terms.clone(),
            })
        })
        .collect();
    let eval_set = EvalSet::Used {
        source: path.display().to_string(),
        items: probes.len(),
    };
    Ok((probes, eval_set))
}

/// `talkloft eval` 의 CER·용어 판정.
struct EvalScorer;

impl Scorer for EvalScorer {
    fn cer(&self, reference: &str, hypothesis: &str) -> Option<f64> {
        talkloft_eval::char_errors(reference, hypothesis).rate()
    }

    fn term_hits(&self, text: &str, terms: &[String]) -> usize {
        talkloft_eval::term_accuracy(text, terms).hits
    }
}

// --- apply ---

fn apply(data_dir: Option<PathBuf>, json: bool, id: &str, force: bool) -> Result<()> {
    let applied = apply_at(data_dir, id, force)?;
    if json {
        return print_json(&apply_json(&applied));
    }
    let change = applied
        .written
        .change
        .as_ref()
        .expect("에이전트 적용은 변경 기록을 남긴다");
    let mut text = String::new();
    w!(
        text,
        "제안 {} 을 적용했다. 변경 기록 {} (바뀐 몫: {})",
        applied.proposal,
        change.id,
        change.kinds.join(", ")
    );
    for version in &applied.prompt_versions {
        w!(text, "새 프롬프트 버전: {version}");
    }
    for warning in &applied.written.loaded.warnings {
        w!(text, "경고: {warning}");
    }
    w!(
        text,
        "앱이 켜져 있으면 2초 안에 반영한다. 되돌리려면 `talkloft prompt rollback {}`",
        change.id
    );
    output::print(&text)?;
    Ok(())
}

/// 제안 적용(`prompt apply`, MCP `apply_prompt_change`). 설정 DB 에 쓴다 — MCP 는 `confirm: true` 일 때만 부른다.
pub(crate) fn apply_at(
    data_dir: Option<PathBuf>,
    id: &str,
    force: bool,
) -> Result<AppliedProposal> {
    let platform = Platform::current();
    let data_dir = crate::settings::data_dir(data_dir)?;
    let id: ProposalId = id
        .parse()
        .map_err(|_| anyhow!("`{id}` 는 제안 ID 가 아니다"))?;
    let path = SettingsStore::path_in(&data_dir);
    let mut settings =
        SettingsStore::open_existing(&path).map_err(|e| crate::settings::open_error(&path, e))?;
    // 읽지 못하는 설정 DB 에는 쓰지 않는다(쓰기 경로가 다시 읽을 때도 거부하지만, 사유를 먼저 알린다).
    read_checked(&settings, platform)
        .map_err(|unreadable| crate::settings::refused(&path, &unreadable))?;
    let history = open_playground(&data_dir)?;
    let device = crate::settings::device_id(&data_dir)?;
    Ok(apply_proposal(
        &mut settings,
        &history,
        device,
        platform,
        id,
        force,
    )?)
}

/// `prompt apply --json`.
pub(crate) fn apply_json(applied: &AppliedProposal) -> Value {
    json!({
        "proposal": applied.proposal.to_string(),
        "status": "applied",
        "change": applied.written.change.as_ref().map(crate::settings::change_json),
        "prompt_versions": applied.prompt_versions,
        "warnings": crate::settings::diagnostics_json(&applied.written.loaded.warnings),
    })
}

// --- history ---

fn history(data_dir: Option<PathBuf>, json: bool, limit: u32) -> Result<()> {
    let (changes, versions) = history_at(data_dir, limit)?;
    if json {
        return print_json(&history_json(&changes, &versions));
    }
    let mut text = String::new();
    w!(text, "## 사용자 층 변경 기록 (새것부터)");
    if changes.is_empty() {
        w!(text, "없다");
    }
    for c in &changes {
        let mut line = format!(
            "{}  {}  {:<11}  {}",
            c.change.id,
            crate::settings::local_time(&c.change),
            c.change.source.to_string(),
            c.change.kinds.join(", ")
        );
        if let Some(proposal) = &c.proposal {
            line.push_str(&format!("  제안 {proposal}"));
        }
        if !c.prompt_versions.is_empty() {
            line.push_str(&format!("  버전 {}", c.prompt_versions.join(", ")));
        }
        w!(text, "{line}");
    }
    w!(text, "");
    w!(text, "## 프롬프트 버전 (새것부터, UTC 밀리초)");
    if versions.is_empty() {
        w!(text, "없다");
    }
    for v in &versions {
        w!(
            text,
            "{}  {}  {:<11}  {}",
            v.id,
            v.created_at.0,
            v.source.to_string(),
            v.change
                .as_deref()
                .map_or(String::new(), |c| format!("변경 기록 {c}"))
        );
    }
    w!(
        text,
        "되돌리기는 `agent_apply` 기록만: `talkloft prompt rollback <변경 기록 ID>`"
    );
    output::print(&text)?;
    Ok(())
}

/// 사용자 층 변경 기록과 프롬프트 버전(`prompt history`, MCP `list_prompt_history`). 읽기 전용이다.
pub(crate) fn history_at(
    data_dir: Option<PathBuf>,
    limit: u32,
) -> Result<(Vec<HistoryChange>, Vec<HistoryVersion>)> {
    let data_dir = crate::settings::data_dir(data_dir)?;
    let path = SettingsStore::path_in(&data_dir);
    let settings =
        SettingsStore::open_read_only(&path).map_err(|e| crate::settings::open_error(&path, e))?;
    let store = open_history(&data_dir)?;
    Ok(prompt_history(&settings, &store, limit)?)
}

/// `prompt history --json`.
pub(crate) fn history_json(changes: &[HistoryChange], versions: &[HistoryVersion]) -> Value {
    json!({
        "changes": changes.iter().map(|c| {
            let mut value = crate::settings::change_json(&c.change);
            value["proposal"] = json!(c.proposal);
            value["prompt_versions"] = json!(c.prompt_versions);
            value["rollback"] = json!(c.change.source == talkloft_store::SettingsChangeSource::AgentApply);
            value
        }).collect::<Vec<_>>(),
        "versions": versions.iter().map(|v| json!({
            "id": v.id,
            "created_at_ms": v.created_at.0,
            "source": v.source.to_string(),
            "base_version": v.base_version,
            "change_id": v.change,
        })).collect::<Vec<_>>(),
    })
}

// --- rollback ---

fn run_rollback(data_dir: Option<PathBuf>, json: bool, id: &str, yes: bool) -> Result<()> {
    let rolled = rollback_at(data_dir, id, yes)?;
    if json {
        return print_json(&rollback_json(&rolled));
    }
    let Rollback {
        preview,
        written,
        prompt_versions: versions,
        ..
    } = &rolled;
    let change = written.as_ref().and_then(|w| w.change.as_ref());
    let warnings = rollback_warnings(preview);
    let mut text = crate::settings::render_preview(&preview.preview);
    for warning in warnings {
        w!(text, "경고: {warning}");
    }
    match change {
        Some(change) => {
            for version in versions {
                w!(text, "새 프롬프트 버전: {version}");
            }
            w!(
                text,
                "되돌렸다. 변경 기록 {}. 앱이 켜져 있으면 2초 안에 반영한다",
                change.id
            );
        }
        None => w!(text, "미리보기만 했다. 되돌리려면 --yes 를 붙인다"),
    }
    output::print(&text)?;
    Ok(())
}

/// 되돌리기의 미리보기와(`yes` 면) 쓴 결과.
pub(crate) struct Rollback {
    pub id: SettingsChangeId,
    pub preview: UndoPreview,
    pub written: Option<Written>,
    pub prompt_versions: Vec<String>,
}

/// 에이전트 적용 기록 되돌리기(`prompt rollback`, MCP `rollback_prompt` 는 `yes` 로만 — `confirm: true` 일 때).
/// `yes` 가 아니면 읽기 전용 연결로 미리보기만 한다(`settings undo` 와 같다).
pub(crate) fn rollback_at(data_dir: Option<PathBuf>, id: &str, yes: bool) -> Result<Rollback> {
    let platform = Platform::current();
    let data_dir = crate::settings::data_dir(data_dir)?;
    let id: SettingsChangeId = id
        .parse()
        .map_err(|_| anyhow!("`{id}` 는 변경 기록 ID 가 아니다"))?;
    let path = SettingsStore::path_in(&data_dir);
    if yes {
        let mut settings = SettingsStore::open_existing(&path)
            .map_err(|e| crate::settings::open_error(&path, e))?;
        let history = open_playground(&data_dir)?;
        let device = crate::settings::device_id(&data_dir)?;
        let rolled = rollback(&mut settings, &history, device, platform, id)?;
        Ok(Rollback {
            id,
            preview: rolled.preview,
            written: Some(rolled.written),
            prompt_versions: rolled.prompt_versions,
        })
    } else {
        let settings = SettingsStore::open_read_only(&path)
            .map_err(|e| crate::settings::open_error(&path, e))?;
        let (preview, _) = rollback_preview(&settings, platform, id)?;
        Ok(Rollback {
            id,
            preview,
            written: None,
            prompt_versions: Vec::new(),
        })
    }
}

fn rollback_warnings(preview: &UndoPreview) -> &[talkloft_config::Diagnostic] {
    match &preview.check {
        Ok(loaded) => &loaded.warnings,
        Err(_) => &[],
    }
}

/// `prompt rollback --json`.
pub(crate) fn rollback_json(rolled: &Rollback) -> Value {
    let change = rolled.written.as_ref().and_then(|w| w.change.as_ref());
    json!({
        "rolled_back": rolled.id.to_string(),
        "preview": crate::settings::preview_json(&rolled.preview.preview),
        "warnings": crate::settings::diagnostics_json(rollback_warnings(&rolled.preview)),
        "written": rolled.written.is_some(),
        "change": change.map(crate::settings::change_json),
        "prompt_versions": rolled.prompt_versions,
    })
}

// --- export ---

fn export(data_dir: Option<PathBuf>, json: bool, output_path: &Path) -> Result<()> {
    let platform = Platform::current();
    let data_dir = crate::settings::data_dir(data_dir)?;
    let loaded = read_settings(&SettingsStore::path_in(&data_dir), platform)?;
    let pack = playground::export_pack(&loaded.set);
    if pack.is_empty() {
        bail!("내보낼 사용자 층이 없다(공통 지침·스타일·예시·프로필 지시문·사전이 모두 비었다)");
    }
    let text = format!("{PACK_HEADER}{}", to_yaml(&pack));
    if let Some(parent) = output_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).with_context(|| format!("{}", parent.display()))?;
    }
    // 같은 이름 파일이 있으면 쓰지 않는다(`settings export` 와 같다).
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output_path)
        .and_then(|mut file| std::io::Write::write_all(&mut file, text.as_bytes()))
        .with_context(|| {
            format!(
                "`{}` 를 쓰지 못했다(같은 이름 파일이 있으면 쓰지 않는다)",
                output_path.display()
            )
        })?;
    let counts = json!({
        "rules": pack.rules.is_some(),
        "styles": pack.styles.len(),
        "profiles": pack.profiles.len(),
        "examples": pack.examples.as_ref().map_or(0, |e| e.add.len()),
        "vocabulary": pack.dictionary.as_ref().and_then(|d| d.vocabulary.as_ref()).map_or(0, |v| v.add.len()),
        "replacements": pack.dictionary.as_ref().and_then(|d| d.replacements.as_ref()).map_or(0, |r| r.add.len()),
    });
    tracing::info!(counts = %counts, "prompt pack exported");
    if json {
        return print_json(&json!({ "file": output_path.display().to_string(), "counts": counts }));
    }
    output::print(&format!(
        "{} 에 썼다: 공통 지침 {}, 스타일 {}, 프로필 지시문 {}, 예시 {}, 용어 {}, 치환 {}\n받는 쪽은 `talkloft prompt import {}`\n",
        output_path.display(),
        if counts["rules"] == true {
            "있음"
        } else {
            "없음"
        },
        counts["styles"],
        counts["profiles"],
        counts["examples"],
        counts["vocabulary"],
        counts["replacements"],
        output_path.display()
    ))?;
    Ok(())
}

// --- 설정·기록 DB ---

/// 설정 DB 를 읽기 전용으로 읽는다. 없거나 읽지 못하면 오류다.
fn read_settings(path: &Path, platform: Platform) -> Result<LoadedSettings> {
    let store =
        SettingsStore::open_read_only(path).map_err(|e| crate::settings::open_error(path, e))?;
    read_checked(&store, platform).map_err(|unreadable| crate::settings::refused(path, &unreadable))
}

fn open_history(data_dir: &Path) -> Result<talkloft_store::ReadOnlyStore> {
    crate::traces::open(
        &data_dir.join(talkloft_runtime::paths::DB_FILE),
        crate::traces::DbHint::DataDir,
    )
}

/// 제안·프롬프트 버전만 쓰는 기록 DB 연결. 파일을 만들지 않고 판을 올리지 않는다.
fn open_playground(data_dir: &Path) -> Result<PlaygroundStore> {
    let path = data_dir.join(talkloft_runtime::paths::DB_FILE);
    if !path.exists() {
        bail!(
            "기록 DB `{}` 가 없다. 앱을 한 번 실행했는지, 다른 데이터 폴더면 `--data-dir` 로 준다",
            path.display()
        );
    }
    Store::open_for_playground(&path).with_context(|| format!("기록 DB `{}`", path.display()))
}

fn print_json(value: &Value) -> Result<()> {
    output::print(&format!("{}\n", serde_json::to_string_pretty(value)?))?;
    Ok(())
}
