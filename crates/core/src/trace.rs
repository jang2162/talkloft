//! 트레이스: 받아쓰기 한 번의 전 과정 (playground.md 「트레이스: 무엇을 남기나」).
//!
//! 녹음 결과([`SessionOutput`])에 사전 치환과 (있으면) LLM 정리를 더해 [`Trace`] 를 만들고,
//! 붙여넣기 결과가 정해지면 [`TraceRecorder::record`] 로 `utterance` 행 하나를 쓴다.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use talkloft_store::{
    DeviceId, NewUtterance, SensitiveText, Store, UtteranceFields, UtteranceId, UtteranceMode,
    UtteranceStatus,
};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::cancel::CancelToken;
use crate::chain::{Attempt, AttemptOutcome, LlmChain, LlmOutput};
use crate::llm::LlmRequest;
use crate::replace::{Replaced, Replacer};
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
    /// STT 가 끝까지 됐을 때만 있다.
    pub replaced: Option<Replaced>,
    pub llm: Option<LlmTrace>,
    /// LLM 입력(치환 후)과 결과의 말투 비교. LLM 이 결과를 냈을 때만 있다.
    pub tone: Option<ToneComparison>,
    /// LLM 을 정책으로 건너뛴 이유(`short_utterance` 등). 체인이 `raw` 로 끝난 이유는 `llm` 에 있다.
    pub llm_skipped_reason: Option<String>,
    /// 키를 뗀 뒤 입력까지. 붙여넣기를 마친 쪽이 채운다.
    pub latency_ms: Option<u64>,
}

#[derive(Debug)]
pub struct LlmTrace {
    pub output: LlmOutput,
    pub attempts: Vec<Attempt>,
    pub temperature: f32,
    pub max_output_tokens: u32,
    pub elapsed_ms: u64,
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
    /// 녹음 결과에 사전 치환을 적용한다. STT 가 끝까지 되지 않았으면 치환하지 않는다.
    pub fn from_session(
        session: SessionOutput,
        replacer: &Replacer,
        context: TraceContext,
    ) -> Self {
        let stt_ok = session.transcript.status == TranscriptStatus::Complete
            && session.audio_error.is_none();
        let replaced = stt_ok.then(|| replacer.apply(&session.transcript.text));
        if let Some(r) = &replaced {
            tracing::debug!(utterance = %session.id, hits = r.hits.len(), "dictionary applied");
        }
        Self {
            context,
            session,
            replaced,
            llm: None,
            tone: None,
            llm_skipped_reason: None,
            latency_ms: None,
        }
    }

    pub fn id(&self) -> UtteranceId {
        self.session.id
    }

    pub fn released_at(&self) -> Instant {
        self.session.released_at
    }

    /// LLM 정리. 체인이 모두 실패하면 치환 후 텍스트(`raw`)가 그대로 남는다. 입력할 것이 없으면
    /// (실패·취소·무음) 부르지 않는다. 발화 예산은 키를 뗀 시각부터 잰다.
    pub async fn run_llm(&mut self, chain: &LlmChain, req: &LlmRequest, cancel: &CancelToken) {
        let Some(replaced) = self
            .replaced
            .as_ref()
            .filter(|r| !r.text.expose().trim().is_empty())
        else {
            return;
        };
        let raw = replaced.text.clone();
        let started = Instant::now();
        let outcome = chain.run(req, raw, self.session.released_at, cancel).await;
        let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        if let LlmOutput::Provider { result, .. } = &outcome.output {
            self.tone = Some(tone::compare(replaced.text.expose(), result.text.expose()));
        }
        tracing::info!(
            utterance = %self.id(),
            attempts = outcome.attempts.len(),
            elapsed_ms,
            "llm chain finished"
        );
        self.llm = Some(LlmTrace {
            output: outcome.output,
            attempts: outcome.attempts,
            temperature: req.temperature,
            max_output_tokens: req.max_output_tokens,
            elapsed_ms,
        });
    }

    pub fn outcome(&self) -> Outcome<'_> {
        let session = &self.session;
        match session.transcript.status {
            TranscriptStatus::Cancelled => return Outcome::Cancelled,
            TranscriptStatus::Failed(_) => return Outcome::Failed,
            TranscriptStatus::Complete if session.audio_error.is_some() => return Outcome::Failed,
            TranscriptStatus::Complete => {}
        }
        let text = match &self.llm {
            Some(llm) => match llm.output.text() {
                Some(text) => text,
                None => return Outcome::Cancelled,
            },
            None => match &self.replaced {
                Some(r) => &r.text,
                None => return Outcome::Failed,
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

        if let Some(r) = &self.replaced {
            f.replaced_text = Some(sensitive(&r.text));
            f.dictionary_hits_json = Some(hits_json(r));
        }

        if let Some(llm) = &self.llm {
            f.llm_ms = Some(to_i64(llm.elapsed_ms));
            f.llm_attempts_json = Some(attempts_json(&llm.attempts));
            f.llm_params_json = Some(
                json!({ "temperature": llm.temperature, "max_output_tokens": llm.max_output_tokens })
                    .to_string(),
            );
            match &llm.output {
                LlmOutput::Provider { provider, result } => {
                    f.llm_provider = Some(provider.clone());
                    f.llm_model = Some(result.model.clone());
                    f.llm_input_tokens = result.input_tokens.map(i64::from);
                    f.llm_output_tokens = result.output_tokens.map(i64::from);
                    // 출력 검사(D-12) 전 원본 응답. 검사가 들어오기 전에는 입력한 텍스트와 같다.
                    f.llm_raw_output = Some(sensitive(&result.text));
                }
                LlmOutput::Raw { reason, .. } => {
                    f.llm_skipped_reason = Some(reason.as_skipped_reason().to_owned());
                }
                LlmOutput::Cancelled => {}
            }
        }
        if f.llm_skipped_reason.is_none() {
            f.llm_skipped_reason = self.llm_skipped_reason.clone();
        }
        if let Some(tone) = &self.tone {
            f.tone_shift = tone.shift.map(|s| s.to_string());
            f.ending_changes = Some(i64::from(tone.ending_changes));
        }

        let keeps_text = matches!(
            status,
            UtteranceStatus::Inserted
                | UtteranceStatus::InsertUnconfirmed
                | UtteranceStatus::ClipboardOnly
        );
        if keeps_text && let Outcome::Insert(text) = self.outcome() {
            f.final_text = Some(sensitive(text));
        }
        NewUtterance {
            id: session.id,
            device_id,
            fields: f,
        }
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
/// 해시와 길이만 남긴다(playground.md 「저장소 변경」). STT 실패 시도도 여기 둔다 — STT 폴백을 담을 열이 따로 없다.
fn stt_params_json(trace: &Trace) -> Value {
    let settings = &trace.session.stt_settings;
    let transcript = &trace.session.transcript;
    let p = &transcript.provenance;
    json!({
        "model": transcript.model,
        "revision": p.revision,
        "quant": p.quant,
        "sha256_prefix": p.sha256_prefix,
        "device": p.device,
        "language": settings.language,
        "vocabulary_len": settings.vocabulary.len(),
        "vocabulary_hash": vocabulary_hash(&settings.vocabulary),
        "failed_attempts": attempts_value(&trace.session.transcript.failed_attempts),
    })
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

fn attempts_value(attempts: &[Attempt]) -> Value {
    Value::Array(
        attempts
            .iter()
            .map(|a| {
                let mut v = json!({
                    "provider": a.provider,
                    "outcome": a.outcome.as_str(),
                    "elapsed_ms": to_i64(u64::try_from(a.elapsed.as_millis()).unwrap_or(u64::MAX)),
                });
                if let AttemptOutcome::Failed(e) = &a.outcome
                    && let Some(detail) = error_detail(e)
                {
                    v["detail"] = Value::from(detail);
                }
                v
            })
            .collect(),
    )
}

fn attempts_json(attempts: &[Attempt]) -> SensitiveText {
    sensitive_json(attempts_value(attempts))
}

fn error_detail(e: &crate::provider::ProviderError) -> Option<&str> {
    use crate::provider::ProviderError::*;
    match e {
        Unavailable { detail } | Auth { detail } | InvalidOutput { detail } => Some(detail),
        Timeout | Cancelled => None,
    }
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
    pub fn record(&self, trace: &Trace, status: UtteranceStatus) -> RecordHandle {
        let row = trace.to_new_utterance(self.device_id, status);
        let store = Arc::clone(&self.store);
        RecordHandle(tokio::task::spawn_blocking(move || {
            // 다른 쓰기가 패닉해도 연결 자체는 멀쩡하므로 잠금을 되살려 쓴다.
            let store = store
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let result = store.insert_utterance(&row).map(drop);
            if let Err(e) = &result {
                tracing::warn!(utterance = %row.id, error = %e, "failed to record trace");
            }
            result
        }))
    }
}

#[cfg(test)]
mod tests;
