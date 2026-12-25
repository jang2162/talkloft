//! 트레이스: 받아쓰기 한 번의 전 과정 (playground.md 「트레이스: 무엇을 남기나」).
//!
//! 녹음 결과([`SessionOutput`])에 사전 치환과 (있으면) LLM 정리를 더해 [`Trace`] 를 만들고,
//! 붙여넣기 결과가 정해지면 [`TraceRecorder::record`] 로 `utterance` 행 하나를 쓴다.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use talkloft_store::{
    DeviceId, NewPromptVersion, NewUtterance, OutputMode, SensitiveText, Store, UtteranceFields,
    UtteranceId, UtteranceMode, UtteranceStatus,
};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::audio::AudioError;
use crate::cancel::CancelToken;
use crate::chain::{Attempt, AttemptOutcome, LlmChain, LlmOutput};
use crate::cleaner::{AssembledPrompt, Checked, Cleaner, GuardReport};
use crate::pipeline::{PipelineAttempt, PipelineOutcome, PipelineRun, PipelineStatus};
use crate::provider::LimitHit;
use crate::replace::{Replaced, Replacer};
use crate::selection::SelectionRecord;
use crate::sensitive::Sensitive;
use crate::session::SessionOutput;
use crate::tone::{self, ToneComparison};
use crate::transcriber::TranscriptStatus;

/// 녹음을 시작한 쪽이 아는 값. core 는 OS 를 모르므로 앱이 넣어 준다.
#[derive(Clone, Debug, Default)]
pub struct TraceContext {
    /// macOS 번들 ID 또는 Windows 실행 파일 이름.
    pub app_id: Option<String>,
    pub profile_id: Option<String>,
    pub mode: Option<UtteranceMode>,
}

/// 발화 하나의 처리 기록. 입력할 텍스트도 여기서 나온다([`Trace::outcome`]).
#[derive(Debug)]
pub struct Trace {
    pub context: TraceContext,
    pub session: SessionOutput,
    /// 처리를 이어 갈 전사가 있을 때만 있다([`SessionOutput::has_transcript`]).
    pub replaced: Option<Replaced>,
    pub llm: Option<LlmTrace>,
    /// LLM 입력(치환 후)과 결과의 말투 비교. LLM 이 결과를 냈을 때만 있다.
    pub tone: Option<ToneComparison>,
    /// LLM 을 정책으로 건너뛴 이유(`short_utterance` 등). 체인이 `raw` 로 끝난 이유는 `llm` 에 있다.
    pub llm_skipped_reason: Option<String>,
    /// 키를 뗀 뒤 입력까지(미리보기면 패널이 뜰 때까지). 붙여넣기를 마친 쪽이 채운다.
    pub latency_ms: Option<u64>,
    /// 이번 발화가 간 입력 방식(`utterance.output_mode`, [`crate::preview::output_mode`]). 입력할 것이 있을 때만 정한다.
    pub output_mode: Option<OutputMode>,
    /// 미리보기를 띄웠으면 그 결과.
    pub preview: Option<PreviewRecord>,
    /// 결과가 나와 보이거나 입력할 차례를 기다리다 취소됐다. 취소여도 결과를 `final_text` 에 남긴다.
    pub kept_when_cancelled: bool,
    /// 맥락 방식으로 쓴 선택 텍스트의 기록 열(D-20). 맥락이 없으면 `None`.
    pub selection: Option<SelectionRecord>,
    /// 최근 오디오 보관(D-17)이 이 녹음을 남긴 자리(데이터 폴더 기준 상대 경로). 보관하지 않았으면 `None`.
    pub audio_path: Option<String>,
    /// 통합 처리 발화(D-74)에서 기기가 같은 설정 묶음으로 조립한 프롬프트([`Trace::set_integrated_prompt`]).
    integrated_prompt: Option<Arc<AssembledPrompt>>,
}

/// 미리보기 패널을 닫은 결과(storage.md `preview_ms`·`preview_edit_count`). 내용은 없다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewRecord {
    /// 패널을 연 뒤 입력·취소까지(편집 시간). 지연(`latency_ms`)에는 넣지 않는다.
    pub preview_ms: u64,
    /// 바꾼 조각 수.
    pub edit_count: u32,
    /// `Esc` 로 취소했다. 결과는 `final_text` 에 남는다(D-52).
    pub cancelled: bool,
}

#[derive(Debug)]
pub struct LlmTrace {
    /// 제공자가 결과를 냈으면 `result.text` 는 출력 검사를 통과해 정리된 텍스트다. 원본은 `raw_output`.
    pub output: LlmOutput,
    pub attempts: Vec<Attempt>,
    /// 요청을 보낸 칸마다 그 제공자가 실은 매개변수. `llm_params_json` 이 이 목록이다.
    pub params: Vec<SentParams>,
    pub elapsed_ms: u64,
    /// 이 요청의 system 프롬프트. 기록할 때 `prompt_version` 에 먼저 저장하고 발화는 그 ID만 가리킨다.
    pub prompt: Arc<AssembledPrompt>,
    /// 출력 검사 전 원본 응답. 결과를 낸 제공자의 것, 없으면 마지막으로 검사에 걸린 것.
    pub raw_output: Option<Sensitive<String>>,
    /// 검사까지 간 응답마다 하나(빈 응답은 체인이 먼저 거른다). `guard_json` 이 이 목록이다.
    pub guard: Vec<GuardRecord>,
}

/// 제공자 하나가 실제로 보낸 매개변수([`LlmProvider::request_params`](crate::LlmProvider::request_params)).
/// 제공자마다 보내는 것이 다르다(D-12 보완: `temperature` 를 거부하는 모델에는 보내지 않는다).
#[derive(Clone, Debug, PartialEq)]
pub struct SentParams {
    pub provider: String,
    pub params: Value,
}

/// 응답 하나의 출력 검사 결과. 내용은 없다.
#[derive(Clone, Debug, PartialEq)]
pub struct GuardRecord {
    pub provider: String,
    pub report: GuardReport,
}

/// 이 발화로 무엇을 할지.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome<'a> {
    /// 이 텍스트를 입력한다.
    Insert(&'a Sensitive<String>),
    /// 취소. 아무것도 입력하지 않는다.
    Cancelled,
    /// STT·오디오 실패. 오류만 알리고 입력하지 않는다(providers.md 「체인과 폴백」).
    Failed,
    /// 받아쓴 것이 없다(무음).
    Empty,
}

impl Trace {
    /// 녹음 결과에 사전 치환을 적용한다. 이어 갈 전사가 없으면(STT 실패, 조각 전에 끊긴 오디오) 치환하지 않는다.
    pub fn from_session(
        session: SessionOutput,
        replacer: &Replacer,
        context: TraceContext,
    ) -> Self {
        let replaced = session
            .has_transcript()
            .then(|| replacer.apply(&session.transcript.text));
        if let Some(r) = &replaced {
            tracing::debug!(utterance = %session.id, hits = r.hits.len(), "dictionary applied");
        }
        // 통합 처리(D-74): 치환은 결정적 단계라 기기가 같은 사전으로 다시 해도 릴레이와 같아야 한다. 다르면 릴레이와 앱의
        // core 판이 어긋난 신호다 — 경고만 남기고(내용 없이) 기기의 치환 기록(`dictionary_hits_json`)을 쓴다.
        if let (Some(r), Some(outcome)) = (
            &replaced,
            session.pipeline.as_ref().and_then(PipelineRun::integrated),
        ) && r.text != outcome.replaced_text
        {
            tracing::warn!(
                utterance = %session.id,
                device_len = r.text.char_len(),
                relay_len = outcome.replaced_text.char_len(),
                "relay replaced text differs from the device dictionary"
            );
        }
        Self {
            context,
            session,
            replaced,
            llm: None,
            tone: None,
            llm_skipped_reason: None,
            latency_ms: None,
            output_mode: None,
            preview: None,
            kept_when_cancelled: false,
            selection: None,
            audio_path: None,
            integrated_prompt: None,
        }
    }

    /// 통합 처리 발화의 프롬프트(D-74 「결정적 단계가 같은지」): 기기가 그 발화의 설정 묶음으로 조립한 프롬프트를 넣는다
    /// (host 의 `talkloft_host::relay::device_cleaner` 의 정리기). 릴레이가 처리한 발화면 릴레이가 돌려준 판 ID 와 견주어 다르면 두
    /// ID 만 담은 `warn` 한 줄을 남기고(릴레이와 앱의 core 판이 어긋난 신호), 릴레이가 정리를 불렀으면 기록의
    /// `prompt_version_id` 열과 `prompt_version` 행은 이 기기의 것이다. 릴레이가 처리하지 않은 발화(단계별, 폴백)에서는
    /// 아무것도 하지 않는다 — 그 발화의 프롬프트는 [`Trace::run_llm`] 이 정한다.
    pub fn set_integrated_prompt(&mut self, cleaner: &Cleaner) {
        let Some(outcome) = self.integrated() else {
            return;
        };
        let prompt = cleaner.prompt_arc();
        if let Some(relay) = &outcome.trace.prompt_version_id
            && relay != prompt.version_id().as_str()
        {
            tracing::warn!(
                utterance = %self.session.id,
                device = %prompt.version_id().as_str(),
                relay = %relay,
                "relay prompt version differs from the device prompt"
            );
        }
        self.integrated_prompt = Some(prompt);
    }

    /// 기록에 남길 통합 처리 발화의 프롬프트. 릴레이가 정리를 불렀을 때만이다 — 단계별 길도 정리를 부르지 않은 발화(무음,
    /// 짧은 발화, 정리 끔)에는 프롬프트 판을 남기지 않는다.
    fn recorded_integrated_prompt(&self) -> Option<&Arc<AssembledPrompt>> {
        let outcome = self.integrated()?;
        let skipped = matches!(
            outcome.trace.llm_skipped_reason.as_deref(),
            Some("short_utterance" | "disabled")
        );
        (outcome.status != PipelineStatus::Empty && !skipped)
            .then_some(self.integrated_prompt.as_ref())
            .flatten()
    }

    pub fn id(&self) -> UtteranceId {
        self.session.id
    }

    pub fn released_at(&self) -> Instant {
        self.session.released_at
    }

    /// LLM 정리. 요청은 `cleaner` 가 만들고, 체인의 칸마다 출력 검사(D-12)를 거친다 — 검사를 건너뛰는
    /// 경로는 없다(규칙 9). 체인이 모두 실패하면 치환 후 텍스트(`raw`)가 그대로 남는다. 입력할 것이
    /// 없으면(실패·취소·무음) 부르지 않고, 짧은 발화면 건너뛴 이유만 남긴다. 발화 예산은 키를 뗀 시각부터 잰다.
    pub async fn run_llm(&mut self, chain: &LlmChain, cleaner: &Cleaner, cancel: &CancelToken) {
        self.run_llm_when_ready(chain, cleaner, cancel, std::future::ready(false))
            .await;
    }

    /// [`Trace::run_llm`] 과 같되, 정리 요청을 보내기 전에 `ready` 가 끝나기를 시간 제한 없이 기다린다(D-60: 체인 맨 앞
    /// 제공자의 준비 운전). 기다린 시간은 칸의 시간 제한·발화 예산에 넣지 않는다 — 예산은 키를 뗀 시각에 기다린 시간을
    /// 더한 때부터 잰다. 정리를 부르지 않는 발화(입력할 것이 없음, 짧은 발화)는 기다리지 않는다. 기다리는 동안 취소되면
    /// 정리하지 않고 돌아온다. `ready` 는 실제로 기다렸으면 `true` 를 낸다 — `false` 면 기다린 시간을 더하지 않고 로그도
    /// 남기지 않는다(곧바로 끝나도 실제 시계로는 0이 아닌 시간이 흘러, 재기만 하면 기다리지 않은 발화에도 찍힌다).
    pub async fn run_llm_when_ready(
        &mut self,
        chain: &LlmChain,
        cleaner: &Cleaner,
        cancel: &CancelToken,
        ready: impl std::future::Future<Output = bool>,
    ) {
        // 릴레이가 이미 정리했다(D-74). 같은 발화를 기기에서 다시 정리하지 않는다.
        if self.integrated().is_some() {
            return;
        }
        let Some(input) = self.replaced.as_ref().map(|r| r.text.clone()) else {
            return;
        };
        let cleaned = clean_when_ready(
            chain,
            cleaner,
            &input,
            self.session.released_at,
            cancel,
            &self.session.id.to_string(),
            ready,
        )
        .await;
        if let Some(reason) = cleaned.skipped_reason {
            self.llm_skipped_reason = Some(reason);
        }
        if let Some(llm) = cleaned.llm {
            self.tone = cleaned.tone;
            self.llm = Some(llm);
        }
    }

    /// 릴레이가 처리한 발화면 그 결과(D-74). 단계별이거나 단계별로 폴백했으면 `None`.
    pub fn integrated(&self) -> Option<&PipelineOutcome> {
        self.session
            .pipeline
            .as_ref()
            .and_then(PipelineRun::integrated)
    }

    /// 이 발화가 닿은 릴레이 계정의 한도(D-99). 통합 처리, 음성 인식, 정리 순서로 처음 만난 것이다. 음성 인식과 정리는
    /// 제공자가 릴레이의 게이트웨이일 때 만난다. 사용자에게 알리는 데만 쓰고 기록하지 않는다.
    pub fn limit_hit(&self) -> Option<LimitHit> {
        let of = |attempt: &Attempt| match &attempt.outcome {
            AttemptOutcome::Failed(error) => error.limit_hit(),
            _ => None,
        };
        let transcript = &self.session.transcript;
        let llm = self.llm.iter().flat_map(|llm| &llm.attempts);
        (self.session.pipeline.as_ref().and_then(|run| run.limit))
            .or_else(|| {
                transcript
                    .failed_attempts
                    .iter()
                    .find_map(|a| of(&a.attempt))
            })
            .or_else(|| llm.map(of).find_map(|hit| hit))
    }

    /// 지금 이 발화로 무엇을 할지. `finish` 뒤에 온 취소도 본다 — 입력 직전에 부른다.
    pub fn outcome(&self) -> Outcome<'_> {
        if self.session.cancel.is_cancelled() {
            return Outcome::Cancelled;
        }
        self.outcome_ignoring_cancel()
    }

    /// 처리 결과만으로 정한 것. `finish` 뒤에 온 취소는 보지 않는다 — 이미 입력한 발화가 무엇을 입력했는지
    /// (`final_text`) 정할 때 쓴다. 입력 뒤에 취소 단축키를 눌러도 입력한 텍스트는 기록에 남는다.
    pub fn outcome_ignoring_cancel(&self) -> Outcome<'_> {
        let session = &self.session;
        match session.transcript.status {
            TranscriptStatus::Cancelled => return Outcome::Cancelled,
            TranscriptStatus::Failed(_) => return Outcome::Failed,
            TranscriptStatus::Complete if !session.has_transcript() => return Outcome::Failed,
            TranscriptStatus::Complete => {}
        }
        let text = match (self.integrated(), &self.llm) {
            (Some(outcome), _) => &outcome.final_text,
            (None, llm) => match llm {
                Some(llm) => match llm.output.text() {
                    Some(text) => text,
                    None => return Outcome::Cancelled,
                },
                None => match &self.replaced {
                    Some(r) => &r.text,
                    None => return Outcome::Failed,
                },
            },
        };
        if text.expose().trim().is_empty() {
            Outcome::Empty
        } else {
            Outcome::Insert(text)
        }
    }

    /// `utterance` 행으로 옮긴다. `final_text` 는 입력했거나 클립보드에 남긴 상태(`inserted`,
    /// `insert_unconfirmed`, `clipboard_only`)에서만 채운다.
    pub fn to_new_utterance(&self, device_id: DeviceId, status: UtteranceStatus) -> NewUtterance {
        let session = &self.session;
        let transcript = &session.transcript;
        let mut f = UtteranceFields::new(status);
        f.app_id = self.context.app_id.clone();
        f.profile_id = self.context.profile_id.clone();
        f.mode = self.context.mode;
        f.language = transcript
            .language
            .clone()
            .or_else(|| session.stt_settings.language.clone());
        f.input_device = session.input_device.clone();
        f.stt_provider = transcript.provider.clone();
        f.stt_model = transcript.model.clone();
        f.audio_ms = Some(to_i64(session.audio_ms));
        f.stt_tail_ms = Some(to_i64(session.stt_tail_ms));
        f.latency_ms = self.latency_ms.map(to_i64);
        f.chunk_count = Some(transcript.chunks.len() as i64);
        f.raw_text = Some(sensitive(&transcript.text));
        f.chunks_json = Some(chunks_json(self));
        f.stt_params_json = Some(stt_params_json(self).to_string());
        f.audio_path = self.audio_path.clone();

        if let Some(r) = &self.replaced {
            f.replaced_text = Some(sensitive(&r.text));
            f.dictionary_hits_json = Some(hits_json(r));
        }

        if let Some(llm) = &self.llm {
            f.llm_ms = Some(to_i64(llm.elapsed_ms));
            f.prompt_version_id = Some(llm.prompt.version_id().clone());
            f.llm_raw_output = llm.raw_output.as_ref().map(sensitive);
            if !llm.guard.is_empty() {
                f.guard_json = Some(guard_json(&llm.guard));
            }
            f.llm_attempts_json = Some(attempts_json(&llm.attempts));
            if !llm.params.is_empty() {
                f.llm_params_json = Some(params_json(&llm.params).to_string());
            }
            match &llm.output {
                LlmOutput::Provider { provider, result } => {
                    f.llm_provider = Some(provider.clone());
                    f.llm_model = Some(result.model.clone());
                    f.llm_input_tokens = result.input_tokens.map(i64::from);
                    f.llm_output_tokens = result.output_tokens.map(i64::from);
                }
                LlmOutput::Raw { reason, .. } => {
                    f.llm_skipped_reason = Some(reason.as_skipped_reason().to_owned());
                }
                LlmOutput::Cancelled => {}
            }
        }
        if let Some(outcome) = self.integrated() {
            integrated_fields(&mut f, outcome);
            if let Some(prompt) = self.recorded_integrated_prompt() {
                f.prompt_version_id = Some(prompt.version_id().clone());
            }
        }
        if f.llm_skipped_reason.is_none() {
            f.llm_skipped_reason = self.llm_skipped_reason.clone();
        }
        if let Some(tone) = &self.tone {
            f.tone_shift = tone.shift.map(|s| s.to_string());
            f.ending_changes = Some(i64::from(tone.ending_changes));
        }

        if let Some(sel) = &self.selection {
            f.selected_text = sel.text.as_ref().map(sensitive);
            f.selected_text_len = Some(sel.len);
            f.selected_text_hash = Some(sel.hash.clone());
            f.selection_source = Some(sel.source);
            f.selection_editable = sel.editable;
        }

        f.output_mode = self.output_mode;
        if let Some(preview) = &self.preview {
            f.preview_ms = Some(to_i64(preview.preview_ms));
            f.preview_edit_count = Some(i64::from(preview.edit_count));
        }

        // 미리보기에서 `Esc` 로 취소한 발화는 패널에 띄운 결과를 남긴다(D-52). `paste_last` 가 그것을 붙인다. 차례를
        // 기다리다 취소된 발화도 같다.
        let kept_when_cancelled = status == UtteranceStatus::Cancelled
            && (self.kept_when_cancelled || self.preview.is_some_and(|p| p.cancelled));
        let keeps_text = kept_when_cancelled
            || matches!(
                status,
                UtteranceStatus::Inserted
                    | UtteranceStatus::InsertUnconfirmed
                    | UtteranceStatus::ClipboardOnly
            );
        if keeps_text && let Outcome::Insert(text) = self.outcome_ignoring_cancel() {
            f.final_text = Some(sensitive(text));
        }
        NewUtterance {
            id: session.id,
            device_id,
            fields: f,
        }
    }
}

/// [`clean_when_ready`] 의 결과. 셋 다 없으면 정리하지 않았다(입력이 비었거나 기다리는 동안 취소됨).
#[derive(Debug, Default)]
pub struct CleanedInput {
    /// 체인을 불렀으면 그 기록.
    pub llm: Option<LlmTrace>,
    /// 제공자가 결과를 냈으면 입력과 결과의 말투 비교.
    pub tone: Option<ToneComparison>,
    /// 정책으로 건너뛰었으면 그 이유(`short_utterance`, `disabled`).
    pub skipped_reason: Option<String>,
}

impl CleanedInput {
    /// 입력할 텍스트: 제공자의 결과, `raw` 로 끝났으면 입력, 건너뛰었으면 입력. 취소됐거나 정리하지 않았으면 `None`.
    pub fn text<'a>(&'a self, input: &'a Sensitive<String>) -> Option<&'a Sensitive<String>> {
        match &self.llm {
            Some(llm) => llm.output.text(),
            None => self.skipped_reason.is_some().then_some(input),
        }
    }
}

/// 치환 후 텍스트 `input` 하나를 정리한다(D-61: 미리보기의 다시 정리·다시 말하기도 이 길로 정리한다). [`Trace::run_llm`]
/// 이 이것을 쓴다 — 짧은 발화·정리 꺼짐은 건너뛰고, 정리 요청을 보내기 전에 `ready` 가 끝나기를 시간 제한 없이
/// 기다린다(D-60). 기다린 시간은 칸의 시간 제한·발화 예산에 넣지 않는다 — 예산은 `budget_from` 에 기다린 시간을 더한
/// 때부터 잰다. 기다리는 동안 취소되면 정리하지 않고 돌아온다. `ready` 는 실제로 기다렸으면 `true` 를 낸다 — `false`
/// 면 기다린 시간을 더하지 않고 로그도 남기지 않는다. `log_id` 는 로그에 남길 ID(발화 ID 등)뿐이다.
pub async fn clean_when_ready(
    chain: &LlmChain,
    cleaner: &Cleaner,
    input: &Sensitive<String>,
    budget_from: Instant,
    cancel: &CancelToken,
    log_id: &str,
    ready: impl std::future::Future<Output = bool>,
) -> CleanedInput {
    if input.expose().trim().is_empty() {
        return CleanedInput::default();
    }
    if let Some(reason) = cleaner.skip_reason(input) {
        tracing::info!(utterance = %log_id, reason = reason.as_str(), "llm skipped");
        return CleanedInput {
            skipped_reason: Some(reason.as_str().to_owned()),
            ..CleanedInput::default()
        };
    }
    let waiting = Instant::now();
    let waited = tokio::select! {
        // `ready` 를 먼저 본다 — 기다릴 것이 없으면 취소 여부와 상관없이 지금까지와 같이 체인을 부른다.
        biased;
        waited = ready => waited,
        () = cancel.cancelled() => return CleanedInput::default(),
    };
    let waited = if waited {
        waiting.elapsed()
    } else {
        std::time::Duration::ZERO
    };
    if !waited.is_zero() {
        tracing::info!(
            utterance = %log_id,
            waited_ms = u64::try_from(waited.as_millis()).unwrap_or(u64::MAX),
            "llm waited for warm-up"
        );
    }
    let cleaned = clean_text(chain, cleaner, input, budget_from + waited, cancel, log_id).await;
    tracing::info!(
        utterance = %log_id,
        attempts = cleaned.llm.attempts.len(),
        elapsed_ms = cleaned.llm.elapsed_ms,
        "llm chain finished"
    );
    CleanedInput {
        llm: Some(cleaned.llm),
        tone: cleaned.tone,
        skipped_reason: None,
    }
}

/// [`clean_text`] 의 결과: LLM 단계 기록과, 제공자가 결과를 냈으면 입력과 결과의 말투 비교.
pub(crate) struct Cleaned {
    pub llm: LlmTrace,
    pub tone: Option<ToneComparison>,
}

/// 치환 후 텍스트 `input` 을 정리한다. 요청은 `cleaner` 가 만들고 체인의 칸마다 출력 검사(D-12)를 거친다 —
/// 검사를 건너뛰는 경로는 없다(규칙 9). 발화 예산은 `released_at` 부터 잰다. 받아쓰기([`Trace::run_llm`])와
/// 플레이그라운드 다시 돌리기가 이 함수 하나를 쓴다 — 다시 돌리기가 앱과 다른 검사를 하면 실험 결과가 앱과 달라진다.
/// `log_id` 는 로그에 남길 ID(발화 ID 등)뿐이다.
pub(crate) async fn clean_text(
    chain: &LlmChain,
    cleaner: &Cleaner,
    input: &Sensitive<String>,
    released_at: Instant,
    cancel: &CancelToken,
    log_id: &str,
) -> Cleaned {
    let req = cleaner.request(input);
    let started = Instant::now();
    // 칸마다 (제공자, 원본 응답, 검사 결과). 체인은 결과를 낸 칸에서 멈추므로 그 칸이 마지막이다.
    let checks: Mutex<Vec<(String, Sensitive<String>, Checked)>> = Mutex::new(Vec::new());
    let outcome = chain
        .run_guarded(
            &req,
            input.clone(),
            released_at,
            cancel,
            |provider, result| {
                let checked = cleaner.check(input, &result.text);
                let verdict = if checked.report.passed {
                    Ok(())
                } else {
                    // 사유는 항목 이름·수치뿐이다. 걸린 응답 내용은 로그에 남기지 않는다(D-24).
                    let detail = checked.detail();
                    tracing::debug!(utterance = log_id, provider, %detail, "llm output rejected");
                    Err(detail)
                };
                lock(&checks).push((provider.to_owned(), result.text.clone(), checked));
                verdict
            },
        )
        .await;
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let mut checks = checks.into_inner().unwrap_or_else(|p| p.into_inner());

    let mut output = outcome.output;
    let mut tone_comparison = None;
    let raw_output = match &mut output {
        LlmOutput::Provider { provider, result } => {
            let (checked_provider, raw, checked) = checks
                .last()
                .cloned()
                .expect("a provider result always passed the output check");
            debug_assert_eq!(&checked_provider, provider);
            result.text = checked.text;
            // 말투 비교는 받아쓴 말과 그 정리 결과 사이의 것이다. 입력이 지시(명령 방식, 패널의 음성 수정)면 비교하지 않는다.
            if !cleaner.takes_instruction() {
                tone_comparison = Some(tone::compare(input.expose(), result.text.expose()));
            }
            Some(raw)
        }
        LlmOutput::Raw { .. } | LlmOutput::Cancelled => {
            checks.last().map(|(_, raw, _)| raw.clone())
        }
    };
    let params = sent_params(chain, &outcome.attempts, &req);
    let guard = checks
        .drain(..)
        .map(|(provider, _, checked)| GuardRecord {
            provider,
            report: checked.report,
        })
        .collect();
    Cleaned {
        llm: LlmTrace {
            output,
            attempts: outcome.attempts,
            params,
            elapsed_ms,
            prompt: cleaner.prompt_arc(),
            raw_output,
            guard,
        },
        tone: tone_comparison,
    }
}

// 내용이 든 JSON 은 `SensitiveText` 열에만 넣는다. `expose()` 는 저장소 쓰기 경로라 허용된다(logging.md).

fn sensitive(text: &Sensitive<String>) -> SensitiveText {
    text.clone().into()
}

fn sensitive_json(value: Value) -> SensitiveText {
    Sensitive::new(value.to_string()).into()
}

fn chunks_json(trace: &Trace) -> SensitiveText {
    let chunks: Vec<Value> = trace
        .session
        .transcript
        .chunks
        .iter()
        .map(|c| {
            json!({
                "start_ms": c.start_ms,
                "end_ms": c.end_ms,
                "text": c.text.expose(),
                "stt_ms": c.stt_ms,
                "context_prompt": c.context_prompt.as_ref().map(|p| p.expose()),
                "provider": c.provider,
                "model": c.model,
            })
        })
        .collect();
    sensitive_json(Value::Array(chunks))
}

/// 내용이 없는 값만 들어가므로 일반 `String` 열이다. 모델 출처는 models.md 「기록과 재현」, 용어 목록은
/// 해시와 길이만 남긴다(playground.md 「저장소 변경」). 용어 목록은 설정의 것이 아니라 STT 에 실제로 실은 것이다
/// (모델·출처와 같이 마지막으로 성공한 조각의 제공자 기준). STT 실패 시도와 녹음 중 끊긴 오디오(`audio_error`)도
/// 여기 둔다 — 담을 열이 따로 없다. 끊긴 발화도 남은 조각으로 입력되면 `status` 는 `inserted` 라, 끊겼다는 것은
/// 이 칸에만 남는다. 제공자가 용어 목록 덤프를 지운 조각 수(`vocabulary_echo_chunks`, D-43)와 앞 문맥을 되풀이해 비운 조각 수
/// (`context_echo_chunks`, D-61)도 여기 둔다. STT 에 보내지 않은 약한 조각(`weak_chunks`, D-67)은 시각·사유·수치만 둔다.
fn stt_params_json(trace: &Trace) -> Value {
    let settings = &trace.session.stt_settings;
    let transcript = &trace.session.transcript;
    let vocabulary = &transcript.vocabulary;
    let p = &transcript.provenance;
    json!({
        "model": transcript.model,
        "revision": p.revision,
        "quant": p.quant,
        "sha256_prefix": p.sha256_prefix,
        "device": p.device,
        "language": settings.language,
        // 이 발화의 주 언어 팩 판과 혼용 언어(D-76). 「언제부터 정리가 달라졌나」를 팩 판으로 가른다.
        "language_pack": settings.language_pack.as_ref().map(|p| p.to_json()),
        "vocabulary_len": vocabulary.len(),
        "vocabulary_hash": vocabulary_hash(vocabulary),
        // 선택 텍스트에서 더한 STT 용어 수(D-20). 녹음 중에 `Backspace` 로 뺐으면 0 이다.
        "context_terms": settings.context_terms.snapshot().len(),
        "failed_attempts": chunk_attempts_value(&trace.session.transcript.failed_attempts),
        "vocabulary_echo_chunks": transcript.vocabulary_echo_chunks,
        "context_echo_chunks": transcript.context_echo_chunks,
        "weak_chunks": weak_chunks_value(&transcript.weak_chunks),
        "audio_error": trace.session.audio_error.as_ref().map(audio_error_value),
        // 통합 처리(D-74): 어느 릴레이로, 어떻게 끝났는가. 릴레이 안의 STT 실패 시도도 여기 둔다.
        "pipeline": trace.session.pipeline.as_ref().map(pipeline_value),
    })
}

fn pipeline_value(run: &PipelineRun) -> Value {
    let mut v = json!({ "relay": run.relay, "outcome": run.outcome_name() });
    if let Some(outcome) = run.integrated() {
        v["stt_failed_attempts"] = pipeline_attempts_value(&outcome.trace.stt_failed_attempts);
        v["prompt_version_id"] = Value::from(outcome.trace.prompt_version_id.clone());
    }
    v
}

fn pipeline_attempts_value(attempts: &[PipelineAttempt]) -> Value {
    Value::Array(
        attempts
            .iter()
            .map(|a| {
                let mut v = json!({
                    "provider": a.provider,
                    "outcome": a.outcome,
                    "elapsed_ms": to_i64(a.elapsed_ms),
                });
                if let Some(chunk) = a.chunk {
                    v["chunk"] = Value::from(chunk);
                }
                v
            })
            .collect(),
    )
}

/// 릴레이가 정리한 발화의 LLM 열. 프롬프트 판(`prompt_version_id`)은 기기가 같은 묶음으로 조립해 저장한 것을 부르는 쪽이
/// 채운다(D-74 「결정적 단계가 같은지」) — 릴레이의 ID 는 `stt_params_json.pipeline` 에만 남긴다.
fn integrated_fields(f: &mut UtteranceFields, outcome: &PipelineOutcome) {
    let t = &outcome.trace;
    f.llm_provider = t.llm_provider.clone();
    f.llm_model = t.llm_model.clone();
    f.llm_ms = t.llm_ms.map(to_i64);
    f.llm_input_tokens = t.llm_input_tokens.map(i64::from);
    f.llm_output_tokens = t.llm_output_tokens.map(i64::from);
    // 릴레이가 까닭을 비워 보내도 `raw` 로 끝난 발화의 까닭이 기록에서 빠지지 않게 상태로 채운다(단계별 길의
    // `LlmOutput::Raw { reason }` 과 같은 값).
    f.llm_skipped_reason = t
        .llm_skipped_reason
        .clone()
        .or_else(|| match outcome.status {
            PipelineStatus::Fallback(reason) => Some(reason.as_skipped_reason().to_owned()),
            PipelineStatus::Ok | PipelineStatus::Empty => None,
        });
    if !t.llm_attempts.is_empty() {
        f.llm_attempts_json = Some(sensitive_json(pipeline_attempts_value(&t.llm_attempts)));
    }
}

/// 약한 조각마다 시각과 판정 수치(D-67). 수치는 소수 셋째 자리까지 반올림한다 — f32 를 그대로 쓰면 JSON 에
/// `-90.49999237060547` 같은 꼬리가 붙는다.
pub(crate) fn weak_chunks_value(chunks: &[crate::transcriber::WeakChunkTrace]) -> Value {
    use crate::audio::WeakChunk;
    let round = |v: f32| (f64::from(v) * 1000.0).round() / 1000.0;
    Value::Array(
        chunks
            .iter()
            .map(|c| {
                json!({
                    "start_ms": c.start_ms,
                    "end_ms": c.end_ms,
                    "reason": WeakChunk::REASON,
                    "peak_rms_dbfs": round(c.weak.peak_rms_dbfs),
                })
            })
            .collect(),
    )
}

/// 체인의 칸과 시도는 같은 순서다(체인은 칸마다 시도를 하나씩 남기고 멈춘다). 예산이 끝나 부르지 않은 칸과
/// 요청을 만들지 않는 제공자(키 없음)는 보낸 것이 없으므로 뺀다.
fn sent_params(
    chain: &LlmChain,
    attempts: &[Attempt],
    req: &crate::llm::LlmRequest,
) -> Vec<SentParams> {
    chain
        .entries()
        .iter()
        .zip(attempts)
        .filter(|(_, attempt)| attempt.outcome != AttemptOutcome::SkippedBudget)
        .filter_map(|(entry, attempt)| {
            debug_assert_eq!(entry.provider.id(), attempt.provider);
            entry.provider.request_params(req).map(|params| SentParams {
                provider: attempt.provider.clone(),
                params,
            })
        })
        .collect()
}

/// `[{provider, params}]`. 내용이 없는 값만 들어가므로 일반 `String` 열이다.
pub(crate) fn params_json(params: &[SentParams]) -> Value {
    Value::Array(
        params
            .iter()
            .map(|p| json!({ "provider": p.provider, "params": p.params }))
            .collect(),
    )
}

/// 설명에는 장치 이름·OS 오류 코드 같은 메타데이터만 있다([`AudioError`]).
fn audio_error_value(error: &AudioError) -> Value {
    let (kind, detail) = match error {
        AudioError::Device(detail) => ("device", detail),
        AudioError::Stream(detail) => ("stream", detail),
    };
    json!({ "kind": kind, "detail": detail })
}

fn hits_json(replaced: &Replaced) -> SensitiveText {
    let hits: Vec<Value> = replaced
        .hits
        .iter()
        .map(|h| {
            json!({
                "match": h.rule,
                "to": h.to,
                "start": h.start,
                "end": h.end,
                "from": h.matched.expose(),
            })
        })
        .collect();
    sensitive_json(Value::Array(hits))
}

/// STT 실패 시도: [`attempts_value`] 의 칸에 조각 번호(`chunk`, 0부터)를 더한다(D-55).
pub(crate) fn chunk_attempts_value(attempts: &[crate::transcriber::ChunkAttempt]) -> Value {
    Value::Array(
        attempts
            .iter()
            .map(|a| {
                let mut v = attempt_value(&a.attempt);
                v["chunk"] = Value::from(a.chunk);
                v
            })
            .collect(),
    )
}

pub(crate) fn attempts_value(attempts: &[Attempt]) -> Value {
    Value::Array(attempts.iter().map(attempt_value).collect())
}

fn attempt_value(a: &Attempt) -> Value {
    let mut v = json!({
        "provider": a.provider,
        "outcome": a.outcome.as_str(),
        "elapsed_ms": to_i64(u64::try_from(a.elapsed.as_millis()).unwrap_or(u64::MAX)),
    });
    if let AttemptOutcome::Failed(e) = &a.outcome
        && let Some(detail) = e.detail()
    {
        v["detail"] = Value::from(detail);
    }
    v
}

/// 검사 보고서는 수치뿐이지만 열이 `SensitiveText` 라 같은 길로 넣는다.
fn guard_json(records: &[GuardRecord]) -> SensitiveText {
    sensitive_json(guard_value(records))
}

/// `guard_json` 의 값: 응답마다 검사 보고서에 제공자 ID 를 더한 것.
pub(crate) fn guard_value(records: &[GuardRecord]) -> Value {
    Value::Array(
        records
            .iter()
            .map(|r| {
                let mut v = serde_json::to_value(&r.report).unwrap_or(Value::Null);
                v["provider"] = Value::from(r.provider.as_str());
                v
            })
            .collect(),
    )
}

fn attempts_json(attempts: &[Attempt]) -> SensitiveText {
    sensitive_json(attempts_value(attempts))
}

/// 용어 목록의 FNV-1a 64비트 해시. 같은 목록이면 실행·버전에 상관없이 같은 값이어야 해서
/// (`std` 의 해셔는 버전마다 바뀔 수 있다) 직접 계산한다. 항목 사이에 0 바이트를 넣어 경계를 구분한다.
fn vocabulary_hash(words: &[String]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for word in words {
        for b in word.bytes().chain(std::iter::once(0)) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("fnv1a64:{h:016x}")
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn to_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

/// 트레이스를 저장소에 쓴다. 쓰기는 블로킹 스레드에서 하고 기다리지 않아도 된다 —
/// 기록이 발화 처리 경로를 막지 않게 한다(storage.md 「운영」).
#[derive(Clone)]
pub struct TraceRecorder {
    // `Store` 는 `Sync` 가 아니라 `Mutex` 로 감싼다. 쓰기는 발화마다 한 번이라 다툴 일이 적다.
    store: Arc<Mutex<Store>>,
    device_id: DeviceId,
}

/// 기록 작업. 버려도 기록은 끝까지 간다. 실패는 로그에 발화 ID 와 함께 남는다.
pub struct RecordHandle(JoinHandle<Result<(), talkloft_store::Error>>);

#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    #[error("store: {0}")]
    Store(#[from] talkloft_store::Error),
    #[error("trace writer task failed")]
    Task,
}

impl RecordHandle {
    pub async fn wait(self) -> Result<(), RecordError> {
        match self.0.await {
            Ok(result) => result.map_err(RecordError::from),
            Err(_) => Err(RecordError::Task),
        }
    }
}

impl TraceRecorder {
    /// `device_id` 는 core 가 정하지 않는다. 「이 기기」 행을 등록·보관하는 것은 runtime 이다.
    pub fn new(store: Arc<Mutex<Store>>, device_id: DeviceId) -> Self {
        Self { store, device_id }
    }

    /// 행을 만들어 블로킹 스레드에 넘기고 바로 돌아온다.
    ///
    /// LLM 을 불렀으면 그 프롬프트 버전을 먼저 저장한다. `utterance.prompt_version_id` 는 외래 키라
    /// 버전 행이 없으면 발화 기록이 실패한다. 같은 버전은 한 번만 저장된다(store 가 같은 ID 를 건너뛴다).
    pub fn record(&self, trace: &Trace, status: UtteranceStatus) -> RecordHandle {
        let row = trace.to_new_utterance(self.device_id, status);
        let prompt: Option<NewPromptVersion> = trace
            .llm
            .as_ref()
            .map(|llm| &llm.prompt)
            .or_else(|| trace.recorded_integrated_prompt())
            .map(|prompt| prompt.to_new_prompt_version(self.device_id));
        let store = Arc::clone(&self.store);
        RecordHandle(tokio::task::spawn_blocking(move || {
            // 다른 쓰기가 패닉해도 연결 자체는 멀쩡하므로 잠금을 되살려 쓴다.
            let store = store
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let result = prompt
                .as_ref()
                .map_or(Ok(()), |p| store.save_prompt_version(p).map(drop))
                .and_then(|()| store.insert_utterance(&row).map(drop));
            if let Err(e) = &result {
                tracing::warn!(utterance = %row.id, error = %e, "failed to record trace");
            }
            result
        }))
    }
}

#[cfg(test)]
mod tests;
