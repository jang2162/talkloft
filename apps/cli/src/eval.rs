//! `talkloft eval` (evaluation.md 「채점 도구」, D-14).
//!
//! 지금 도는 경로는 텍스트 입력뿐이다: 단계별 출력 채점(`score`)과 실행 비교(`compare`).
//! 오디오부터 돌리는 `talkloft eval [--realtime]` 은 옵션 모양만 설계대로 열어 두고, engine(작업 6)·
//! llm(작업 7) 이 들어오기 전까지 연결되지 않았다는 오류를 낸다.
//!
//! `--json` 이면 표준 출력에는 JSON 값 하나만 쓴다(규칙 13). 진행 안내와 오류는 표준 오류로 간다.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::output;
use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand, ValueEnum};
use talkloft_eval::{
    CoreToneClassifier, ITEMS_FILE, Manifest, Mic, MicFilter, RunInfo, RunSummary, SplitFilter,
    ToneClassifier, compare, read_items_jsonl, read_stage_outputs, score_outputs, write_run,
};

#[derive(Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct EvalArgs {
    #[command(subcommand)]
    command: Option<EvalCommand>,
    #[command(flatten)]
    run: RunArgs,
}

#[derive(Subcommand)]
enum EvalCommand {
    /// 단계별 출력(JSONL)을 정답과 맞대어 채점한다. 이전 실행의 items.jsonl 도 그대로 받는다
    Score(ScoreArgs),
    /// 두 실행의 지표 차이와 결과가 바뀐 발화를 보여 준다
    Compare(CompareArgs),
}

/// 실행 결과 폴더 이름은 실행 시각(UTC)이 기본이다.
#[derive(Args)]
struct SelectArgs {
    /// 매니페스트 파일
    #[arg(long, default_value = "eval/manifest.yaml")]
    manifest: PathBuf,
    /// 채점할 split. holdout 은 최종 확인에만 쓴다
    #[arg(long, value_enum, default_value_t = SplitArg::Dev)]
    split: SplitArg,
    /// 채점할 녹음 마이크. 판단 기준은 builtin 이다
    #[arg(long, value_enum, default_value_t = MicArg::Builtin)]
    mic: MicArg,
    /// 실행 결과 폴더들의 상위 폴더
    #[arg(long, default_value = "eval/results")]
    results_dir: PathBuf,
    /// 실행 결과 폴더 이름
    #[arg(long)]
    run_id: Option<String>,
    /// 결과를 JSON 으로 표준 출력에 쓴다
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct RunArgs {
    #[command(flatten)]
    select: SelectArgs,
    /// 평가 오디오(WAV) 폴더
    #[arg(long, env = "TALKLOFT_EVAL_AUDIO")]
    audio_dir: Option<PathBuf>,
    /// 설정 폴더(config.yaml·profiles.yaml·dictionary.yaml)
    #[arg(long)]
    config_dir: Option<PathBuf>,
    /// STT 제공자 덮어쓰기 (예: local-qwen)
    #[arg(long)]
    stt: Option<String>,
    /// LLM 제공자 덮어쓰기 (예: anthropic-fast)
    #[arg(long)]
    llm: Option<String>,
    /// VAD 쉼 길이(ms) 덮어쓰기
    #[arg(long)]
    vad_pause_ms: Option<u32>,
    /// 오디오를 실제 속도로 흘려 조각 전사와 지연을 재현한다. 없으면 한 번에 넣는다(fast)
    #[arg(long)]
    realtime: bool,
}

#[derive(Args)]
struct ScoreArgs {
    /// 단계별 출력 JSONL. 한 줄: {"id", "mic"?, "texts": {"stt"?, "replaced"?, "final"?}, "fallback"?, "tail_latency_ms"?}
    input: PathBuf,
    #[command(flatten)]
    select: SelectArgs,
}

#[derive(Args)]
struct CompareArgs {
    /// 기준 실행(실행 폴더 경로 또는 --results-dir 안의 이름)
    run_a: PathBuf,
    /// 비교할 실행
    run_b: PathBuf,
    /// 실행 결과 폴더들의 상위 폴더
    #[arg(long, default_value = "eval/results")]
    results_dir: PathBuf,
    /// 결과를 JSON 으로 표준 출력에 쓴다
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum SplitArg {
    Dev,
    Holdout,
    All,
}

impl From<SplitArg> for SplitFilter {
    fn from(s: SplitArg) -> Self {
        match s {
            SplitArg::Dev => SplitFilter::Dev,
            SplitArg::Holdout => SplitFilter::Holdout,
            SplitArg::All => SplitFilter::All,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum MicArg {
    Builtin,
    Usb,
    All,
}

impl From<MicArg> for MicFilter {
    fn from(m: MicArg) -> Self {
        match m {
            MicArg::Builtin => MicFilter::Builtin,
            MicArg::Usb => MicFilter::Usb,
            MicArg::All => MicFilter::All,
        }
    }
}

pub fn run(args: EvalArgs) -> ExitCode {
    let result = match args.command {
        Some(EvalCommand::Score(args)) => score(args),
        Some(EvalCommand::Compare(args)) => compare_runs(args),
        None => pipeline(args.run),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("talkloft eval: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// 말투 등급 분류기. 분류 규칙은 core 가 갖는다(앱의 `tone_shift` 와 같은 규칙).
fn tone_classifier() -> Option<&'static dyn ToneClassifier> {
    Some(&CoreToneClassifier)
}

fn pipeline(args: RunArgs) -> Result<()> {
    // 설정이 틀렸다는 것은 엔진이 붙은 뒤에도 같은 오류이므로 매니페스트는 먼저 확인한다.
    Manifest::load(&args.select.manifest)?;
    let llm = if args.llm.is_some() {
        " LLM 단계는 구현 1단계 작업 7에서 연결한다."
    } else {
        ""
    };
    bail!(
        "오디오부터 돌리는 평가는 STT 엔진이 아직 연결되지 않았다(구현 1단계 작업 6).{llm} \
         단계별 출력이 이미 있으면 `talkloft eval score <파일>` 로 채점한다"
    )
}

fn score(args: ScoreArgs) -> Result<()> {
    let s = &args.select;
    let manifest = Manifest::load(&s.manifest)?;
    let outputs =
        read_stage_outputs(&args.input).with_context(|| format!("`{}`", args.input.display()))?;
    let classifier = tone_classifier();
    let scoring = score_outputs(&manifest, outputs, s.split.into(), s.mic.into(), classifier)?;
    let summary = RunSummary::from_items(&scoring.items, s.mic.into());

    let run_id = match &s.run_id {
        Some(id) => checked_run_id(id)?,
        None => default_run_id(),
    };
    let run_dir = s.results_dir.join(&run_id);
    let info = RunInfo {
        run_id,
        mode: "score".to_owned(),
        manifest: s.manifest.clone(),
        input: Some(args.input.clone()),
        split: s.split.into(),
        mic: s.mic.into(),
        tone_classifier: classifier.is_some(),
        skipped: scoring.skipped,
        missing: scoring.missing.clone(),
    };
    write_run(&run_dir, &info, &scoring.items, &summary)?;

    // 수치와 경로만 쓴다. 발화 내용은 결과 파일에만 있다.
    eprintln!(
        "talkloft eval: 발화 {}개 채점, 출력 없음 {}개, 건너뛴 줄 {}개",
        scoring.items.len(),
        scoring.missing.len(),
        scoring.skipped
    );
    if s.json {
        let value = serde_json::json!({
            "run_id": info.run_id,
            "run_dir": run_dir,
            "run": info,
            "summary": summary,
        });
        output::print(&format!("{}\n", serde_json::to_string_pretty(&value)?))?;
    } else {
        let mut out = format!("결과: {}\n\n", run_dir.display());
        for (mic, mic_summary) in &summary.mics {
            out.push_str(&format!(
                "{mic}:\n| 지표 | 값 | 발화 수 | 목표 |\n| --- | --- | --- | --- |\n"
            ));
            for row in mic_summary.metrics.rows() {
                // 목표는 기준 마이크(builtin)에만 건다(evaluation.md 「마이크 비교」).
                let target = if *mic == Mic::Builtin {
                    row.target
                } else {
                    "참고"
                };
                out.push_str(&format!(
                    "| {} | {} | {} | {target} |\n",
                    row.label,
                    row.format_value(),
                    row.items
                ));
            }
            out.push('\n');
        }
        output::print(&out)?;
    }
    Ok(())
}

fn compare_runs(args: CompareArgs) -> Result<()> {
    let load = |run: &Path| {
        let dir = resolve_run(run, &args.results_dir);
        read_items_jsonl(&dir.join(ITEMS_FILE))
    };
    let a = load(&args.run_a)?;
    let b = load(&args.run_b)?;
    let comparison = compare(&a, &b);
    if args.json {
        output::print(&format!("{}\n", serde_json::to_string_pretty(&comparison)?))?;
    } else {
        output::print(&format!(
            "A: {}\nB: {}\n\n{}",
            args.run_a.display(),
            args.run_b.display(),
            comparison.render()
        ))?;
    }
    Ok(())
}

/// 실행 폴더 경로가 있으면 그것을, 없으면 `results_dir` 안의 이름으로 본다.
fn resolve_run(run: &Path, results_dir: &Path) -> PathBuf {
    if run.is_dir() {
        run.to_path_buf()
    } else {
        results_dir.join(run)
    }
}

/// 실행 폴더 이름은 `results_dir` 바로 아래 한 단계여야 한다(`../x`, `a/b` 거부).
fn checked_run_id(id: &str) -> Result<String> {
    let ok = !id.is_empty()
        && id != "."
        && id != ".."
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if !ok {
        bail!("실행 이름 `{id}`는 영숫자와 `-` `_` `.` 만 쓸 수 있다");
    }
    Ok(id.to_owned())
}

/// `YYYYMMDD-HHMMSS` (UTC).
fn default_run_id() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format_run_id(secs)
}

fn format_run_id(unix_secs: u64) -> String {
    let (days, rem) = (unix_secs / 86_400, unix_secs % 86_400);
    let (y, m, d) = civil_from_days(days as i64);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// 1970-01-01 부터의 일 수 → (년, 월, 일). Howard Hinnant 의 `civil_from_days` 알고리즘.
/// 날짜 하나 때문에 시간 크레이트를 들이지 않으려고 직접 둔다.
pub(crate) fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_id_from_unix_time() {
        assert_eq!(format_run_id(0), "19700101-000000");
        // 1970-03-01: 1월 31일 + 2월 28일 = 59일
        assert_eq!(format_run_id(59 * 86_400), "19700301-000000");
        // 2000-02-29 (400년 윤년): 11016일
        assert_eq!(format_run_id(11_016 * 86_400 + 3_661), "20000229-010101");
        // 2024-01-01T00:00:00Z = 1704067200
        assert_eq!(format_run_id(1_704_067_200), "20240101-000000");
    }

    #[test]
    fn run_id_must_stay_inside_results_dir() {
        assert!(checked_run_id("baseline-1").is_ok());
        assert!(checked_run_id("d05_qwen.v2").is_ok());
        for bad in ["", ".", "..", "../x", "a/b", "a\\b", "공백 있음"] {
            assert!(checked_run_id(bad).is_err(), "{bad:?}");
        }
    }
}
