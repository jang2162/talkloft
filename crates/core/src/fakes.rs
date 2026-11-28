//! 시험용 가짜 제공자. 정해진 응답·지연·오류를 낸다. 시간은 tokio 시계를 따르므로
//! `start_paused` 시험에서 결정적이다.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::Notify;

use crate::audio::{AudioChunk, AudioError, AudioSource};
use crate::cancel::CancelToken;
use crate::llm::{LlmCapabilities, LlmProvider, LlmRequest, LlmResult};
use crate::provider::ProviderError;
use crate::sensitive::Sensitive;
use crate::stt::{SttCapabilities, SttProvider, SttRequest, SttResult};

/// 한 번의 호출에 대한 각본.
#[derive(Clone)]
pub struct Step {
    pub delay: Duration,
    pub result: Result<String, ProviderError>,
    /// STT 각본 전용: 제공자가 용어 목록 덤프를 지웠다고 알린다(`SttResult::vocabulary_echo_removed`).
    pub vocabulary_echo_removed: bool,
}

impl Step {
    pub fn ok(text: &str, delay_ms: u64) -> Self {
        Self {
            delay: Duration::from_millis(delay_ms),
            result: Ok(text.to_owned()),
            vocabulary_echo_removed: false,
        }
    }

    /// 제공자가 받아쓴 텍스트에서 용어 목록 덤프를 지운 STT 결과(D-43). `text` 는 지운 뒤의 텍스트다.
    pub fn ok_echo_removed(text: &str, delay_ms: u64) -> Self {
        Self {
            vocabulary_echo_removed: true,
            ..Self::ok(text, delay_ms)
        }
    }

    pub fn err(error: ProviderError, delay_ms: u64) -> Self {
        Self {
            delay: Duration::from_millis(delay_ms),
            result: Err(error),
            vocabulary_echo_removed: false,
        }
    }
}

/// 각본을 순서대로 쓰고, 마지막 각본은 계속 되풀이한다.
struct Script {
    steps: Mutex<VecDeque<Step>>,
}

impl Script {
    fn new(steps: Vec<Step>) -> Self {
        assert!(!steps.is_empty());
        Self {
            steps: Mutex::new(steps.into()),
        }
    }

    fn next(&self) -> Step {
        let mut steps = self.steps.lock().unwrap();
        if steps.len() > 1 {
            steps.pop_front().unwrap()
        } else {
            steps.front().cloned().unwrap()
        }
    }
}

/// 각본의 지연만큼 기다리다가, 그 사이 취소되면 `Cancelled` 를 낸다.
async fn play(step: Step, cancel: &CancelToken) -> Result<String, ProviderError> {
    tokio::select! {
        _ = cancel.cancelled() => Err(ProviderError::Cancelled),
        _ = tokio::time::sleep(step.delay) => step.result,
    }
}

/// 마지막으로 받은 취소 토큰. 체인이 취소 때 future 를 버리므로, 제공자가 신호를 받았는지는
/// 토큰 상태로 본다(실제 구현은 블로킹 작업에서 이 토큰을 폴링한다).
#[derive(Default)]
pub struct SeenToken(Mutex<Option<CancelToken>>);

impl SeenToken {
    fn set(&self, token: &CancelToken) {
        *self.0.lock().unwrap() = Some(token.clone());
    }

    pub fn is_cancelled(&self) -> bool {
        self.0
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(CancelToken::is_cancelled)
    }
}

pub struct FakeLlm {
    id: String,
    script: Script,
    pub calls: AtomicUsize,
    pub token: SeenToken,
    /// 받은 요청의 user 메시지(마지막 것).
    pub last_user: Mutex<Option<String>>,
    /// 받은 요청의 system 프롬프트(마지막 것).
    pub last_system: Mutex<Option<String>>,
    /// `false` 면 요청을 만들지 않는 제공자(키 없음)처럼 [`LlmProvider::request_params`] 가 `None` 이다.
    sends_request: bool,
}

impl FakeLlm {
    pub fn new(id: &str, steps: Vec<Step>) -> Arc<Self> {
        Self::build(id, steps, true)
    }

    /// 요청을 보내지 않고 실패하는 제공자(키 없음 등).
    pub fn without_request(id: &str, steps: Vec<Step>) -> Arc<Self> {
        Self::build(id, steps, false)
    }

    fn build(id: &str, steps: Vec<Step>, sends_request: bool) -> Arc<Self> {
        Arc::new(Self {
            id: id.to_owned(),
            script: Script::new(steps),
            calls: AtomicUsize::new(0),
            token: SeenToken::default(),
            last_user: Mutex::new(None),
            last_system: Mutex::new(None),
            sends_request,
        })
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl LlmProvider for FakeLlm {
    fn id(&self) -> &str {
        &self.id
    }

    fn capabilities(&self) -> LlmCapabilities {
        LlmCapabilities::default()
    }

    /// `sent_by` 로 이 값이 트레이스가 아니라 제공자에게서 왔음을 시험이 확인한다.
    fn request_params(&self, req: &LlmRequest) -> Option<serde_json::Value> {
        self.sends_request.then(|| {
            serde_json::json!({
                "sent_by": self.id,
                "max_tokens": req.max_output_tokens,
                "temperature": req.temperature,
            })
        })
    }

    async fn complete(
        &self,
        req: LlmRequest,
        cancel: CancelToken,
    ) -> Result<LlmResult, ProviderError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        *self.last_user.lock().unwrap() = req.messages.last().map(|m| m.content.expose().clone());
        *self.last_system.lock().unwrap() = Some(req.system.expose().clone());
        let step = self.script.next();
        let delay = step.delay;
        self.token.set(&cancel);
        let text = play(step, &cancel).await?;
        Ok(LlmResult {
            text: Sensitive::new(text),
            model: format!("{}-model", self.id),
            input_tokens: Some(10),
            output_tokens: Some(5),
            elapsed: delay,
        })
    }
}

pub struct FakeStt {
    id: String,
    script: Script,
    caps: SttCapabilities,
    pub calls: AtomicUsize,
    pub token: SeenToken,
    /// 받은 요청들(문맥·용어 확인용).
    pub requests: Mutex<Vec<SttRequest>>,
    /// [`SttProvider::vocabulary_sent`] 가 알릴 수(앞의 일부만 싣는 원격 제공자 흉내, D-55).
    vocabulary_sent: Option<usize>,
}

impl FakeStt {
    pub fn new(id: &str, steps: Vec<Step>) -> Arc<Self> {
        Self::with_caps(
            id,
            steps,
            SttCapabilities {
                vocabulary: true,
                context_prompt: true,
                audio_leaves_device: false,
            },
        )
    }

    pub fn with_caps(id: &str, steps: Vec<Step>, caps: SttCapabilities) -> Arc<Self> {
        Arc::new(Self {
            id: id.to_owned(),
            script: Script::new(steps),
            caps,
            calls: AtomicUsize::new(0),
            token: SeenToken::default(),
            requests: Mutex::new(Vec::new()),
            vocabulary_sent: None,
        })
    }

    /// 용어를 앞에서 `sent` 개만 싣는다고 알리는 제공자.
    pub fn sending_vocabulary(id: &str, steps: Vec<Step>, sent: usize) -> Arc<Self> {
        let mut fake = Arc::into_inner(Self::new(id, steps)).expect("방금 만든 Arc");
        fake.vocabulary_sent = Some(sent);
        Arc::new(fake)
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    pub fn context_prompts(&self) -> Vec<Option<String>> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.context_prompt.as_ref().map(|p| p.expose().clone()))
            .collect()
    }
}

#[async_trait]
impl SttProvider for FakeStt {
    fn id(&self) -> &str {
        &self.id
    }

    fn capabilities(&self) -> SttCapabilities {
        self.caps
    }

    fn vocabulary_sent(&self, _req: &SttRequest) -> Option<usize> {
        self.vocabulary_sent
    }

    async fn transcribe(
        &self,
        req: SttRequest,
        cancel: CancelToken,
    ) -> Result<SttResult, ProviderError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let language = req.language.clone();
        self.requests.lock().unwrap().push(req);
        let step = self.script.next();
        let delay = step.delay;
        let vocabulary_echo_removed = step.vocabulary_echo_removed;
        self.token.set(&cancel);
        let text = play(step, &cancel).await?;
        Ok(SttResult {
            text: Sensitive::new(text),
            language,
            elapsed: delay,
            model: format!("{}-model", self.id),
            revision: Some("rev-abc".to_owned()),
            quant: Some("q8_0".to_owned()),
            sha256_prefix: Some("0123456789ab".to_owned()),
            device: Some("gpu".to_owned()),
            vocabulary_echo_removed,
        })
    }
}

/// 미리 정한 조각을 정한 시각에 내는 오디오 입력. `stop` 전에는 남은 조각을 다 내도 끝나지 않는다.
pub struct FakeAudio {
    chunks: Mutex<VecDeque<(Duration, AudioChunk)>>,
    stopped: AtomicBool,
    stop_notify: Notify,
    pub stop_calls: AtomicUsize,
}

impl FakeAudio {
    /// `(조각이 나오기까지 기다릴 시간, 시작 ms, 끝 ms)` 목록.
    pub fn new(chunks: &[(u64, u64, u64)]) -> Arc<Self> {
        let chunks: Vec<_> = chunks.iter().map(|&(w, s, e)| (w, s, e, None)).collect();
        Self::with_weak(&chunks)
    }

    /// [`FakeAudio::new`] 에 조각마다 약한 조각 판정(D-67)을 더한 것.
    pub fn with_weak(chunks: &[(u64, u64, u64, Option<crate::audio::WeakChunk>)]) -> Arc<Self> {
        let chunks = chunks
            .iter()
            .map(|&(wait_ms, start_ms, end_ms, weak)| {
                let samples = ((end_ms - start_ms) * 16) as usize;
                (
                    Duration::from_millis(wait_ms),
                    AudioChunk {
                        pcm: vec![0.0_f32; samples].into(),
                        start_ms,
                        end_ms,
                        weak,
                    },
                )
            })
            .collect();
        Arc::new(Self {
            chunks: Mutex::new(chunks),
            stopped: AtomicBool::new(false),
            stop_notify: Notify::new(),
            stop_calls: AtomicUsize::new(0),
        })
    }
}

#[async_trait]
impl AudioSource for FakeAudio {
    fn input_device(&self) -> Option<String> {
        Some("Fake Mic".to_owned())
    }

    async fn next_chunk(&self) -> Result<Option<AudioChunk>, AudioError> {
        let next = self.chunks.lock().unwrap().pop_front();
        match next {
            Some((wait, chunk)) => {
                tokio::time::sleep(wait).await;
                Ok(Some(chunk))
            }
            None => {
                // 녹음 중이면 키를 뗄 때까지 다음 조각이 없다.
                let notified = self.stop_notify.notified();
                if !self.stopped.load(Ordering::SeqCst) {
                    notified.await;
                }
                Ok(None)
            }
        }
    }

    fn stop(&self) {
        self.stop_calls.fetch_add(1, Ordering::SeqCst);
        self.stopped.store(true, Ordering::SeqCst);
        self.stop_notify.notify_waiters();
    }
}

/// 각본대로 답하는 가짜 릴레이(D-74). 세션 열기·조각(올린 순서)·`finish` 마다 지연과 결과를 정한다. 조각 결과가 모자라면
/// 성공이다. `finish` 가 성공이면 받은 조각마다 `"<n>번"` 글을 이은 결과를 낸다(`outcome` 으로 바꿀 수 있다).
pub struct FakePipeline {
    pub open: Step,
    pub chunks: Vec<Step>,
    pub finish: Step,
    /// `finish` 결과를 이 값으로 낸다. `None` 이면 받은 조각으로 만든다.
    pub outcome: Mutex<Option<crate::pipeline::PipelineOutcome>>,
    pub opened: AtomicUsize,
    /// 받은 조각의 시작 시각(ms), 받은 순서.
    pub received: Mutex<Vec<u64>>,
    pub finished: AtomicUsize,
    pub cancelled: AtomicUsize,
    pub warming: AtomicBool,
    /// 세션을 연 답의 `warming`(`PipelineSession::warming`).
    pub opened_warming: AtomicBool,
}

impl FakePipeline {
    pub fn new() -> Self {
        Self {
            open: Step::ok("", 10),
            chunks: Vec::new(),
            finish: Step::ok("", 100),
            outcome: Mutex::new(None),
            opened: AtomicUsize::new(0),
            received: Mutex::new(Vec::new()),
            finished: AtomicUsize::new(0),
            cancelled: AtomicUsize::new(0),
            warming: AtomicBool::new(false),
            opened_warming: AtomicBool::new(false),
        }
    }

    pub fn received(&self) -> Vec<u64> {
        self.received.lock().unwrap().clone()
    }

    /// 조각 `n` 개를 정리한 결과(글은 `"<i>번"`, 정리는 끝에 `.`).
    pub fn outcome_for(n: usize) -> crate::pipeline::PipelineOutcome {
        use crate::pipeline::{PipelineChunk, PipelineOutcome, PipelineStatus, PipelineTrace};
        let chunks: Vec<PipelineChunk> = (0..n)
            .map(|i| PipelineChunk {
                upstream: "gpu".to_owned(),
                model: "relay-stt".to_owned(),
                stt_ms: 50,
                vocabulary_sent: 1,
                text: Sensitive::new(format!("{i}번")),
            })
            .collect();
        let raw = chunks
            .iter()
            .map(|c| c.text.expose().clone())
            .collect::<Vec<_>>()
            .join(" ");
        PipelineOutcome {
            raw_text: Sensitive::new(raw.clone()),
            replaced_text: Sensitive::new(raw.clone()),
            final_text: Sensitive::new(format!("{raw}.")),
            status: PipelineStatus::Ok,
            trace: PipelineTrace {
                chunks,
                llm_provider: Some("gpu-llm".to_owned()),
                llm_model: Some("relay-llm".to_owned()),
                llm_ms: Some(300),
                prompt_version_id: Some("pv-relay".to_owned()),
                ..PipelineTrace::default()
            },
        }
    }
}

#[async_trait]
impl crate::pipeline::PipelineProvider for Arc<FakePipeline> {
    fn id(&self) -> &str {
        "home"
    }

    async fn open(
        &self,
        _start: crate::pipeline::PipelineStart,
        cancel: CancelToken,
    ) -> Result<Box<dyn crate::pipeline::PipelineSession>, ProviderError> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        play(self.open.clone(), &cancel).await?;
        Ok(Box::new(FakePipelineSession(Arc::clone(self))))
    }
}

struct FakePipelineSession(Arc<FakePipeline>);

#[async_trait]
impl crate::pipeline::PipelineSession for FakePipelineSession {
    async fn chunk(
        &mut self,
        chunk: &AudioChunk,
        cancel: CancelToken,
    ) -> Result<crate::pipeline::ChunkAck, ProviderError> {
        let n = self.0.received.lock().unwrap().len();
        let step = self
            .0
            .chunks
            .get(n)
            .cloned()
            .unwrap_or_else(|| Step::ok("", 5));
        play(step, &cancel).await?;
        self.0.received.lock().unwrap().push(chunk.start_ms);
        Ok(crate::pipeline::ChunkAck {
            transcribed: u32::try_from(n + 1).unwrap(),
            warming: self.0.warming.load(Ordering::SeqCst),
        })
    }

    async fn finish(
        &mut self,
        _released_at: tokio::time::Instant,
        cancel: CancelToken,
    ) -> Result<crate::pipeline::PipelineOutcome, ProviderError> {
        self.0.finished.fetch_add(1, Ordering::SeqCst);
        play(self.0.finish.clone(), &cancel).await?;
        let preset = self.0.outcome.lock().unwrap().clone();
        Ok(preset.unwrap_or_else(|| FakePipeline::outcome_for(self.0.received().len())))
    }

    fn cancel(&mut self) {
        self.0.cancelled.fetch_add(1, Ordering::SeqCst);
    }

    fn warming(&self) -> bool {
        self.0.opened_warming.load(Ordering::SeqCst)
    }
}
