//! 조각 전사 (providers.md 「구성 요소」의 `StreamingTranscriber`).

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::audio::{AudioChunk, WeakChunk};
use crate::cancel::CancelToken;
use crate::chain::{Attempt, AttemptOutcome, FallbackReason, SttChain, SttOutput};
use crate::provider::ErrorKind;
use crate::sensitive::Sensitive;
use crate::stt::SttRequest;

/// STT 요청에 매번 같이 넣는 값.
#[derive(Clone, Debug, Default)]
pub struct SttSettings {
    /// `"ko"` 또는 `None`(자동 감지).
    pub language: Option<String>,
    /// `stt.use_vocabulary` 가 꺼져 있으면 비운다. 사용자가 쓴 용어(프로젝트·사람 이름 등)라 `Cleaner` 의 용어처럼
    /// 가린다 — `{:?}` 로 찍혀도 개수만 나온다.
    pub vocabulary: Sensitive<Vec<String>>,
    /// 이번 발화의 선택 텍스트에서 뽑은 용어(D-20 맥락 방식). 조각마다 그때의 값을 `vocabulary` 앞에 붙인다 — 녹음이
    /// 시작된 뒤 복사 키로 읽은 선택이 오거나 `Backspace` 로 뺄 수 있어 녹음 중에 바뀐다.
    pub context_terms: ContextTerms,
    /// 이 발화의 주 언어 팩과 고른 혼용 언어(D-76). 트레이스 `stt_params_json.language_pack` 에 남는다. 언어 팩을 모르는
    /// 부르는 쪽(시험·평가의 옛 길)은 `None` 이다.
    pub language_pack: Option<LanguagePackRef>,
}

/// 트레이스에 남기는 언어 팩 판(D-76 「팩 갱신 때 사용자가 고친 것 지키기」). 팩 `id`·`revision`·출처와 고른 혼용 언어라
/// 받아쓴 내용이 없다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguagePackRef {
    pub id: String,
    pub revision: u32,
    /// `bundled` · `imported`.
    pub source: &'static str,
    pub mixed: Vec<String>,
}

impl LanguagePackRef {
    pub fn of(layer: &talkloft_config::packs::LanguageLayer) -> Self {
        Self {
            id: layer.pack_id.clone(),
            revision: layer.revision,
            source: layer.source.as_str(),
            mixed: layer.mixed.clone(),
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "revision": self.revision,
            "source": self.source,
            "mixed": self.mixed,
        })
    }
}

/// 녹음 중에 바뀌는 맥락 용어. 복제본은 같은 목록을 본다. 사용자가 고른 텍스트에서 나온 말이라 `Debug` 는 개수만
/// 낸다.
#[derive(Clone, Default)]
pub struct ContextTerms(Arc<std::sync::Mutex<Vec<String>>>);

impl ContextTerms {
    pub fn set(&self, terms: Vec<String>) {
        *self.lock() = terms;
    }

    pub fn clear(&self) {
        self.lock().clear();
    }

    pub fn snapshot(&self) -> Vec<String> {
        self.lock().clone()
    }

    /// 맥락 용어를 앞에 두고 `vocabulary` 를 잇는다. 대소문자 없이 겹치는 용어는 앞의 것만 남긴다. 둘째 값은 이은
    /// 목록의 앞 몇 개가 맥락 용어인가다([`SttRequest::context_terms`], D-65).
    pub fn ahead_of(&self, vocabulary: &[String]) -> (Vec<String>, usize) {
        let terms = self.snapshot();
        if terms.is_empty() {
            return (vocabulary.to_vec(), 0);
        }
        let mut seen = HashSet::new();
        let leading: Vec<String> = terms
            .into_iter()
            .filter(|t| seen.insert(t.to_lowercase()))
            .collect();
        let count = leading.len();
        let joined = leading
            .into_iter()
            .chain(
                vocabulary
                    .iter()
                    .filter(|t| seen.insert(t.to_lowercase()))
                    .cloned(),
            )
            .collect();
        (joined, count)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl fmt::Debug for ContextTerms {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{} context terms>", self.lock().len())
    }
}

/// VAD 조각을 받은 순서대로 STT 에 넣고, 앞 조각까지의 텍스트를 다음 요청의 `context_prompt` 로 넘긴다.
///
/// 받아쓴 조각이 그 문맥의 끝을 그대로 되풀이하고 소리 길이로는 말할 수 없는 빠르기면 빈 조각으로 둔다
/// ([`is_context_echo`], D-61). 거의 무음인 짧은 조각에 앞 텍스트를 주면 모델이 그 텍스트를 다시 낸다.
///
/// 한 조각에서 실패한 칸(취소 제외)은 이 녹음의 남은 조각에서 건너뛴다(D-55, providers.md 「STT 방식과 체인」).
/// 원격이 시간 제한으로 실패하면 조각마다 시간 제한만큼 늦어지기 때문이다. 다음 녹음은 새 전사기라 다시 맨 앞부터다.
///
/// 녹음은 STT 를 기다리지 않는다: 조각은 큐에 쌓이고 작업 하나가 순서대로 처리한다. 로컬 엔진은
/// 워커 프로세스가 하나라 큐 하나로 충분하다(providers.md 「동시성과 취소」).
pub struct StreamingTranscriber {
    tx: mpsc::UnboundedSender<AudioChunk>,
    worker: JoinHandle<Transcript>,
}

/// 전사 결과. 실패·취소여도 그때까지의 조각은 남긴다(트레이스용).
#[derive(Clone)]
pub struct Transcript {
    /// 조각 텍스트를 공백 하나로 이어 붙인 원문(`raw_text`).
    pub text: Sensitive<String>,
    pub chunks: Vec<ChunkTrace>,
    pub status: TranscriptStatus,
    /// 마지막으로 성공한 조각의 제공자·모델·언어.
    pub provider: Option<String>,
    pub model: Option<String>,
    pub language: Option<String>,
    /// 마지막으로 성공한 조각의 모델 파일 출처(models.md 「기록과 재현」).
    pub provenance: SttProvenance,
    /// 마지막으로 성공한 조각의 제공자에게 실제로 실은 용어 목록. 제공자가 받지 않으면 체인이 버리므로
    /// 설정의 용어와 다를 수 있다(D-39: Whisper 는 받지 않는다). 성공한 조각이 없으면 비어 있다.
    /// 사용자가 쓴 말이라 이 타입의 `Debug` 는 개수만 낸다([`SttRequest`] 와 같다).
    pub vocabulary: Vec<String>,
    /// 실패한 시도만 모은 것(폴백 사유 기록용)과 그 조각 번호. 성공한 시도는 `chunks` 에 있다.
    pub failed_attempts: Vec<ChunkAttempt>,
    /// 제공자가 용어 목록 덤프를 지운 조각 수([`crate::SttResult::vocabulary_echo_removed`], D-43).
    pub vocabulary_echo_chunks: u32,
    /// 앞 문맥을 되풀이해 비운 조각 수([`is_context_echo`], D-61).
    pub context_echo_chunks: u32,
    /// STT 에 보내지 않은 약한 조각(D-67), 녹음 순서. `chunks`·`failed_attempts` 의 조각 번호는 이것을 세지 않는다.
    pub weak_chunks: Vec<WeakChunkTrace>,
}

/// STT 에 보내지 않은 약한 조각 하나(트레이스 `stt_params_json.weak_chunks`, D-67). 받아쓰지 않았으므로 텍스트가 없다.
#[derive(Clone, Debug, PartialEq)]
pub struct WeakChunkTrace {
    pub start_ms: u64,
    pub end_ms: u64,
    pub weak: WeakChunk,
}

// derive 하면 용어 목록이 평문으로 찍힌다. 필드를 더하면 아래 분해가 컴파일 오류로 알려 준다.
impl fmt::Debug for Transcript {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            text,
            chunks,
            status,
            provider,
            model,
            language,
            provenance,
            vocabulary,
            failed_attempts,
            vocabulary_echo_chunks,
            context_echo_chunks,
            weak_chunks,
        } = self;
        f.debug_struct("Transcript")
            .field("text", text)
            .field("chunks", chunks)
            .field("status", status)
            .field("provider", provider)
            .field("model", model)
            .field("language", language)
            .field("provenance", provenance)
            .field("vocabulary_len", &vocabulary.len())
            .field("failed_attempts", failed_attempts)
            .field("vocabulary_echo_chunks", vocabulary_echo_chunks)
            .field("context_echo_chunks", context_echo_chunks)
            .field("weak_chunks", weak_chunks)
            .finish()
    }
}

/// 조각 하나의 STT 시도(트레이스 `stt_params_json.failed_attempts`, D-55).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkAttempt {
    /// 발화 안의 조각 번호(0부터, `chunks_json` 의 순서와 같다).
    pub chunk: usize,
    pub attempt: Attempt,
}

/// [`crate::SttResult`] 의 출처 필드. 제공자가 모르면 `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SttProvenance {
    pub revision: Option<String>,
    pub quant: Option<String>,
    pub sha256_prefix: Option<String>,
    pub device: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TranscriptStatus {
    Complete,
    /// 한 조각이라도 모든 STT 제공자가 실패했다. 뒤 조각은 전사하지 않는다.
    Failed(FallbackReason),
    Cancelled,
}

/// `chunks_json` 의 한 칸(storage.md, playground.md 「저장소 변경」).
#[derive(Clone, Debug)]
pub struct ChunkTrace {
    pub start_ms: u64,
    pub end_ms: u64,
    /// 이 조각 요청에 넘긴 문맥. 첫 조각이면 `None`.
    pub context_prompt: Option<Sensitive<String>>,
    pub text: Sensitive<String>,
    pub stt_ms: u64,
    pub provider: String,
    pub model: String,
}

impl StreamingTranscriber {
    pub fn start(chain: Arc<SttChain>, settings: SttSettings, cancel: CancelToken) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let worker = tokio::spawn(run(chain, settings, cancel, rx));
        Self { tx, worker }
    }

    /// 조각을 큐에 넣는다. 전사가 실패·취소로 끝났으면 버린다.
    pub fn push(&self, chunk: AudioChunk) {
        let _ = self.tx.send(chunk);
    }

    /// 더 넣을 조각이 없다. 큐에 남은 조각을 다 전사하고 결과를 낸다.
    pub async fn finish(self) -> Transcript {
        drop(self.tx);
        match self.worker.await {
            Ok(transcript) => transcript,
            // 작업이 패닉했다. 내용 없이 실패로 둔다.
            Err(_) => Transcript::failed_without_output(),
        }
    }
}

impl Transcript {
    pub(crate) fn failed_without_output() -> Self {
        Self::empty(TranscriptStatus::Failed(FallbackReason::NoProviders))
    }

    pub(crate) fn empty(status: TranscriptStatus) -> Self {
        Self {
            text: Sensitive::default(),
            chunks: Vec::new(),
            status,
            provider: None,
            model: None,
            language: None,
            provenance: SttProvenance::default(),
            vocabulary: Vec::new(),
            failed_attempts: Vec::new(),
            vocabulary_echo_chunks: 0,
            context_echo_chunks: 0,
            weak_chunks: Vec::new(),
        }
    }
}

async fn run(
    chain: Arc<SttChain>,
    settings: SttSettings,
    cancel: CancelToken,
    mut rx: mpsc::UnboundedReceiver<AudioChunk>,
) -> Transcript {
    let mut out = Transcript::empty(TranscriptStatus::Complete);
    let mut joined = String::new();
    let mut skip = HashSet::new();
    let mut index = 0;
    while let Some(chunk) = rx.recv().await {
        if let Some(weak) = chunk.weak {
            // 말소리가 아닌 조각은 STT 에 보내지 않는다(D-67). 쏟기·환각의 씨앗이 되기 때문이다. 수치만 남긴다.
            tracing::debug!(
                start_ms = chunk.start_ms,
                end_ms = chunk.end_ms,
                peak_rms_dbfs = weak.peak_rms_dbfs,
                "weak chunk not sent to stt"
            );
            out.weak_chunks.push(WeakChunkTrace {
                start_ms: chunk.start_ms,
                end_ms: chunk.end_ms,
                weak,
            });
            continue;
        }
        let chunk_index = index;
        index += 1;
        if cancel.is_cancelled() {
            out.status = TranscriptStatus::Cancelled;
            break;
        }
        let context_prompt = (!joined.is_empty()).then(|| Sensitive::new(joined.clone()));
        let audio_ms = samples_ms(chunk.pcm.len());
        let (vocabulary, context_terms) = settings
            .context_terms
            .ahead_of(settings.vocabulary.expose());
        let req = SttRequest {
            pcm: chunk.pcm,
            language: settings.language.clone(),
            vocabulary,
            context_terms,
            context_prompt: context_prompt.clone(),
        };
        let outcome = chain.transcribe_skipping(&req, None, &cancel, &skip).await;
        let (failed, ok): (Vec<Attempt>, Vec<Attempt>) = outcome
            .attempts
            .into_iter()
            .partition(|a| !matches!(a.outcome, AttemptOutcome::Succeeded));
        for attempt in failed {
            if let AttemptOutcome::Failed(error) = &attempt.outcome
                && error.kind() != ErrorKind::Cancelled
            {
                skip.insert(attempt.provider.clone());
            }
            out.failed_attempts.push(ChunkAttempt {
                chunk: chunk_index,
                attempt,
            });
        }
        match outcome.output {
            SttOutput::Provider {
                provider,
                result,
                vocabulary,
            } => {
                let mut text = result.text.expose().trim();
                if is_context_echo(text, &joined, audio_ms) {
                    // 내용은 남기지 않는다(규칙 3). 횟수는 `stt_params_json` 의 `context_echo_chunks`.
                    tracing::debug!(
                        chunk = chunk_index,
                        audio_ms,
                        "stt chunk repeated its context; dropped it"
                    );
                    out.context_echo_chunks += 1;
                    text = "";
                }
                if !text.is_empty() {
                    if !joined.is_empty() {
                        joined.push(' ');
                    }
                    joined.push_str(text);
                }
                out.chunks.push(ChunkTrace {
                    start_ms: chunk.start_ms,
                    end_ms: chunk.end_ms,
                    context_prompt,
                    text: Sensitive::from(text),
                    stt_ms: ok
                        .first()
                        .map_or(millis(result.elapsed), |a| millis(a.elapsed)),
                    provider: provider.clone(),
                    model: result.model.clone(),
                });
                out.provider = Some(provider);
                out.model = Some(result.model);
                out.language = result.language.or_else(|| settings.language.clone());
                out.provenance = SttProvenance {
                    revision: result.revision,
                    quant: result.quant,
                    sha256_prefix: result.sha256_prefix,
                    device: result.device,
                };
                out.vocabulary = vocabulary;
                out.vocabulary_echo_chunks += u32::from(result.vocabulary_echo_removed);
            }
            SttOutput::Failed { reason } => {
                tracing::warn!(
                    chunk = out.chunks.len(),
                    reason = reason.as_skipped_reason(),
                    "stt failed for chunk"
                );
                out.status = TranscriptStatus::Failed(reason);
                break;
            }
            SttOutput::Cancelled => {
                out.status = TranscriptStatus::Cancelled;
                break;
            }
        }
    }
    if out.status == TranscriptStatus::Complete && cancel.is_cancelled() {
        out.status = TranscriptStatus::Cancelled;
    }
    out.text = Sensitive::new(joined);
    out
}

/// 이보다 빠르게(말 단위/초) 받아쓴 조각은 그 소리로 말할 수 없다. 한국어 대화 발화는 초당 5~7음절, 빠른 낭독도
/// 10음절 안팎이다(판단 기록 2026-11-12-preview-b 「결함 2」). 두 배 가까운 여유를 둔다.
pub const ECHO_MIN_UNITS_PER_SEC: f64 = 15.0;

/// 받아쓴 조각 `text` 가 앞 문맥 `context` 의 끝을 그대로 되풀이하고(글자·숫자만 소문자로 비교), `audio_ms` 의 소리로는
/// 말할 수 없는 빠르기([`ECHO_MIN_UNITS_PER_SEC`] 넘게)다. 둘 다일 때만 참이다 — 같은 말을 실제로 두 번 하면 소리
/// 길이가 맞아 지우지 않고, 빠르기만으로는 지우지 않는다(D-61).
pub fn is_context_echo(text: &str, context: &str, audio_ms: u64) -> bool {
    let text = normalized(text);
    if text.is_empty() || !normalized(context).ends_with(&text) {
        return false;
    }
    let seconds = audio_ms as f64 / 1000.0;
    speech_units(&text) > ECHO_MIN_UNITS_PER_SEC * seconds
}

fn normalized(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// 말하는 데 드는 단위 수. 한글 음절·숫자·그 밖의 글자는 하나씩, 로마자는 세 글자에 하나(영어 음절 길이의 어림)로 센다.
fn speech_units(normalized: &str) -> f64 {
    normalized
        .chars()
        .map(|c| {
            if c.is_ascii_alphabetic() {
                1.0 / 3.0
            } else {
                1.0
            }
        })
        .sum()
}

fn samples_ms(samples: usize) -> u64 {
    // 16 kHz mono(`SttRequest::pcm`).
    (samples as u64).saturating_mul(1000) / 16_000
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests;
