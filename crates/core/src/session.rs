//! 녹음 세션: 녹음 한 번 = 발화 하나.

use std::sync::Arc;

use talkloft_store::UtteranceId;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::audio::{AudioError, AudioSource};
use crate::cancel::CancelToken;
use crate::chain::SttChain;
use crate::transcriber::{StreamingTranscriber, SttSettings, Transcript, TranscriptStatus};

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
    /// `finish_at` 이 결과를 냈다. 그 전에 버려지면 `Drop` 이 취소한다.
    finished: bool,
}

/// 녹음 작업이 끝났을 때 넘기는 것.
struct Pumped {
    transcriber: StreamingTranscriber,
    last_end_ms: u64,
    error: Option<AudioError>,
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
        let pump = tokio::spawn(pump(Arc::clone(&source), transcriber, cancel.clone()));
        Self {
            id,
            cancel,
            source,
            settings,
            pump: Some(pump),
            finished: false,
        }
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
        let (transcript, last_end_ms, audio_error) = match pump.await {
            Ok(p) => (p.transcriber.finish().await, p.last_end_ms, p.error),
            Err(_) => (
                Transcript::failed_without_output(),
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
async fn pump(
    source: Arc<dyn AudioSource>,
    transcriber: StreamingTranscriber,
    cancel: CancelToken,
) -> Pumped {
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
                transcriber.push(chunk);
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
        transcriber,
        last_end_ms,
        error,
    }
}

#[cfg(test)]
mod tests;
