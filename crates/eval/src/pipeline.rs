//! 오디오부터 돌리는 평가 (evaluation.md 「채점 도구」 흐름도: 재생 → STT(캐시) → 사전 치환 → LLM 정리 +
//! 출력 검사 → 채점).
//!
//! 발화 하나는 앱과 같은 core 경로로 돈다: [`RecordingSession`] 이 재생 조각을 [`StreamingTranscriber`] 로
//! 전사하고, 오디오가 끝난 순간 키를 뗀 것처럼 `finish` 하고, [`Trace::from_session`] 이 사전 치환을,
//! [`Trace::run_llm`] 이 LLM 정리와 출력 검사를 한다. 평가용 경로를 따로 만들면 앱과 결과가 달라진다.
//!
//! 제공자를 만드는 일(설정 읽기, 모델 올리기, 키 읽기)은 [`PipelineEnv`] 로 받는다. CLI 는 runtime 으로
//! 채우고, 시험은 가짜 제공자로 채운다.
//!
//! [`StreamingTranscriber`]: talkloft_core::StreamingTranscriber

use std::collections::HashMap;
use std::sync::Arc;

use talkloft_core::{
    AttemptOutcome, CancelToken, ChainEntry, Cleaner, IntegratedPipeline, LlmChain, LlmOutput,
    Outcome, PipelineOutcome, PipelineStatus, ProviderError, RecordingSession, Replacer,
    SessionOutput, SttCapabilities, SttChain, SttProvider, SttRequest, SttResult, SttSettings,
    Trace, TraceContext, Transcript, UtteranceId, async_trait,
};
use tokio::sync::OnceCell;
use tokio::time::Instant;

use crate::audio::EvalAudio;
use crate::cache::{SttCache, SttCacheKey, SttModelKey, VadKey};
use crate::error::EvalError;
use crate::outputs::{StageOutputs, StageTexts};
use crate::playback::{PlaybackMode, PlaybackSource, Segmenter};
use crate::record::{
    AttemptRun, ChunkRun, GuardRun, ItemRun, LlmOutcome, LlmRun, PipelineItemRun, SttAttemptRun,
    SttRun, SttStatus, WeakChunkRun,
};
use crate::score::ItemKey;

/// LLM 정리 단계. 프로필마다 하나.
pub struct LlmStage {
    pub chain: LlmChain,
    pub cleaner: Cleaner,
}

/// 프로필 하나로 정해지는 것.
pub struct ProfilePlan {
    /// STT 경로 이름(D-55, 앱의 `Assembly::stt_provider_name` 과 같은 값) 또는 `--stt` 로 고른 제공자 이름. 칸은
    /// [`PipelineEnv::stt_slots`] 가 푼다.
    pub stt_provider: String,
    pub stt_settings: SttSettings,
    /// 설정에 LLM 체인이 없으면 `None` 이다. 그때 최종 출력은 사전 치환 결과다.
    pub llm: Option<LlmStage>,
}

/// 제공자를 만드는 쪽. 메서드는 블로킹이어도 된다 — [`PipelineEnv::load_stt`] 는 `spawn_blocking` 으로 부른다.
pub trait PipelineEnv: Send + Sync + 'static {
    /// 매니페스트의 `profile` 로 계획을 만든다. 설정에 그 프로필이 없으면 오류다.
    fn plan(&self, profile: &str) -> Result<ProfilePlan, EvalError>;
    /// STT 경로 이름을 체인 칸(STT 제공자 이름)으로 순서대로 푼다(D-55: `[이 기기]`, `[원격, 이 기기]`, `[원격]`). 기본
    /// 구현은 그 이름의 제공자 한 칸이다.
    fn stt_slots(&self, name: &str) -> Result<Vec<String>, EvalError> {
        Ok(vec![name.to_owned()])
    }
    /// 모델을 올리지 않고 캐시 키의 모델 부분(모델 파일·엔진 판, 원격이면 서버 모델·주소·`prompt` 조립 판)만 낸다.
    /// 체인의 첫 칸에 묻는다.
    fn stt_model_key(&self, provider: &str) -> Result<SttModelKey, EvalError>;
    /// 이 제공자 설정으로 전사를 실제로 처리할 수 있는 장치(`gpu`·`cpu`)를 바라는 순서대로 낸다. 캐시는 이 순서로
    /// 찾는다. 빈 목록이면 장치를 모르는 제공자다(장치 없는 키로 찾는다).
    fn stt_devices(&self, provider: &str) -> Vec<String>;
    /// 제공자 하나를 만든다(이 기기 모델은 올린다, 수 초). 캐시로 모두 채워지면 부르지 않는다. 체인의 둘째 칸부터는
    /// 그 칸에 처음 올 때 부른다(앱의 「필요할 때 올림」과 같다, D-55).
    fn load_stt(&self, provider: &str) -> Result<Arc<dyn SttProvider>, EvalError>;
    /// 녹음 하나에 쓸 조각 나누기. 앱과 같은 설정(`vad`)으로 만든다.
    fn segmenter(&self) -> Result<Box<dyn Segmenter>, EvalError>;
    fn vad_key(&self) -> VadKey;
    fn replacer(&self) -> Arc<Replacer>;
    /// 이 프로필의 발화를 통합 처리(D-74, `talkloft eval --pipeline <릴레이>`)로 돌릴 것. 발화마다 부른다(시작 시각이
    /// 발화마다 다르다). `None` 이면 단계별이다(기본). 통합 처리 발화는 STT 캐시를 읽지도 쓰지도 않고, 릴레이가 실패하면
    /// 앱과 같이 그 발화를 기기 단계별 체인으로 처음부터 한다 — 그 체인의 칸은 폴백할 때 처음 만든다.
    fn integrated(&self, _profile: &str) -> Result<Option<IntegratedPipeline>, EvalError> {
        Ok(None)
    }
}

/// 돌릴 발화 하나.
pub struct PipelineInput {
    pub key: ItemKey,
    pub profile: String,
    pub audio: EvalAudio,
}

pub struct PipelineOptions {
    pub mode: PlaybackMode,
    /// `None` 이면 캐시를 읽지도 쓰지도 않는다.
    pub cache: Option<SttCache>,
}

/// 발화 하나를 마쳤을 때 진행 안내용으로 넘기는 것. 내용은 없다.
#[derive(Debug, Clone)]
pub struct Progress<'a> {
    pub index: usize,
    pub total: usize,
    pub key: &'a ItemKey,
    pub cached: bool,
    pub stt_status: SttStatus,
    pub tail_latency_ms: Option<u64>,
}

#[derive(Debug)]
pub struct PipelineRun {
    /// 입력 순서 그대로. 채점은 [`crate::score_outputs`] 가 한다.
    pub outputs: Vec<StageOutputs>,
    /// STT 를 캐시에서 꺼낸 발화 수.
    pub cache_hits: usize,
    /// STT 가 끝까지 되지 않은 발화(실패·취소). 출력 텍스트가 없다.
    pub stt_failures: Vec<ItemKey>,
}

/// 발화를 하나씩 돌린다. 앱도 발화를 한 번에 하나씩 처리하고, 실시간 모드의 지연은 다른 발화와 겹치면
/// 의미가 없다.
///
/// 캐시는 `fast` 모드에서만 읽는다. `realtime` 은 지연을 재는 모드라 캐시에서 꺼내면 STT 시간이 0이 돼
/// 꼬리 지연이 거짓이 된다. 두 모드 모두 새로 전사한 결과는 캐시에 넣는다(조각은 재생 속도와 상관없이
/// 같다 — 같은 PCM 을 같은 순서로 같은 조각 나누기에 넣기 때문이다).
pub async fn run_pipeline(
    env: Arc<dyn PipelineEnv>,
    inputs: Vec<PipelineInput>,
    options: PipelineOptions,
    mut progress: impl FnMut(Progress<'_>),
) -> Result<PipelineRun, EvalError> {
    // 설정 문제는 첫 발화를 돌리기 전에 모두 드러낸다. 실시간 모드는 수 분이 걸린다.
    let mut plans: HashMap<String, Arc<ProfilePlan>> = HashMap::new();
    let mut slots: HashMap<String, Vec<String>> = HashMap::new();
    let mut model_keys: HashMap<String, SttModelKey> = HashMap::new();
    let mut devices: HashMap<String, Vec<Option<String>>> = HashMap::new();
    for input in &inputs {
        if !plans.contains_key(&input.profile) {
            let plan = env.plan(&input.profile)?;
            if !model_keys.contains_key(&plan.stt_provider) {
                let route = env.stt_slots(&plan.stt_provider)?;
                let Some(first) = route.first() else {
                    return Err(EvalError::Pipeline(format!(
                        "STT 경로 `{}`에 칸이 없습니다",
                        plan.stt_provider
                    )));
                };
                // 캐시 키의 모델 칸은 체인 첫 칸의 것이다(D-55). 첫 칸만으로 끝난 전사만 넣으므로 키와 내용이 맞는다.
                let key = env.stt_model_key(first)?;
                model_keys.insert(plan.stt_provider.clone(), key);
                let mut candidates: Vec<Option<String>> =
                    env.stt_devices(first).into_iter().map(Some).collect();
                if candidates.is_empty() {
                    candidates.push(None);
                }
                devices.insert(plan.stt_provider.clone(), candidates);
                slots.insert(plan.stt_provider.clone(), route);
            }
            plans.insert(input.profile.clone(), Arc::new(plan));
        }
    }
    drop(env.segmenter()?);
    let vad = env.vad_key();
    let replacer = env.replacer();
    let read_cache = options.mode == PlaybackMode::Fast;

    let mut loaded: HashMap<String, Arc<SttChain>> = HashMap::new();
    let mut run = PipelineRun {
        outputs: Vec::with_capacity(inputs.len()),
        cache_hits: 0,
        stt_failures: Vec::new(),
    };
    let total = inputs.len();
    for (index, input) in inputs.into_iter().enumerate() {
        let plan = Arc::clone(&plans[&input.profile]);
        if let Some(pipeline) = env.integrated(&input.profile)? {
            // 통합 처리(D-74): STT 는 릴레이가 한다. 캐시는 기기 STT 의 것이라 읽지도 쓰지도 않는다.
            let route = &slots[&plan.stt_provider];
            let chain = lazy_chain(&env, route);
            let (mut session, played_at) =
                record_integrated(&env, &input.audio, chain, &plan, options.mode, pipeline).await?;
            // 폴백한 발화는 기기가 정리한다 — 단계별처럼 fast 에서는 전사가 끝난 때부터 예산을 잰다.
            let processed = session.pipeline.as_ref().and_then(|p| p.integrated());
            if options.mode == PlaybackMode::Fast && processed.is_none() {
                session.released_at = Instant::now();
            }
            let output = finish_item(
                input.key,
                session,
                &plan,
                &replacer,
                options.mode,
                false,
                Some(played_at),
            )
            .await;
            note_item(&mut run, &mut progress, output, index, total, false);
            continue;
        }
        let cache_key = SttCacheKey::new(
            input.audio.sha256.clone(),
            model_keys[&plan.stt_provider].clone(),
            vad.clone(),
            plan.stt_settings.language.clone(),
            plan.stt_settings.vocabulary.expose().clone(),
        );
        let cached = match (&options.cache, read_cache) {
            (Some(cache), true) => devices[&plan.stt_provider]
                .iter()
                .find_map(|device| cache.get(&cache_key.clone().with_device(device.clone()))),
            _ => None,
        };

        let is_cached = cached.is_some();
        let (session, played_at) = match cached {
            Some(hit) => {
                run.cache_hits += 1;
                let session = SessionOutput {
                    id: UtteranceId::new(),
                    released_at: Instant::now(),
                    transcript: hit.transcript,
                    audio_ms: hit.audio_ms,
                    stt_tail_ms: 0,
                    input_device: None,
                    stt_settings: plan.stt_settings.clone(),
                    audio_error: None,
                    cancel: CancelToken::new(),
                    pipeline: None,
                };
                (session, None)
            }
            None => {
                let route = &slots[&plan.stt_provider];
                let chain = match loaded.get(&plan.stt_provider) {
                    Some(chain) => Arc::clone(chain),
                    None => {
                        let chain = load_chain(&env, route).await?;
                        loaded.insert(plan.stt_provider.clone(), Arc::clone(&chain));
                        chain
                    }
                };
                let (mut session, played_at) =
                    record(&env, &input.audio, chain, &plan, options.mode).await?;
                if options.mode == PlaybackMode::Fast {
                    // fast 에는 키를 뗀 순간이 없다(전사는 녹음이 다 들어온 뒤에 돈다). LLM 발화 예산을 키를
                    // 뗀 시각부터 재면 STT 가 예산을 다 써 버리므로, 전사가 끝난 때부터 잰다.
                    session.released_at = Instant::now();
                }
                if let Some(cache) = &options.cache
                    && first_slot_only(&session.transcript, &route[0])
                {
                    cache.put(&cache_key, &session.transcript, session.audio_ms)?;
                }
                (session, Some(played_at))
            }
        };

        let output = finish_item(
            input.key,
            session,
            &plan,
            &replacer,
            options.mode,
            is_cached,
            played_at,
        )
        .await;
        note_item(&mut run, &mut progress, output, index, total, is_cached);
    }
    Ok(run)
}

/// 마친 발화 하나를 결과에 넣고 진행을 알린다.
fn note_item(
    run: &mut PipelineRun,
    progress: &mut impl FnMut(Progress<'_>),
    output: StageOutputs,
    index: usize,
    total: usize,
    cached: bool,
) {
    let stt_status = output
        .run
        .as_ref()
        .map_or(SttStatus::Complete, |r| r.stt.status);
    if stt_status != SttStatus::Complete {
        run.stt_failures
            .push(ItemKey::new(output.id.clone(), output.mic));
    }
    progress(Progress {
        index,
        total,
        key: &ItemKey::new(output.id.clone(), output.mic),
        cached,
        stt_status,
        tail_latency_ms: output.tail_latency_ms,
    });
    run.outputs.push(output);
}

/// 통합 처리 발화의 폴백 체인: 모든 칸을 폴백할 때 처음 만든다([`LazySlot`]). 릴레이가 처리하면 이 기기 모델을 올리지
/// 않는다.
fn lazy_chain(env: &Arc<dyn PipelineEnv>, route: &[String]) -> Arc<SttChain> {
    Arc::new(SttChain::new(
        route
            .iter()
            .map(|name| {
                let slot: Arc<dyn SttProvider> = Arc::new(LazySlot {
                    name: name.clone(),
                    env: Arc::clone(env),
                    cell: OnceCell::new(),
                });
                ChainEntry::new(slot, None)
            })
            .collect(),
    ))
}

/// [`record`] 와 같되 통합 처리로(`RecordingSession::start_integrated`). 오디오가 끝난 순간 키를 뗀다.
async fn record_integrated(
    env: &Arc<dyn PipelineEnv>,
    audio: &EvalAudio,
    chain: Arc<SttChain>,
    plan: &ProfilePlan,
    mode: PlaybackMode,
    pipeline: IntegratedPipeline,
) -> Result<(SessionOutput, Instant), EvalError> {
    let (source, played) = PlaybackSource::start(Arc::clone(&audio.pcm), env.segmenter()?, mode);
    let session =
        RecordingSession::start_integrated(source, chain, plan.stt_settings.clone(), pipeline);
    let played_at = played.await.unwrap_or_else(|_| Instant::now());
    Ok((session.finish().await, played_at))
}

/// 캐시에 넣어도 되는 전사인가(D-55): 모든 조각을 체인 첫 칸이 처리했고 실패한 시도가 없다. 원격 실패는 망 상태라
/// 재현되지 않는다 — 폴백이 섞인 전사를 넣으면 한 번의 끊김이 그 뒤 실행에 계속 적중한다.
pub(crate) fn first_slot_only(transcript: &Transcript, first: &str) -> bool {
    transcript.failed_attempts.is_empty() && transcript.chunks.iter().all(|c| c.provider == first)
}

/// 경로의 칸으로 체인을 만든다. 첫 칸은 지금 만들고(이 기기 모델이면 올린다), 둘째 칸부터는 그 칸에 처음 올 때
/// 만든다([`LazySlot`], 앱의 「필요할 때 올림」, D-55). 실패한 칸을 그 발화의 남은 조각에서 건너뛰는 것은 core 의
/// `StreamingTranscriber` 가 발화마다 한다 — 체인 하나를 여러 발화가 써도 새지 않는다.
///
/// 앱과 달리 조각 시간 제한(`stt.providers.<id>.timeout_ms`)을 두지 않는다 — 평가는 느린 조각의 STT 시간을 재야지 실패로
/// 바꾸면 안 된다.
async fn load_chain(
    env: &Arc<dyn PipelineEnv>,
    route: &[String],
) -> Result<Arc<SttChain>, EvalError> {
    let mut entries = Vec::with_capacity(route.len());
    for (i, name) in route.iter().enumerate() {
        let stt: Arc<dyn SttProvider> = if i == 0 {
            load_slot(env, name).await?
        } else {
            Arc::new(LazySlot {
                name: name.clone(),
                env: Arc::clone(env),
                cell: OnceCell::new(),
            })
        };
        entries.push(ChainEntry::new(stt, None));
    }
    Ok(Arc::new(SttChain::new(entries)))
}

async fn load_slot(
    env: &Arc<dyn PipelineEnv>,
    provider: &str,
) -> Result<Arc<dyn SttProvider>, EvalError> {
    let env = Arc::clone(env);
    let name = provider.to_owned();
    tokio::task::spawn_blocking(move || env.load_stt(&name))
        .await
        .map_err(|e| {
            EvalError::Pipeline(format!(
                "STT 제공자 `{provider}`를 불러오는 중에 중지되었습니다: {e}"
            ))
        })?
}

/// 체인의 둘째 칸부터: 처음 부를 때 [`PipelineEnv::load_stt`] 로 만든다. 만들지 못하면 그 칸은 `Unavailable` 이다.
struct LazySlot {
    name: String,
    env: Arc<dyn PipelineEnv>,
    cell: OnceCell<Result<Arc<dyn SttProvider>, String>>,
}

#[async_trait]
impl SttProvider for LazySlot {
    fn id(&self) -> &str {
        &self.name
    }

    fn capabilities(&self) -> SttCapabilities {
        match self.cell.get() {
            Some(Ok(stt)) => stt.capabilities(),
            // 만들기 전에는 모른다. 모르는 기능은 보내지 않는다(앱의 첫 전사 때 올리는 칸과 같다).
            _ => SttCapabilities::default(),
        }
    }

    fn vocabulary_sent(&self, req: &SttRequest) -> Option<usize> {
        match self.cell.get() {
            Some(Ok(stt)) => stt.vocabulary_sent(req),
            _ => None,
        }
    }

    async fn transcribe(
        &self,
        req: SttRequest,
        cancel: CancelToken,
    ) -> Result<SttResult, ProviderError> {
        let loaded = self
            .cell
            .get_or_init(|| async {
                load_slot(&self.env, &self.name)
                    .await
                    .map_err(|e| e.to_string())
            })
            .await;
        match loaded {
            Ok(stt) => stt.transcribe(req, cancel).await,
            Err(detail) => Err(ProviderError::Unavailable {
                detail: detail.clone(),
            }),
        }
    }
}

/// 재생하며 녹음 세션을 돌린다. 오디오가 끝난 순간 키를 뗀다.
async fn record(
    env: &Arc<dyn PipelineEnv>,
    audio: &EvalAudio,
    chain: Arc<SttChain>,
    plan: &ProfilePlan,
    mode: PlaybackMode,
) -> Result<(SessionOutput, Instant), EvalError> {
    let (source, played) = PlaybackSource::start(Arc::clone(&audio.pcm), env.segmenter()?, mode);
    let session = RecordingSession::start(source, chain, plan.stt_settings.clone());
    // 재생 작업은 끝나면 반드시 보낸다. 작업이 패닉했으면 지금을 끝으로 본다.
    let played_at = played.await.unwrap_or_else(|_| Instant::now());
    Ok((session.finish().await, played_at))
}

async fn finish_item(
    key: ItemKey,
    session: SessionOutput,
    plan: &ProfilePlan,
    replacer: &Replacer,
    mode: PlaybackMode,
    cached: bool,
    played_at: Option<Instant>,
) -> StageOutputs {
    let mut trace = Trace::from_session(session, replacer, TraceContext::default());
    if let Some(llm) = &plan.llm {
        trace
            .run_llm(&llm.chain, &llm.cleaner, &CancelToken::new())
            .await;
        // 통합 처리 발화면 앱과 같이 기기 프롬프트를 견준다(판이 다르면 `warn`). 단계별·폴백 발화에서는 아무것도 하지 않는다.
        trace.set_integrated_prompt(&llm.cleaner);
    }
    let finished_at = Instant::now();

    let transcript = &trace.session.transcript;
    // 앱과 같은 판정이다: 끊긴 오디오도 성공한 조각이 있으면 그 텍스트로 이어 간다(결정 6). 끊겼다는 것은 `stt` 상태가 남긴다.
    let stt_ok = trace.session.has_transcript();
    let texts = StageTexts {
        stt: stt_ok.then(|| transcript.text.clone()),
        replaced: trace.replaced.as_ref().map(|r| r.text.clone()),
        final_text: match trace.outcome() {
            Outcome::Insert(text) => Some(text.clone()),
            Outcome::Empty => Some(Default::default()),
            Outcome::Failed | Outcome::Cancelled => None,
        },
    };
    let llm = match trace.integrated() {
        // 릴레이가 정리했다(D-74). 기기 체인이 없어도 릴레이 결과는 남긴다.
        Some(outcome) => Some(integrated_llm_run(outcome)),
        None => plan.llm.as_ref().map(|stage| llm_run(&trace, &stage.chain)),
    };
    let pipeline = trace.session.pipeline.as_ref().map(|run| PipelineItemRun {
        relay: run.relay.clone(),
        outcome: run.outcome_name(),
        prompt_version_id: run
            .integrated()
            .and_then(|o| o.trace.prompt_version_id.clone()),
        device_prompt_version_id: run
            .integrated()
            .and_then(|o| o.trace.prompt_version_id.as_ref())
            .and(plan.llm.as_ref())
            .map(|llm| llm.cleaner.prompt().version_id().as_str().to_owned()),
    });
    let fallback = llm.as_ref().and_then(|l| match l.outcome {
        LlmOutcome::Provider => Some(l.chain_index.is_some_and(|i| i > 0)),
        LlmOutcome::Raw => Some(true),
        LlmOutcome::Skipped => Some(false),
        LlmOutcome::NotRun | LlmOutcome::Cancelled => None,
    });
    // 꼬리 지연은 오디오 끝부터 최종 텍스트까지다(evaluation.md 「지표」). 실시간 재생에서만 뜻이 있다.
    // STT 가 실패한 발화는 입력할 텍스트가 없어 재지 않는다 — 엔진이 바로 죽으면 0에 가까운 값이 분위수를
    // 좋아 보이게 만든다. 실패 사유는 `run.stt.status` 에 남는다.
    let tail_latency_ms = match (mode, played_at) {
        (PlaybackMode::Realtime, Some(at)) if stt_ok => Some(millis(finished_at - at)),
        _ => None,
    };
    let stt = SttRun {
        // 릴레이가 전사했으면 STT 경로 이름 대신 `relay:<ID>` 다(조각마다 처리한 업스트림은 `chunks` 의 `provider`).
        provider: match trace.integrated() {
            Some(_) => format!(
                "relay:{}",
                pipeline.as_ref().map_or("", |p| p.relay.as_str())
            ),
            None => plan.stt_provider.clone(),
        },
        model: transcript.model.clone(),
        device: transcript.provenance.device.clone(),
        status: SttStatus::new(&transcript.status, trace.session.audio_error.is_some()),
        cached,
        audio_ms: trace.session.audio_ms,
        stt_tail_ms: (!cached).then_some(trace.session.stt_tail_ms),
        chunks: transcript
            .chunks
            .iter()
            .map(|c| ChunkRun {
                start_ms: c.start_ms,
                end_ms: c.end_ms,
                stt_ms: c.stt_ms,
                provider: Some(c.provider.clone()),
            })
            .collect(),
        failed_attempts: transcript
            .failed_attempts
            .iter()
            .map(|a| SttAttemptRun {
                chunk: a.chunk,
                provider: a.attempt.provider.clone(),
                outcome: a.attempt.outcome.as_str().to_owned(),
                elapsed_ms: millis(a.attempt.elapsed),
                detail: match &a.attempt.outcome {
                    AttemptOutcome::Failed(error) => error.detail().map(str::to_owned),
                    AttemptOutcome::Succeeded | AttemptOutcome::SkippedBudget => None,
                },
            })
            .collect(),
        weak_chunks: transcript
            .weak_chunks
            .iter()
            .map(|c| WeakChunkRun {
                start_ms: c.start_ms,
                end_ms: c.end_ms,
                peak_rms_dbfs: c.weak.peak_rms_dbfs,
            })
            .collect(),
    };
    StageOutputs {
        id: key.id,
        mic: key.mic,
        texts,
        fallback,
        tail_latency_ms,
        run: Some(ItemRun {
            mode,
            stt,
            llm,
            pipeline,
        }),
    }
}

fn llm_run(trace: &Trace, chain: &LlmChain) -> LlmRun {
    let Some(llm) = &trace.llm else {
        return match &trace.llm_skipped_reason {
            Some(reason) => LlmRun {
                outcome: LlmOutcome::Skipped,
                reason: Some(reason.clone()),
                ..LlmRun::default()
            },
            None => LlmRun {
                outcome: LlmOutcome::NotRun,
                ..LlmRun::default()
            },
        };
    };
    let mut run = LlmRun {
        elapsed_ms: Some(llm.elapsed_ms),
        attempts: llm
            .attempts
            .iter()
            .map(|a| AttemptRun {
                provider: a.provider.clone(),
                outcome: a.outcome.as_str().to_owned(),
                elapsed_ms: millis(a.elapsed),
                detail: match &a.outcome {
                    AttemptOutcome::Failed(error) => error.detail().map(str::to_owned),
                    AttemptOutcome::Succeeded | AttemptOutcome::SkippedBudget => None,
                },
            })
            .collect(),
        guard: llm
            .guard
            .iter()
            .map(|g| GuardRun {
                provider: g.provider.clone(),
                report: g.report.clone(),
            })
            .collect(),
        ..LlmRun::default()
    };
    match &llm.output {
        LlmOutput::Provider { provider, result } => {
            run.outcome = LlmOutcome::Provider;
            run.chain_index = chain
                .entries()
                .iter()
                .position(|e| e.provider.id() == provider);
            run.provider = Some(provider.clone());
            run.model = Some(result.model.clone());
            run.input_tokens = result.input_tokens;
            run.output_tokens = result.output_tokens;
        }
        LlmOutput::Raw { reason, .. } => {
            run.outcome = LlmOutcome::Raw;
            run.reason = Some(reason.as_skipped_reason().to_owned());
        }
        LlmOutput::Cancelled => run.outcome = LlmOutcome::Cancelled,
    }
    run
}

/// 릴레이가 돌려준 정리 결과를 평가 기록 꼴로. 출력 검사 보고서는 와이어에 없어 `guard` 는 비어 있다 — 판정은
/// `outcome`(`provider` 통과, `raw` 의 `fallback_invalid_output` 걸림)과 `attempts` 로 본다.
fn integrated_llm_run(outcome: &PipelineOutcome) -> LlmRun {
    let t = &outcome.trace;
    let attempts: Vec<AttemptRun> = t
        .llm_attempts
        .iter()
        .map(|a| AttemptRun {
            provider: a.provider.clone(),
            outcome: a.outcome.clone(),
            elapsed_ms: a.elapsed_ms,
            detail: None,
        })
        .collect();
    let mut run = LlmRun {
        elapsed_ms: t.llm_ms,
        input_tokens: t.llm_input_tokens,
        output_tokens: t.llm_output_tokens,
        ..LlmRun::default()
    };
    match (&outcome.status, &t.llm_provider) {
        (PipelineStatus::Ok, Some(provider)) => {
            run.outcome = LlmOutcome::Provider;
            run.provider = Some(provider.clone());
            run.model = t.llm_model.clone();
            run.chain_index = attempts.iter().position(|a| a.outcome == "ok");
        }
        (PipelineStatus::Fallback(reason), _) => {
            run.outcome = LlmOutcome::Raw;
            run.reason = Some(
                t.llm_skipped_reason
                    .clone()
                    .unwrap_or_else(|| reason.as_skipped_reason().to_owned()),
            );
        }
        (PipelineStatus::Ok, None) => match &t.llm_skipped_reason {
            Some(reason) => {
                run.outcome = LlmOutcome::Skipped;
                run.reason = Some(reason.clone());
            }
            None => run.outcome = LlmOutcome::NotRun,
        },
        (PipelineStatus::Empty, _) => run.outcome = LlmOutcome::NotRun,
    }
    run.attempts = attempts;
    run
}

fn millis(d: std::time::Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests;
