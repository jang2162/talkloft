//! 오디오부터 돌린 발화의 실행 기록. `items.jsonl` 한 줄의 `run` 칸이다(evaluation.md 「채점 도구」 출력:
//! 조각별 시간, 제공자, 출력 검사 결과).
//!
//! 텍스트는 여기 넣지 않는다 — 단계별 텍스트는 `texts` 에 있고, 이 칸은 수치·이름·분류만 담는다.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ItemRun {
    /// `fast` 또는 `realtime`.
    pub mode: String,
    pub stt: SttRun,
    /// LLM 단계를 두지 않았으면(설정의 체인이 비었음) `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm: Option<LlmRun>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SttRun {
    /// 설정의 STT 제공자 이름.
    pub provider: String,
    pub model: Option<String>,
    /// 전사를 실제로 처리한 장치(`gpu`·`cpu`). 캐시에서 꺼냈으면 처음 전사한 장치다.
    #[serde(default)]
    pub device: Option<String>,
    /// `complete`, `cancelled`, 또는 실패 사유(`fallback_*`).
    pub status: String,
    /// 캐시에서 꺼냈다. 그러면 조각별 `stt_ms` 는 처음 전사한 실행의 값이고 `stt_tail_ms` 는 없다.
    pub cached: bool,
    /// 녹음 길이(마지막 조각의 끝).
    pub audio_ms: u64,
    /// 오디오 끝(키를 뗀 순간)부터 남은 조각 전사가 끝나기까지.
    pub stt_tail_ms: Option<u64>,
    pub chunks: Vec<ChunkRun>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkRun {
    pub start_ms: u64,
    pub end_ms: u64,
    pub stt_ms: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LlmRun {
    /// `provider`(제공자가 결과를 냄), `raw`(모두 실패해 치환 결과를 그대로 씀), `skipped`(짧은 발화 등
    /// 정책으로 건너뜀), `not_run`(STT 실패·무음이라 부르지 않음), `cancelled`.
    pub outcome: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    /// 체인에서 결과를 낸 칸의 순서(0부터). 0보다 크면 폴백이다.
    pub chain_index: Option<usize>,
    /// `raw` 의 이유(`fallback_*`) 또는 건너뛴 이유(`short_utterance`).
    pub reason: Option<String>,
    /// 체인 전체에 걸린 시간.
    pub elapsed_ms: Option<u64>,
    pub attempts: Vec<AttemptRun>,
    /// 검사까지 간 응답마다 하나. core 의 `GuardReport`(수치와 항목 이름뿐)에 `provider` 를 더한 것이다.
    pub guard: Vec<serde_json::Value>,
    pub input_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttemptRun {
    pub provider: String,
    /// `ok`, 오류 분류 이름, `skipped_budget`.
    pub outcome: String,
    pub elapsed_ms: u64,
}

impl LlmRun {
    /// 검사에 걸린 응답이 하나라도 있었는가. 검사까지 간 응답이 없으면 `None`.
    pub fn guard_flagged(&self) -> Option<bool> {
        if self.guard.is_empty() {
            return None;
        }
        Some(
            self.guard
                .iter()
                .any(|g| g.get("passed").and_then(serde_json::Value::as_bool) == Some(false)),
        )
    }
}
