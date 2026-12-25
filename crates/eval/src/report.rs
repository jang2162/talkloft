//! 실행 결과 파일 (evaluation.md 「채점 도구」 출력): `items.jsonl`, `summary.md`.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::Serialize;
use talkloft_core::{GuardSettings, RatioRange};

use crate::cache::VadKey;
use crate::codec::AudioCodec;
use crate::error::EvalError;
use crate::ignore::create_ignored_dir;
use crate::manifest::{Mic, MicFilter, SplitFilter};
use crate::outputs::parse_jsonl;
use crate::score::{ItemKey, ItemResult, REVIEW_CER_THRESHOLD};
use crate::summary::{
    Aggregate, NOT_APPLICABLE, RunSummary, Summary, Unit, format_value, mic_role,
};

pub const ITEMS_FILE: &str = "items.jsonl";

/// `--split all` 로 채점한 표의 경고. 결정은 dev 로만 한다(evaluation.md 「평가 세트」).
pub const MIXED_SPLITS_WARNING: &str = "dev와 holdout 발화를 한 표에 섞었습니다(`--split all`). 프롬프트·기준값은 dev로만 맞추고 holdout은 최종 확인에 따로 채점합니다";
pub const SUMMARY_FILE: &str = "summary.md";

/// 실행 하나의 조건. `summary.md` 머리에 쓴다.
#[derive(Debug, Clone, Serialize)]
pub struct RunInfo {
    pub run_id: String,
    /// `score`(단계별 출력 채점), `fast`·`realtime`(오디오부터 돌림).
    pub mode: String,
    pub manifest: PathBuf,
    /// 채점한 단계별 출력 파일.
    pub input: Option<PathBuf>,
    pub split: SplitFilter,
    pub mic: MicFilter,
    /// 말투 분류기를 붙였는지. 없으면 말투·어미 유지율을 재지 않는다.
    pub tone_classifier: bool,
    pub skipped: usize,
    pub missing: Vec<ItemKey>,
    /// 오디오부터 돌렸을 때의 조건.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pipeline: Option<PipelineInfo>,
    /// `--pack` 으로 준 언어 팩(D-76 「평가」). 없으면 설정의 받아쓰기 언어로 돌았다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<LanguageInfo>,
}

/// 이 실행에만 주 언어 팩으로 쓴 팩(`talkloft eval --pack`). 팩 내용은 싣지 않고 판과 해시만 싣는다.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LanguageInfo {
    pub id: String,
    pub revision: u32,
    /// `bundled`(앱 내장 팩 id 로 줌)·`file`(파일, 가져오지 않음).
    pub source: String,
    /// 팩 원문(`pack.yaml` 바이트)의 sha256.
    pub sha256: String,
    /// 고른 혼용 언어, 고른 순서.
    pub mixed: Vec<String>,
    /// 붙는 꼴 방식(`text.suffixes`)과 말투 방식(`text.formality`) 이름.
    pub suffixes: String,
    pub formality: String,
    /// 프로필별 STT 요청 언어(`auto` 는 자동 감지). 사용자의 `stt.language` 가 팩보다 앞선다(D-76 「설정」).
    pub stt_language: std::collections::BTreeMap<String, String>,
}

impl LanguageInfo {
    /// 팩 원문의 sha256(16진수).
    pub fn text_sha256(text: &str) -> String {
        use sha2::{Digest, Sha256};
        crate::audio::hex(&Sha256::digest(text.as_bytes()))
    }
}

/// 오디오부터 돌린 실행의 조건. 비교할 때 무엇이 달랐는지 보는 데 쓴다. 키·내용은 없다.
#[derive(Debug, Clone, Serialize)]
pub struct PipelineInfo {
    /// 프로필별 STT 체인(D-55: 칸을 `→` 로 이은 것, `--stt` 면 그 제공자).
    pub stt: std::collections::BTreeMap<String, String>,
    /// 프로필별 LLM 체인(제공자 이름 순서, 끝의 `raw` 는 빼고). 비었으면 LLM 단계가 없다.
    pub llm: std::collections::BTreeMap<String, Vec<String>>,
    pub vad: VadKey,
    /// STT 앞 오디오 코덱 왕복(`--audio-codec`, D-74). 코덱이 없으면 `pcm`.
    pub audio_codec: AudioCodec,
    /// LLM 출력 검사 기준. 기준값 평가(D-12)에서 실행마다 바꿔 돌린다.
    pub guard: GuardInfo,
    /// STT 캐시 폴더. 끄면 `None`.
    pub cache: Option<PathBuf>,
    pub cache_hits: usize,
    /// STT 가 끝까지 되지 않은 발화.
    pub stt_failures: Vec<ItemKey>,
    /// 통합 처리로 돌렸으면 그 릴레이 ID(`--pipeline`, D-74). 발화마다 어떻게 끝났는지는 `items.jsonl` 의 `run.pipeline`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<String>,
}

/// 실행에 쓴 출력 검사 기준(cleanup-prompt.md 「기준값」). `GuardSettings` 를 그대로 옮긴다.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GuardInfo {
    pub minimal: RatioRange,
    pub casual: RatioRange,
    pub polished: RatioRange,
    pub max_term_loss: f64,
}

impl From<&GuardSettings> for GuardInfo {
    /// 필드를 하나씩 꺼낸다 — 기준이 늘면 여기서 컴파일이 깨져 실행 기록에 넣을지 정하게 한다.
    fn from(g: &GuardSettings) -> Self {
        let GuardSettings {
            minimal,
            casual,
            polished,
            max_term_loss,
        } = g;
        Self {
            minimal: *minimal,
            casual: *casual,
            polished: *polished,
            max_term_loss: *max_term_loss,
        }
    }
}

/// `summary.md` 를 만든다.
///
/// ID·범주·수치만 싣고 발화 내용은 싣지 않는다. 결정에 쓴 실행의 `summary.md` 는 `eval/reports/` 에
/// 커밋되고(evaluation.md 「저장 위치」), 내용은 같은 폴더의 `items.jsonl` 에 이미 있다.
pub fn render_summary_md(info: &RunInfo, summary: &RunSummary) -> String {
    let mut md = String::new();
    let _ = writeln!(md, "# 평가 결과 {}\n", info.run_id);
    let _ = writeln!(md, "- 모드: {}", info.mode);
    let home = std::env::home_dir();
    let _ = writeln!(
        md,
        "- 매니페스트: {}",
        shown_path(&info.manifest, home.as_deref())
    );
    if let Some(input) = &info.input {
        let _ = writeln!(md, "- 입력: {}", shown_path(input, home.as_deref()));
    }
    let _ = writeln!(
        md,
        "- split: {}, 마이크: {}",
        filter_name(&info.split),
        filter_name(&info.mic)
    );
    if info.split == SplitFilter::All {
        let _ = writeln!(md, "- 경고: {MIXED_SPLITS_WARNING}");
    }
    let _ = writeln!(md, "- 채점한 발화: {}", summary.items());
    let _ = writeln!(md, "- 건너뛴 출력 줄: {}", info.skipped);
    let _ = writeln!(md, "- 출력 없음: {}", key_list(&info.missing));
    if let Some(p) = &info.pipeline {
        render_pipeline(&mut md, p, home.as_deref());
    }
    let tone_applicable = match &info.language {
        Some(language) => {
            render_language(&mut md, language);
            language.formality != "none"
        }
        None => true,
    };
    if !tone_applicable {
        md.push_str(
            "- 말투 등급 유지율·말투 짝 없는 결과 문장·종결 어미 유지율은 이 팩의 말투 방식이 `none`이라 해당 없음입니다.\n",
        );
    } else if !info.tone_classifier {
        md.push_str("- 말투 등급·종결 어미 유지율은 말투 분류기를 붙이지 않아 재지 않았습니다.\n");
    }
    md.push_str(
        "- 답변·요약 실패 건수와 출력 검사 오탐은 사람이 확인해 셉니다. ‘답변·요약 확인 후보’를 확인하세요.\n",
    );
    for (&mic, mic_summary) in &summary.mics {
        render_mic_section(&mut md, mic, mic_summary);
    }
    md
}

/// 홈 폴더 아래 경로는 `~/…` 로 쓴다. `summary.md` 는 `eval/reports/` 에 커밋될 수 있는데 명령줄에 준 절대 경로에는
/// 사용자 이름이 들어 있다(logging.md 「경로」 규칙과 같은 까닭). 상대 경로와 홈 밖의 경로는 그대로다.
fn shown_path(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

fn render_pipeline(md: &mut String, p: &PipelineInfo, home: Option<&Path>) {
    let names = |map: &std::collections::BTreeMap<String, String>| {
        map.iter()
            .map(|(profile, name)| format!("{profile}={name}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let _ = writeln!(md, "- STT 체인(프로필별): {}", names(&p.stt));
    let chains = p
        .llm
        .iter()
        .map(|(profile, chain)| {
            let chain = if chain.is_empty() {
                "없음".to_owned()
            } else {
                format!("{} → raw", chain.join(" → "))
            };
            (profile.clone(), chain)
        })
        .collect();
    let _ = writeln!(md, "- LLM 체인(프로필별): {}", names(&chains));
    let _ = writeln!(
        md,
        "- VAD: {}, pause_ms {}, max_chunk_ms {}",
        p.vad.backend, p.vad.pause_ms, p.vad.max_chunk_ms
    );
    let _ = writeln!(md, "- 오디오 코덱: {}", p.audio_codec.describe());
    if let Some(relay) = &p.relay {
        let _ = writeln!(md, "- 통합 처리: 릴레이 `{relay}`(발화마다 `run.pipeline`)");
    }
    let g = &p.guard;
    let range = |r: &RatioRange| format!("{}..{}", r.min, r.max);
    let defaults = if *g == GuardInfo::from(&GuardSettings::default()) {
        "앱 내장값"
    } else {
        "명령줄로 바꿈"
    };
    let _ = writeln!(
        md,
        "- 출력 검사 기준({defaults}): 길이 비율 minimal {}, casual {}, polished {}, 사전 용어 손실 {} 초과면 실패",
        range(&g.minimal),
        range(&g.casual),
        range(&g.polished),
        g.max_term_loss
    );
    match &p.cache {
        Some(dir) => {
            let _ = writeln!(
                md,
                "- STT 캐시: {} (적중 {}개)",
                shown_path(dir, home),
                p.cache_hits
            );
        }
        None => md.push_str("- STT 캐시: 쓰지 않음\n"),
    }
    let _ = writeln!(md, "- STT 실패: {}", key_list(&p.stt_failures));
}

fn render_language(md: &mut String, l: &LanguageInfo) {
    let source = match l.source.as_str() {
        "file" => "파일, 가져오지 않음",
        "bundled" => "앱 내장",
        other => other,
    };
    let mixed = if l.mixed.is_empty() {
        "없음".to_owned()
    } else {
        l.mixed.join(", ")
    };
    let _ = writeln!(
        md,
        "- 언어 팩: {} rev {} ({source}, sha256 {}), 혼용 언어 {mixed}, 붙는 꼴 {}, 말투 {}",
        l.id, l.revision, l.sha256, l.suffixes, l.formality
    );
    let stt = l
        .stt_language
        .iter()
        .map(|(profile, language)| format!("{profile}={language}"))
        .collect::<Vec<_>>()
        .join(", ");
    let _ = writeln!(md, "- STT 언어(프로필별): {stt}");
}

fn render_mic_section(md: &mut String, mic: Mic, summary: &Summary) {
    let name = match mic {
        Mic::Builtin => "내장 마이크",
        Mic::Usb => "USB 마이크",
    };
    let _ = writeln!(md, "\n## {name} ({mic}, {})", mic_role(mic));
    // 목표는 기준 마이크에만 건다. 참고 마이크 표에 목표 칸을 두면 그 값으로 판단하게 된다.
    let with_target = mic == Mic::Builtin;
    if with_target {
        md.push_str("\n### 지표\n\n| 지표 | 값 | 발화 수 | 목표 |\n| --- | --- | --- | --- |\n");
    } else {
        md.push_str(
            "\n목표는 내장 마이크 결과로 판단합니다. 이 절은 참고입니다.\n\n\
             ### 지표\n\n| 지표 | 값 | 발화 수 |\n| --- | --- | --- |\n",
        );
    }
    for row in summary.metrics.rows() {
        let _ = write!(
            md,
            "| {} | {} | {} |",
            row.label,
            row.format_value(),
            row.items
        );
        if with_target {
            let _ = write!(md, " {} |", row.target);
        }
        md.push('\n');
    }

    md.push_str(
        "\n### 범주별\n\n\
         | 범주 | 발화 수 | STT CER | 최종 CER | 영어 용어 정확도 (최종) | 과잉 복원율 | 말투 등급 유지율 |\n\
         | --- | --- | --- | --- | --- | --- | --- |\n",
    );
    for (category, agg) in &summary.by_category {
        let _ = writeln!(md, "| {category} | {} |", category_cells(agg).join(" | "));
    }

    md.push_str(
        "\n### 최종 CER이 높은 발화\n\n| 발화 | 마이크 | 범주 | 최종 CER |\n| --- | --- | --- | --- |\n",
    );
    for w in &summary.worst_final_cer {
        let _ = writeln!(
            md,
            "| {} | {} | {} | {} |",
            w.id,
            w.mic,
            w.category,
            format_value(Some(w.final_cer), Unit::Rate)
        );
    }

    let _ = writeln!(
        md,
        "\n### 답변·요약 확인 후보\n\n최종 CER이 {:.0}%를 넘은 발화. 실제 답변·요약이었는지 사람이 확인합니다.\n",
        REVIEW_CER_THRESHOLD * 100.0
    );
    if summary.review_candidates.is_empty() {
        md.push_str("- 없음\n");
    }
    for key in &summary.review_candidates {
        let _ = writeln!(md, "- {key}");
    }
}

fn category_cells(agg: &Aggregate) -> Vec<String> {
    let only = |applicable: bool, value: Option<f64>| {
        if applicable {
            format_value(value, Unit::Rate)
        } else {
            NOT_APPLICABLE.to_owned()
        }
    };
    vec![
        agg.items.to_string(),
        format_value(agg.stt_cer.value.rate(), Unit::Rate),
        format_value(agg.final_cer.value.rate(), Unit::Rate),
        format_value(agg.term_accuracy.final_text.value.rate(), Unit::Rate),
        only(
            agg.applicable.over_restoration,
            agg.over_restoration.value.rate(),
        ),
        only(agg.applicable.tone, agg.tone_retention.value.rate()),
    ]
}

fn filter_name<T: Serialize>(filter: &T) -> String {
    serde_json::to_value(filter)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

pub(crate) fn key_list(keys: &[ItemKey]) -> String {
    if keys.is_empty() {
        return "없음".to_owned();
    }
    keys.iter()
        .map(ItemKey::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// 실행 폴더를 새로 만들고 `items.jsonl`·`summary.md` 를 쓴다. 폴더가 이미 있으면 덮어쓰지 않는다.
pub fn write_run(
    dir: &Path,
    info: &RunInfo,
    items: &[ItemResult],
    summary: &RunSummary,
) -> Result<(), EvalError> {
    write_run_with(dir, info, items, summary, &[])
}

/// [`write_run`] 에 실행 폴더의 다른 파일(`config.snapshot.yaml` 등, 폴더 안 이름과 내용)을 더해 쓴다. 쓰다 실패하면
/// 만든 실행 폴더를 지운다 — 반쯤 찬 폴더가 남으면 다음 실행이 같은 이름을 쓰지 못하고 `compare` 가 그것을 읽는다.
pub fn write_run_with(
    dir: &Path,
    info: &RunInfo,
    items: &[ItemResult],
    summary: &RunSummary,
    extra: &[(&str, &[u8])],
) -> Result<(), EvalError> {
    // 실행 폴더들의 상위 폴더(`--results-dir`)가 결과 폴더의 최상위다.
    let results_dir = dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    create_ignored_dir(results_dir)?;
    std::fs::create_dir(dir).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => EvalError::RunExists(dir.to_path_buf()),
        _ => EvalError::io(dir, e),
    })?;
    let written = write_run_files(dir, info, items, summary, extra);
    if written.is_err() {
        // 지우지 못해도 쓰기 오류를 알린다. 남은 폴더는 그 오류 문구의 경로로 찾을 수 있다.
        let _ = std::fs::remove_dir_all(dir);
    }
    written
}

fn write_run_files(
    dir: &Path,
    info: &RunInfo,
    items: &[ItemResult],
    summary: &RunSummary,
    extra: &[(&str, &[u8])],
) -> Result<(), EvalError> {
    let items_path = dir.join(ITEMS_FILE);
    let mut jsonl = Vec::new();
    for item in items {
        // ItemResult 는 맵 키가 문자열인 구조체뿐이라 직렬화가 실패하지 않는다.
        serde_json::to_writer(&mut jsonl, item).expect("ItemResult serializes");
        jsonl.push(b'\n');
    }
    write_file(&items_path, &jsonl)?;
    write_file(
        &dir.join(SUMMARY_FILE),
        render_summary_md(info, summary).as_bytes(),
    )?;
    for (name, contents) in extra {
        write_file(&dir.join(name), contents)?;
    }
    Ok(())
}

fn write_file(path: &Path, contents: &[u8]) -> Result<(), EvalError> {
    let mut file = std::fs::File::create(path).map_err(|e| EvalError::io(path, e))?;
    file.write_all(contents).map_err(|e| EvalError::io(path, e))
}

pub fn read_items_jsonl(path: &Path) -> Result<Vec<ItemResult>, EvalError> {
    let text = std::fs::read_to_string(path).map_err(|e| EvalError::io(path, e))?;
    parse_jsonl(&text)
}
