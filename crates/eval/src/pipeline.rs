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
    CancelToken, ChainEntry, Cleaner, LlmChain, LlmOutput, Outcome, RecordingSession, Replacer,
    SessionOutput, SttChain, SttProvider, SttSettings, Trace, TraceContext, TranscriptStatus,
};
use talkloft_store::UtteranceId;
use tokio::time::Instant;

use crate::audio::EvalAudio;
use crate::cache::{SttCache, SttCacheKey, SttModelKey, VadKey};
use crate::error::EvalError;
use crate::outputs::{StageOutputs, StageTexts};
use crate::playback::{PlaybackMode, PlaybackSource, Segmenter};
use crate::record::{AttemptRun, ChunkRun, ItemRun, LlmRun, SttRun};
use crate::score::ItemKey;

/// LLM 정리 단계. 프로필마다 하나.
pub struct LlmStage {
    pub chain: LlmChain,
    pub cleaner: Cleaner,
}

/// 프로필 하나로 정해지는 것.
pub struct ProfilePlan {
    /// 설정의 STT 제공자 이름(`stt.providers` 의 키).
    pub stt_provider: String,
    pub stt_settings: SttSettings,
    /// 설정에 LLM 체인이 없으면 `None` 이다. 그때 최종 출력은 사전 치환 결과다.
    pub llm: Option<LlmStage>,
}

/// 제공자를 만드는 쪽. 메서드는 블로킹이어도 된다 — [`PipelineEnv::load_stt`] 는 `spawn_blocking` 으로 부른다.
pub trait PipelineEnv: Send + Sync + 'static {
    /// 매니페스트의 `profile` 로 계획을 만든다. 설정에 그 프로필이 없으면 오류다.
    fn plan(&self, profile: &str) -> Result<ProfilePlan, EvalError>;
    /// 모델을 올리지 않고 캐시 키의 모델 부분(모델 파일·엔진 판)만 낸다.
    fn stt_model_key(&self, provider: &str) -> Result<SttModelKey, EvalError>;
    /// 이 제공자 설정으로 전사를 실제로 처리할 수 있는 장치(`gpu`·`cpu`)를 바라는 순서대로 낸다. 캐시는 이 순서로
    /// 찾는다. 빈 목록이면 장치를 모르는 제공자다(장치 없는 키로 찾는다).
    fn stt_devices(&self, provider: &str) -> Vec<String>;
    /// 모델을 올린다. 수 초가 걸린다. 캐시로 모두 채워지면 부르지 않는다.
    fn load_stt(&self, provider: &str) -> Result<Arc<dyn SttProvider>, EvalError>;
    /// 녹음 하나에 쓸 조각 나누기. 앱과 같은 설정(`vad`)으로 만든다.
    fn segmenter(&self) -> Result<Box<dyn Segmenter>, EvalError>;
    fn vad_key(&self) -> VadKey;
    fn replacer(&self) -> Arc<Replacer>;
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
    pub stt_status: &'a str,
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
    let mut model_keys: HashMap<String, SttModelKey> = HashMap::new();
    let mut devices: HashMap<String, Vec<Option<String>>> = HashMap::new();
    for input in &inputs {
        if !plans.contains_key(&input.profile) {
            let plan = env.plan(&input.profile)?;
            if !model_keys.contains_key(&plan.stt_provider) {
                let key = env.stt_model_key(&plan.stt_provider)?;
                model_keys.insert(plan.stt_provider.clone(), key);
                let mut candidates: Vec<Option<String>> = env
                    .stt_devices(&plan.stt_provider)
                    .into_iter()
                    .map(Some)
                    .collect();
                if candidates.is_empty() {
                    candidates.push(None);
                }
                devices.insert(plan.stt_provider.clone(), candidates);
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
        let cache_key = SttCacheKey::new(
            input.audio.sha256.clone(),
            model_keys[&plan.stt_provider].clone(),
            vad.clone(),
            plan.stt_settings.language.clone(),
            plan.stt_settings.vocabulary.clone(),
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
                };
                (session, None)
            }
            None => {
                let chain = match loaded.get(&plan.stt_provider) {
                    Some(chain) => Arc::clone(chain),
                    None => {
                        let chain = load_chain(&env, &plan.stt_provider).await?;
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
                if let Some(cache) = &options.cache {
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
        let stt_status = output
            .run
            .as_ref()
            .map_or("complete", |r| r.stt.status.as_str())
            .to_owned();
        if stt_status != "complete" {
            run.stt_failures
                .push(ItemKey::new(output.id.clone(), output.mic));
        }
        progress(Progress {
            index,
            total,
            key: &ItemKey::new(output.id.clone(), output.mic),
            cached: is_cached,
            stt_status: &stt_status,
            tail_latency_ms: output.tail_latency_ms,
        });
        run.outputs.push(output);
    }
    Ok(run)
}

async fn load_chain(
    env: &Arc<dyn PipelineEnv>,
    provider: &str,
) -> Result<Arc<SttChain>, EvalError> {
    let env = Arc::clone(env);
    let name = provider.to_owned();
    let stt = tokio::task::spawn_blocking(move || env.load_stt(&name))
        .await
        .map_err(|e| {
            EvalError::Pipeline(format!("STT 제공자 `{provider}` 를 올리다 멈췄다: {e}"))
        })??;
    // 앱처럼 제공자 하나짜리 체인이다(providers.md: MVP 는 프로필마다 STT 제공자 하나). 조각별 타임아웃은
    // 설정에 없다.
    Ok(Arc::new(SttChain::new(vec![ChainEntry::new(stt, None)])))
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
    }
    let finished_at = Instant::now();

    let transcript = &trace.session.transcript;
    let stt_ok =
        transcript.status == TranscriptStatus::Complete && trace.session.audio_error.is_none();
    let texts = StageTexts {
        stt: stt_ok.then(|| transcript.text.clone()),
        replaced: trace.replaced.as_ref().map(|r| r.text.clone()),
        final_text: match trace.outcome() {
            Outcome::Insert(text) => Some(text.clone()),
            Outcome::Empty => Some(Default::default()),
            Outcome::Failed | Outcome::Cancelled => None,
        },
    };
    let llm = plan.llm.as_ref().map(|stage| llm_run(&trace, &stage.chain));
    let fallback = llm.as_ref().and_then(|l| match l.outcome.as_str() {
        "provider" => Some(l.chain_index.is_some_and(|i| i > 0)),
        "raw" => Some(true),
        "skipped" => Some(false),
        _ => None,
    });
    // 꼬리 지연은 오디오 끝부터 최종 텍스트까지다(evaluation.md 「지표」). 실시간 재생에서만 뜻이 있다.
    // STT 가 실패한 발화는 입력할 텍스트가 없어 재지 않는다 — 엔진이 바로 죽으면 0에 가까운 값이 분위수를
    // 좋아 보이게 만든다. 실패 사유는 `run.stt.status` 에 남는다.
    let tail_latency_ms = match (mode, played_at) {
        (PlaybackMode::Realtime, Some(at)) if stt_ok => Some(millis(finished_at - at)),
        _ => None,
    };
    let stt = SttRun {
        provider: plan.stt_provider.clone(),
        model: transcript.model.clone(),
        device: transcript.provenance.device.clone(),
        status: match transcript.status {
            TranscriptStatus::Complete if trace.session.audio_error.is_some() => {
                "audio_error".to_owned()
            }
            TranscriptStatus::Complete => "complete".to_owned(),
            TranscriptStatus::Cancelled => "cancelled".to_owned(),
            TranscriptStatus::Failed(reason) => reason.as_skipped_reason().to_owned(),
        },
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
            mode: mode.as_str().to_owned(),
            stt,
            llm,
        }),
    }
}

fn llm_run(trace: &Trace, chain: &LlmChain) -> LlmRun {
    let Some(llm) = &trace.llm else {
        return match &trace.llm_skipped_reason {
            Some(reason) => LlmRun {
                outcome: "skipped".to_owned(),
                reason: Some(reason.clone()),
                ..LlmRun::default()
            },
            None => LlmRun {
                outcome: "not_run".to_owned(),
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
            })
            .collect(),
        guard: llm
            .guard
            .iter()
            .map(|g| {
                let mut value = serde_json::to_value(&g.report).expect("guard report serializes");
                if let Some(map) = value.as_object_mut() {
                    map.insert("provider".to_owned(), g.provider.clone().into());
                }
                value
            })
            .collect(),
        ..LlmRun::default()
    };
    match &llm.output {
        LlmOutput::Provider { provider, result } => {
            run.outcome = "provider".to_owned();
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
            run.outcome = "raw".to_owned();
            run.reason = Some(reason.as_skipped_reason().to_owned());
        }
        LlmOutput::Cancelled => run.outcome = "cancelled".to_owned(),
    }
    run
}

fn millis(d: std::time::Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests;
