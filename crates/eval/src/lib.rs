//! 평가 지표와 실행기 (evaluation.md, D-14).
//!
//! 진입점:
//!
//! - [`Manifest::load`]: 매니페스트 읽기(기본 자리 `eval/manifest.yaml` 은 저장소 밖 개인 파일, 예시는 `eval/manifest.example.yaml` — D-83).
//! - [`read_stage_outputs`] → [`score_outputs`]: 단계별 출력(JSONL)을 정답과 맞대어 채점한다.
//! - [`Summary::from_items`] → [`write_run`]: `items.jsonl`·`summary.md` 쓰기.
//! - [`read_items_jsonl`] → [`compare`]: 두 실행 비교.
//! - [`plan_durations`] → [`set_durations`]: 녹음 길이를 매니페스트 `duration_ms` 에 채운다.
//! - [`read_wav`] → ([`AudioCodec::apply`]) → [`run_pipeline`]: 오디오부터 STT·사전 치환·LLM 정리까지 앱과 같은 core 경로로 돌린다.
//!   제공자는 [`PipelineEnv`] 로, 조각 나누기는 [`Segmenter`] 로 받는다. STT 결과는 [`SttCache`] 에 둔다.
//!
//! 지표 함수([`char_errors`] 등)는 텍스트만 받는 순수 함수다. 말투 등급 분류는 core 가 갖고,
//! 여기서는 [`ToneClassifier`] 로 받는다.

mod audio;
mod cache;
mod codec;
mod compare;
mod durations;
mod error;
mod ignore;
mod manifest;
mod metrics;
mod outputs;
mod pipeline;
mod playback;
mod record;
mod report;
mod score;
mod scorer;
mod sensitive_serde;
mod summary;
mod tone;
mod yaml;

pub use audio::{EvalAudio, SAMPLE_RATE, read_wav};
pub use cache::{CachedTranscript, SttCache, SttCacheKey, SttModelKey, VadKey};
pub use codec::AudioCodec;
pub use compare::{ChangedItem, Comparison, MetricDelta, compare};
pub use durations::{DurationChange, DurationPlan, plan_durations, set_durations};
pub use error::EvalError;
pub use ignore::GITIGNORE_FILE;
pub use manifest::{
    AudioFiles, MANIFEST_VERSION, Manifest, ManifestError, ManifestItem, Mic, MicFilter, Split,
    SplitFilter,
};
pub use metrics::{
    CharErrors, Ratio, WordErrors, char_errors, ending_retention, normalize_for_cer,
    normalize_for_wer, over_restoration, percentile, term_accuracy, tone_retention, word_errors,
};
pub use outputs::{StageOutputs, StageTexts, parse_stage_outputs, read_stage_outputs};
pub use pipeline::{
    LlmStage, PipelineEnv, PipelineInput, PipelineOptions, PipelineRun, ProfilePlan, Progress,
    run_pipeline,
};
pub use playback::{FEED_MS, PlaybackMode, PlaybackSource, Segmenter};
pub use record::{
    AttemptRun, ChunkRun, GuardRun, ItemRun, LlmOutcome, LlmRun, PipelineItemRun, SttAttemptRun,
    SttRun, SttStatus, WeakChunkRun,
};
pub use report::{
    GuardInfo, ITEMS_FILE, LanguageInfo, MIXED_SPLITS_WARNING, PipelineInfo, RunInfo, SUMMARY_FILE,
    read_items_jsonl, render_summary_md, write_run, write_run_with,
};
pub use score::{
    ItemKey, ItemMetrics, ItemResult, REVIEW_CER_THRESHOLD, Scoring, StageRatios, score_item,
    score_outputs, score_outputs_in,
};
pub use scorer::EvalScorer;
pub use summary::{
    Aggregate, Applicable, Latency, Measured, MetricRow, NOT_APPLICABLE, RunSummary, StageMeasured,
    Summary, Unit, WORST_ITEMS, WorstItem,
};
pub use tone::{
    CoreToneClassifier, LevelRetention, SentencePair, SentencePairing, SentenceTone,
    ToneClassifier, ToneComparison, ToneLevel, align_sentences, pair_sentences,
};
