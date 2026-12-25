//! 통합 처리 trait (D-74, relay.md 「core 의 계약」).
//!
//! STT·LLM trait 처럼 운반만 맡는다. 조각 나누기는 기기([`crate::AudioSource`])가 하고, 실패하면 그 발화를 단계별 체인으로
//! 처음부터 하는 폴백은 [`crate::RecordingSession`] 이 한다. 구현(`RelayPipeline`)은 `talkloft-llm` 에 있다.

use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use tokio::time::Instant;

use crate::audio::AudioChunk;
use crate::cancel::CancelToken;
use crate::chain::FallbackReason;
use crate::provider::{ErrorKind, LimitHit, ProviderError};
use crate::sensitive::Sensitive;

/// 발화 하나를 한 번에 처리하는 곳(모델 릴레이).
#[async_trait]
pub trait PipelineProvider: Send + Sync {
    /// 설정의 릴레이 ID(`pipeline.relays` 의 키). 로그·트레이스에 남는다.
    fn id(&self) -> &str;

    /// 세션을 연다. 시간 제한은 부르는 쪽([`crate::RecordingSession`])이 건다 — `cancel` 이 켜지면 요청을 끊는다.
    async fn open(
        &self,
        start: PipelineStart,
        cancel: CancelToken,
    ) -> Result<Box<dyn PipelineSession>, ProviderError>;
}

/// 열린 세션 하나. 조각은 녹음 순서대로 하나씩 보낸다(앞 조각이 답하기 전에 다음 조각을 보내지 않는다).
#[async_trait]
pub trait PipelineSession: Send {
    /// 조각 하나를 보낸다. 약한 조각(D-67)은 부르는 쪽이 거른다. 순번은 구현이 센다. 답은 전사를 기다리지 않는다.
    async fn chunk(
        &mut self,
        chunk: &AudioChunk,
        cancel: CancelToken,
    ) -> Result<ChunkAck, ProviderError>;

    /// 키를 `released_at` 에 뗐다. 남은 조각 전사와 정리를 마친 결과 하나.
    async fn finish(
        &mut self,
        released_at: Instant,
        cancel: CancelToken,
    ) -> Result<PipelineOutcome, ProviderError>;

    /// 세션을 버린다(최선 노력). 기다리지 않는다 — 구현은 요청을 띄워 두고 곧바로 돌아온다.
    fn cancel(&mut self);

    /// 세션을 연 답의 `warming`(정리 체인 맨 앞이 준비 운전 중, D-54·D-60). core 는 열자마자 한 번 읽어 첫 조각의 답을
    /// 기다리지 않고 「모델을 올리는 중」을 켠다. 그 뒤로는 조각의 답([`ChunkAck::warming`])을 따른다.
    fn warming(&self) -> bool {
        false
    }
}

/// 세션을 열 때 싣는 것.
#[derive(Clone, Debug)]
pub struct PipelineStart {
    /// 그 발화의 해석된 설정 묶음(host 가 만든다, D-74 「설정 묶음」). 사전·말투·지시문·선택 텍스트가 들어 있다.
    pub bundle: PipelineBundle,
    pub profile_id: Option<String>,
    pub app_id: Option<String>,
    /// STT 언어. `None` 이면 자동 감지.
    pub language: Option<String>,
    /// 녹음을 시작한 시각(유닉스 시각 밀리초). core 는 OS 시계를 읽지 않으므로 부르는 쪽이 넣는다.
    pub started_at_ms: u64,
}

/// 설정 묶음: `talkloft-config` 의 타입을 JSON 으로 옮긴 값과 그 스키마 판.
#[derive(Clone)]
pub struct PipelineBundle {
    pub schema: u32,
    pub value: Sensitive<serde_json::Value>,
}

// 사용자가 쓴 말이 들어 있어 판만 낸다.
impl fmt::Debug for PipelineBundle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PipelineBundle")
            .field("schema", &self.schema)
            .finish_non_exhaustive()
    }
}

/// 조각 하나를 받았다는 답. 내용은 없다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChunkAck {
    /// 지금까지 전사를 마친 조각 수.
    pub transcribed: u32,
    /// 정리 체인 맨 앞이 준비 운전 중이다(D-54·D-60). 알약·녹음 화면이 「모델을 올리는 중」을 보인다.
    pub warming: bool,
}

/// 통합 처리 결과(릴레이가 돌려준 것). 기기는 이것으로 기록을 쓴다.
#[derive(Clone, Debug)]
pub struct PipelineOutcome {
    pub raw_text: Sensitive<String>,
    pub replaced_text: Sensitive<String>,
    pub final_text: Sensitive<String>,
    pub status: PipelineStatus,
    pub trace: PipelineTrace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PipelineStatus {
    /// 정리했거나 정책으로 건너뛰었다(`trace.llm_skipped_reason`).
    Ok,
    /// 받아쓴 것이 없다(무음).
    Empty,
    /// LLM 체인이 모두 실패해 `raw` 로 끝났다(규칙 10). 정상 결과다 — 폴백하지 않는다.
    Fallback(FallbackReason),
}

/// 릴레이가 처리한 과정.
#[derive(Clone, Debug, Default)]
pub struct PipelineTrace {
    /// 올린 조각마다 하나, 올린 순서. 약한 조각은 올리지 않으므로 없다. 수가 올린 조각 수와 다르면 core 는 그 결과를
    /// 믿지 않는다(`InvalidOutput` 으로 폴백).
    pub chunks: Vec<PipelineChunk>,
    /// 실패한 STT 시도와 그 조각 순번(`chunk`).
    pub stt_failed_attempts: Vec<PipelineAttempt>,
    /// LLM 체인의 칸마다 하나.
    pub llm_attempts: Vec<PipelineAttempt>,
    pub llm_provider: Option<String>,
    pub llm_model: Option<String>,
    pub llm_ms: Option<u64>,
    pub llm_input_tokens: Option<u32>,
    pub llm_output_tokens: Option<u32>,
    pub llm_skipped_reason: Option<String>,
    pub prompt_version_id: Option<String>,
}

/// 릴레이 안 업스트림 한 칸의 시도. 릴레이에만 있는 결과(`skipped_down`)가 있어 [`crate::Attempt`] 가 아니라 이름으로 둔다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PipelineAttempt {
    /// STT 시도면 조각 순번(올린 조각 기준, 0부터), LLM 시도면 `None`.
    pub chunk: Option<usize>,
    pub provider: String,
    /// `ok`, 오류 분류 이름, `skipped_budget`, `skipped_down`.
    pub outcome: String,
    pub elapsed_ms: u64,
}

/// 조각 하나의 STT 결과.
#[derive(Clone, Debug)]
pub struct PipelineChunk {
    /// 결과를 낸 업스트림 ID.
    pub upstream: String,
    pub model: String,
    pub stt_ms: u64,
    pub vocabulary_sent: usize,
    pub text: Sensitive<String>,
}

/// 통합 처리 시간 제한(기기 쪽, `pipeline.relays.<id>.timeout_ms`·`finish_timeout_ms`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PipelineTimeouts {
    /// 세션 열기와 조각 하나.
    pub request: Duration,
    /// `finish`. 남은 조각 전사 + 정리(발화 예산) + 준비 운전 기다림(D-60)을 자른다.
    pub finish: Duration,
}

impl Default for PipelineTimeouts {
    /// 10초·30초(D-74 「와이어 프로토콜」).
    fn default() -> Self {
        Self {
            request: Duration::from_secs(10),
            finish: Duration::from_secs(30),
        }
    }
}

/// 통합 처리로 녹음을 시작할 때 넘기는 것([`crate::RecordingSession::start_integrated`]).
pub struct IntegratedPipeline {
    pub provider: std::sync::Arc<dyn PipelineProvider>,
    pub start: PipelineStart,
    pub timeouts: PipelineTimeouts,
}

/// 이 발화의 통합 처리가 어떻게 끝났는가(트레이스 `stt_params_json.pipeline`).
#[derive(Clone, Debug)]
pub struct PipelineRun {
    /// 릴레이 ID.
    pub relay: String,
    pub result: PipelineResult,
    /// 폴백한 까닭이 릴레이 계정의 한도면 그 한도. 기록에는 남기지 않는다(`outcome_name` 은 `fallback_unavailable`).
    pub limit: Option<LimitHit>,
}

#[derive(Clone, Debug)]
pub enum PipelineResult {
    /// 릴레이가 처리했다. 결과는 이 값이다 — 기기는 STT·치환·정리를 다시 하지 않는다.
    Integrated(Box<PipelineOutcome>),
    /// 릴레이 세션을 버리고 단계별 체인으로 처음부터 했다. 그 까닭(세션 열기·조각·`finish` 가운데 처음 실패한 것의 분류).
    Fallback(ErrorKind),
    /// 세션을 연 뒤 사람이 그 발화의 선택 텍스트 맥락을 뺐다(데스크톱 녹음 중 `Backspace`, D-20). 묶음에 이미 실린 맥락은
    /// 되돌릴 수 없어 릴레이 세션을 버리고 단계별로 처음부터 했다([`crate::RecordingSession::abandon_integrated`]).
    ContextRemoved,
    /// 취소 단축키. 폴백하지 않는다.
    Cancelled,
}

impl PipelineRun {
    /// `stt_params_json.pipeline.outcome` 값: `ok`, `fallback_<분류>`, `fallback_context_removed`, `cancelled`.
    pub fn outcome_name(&self) -> String {
        match &self.result {
            PipelineResult::Integrated(_) => "ok".to_owned(),
            PipelineResult::Fallback(kind) => format!("fallback_{}", kind.as_str()),
            PipelineResult::ContextRemoved => "fallback_context_removed".to_owned(),
            PipelineResult::Cancelled => "cancelled".to_owned(),
        }
    }

    pub fn integrated(&self) -> Option<&PipelineOutcome> {
        match &self.result {
            PipelineResult::Integrated(outcome) => Some(outcome),
            _ => None,
        }
    }
}

/// `fut` 를 `limit` 안에, 취소되지 않은 동안 기다린다. 시간을 넘기거나 취소되면 `child` 를 켜서 구현의 요청을 끊는다.
pub(crate) async fn bounded<T>(
    limit: Duration,
    cancel: &CancelToken,
    child: &CancelToken,
    fut: impl std::future::Future<Output = Result<T, ProviderError>>,
) -> Result<T, ProviderError> {
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(ProviderError::Cancelled),
        r = tokio::time::timeout(limit, fut) => r.unwrap_or(Err(ProviderError::Timeout)),
    };
    if result.is_err() {
        child.cancel();
    }
    result
}
