//! 오디오부터 돌린 발화의 실행 기록. `items.jsonl` 한 줄의 `run` 칸이다(evaluation.md 「채점 도구」 출력:
//! 조각별 시간, 제공자, 출력 검사 결과).
//!
//! 텍스트는 여기 넣지 않는다 — 단계별 텍스트는 `texts` 에 있고, 이 칸은 수치·이름·분류만 담는다.

use serde::{Deserialize, Serialize};
use talkloft_core::{ErrorKind, FallbackReason, GuardReport, TranscriptStatus};

use crate::playback::PlaybackMode;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemRun {
    pub mode: PlaybackMode,
    pub stt: SttRun,
    /// LLM 단계를 두지 않았으면(설정의 체인이 비었음) `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm: Option<LlmRun>,
    /// 통합 처리(`--pipeline`, D-74)로 돌린 발화면 어느 릴레이로 어떻게 끝났는가. 단계별이면 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pipeline: Option<PipelineItemRun>,
}

/// 통합 처리 발화 하나의 결과(앱 기록의 `stt_params_json.pipeline` 과 같은 값).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PipelineItemRun {
    /// 릴레이 ID.
    pub relay: String,
    /// `ok`(릴레이가 처리), `fallback_<분류>`(릴레이를 버리고 기기 단계별로 처음부터), `cancelled`.
    pub outcome: String,
    /// 릴레이가 조립해 돌려준 프롬프트의 판 ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_version_id: Option<String>,
    /// 기기가 같은 설정으로 조립한 프롬프트의 판 ID(앱 기록의 `prompt_version_id` 열과 같은 출처). 릴레이가 판 ID 를 돌려줬고
    /// 기기 정리 단계가 있을 때만이다. `prompt_version_id` 와 다르면 릴레이와 이 기기의 core 판이 어긋난 것이다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_prompt_version_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SttRun {
    /// STT 경로 이름(D-55: `local`, `remote>local`, `remote`) 또는 `--stt` 로 고른 제공자 이름. 조각마다 처리한 제공자는
    /// `chunks` 의 `provider` 다.
    pub provider: String,
    pub model: Option<String>,
    /// 전사를 실제로 처리한 장치(`gpu`·`cpu`). 캐시에서 꺼냈으면 처음 전사한 장치다.
    #[serde(default)]
    pub device: Option<String>,
    pub status: SttStatus,
    /// 캐시에서 꺼냈다. 그러면 조각별 `stt_ms` 는 처음 전사한 실행의 값이고 `stt_tail_ms` 는 없다.
    pub cached: bool,
    /// 녹음 길이(마지막 조각의 끝).
    pub audio_ms: u64,
    /// 오디오 끝(키를 뗀 순간)부터 남은 조각 전사가 끝나기까지.
    pub stt_tail_ms: Option<u64>,
    pub chunks: Vec<ChunkRun>,
    /// 실패한 STT 시도와 그 조각 번호(D-55: 원격이 실패해 이 기기 칸으로 넘어간 조각). 이 칸을 더하기 전의 기록에는 없다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed_attempts: Vec<SttAttemptRun>,
    /// STT 에 보내지 않은 약한 조각(D-67). 이 칸을 더하기 전의 기록에는 없다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weak_chunks: Vec<WeakChunkRun>,
}

/// STT 에 보내지 않은 약한 조각 하나(D-67, 트레이스 `stt_params_json.weak_chunks` 와 같은 칸).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WeakChunkRun {
    pub start_ms: u64,
    pub end_ms: u64,
    /// 가장 큰 30 ms RMS(dBFS). -60 미만이라 버렸다.
    pub peak_rms_dbfs: f32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkRun {
    pub start_ms: u64,
    pub end_ms: u64,
    pub stt_ms: u64,
    /// 이 조각을 처리한 STT 제공자(체인의 칸, D-55). 이 칸을 더하기 전의 기록에는 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
}

/// 실패한 STT 시도 하나(트레이스 `stt_params_json.failed_attempts` 와 같은 칸).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SttAttemptRun {
    /// 발화 안의 조각 번호(0부터).
    pub chunk: usize,
    pub provider: String,
    /// 오류 분류 이름(`timeout`·`unavailable` …).
    pub outcome: String,
    pub elapsed_ms: u64,
    /// 실패의 설명(HTTP 상태 등 메타데이터뿐).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LlmRun {
    pub outcome: LlmOutcome,
    pub provider: Option<String>,
    pub model: Option<String>,
    /// 체인에서 결과를 낸 칸의 순서(0부터). 0보다 크면 폴백이다.
    pub chain_index: Option<usize>,
    /// `raw` 의 이유(`fallback_*`) 또는 건너뛴 이유(`disabled`·`short_utterance`, core 의 `SkipReason`).
    pub reason: Option<String>,
    /// 체인 전체에 걸린 시간.
    pub elapsed_ms: Option<u64>,
    pub attempts: Vec<AttemptRun>,
    /// 검사까지 간 응답마다 하나.
    pub guard: Vec<GuardRun>,
    pub input_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttemptRun {
    pub provider: String,
    /// `ok`, 오류 분류 이름, `skipped_budget`.
    pub outcome: String,
    pub elapsed_ms: u64,
    /// 실패의 설명(core `ProviderError::detail`: 항목 이름·HTTP 상태·수치뿐). `invalid_output` 은 출력 검사에
    /// 걸린 것(`output check: …`, 그 응답의 보고서가 `guard` 에 있다)과 제공자가 검사 전에 낸 것(`empty response`·
    /// `truncated`·`refused`·`content filtered`·`abnormal stop`·`malformed response`·`response too large`, `guard` 에
    /// 없다)을 이 값으로 가른다. 이 칸을 더하기 전의 기록과 시간 초과에는 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// 응답 하나의 출력 검사 결과: core 의 `GuardReport`(수치와 항목 이름뿐)에 `provider` 를 더한 것. JSONL 에서는
/// 한 객체에 펼쳐 쓴다(`{"provider", "passed", "failure", …}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuardRun {
    pub provider: String,
    #[serde(flatten)]
    pub report: GuardReport,
}

/// STT 가 어떻게 끝났는가. JSONL 값은 `complete`·`cancelled`·`audio_error`, 그리고 실패면 core 의 폴백 사유
/// (`FallbackReason::as_skipped_reason`, `fallback_*`)와 같은 문자열이다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SttStatus {
    #[default]
    Complete,
    Cancelled,
    /// 전사는 끝났지만 녹음 중 오디오 오류가 있었다.
    AudioError,
    FallbackNoProvider,
    FallbackBudget,
    FallbackTimeout,
    FallbackUnavailable,
    FallbackAuth,
    FallbackInvalidOutput,
}

impl SttStatus {
    pub fn new(status: &TranscriptStatus, audio_error: bool) -> Self {
        match status {
            TranscriptStatus::Complete if audio_error => Self::AudioError,
            TranscriptStatus::Complete => Self::Complete,
            TranscriptStatus::Cancelled => Self::Cancelled,
            TranscriptStatus::Failed(reason) => Self::from_fallback(*reason),
        }
    }

    fn from_fallback(reason: FallbackReason) -> Self {
        match reason {
            FallbackReason::NoProviders => Self::FallbackNoProvider,
            FallbackReason::BudgetExhausted => Self::FallbackBudget,
            FallbackReason::Failed(ErrorKind::Timeout) => Self::FallbackTimeout,
            FallbackReason::Failed(ErrorKind::Unavailable) => Self::FallbackUnavailable,
            FallbackReason::Failed(ErrorKind::Auth) => Self::FallbackAuth,
            FallbackReason::Failed(ErrorKind::InvalidOutput) => Self::FallbackInvalidOutput,
            // core 도 이 사유를 `cancelled` 로 적는다.
            FallbackReason::Failed(ErrorKind::Cancelled) => Self::Cancelled,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Cancelled => "cancelled",
            Self::AudioError => "audio_error",
            Self::FallbackNoProvider => "fallback_no_provider",
            Self::FallbackBudget => "fallback_budget",
            Self::FallbackTimeout => "fallback_timeout",
            Self::FallbackUnavailable => "fallback_unavailable",
            Self::FallbackAuth => "fallback_auth",
            Self::FallbackInvalidOutput => "fallback_invalid_output",
        }
    }
}

impl std::fmt::Display for SttStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// LLM 단계가 어떻게 끝났는가.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmOutcome {
    /// 제공자가 결과를 냈다.
    Provider,
    /// 모두 실패해 치환 결과를 그대로 썼다.
    Raw,
    /// 꺼진 프로필·짧은 발화 등 정책으로 건너뛰었다.
    Skipped,
    /// STT 실패·무음이라 부르지 않았다.
    #[default]
    NotRun,
    Cancelled,
}

impl LlmRun {
    /// 검사에 걸린 응답이 하나라도 있었는가. 검사까지 간 응답이 없으면 `None`.
    pub fn guard_flagged(&self) -> Option<bool> {
        if self.guard.is_empty() {
            return None;
        }
        Some(self.guard.iter().any(|g| !g.report.passed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json_str<T: Serialize>(value: &T) -> String {
        serde_json::to_value(value)
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn stt_status_writes_the_core_fallback_reason() {
        let kinds = [
            ErrorKind::Timeout,
            ErrorKind::Unavailable,
            ErrorKind::Auth,
            ErrorKind::InvalidOutput,
            ErrorKind::Cancelled,
        ];
        let reasons = [FallbackReason::NoProviders, FallbackReason::BudgetExhausted]
            .into_iter()
            .chain(kinds.into_iter().map(FallbackReason::Failed));
        for reason in reasons {
            let status = SttStatus::new(&TranscriptStatus::Failed(reason), false);
            assert_eq!(json_str(&status), reason.as_skipped_reason(), "{reason:?}");
            assert_eq!(status.as_str(), reason.as_skipped_reason(), "{reason:?}");
            let back: SttStatus =
                serde_json::from_value(reason.as_skipped_reason().into()).unwrap();
            assert_eq!(back, status);
        }
        for (status, text) in [
            (
                SttStatus::new(&TranscriptStatus::Complete, false),
                "complete",
            ),
            (
                SttStatus::new(&TranscriptStatus::Complete, true),
                "audio_error",
            ),
            (
                SttStatus::new(&TranscriptStatus::Cancelled, false),
                "cancelled",
            ),
        ] {
            assert_eq!(
                (json_str(&status), status.as_str()),
                (text.to_owned(), text)
            );
        }
    }

    #[test]
    fn mode_and_llm_outcome_keep_their_jsonl_strings() {
        for mode in [PlaybackMode::Fast, PlaybackMode::Realtime] {
            assert_eq!(json_str(&mode), mode.as_str());
        }
        for (outcome, text) in [
            (LlmOutcome::Provider, "provider"),
            (LlmOutcome::Raw, "raw"),
            (LlmOutcome::Skipped, "skipped"),
            (LlmOutcome::NotRun, "not_run"),
            (LlmOutcome::Cancelled, "cancelled"),
        ] {
            assert_eq!(json_str(&outcome), text);
        }
    }
}
