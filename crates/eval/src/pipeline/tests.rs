//! 가짜 STT·LLM·조각 나누기로 파이프라인 전체를 돌린다. 시간은 tokio 의 멈춘 시계라 지연이 정확히 나온다.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use talkloft_config::{ConfigSet, Platform, Sources};
use talkloft_core::{
    GuardSettings, LlmCapabilities, LlmProvider, LlmRequest, LlmResult, PromptVersionSource,
    ProviderError, Sensitive, SttCapabilities, SttRequest, SttResult, async_trait,
};

use super::*;
use crate::manifest::Mic;
use crate::playback::FixedSegmenter;

/// 가짜 STT 가 부른 차례대로 돌려주는 조각 텍스트. 조각마다 다르다 — 같은 문장을 1초 조각마다 되풀이하면 core 의 앞 문맥
/// 되풀이 판정(D-61)에 걸려 비워진다. 셋 다 글자 수와 용어(리액트)가 같아 아래 옛 JSONL 의 출력 검사 수치가 그대로다.
const STT_TEXTS: [&str; 3] = [
    "리액트 훅에서 의존성 배열을 빼먹으면",
    "리액트 훅에서 의존성 배열을 지우다가",
    "리액트 훅에서 의존성 목록을 빼먹으면",
];

/// 타입 있는 기록으로 바꾸기 전(문자열·JSON 값) 코드가 아래 두 시험에서 쓴 `run` 칸 그대로다. JSONL 형식이
/// 바뀌지 않았음을 고정한다 — 옛 `items.jsonl` 을 `compare`·`score` 가 그대로 읽어야 한다. 키 순서는 형식이 아니다.
const OLD_RUN_PROVIDER: &str = r#"{"mode":"fast","stt":{"provider":"local","model":"fake-whisper","device":"cpu","status":"complete","cached":false,"audio_ms":2500,"stt_tail_ms":300,"chunks":[{"start_ms":0,"end_ms":1000,"stt_ms":100},{"start_ms":1000,"end_ms":2000,"stt_ms":100},{"start_ms":2000,"end_ms":2500,"stt_ms":100}]},"llm":{"outcome":"provider","provider":"api","model":"api-model","chain_index":0,"reason":null,"elapsed_ms":200,"attempts":[{"provider":"api","outcome":"ok","elapsed_ms":200}],"guard":[{"failure":null,"input_chars":54,"length_range":{"max":1.3,"min":0.5},"length_ratio":1.0185,"max_term_loss":0.3,"output_chars":55,"passed":true,"provider":"api","removed":{"code_fences":0,"labels":0,"quotes":0,"think_blocks":0,"transcript_tags":0},"term_loss":0.0,"terms_missing":0,"terms_total":1}],"input_tokens":10,"output_tokens":8}}"#;
const OLD_RUN_REJECTED: &str = r#"{"mode":"fast","stt":{"provider":"local","model":"fake-whisper","device":"cpu","status":"complete","cached":false,"audio_ms":2500,"stt_tail_ms":30,"chunks":[{"start_ms":0,"end_ms":1000,"stt_ms":10},{"start_ms":1000,"end_ms":2000,"stt_ms":10},{"start_ms":2000,"end_ms":2500,"stt_ms":10}]},"llm":{"outcome":"raw","provider":null,"model":null,"chain_index":null,"reason":"fallback_invalid_output","elapsed_ms":50,"attempts":[{"provider":"api","outcome":"invalid_output","elapsed_ms":50}],"guard":[{"failure":"length_ratio","input_chars":54,"length_range":{"max":1.3,"min":0.5},"length_ratio":2.9074,"max_term_loss":0.3,"output_chars":157,"passed":false,"provider":"api","removed":{"code_fences":0,"labels":0,"quotes":0,"think_blocks":0,"transcript_tags":0},"term_loss":0.0,"terms_missing":0,"terms_total":1}],"input_tokens":null,"output_tokens":null}}"#;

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
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(self.delay).await;
        if self.fail {
            return Err(ProviderError::unavailable("engine stopped"));
        }
        Ok(SttResult {
            text: STT_TEXTS[call % STT_TEXTS.len()].into(),
            language: Some("ko".into()),
            elapsed: self.delay,
            model: "fake-whisper".into(),
            revision: None,
            quant: Some("q8_0".into()),
            sha256_prefix: None,
            device: Some("cpu".into()),
            vocabulary_echo_removed: false,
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

    fn request_params(&self, _req: &LlmRequest) -> Option<serde_json::Value> {
        None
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
    /// 프로필의 `llm.enabled` 덮어쓰기.
    llm_enabled: Option<bool>,
    /// 캐시 키의 칸들. 시험이 하나씩 바꿔 STT 가 다시 도는지 본다.
    language: Option<String>,
    /// `None` 이면 기본 사전의 용어 목록.
    vocabulary: Option<Vec<String>>,
    model: String,
    fingerprint: Option<String>,
    vad_backend: String,
    silero_model: Option<String>,
    engine: String,
    /// 가짜 STT 는 늘 `cpu` 로 처리한다.
    devices: Vec<String>,
    plans: Mutex<Vec<String>>,
    /// 원격 경로(D-55). 있으면 계획의 경로 이름이 `remote>local` 이고 칸이 `[remote, local]` 이다.
    remote: Option<Arc<ScriptedRemote>>,
    /// `load_stt` 로 만든 제공자 이름(차례대로).
    loaded: Mutex<Vec<String>>,
    /// `stt_model_key` 를 물은 제공자 이름.
    keyed: Mutex<Vec<String>>,
    /// 있으면 발화를 통합 처리(`--pipeline`, D-74)로 돌린다.
    relay: Option<Arc<FakeRelay>>,
}

/// 조각마다 정한 대로 성공하거나 실패하는 원격 칸.
struct ScriptedRemote {
    calls: AtomicUsize,
    /// 부른 차례(0부터)에 실패할 것인가. 모자라면 성공이다.
    fail_on: Vec<bool>,
}

#[async_trait]
impl SttProvider for ScriptedRemote {
    fn id(&self) -> &str {
        "remote"
    }

    fn capabilities(&self) -> SttCapabilities {
        SttCapabilities {
            vocabulary: true,
            context_prompt: true,
            audio_leaves_device: true,
        }
    }

    async fn transcribe(
        &self,
        _req: SttRequest,
        _cancel: CancelToken,
    ) -> Result<SttResult, ProviderError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(5)).await;
        if self.fail_on.get(call).copied().unwrap_or(false) {
            return Err(ProviderError::unavailable("http 503"));
        }
        Ok(SttResult {
            text: STT_TEXTS[call % STT_TEXTS.len()].into(),
            language: Some("ko".into()),
            elapsed: Duration::from_millis(5),
            model: "whisper-large-v3-turbo".into(),
            revision: None,
            quant: None,
            sha256_prefix: None,
            device: None,
            vocabulary_echo_removed: false,
        })
    }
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
            llm_enabled: None,
            language: Some("ko".to_owned()),
            vocabulary: None,
            model: "local-model".to_owned(),
            fingerprint: None,
            vad_backend: "fixed".to_owned(),
            silero_model: None,
            engine: "fake-engine 1".to_owned(),
            devices: vec!["cpu".to_owned()],
            plans: Mutex::new(Vec::new()),
            remote: None,
            loaded: Mutex::new(Vec::new()),
            keyed: Mutex::new(Vec::new()),
            relay: None,
        })
    }

    /// 통합 처리 환경. `open_fails` 면 릴레이 세션 열기가 `Unavailable` 이다(기기 단계별로 폴백).
    fn integrated(open_fails: bool) -> Arc<Self> {
        let mut env = Self::new(100, Some(vec![llm("api", 200, Ok(CLEANED))]));
        Arc::get_mut(&mut env).unwrap().relay = Some(Arc::new(FakeRelay {
            open_fails,
            opened: AtomicUsize::new(0),
        }));
        env
    }

    /// 원격 먼저 경로(`[remote, local]`)의 환경. `fail_on` 은 원격을 부른 차례마다 실패할지다.
    fn remote_first(fail_on: Vec<bool>) -> Arc<Self> {
        let mut env = Self::new(10, None);
        Arc::get_mut(&mut env).unwrap().remote = Some(Arc::new(ScriptedRemote {
            calls: AtomicUsize::new(0),
            fail_on,
        }));
        env
    }

    fn remote_calls(&self) -> usize {
        self.remote
            .as_ref()
            .map_or(0, |r| r.calls.load(Ordering::SeqCst))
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
            .ok_or_else(|| EvalError::Pipeline(format!("프로필 `{profile}`이 설정에 없습니다")))?
            .clone();
        if let Some(words) = self.skip_llm_max_words {
            p.skip_llm_max_words = words;
        }
        if let Some(enabled) = self.llm_enabled {
            p.llm.enabled = enabled;
        }
        let llm = self.llm.as_ref().map(|providers| LlmStage {
            chain: LlmChain::new(
                providers
                    .iter()
                    .map(|p| ChainEntry::new(Arc::clone(p) as Arc<dyn LlmProvider>, None))
                    .collect(),
                Duration::from_millis(3_500),
            ),
            cleaner: Cleaner::for_set(&p, &self.config, PromptVersionSource::AppUpdate),
        });
        Ok(ProfilePlan {
            stt_provider: if self.remote.is_some() {
                "remote>local".to_owned()
            } else {
                "local".to_owned()
            },
            stt_settings: SttSettings {
                language: self.language.clone(),
                vocabulary: Sensitive::new(
                    self.vocabulary.clone().unwrap_or_else(|| {
                        self.config.resolve_language(None).dictionary.vocabulary
                    }),
                ),
                ..SttSettings::default()
            },
            llm,
        })
    }

    fn stt_slots(&self, name: &str) -> Result<Vec<String>, EvalError> {
        Ok(match name {
            "remote>local" => vec!["remote".to_owned(), "local".to_owned()],
            other => vec![other.to_owned()],
        })
    }

    fn stt_model_key(&self, provider: &str) -> Result<SttModelKey, EvalError> {
        self.keyed.lock().unwrap().push(provider.to_owned());
        if provider == "remote" {
            return Ok(SttModelKey {
                model: "whisper-large-v3-turbo".to_owned(),
                quant: None,
                fingerprint: Some("openai_compatible:http://127.0.0.1:18178/v1".to_owned()),
                engine: Some("openai_compatible prompt-v1".to_owned()),
            });
        }
        Ok(SttModelKey {
            model: self.model.clone(),
            quant: Some("Q8_0".to_owned()),
            fingerprint: self.fingerprint.clone(),
            engine: Some(self.engine.clone()),
        })
    }

    fn stt_devices(&self, provider: &str) -> Vec<String> {
        if provider == "remote" {
            return Vec::new();
        }
        self.devices.clone()
    }

    fn load_stt(&self, provider: &str) -> Result<Arc<dyn SttProvider>, EvalError> {
        self.loaded.lock().unwrap().push(provider.to_owned());
        if provider == "remote"
            && let Some(remote) = &self.remote
        {
            return Ok(Arc::clone(remote) as Arc<dyn SttProvider>);
        }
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
            backend: self.vad_backend.clone(),
            pause_ms: self.pause_ms,
            max_chunk_ms: self.chunk_ms as u32,
            silero_model: self.silero_model.clone(),
        }
    }

    fn replacer(&self) -> Arc<Replacer> {
        Arc::new(Replacer::for_language(&self.config.resolve_language(None)))
    }

    fn integrated(&self, profile: &str) -> Result<Option<IntegratedPipeline>, EvalError> {
        Ok(self.relay.as_ref().map(|relay| IntegratedPipeline {
            provider: Arc::clone(relay) as Arc<dyn talkloft_core::PipelineProvider>,
            start: talkloft_core::PipelineStart {
                bundle: talkloft_core::PipelineBundle {
                    schema: 2,
                    value: Sensitive::new(serde_json::json!({})),
                },
                profile_id: Some(profile.to_owned()),
                app_id: None,
                language: Some("ko".to_owned()),
                started_at_ms: 0,
            },
            timeouts: talkloft_core::PipelineTimeouts::default(),
        }))
    }
}

/// 가짜 릴레이: 조각마다 `릴레이<n>` 으로 받아 적고 `릴레이 정리.` 로 정리한다.
struct FakeRelay {
    open_fails: bool,
    opened: AtomicUsize,
}

struct FakeRelaySession {
    chunks: usize,
}

#[async_trait]
impl talkloft_core::PipelineProvider for FakeRelay {
    fn id(&self) -> &str {
        "home"
    }

    async fn open(
        &self,
        _start: talkloft_core::PipelineStart,
        _cancel: CancelToken,
    ) -> Result<Box<dyn talkloft_core::PipelineSession>, ProviderError> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        if self.open_fails {
            return Err(ProviderError::unavailable("no_upstream"));
        }
        Ok(Box::new(FakeRelaySession { chunks: 0 }))
    }
}

#[async_trait]
impl talkloft_core::PipelineSession for FakeRelaySession {
    async fn chunk(
        &mut self,
        _chunk: &talkloft_core::AudioChunk,
        _cancel: CancelToken,
    ) -> Result<talkloft_core::ChunkAck, ProviderError> {
        self.chunks += 1;
        Ok(talkloft_core::ChunkAck {
            transcribed: self.chunks as u32,
            warming: false,
        })
    }

    async fn finish(
        &mut self,
        _released_at: Instant,
        _cancel: CancelToken,
    ) -> Result<PipelineOutcome, ProviderError> {
        let chunks: Vec<talkloft_core::PipelineChunk> = (0..self.chunks)
            .map(|i| talkloft_core::PipelineChunk {
                upstream: "gpu".to_owned(),
                model: "relay-whisper".to_owned(),
                stt_ms: 40,
                vocabulary_sent: 0,
                text: Sensitive::new(format!("릴레이{i}")),
            })
            .collect();
        let raw = (0..self.chunks)
            .map(|i| format!("릴레이{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        Ok(PipelineOutcome {
            raw_text: Sensitive::new(raw.clone()),
            replaced_text: Sensitive::new(raw),
            final_text: Sensitive::from("릴레이 정리."),
            status: PipelineStatus::Ok,
            trace: talkloft_core::PipelineTrace {
                chunks,
                llm_attempts: vec![
                    talkloft_core::PipelineAttempt {
                        chunk: None,
                        provider: "ollama".to_owned(),
                        outcome: "timeout".to_owned(),
                        elapsed_ms: 2000,
                    },
                    talkloft_core::PipelineAttempt {
                        chunk: None,
                        provider: "relay-llm".to_owned(),
                        outcome: "ok".to_owned(),
                        elapsed_ms: 300,
                    },
                ],
                llm_provider: Some("relay-llm".to_owned()),
                llm_model: Some("gemma".to_owned()),
                llm_ms: Some(2300),
                prompt_version_id: Some("pv-relay".to_owned()),
                ..talkloft_core::PipelineTrace::default()
            },
        })
    }

    fn cancel(&mut self) {}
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
    let joined = STT_TEXTS.join(" ");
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
    assert_eq!(run.mode, PlaybackMode::Fast);
    assert_eq!(run.stt.status, SttStatus::Complete);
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
    assert_eq!(llm.outcome, LlmOutcome::Provider);
    assert_eq!(llm.provider.as_deref(), Some("api"));
    assert_eq!(llm.model.as_deref(), Some("api-model"));
    assert_eq!(llm.chain_index, Some(0));
    assert_eq!(llm.elapsed_ms, Some(200));
    assert_eq!(llm.guard.len(), 1);
    assert!(llm.guard[0].report.passed);
    assert_eq!(llm.guard[0].provider, "api");
    assert_eq!(llm.guard_flagged(), Some(false));
    assert_same_json(
        out.outputs[0].run.as_ref().unwrap(),
        &with_chunk_provider(&current_range(OLD_RUN_PROVIDER), "local"),
    );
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
async fn changing_any_cache_key_part_runs_stt_again() {
    type Change = fn(&mut Env);
    // 첫 칸은 대조군이다: 아무것도 바꾸지 않으면 캐시에서 꺼낸다(아래 행들이 늘 실패하는 시험이 아님을 보인다).
    let rows: [(&str, Change, bool); 12] = [
        ("nothing", |_| {}, true),
        ("language", |e| e.language = Some("en".to_owned()), false),
        ("no language", |e| e.language = None, false),
        (
            "vocabulary",
            |e| e.vocabulary = Some(vec!["React".to_owned()]),
            false,
        ),
        (
            "vocabulary order",
            |e| {
                let mut v = e.config.resolve_language(None).dictionary.vocabulary;
                v.reverse();
                e.vocabulary = Some(v);
            },
            false,
        ),
        ("model", |e| e.model = "other-model".to_owned(), false),
        (
            "model file",
            |e| e.fingerprint = Some("size:2,mtime:2".to_owned()),
            false,
        ),
        ("engine", |e| e.engine = "fake-engine 2".to_owned(), false),
        ("device", |e| e.devices = vec!["gpu".to_owned()], false),
        ("vad backend", |e| e.vad_backend = "other".to_owned(), false),
        ("vad pause", |e| e.pause_ms = 300, false),
        (
            "silero model file",
            |e| e.silero_model = Some("size:1,mtime:2".to_owned()),
            false,
        ),
    ];
    // 기본 사전(새 설정 DB 는 한국어 팩의 용어)의 용어가 둘 이상이어야 순서 행이 뜻이 있다.
    assert!(
        Env::new(100, None)
            .config
            .resolve_language(None)
            .dictionary
            .vocabulary
            .len()
            >= 2
    );

    for (name, change, hit) in rows {
        let cache = tempfile::tempdir().unwrap();
        run(
            &Env::new(100, None),
            vec![input("code-001", "ai_coding")],
            PlaybackMode::Fast,
            Some(cache.path()),
        )
        .await;

        let mut env = Env::new(100, None);
        change(Arc::get_mut(&mut env).unwrap());
        let out = run(
            &env,
            vec![input("code-001", "ai_coding")],
            PlaybackMode::Fast,
            Some(cache.path()),
        )
        .await;

        let expected = if hit { (0, 1) } else { (3, 0) };
        assert_eq!((env.stt_calls(), out.cache_hits), expected, "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn max_chunk_change_runs_stt_again() {
    // 조각 길이(`max_chunk_ms`)는 조각 수도 바꾸므로 표와 따로 본다.
    let cache = tempfile::tempdir().unwrap();
    run(
        &Env::new(100, None),
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;

    let mut env = Env::new(100, None);
    Arc::get_mut(&mut env).unwrap().chunk_ms = 500;
    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;

    assert_eq!((env.stt_calls(), out.cache_hits), (5, 0));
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
    assert_eq!(run.mode, PlaybackMode::Realtime);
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
    assert_eq!(llm_run.outcome, LlmOutcome::Raw);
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
    assert_eq!(llm_run.outcome, LlmOutcome::Raw);
    assert_eq!(llm_run.reason.as_deref(), Some("fallback_invalid_output"));
    assert_eq!(llm_run.guard_flagged(), Some(true));
    assert_eq!(
        llm_run.guard[0].report.failure,
        Some(talkloft_core::GuardFailure::LengthRatio)
    );
    // 옛 기록에 시도의 `detail` 이 더해졌다. 출력 검사에 걸린 것은 그 사유다.
    assert_same_json(
        out.outputs[0].run.as_ref().unwrap(),
        &with_chunk_provider(
            &with_attempt_detail(
                &current_range(OLD_RUN_REJECTED),
                "output check: length_ratio 2.91 outside 0.50..2.00",
            ),
            "local",
        ),
    );
}

/// 제공자가 검사 전에 낸 `invalid_output`(거절·잘림·빈 응답 등)은 출력 검사까지 가지 않았으므로 `guard` 에 없고
/// 「출력 검사에 걸린 발화」에 세지 않는다. 무엇이었는지는 시도의 `detail` 이 남긴다(`profiles-dev-rt` 의 `fix-003`).
#[tokio::test(start_paused = true)]
async fn provider_side_invalid_output_is_told_apart_by_the_attempt_detail() {
    let refused = llm("api", 50, Err(ProviderError::invalid_output("refused")));
    let env = Env::new(10, Some(vec![refused]));

    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        None,
    )
    .await;

    let llm_run = out.outputs[0].run.as_ref().unwrap().llm.as_ref().unwrap();
    assert_eq!(llm_run.outcome, LlmOutcome::Raw);
    assert_eq!(llm_run.reason.as_deref(), Some("fallback_invalid_output"));
    assert!(llm_run.guard.is_empty());
    assert_eq!(llm_run.guard_flagged(), None);
    assert_eq!(
        llm_run
            .attempts
            .iter()
            .map(|a| (a.outcome.as_str(), a.detail.as_deref()))
            .collect::<Vec<_>>(),
        vec![("invalid_output", Some("refused"))]
    );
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
    assert_eq!(llm_run.outcome, LlmOutcome::Skipped);
    assert_eq!(llm_run.reason.as_deref(), Some("short_utterance"));
}

#[tokio::test(start_paused = true)]
async fn disabled_profile_skips_the_llm_with_reason_disabled() {
    // 결정 14: 프로필 `llm.enabled: false` 는 LLM 을 부르지 않고 `disabled` 를 남긴다. 폴백이 아니다.
    let good = llm("api", 200, Ok(CLEANED));
    let mut env = Env::new(10, Some(vec![Arc::clone(&good)]));
    Arc::get_mut(&mut env).unwrap().llm_enabled = Some(false);

    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        None,
    )
    .await;

    let item = &out.outputs[0];
    assert_eq!(good.calls.load(Ordering::SeqCst), 0);
    assert_eq!(item.fallback, Some(false));
    assert_eq!(item.texts.final_text, item.texts.replaced);
    let llm_run = item.run.as_ref().unwrap().llm.as_ref().unwrap();
    assert_eq!(llm_run.outcome, LlmOutcome::Skipped);
    assert_eq!(llm_run.reason.as_deref(), Some("disabled"));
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
    assert_eq!(run.stt.status, SttStatus::FallbackUnavailable);
    assert_eq!(run.llm.as_ref().unwrap().outcome, LlmOutcome::NotRun);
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
        env.config.resolve_language(None).dictionary.vocabulary,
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
        SttStatus::FallbackUnavailable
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
        |p| seen.push((p.index, p.total, p.key.id.clone(), p.stt_status)),
    )
    .await
    .unwrap();

    assert_eq!(
        seen,
        vec![
            (0, 2, "a-001".to_owned(), SttStatus::Complete),
            (1, 2, "b-001".to_owned(), SttStatus::Complete),
        ]
    );
    assert_eq!(
        env.loads.load(Ordering::SeqCst),
        1,
        "같은 제공자는 한 번만 올린다"
    );
}

/// 옛 기록은 D-45 전의 길이 비율 범위(minimal 0.5..1.3)로 검사했다. 바뀐 것은 값이지 형식이 아니라, 지금
/// 실행과 비교할 때만 그 칸을 지금 내장값으로 바꾼다. 옛 기록을 그대로 읽는 것은
/// `old_run_records_read_back_unchanged` 가 본다.
fn current_range(old: &str) -> String {
    const OLD: &str = r#""length_range":{"max":1.3,"min":0.5}"#;
    assert_eq!(old.matches(OLD).count(), 1, "{old}");
    let now = GuardSettings::default().minimal;
    old.replace(
        OLD,
        &format!(
            r#""length_range":{{"max":{:?},"min":{:?}}}"#,
            now.max, now.min
        ),
    )
}

/// 옛 기록의 조각마다 처리한 제공자(`provider`, D-55)를 더한다(이 칸을 더하기 전의 기록이다).
fn with_chunk_provider(old: &str, provider: &str) -> String {
    let mut out = String::new();
    let mut rest = old;
    let mut count = 0;
    while let Some(at) = rest.find(r#""stt_ms":"#) {
        let end = at + rest[at..].find('}').expect("조각 객체의 끝");
        out.push_str(&rest[..end]);
        out.push_str(&format!(r#","provider":"{provider}""#));
        rest = &rest[end..];
        count += 1;
    }
    out.push_str(rest);
    assert_eq!(count, 3, "{old}");
    out
}

/// 옛 기록의 실패한 시도 하나에 `detail` 을 더한다(이 칸을 더하기 전의 기록이다).
fn with_attempt_detail(old: &str, detail: &str) -> String {
    const OLD: &str = r#""outcome":"invalid_output","elapsed_ms":50}"#;
    assert_eq!(old.matches(OLD).count(), 1, "{old}");
    old.replace(
        OLD,
        &format!(r#""outcome":"invalid_output","elapsed_ms":50,"detail":"{detail}"}}"#),
    )
}

fn assert_same_json(run: &ItemRun, old: &str) {
    let old: serde_json::Value = serde_json::from_str(old).unwrap();
    assert_eq!(serde_json::to_value(run).unwrap(), old);
}

#[test]
fn old_run_records_read_back_unchanged() {
    for old in [OLD_RUN_PROVIDER, OLD_RUN_REJECTED] {
        let run: ItemRun = serde_json::from_str(old).unwrap();
        assert_same_json(&run, old);
    }
}

// --- 원격 경로 (D-55) -----------------------------------------------------------------------------

/// 원격 먼저 경로: 원격이 처리하면 이 기기 모델은 올리지 않는다. 캐시 키의 모델 칸은 첫 칸(원격)의 것이고, 첫 칸만으로
/// 끝난 전사는 캐시에 넣어 다음 실행에 적중한다.
#[tokio::test(start_paused = true)]
async fn a_remote_first_route_loads_the_local_model_only_when_needed_and_caches_first_slot_runs() {
    let cache = tempfile::tempdir().unwrap();
    let env = Env::remote_first(Vec::new());
    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;
    assert_eq!(env.remote_calls(), 3);
    assert_eq!(env.stt_calls(), 0);
    assert_eq!(
        *env.loaded.lock().unwrap(),
        ["remote"],
        "이 기기 칸은 올리지 않았다"
    );
    assert_eq!(
        *env.keyed.lock().unwrap(),
        ["remote"],
        "캐시 키는 첫 칸의 것이다"
    );
    let stt = &out.outputs[0].run.as_ref().unwrap().stt;
    assert_eq!(stt.provider, "remote>local");
    let providers: Vec<_> = stt.chunks.iter().map(|c| c.provider.as_deref()).collect();
    assert_eq!(providers, [Some("remote"); 3]);
    assert!(stt.failed_attempts.is_empty());
    assert_eq!(
        cache_entries(cache.path()),
        1,
        "대조: 첫 칸만 쓴 전사는 항목이 생긴다"
    );

    let again = Env::remote_first(Vec::new());
    let second = run(
        &again,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;
    assert_eq!(second.cache_hits, 1, "첫 칸만 쓴 전사는 다시 적중한다");
    assert_eq!(again.remote_calls(), 0);
}

/// 원격이 한 조각에서 실패하면 그 조각은 이 기기 칸이 받고(그때 모델을 올린다), 남은 조각은 원격을 부르지 않는다.
/// 폴백이 섞인 전사는 캐시에 넣지 않는다 — 다음 실행은 다시 전사한다.
#[tokio::test(start_paused = true)]
async fn a_remote_failure_falls_back_per_chunk_and_the_mixed_transcript_is_not_cached() {
    let cache = tempfile::tempdir().unwrap();
    let env = Env::remote_first(vec![false, true]);
    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;
    assert_eq!(
        env.remote_calls(),
        2,
        "둘째 조각에서 실패한 뒤 원격을 부르지 않는다"
    );
    assert_eq!(env.stt_calls(), 2);
    assert_eq!(*env.loaded.lock().unwrap(), ["remote", "local"]);
    let stt = &out.outputs[0].run.as_ref().unwrap().stt;
    assert_eq!(stt.status, SttStatus::Complete);
    let providers: Vec<_> = stt.chunks.iter().map(|c| c.provider.as_deref()).collect();
    assert_eq!(providers, [Some("remote"), Some("local"), Some("local")]);
    assert_eq!(stt.failed_attempts.len(), 1);
    assert_eq!(stt.failed_attempts[0].chunk, 1);
    assert_eq!(stt.failed_attempts[0].provider, "remote");
    assert_eq!(stt.failed_attempts[0].outcome, "unavailable");
    assert_eq!(stt.failed_attempts[0].detail.as_deref(), Some("http 503"));
    // 캐시 항목 자체가 없다(장치 칸이 달라 조회만 빗나가는 것이 아니다).
    assert_eq!(cache_entries(cache.path()), 0);

    // 다음 발화는 다시 원격부터다(체인을 같이 써도 건너뛰기가 새지 않는다).
    let out = run(
        &env,
        vec![input("code-002", "ai_coding")],
        PlaybackMode::Fast,
        None,
    )
    .await;
    let providers: Vec<_> = out.outputs[0]
        .run
        .as_ref()
        .unwrap()
        .stt
        .chunks
        .iter()
        .map(|c| c.provider.clone())
        .collect();
    assert_eq!(providers[0].as_deref(), Some("remote"));

    let again = Env::remote_first(Vec::new());
    let second = run(
        &again,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;
    assert_eq!(second.cache_hits, 0, "폴백이 섞인 전사는 캐시에 없다");
    assert_eq!(again.remote_calls(), 3);
}

/// 캐시 폴더 아래 항목 파일(`*.json`) 수.
fn cache_entries(root: &std::path::Path) -> usize {
    fn walk(dir: &std::path::Path, n: &mut usize) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, n);
            } else if path.extension().is_some_and(|e| e == "json") {
                *n += 1;
            }
        }
    }
    let mut n = 0;
    walk(root, &mut n);
    n
}

#[test]
fn only_transcripts_finished_by_the_first_slot_alone_are_cacheable() {
    use talkloft_core::{
        Attempt, ChunkAttempt, ChunkTrace, SttProvenance, Transcript, TranscriptStatus,
    };
    let chunk = |provider: &str| ChunkTrace {
        start_ms: 0,
        end_ms: 1,
        context_prompt: None,
        text: Sensitive::default(),
        stt_ms: 1,
        provider: provider.to_owned(),
        model: "m".to_owned(),
    };
    let base = || Transcript {
        text: Sensitive::default(),
        chunks: vec![chunk("remote"), chunk("remote")],
        status: TranscriptStatus::Complete,
        provider: Some("remote".to_owned()),
        model: Some("m".to_owned()),
        language: None,
        provenance: SttProvenance::default(),
        vocabulary: Vec::new(),
        failed_attempts: Vec::new(),
        vocabulary_echo_chunks: 0,
        context_echo_chunks: 0,
        weak_chunks: Vec::new(),
    };
    let t: Transcript = base();
    assert!(first_slot_only(&t, "remote"));
    let mut mixed = base();
    mixed.chunks[1] = chunk("local");
    assert!(!first_slot_only(&mixed, "remote"));
    let mut retried = base();
    retried.failed_attempts.push(ChunkAttempt {
        chunk: 0,
        attempt: Attempt {
            provider: "remote".to_owned(),
            outcome: talkloft_core::AttemptOutcome::Failed(ProviderError::Timeout),
            elapsed: Duration::ZERO,
        },
    });
    assert!(
        !first_slot_only(&retried, "remote"),
        "실패한 시도가 있으면 넣지 않는다"
    );
}

/// `--pipeline`(D-74): 릴레이가 처리한 발화는 릴레이의 글을 최종 출력으로 남기고, 기기 STT 모델을 올리지 않고, 기기 LLM 을
/// 부르지 않으며, STT 캐시를 쓰지 않는다. 기록에는 어느 릴레이로 어떻게 끝났는지와 릴레이 쪽 정리 결과가 남는다.
#[tokio::test(start_paused = true)]
async fn an_integrated_run_records_the_relay_result() {
    let env = Env::integrated(false);
    let cache = tempfile::tempdir().unwrap();
    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        Some(cache.path()),
    )
    .await;
    let item = &out.outputs[0];
    assert_eq!(text(&item.texts.stt), Some("릴레이0 릴레이1 릴레이2"));
    assert_eq!(text(&item.texts.final_text), Some("릴레이 정리."));
    assert_eq!(env.stt_calls(), 0);
    assert_eq!(
        env.loads.load(Ordering::SeqCst),
        0,
        "기기 STT 모델을 올리지 않는다"
    );
    assert_eq!(env.llm.as_ref().unwrap()[0].calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        cache_entries(cache.path()),
        0,
        "릴레이 전사는 캐시에 넣지 않는다"
    );
    let run = item.run.as_ref().unwrap();
    let pipeline = run.pipeline.as_ref().unwrap();
    assert_eq!(pipeline.relay, "home");
    assert_eq!(pipeline.outcome, "ok");
    assert_eq!(pipeline.prompt_version_id.as_deref(), Some("pv-relay"));
    // 기기가 같은 설정으로 조립한 판도 함께 남는다(가짜 릴레이의 판 ID 와는 달라 어긋남이 기록에서 보인다).
    let device = pipeline.device_prompt_version_id.as_deref();
    assert!(
        device.is_some_and(|id| id != "pv-relay" && !id.is_empty()),
        "device prompt version"
    );
    assert_eq!(run.stt.provider, "relay:home");
    assert_eq!(run.stt.chunks[0].provider.as_deref(), Some("gpu"));
    let llm = run.llm.as_ref().unwrap();
    assert_eq!(llm.outcome, LlmOutcome::Provider);
    assert_eq!(llm.provider.as_deref(), Some("relay-llm"));
    assert_eq!(llm.chain_index, Some(1));
    assert_eq!(item.fallback, Some(true), "릴레이 체인의 둘째 칸이 냈다");
    // 다시 돌려도 캐시에서 꺼내지 않는다.
    let again = run_again(&env, &cache, PlaybackMode::Fast).await;
    assert_eq!(again.cache_hits, 0);
}

/// 릴레이가 실패하면 앱과 같이 그 발화를 기기 단계별 체인으로 처음부터 하고(모델은 그때 올린다), 기기가 정리한다.
#[tokio::test(start_paused = true)]
async fn a_failed_relay_falls_back_to_the_device_steps() {
    let env = Env::integrated(true);
    let out = run(
        &env,
        vec![input("code-001", "ai_coding")],
        PlaybackMode::Fast,
        None,
    )
    .await;
    let item = &out.outputs[0];
    assert_eq!(text(&item.texts.final_text), Some(CLEANED));
    assert_eq!(env.loads.load(Ordering::SeqCst), 1);
    assert_eq!(env.stt_calls(), 3);
    let run = item.run.as_ref().unwrap();
    assert_eq!(
        run.pipeline.as_ref().unwrap().outcome,
        "fallback_unavailable"
    );
    assert_eq!(run.stt.provider, "local");
    assert_eq!(run.llm.as_ref().unwrap().provider.as_deref(), Some("api"));
}
