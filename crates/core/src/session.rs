//! 녹음 세션: 녹음 한 번 = 발화 하나.

use std::sync::Arc;

use talkloft_store::UtteranceId;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::audio::{AudioChunk, AudioError, AudioSource};
use crate::cancel::CancelToken;
use crate::chain::SttChain;
use crate::pipeline::{IntegratedPipeline, PipelineRun};
use crate::transcriber::{StreamingTranscriber, SttSettings, Transcript, TranscriptStatus};

mod integrated;

use integrated::IntegratedRun;

/// 녹음을 시작할 때 만들고 키를 뗄 때 [`RecordingSession::finish_at`] 한다.
///
/// 발화 ID 는 여기서 만든다. 로그는 발화를 이 ID로만 가리키고(D-24), 트레이스도 같은 ID로 남는다.
/// 끝내지 않고 버리면(끝내는 future 를 끝까지 기다리지 않고 버려도) 취소한다 — 마이크가 열린 채 남지 않는다.
pub struct RecordingSession {
    id: UtteranceId,
    cancel: CancelToken,
    source: Arc<dyn AudioSource>,
    settings: SttSettings,
    pump: Option<JoinHandle<Pumped>>,
    /// 통합 처리면 정리 체인 맨 앞의 준비 운전 표시(D-60). 단계별이면 `None`.
    warming: Option<tokio::sync::watch::Receiver<bool>>,
    /// 통합 처리면 릴레이를 버리는 신호([`RecordingSession::abandon_integrated`]). 단계별이면 `None`.
    abandon: Option<CancelToken>,
    /// `finish_at` 이 결과를 냈다. 그 전에 버려지면 `Drop` 이 취소한다.
    finished: bool,
}

/// 녹음 작업이 끝났을 때 넘기는 것.
struct Pumped {
    processor: Processor,
    last_end_ms: u64,
    error: Option<AudioError>,
}

/// 조각을 받아 처리하는 쪽.
enum Processor {
    /// 단계별: 조각마다 기기의 STT 체인.
    Steps(StreamingTranscriber),
    /// 통합 처리: 릴레이 세션, 실패하면 단계별로 처음부터(D-74 「폴백」).
    Integrated(IntegratedRun),
}

impl Processor {
    fn push(&self, chunk: AudioChunk) {
        match self {
            Self::Steps(t) => t.push(chunk),
            Self::Integrated(run) => run.push(chunk),
        }
    }

    async fn finish(self, released_at: Instant) -> (Transcript, Option<PipelineRun>) {
        match self {
            Self::Steps(t) => (t.finish().await, None),
            Self::Integrated(run) => {
                let (transcript, run) = run.finish(released_at).await;
                (transcript, Some(run))
            }
        }
    }
}

/// 키를 뗀 뒤 녹음과 전사가 모두 끝난 결과.
#[derive(Debug)]
pub struct SessionOutput {
    pub id: UtteranceId,
    /// 키를 뗀 시각. LLM 체인의 발화 예산이 여기서부터 잰다.
    pub released_at: Instant,
    pub transcript: Transcript,
    /// 녹음 길이(마지막 조각의 끝).
    pub audio_ms: u64,
    /// 키를 뗀 뒤 남은 조각 전사가 끝나기까지(`stt_tail_ms`).
    pub stt_tail_ms: u64,
    pub input_device: Option<String>,
    /// 조각마다 STT 에 넘긴 언어·용어 목록(`stt_params_json`).
    pub stt_settings: SttSettings,
    /// 녹음 중 오디오 입력이 끊겼으면 그 오류. 그때까지 받은 조각은 전사돼 있다([`SessionOutput::has_transcript`]).
    pub audio_error: Option<AudioError>,
    /// 이 세션의 취소 신호. `finish` 뒤에 온 취소도 여기서 보인다([`crate::Trace::outcome`]).
    pub cancel: CancelToken,
    /// 통합 처리로 시작한 녹음이면 그 결과(D-74). 단계별 녹음은 `None`. 릴레이가 처리했으면
    /// ([`PipelineRun::integrated`]) `transcript` 는 릴레이의 조각 글로 채워 있고 치환·정리를 다시 하지 않는다.
    pub pipeline: Option<PipelineRun>,
}

impl SessionOutput {
    /// 이 전사로 처리를 이어 가는가(치환·LLM·입력). 모든 조각의 STT 가 성공해야 한다. 녹음 중 오디오가 끊겼으면
    /// 그 전에 성공한 조각이 하나 이상 있을 때만 그 텍스트로 이어 간다(결정 6, providers.md 「체인과 폴백」).
    pub fn has_transcript(&self) -> bool {
        self.transcript.status == TranscriptStatus::Complete
            && (self.audio_error.is_none() || !self.transcript.chunks.is_empty())
    }
}

impl RecordingSession {
    pub fn start(source: Arc<dyn AudioSource>, stt: Arc<SttChain>, settings: SttSettings) -> Self {
        let id = UtteranceId::new();
        let cancel = CancelToken::new();
        tracing::info!(utterance = %id, "recording started");
        let transcriber = StreamingTranscriber::start(stt, settings.clone(), cancel.clone());
        Self::with_processor(
            id,
            source,
            settings,
            cancel,
            Processor::Steps(transcriber),
            None,
        )
    }

    /// 통합 처리로 녹음한다(D-74). 조각은 릴레이 세션으로 보내고, 그 PCM 은 세션이 끝날 때까지 메모리에 둔다(규칙 4).
    /// 세션 열기·조각·`finish` 가운데 하나라도 취소 밖의 오류면 릴레이 세션을 버리고 그 발화의 모든 조각을 `stt` 체인으로
    /// 처음부터 전사한다 — 그때 결과는 [`RecordingSession::start`] 와 같은 꼴이고 치환·정리는 부르는 쪽이 한다. `settings`
    /// 는 그 폴백에 쓴다. 취소는 폴백하지 않는다.
    pub fn start_integrated(
        source: Arc<dyn AudioSource>,
        stt: Arc<SttChain>,
        settings: SttSettings,
        pipeline: IntegratedPipeline,
    ) -> Self {
        let id = UtteranceId::new();
        let cancel = CancelToken::new();
        tracing::info!(utterance = %id, relay = pipeline.provider.id(), "recording started (integrated)");
        let (run, warming) =
            IntegratedRun::start(pipeline, stt, settings.clone(), cancel.clone(), id);
        let abandon = run.abandon_token();
        let mut session = Self::with_processor(
            id,
            source,
            settings,
            cancel,
            Processor::Integrated(run),
            Some(warming),
        );
        session.abandon = Some(abandon);
        session
    }

    /// 통합 처리 녹음에서 릴레이 세션을 버리고 그 발화를 단계별로 처음부터 한다(트레이스 `fallback_context_removed`).
    /// 세션을 연 뒤 사람이 묶음에 실린 선택 텍스트 맥락을 뺐을 때 부른다(데스크톱 녹음 중 `Backspace`, D-20) — 실린 맥락은
    /// 되돌릴 수 없으므로 결과에서 맥락이 빠지게 하는 길은 릴레이 결과를 쓰지 않는 것뿐이다. 이미 단계별로 넘어갔거나 단계별
    /// 녹음이면 아무것도 하지 않는다. 키를 뗀 뒤(`finish` 를 보낸 뒤)에는 듣지 않는다.
    pub fn abandon_integrated(&self) {
        if let Some(abandon) = &self.abandon {
            tracing::info!(utterance = %self.id, "integrated pipeline abandoned");
            abandon.cancel();
        }
    }

    fn with_processor(
        id: UtteranceId,
        source: Arc<dyn AudioSource>,
        settings: SttSettings,
        cancel: CancelToken,
        processor: Processor,
        warming: Option<tokio::sync::watch::Receiver<bool>>,
    ) -> Self {
        let pump = tokio::spawn(pump(Arc::clone(&source), processor, cancel.clone()));
        Self {
            id,
            cancel,
            source,
            settings,
            pump: Some(pump),
            warming,
            abandon: None,
            finished: false,
        }
    }

    /// 통합 처리면 릴레이 정리 체인 맨 앞이 준비 운전 중인지(D-60, 알약의 「모델을 올리는 중」). 단계별이면 `None`.
    pub fn warming(&self) -> Option<tokio::sync::watch::Receiver<bool>> {
        self.warming.clone()
    }

    pub fn id(&self) -> UtteranceId {
        self.id
    }

    /// 이 세션의 취소 신호. 붙여넣기 대기까지 넘긴다.
    pub fn cancel_token(&self) -> CancelToken {
        self.cancel.clone()
    }

    /// 취소 단축키. 녹음을 멈추고 진행 중인 전사를 버린다. 결과는 [`RecordingSession::finish`] 가
    /// `Cancelled` 로 낸다.
    pub fn cancel(&self) {
        self.cancel.cancel();
        // 정지는 부른 스레드를 최대 2초 막을 수 있어(providers.md 「오디오 입력」) async 작업 안이면 블로킹 풀로
        // 넘기고 기다리지 않는다. 취소는 위 신호로 이미 끝났다.
        let source = Arc::clone(&self.source);
        match tokio::runtime::Handle::try_current() {
            Ok(rt) => drop(rt.spawn_blocking(move || source.stop())),
            Err(_) => source.stop(),
        }
    }

    /// 키를 뗐다. 처음 poll 될 때를 키를 뗀 시각으로 본다. 그 시각을 아는 쪽은 [`finish_at`](Self::finish_at).
    pub async fn finish(self) -> SessionOutput {
        self.finish_at(Instant::now()).await
    }

    /// 키를 `released_at` 에 뗐다. 꼬리 조각까지 전사하고 결과를 낸다. `released_at` 은 LLM 발화 예산과
    /// `stt_tail_ms` 의 기준이라, 단축키를 받은 순간 찍은 시각을 넘긴다(처리 작업이 늦게 돌아도 밀리지 않게).
    pub async fn finish_at(mut self, released_at: Instant) -> SessionOutput {
        let source = Arc::clone(&self.source);
        if let Err(e) = tokio::task::spawn_blocking(move || source.stop()).await
            && e.is_panic()
        {
            std::panic::resume_unwind(e.into_panic());
        }
        let pump = self
            .pump
            .take()
            .expect("finish_at consumes the session once");
        let (transcript, pipeline, last_end_ms, audio_error) = match pump.await {
            Ok(p) => {
                let (transcript, pipeline) = p.processor.finish(released_at).await;
                (transcript, pipeline, p.last_end_ms, p.error)
            }
            Err(_) => (
                Transcript::failed_without_output(),
                None,
                0,
                Some(AudioError::Stream("recording task failed".to_owned())),
            ),
        };
        let stt_tail_ms = u64::try_from(released_at.elapsed().as_millis()).unwrap_or(u64::MAX);
        tracing::info!(
            utterance = %self.id,
            chunks = transcript.chunks.len(),
            audio_ms = last_end_ms,
            stt_tail_ms,
            status = ?transcript.status,
            pipeline = pipeline.as_ref().map(PipelineRun::outcome_name),
            "recording finished"
        );
        self.finished = true;
        SessionOutput {
            id: self.id,
            released_at,
            transcript,
            audio_ms: last_end_ms,
            stt_tail_ms,
            input_device: self.source.input_device(),
            stt_settings: std::mem::take(&mut self.settings),
            audio_error,
            cancel: self.cancel.clone(),
            pipeline,
        }
    }
}

impl Drop for RecordingSession {
    fn drop(&mut self) {
        if !self.finished {
            self.cancel();
        }
    }
}

/// 조각을 받아 전사 큐에 넣는다. `stop` 뒤 남은 조각을 다 받거나, 취소되거나, 입력이 끊기면 끝난다.
async fn pump(source: Arc<dyn AudioSource>, processor: Processor, cancel: CancelToken) -> Pumped {
    let mut last_end_ms = 0;
    let mut error = None;
    loop {
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled() => break,
            next = source.next_chunk() => next,
        };
        match next {
            Ok(Some(chunk)) => {
                last_end_ms = last_end_ms.max(chunk.end_ms);
                processor.push(chunk);
            }
            Ok(None) => break,
            Err(e) => {
                tracing::warn!(error = %e, "audio input failed");
                error = Some(e);
                break;
            }
        }
    }
    Pumped {
        processor,
        last_end_ms,
        error,
    }
}

#[cfg(test)]
mod tests;
