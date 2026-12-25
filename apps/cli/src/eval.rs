//! `talkloft eval` (evaluation.md 「채점 도구」, D-14).
//!
//! - `talkloft eval [--realtime]`: 오디오부터 STT·사전 치환·LLM 정리까지 앱과 같은 core 경로로 돌려
//!   채점한다(`pipeline` 모듈).
//! - `score`: 이미 있는 단계별 출력(JSONL)을 채점한다. `compare`: 두 실행 비교.
//! - `durations`: 녹음 길이를 매니페스트 `duration_ms` 에 채운다(`durations` 모듈).
//!
//! `--json` 이면 표준 출력에는 JSON 값 하나만 쓴다(규칙 13). 진행 안내와 오류는 표준 오류로 간다.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

mod durations;
mod guard;
mod pipeline;

use std::sync::Arc;

use crate::output;
use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand, ValueEnum};
use talkloft_config::packs::{FormalityMethod, LanguageLayer, LanguagePack, SuffixMethod};
use talkloft_eval::{
    Applicable, AudioCodec, CoreToneClassifier, GuardInfo, ITEMS_FILE, LanguageInfo,
    MIXED_SPLITS_WARNING, Manifest, Mic, MicFilter, PipelineInfo, PipelineOptions, PlaybackMode,
    RunInfo, RunSummary, SplitFilter, ToneClassifier, compare, read_items_jsonl,
    read_stage_outputs, score_outputs_in, write_run, write_run_with,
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
    /// 단계별 출력(JSONL)을 정답과 비교해 채점합니다. 이전 실행의 items.jsonl도 사용할 수 있습니다
    Score(ScoreArgs),
    /// 두 실행의 지표 차이와 결과가 변경된 발화를 표시합니다
    Compare(CompareArgs),
    /// 녹음 파일 길이로 매니페스트의 duration_ms를 채웁니다. 기본은 미리보기이고, --write를 지정하면 저장합니다
    Durations(durations::DurationsArgs),
}

/// 실행 결과 폴더 이름은 실행 시각(UTC)이 기본이다.
#[derive(Args)]
struct SelectArgs {
    /// 매니페스트 파일
    #[arg(long, default_value = "eval/manifest.yaml")]
    manifest: PathBuf,
    /// 채점할 split. holdout은 최종 확인에만 사용합니다
    #[arg(long, value_enum, default_value_t = SplitArg::Dev)]
    split: SplitArg,
    /// 채점할 녹음 마이크. 판단 기준은 builtin입니다
    #[arg(long, value_enum, default_value_t = MicArg::Builtin)]
    mic: MicArg,
    /// 실행 결과 폴더들의 상위 폴더 [기본: 매니페스트 폴더의 results]
    #[arg(long)]
    results_dir: Option<PathBuf>,
    /// 실행 결과 폴더 이름
    #[arg(long)]
    run_id: Option<String>,
    /// 결과를 JSON으로 표준 출력에 출력합니다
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
    /// 내보낸 설정 파일 폴더(config.yaml 등). 가져오기와 같은 방식으로 읽고 검증하며, 설정 DB에는 저장하지 않습니다(없는 파일은 이 OS의 기본 설정). 생략하면 설정 DB를
    /// 읽기 전용으로 읽습니다
    #[arg(long)]
    config_dir: Option<PathBuf>,
    /// STT 제공자 덮어쓰기 (예: local-whisper)
    #[arg(long)]
    stt: Option<String>,
    /// LLM 제공자 덮어쓰기 (예: anthropic-fast)
    #[arg(long)]
    llm: Option<String>,
    /// VAD 쉼 길이(ms) 덮어쓰기
    #[arg(long)]
    vad_pause_ms: Option<u32>,
    /// 오디오를 실제 속도로 재생해 조각 전사와 지연을 재현합니다. 생략하면 한 번에 처리합니다(fast)
    #[arg(long)]
    realtime: bool,
    /// STT 결과 캐시 폴더. fast는 여기서 읽고, 두 모드 모두 새 결과를 저장합니다 [기본: 매니페스트 폴더의 cache]
    #[arg(long)]
    cache_dir: Option<PathBuf>,
    /// STT 캐시를 사용하지 않습니다
    #[arg(long)]
    no_cache: bool,
    /// STT 앞에서 오디오에 적용할 코덱: `pcm`(변환 안 함) 또는 `opus:<kbps>`(릴레이 업로드와 같은 Opus로 메모리에서 인코드 → 디코드). 코덱마다 STT 캐시를
    /// 따로 저장합니다
    #[arg(long, value_name = "pcm|opus:KBPS", default_value_t = AudioCodec::Pcm)]
    audio_codec: AudioCodec,
    /// 통합 처리로 실행합니다. 발화마다 설정의 릴레이(`pipeline.relays.<ID>`)에 앱과 같은 설정 묶음과 Opus 조각을 보내고, 릴레이가 실패하면 앱처럼 그 발화를
    /// 기기에서 단계별로 처음부터 처리합니다. STT 캐시를 사용하지 않습니다. `--llm`, 출력 검사 기준 덮어쓰기, `--audio-codec opus:…`와 함께 사용할 수
    /// 없습니다(릴레이가 자체 체인, 앱 기본 기준, 자체 Opus 업로드로 처리합니다)
    #[arg(long, value_name = "RELAY", conflicts_with = "llm")]
    pipeline: Option<String>,
    /// 이 언어 팩(내장 팩 ID나 `pack.yaml`·팩 폴더)을 가져오지 않고 이 실행에만 주 언어 팩으로 사용합니다. 모든 프로필이 이 팩을 사용하고(프로필의 `language`는
    /// 무시), 사용자 사전도 함께 적용합니다. STT 언어는 앱처럼 사용자의 `stt.language`가 우선합니다. `--pipeline`과 함께 사용할 수 없습니다
    #[arg(long, value_name = "PACK", conflicts_with = "pipeline")]
    pack: Option<String>,
    /// `--pack`과 함께: 섞어 쓰는 언어(쉼표로 구분, `""`는 섞어 쓰는 언어 없음). 생략하면 설정의 섞어 쓰는 언어 중 그 팩에 있는 것
    #[arg(long, value_delimiter = ',', requires = "pack")]
    mixed: Option<Vec<String>>,
    #[command(flatten)]
    guard: guard::GuardArgs,
}

#[derive(Args)]
struct ScoreArgs {
    /// 단계별 출력 JSONL. 한 줄: {"id", "mic"?, "texts": {"stt"?, "replaced"?, "final"?}, "fallback"?, "tail_latency_ms"?}
    input: PathBuf,
    /// 채점할 출력을 받아쓴 언어 팩(내장 팩 ID나 파일). 지표 범위(말투 방식이 `none`이면 말투 지표 해당 없음, 붙는 꼴이 `none`이면 WER)와 `summary.md`
    /// 머리말의 팩 버전만 정합니다
    #[arg(long, value_name = "PACK")]
    pack: Option<String>,
    #[command(flatten)]
    select: SelectArgs,
}

#[derive(Args)]
struct CompareArgs {
    /// 기준 실행(실행 폴더 경로 또는 --results-dir 안의 이름)
    run_a: PathBuf,
    /// 비교할 실행
    run_b: PathBuf,
    /// 실행 이름을 찾는 폴더. 현재 폴더 기준입니다
    #[arg(long, default_value = "eval/results")]
    results_dir: PathBuf,
    /// 결과를 JSON으로 표준 출력에 출력합니다
    #[arg(long)]
    json: bool,
}

impl SelectArgs {
    fn results_dir(&self) -> PathBuf {
        self.results_dir
            .clone()
            .unwrap_or_else(|| manifest_dir(&self.manifest).join("results"))
    }
}

impl RunArgs {
    fn cache_dir(&self) -> PathBuf {
        self.cache_dir
            .clone()
            .unwrap_or_else(|| manifest_dir(&self.select.manifest).join("cache"))
    }
}

/// 결과·캐시 기본 위치의 기준. 받아쓴 텍스트가 든 결과·캐시가 매니페스트 옆(저장소의 `eval/`, `.gitignore` 가
/// 가린다)에 생기게 한다 — 작업 폴더 기준이면 다른 폴더에서 `--manifest` 만 주고 돌렸을 때 그 자리에 생긴다.
fn manifest_dir(manifest: &Path) -> &Path {
    manifest
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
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
    // 오류 머리말은 그 하위 명령의 요약 줄과 같게 둔다.
    let (prefix, result) = match args.command {
        Some(EvalCommand::Score(args)) => ("talkloft eval", score(args)),
        Some(EvalCommand::Compare(args)) => ("talkloft eval", compare_runs(args)),
        Some(EvalCommand::Durations(args)) => ("talkloft eval durations", durations::run(args)),
        None => ("talkloft eval", pipeline(args.run)),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{prefix}: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// 말투 등급 분류기. 분류 규칙은 core 가 갖는다(앱의 `tone_shift` 와 같은 규칙). 말투 방식이 `none` 인 팩은 지표 범위
/// ([`applicable`])가 분류기를 떼어 낸다.
fn tone_classifier() -> Option<&'static dyn ToneClassifier> {
    Some(&CoreToneClassifier)
}

/// `--pack` 으로 고른 팩과 그 원문 해시.
struct ChosenPack {
    pack: LanguagePack,
    source: talkloft_config::packs::PackSource,
    sha256: String,
}

fn choose_pack(spec: &str) -> Result<ChosenPack> {
    let (pack, source, text) = crate::packs::resolve_pack_text(spec)?;
    Ok(ChosenPack {
        pack,
        source,
        sha256: LanguageInfo::text_sha256(&text),
    })
}

/// 언어에 따라 해당 없는 지표(D-76 「평가」). 팩을 주지 않으면 1단계(한국어) 그대로다.
fn applicable(pack: Option<&LanguagePack>) -> Applicable {
    match pack {
        None => Applicable::default(),
        Some(pack) => Applicable {
            tone: pack.text.formality != FormalityMethod::None,
            over_restoration: true,
            // 붙는 꼴이 없는 언어는 공백으로 나눈 단어가 단위다. 한국어는 띄어쓰기 정답이 하나로 정해지지 않아
            // 공백을 지운 CER 만 낸다(evaluation.md 「CER 계산 전 정규화」).
            word_errors: pack.text.suffixes == SuffixMethod::None,
        },
    }
}

fn language_info(
    chosen: &ChosenPack,
    layer: Option<&LanguageLayer>,
    stt_language: std::collections::BTreeMap<String, String>,
) -> LanguageInfo {
    let pack = &chosen.pack;
    LanguageInfo {
        id: pack.id.clone(),
        revision: pack.revision,
        source: chosen.source.as_str().to_owned(),
        sha256: chosen.sha256.clone(),
        mixed: layer.map(|l| l.mixed.clone()).unwrap_or_default(),
        suffixes: pack.text.suffixes.as_str().to_owned(),
        formality: pack.text.formality.as_str().to_owned(),
        stt_language,
    }
}

/// `config.snapshot.yaml` 끝에 붙이는 언어 팩 줄(D-76 「평가」: 팩 id·revision·파일 해시).
fn language_snapshot(info: &LanguageInfo) -> String {
    format!(
        "language_pack: {{ id: {}, revision: {}, source: {}, sha256: {}, mixed: [{}] }}\n",
        info.id,
        info.revision,
        info.source,
        info.sha256,
        info.mixed.join(", ")
    )
}

fn pipeline(args: RunArgs) -> Result<()> {
    let s = &args.select;
    // 설정·모델보다 매니페스트와 녹음을 먼저 확인한다. 둘 다 사람이 고칠 것이고, runtime 은 모델 폴더를 연다.
    let manifest = Manifest::load(&s.manifest)?;
    let Some(audio_dir) = &args.audio_dir else {
        bail!(
            "평가 오디오 폴더가 없습니다. --audio-dir이나 TALKLOFT_EVAL_AUDIO로 지정하세요. \
             단계별 출력이 이미 있으면 `talkloft eval score <파일>`로 채점합니다"
        );
    };
    if args.pipeline.is_some() {
        if args.audio_codec != AudioCodec::Pcm {
            bail!(
                "--pipeline은 --audio-codec과 함께 쓰지 않습니다. 릴레이 업로드가 이미 Opus입니다"
            );
        }
        if args.guard.settings() != talkloft_core::GuardSettings::default() {
            bail!(
                "--pipeline은 출력 검사 기준 덮어쓰기와 함께 쓰지 않습니다. 릴레이는 앱 기본 기준으로 검사합니다"
            );
        }
    }
    let (mut inputs, absent) =
        pipeline::read_inputs(&manifest, audio_dir, s.split.into(), s.mic.into())?;
    for input in &mut inputs {
        input.audio = args.audio_codec.apply(&input.audio)?;
    }
    if inputs.is_empty() {
        bail!(
            "선택한 split·마이크에 돌릴 녹음이 없습니다(`{}`에 없는 파일 {absent}개)",
            audio_dir.display()
        );
    }
    let run_id = match &s.run_id {
        Some(id) => checked_run_id(id)?,
        None => default_run_id(),
    };
    let run_dir = s.results_dir().join(&run_id);
    if run_dir.exists() {
        // 수 분 걸리는 실행을 끝낸 뒤에 쓰기에서 실패하지 않게 미리 본다.
        bail!("실행 폴더 `{}`가 이미 있습니다", run_dir.display());
    }

    // 팩은 runtime 보다 먼저 읽는다 — 사람이 고칠 파일이고, 틀린 팩으로 모델을 올리지 않는다.
    let chosen = args.pack.as_deref().map(choose_pack).transpose()?;
    let (runtime, captured_config) = pipeline::start_runtime(args.config_dir.as_deref())?;
    let runtime = Arc::new(runtime);
    let layer = match &chosen {
        None => None,
        Some(chosen) => {
            let mixed = match &args.mixed {
                Some(mixed) => mixed.clone(),
                // `prompt show --pack` 과 같다: 설정(사전 몫)의 혼용 언어 중 그 팩에 있는 것.
                None => runtime
                    .assembly()
                    .config()
                    .dictionary
                    .language
                    .mixed
                    .iter()
                    .filter(|code| chosen.pack.mixed.contains_key(*code))
                    .cloned()
                    .collect(),
            };
            Some(crate::packs::layer_of(&chosen.pack, chosen.source, &mixed)?)
        }
    };
    let overrides = pipeline::Overrides {
        stt: args.stt.clone(),
        llm: args.llm.clone(),
        vad_pause_ms: args.vad_pause_ms,
        guard: args.guard.clone(),
        pipeline: args.pipeline.clone(),
    };
    let env = Arc::new(pipeline::CliEnv::new(
        Arc::clone(&runtime),
        overrides.clone(),
        layer.clone(),
    ));
    let mut profiles: Vec<String> = inputs.iter().map(|i| i.profile.clone()).collect();
    profiles.sort();
    profiles.dedup();
    let language = chosen
        .as_ref()
        .map(|c| language_info(c, layer.as_ref(), env.stt_languages(&profiles)));
    if let Some(language) = &language {
        // 사용자의 `stt.language`(기기·프로필)가 팩보다 앞선다(D-76). 다른 언어로 받아쓰면 그 실행은 그 팩의 평가가 아니다.
        for (profile, stt) in &language.stt_language {
            if *stt != chosen.as_ref().map_or("", |c| c.pack.stt.language.as_str()) {
                eprintln!(
                    "talkloft eval: 경고: 프로필 `{profile}`의 STT 언어가 `{stt}`입니다(설정의 `stt.language`가 팩 `{}`보다 우선합니다)",
                    language.id
                );
            }
        }
    }
    let (stt_names, llm_names) = env.describe(&profiles);
    let vad = talkloft_eval::PipelineEnv::vad_key(&*env);
    let mode = if args.realtime {
        PlaybackMode::Realtime
    } else {
        PlaybackMode::Fast
    };
    let cache_dir = args.cache_dir();
    let cache = pipeline::cache_for(&cache_dir, !args.no_cache);
    eprintln!(
        "talkloft eval: {} 모드로 녹음 {}개를 돌립니다(폴더에 없는 녹음 {absent}개)",
        mode.as_str(),
        inputs.len()
    );
    let run = pipeline::run(Arc::clone(&env), inputs, PipelineOptions { mode, cache })?;

    let classifier = tone_classifier();
    let scoring = score_outputs_in(
        &manifest,
        run.outputs,
        s.split.into(),
        s.mic.into(),
        classifier,
        applicable(chosen.as_ref().map(|c| &c.pack)),
    )?;
    let summary = RunSummary::from_items_in(&scoring.items, s.mic.into(), scoring.applicable);
    let info = RunInfo {
        run_id,
        mode: mode.as_str().to_owned(),
        manifest: s.manifest.clone(),
        input: Some(audio_dir.clone()),
        split: s.split.into(),
        mic: s.mic.into(),
        tone_classifier: classifier.is_some() && scoring.applicable.tone,
        skipped: scoring.skipped,
        missing: scoring.missing.clone(),
        language: language.clone(),
        pipeline: Some(PipelineInfo {
            stt: stt_names,
            llm: llm_names,
            vad: vad.clone(),
            audio_codec: args.audio_codec,
            guard: GuardInfo::from(env.guard()),
            // 통합 처리(`--pipeline`)는 폴백한 발화까지 STT 캐시를 읽지도 쓰지도 않는다 — 쓰지 않은 폴더를 적지 않는다.
            cache: (!args.no_cache && args.pipeline.is_none()).then_some(cache_dir),
            cache_hits: run.cache_hits,
            stt_failures: run.stt_failures,
            relay: args.pipeline.clone(),
        }),
    };
    let mut snapshot = pipeline::config_snapshot(&captured_config, &overrides, &vad);
    if let Some(language) = &language {
        snapshot.push_str(&language_snapshot(language));
    }
    write_run_with(
        &run_dir,
        &info,
        &scoring.items,
        &summary,
        &[(pipeline::CONFIG_SNAPSHOT_FILE, snapshot.as_bytes())],
    )?;

    eprintln!(
        "talkloft eval: 발화 {}개 채점, 출력 없음 {}개, STT 캐시 적중 {}개",
        scoring.items.len(),
        scoring.missing.len(),
        run.cache_hits
    );
    print_result(s.json, &info, &run_dir, &summary)
}

/// 채점 결과를 표준 출력에 쓴다. `--json` 이면 JSON 값 하나만 쓴다(규칙 13).
fn print_result(json: bool, info: &RunInfo, run_dir: &Path, summary: &RunSummary) -> Result<()> {
    if info.split == SplitFilter::All {
        eprintln!("talkloft eval: 경고: {MIXED_SPLITS_WARNING}");
    }
    if json {
        let value = serde_json::json!({
            "run_id": info.run_id,
            "run_dir": run_dir,
            "run": info,
            "summary": summary,
        });
        output::print(&format!("{}\n", serde_json::to_string_pretty(&value)?))?;
        return Ok(());
    }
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
    Ok(())
}

fn score(args: ScoreArgs) -> Result<()> {
    let s = &args.select;
    let manifest = Manifest::load(&s.manifest)?;
    let outputs =
        read_stage_outputs(&args.input).with_context(|| format!("`{}`", args.input.display()))?;
    let chosen = args.pack.as_deref().map(choose_pack).transpose()?;
    let classifier = tone_classifier();
    let scoring = score_outputs_in(
        &manifest,
        outputs,
        s.split.into(),
        s.mic.into(),
        classifier,
        applicable(chosen.as_ref().map(|c| &c.pack)),
    )?;
    let summary = RunSummary::from_items_in(&scoring.items, s.mic.into(), scoring.applicable);

    let run_id = match &s.run_id {
        Some(id) => checked_run_id(id)?,
        None => default_run_id(),
    };
    let run_dir = s.results_dir().join(&run_id);
    let info = RunInfo {
        run_id,
        mode: "score".to_owned(),
        manifest: s.manifest.clone(),
        input: Some(args.input.clone()),
        split: s.split.into(),
        mic: s.mic.into(),
        tone_classifier: classifier.is_some() && scoring.applicable.tone,
        skipped: scoring.skipped,
        missing: scoring.missing.clone(),
        pipeline: None,
        // 단계별 출력만 채점하므로 혼용 언어·STT 언어는 모른다(그 출력을 낸 실행의 `summary.md` 에 있다).
        language: chosen
            .as_ref()
            .map(|c| language_info(c, None, Default::default())),
    };
    write_run(&run_dir, &info, &scoring.items, &summary)?;

    // 수치와 경로만 쓴다. 발화 내용은 결과 파일에만 있다.
    eprintln!(
        "talkloft eval: 발화 {}개 채점, 출력 없음 {}개, 건너뛴 줄 {}개",
        scoring.items.len(),
        scoring.missing.len(),
        scoring.skipped
    );
    print_result(s.json, &info, &run_dir, &summary)
}

fn compare_runs(args: CompareArgs) -> Result<()> {
    let load = |run: &Path| {
        let dir = resolve_run(run, &args.results_dir);
        read_items_jsonl(&dir.join(ITEMS_FILE))
    };
    let a = load(&args.run_a)?;
    let b = load(&args.run_b)?;
    let comparison = compare(&a, &b);
    // 사람용 출력은 표 위에 싣는다. `--json` 이면 `warnings` 칸에 있고, 표준 오류에도 알린다.
    if args.json {
        for warning in &comparison.warnings {
            eprintln!("talkloft eval: 경고: {warning}");
        }
    }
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

/// 이름 하나(`baseline`)는 `results_dir` 안의 실행으로 먼저 본다 — 작업 폴더에 같은 이름 폴더가 있어도 실행 이름이
/// 이긴다. `results_dir` 에 없을 때만 작업 폴더의 그 폴더를 쓴다. 경로(`./baseline`, `a/b`, 절대 경로)는 폴더가 있으면
/// 그대로 쓴다.
fn resolve_run(run: &Path, results_dir: &Path) -> PathBuf {
    let mut components = run.components();
    let bare = matches!(
        (components.next(), components.next()),
        (Some(std::path::Component::Normal(_)), None)
    );
    let named = results_dir.join(run);
    if (bare && named.is_dir()) || !run.is_dir() {
        named
    } else {
        run.to_path_buf()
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
        bail!("실행 이름 `{id}`는 영숫자와 `-` `_` `.`만 쓸 수 있습니다");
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
    let (y, m, d) = talkloft_core::playground::civil_from_days(days as i64);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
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
    fn results_and_cache_default_to_the_manifest_folder() {
        assert_eq!(
            manifest_dir(Path::new("eval/manifest.yaml")),
            Path::new("eval")
        );
        assert_eq!(
            manifest_dir(Path::new("/data/set/m.yaml")),
            Path::new("/data/set")
        );
        assert_eq!(manifest_dir(Path::new("m.yaml")), Path::new("."));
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
