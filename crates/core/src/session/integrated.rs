//! 녹음 세션의 통합 처리 길(D-74 「폴백」, relay.md 「녹음 세션」).
//!
//! 조각은 녹음 순서대로 릴레이 세션에 보내고 PCM 은 세션이 끝날 때까지 메모리에 둔다. 세션 열기·조각·`finish` 가운데
//! 하나라도 취소 밖의 오류면 릴레이 세션을 버리고(`cancel`, 최선 노력) 그 발화의 모든 조각을 기기의 STT 체인으로 처음부터
//! 전사한다. 조각에서 실패하면 녹음이 끝나기를 기다리지 않고 곧바로 단계별로 넘어가 남은 조각도 그쪽으로 보낸다.

use std::sync::Arc;

use talkloft_store::UtteranceId;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::audio::AudioChunk;
use crate::cancel::CancelToken;
use crate::chain::SttChain;
use crate::pipeline::{
    IntegratedPipeline, PipelineOutcome, PipelineResult, PipelineRun, PipelineSession, bounded,
};
use crate::provider::{ErrorKind, LimitHit, ProviderError};
use crate::sensitive::Sensitive;
use crate::transcriber::{
    ChunkTrace, StreamingTranscriber, SttSettings, Transcript, TranscriptStatus, WeakChunkTrace,
};

/// 통합 처리 작업 하나. 조각은 [`IntegratedRun::push`] 로 큐에 넣고, 작업이 순서대로 릴레이에 보낸다 — 녹음은 릴레이를
/// 기다리지 않는다.
pub(super) struct IntegratedRun {
    tx: mpsc::UnboundedSender<AudioChunk>,
    /// 켜면 릴레이 세션을 버리고 단계별로 넘어간다([`PipelineResult::ContextRemoved`]).
    abandon: CancelToken,
    released: oneshot::Sender<Instant>,
    worker: JoinHandle<(Transcript, PipelineRun)>,
    relay: String,
}

impl IntegratedRun {
    pub(super) fn start(
        pipeline: IntegratedPipeline,
        stt: Arc<SttChain>,
        settings: SttSettings,
        cancel: CancelToken,
        utterance: UtteranceId,
    ) -> (Self, watch::Receiver<bool>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let (released, released_rx) = oneshot::channel();
        let (warming_tx, warming_rx) = watch::channel(false);
        let relay = pipeline.provider.id().to_owned();
        let abandon = CancelToken::new();
        let worker = tokio::spawn(
            Worker {
                pipeline,
                stt,
                settings,
                cancel,
                abandon: abandon.clone(),
                utterance,
                warming: warming_tx,
                uploaded: Vec::new(),
                weak: Vec::new(),
            }
            .run(rx, released_rx),
        );
        (
            Self {
                tx,
                abandon,
                released,
                worker,
                relay,
            },
            warming_rx,
        )
    }

    pub(super) fn push(&self, chunk: AudioChunk) {
        let _ = self.tx.send(chunk);
    }

    pub(super) fn abandon_token(&self) -> CancelToken {
        self.abandon.clone()
    }

    pub(super) async fn finish(self, released_at: Instant) -> (Transcript, PipelineRun) {
        drop(self.tx);
        let _ = self.released.send(released_at);
        match self.worker.await {
            Ok(done) => done,
            // 작업이 패닉했다. 내용 없이 실패로 둔다.
            Err(_) => (
                Transcript::failed_without_output(),
                PipelineRun {
                    relay: self.relay,
                    result: PipelineResult::Fallback(ErrorKind::Unavailable),
                    limit: None,
                },
            ),
        }
    }
}

struct Worker {
    pipeline: IntegratedPipeline,
    stt: Arc<SttChain>,
    settings: SttSettings,
    cancel: CancelToken,
    abandon: CancelToken,
    utterance: UtteranceId,
    warming: watch::Sender<bool>,
    /// 지금까지 받은 조각 전부(약한 조각 포함, 녹음 순서). 폴백이 처음부터 전사할 때 쓴다. PCM 은 `Arc` 라 복사하지 않는다.
    uploaded: Vec<AudioChunk>,
    /// 올리지 않은 약한 조각(D-67). 릴레이가 처리하면 트레이스에 기기가 남긴다.
    weak: Vec<WeakChunkTrace>,
}

/// 조각을 어디로 보내는가.
enum Route {
    Relay(Box<dyn PipelineSession>),
    /// 단계별로 넘어갔다. 그 까닭.
    Steps(StreamingTranscriber, Reason),
}

/// 단계별로 넘어간 까닭.
#[derive(Clone, Copy)]
enum Reason {
    Failed(ErrorKind, Option<LimitHit>),
    ContextRemoved,
}

impl Reason {
    fn of(error: &ProviderError) -> Self {
        Self::Failed(error.kind(), error.limit_hit())
    }
}

impl Worker {
    async fn run(
        mut self,
        mut rx: mpsc::UnboundedReceiver<AudioChunk>,
        released: oneshot::Receiver<Instant>,
    ) -> (Transcript, PipelineRun) {
        let child = self.cancel.child();
        let opened = bounded(
            self.pipeline.timeouts.request,
            &self.cancel,
            &child,
            self.pipeline
                .provider
                .open(self.pipeline.start.clone(), child.clone()),
        )
        .await;
        let mut route = match opened {
            Ok(session) => {
                // 첫 조각(최대 12초)의 답까지 기다리지 않고 「모델을 올리는 중」을 켠다.
                self.warming.send_replace(session.warming());
                Route::Relay(session)
            }
            Err(ProviderError::Cancelled) => return self.cancelled(),
            Err(e) => self.fall_back(Reason::of(&e), &e, "open"),
        };
        let mut sent = 0_u32;
        loop {
            let relaying = matches!(route, Route::Relay(_));
            let next = tokio::select! {
                biased;
                _ = self.cancel.cancelled() => None,
                () = self.abandon.cancelled(), if relaying => {
                    route = self.abandon_relay(route);
                    continue;
                }
                next = rx.recv() => next,
            };
            let Some(chunk) = next else { break };
            match &mut route {
                Route::Steps(transcriber, _) => transcriber.push(chunk),
                Route::Relay(session) => {
                    self.uploaded.push(chunk.clone());
                    if let Some(weak) = chunk.weak {
                        // 말소리가 아닌 조각은 올리지 않는다(D-67). 단계별과 같은 조각 경계다.
                        self.weak.push(WeakChunkTrace {
                            start_ms: chunk.start_ms,
                            end_ms: chunk.end_ms,
                            weak,
                        });
                        continue;
                    }
                    let child = self.cancel.child();
                    let acked = bounded(
                        self.pipeline.timeouts.request,
                        &self.cancel,
                        &child,
                        session.chunk(&chunk, child.clone()),
                    )
                    .await;
                    match acked {
                        Ok(ack) => {
                            sent += 1;
                            self.warming.send_replace(ack.warming);
                        }
                        Err(ProviderError::Cancelled) => {
                            session.cancel();
                            return self.cancelled();
                        }
                        Err(e) => {
                            session.cancel();
                            route = self.fall_back(Reason::of(&e), &e, "chunk");
                        }
                    }
                }
            }
        }
        if self.cancel.is_cancelled() {
            if let Route::Relay(session) = &mut route {
                session.cancel();
            }
            return self.cancelled();
        }
        // 키를 떼기 직전에 맥락을 뺐으면 `finish` 를 보내지 않는다.
        if self.abandon.is_cancelled() && matches!(route, Route::Relay(_)) {
            route = self.abandon_relay(route);
        }
        let released_at = match released.await {
            Ok(at) => at,
            // 세션이 끝내지 않고 버려졌다(`Drop` 이 취소한다).
            Err(_) => {
                if let Route::Relay(session) = &mut route {
                    session.cancel();
                }
                return self.cancelled();
            }
        };
        match route {
            Route::Steps(transcriber, reason) => self.steps_result(transcriber, reason).await,
            Route::Relay(mut session) => {
                let child = self.cancel.child();
                let finished = bounded(
                    self.pipeline.timeouts.finish,
                    &self.cancel,
                    &child,
                    session.finish(released_at, child.clone()),
                )
                .await
                .and_then(|outcome| {
                    // 올린 조각마다 결과가 하나여야 한다. 다르면 릴레이의 결과를 믿지 않는다.
                    if outcome.trace.chunks.len() == sent as usize {
                        Ok(outcome)
                    } else {
                        Err(ProviderError::invalid_output("chunk count mismatch"))
                    }
                });
                self.warming.send_replace(false);
                match finished {
                    Ok(outcome) => self.integrated(outcome),
                    Err(ProviderError::Cancelled) => {
                        session.cancel();
                        self.cancelled()
                    }
                    Err(e) => {
                        session.cancel();
                        let Route::Steps(transcriber, reason) =
                            self.fall_back(Reason::of(&e), &e, "finish")
                        else {
                            unreachable!("fall_back always routes to steps")
                        };
                        self.steps_result(transcriber, reason).await
                    }
                }
            }
        }
    }

    /// 맥락을 뺐다: 릴레이 세션을 버리고 단계별로 넘어간다. 이미 단계별이면 그대로다.
    fn abandon_relay(&mut self, route: Route) -> Route {
        match route {
            Route::Relay(mut session) => {
                session.cancel();
                tracing::info!(
                    utterance = %self.utterance,
                    relay = self.pipeline.provider.id(),
                    chunks = self.uploaded.len(),
                    "selection context removed; transcribing in steps from the start"
                );
                self.steps_from_start(Reason::ContextRemoved)
            }
            steps => steps,
        }
    }

    /// 릴레이를 버리고 단계별로 넘어간다. 지금까지 받은 조각을 처음부터 넣는다.
    fn fall_back(&mut self, reason: Reason, error: &ProviderError, stage: &'static str) -> Route {
        // 오류 설명은 메타데이터뿐이다(ProviderError 의 약속).
        tracing::warn!(
            utterance = %self.utterance,
            relay = self.pipeline.provider.id(),
            stage,
            error = %error,
            chunks = self.uploaded.len(),
            "integrated pipeline failed; transcribing in steps from the start"
        );
        self.steps_from_start(reason)
    }

    fn steps_from_start(&mut self, reason: Reason) -> Route {
        self.warming.send_replace(false);
        let transcriber = StreamingTranscriber::start(
            Arc::clone(&self.stt),
            self.settings.clone(),
            self.cancel.clone(),
        );
        for chunk in self.uploaded.drain(..) {
            transcriber.push(chunk);
        }
        self.weak.clear();
        Route::Steps(transcriber, reason)
    }

    async fn steps_result(
        &self,
        transcriber: StreamingTranscriber,
        reason: Reason,
    ) -> (Transcript, PipelineRun) {
        let transcript = transcriber.finish().await;
        let (result, limit) = match reason {
            _ if transcript.status == TranscriptStatus::Cancelled => {
                (PipelineResult::Cancelled, None)
            }
            Reason::Failed(kind, limit) => (PipelineResult::Fallback(kind), limit),
            Reason::ContextRemoved => (PipelineResult::ContextRemoved, None),
        };
        let run = PipelineRun {
            limit,
            ..self.run_of(result)
        };
        (transcript, run)
    }

    fn cancelled(&self) -> (Transcript, PipelineRun) {
        self.warming.send_replace(false);
        (
            Transcript::empty(TranscriptStatus::Cancelled),
            self.run_of(PipelineResult::Cancelled),
        )
    }

    /// 릴레이의 결과를 기기의 전사 꼴로 옮긴다. 조각 시각은 기기가 안다.
    fn integrated(&self, outcome: PipelineOutcome) -> (Transcript, PipelineRun) {
        let mut transcript = Transcript::empty(TranscriptStatus::Complete);
        let spoken = self.uploaded.iter().filter(|c| c.weak.is_none());
        let mut joined = String::new();
        for (chunk, record) in spoken.zip(&outcome.trace.chunks) {
            let context_prompt = (!joined.is_empty()).then(|| Sensitive::new(joined.clone()));
            let text = record.text.expose().trim();
            if !text.is_empty() {
                if !joined.is_empty() {
                    joined.push(' ');
                }
                joined.push_str(text);
            }
            transcript.chunks.push(ChunkTrace {
                start_ms: chunk.start_ms,
                end_ms: chunk.end_ms,
                context_prompt,
                text: Sensitive::from(text),
                stt_ms: record.stt_ms,
                provider: record.upstream.clone(),
                model: record.model.clone(),
            });
        }
        if let Some(last) = outcome.trace.chunks.last() {
            transcript.provider = Some(last.upstream.clone());
            transcript.model = Some(last.model.clone());
            // 릴레이는 기기와 같은 순서(맥락 용어 → 사전 용어)로 앞에서부터 싣는다. 실은 수만큼이 실은 목록이다.
            let (vocabulary, _) = self
                .settings
                .context_terms
                .ahead_of(self.settings.vocabulary.expose());
            transcript.vocabulary = vocabulary.into_iter().take(last.vocabulary_sent).collect();
        }
        transcript.language = self.settings.language.clone();
        // 결과의 원문이 원본이다. 조각 글을 이은 것과 같아야 하지만 다시 만들지 않는다.
        transcript.text = outcome.raw_text.clone();
        transcript.weak_chunks = self.weak.clone();
        tracing::info!(
            utterance = %self.utterance,
            relay = self.pipeline.provider.id(),
            chunks = transcript.chunks.len(),
            status = ?outcome.status,
            "integrated pipeline finished"
        );
        (
            transcript,
            self.run_of(PipelineResult::Integrated(Box::new(outcome))),
        )
    }

    fn run_of(&self, result: PipelineResult) -> PipelineRun {
        PipelineRun {
            relay: self.pipeline.provider.id().to_owned(),
            result,
            limit: None,
        }
    }
}

#[cfg(test)]
mod tests;
