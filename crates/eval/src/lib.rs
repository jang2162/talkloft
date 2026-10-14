//! 평가 지표와 실행기 (evaluation.md, D-14).
//!
//! 진입점:
//!
//! - [`Manifest::load`]: `eval/manifest.yaml` 읽기.
//! - [`read_stage_outputs`] → [`score_outputs`]: 단계별 출력(JSONL)을 정답과 맞대어 채점한다.
//! - [`Summary::from_items`] → [`write_run`]: `items.jsonl`·`summary.md` 쓰기.
//! - [`read_items_jsonl`] → [`compare`]: 두 실행 비교.
//!
//! 지표 함수([`char_errors`] 등)는 텍스트만 받는 순수 함수다. 말투 등급 분류는 core 가 갖고,
//! 여기서는 [`ToneClassifier`] 로 받는다.

mod compare;
mod error;
mod manifest;
mod metrics;
mod outputs;
mod report;
mod score;
mod sensitive_serde;
mod summary;
mod tone;
mod yaml;

pub use compare::{ChangedItem, Comparison, MetricDelta, compare};
pub use error::EvalError;
pub use manifest::{
    AudioFiles, MANIFEST_VERSION, Manifest, ManifestError, ManifestItem, Mic, MicFilter, Split,
    SplitFilter,
};
pub use metrics::{
    CharErrors, Ratio, char_errors, ending_retention, normalize_for_cer, over_restoration,
    percentile, term_accuracy, tone_retention,
};
pub use outputs::{StageOutputs, StageTexts, parse_stage_outputs, read_stage_outputs};
pub use report::{
    ITEMS_FILE, RunInfo, SUMMARY_FILE, read_items_jsonl, render_summary_md, write_run,
};
pub use score::{
    ItemKey, ItemMetrics, ItemResult, REVIEW_CER_THRESHOLD, Scoring, StageRatios, score_item,
    score_outputs,
};
pub use summary::{
    Aggregate, Latency, Measured, MetricRow, RunSummary, StageMeasured, Summary, Unit, WORST_ITEMS,
    WorstItem,
};
pub use tone::{CoreToneClassifier, SentenceTone, ToneClassifier, ToneComparison, ToneLevel};
