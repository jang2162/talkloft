//! 통합 처리 세션(D-74 「통합 처리의 계약」). 세션은 메모리에만 있고 `finish`·`cancel` 이나 마지막 요청 뒤
//! [`SessionSettings::idle`](60초)가 지나면 버린다 — 조각 오디오·글·설정 묶음이 함께 사라진다.
//!
//! 처리는 core 코드 그대로다: 조각은 [`StreamingTranscriber`](앞 조각 문맥, 실패한 칸 건너뛰기, 앞 문맥 되풀이 지우기)가
//! 업스트림 STT 묶음([`SttChain`])으로 전사하고, `finish` 에서 [`Replacer`] 로 치환한 뒤 [`clean_when_ready`] 로
//! 정리한다(짧은 발화 건너뛰기, 준비 운전 기다림 D-60, 칸마다 출력 검사 D-12, 끝에 `raw`). 받아쓴 글·사전·지시문은
//! `Sensitive` 로만 지나고 로그에는 ID·수·시간만 남는다.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use talkloft_core::preview::clean_when_ready;
use talkloft_core::{
    AttemptOutcome, AudioChunk, CancelToken, ChainEntry, Cleaner, ContextTerms, LlmChain,
    LlmOutput, LlmProvider, PromptVersionSource, ProviderError, Replacer, Sensitive,
    StreamingTranscriber, SttCapabilities, SttChain, SttProvider, SttRequest, SttResult,
    SttSettings, TranscriptStatus, async_trait,
};
use talkloft_relay_proto::{
    AttemptRecord, ChunkAck, ChunkRecord, ErrorCode, FinishRequest, OpenSession, OutcomeStatus,
    OutcomeTrace, PROTOCOL_VERSION, PipelineOutcome, SessionOpened,
};
use tokio::time::Instant;

use crate::auth::Caller;
use crate::bundle::{Bundle, BundleError, WireBundle};
use crate::http::ApiError;
use crate::limits::{Allowance, Gate, Slot};
use crate::upstream::{LlmUpstream, Upstreams};
use crate::usage::{
    Delivered, LastTokens, Meter, MeteredLlm, MeteredStt, Tokens, UsageSink, audio_ms,
};

/// 로그 target. 세션마다 열기·끝 두 줄(내용 없음).
pub const SESSION_LOG_TARGET: &str = "talkloft_relay::session";

/// 조각 하나에 풀어 낼 오디오의 상한(밀리초). 기기의 조각 상한(`vad.max_chunk_ms`, 기본 12초)에 여유를 둔 판단값이다.
/// 넘는 조각은 `too_large` 다 — 2 MiB 본문 상한만으로는 낮은 비트율에서 수십 분짜리 PCM 을 풀 수 있다.
pub const MAX_CHUNK_AUDIO_MS: u64 = 30_000;

/// 동시에 열린 세션 상한(릴레이 전체). 세션 하나는 조각 PCM 이 전사 큐에 쌓이는 동안 메모리를 쥔다 — 발화 상한 10분이면
/// f32 PCM 약 38 MB 라 32개면 가장 나쁜 경우 약 1.2 GB 다. 사람 몇이 쓰는 자기 서버에는 넉넉하다. 판단값이다.
pub const MAX_SESSIONS: usize = 32;

/// 기기 하나((계정, 기기) 쌍)가 동시에 열 수 있는 세션 수. 기기는 발화 하나씩 처리하지만 앞 발화의 `finish` 와 다음 녹음,
/// 다시 처리·플레이그라운드 녹음이 겹칠 수 있어 4로 둔다. 판단값이다.
pub const MAX_SESSIONS_PER_DEVICE: usize = 4;

/// 세션 하나의 조각 수 상한. VAD 는 쉼에서 자르므로 조각이 1초 안팎으로 짧을 수 있다 — 아래 오디오 상한(10분)을 1초
/// 조각으로 채워도 넘지 않는 600개. 판단값이다.
pub const MAX_CHUNKS_PER_SESSION: u32 = 600;

/// 세션 하나의 오디오 총길이 상한(밀리초). 받아쓰기 한 발화로 10분은 넉넉하다(앱의 조각 PCM 도 세션 동안 메모리에
/// 있다, 1분에 약 3.8 MB). 판단값이다.
pub const MAX_SESSION_AUDIO_MS: u64 = 600_000;

#[derive(Clone, Copy, Debug)]
pub struct SessionSettings {
    /// 마지막 요청 뒤 이만큼 아무 요청이 없으면 버린다.
    pub idle: Duration,
    /// 버릴 세션을 찾는 간격.
    pub sweep_every: Duration,
    /// 조각 하나의 오디오 상한(밀리초).
    pub max_chunk_ms: u64,
    /// 동시에 열린 세션 상한(전체·기기마다). 넘으면 429 `too_large`.
    pub max_sessions: usize,
    pub max_sessions_per_device: usize,
    /// 세션 하나의 조각 수·오디오 총길이 상한. 넘으면 413 `too_large`.
    pub max_chunks: u32,
    pub max_session_audio_ms: u64,
}

impl Default for SessionSettings {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(talkloft_relay_proto::SESSION_IDLE_SECS),
            sweep_every: Duration::from_secs(5),
            max_chunk_ms: MAX_CHUNK_AUDIO_MS,
            max_sessions: MAX_SESSIONS,
            max_sessions_per_device: MAX_SESSIONS_PER_DEVICE,
            max_chunks: MAX_CHUNKS_PER_SESSION,
            max_session_audio_ms: MAX_SESSION_AUDIO_MS,
        }
    }
}

/// 진행 중인 세션들과 준비 운전.
#[derive(Default)]
pub struct Sessions {
    map: Mutex<HashMap<String, Arc<Session>>>,
    pub(crate) gate: Gate,
}

pub struct Session {
    pub id: String,
    /// 이 세션을 연 기기. 다른 기기는 이 세션에 닿지 못한다(없는 세션처럼 404).
    pub owner: Caller,
    last_seen: Mutex<Instant>,
    cancel: CancelToken,
    /// 이 세션이 기다릴 준비 운전(정리 체인 맨 앞이 준비 운전 대상일 때).
    warm: Option<CancelToken>,
    progress: Arc<Progress>,
    meter: Meter,
    /// 이용량을 적었거나, 적지 않기로 했다. 한 세션은 한 번만 적는다.
    settled: AtomicBool,
    /// 계정의 동시 처리 한 자리.
    _slot: Slot,
    inner: tokio::sync::Mutex<Inner>,
}

struct Inner {
    transcriber: Option<StreamingTranscriber>,
    /// 받은 순번마다 그때의 답. 같은 순번을 다시 받으면 이것을 그대로 돌려준다.
    acks: Vec<ChunkAck>,
    /// 지금까지 받은 오디오 길이(조각 시각을 매긴다).
    audio_ms: u64,
    replacer: Replacer,
    cleaner: Cleaner,
    llm_chain: LlmChain,
    /// 정리 결과의 토큰 수(이용량).
    llm_tokens: LastTokens,
    /// 연 때의 STT·LLM 업스트림 순서와 꺼졌는지(시도 목록의 `skipped_down`).
    stt_order: Vec<(String, bool)>,
    llm_order: Vec<(String, bool)>,
    finished: bool,
}

/// 전사를 마친 조각 수·길이와 조각마다 실은 용어 수. STT 칸 하나가 성공할 때마다 한 번 센다(체인은 성공한 칸에서 멈추므로
/// 조각마다 한 번이다).
#[derive(Default)]
struct Progress {
    transcribed: AtomicU32,
    audio_ms: AtomicU64,
    vocabulary_sent: Mutex<Vec<u32>>,
}

impl Progress {
    fn transcribed(&self) -> u32 {
        self.transcribed.load(Ordering::SeqCst)
    }

    fn record(&self, vocabulary_sent: usize, audio_ms: u64) {
        self.audio_ms.fetch_add(audio_ms, Ordering::SeqCst);
        self.vocabulary_sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(u32::try_from(vocabulary_sent).unwrap_or(u32::MAX));
        self.transcribed.fetch_add(1, Ordering::SeqCst);
    }
}

/// 업스트림 STT 제공자를 감싸 전사를 마친 조각을 센다. 나머지는 그대로 넘긴다.
struct Counted {
    inner: Arc<dyn SttProvider>,
    progress: Arc<Progress>,
}

#[async_trait]
impl SttProvider for Counted {
    fn id(&self) -> &str {
        self.inner.id()
    }

    fn capabilities(&self) -> SttCapabilities {
        self.inner.capabilities()
    }

    async fn transcribe(
        &self,
        req: SttRequest,
        cancel: CancelToken,
    ) -> Result<SttResult, ProviderError> {
        let sent = self
            .inner
            .vocabulary_sent(&req)
            .unwrap_or(req.vocabulary.len())
            .min(req.vocabulary.len());
        let audio_ms = audio_ms(&req);
        let result = self.inner.transcribe(req, cancel).await;
        if result.is_ok() {
            self.progress.record(sent, audio_ms);
        }
        result
    }

    fn vocabulary_sent(&self, req: &SttRequest) -> Option<usize> {
        self.inner.vocabulary_sent(req)
    }
}

impl Session {
    fn touch(&self) {
        *self
            .last_seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    fn idle_for(&self) -> Duration {
        self.last_seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed()
    }

    fn warming(&self) -> bool {
        self.warm.as_ref().is_some_and(|done| !done.is_cancelled())
    }

    /// 이용량을 적는다(D-99): 전사를 마친 조각의 길이와 결과로 쓴 정리 한 번의 토큰. 이미 적었으면 아무것도 하지 않는다.
    fn settle(&self, tokens: Tokens) {
        if !self.settled.swap(true, Ordering::SeqCst) {
            self.meter.delivered(Delivered {
                utterances: 1,
                audio_ms: self.progress.audio_ms.load(Ordering::SeqCst),
                tokens,
                ..Delivered::default()
            });
        }
    }

    /// 끝까지 가지 않은 세션(취소, 방치, 서버 멈춤). 이미 전사한 만큼 적고, 전사한 것이 없으면 적지 않는다.
    fn settle_abandoned(&self) {
        if self.progress.transcribed() > 0 {
            self.settle(Tokens::default());
        }
    }
}

impl Sessions {
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Session>>> {
        self.map.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 그 기기가 연 세션. 없거나 다른 기기의 것이면 `not_found`.
    pub fn get(&self, id: &str, caller: &Caller) -> Result<Arc<Session>, ApiError> {
        self.lock()
            .get(id)
            .filter(|s| s.owner == *caller)
            .cloned()
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "no such session"))
    }

    fn remove(&self, id: &str) -> Option<Arc<Session>> {
        let session = self.lock().remove(id);
        if let Some(session) = &session {
            session.cancel.cancel();
            session.settle_abandoned();
        }
        session
    }

    /// 열린 세션을 모두 버린다. 서버가 멈출 때 부른다.
    pub fn close_all(&self) {
        let open: Vec<String> = self.lock().keys().cloned().collect();
        for id in &open {
            self.remove(id);
        }
    }

    /// 마지막 요청 뒤 `idle` 이 지난 세션을 버린다. 버린 수.
    pub fn sweep(&self, idle: Duration) -> usize {
        let expired: Vec<String> = self
            .lock()
            .iter()
            .filter(|(_, s)| s.idle_for() >= idle)
            .map(|(id, _)| id.clone())
            .collect();
        for id in &expired {
            if self.remove(id).is_some() {
                tracing::info!(target: SESSION_LOG_TARGET, session = %id, "session expired");
            }
        }
        expired.len()
    }

    /// 세션을 연다. 살아 있는 STT 업스트림이 없으면(정리를 하는 프로필이면 LLM 도) `no_upstream` 이다.
    pub fn open(
        &self,
        upstreams: Arc<Upstreams>,
        caller: &Caller,
        request: OpenSession,
        limits: &SessionSettings,
        usage: &Arc<dyn UsageSink>,
        allowed: &Allowance,
    ) -> Result<SessionOpened, ApiError> {
        // 묶음을 풀고 전사를 띄우기 전에 한 번 본다. 넣을 때 잠근 채로 다시 본다(동시에 연 요청이 함께 지나가지 않게).
        self.check_room(&self.lock(), caller, limits)?;
        let bundle = Bundle::from_wire(&request.bundle).map_err(|e| match e {
            BundleError::NewerSchema { .. } => ApiError::new(ErrorCode::Schema, e.to_string()),
            other => ApiError::new(ErrorCode::BadRequest, other.to_string()),
        })?;
        let llm_enabled = bundle.profile.llm.enabled;
        if !upstreams.any_stt_live() {
            return Err(ApiError::new(ErrorCode::NoUpstream, "no live STT upstream"));
        }
        if llm_enabled && upstreams.all_llm_down() {
            return Err(ApiError::new(ErrorCode::NoUpstream, "no live LLM upstream"));
        }
        let slot = self
            .gate
            .session(caller, allowed, llm_enabled && !upstreams.llm.is_empty())?;
        let progress = Arc::new(Progress::default());
        let meter = Meter::new(Arc::clone(usage), caller);
        let stt_order: Vec<(String, bool)> = upstreams
            .stt
            .iter()
            .map(|u| (u.id.clone(), u.health.is_down()))
            .collect();
        let stt_chain = SttChain::new(
            upstreams
                .stt
                .iter()
                .filter(|u| !u.health.is_down())
                .map(|u| {
                    let counted: Arc<dyn SttProvider> = Arc::new(Counted {
                        inner: Arc::new(MeteredStt::new(u, &meter)),
                        progress: Arc::clone(&progress),
                    });
                    ChainEntry::new(counted, Some(u.timeout))
                })
                .collect(),
        );
        let live_llm: Vec<&LlmUpstream> = upstreams
            .llm
            .iter()
            .filter(|u| !u.health.is_down())
            .collect();
        let llm_order = upstreams
            .llm
            .iter()
            .map(|u| (u.id.clone(), u.health.is_down()))
            .collect();
        let llm_tokens = LastTokens::default();
        let llm_chain = LlmChain::new(
            live_llm
                .iter()
                .map(|u| {
                    let metered: Arc<dyn LlmProvider> =
                        Arc::new(MeteredLlm::new(u, &meter, &llm_tokens));
                    ChainEntry::new(metered, Some(u.timeout))
                })
                .collect(),
            Duration::from_millis(u64::from(bundle.llm.budget_ms)),
        );
        let warm = match live_llm.first() {
            Some(first) if llm_enabled && first.warmable => Some(self.warm(first)),
            _ => None,
        };

        let context_terms = ContextTerms::default();
        if let Some(selected) = &bundle.selected_text {
            context_terms.set(talkloft_core::selection::context_terms(selected));
        }
        let settings = SttSettings {
            language: request.utterance.language.clone(),
            vocabulary: Sensitive::new(if bundle.stt.use_vocabulary {
                bundle.dictionary.vocabulary.clone()
            } else {
                Vec::new()
            }),
            context_terms,
            language_pack: Some(talkloft_core::LanguagePackRef::of(&bundle.language)),
        };
        let cancel = CancelToken::new();
        let transcriber =
            StreamingTranscriber::start(Arc::new(stt_chain), settings, cancel.child());
        // 릴레이는 프롬프트 판 표(`prompt_version`)를 두지 않으므로 출처는 쓰이지 않는다. 판 ID 는 system 글만으로 정해진다.
        // 언어 층은 묶음의 것이다(D-76): 기기의 `device_cleaner` 와 같은 재료라 판 ID 가 같다.
        let cleaner = Cleaner::with_language(
            &bundle.profile,
            &bundle.prompts.to_prompts(),
            &bundle.dictionary,
            &bundle.language,
            PromptVersionSource::AppUpdate,
        )
        .with_selected_text(bundle.selected_text.clone().map(Sensitive::new));
        let replacer = Replacer::with_suffixes(&bundle.dictionary, bundle.language.suffixes);

        let id = ulid::Ulid::generate().to_string();
        let session = Arc::new(Session {
            id: id.clone(),
            owner: caller.clone(),
            last_seen: Mutex::new(Instant::now()),
            cancel,
            warm,
            progress,
            meter,
            settled: AtomicBool::new(false),
            _slot: slot,
            inner: tokio::sync::Mutex::new(Inner {
                transcriber: Some(transcriber),
                acks: Vec::new(),
                audio_ms: 0,
                replacer,
                cleaner,
                llm_chain,
                llm_tokens,
                stt_order,
                llm_order,
                finished: false,
            }),
        });
        let warming = session.warming();
        {
            let mut map = self.lock();
            if let Err(e) = self.check_room(&map, caller, limits) {
                session.cancel.cancel();
                return Err(e);
            }
            map.insert(id.clone(), session);
        }
        tracing::info!(
            target: SESSION_LOG_TARGET,
            session = %id,
            account = %caller.account,
            device = %caller.device,
            live_stt = upstreams.stt.iter().filter(|u| !u.health.is_down()).count(),
            live_llm = live_llm.len(),
            warming,
            "session opened"
        );
        Ok(SessionOpened {
            protocol: PROTOCOL_VERSION,
            session_id: id,
            warming,
        })
    }

    /// 세션을 하나 더 열 자리가 있는가. 꽉 찼으면 429.
    fn check_room(
        &self,
        map: &HashMap<String, Arc<Session>>,
        caller: &Caller,
        limits: &SessionSettings,
    ) -> Result<(), ApiError> {
        if map.len() >= limits.max_sessions {
            return Err(ApiError::too_many(format!(
                "the relay has {} open sessions, its limit",
                limits.max_sessions
            )));
        }
        if map.values().filter(|s| s.owner == *caller).count() >= limits.max_sessions_per_device {
            return Err(ApiError::too_many(format!(
                "this device has {} open sessions, its limit",
                limits.max_sessions_per_device
            )));
        }
        Ok(())
    }

    /// 준비 운전(D-54): 같은 업스트림의 준비 운전이 돌고 있으면 그것을, 아니면 새로 띄운다. 시간 제한이 없고(D-60) 세션과
    /// 상관없이 끝까지 둔다 — 올라간 모델은 다음 발화에도 쓰인다. 받아쓴 내용을 담지 않는 고정 요청이다.
    fn warm(&self, upstream: &LlmUpstream) -> CancelToken {
        let mut warming = upstream
            .warming
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(done) = warming.as_ref()
            && !done.is_cancelled()
        {
            return done.clone();
        }
        let done = CancelToken::new();
        *warming = Some(done.clone());
        let provider = Arc::clone(&upstream.provider);
        let id = upstream.id.clone();
        let finished = done.clone();
        tokio::spawn(async move {
            let started = Instant::now();
            let result = provider.warm_up(CancelToken::new()).await;
            let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            match result {
                Ok(()) => {
                    tracing::info!(target: SESSION_LOG_TARGET, upstream = %id, elapsed_ms, "warm-up finished")
                }
                Err(e) => {
                    tracing::info!(target: SESSION_LOG_TARGET, upstream = %id, error = %e.kind(), elapsed_ms, "warm-up failed")
                }
            }
            finished.cancel();
        });
        done
    }

    /// 조각 하나. 전사를 기다리지 않고 답한다.
    pub async fn chunk(
        &self,
        session: &Session,
        n: u32,
        body: &[u8],
        limits: &SessionSettings,
    ) -> Result<ChunkAck, ApiError> {
        let max_chunk_ms = limits.max_chunk_ms;
        session.touch();
        let mut inner = session.inner.lock().await;
        if inner.finished {
            return Err(ApiError::new(ErrorCode::NotFound, "no such session"));
        }
        let received = u32::try_from(inner.acks.len()).unwrap_or(u32::MAX);
        if n < received {
            return Ok(inner.acks[n as usize].clone());
        }
        if n > received {
            return Err(ApiError::new(
                ErrorCode::BadRequest,
                format!("chunk {n} arrived before chunk {received}"),
            ));
        }
        if received >= limits.max_chunks {
            return Err(ApiError::new(
                ErrorCode::TooLarge,
                format!("a session carries at most {} chunks", limits.max_chunks),
            ));
        }
        let max_samples =
            usize::try_from(max_chunk_ms * u64::from(talkloft_opus::SAMPLE_RATE) / 1000)
                .unwrap_or(usize::MAX)
                + talkloft_opus::FRAME_SAMPLES;
        let pcm = talkloft_opus::decode(body, max_samples).map_err(|e| match e {
            talkloft_opus::OpusError::TooLong { .. } => ApiError::new(
                ErrorCode::TooLarge,
                format!("a chunk carries at most {max_chunk_ms} ms of audio"),
            ),
            _ => ApiError::new(ErrorCode::BadRequest, "the chunk body is not an opus chunk"),
        })?;
        let ms = pcm.len() as u64 * 1000 / u64::from(talkloft_opus::SAMPLE_RATE);
        if inner.audio_ms + ms > limits.max_session_audio_ms {
            return Err(ApiError::new(
                ErrorCode::TooLarge,
                format!(
                    "a session carries at most {} ms of audio",
                    limits.max_session_audio_ms
                ),
            ));
        }
        let start_ms = inner.audio_ms;
        inner.audio_ms += ms;
        let Some(transcriber) = inner.transcriber.as_ref() else {
            return Err(ApiError::new(ErrorCode::NotFound, "no such session"));
        };
        transcriber.push(AudioChunk {
            pcm: Arc::from(pcm),
            start_ms,
            end_ms: start_ms + ms,
            weak: None,
        });
        let ack = ChunkAck {
            protocol: PROTOCOL_VERSION,
            transcribed: session.progress.transcribed(),
            warming: session.warming(),
        };
        inner.acks.push(ack.clone());
        Ok(ack)
    }

    /// 키를 뗐다. 남은 조각 전사 + 치환 + 정리를 기다려 결과 하나를 낸다. 세션은 이것으로 끝난다.
    pub async fn finish(
        &self,
        session: &Session,
        request: FinishRequest,
    ) -> Result<PipelineOutcome, ApiError> {
        session.touch();
        let mut inner = session.inner.lock().await;
        if inner.finished {
            return Err(ApiError::new(ErrorCode::NotFound, "no such session"));
        }
        let received = u32::try_from(inner.acks.len()).unwrap_or(u32::MAX);
        if request.chunks != received {
            return Err(ApiError::new(
                ErrorCode::BadRequest,
                format!(
                    "the device sent {} chunks; the relay received {received}",
                    request.chunks
                ),
            ));
        }
        inner.finished = true;
        let started = Instant::now();
        // 발화 예산은 키를 뗀 때부터 잰다. 기기는 보낼 때까지 흐른 시간을 싣는다(두 시계를 맞추지 않는다).
        let budget_from = started
            .checked_sub(Duration::from_millis(request.release_age_ms))
            .unwrap_or(started);
        let result = self.process(session, &mut inner, budget_from).await;
        match &result {
            Ok(outcome) if outcome.trace.llm_upstream.is_some() => {
                session.settle(inner.llm_tokens.get());
            }
            Ok(_) => session.settle(Tokens::default()),
            // 서버 쪽 실패는 세지 않는다: 기기가 그 발화를 처음부터 다시 한다.
            Err(e) if matches!(e.code(), ErrorCode::SttFailed | ErrorCode::Internal) => {
                session.settled.store(true, Ordering::SeqCst);
            }
            Err(_) => {}
        }
        drop(inner);
        self.gate.touch(&session.owner);
        self.remove(&session.id);
        let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        match &result {
            Ok(outcome) => tracing::info!(
                target: SESSION_LOG_TARGET,
                session = %session.id,
                chunks = received,
                status = ?outcome.status,
                llm_upstream = outcome.trace.llm_upstream.as_deref(),
                elapsed_ms,
                "session finished"
            ),
            Err(e) => tracing::info!(
                target: SESSION_LOG_TARGET,
                session = %session.id,
                chunks = received,
                error = ?e.code(),
                elapsed_ms,
                "session failed"
            ),
        }
        result
    }

    async fn process(
        &self,
        session: &Session,
        inner: &mut Inner,
        budget_from: Instant,
    ) -> Result<PipelineOutcome, ApiError> {
        let cancelled = || ApiError::new(ErrorCode::NotFound, "the session was cancelled");
        let transcriber = inner.transcriber.take().ok_or_else(cancelled)?;
        let transcript = transcriber.finish().await;
        match transcript.status {
            TranscriptStatus::Complete => {}
            TranscriptStatus::Cancelled => return Err(cancelled()),
            TranscriptStatus::Failed(reason) => {
                return Err(ApiError::new(
                    ErrorCode::SttFailed,
                    format!(
                        "every STT upstream failed for a chunk ({})",
                        reason.as_skipped_reason()
                    ),
                ));
            }
        }
        let replaced = inner.replacer.apply(&transcript.text);
        let ready = {
            let warm = session.warm.clone().filter(|done| !done.is_cancelled());
            async move {
                match warm {
                    Some(done) => {
                        done.cancelled().await;
                        true
                    }
                    None => false,
                }
            }
        };
        // 빈 글·짧은 발화·정리 끔(`disabled`)은 이 함수가 건너뛴다 — 앱과 같은 판정이다.
        let cleaned = clean_when_ready(
            &inner.llm_chain,
            &inner.cleaner,
            &replaced.text,
            budget_from,
            &session.cancel,
            &session.id,
            ready,
        )
        .await;
        if session.cancel.is_cancelled() {
            return Err(cancelled());
        }

        let mut trace = OutcomeTrace {
            prompt_version_id: Some(inner.cleaner.prompt().version_id().as_str().to_owned()),
            ..OutcomeTrace::default()
        };
        let vocabulary_sent = session
            .progress
            .vocabulary_sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        trace.chunks = transcript
            .chunks
            .iter()
            .enumerate()
            .map(|(i, c)| ChunkRecord {
                upstream: c.provider.clone(),
                model: c.model.clone(),
                stt_ms: c.stt_ms,
                vocabulary_sent: vocabulary_sent.get(i).copied().unwrap_or(0),
                text: c.text.expose().clone(),
            })
            .collect();
        for chunk in 0..transcript.chunks.len() {
            for (id, down) in &inner.stt_order {
                if *down {
                    trace
                        .stt_failed_attempts
                        .push(skipped_down(Some(chunk), id));
                    continue;
                }
                trace.stt_failed_attempts.extend(
                    transcript
                        .failed_attempts
                        .iter()
                        .filter(|a| a.chunk == chunk && &a.attempt.provider == id)
                        .map(|a| record(Some(chunk), &a.attempt)),
                );
            }
        }

        let raw = transcript.text.expose().clone();
        let replaced_text = replaced.text.expose().clone();
        let (status, final_text) = if raw.trim().is_empty() {
            (OutcomeStatus::Empty, String::new())
        } else if let Some(llm) = &cleaned.llm {
            for (id, down) in &inner.llm_order {
                if *down {
                    trace.llm_attempts.push(skipped_down(None, id));
                    continue;
                }
                trace.llm_attempts.extend(
                    llm.attempts
                        .iter()
                        .filter(|a| &a.provider == id)
                        .map(|a| record(None, a)),
                );
            }
            trace.llm_ms = Some(llm.elapsed_ms);
            match &llm.output {
                LlmOutput::Provider { provider, result } => {
                    trace.llm_upstream = Some(provider.clone());
                    trace.llm_model = Some(result.model.clone());
                    trace.llm_input_tokens = result.input_tokens;
                    trace.llm_output_tokens = result.output_tokens;
                    (OutcomeStatus::Ok, result.text.expose().clone())
                }
                LlmOutput::Raw { reason, .. } => {
                    trace.llm_skipped_reason = Some(reason.as_skipped_reason().to_owned());
                    (OutcomeStatus::Fallback, replaced_text.clone())
                }
                LlmOutput::Cancelled => return Err(cancelled()),
            }
        } else if let Some(reason) = &cleaned.skipped_reason {
            trace.llm_skipped_reason = Some(reason.clone());
            (OutcomeStatus::Ok, replaced_text.clone())
        } else {
            return Err(cancelled());
        };
        Ok(PipelineOutcome {
            protocol: PROTOCOL_VERSION,
            raw_text: raw,
            replaced_text,
            final_text,
            status,
            trace,
        })
    }

    /// 버림(최선 노력). 없는 세션이어도 성공이다.
    pub fn cancel(&self, id: &str, caller: &Caller) {
        if self.get(id, caller).is_ok() && self.remove(id).is_some() {
            tracing::info!(target: SESSION_LOG_TARGET, session = %id, "session cancelled");
        }
    }
}

fn skipped_down(chunk: Option<usize>, upstream: &str) -> AttemptRecord {
    AttemptRecord {
        chunk: chunk.map(|c| u32::try_from(c).unwrap_or(u32::MAX)),
        upstream: upstream.to_owned(),
        outcome: "skipped_down".to_owned(),
        elapsed_ms: 0,
    }
}

fn record(chunk: Option<usize>, attempt: &talkloft_core::Attempt) -> AttemptRecord {
    AttemptRecord {
        chunk: chunk.map(|c| u32::try_from(c).unwrap_or(u32::MAX)),
        upstream: attempt.provider.clone(),
        outcome: match &attempt.outcome {
            AttemptOutcome::Succeeded => "ok",
            other => other.as_str(),
        }
        .to_owned(),
        elapsed_ms: u64::try_from(attempt.elapsed.as_millis()).unwrap_or(u64::MAX),
    }
}
