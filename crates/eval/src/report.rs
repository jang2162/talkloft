//! 실행 결과 파일 (evaluation.md 「채점 도구」 출력): `items.jsonl`, `summary.md`.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::EvalError;
use crate::manifest::{Mic, MicFilter, SplitFilter};
use crate::outputs::parse_jsonl;
use crate::score::{ItemKey, ItemResult, REVIEW_CER_THRESHOLD};
use crate::summary::{Aggregate, RunSummary, Summary, Unit, format_value, mic_role};

pub const ITEMS_FILE: &str = "items.jsonl";
pub const SUMMARY_FILE: &str = "summary.md";

/// 실행 하나의 조건. `summary.md` 머리에 쓴다.
#[derive(Debug, Clone, Serialize)]
pub struct RunInfo {
    pub run_id: String,
    /// `score`(단계별 출력 채점). STT 를 돌리는 모드는 엔진 연결 뒤 더한다.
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
}

/// `summary.md` 를 만든다.
///
/// ID·범주·수치만 싣고 발화 내용은 싣지 않는다. 결정에 쓴 실행의 `summary.md` 는 `eval/reports/` 에
/// 커밋되고(evaluation.md 「저장 위치」), 내용은 같은 폴더의 `items.jsonl` 에 이미 있다.
pub fn render_summary_md(info: &RunInfo, summary: &RunSummary) -> String {
    let mut md = String::new();
    let _ = writeln!(md, "# 평가 결과 {}\n", info.run_id);
    let _ = writeln!(md, "- 모드: {}", info.mode);
    let _ = writeln!(md, "- 매니페스트: {}", info.manifest.display());
    if let Some(input) = &info.input {
        let _ = writeln!(md, "- 입력: {}", input.display());
    }
    let _ = writeln!(
        md,
        "- split: {}, 마이크: {}",
        filter_name(&info.split),
        filter_name(&info.mic)
    );
    let _ = writeln!(md, "- 채점한 발화: {}", summary.items());
    let _ = writeln!(md, "- 건너뛴 출력 줄: {}", info.skipped);
    let _ = writeln!(md, "- 출력 없음: {}", key_list(&info.missing));
    if !info.tone_classifier {
        md.push_str("- 말투 등급·종결 어미 유지율은 말투 분류기를 붙이지 않아 재지 않았다.\n");
    }
    md.push_str(
        "- 답변·요약 실패 건수와 출력 검사 오탐은 사람이 확인해 센다. 「답변·요약 확인 후보」를 본다.\n",
    );
    for (&mic, mic_summary) in &summary.mics {
        render_mic_section(&mut md, mic, mic_summary);
    }
    md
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
            "\n목표는 내장 마이크 결과로 판단한다. 이 절은 참고다.\n\n\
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
        "\n### 답변·요약 확인 후보\n\n최종 CER이 {:.0}%를 넘은 발화. 실제 답변·요약이었는지 사람이 확인한다.\n",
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
    vec![
        agg.items.to_string(),
        format_value(agg.stt_cer.value.rate(), Unit::Rate),
        format_value(agg.final_cer.value.rate(), Unit::Rate),
        format_value(agg.term_accuracy.final_text.value.rate(), Unit::Rate),
        format_value(agg.over_restoration.value.rate(), Unit::Rate),
        format_value(agg.tone_retention.value.rate(), Unit::Rate),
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
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(|e| EvalError::io(parent, e))?;
    }
    std::fs::create_dir(dir).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => EvalError::RunExists(dir.to_path_buf()),
        _ => EvalError::io(dir, e),
    })?;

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
    )
}

fn write_file(path: &Path, contents: &[u8]) -> Result<(), EvalError> {
    let mut file = std::fs::File::create(path).map_err(|e| EvalError::io(path, e))?;
    file.write_all(contents).map_err(|e| EvalError::io(path, e))
}

pub fn read_items_jsonl(path: &Path) -> Result<Vec<ItemResult>, EvalError> {
    let text = std::fs::read_to_string(path).map_err(|e| EvalError::io(path, e))?;
    parse_jsonl(&text)
}
