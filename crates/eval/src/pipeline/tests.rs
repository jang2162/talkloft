//! 가짜 STT·LLM·조각 나누기로 파이프라인 전체를 돌린다. 시간은 tokio 의 멈춘 시계라 지연이 정확히 나온다.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use talkloft_config::{ConfigSet, Platform, Sources};
use talkloft_core::{
    LlmCapabilities, LlmProvider, LlmRequest, LlmResult, ProviderError, SttCapabilities,
    SttRequest, SttResult, async_trait,
};
use talkloft_store::PromptVersionSource;

use super::*;
use crate::manifest::Mic;
use crate::playback::FixedSegmenter;

const STT_TEXT: &str = "리액트 훅에서 의존성 배열을 빼먹으면";

struct FakeStt {
    calls: AtomicUsize,
    delay: Duration,
    fail: bool,
}

#[async_trait]
impl SttProvider for FakeStt {
    fn id(&self) -> &str {
        "local"
    }

    fn capabilities(&self) -> SttCapabilities {
        SttCapabilities {
            vocabulary: true,
            context_prompt: true,
            audio_leaves_device: false,
        }
    }

    async fn transcribe(
        &self,
        _req: SttRequest,
        _cancel: CancelToken,
    ) -> Result<SttResult, ProviderError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(self.delay).await;
        if self.fail {
            return Err(ProviderError::unavailable("engine stopped"));
        }
        Ok(SttResult {
            text: STT_TEXT.into(),
            language: Some("ko".into()),
            elapsed: self.delay,
            model: "fake-whisper".into(),
            revision: None,
            quant: Some("q8_0".into()),
            sha256_prefix: None,
            device: Some("cpu".into()),
        })
    }
}

struct FakeLlm {
    id: &'static str,
    calls: AtomicUsize,
    delay: Duration,
    reply: Result<&'static str, ProviderError>,
}

#[async_trait]
impl LlmProvider for FakeLlm {
    fn id(&self) -> &str {
        self.id
    }

    fn capabilities(&self) -> LlmCapabilities {
        LlmCapabilities::default()
    }

    async fn complete(
        &self,
        _req: LlmRequest,
        _cancel: CancelToken,
    ) -> Result<LlmResult, ProviderError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(self.delay).await;
        let text = self.reply.clone()?;
        Ok(LlmResult {
            text: text.into(),
            model: format!("{}-model", self.id),
            input_tokens: Some(10),
            output_tokens: Some(8),
            elapsed: self.delay,
        })
    }
}

fn llm(
    id: &'static str,
    delay_ms: u64,
    reply: Result<&'static str, ProviderError>,
) -> Arc<FakeLlm> {
    Arc::new(FakeLlm {
        id,
        calls: AtomicUsize::new(0),
        delay: Duration::from_millis(delay_ms),
        reply,
    })
}

/// 치환 결과(STT 원문 세 조각에 React 치환)를 다듬은 것. 출력 검사를 통과하는 길이·용어다.
const CLEANED: &str = "React 훅에서 의존성 배열을 빼먹으면 React 훅에서 의존성 배열을 빼먹으면 React 훅에서 의존성 배열을 빼먹으면?";

struct Env {
    config: ConfigSet,
    stt: Arc<FakeStt>,
    loads: AtomicUsize,
    /// `None` 이면 LLM 단계가 없다.
    llm: Option<Vec<Arc<FakeLlm>>>,
    chunk_ms: u64,
    pause_ms: u32,
    /// 프로필의 `skip_llm_max_words` 덮어쓰기.
    skip_llm_max_words: Option<u32>,
    engine: String,
    /// 가짜 STT 는 늘 `cpu` 로 처리한다.
    devices: Vec<String>,
    plans: Mutex<Vec<String>>,
}

impl Env {
    fn new(stt_delay_ms: u64, llm: Option<Vec<Arc<FakeLlm>>>) -> Arc<Self> {
        let dir = tempfile::tempdir().unwrap();
        let config = ConfigSet::from_sources(&Sources::new(dir.path()), Platform::MacOs)
            .unwrap()
            .value;
        Arc::new(Self {
            config,
            stt: Arc::new(FakeStt {
                calls: AtomicUsize::new(0),
                delay: Duration::from_millis(stt_delay_ms),
                fail: false,
            }),
            loads: AtomicUsize::new(0),
            llm,
            chunk_ms: 1_000,
            pause_ms: 400,
            skip_llm_max_words: None,
            engine: "fake-engine 1".to_owned(),
            devices: vec!["cpu".to_owned()],
            plans: Mutex::new(Vec::new()),
        })
    }

    fn stt_calls(&self) -> usize {
        self.stt.calls.load(Ordering::SeqCst)
    }
}

impl PipelineEnv for Env {
    fn plan(&self, profile: &str) -> Result<ProfilePlan, EvalError> {
        self.plans.lock().unwrap().push(profile.to_owned());
        let mut p = self
            .config
            .profiles
            .get(profile)
            .ok_or_else(|| EvalError::Pipeline(format!("프로필 `{profile}` 이 설정에 없다")))?
            .clone();
        if let Some(words) = self.skip_llm_max_words {
            p.skip_llm_max_words = words;
        }
        let llm = self.llm.as_ref().map(|providers| LlmStage {
            chain: LlmChain::new(
                providers
                    .iter()
                    .map(|p| ChainEntry::new(Arc::clone(p) as Arc<dyn LlmProvider>, None))
                    .collect(),
                Duration::from_millis(3_500),
            ),
            cleaner: Cleaner::new(
                &p,
                &self.config.prompts,
                &self.config.dictionary,
                PromptVersionSource::AppUpdate,
            ),
        });
        Ok(ProfilePlan {
            stt_provider: "local".to_owned(),
            stt_settings: SttSettings {
                language: Some("ko".to_owned()),
                vocabulary: self.config.dictionary.vocabulary.clone(),
            },
            llm,
        })
    }

    fn stt_model_key(&self, provider: &str) -> Result<SttModelKey, EvalError> {
        Ok(SttModelKey {
            model: format!("{provider}-model"),
            quant: Some("Q8_0".to_owned()),
            fingerprint: None,
            engine: Some(self.engine.clone()),
        })
    }

    fn stt_devices(&self, _provider: &str) -> Vec<String> {
        self.devices.clone()
    }

    fn load_stt(&self, _provider: &str) -> Result<Arc<dyn SttProvider>, EvalError> {
        self.loads.fetch_add(1, Ordering::SeqCst);
        Ok(Arc::clone(&self.stt) as Arc<dyn SttProvider>)
    }

    fn segmenter(&self) -> Result<Box<dyn Segmenter>, EvalError> {
        Ok(Box::new(FixedSegmenter {
            chunk_samples: (self.chunk_ms * 16) as usize,
            current: Vec::new(),
            start: 0,
        }))
    }

    fn vad_key(&self) -> VadKey {
        VadKey {
            backend: "fixed".to_owned(),
            pause_ms: self.pause_ms,
            max_chunk_ms: self.chunk_ms as u32,
        }
    }

    fn replacer(&self) -> Arc<Replacer> {
        Arc::new(Replacer::new(&self.config.dictionary))
    }
}

/// 2.5초짜리 녹음. 내용은 상관없다 — 가짜 STT 는 소리를 보지 않는다. 해시만 녹음마다 다르게 둔다.
fn input(id: &str, profile: &str) -> PipelineInput {
    PipelineInput {
        key: ItemKey::new(id, Mic::Builtin),
        profile: profile.to_owned(),
        audio: EvalAudio {
            pcm: vec![0.1; 16 * 2_500].into(),
            sha256: format!("sha-{id}"),
        },
    }
}

async fn run(
    env: &Arc<Env>,
    inputs: Vec<PipelineInput>,
    mode: PlaybackMode,
    cache: Option<&std::path::Path>,
) -> PipelineRun {
    let env: Arc<dyn PipelineEnv> = Arc::clone(env) as Arc<dyn PipelineEnv>;
    run_pipeline(
        env,
        inputs,
        PipelineOptions {
            mode,
            cache: cache.map(SttCache::new),
        },
        |_| {},
    )
    .await
    .unwrap()
}

fn text(t: &Option<talkloft_core::Sensitive<String>>) -> Option<&str> {
    t.as_ref().map(|t| t.expose().as_str())
}

#[tokio::test(start_paused = true)]
async fn fast_run_fills_every_stage_through_the_llm() {
    let good = llm("api", 200, Ok(CLEANED));
    let env = Env::new(100, Some(vec![Arc::clone(&good)]));

    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        None,
    )
    .await;

    assert_eq!(env.stt_calls(), 3, "1초 조각 셋(1.0 + 1.0 + 0.5초)");
    let item = &out.outputs[0];
    let joined = [STT_TEXT; 3].join(" ");
    assert_eq!(text(&item.texts.stt), Some(joined.as_str()));
    assert_eq!(
        text(&item.texts.replaced),
        Some(joined.replace("리액트", "React").as_str())
    );
    assert_eq!(text(&item.texts.final_text), Some(CLEANED));
    assert_eq!(item.fallback, Some(false));
    assert_eq!(
        item.tail_latency_ms, None,
        "fast 는 꼬리 지연을 재지 않는다"
    );

    let run = item.run.as_ref().unwrap();
    assert_eq!(run.mode, "fast");
    assert_eq!(run.stt.status, "complete");
    assert!(!run.stt.cached);
    assert_eq!(run.stt.audio_ms, 2_500);
    assert_eq!(
        run.stt
            .chunks
            .iter()
            .map(|c| (c.start_ms, c.end_ms, c.stt_ms))
            .collect::<Vec<_>>(),
        vec![(0, 1_000, 100), (1_000, 2_000, 100), (2_000, 2_500, 100)]
    );
    let llm = run.llm.as_ref().unwrap();
    assert_eq!(llm.outcome, "provider");
    assert_eq!(llm.provider.as_deref(), Some("api"));
    assert_eq!(llm.model.as_deref(), Some("api-model"));
    assert_eq!(llm.chain_index, Some(0));
    assert_eq!(llm.elapsed_ms, Some(200));
    assert_eq!(llm.guard.len(), 1);
    assert_eq!(llm.guard[0]["passed"], true);
    assert_eq!(llm.guard[0]["provider"], "api");
    assert_eq!(llm.guard_flagged(), Some(false));
    assert_eq!(out.cache_hits, 0);
    assert!(out.stt_failures.is_empty());
}

#[tokio::test(start_paused = true)]
async fn fast_llm_budget_starts_when_the_transcript_is_ready() {
    // 조각 셋 × 2초 = STT 6초. 키를 뗀 때부터 예산(3.5초)을 재면 LLM 을 부르기도 전에 예산이 끝난다.
    let good = llm("api", 200, Ok(CLEANED));
    let env = Env::new(2_000, Some(vec![Arc::clone(&good)]));

    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        None,
    )
    .await;

    assert_eq!(good.calls.load(Ordering::SeqCst), 1);
    assert_eq!(text(&out.outputs[0].texts.final_text), Some(CLEANED));
    assert_eq!(out.outputs[0].fallback, Some(false));
}

#[tokio::test(start_paused = true)]
async fn second_fast_run_reads_stt_from_the_cache() {
    let cache = tempfile::tempdir().unwrap();
    let good = llm("api", 200, Ok(CLEANED));
    let env = Env::new(100, Some(vec![Arc::clone(&good)]));
    let first = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;
    assert_eq!((env.stt_calls(), env.loads.load(Ordering::SeqCst)), (3, 1));

    let again = Env::new(100, Some(vec![Arc::clone(&good)]));
    let second = run(
        &again,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;

    assert_eq!(again.stt_calls(), 0, "캐시가 맞으면 STT 를 부르지 않는다");
    assert_eq!(
        again.loads.load(Ordering::SeqCst),
        0,
        "모델도 올리지 않는다"
    );
    assert_eq!(second.cache_hits, 1);
    let (a, b) = (&first.outputs[0], &second.outputs[0]);
    assert_eq!(a.texts, b.texts);
    assert_eq!(good.calls.load(Ordering::SeqCst), 2, "LLM 단계는 다시 돈다");
    let run = b.run.as_ref().unwrap();
    assert!(run.stt.cached);
    assert_eq!(run.stt.stt_tail_ms, None);
    assert_eq!(run.stt.chunks, a.run.as_ref().unwrap().stt.chunks);
}

#[tokio::test(start_paused = true)]
async fn changing_a_cache_key_part_runs_stt_again() {
    let cache = tempfile::tempdir().unwrap();
    let env = Env::new(100, None);
    run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;

    let mut other = Env::new(100, None);
    Arc::get_mut(&mut other).unwrap().pause_ms = 300;
    let out = run(
        &other,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;

    assert_eq!(other.stt_calls(), 3);
    assert_eq!(out.cache_hits, 0);
}

#[tokio::test(start_paused = true)]
async fn realtime_measures_tail_latency_from_the_end_of_the_audio() {
    let cache = tempfile::tempdir().unwrap();
    let good = llm("api", 200, Ok(CLEANED));
    let env = Env::new(300, Some(vec![Arc::clone(&good)]));
    let started = Instant::now();

    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Realtime,
        Some(cache.path()),
    )
    .await;

    // 1·2번 조각은 재생 중에 끝나고(1.0→1.3초, 2.0→2.3초), 키를 뗀 2.5초 뒤에는 꼬리 조각 STT 0.3초와
    // LLM 0.2초만 남는다.
    let item = &out.outputs[0];
    assert_eq!(item.tail_latency_ms, Some(500));
    assert_eq!(Instant::now() - started, Duration::from_millis(3_000));
    let run = item.run.as_ref().unwrap();
    assert_eq!(run.mode, "realtime");
    assert_eq!(run.stt.stt_tail_ms, Some(300));
    assert_eq!(text(&item.texts.final_text), Some(CLEANED));

    // 실시간 모드는 지연을 재므로 캐시를 읽지 않는다. 쓰기는 한다.
    let again = run_again(&env, &cache, PlaybackMode::Realtime).await;
    assert_eq!(env.stt_calls(), 6);
    assert_eq!(again.cache_hits, 0);
    assert_eq!(again.outputs[0].tail_latency_ms, Some(500));
    let fast = run_again(&env, &cache, PlaybackMode::Fast).await;
    assert_eq!(env.stt_calls(), 6, "실시간 실행이 넣은 캐시를 fast 가 쓴다");
    assert_eq!(fast.cache_hits, 1);
    assert_eq!(fast.outputs[0].texts, out.outputs[0].texts);
}

async fn run_again(env: &Arc<Env>, cache: &tempfile::TempDir, mode: PlaybackMode) -> PipelineRun {
    run(
        env,
        vec![input("code-001", "ai_coding")],
        mode,
        Some(cache.path()),
    )
    .await
}

#[tokio::test(start_paused = true)]
async fn second_provider_or_raw_counts_as_fallback() {
    let down = llm("api", 50, Err(ProviderError::unavailable("HTTP 503")));
    let local = llm("local-llm", 100, Ok(CLEANED));
    let env = Env::new(10, Some(vec![Arc::clone(&down), Arc::clone(&local)]));

    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        None,
    )
    .await;

    let item = &out.outputs[0];
    assert_eq!(item.fallback, Some(true));
    let llm_run = item.run.as_ref().unwrap().llm.as_ref().unwrap();
    assert_eq!(llm_run.chain_index, Some(1));
    assert_eq!(llm_run.provider.as_deref(), Some("local-llm"));
    assert_eq!(
        llm_run
            .attempts
            .iter()
            .map(|a| (a.provider.as_str(), a.outcome.as_str(), a.elapsed_ms))
            .collect::<Vec<_>>(),
        vec![("api", "unavailable", 50), ("local-llm", "ok", 100)]
    );

    let env = Env::new(
        10,
        Some(vec![llm("api", 50, Err(ProviderError::auth("401")))]),
    );
    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        None,
    )
    .await;
    let item = &out.outputs[0];
    assert_eq!(item.fallback, Some(true));
    assert_eq!(
        item.texts.final_text, item.texts.replaced,
        "raw 는 치환 결과를 그대로 낸다"
    );
    let llm_run = item.run.as_ref().unwrap().llm.as_ref().unwrap();
    assert_eq!(llm_run.outcome, "raw");
    assert_eq!(llm_run.reason.as_deref(), Some("fallback_auth"));
}

#[tokio::test(start_paused = true)]
async fn rejected_llm_output_is_recorded_and_falls_back() {
    // 입력의 몇 배로 긴 응답: 답변을 덧붙인 것으로 보고 출력 검사가 거른다.
    let chatty = llm(
        "api",
        50,
        Ok(
            "React 훅의 의존성 배열을 빼먹으면 매 렌더마다 effect 가 다시 실행됩니다. 그래서 무한 루프가 생길 수 있고, 상태를 바꾸는 effect 라면 특히 위험합니다. 해결하려면 쓰는 값을 모두 배열에 넣고, 함수는 useCallback 으로 감싸세요. 린트 규칙 react-hooks/exhaustive-deps 를 켜 두면 빠뜨린 값을 알려 줍니다.",
        ),
    );
    let env = Env::new(10, Some(vec![chatty]));

    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        None,
    )
    .await;

    let llm_run = out.outputs[0].run.as_ref().unwrap().llm.as_ref().unwrap();
    assert_eq!(llm_run.outcome, "raw");
    assert_eq!(llm_run.reason.as_deref(), Some("fallback_invalid_output"));
    assert_eq!(llm_run.guard_flagged(), Some(true));
    assert_eq!(llm_run.guard[0]["failure"], "length_ratio");
}

#[tokio::test(start_paused = true)]
async fn short_utterance_skips_the_llm_without_counting_as_fallback() {
    let good = llm("api", 200, Ok(CLEANED));
    let mut env = Env::new(10, Some(vec![Arc::clone(&good)]));
    // 0.5초 한 조각 = STT 한 번 = 5단어. 기본 프로필의 기준(4단어)보다 많으므로 기준을 올린다.
    Arc::get_mut(&mut env).unwrap().skip_llm_max_words = Some(5);
    let mut short = input("short-001", "ai_coding");
    short.audio.pcm = vec![0.1; 16 * 500].into();

    let out = run(&env, vec![short], PlaybackMode::Fast, None).await;

    let item = &out.outputs[0];
    assert_eq!(good.calls.load(Ordering::SeqCst), 0);
    assert_eq!(item.fallback, Some(false));
    assert_eq!(item.texts.final_text, item.texts.replaced);
    let llm_run = item.run.as_ref().unwrap().llm.as_ref().unwrap();
    assert_eq!(llm_run.outcome, "skipped");
    assert_eq!(llm_run.reason.as_deref(), Some("short_utterance"));
}

#[tokio::test(start_paused = true)]
async fn without_an_llm_stage_the_final_output_is_the_replaced_text() {
    let env = Env::new(10, None);

    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        None,
    )
    .await;

    let item = &out.outputs[0];
    assert!(item.texts.replaced.is_some());
    assert_eq!(item.texts.final_text, item.texts.replaced);
    assert_eq!(item.fallback, None);
    assert!(item.run.as_ref().unwrap().llm.is_none());
}

#[tokio::test(start_paused = true)]
async fn stt_failure_leaves_texts_empty_and_is_not_cached() {
    let cache = tempfile::tempdir().unwrap();
    let mut env = Env::new(10, Some(vec![llm("api", 10, Ok(CLEANED))]));
    Arc::get_mut(&mut env).unwrap().stt = Arc::new(FakeStt {
        calls: AtomicUsize::new(0),
        delay: Duration::from_millis(10),
        fail: true,
    });

    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;

    let item = &out.outputs[0];
    assert_eq!(
        out.stt_failures,
        vec![ItemKey::new("code-001", Mic::Builtin)]
    );
    assert_eq!(item.texts, StageTexts::default());
    let run = item.run.as_ref().unwrap();
    assert_eq!(run.stt.status, "fallback_unavailable");
    assert_eq!(run.llm.as_ref().unwrap().outcome, "not_run");
    assert_eq!(item.fallback, None);
    assert!(
        SttCache::new(cache.path())
            .get(&key_of(&env, "code-001"))
            .is_none()
    );
}

fn key_of(env: &Env, id: &str) -> SttCacheKey {
    SttCacheKey::new(
        format!("sha-{id}"),
        env.stt_model_key("local").unwrap(),
        env.vad_key(),
        Some("ko".to_owned()),
        env.config.dictionary.vocabulary.clone(),
    )
    .with_device(Some("cpu".to_owned()))
}

#[tokio::test(start_paused = true)]
async fn failed_stt_has_no_tail_latency() {
    let mut env = Env::new(10, Some(vec![llm("api", 10, Ok(CLEANED))]));
    Arc::get_mut(&mut env).unwrap().stt = Arc::new(FakeStt {
        calls: AtomicUsize::new(0),
        delay: Duration::from_millis(10),
        fail: true,
    });

    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Realtime,
        None,
    )
    .await;

    // 엔진이 바로 실패해도 꼬리 지연 0이 분위수에 들어가지 않는다.
    let item = &out.outputs[0];
    assert_eq!(item.texts, StageTexts::default());
    assert_eq!(item.tail_latency_ms, None);
    assert_eq!(
        item.run.as_ref().unwrap().stt.status,
        "fallback_unavailable"
    );
}

#[tokio::test(start_paused = true)]
async fn another_engine_or_device_does_not_reuse_the_cache() {
    let cache = tempfile::tempdir().unwrap();
    let env = Env::new(100, None);
    let first = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;
    assert_eq!(
        first.outputs[0].run.as_ref().unwrap().stt.device.as_deref(),
        Some("cpu")
    );

    // 엔진 판이 다르면 같은 오디오라도 다시 전사한다.
    let mut upgraded = Env::new(100, None);
    Arc::get_mut(&mut upgraded).unwrap().engine = "fake-engine 2".to_owned();
    let out = run(
        &upgraded,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;
    assert_eq!((upgraded.stt_calls(), out.cache_hits), (3, 0));

    // GPU 로만 처리하라는 설정이면 CPU 가 낸 항목을 쓰지 않는다.
    let mut gpu_only = Env::new(100, None);
    Arc::get_mut(&mut gpu_only).unwrap().devices = vec!["gpu".to_owned()];
    let out = run(
        &gpu_only,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;
    assert_eq!((gpu_only.stt_calls(), out.cache_hits), (3, 0));

    // GPU 를 먼저 바라도 CPU 를 허락하면(auto) CPU 항목을 찾는다.
    let mut auto = Env::new(100, None);
    Arc::get_mut(&mut auto).unwrap().devices = vec!["gpu".to_owned(), "cpu".to_owned()];
    let out = run(
        &auto,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;
    assert_eq!((auto.stt_calls(), out.cache_hits), (0, 1));
    assert_eq!(
        out.outputs[0].run.as_ref().unwrap().stt.device.as_deref(),
        Some("cpu")
    );
}

#[tokio::test(start_paused = true)]
async fn unknown_profile_fails_before_any_stt_runs() {
    let env = Env::new(10, None);
    let dyn_env: Arc<dyn PipelineEnv> = Arc::clone(&env) as Arc<dyn PipelineEnv>;

    let error = run_pipeline(
        dyn_env,
        vec![input("code-001", "ai_coding"), input("x-001", "nope")],
        PipelineOptions {
            mode: PlaybackMode::Fast,
            cache: None,
        },
        |_| {},
    )
    .await
    .unwrap_err();

    assert!(error.to_string().contains("nope"), "{error}");
    assert_eq!(env.loads.load(Ordering::SeqCst), 0);
    assert_eq!(env.stt_calls(), 0);
}

#[tokio::test(start_paused = true)]
async fn progress_reports_each_item_in_order() {
    let env = Env::new(10, None);
    let dyn_env: Arc<dyn PipelineEnv> = Arc::clone(&env) as Arc<dyn PipelineEnv>;
    let mut seen = Vec::new();

    run_pipeline(
        dyn_env,
        vec![input("a-001", "ai_coding"), input("b-001", "messenger")],
        PipelineOptions {
            mode: PlaybackMode::Fast,
            cache: None,
        },
        |p| seen.push((p.index, p.total, p.key.id.clone(), p.stt_status.to_owned())),
    )
    .await
    .unwrap();

    assert_eq!(
        seen,
        vec![
            (0, 2, "a-001".to_owned(), "complete".to_owned()),
            (1, 2, "b-001".to_owned(), "complete".to_owned()),
        ]
    );
    assert_eq!(
        env.loads.load(Ordering::SeqCst),
        1,
        "같은 제공자는 한 번만 올린다"
    );
}
