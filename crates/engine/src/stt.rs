//! `TranscribeCppStt`: core 의 [`SttProvider`] 구현(providers.md 「STT 제공자」).
//!
//! 블로킹 엔진 API([`TranscribeCppStt::transcribe_blocking`])와, 그것을 `spawn_blocking` 으로 감싸
//! 취소 토큰에 연결한 async trait 구현이 함께 있다. 블로킹 API 는 평가 도구처럼 조각 시각까지 필요한
//! 쪽이 쓴다.

use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use talkloft_core::{
    async_trait, CancelToken, ProviderError, Sensitive, SttCapabilities, SttProvider, SttRequest,
    SttResult,
};
use tracing::{debug, info, warn};
use transcribe_cpp::{Backend, RunOptions};

use crate::catalog::{CatalogModel, ModelFile};
use crate::models::{LocalState, ModelError, ModelStore};
use crate::supervisor::{
    redact_error_detail, DeviceSelector, EngineError, EngineSupervisor, LoadSpec, LoadedInfo,
    TranscribeTicket,
};

/// 준비 운전에 쓰는 무음 길이: 16 kHz 로 1초(models.md 「올리기와 준비 운전」).
pub const WARM_UP_SAMPLES: usize = 16_000;

/// 블로킹 전사 결과. [`SttResult`] 에 조각 시각을 더했다.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineResult {
    pub text: Sensitive<String>,
    /// 모델이 감지한 언어. 감지하지 않았으면 요청의 언어.
    pub language: Option<String>,
    /// 워커에 보낸 때부터 결과를 받은 때까지.
    pub elapsed: Duration,
    /// 기록용 모델 ID.
    pub model: String,
    /// 모델이 시각을 주는 경우의 조각들(Whisper 는 segment 단위). 없으면 비어 있다.
    pub segments: Vec<TimedSegment>,
    /// 이 전사를 실제로 처리한 모델·장치. GPU 실패 뒤 CPU 로 다시 시도했으면 `device` 가 `"cpu"`.
    pub provenance: ModelProvenance,
    /// 모델이 통째로 받아쓴 용어 목록을 텍스트 앞에서 지웠는가([`strip_vocabulary_echo`], D-43).
    pub vocabulary_echo_removed: bool,
}

/// 원본 오디오 기준 밀리초.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimedSegment {
    pub t0_ms: i64,
    pub t1_ms: i64,
    pub text: Sensitive<String>,
}

/// 트레이스 `stt_params_json`·평가 결과에 남길 모델 정보(models.md 「기록과 재현」).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelProvenance {
    pub id: String,
    /// 카탈로그 밖 모델(`model_path`)이면 `None`.
    pub revision: Option<String>,
    pub quant: Option<String>,
    /// 검증한 sha256 의 앞 12자(소문자). 검증 기록이 없는 파일이면 `None`.
    pub sha256_prefix: Option<String>,
    /// `"gpu"` 또는 `"cpu"`. GPU 실패 뒤 CPU 로 옮겨 가면 바뀐다.
    pub device: &'static str,
    /// transcribe.cpp 가 보고한 백엔드(예: `"MTL0"`, `"CPU"`).
    pub backend: String,
    /// sha256 을 검증한 카탈로그 파일인가. `revision`·`quant`·`sha256_prefix` 는 이때만 채운다.
    pub verified: bool,
}

/// 무엇을 올릴지. 카탈로그 모델은 받기에서 검증을 통과한 파일만 쓴다(규칙 12).
#[derive(Debug, Clone)]
pub struct ModelSpec {
    pub id: String,
    pub path: PathBuf,
    pub catalog: Option<(CatalogModel, ModelFile)>,
    /// 검증 기록이 보증하는 sha256(소문자). 카탈로그 밖 모델은 `None`.
    pub verified_sha256: Option<String>,
}

impl ModelSpec {
    /// 받아 둔 카탈로그 모델. 검증 기록([`ModelStore::verified_sha256`])이 지금 카탈로그의 sha256 과
    /// 같아야 올린다(규칙 12). 이름·크기만 맞는 파일은 [`ModelError::Unverified`] 다.
    pub fn from_catalog(
        store: &ModelStore,
        model: &CatalogModel,
        quant: Option<&str>,
    ) -> Result<Self, ModelError> {
        let file = model
            .file(quant)
            .ok_or_else(|| ModelError::UnknownQuant {
                model: model.id.clone(),
                quant: quant.unwrap_or(&model.default_quant).to_string(),
                available: model.quants().collect::<Vec<_>>().join(", "),
            })?
            .clone();
        match store.local_state(model, &file) {
            LocalState::Present { bytes, .. } if bytes == file.size_bytes => {
                let Some(sha256) = store.verified_sha256(model, &file) else {
                    return Err(ModelError::Unverified {
                        model: model.id.clone(),
                        quant: file.quant.clone(),
                    });
                };
                Ok(Self {
                    id: model.id.clone(),
                    path: store.file_path(model, &file),
                    catalog: Some((model.clone(), file)),
                    verified_sha256: Some(sha256),
                })
            }
            LocalState::Present { bytes, .. } => Err(ModelError::Verification {
                file: file.filename.clone(),
                reason: format!("size {bytes} bytes, expected {}", file.size_bytes),
            }),
            _ => Err(ModelError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!(
                    "{} is not downloaded (talkloft models download {})",
                    model.id, model.id
                ),
            ))),
        }
    }

    /// 설정의 `model_path`: 카탈로그 밖 GGUF 파일. sha256 검증 없이 쓴다("검증되지 않은 모델").
    pub fn from_path(id: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        Self {
            id: id.into(),
            path: path.into(),
            catalog: None,
            verified_sha256: None,
        }
    }
}

/// transcribe.cpp 를 엔진 워커에서 돌리는 STT. 복제는 같은 워커를 가리킨다.
#[derive(Clone)]
pub struct TranscribeCppStt {
    engine: EngineSupervisor,
    /// 설정의 제공자 이름(`stt.providers` 의 키). 기본은 모델 ID.
    provider_id: Arc<str>,
    spec: Arc<ModelSpec>,
    /// 이 핸들의 모델을 올린 값. 전사마다 엔진에 넘겨, 그사이 다른 모델이 올라갔으면 이 모델로 바꿔 올리게 한다.
    load: Arc<LoadSpec>,
    loaded: Arc<LoadedInfo>,
    /// 워커를 멈춰 다음 전사가 모델을 다시 올려야 하면 참. 그 전사가 준비 운전을 한 번 하고 내린다.
    reload_pending: Arc<AtomicBool>,
}

impl fmt::Debug for TranscribeCppStt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TranscribeCppStt")
            .field("id", &self.provider_id)
            .field("model", &self.spec.id)
            .field("backend", &self.loaded.backend)
            .finish()
    }
}

impl TranscribeCppStt {
    /// 모델을 올리고 1초 무음으로 한 번 준비 운전한다(models.md 「올리기와 준비 운전」). GPU 장치는
    /// 자동으로 고르고, GPU 에서 실패하면 워커가 CPU 로 다시 시도한다.
    pub fn load(engine: EngineSupervisor, spec: ModelSpec) -> Result<Self, EngineError> {
        Self::load_with(engine, spec, Backend::Auto)
    }

    pub fn load_with(
        engine: EngineSupervisor,
        spec: ModelSpec,
        backend: Backend,
    ) -> Result<Self, EngineError> {
        let started = Instant::now();
        let load = LoadSpec {
            path: spec.path.clone(),
            backend,
            device: DeviceSelector::Auto,
        };
        let loaded = engine.load(load.clone())?;
        let stt = Self {
            engine,
            provider_id: Arc::from(spec.id.as_str()),
            spec: Arc::new(spec),
            load: Arc::new(load),
            loaded: Arc::new(loaded),
            reload_pending: Arc::new(AtomicBool::new(false)),
        };
        let warm_up = stt.warm_up()?;
        info!(
            model = %stt.spec.id,
            backend = %stt.loaded.backend,
            on_gpu = stt.loaded.on_gpu,
            load_ms = started.elapsed().as_millis() as u64,
            warm_up_ms = warm_up.as_millis() as u64,
            "transcription model ready"
        );
        log_unused_fields(&stt.spec.id, stt.engine_capabilities());
        Ok(stt)
    }

    /// 설정의 제공자 이름을 붙인다([`SttProvider::id`]).
    pub fn with_id(mut self, provider_id: &str) -> Self {
        self.provider_id = Arc::from(provider_id);
        self
    }

    /// 1초 무음을 한 번 전사해 GPU 커널과 캐시를 준비한다. 걸린 시간을 돌려준다.
    pub fn warm_up(&self) -> Result<Duration, EngineError> {
        let started = Instant::now();
        self.engine.transcribe_with(
            self.ticket(),
            vec![0.0; WARM_UP_SAMPLES],
            RunOptions::default(),
        )?;
        Ok(started.elapsed())
    }

    /// 지금부터의 취소를 보고 이 핸들의 모델에서 도는 전사 요청표. 같은 엔진에 그사이 다른 모델이 올라갔으면(프로필
    /// 전환, 기본 모델로 되돌리기) 엔진이 이 모델로 바꿔 올린 뒤 전사한다 — 다른 모델로 전사되고 트레이스에는 이
    /// 모델로 남는 일이 없다.
    fn ticket(&self) -> TranscribeTicket {
        self.engine.ticket(Some(LoadSpec::clone(&self.load)))
    }

    pub fn model_id(&self) -> &str {
        &self.spec.id
    }

    /// 올린 모델에 물어본 기능. 엔진이 받는다고 해도 넘기지 않는 것은 뺀다([`stt_capabilities`]).
    pub fn engine_capabilities(&self) -> SttCapabilities {
        stt_capabilities(
            &self.loaded.arch,
            self.loaded.supports_vocabulary,
            self.loaded.supports_context_prompt,
        )
    }

    /// 지금 올라가 있는 장치 기준의 기록용 정보.
    pub fn provenance(&self) -> ModelProvenance {
        let current = self.engine.loaded();
        let loaded = current.as_ref().unwrap_or(&self.loaded);
        // 카탈로그 값은 그 파일을 검증했을 때만 남긴다. 해시는 카탈로그가 아니라 검증한 값이다.
        let verified = self
            .spec
            .catalog
            .as_ref()
            .zip(self.spec.verified_sha256.as_deref());
        ModelProvenance {
            id: self.spec.id.clone(),
            revision: verified.map(|((m, _), _)| m.revision.clone()),
            quant: verified.map(|((_, f), _)| f.quant.to_ascii_lowercase()),
            sha256_prefix: verified
                .map(|(_, sha)| sha.to_ascii_lowercase().chars().take(12).collect()),
            device: if loaded.on_gpu { "gpu" } else { "cpu" },
            backend: loaded.backend.clone(),
            verified: verified.is_some(),
        }
    }

    /// PCM 조각 하나를 전사한다. 블로킹이다.
    ///
    /// 받은 필드를 그대로 쓴다. 모델이 받지 않는 필드를 비우는 것은 `SttChain` 이 [`SttCapabilities`] 를
    /// 보고 한다. 그래도 들어오면 버리고 경고 로그만 남긴다(providers.md).
    pub fn transcribe_blocking(&self, request: &SttRequest) -> Result<EngineResult, EngineError> {
        self.transcribe_blocking_with(request, self.ticket())
    }

    /// `ticket` 을 받은 뒤의 취소가 이 전사를 멈춘다 — 아직 엔진에 보내기 전에 온 취소도.
    fn transcribe_blocking_with(
        &self,
        request: &SttRequest,
        ticket: TranscribeTicket,
    ) -> Result<EngineResult, EngineError> {
        let mut run = run_options(request, self.engine_capabilities(), &self.spec.id);
        run.language = model_language(run.language.as_deref(), &self.loaded.capabilities.languages);
        let sent_vocabulary = run.vocabulary.clone();
        let context_terms = sent_context_terms(request, &run);
        let (transcript, elapsed) = warm_up_then(
            &self.reload_pending,
            &self.spec.id,
            || self.warm_up(),
            || {
                let started = Instant::now();
                let transcript = self
                    .engine
                    .transcribe_with(ticket, request.pcm.to_vec(), run)?;
                Ok((transcript, started.elapsed()))
            },
        )?;
        // 실행 직후에 읽어야 이번 실행의 장치다(다시 시도로 CPU 로 옮겨 갔을 수 있다).
        let provenance = self.provenance();
        let segments = transcript
            .segments
            .into_iter()
            .map(|s| TimedSegment {
                t0_ms: s.t0_ms,
                t1_ms: s.t1_ms,
                text: Sensitive::new(s.text),
            })
            .collect();
        let output = clean_output(
            &self.loaded.arch,
            &transcript.text,
            segments,
            &sent_vocabulary,
            context_terms,
        );
        if output.vocabulary_echo_removed {
            // 조각마다 생길 수 있는 줄이라 `debug` 다(D-42). 횟수는 트레이스 `vocabulary_echo_chunks` 가 남긴다.
            debug!(
                model = %self.spec.id,
                terms = sent_vocabulary.len(),
                "removed the vocabulary the model echoed"
            );
        }
        Ok(EngineResult {
            text: output.text,
            language: transcript.language.or_else(|| request.language.clone()),
            elapsed,
            model: self.spec.id.clone(),
            segments: output.segments,
            provenance,
            vocabulary_echo_removed: output.vocabulary_echo_removed,
        })
    }

    /// 진행 중인 전사와 그 뒤에 줄 선 전사를 멈춘다. 워커를 죽이므로 다음 전사는 모델을 다시 올린다.
    pub fn cancel(&self) {
        self.reload_pending.store(true, Ordering::SeqCst);
        self.engine.cancel();
    }

    pub fn engine(&self) -> &EngineSupervisor {
        &self.engine
    }
}

#[async_trait]
impl SttProvider for TranscribeCppStt {
    fn id(&self) -> &str {
        &self.provider_id
    }

    fn capabilities(&self) -> SttCapabilities {
        self.engine_capabilities()
    }

    /// 취소 토큰이 울리면 워커를 죽이고(`EngineSupervisor::cancel`) 곧바로 `Cancelled` 를 돌려준다.
    ///
    /// 토큰은 이 future 와 따로 지켜본다: `SttChain` 은 타임아웃·예산 초과 때 이 future 를 버린 **뒤에**
    /// 토큰을 켜므로, future 안에서만 기다리면 버려진 전사가 워커를 끝까지 붙잡는다. 체인은 성공한 뒤에도
    /// 토큰을 켜므로, 감시는 전사가 끝나지 않았을 때만 워커를 죽인다.
    async fn transcribe(
        &self,
        req: SttRequest,
        cancel: CancelToken,
    ) -> Result<SttResult, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let this = self.clone();
        let sensitive = sensitive_values(&req);
        // 전사가 끝났거나 이미 워커를 멈췄으면 true. 먼저 바꾼 쪽만 행동한다: 워커를 두 번 멈추면 두 번째가
        // 그사이 시작된 다음 발화까지 취소할 수 있다.
        let settled = Arc::new(AtomicBool::new(false));
        let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
        tokio::spawn(stop_on_cancel(
            self.engine.clone(),
            cancel.clone(),
            Arc::clone(&settled),
            Arc::clone(&self.reload_pending),
            done_rx,
        ));
        let work = {
            let settled = Arc::clone(&settled);
            let cancel = cancel.clone();
            tokio::task::spawn_blocking(move || {
                // 블로킹 작업은 늦게 시작할 수 있다. 그 전에 온 취소를 놓치면 버려진 전사가 워커에서 끝까지 돌고 다음
                // 발화가 그 뒤에 줄을 선다. 요청표를 먼저 잡고 토큰을 본다: 취소는 토큰을 켠 **뒤에** 엔진을 멈추므로
                // (`stop_on_cancel`), 표보다 먼저 온 취소는 토큰에 보이고 표 뒤에 온 취소는 엔진이 막는다. 표를 이
                // 작업 밖(이 함수 입구)에서 잡으면 앞 전사의 늦게 온 취소가 이 전사를 멈춘다(체인 타임아웃 뒤).
                // 시작 전에 취소됐으면 준비 운전도 하지 않는다(그 몫은 다음 전사가 한다).
                let ticket = this.ticket();
                let result = if cancel.is_cancelled() {
                    Err(EngineError::Cancelled)
                } else {
                    this.transcribe_blocking_with(&req, ticket)
                };
                settled.store(true, Ordering::SeqCst);
                drop(done_tx);
                result
            })
        };
        tokio::select! {
            joined = work => match joined {
                Ok(Ok(result)) => Ok(stt_result(result)),
                Ok(Err(error)) => Err(provider_error(error, &sensitive)),
                Err(join) => Err(ProviderError::unavailable(format!("engine task failed: {join}"))),
            },
            // 감시 작업에만 맡기지 않는다: 호출한 쪽 런타임이 이 결과를 받자마자 끝나면 감시 작업은 돌지
            // 못하고 사라진다.
            () = cancel.cancelled() => {
                stop_unless_settled(&self.engine, &settled, &self.reload_pending);
                Err(ProviderError::Cancelled)
            }
        }
    }
}

/// 토큰이 울렸는데 전사가 아직 안 끝났으면 워커를 멈춘다. 전사가 끝나면(`done` 이 닫히면) 그냥 끝난다.
async fn stop_on_cancel(
    engine: EngineSupervisor,
    cancel: CancelToken,
    settled: Arc<AtomicBool>,
    reload_pending: Arc<AtomicBool>,
    done: tokio::sync::oneshot::Receiver<()>,
) {
    tokio::select! {
        () = cancel.cancelled() => stop_unless_settled(&engine, &settled, &reload_pending),
        _ = done => {}
    }
}

/// 워커를 멈춘 뒤의 첫 전사(`reload_pending`)면 `transcribe` 앞에 준비 운전을 한 번 한다. 준비 운전이 모델을
/// 다시 올린다.
///
/// 준비 운전이 취소되면 `transcribe` 를 보내지 않고 `Cancelled` 다. 취소는 그 순간 들어와 있던 요청만 멈추므로
/// (`EngineSupervisor::cancel`), 보내면 버려진 발화가 새 워커에서 끝까지 돌고 다음 발화가 그 뒤에 줄을 선다.
/// 다른 실패는 경고만 남기고 전사를 계속한다. 실패가 남아 있으면 전사가 그대로 알린다.
fn warm_up_then<T>(
    reload_pending: &AtomicBool,
    model: &str,
    warm_up: impl FnOnce() -> Result<Duration, EngineError>,
    transcribe: impl FnOnce() -> Result<T, EngineError>,
) -> Result<T, EngineError> {
    if reload_pending.swap(false, Ordering::SeqCst) {
        match warm_up() {
            // 이 시간만큼 이 발화가 늦어진다(처음 올릴 때의 「transcription model ready」와 같은 값).
            Ok(took) => info!(
                model,
                warm_up_ms = took.as_millis() as u64,
                "reloaded model warmed up"
            ),
            Err(EngineError::Cancelled) => {
                // 워커가 또 멈췄으니 다음 전사가 다시 올린다.
                reload_pending.store(true, Ordering::SeqCst);
                return Err(EngineError::Cancelled);
            }
            Err(error) => warn!(model, %error, "warm-up after reload failed"),
        }
    }
    transcribe()
}

/// 전사가 아직 안 끝났으면 워커를 멈추고 다음 전사의 준비 운전을 표시한다.
fn stop_unless_settled(
    engine: &EngineSupervisor,
    settled: &AtomicBool,
    reload_pending: &AtomicBool,
) {
    if !settled.swap(true, Ordering::SeqCst) {
        reload_pending.store(true, Ordering::SeqCst);
        engine.cancel();
    }
}

/// core 의 `SttResult` 로. 트레이스용 네 값은 이 전사를 실제로 처리한 모델·장치다(models.md 「기록과 재현」).
fn stt_result(result: EngineResult) -> SttResult {
    let provenance = result.provenance;
    SttResult {
        text: result.text,
        language: result.language,
        elapsed: result.elapsed,
        model: result.model,
        revision: provenance.revision,
        quant: provenance.quant,
        sha256_prefix: provenance.sha256_prefix,
        device: Some(provenance.device.to_string()),
        vocabulary_echo_removed: result.vocabulary_echo_removed,
    }
}

fn sensitive_values(req: &SttRequest) -> Vec<String> {
    req.context_prompt
        .iter()
        .map(|p| p.expose().clone())
        .chain(req.vocabulary.iter().cloned())
        .collect()
}

/// 이 모델이 영구히 받지 않는 요청 필드를 올릴 때 한 번 남긴다(D-42). 체인은 그 필드를 조각마다 `debug` 로만
/// 남기고 버리므로, 기본 로그 수준에서 「왜 용어가 안 실리나」는 이 줄로 안다.
fn log_unused_fields(model: &str, caps: SttCapabilities) {
    // 문구에는 실제로 빼는 필드만 넣는다(Whisper 는 용어만 빼고 문맥 프롬프트는 받는다).
    let unused = match (caps.vocabulary, caps.context_prompt) {
        (true, true) => return,
        (false, true) => "vocabulary; requests leave it out",
        (true, false) => "context prompt; requests leave it out",
        (false, false) => "vocabulary or context prompt; requests leave them out",
    };
    info!(
        model,
        vocabulary = caps.vocabulary,
        context_prompt = caps.context_prompt,
        "model takes no {unused}"
    );
}

/// 엔진 오류를 체인의 분류로. 워커가 죽거나 멈춘 것, transcribe.cpp 오류는 모두 `Unavailable` 이다
/// (같은 발화 안에서 재시도하지 않는다: GPU → CPU 재시도는 엔진이 이미 했다). `detail` 은 로그와
/// 트레이스에 남으므로 프롬프트·용어를 담을 수 있는 메시지는 길이만 남긴다(D-24).
fn provider_error(error: EngineError, sensitive: &[String]) -> ProviderError {
    match error {
        EngineError::Cancelled => ProviderError::Cancelled,
        EngineError::Failed(message) => {
            ProviderError::unavailable(redact_error_detail(&message, sensitive))
        }
    }
}

/// transcribe.cpp 가 보고한 기능(`arch` 는 모델 계열 이름)을 체인에 알리는 기능으로.
///
/// Whisper 에는 용어 목록을 넘기지 않는다(D-39). transcribe.cpp 는 용어를 ` Glossary: React, …` 로 만들어 앞 문맥
/// 자리(`<|startofprev|>`)에 넣는데, Whisper 가 그 `Glossary` 를 받아쓰거나 한국어 발화를 다른 언어로 낸다.
/// 문맥 프롬프트는 그대로 넘긴다. Qwen3-ASR 에는 용어를 넘긴다 — 평가에서 용어 정확도 이득이 있었고, 통째로 받아쓴
/// 용어 목록은 [`strip_vocabulary_echo`] 가 지운다(D-43).
fn stt_capabilities(arch: &str, vocabulary: bool, context_prompt: bool) -> SttCapabilities {
    SttCapabilities {
        vocabulary: vocabulary && !arch.eq_ignore_ascii_case("whisper"),
        context_prompt,
        audio_leaves_device: false,
    }
}

/// 요청의 언어(`"ko"`)를 모델이 알린 표기(`"ko-KR"` 등)로. 규칙과 이유는 providers.md 「STT 제공자」.
/// 엔진은 목록에 글자 그대로 없는 언어를 오류 문장만 남기고 거부하므로, 여기를 건너뛰면 그 모델은 조각마다
/// `Unavailable` 로 조용히 폴백한다.
fn model_language(requested: Option<&str>, listed: &[String]) -> Option<String> {
    let requested = requested?;
    if listed.iter().any(|tag| tag == requested) {
        return Some(requested.to_owned());
    }
    let primary = |tag: &str| {
        tag.split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    let wanted = primary(requested);
    listed
        .iter()
        .find(|tag| primary(tag) == wanted)
        .cloned()
        .or_else(|| Some(requested.to_owned()))
}

/// 엔진 출력에서 [`EngineResult`] 로 옮길 텍스트·조각.
struct CleanOutput {
    text: Sensitive<String>,
    segments: Vec<TimedSegment>,
    vocabulary_echo_removed: bool,
}

/// 엔진 출력을 다듬는다: 앞뒤 공백을 빼고, 이 요청에 실은 용어 목록(`sent_vocabulary`, 앞 `context_terms` 개는 선택
/// 용어)을 모델이 통째로 받아쓴 것을 지운다([`strip_vocabulary_echo`], D-43·D-65). 조각 시각의 첫 조각도 텍스트와
/// 같게 지운다(덤프는 맨 앞에 붙는다).
fn clean_output(
    arch: &str,
    text: &str,
    mut segments: Vec<TimedSegment>,
    sent_vocabulary: &[String],
    context_terms: usize,
) -> CleanOutput {
    let raw = text.trim();
    let echo = strip_vocabulary_echo(arch, raw, sent_vocabulary, context_terms);
    if let (Some(_), Some(first)) = (echo, segments.first_mut()) {
        let first_text = first.text.expose().trim();
        if let Some(rest) = strip_vocabulary_echo(arch, first_text, sent_vocabulary, context_terms)
        {
            first.text = Sensitive::new(rest.to_owned());
        }
    }
    CleanOutput {
        text: Sensitive::new(echo.unwrap_or(raw).to_owned()),
        segments,
        vocabulary_echo_removed: echo.is_some(),
    }
}

/// transcribe.cpp 가 보고하는 Qwen3-ASR 계열 이름.
const QWEN3_ASR: &str = "qwen3_asr";

/// 덤프 바로 뒤에 와도 덤프로 보는 문장 부호. 덤프와 함께 지운다.
const ECHO_TRAILING_PUNCTUATION: [char; 6] = ['.', ',', '!', '?', '。', '、'];

/// 덤프 안에서 낱말 사이 구분자로 보는 글자: 공백(종류 무관)과 쉼표(D-65). 엔진은 공백 하나로 잇지만 모델은 쉼표로
/// 이어 받아쓰기도 한다.
fn is_echo_separator(c: char) -> bool {
    c.is_whitespace() || c == ','
}

/// 덤프를 지우는 최소 용어 수(빈 용어는 세지 않는다). 측정값이 아니라 판단값이다(D-43): 용어가 한두 개인 목록에서는
/// 사용자가 그 용어로 말을 시작하는 정상 발화와 덤프를 가를 수 없다. 측정된 덤프는 5개였다. 철자 그대로를 요구하는
/// D-43 규칙은 선택 용어도 세고, 선택 용어 자리를 아무 낱말로 받는 D-65 규칙은 사전 용어만 센다 — 아무 낱말이나 받는
/// 자리는 덤프를 가르는 데 보태지 않는다.
const MIN_ECHO_TERMS: usize = 3;

/// D-43·D-65: Qwen3-ASR 이 받은 용어 목록을 통째로 받아쓴 것을 텍스트 앞에서 지우고 남은 텍스트를 돌려준다(빈 문자열일
/// 수 있다). 지울 것이 없으면 `None`.
///
/// transcribe.cpp 는 Qwen3-ASR 에 용어를 공백 하나로 이어 시스템 메시지에 넣는다(`transcribe-cpp-sys` 0.3.1
/// `src/arch/qwen3_asr/model.cpp` 의 `encode_system_context`, 빈 용어는 뺀다). 모델이 그 목록을 받아쓴 발화 앞에 내는
/// 일이 있다. `vocabulary` 의 앞 `context_terms` 개는 선택 텍스트에서 뽑은 용어(D-20)이고 나머지는 사전 용어다.
///
/// 두 규칙 중 하나가 맞으면 지운다. D-43 의 규칙([`strip_whole_list_echo`])은 선택 용어까지 세고 철자 그대로를 요구하고,
/// D-65 의 규칙([`strip_echo_after_selection_slots`])은 선택 용어 자리를 아무 낱말로 받는 대신 사전 용어만 센다. 둘 중
/// 하나만 두면 다른 쪽이 지우던 덤프가 남는다(예: 사전 용어 2개 + 선택 용어를 철자 그대로 쏟은 덤프는 D-43 규칙만 맞는다).
/// 다른 계열은 용어를 다른 꼴로 실으므로 보지 않는다.
fn strip_vocabulary_echo<'a>(
    arch: &str,
    text: &'a str,
    vocabulary: &[String],
    context_terms: usize,
) -> Option<&'a str> {
    if !arch.eq_ignore_ascii_case(QWEN3_ASR) {
        return None;
    }
    strip_whole_list_echo(text, vocabulary)
        .or_else(|| strip_echo_after_selection_slots(text, vocabulary, context_terms))
}

/// D-43: 실은 용어 전부(선택 용어 포함, 빈 것은 빼고)가 [`MIN_ECHO_TERMS`] 개 이상이고, 텍스트가 그 목록을 엔진이 실은 꼴
/// 그대로 맨 앞에 담으면 지운다. 용어의 순서·철자·대소문자가 같아야 하고, 허용하는 변형은 앞 공백과 낱말 사이 공백의
/// 개수·종류뿐이다. 덤프 바로 뒤는 끝·공백·[`ECHO_TRAILING_PUNCTUATION`] 이어야 하고(`Tauri앱` 처럼 붙어 있으면 지우지
/// 않는다), 뒤따르는 공백·문장 부호도 함께 지운다.
fn strip_whole_list_echo<'a>(text: &'a str, vocabulary: &[String]) -> Option<&'a str> {
    let loaded_terms = vocabulary
        .iter()
        .filter(|term| !term.trim().is_empty())
        .count();
    if loaded_terms < MIN_ECHO_TERMS {
        return None;
    }
    let mut words = vocabulary.iter().flat_map(|term| term.split_whitespace());
    let mut rest = text.trim_start().strip_prefix(words.next()?)?;
    for word in words {
        let spaced = rest.trim_start();
        if spaced.len() == rest.len() {
            return None;
        }
        rest = spaced.strip_prefix(word)?;
    }
    after_echo(rest)
}

/// D-65: 맨 앞의 선택 용어 자리(`context_terms` 중 빈 것을 뺀 수만큼) 뒤에 사전 용어가 다 나오면 지운다.
///
/// - 사전 용어(빈 것은 빼고)가 [`MIN_ECHO_TERMS`] 개보다 적으면 지우지 않는다. 선택 용어는 세지 않는다.
/// - 선택 용어 자리는 아무 낱말이어도 된다. 모델이 영어 일반 낱말을 음차하기 때문이다(`alpha` → 「알파」). 낱말 하나는
///   공백·쉼표가 아닌 글자가 이어진 것이다.
/// - 그 뒤의 사전 용어는 실은 순서·철자·대소문자 그대로 다 나와야 한다.
/// - 낱말 사이는 공백·쉼표가 하나 이상 이어진 것이면 된다([`is_echo_separator`]).
/// - 덤프 뒤는 [`strip_whole_list_echo`] 와 같다.
fn strip_echo_after_selection_slots<'a>(
    text: &'a str,
    vocabulary: &[String],
    context_terms: usize,
) -> Option<&'a str> {
    let loaded = |term: &&String| !term.trim().is_empty();
    let (context, dictionary) = vocabulary.split_at(context_terms.min(vocabulary.len()));
    if dictionary.iter().filter(loaded).count() < MIN_ECHO_TERMS {
        return None;
    }
    let slots = context.iter().filter(loaded).count();
    let mut rest = text.trim_start();
    let mut first = true;
    // 첫 낱말 앞에는 구분자가 없고, 그 뒤 낱말마다 앞에 구분자가 하나 이상 있어야 한다.
    let mut next_word = |rest: &'a str| -> Option<&'a str> {
        if std::mem::take(&mut first) {
            return Some(rest);
        }
        let skipped = rest.trim_start_matches(is_echo_separator);
        (skipped.len() < rest.len()).then_some(skipped)
    };
    for _ in 0..slots {
        rest = next_word(rest)?;
        let end = rest.find(is_echo_separator).unwrap_or(rest.len());
        if end == 0 {
            return None;
        }
        rest = &rest[end..];
    }
    for word in dictionary.iter().flat_map(|term| term.split_whitespace()) {
        rest = next_word(rest)?.strip_prefix(word)?;
    }
    after_echo(rest)
}

/// 덤프 바로 뒤가 끝·공백·[`ECHO_TRAILING_PUNCTUATION`] 이면 그것들을 뗀 나머지, 아니면 `None`.
fn after_echo(rest: &str) -> Option<&str> {
    let boundary = |c: char| c.is_whitespace() || ECHO_TRAILING_PUNCTUATION.contains(&c);
    match rest.chars().next() {
        Some(c) if !boundary(c) => None,
        _ => Some(rest.trim_start_matches(boundary)),
    }
}

/// 실은 용어 목록의 앞 몇 개가 선택 용어인가(D-65). 용어를 싣지 않았으면 선택 용어 자리도 없다.
fn sent_context_terms(request: &SttRequest, run: &RunOptions) -> usize {
    if run.vocabulary.is_empty() {
        0
    } else {
        request.context_terms.min(run.vocabulary.len())
    }
}

fn run_options(request: &SttRequest, capabilities: SttCapabilities, model: &str) -> RunOptions {
    let mut run = RunOptions {
        language: request.language.clone(),
        ..RunOptions::default()
    };
    if !request.vocabulary.is_empty() {
        if capabilities.vocabulary {
            run.vocabulary = request.vocabulary.clone();
        } else {
            warn!(
                model,
                terms = request.vocabulary.len(),
                "model takes no vocabulary; dropped it"
            );
        }
    }
    if let Some(prompt) = &request.context_prompt {
        if capabilities.context_prompt {
            run.prompt = Some(prompt.expose().clone());
        } else {
            warn!(
                model,
                prompt_chars = prompt.char_len(),
                "model takes no context prompt; dropped it"
            );
        }
    }
    run
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> SttRequest {
        SttRequest {
            pcm: Arc::from(vec![0.0f32; 160]),
            language: Some("ko".into()),
            vocabulary: vec!["쿠버네티스".into(), "kubectl".into()],
            context_terms: 0,
            context_prompt: Some(Sensitive::from("앞 조각에서 말한 내용")),
        }
    }

    const ALL: SttCapabilities = SttCapabilities {
        vocabulary: true,
        context_prompt: true,
        audio_leaves_device: false,
    };

    /// 워커를 실제로 멈춘 경우에만 다음 전사의 준비 운전을 표시한다. 이미 끝난 전사는 워커를 건드리지 않는다.
    #[test]
    fn stopping_the_worker_marks_the_next_transcription_for_warm_up() {
        let engine = EngineSupervisor::new(false);
        let reload = Arc::new(AtomicBool::new(false));

        let settled = Arc::new(AtomicBool::new(true));
        stop_unless_settled(&engine, &settled, &reload);
        assert!(
            !reload.load(Ordering::SeqCst),
            "a finished transcription keeps the worker"
        );

        let settled = Arc::new(AtomicBool::new(false));
        stop_unless_settled(&engine, &settled, &reload);
        assert!(reload.load(Ordering::SeqCst));
    }

    /// 준비 운전 횟수와 전사 횟수를 센다.
    #[derive(Default)]
    struct Calls {
        warm_up: std::cell::Cell<u32>,
        transcribe: std::cell::Cell<u32>,
    }

    impl Calls {
        fn run(
            &self,
            reload: &AtomicBool,
            warm_up: Result<Duration, EngineError>,
        ) -> Result<(), EngineError> {
            warm_up_then(
                reload,
                "m",
                || {
                    self.warm_up.set(self.warm_up.get() + 1);
                    warm_up
                },
                || {
                    self.transcribe.set(self.transcribe.get() + 1);
                    Ok(())
                },
            )
        }
    }

    #[test]
    fn the_first_transcription_after_a_reload_warms_up_once() {
        let calls = Calls::default();
        let reload = AtomicBool::new(true);

        calls.run(&reload, Ok(Duration::ZERO)).unwrap();
        assert_eq!((calls.warm_up.get(), calls.transcribe.get()), (1, 1));
        assert!(!reload.load(Ordering::SeqCst));

        calls.run(&reload, Ok(Duration::ZERO)).unwrap();
        assert_eq!((calls.warm_up.get(), calls.transcribe.get()), (1, 2));
    }

    /// 준비 운전 중에 취소되면 버려진 발화를 새 워커로 보내지 않는다. 다음 전사가 다시 준비 운전을 한다.
    #[test]
    fn a_cancelled_warm_up_does_not_send_the_transcription() {
        let calls = Calls::default();
        let reload = AtomicBool::new(true);

        let result = calls.run(&reload, Err(EngineError::Cancelled));

        assert!(matches!(result, Err(EngineError::Cancelled)), "{result:?}");
        assert_eq!((calls.warm_up.get(), calls.transcribe.get()), (1, 0));
        assert!(reload.load(Ordering::SeqCst));
    }

    const LOG_CHILD_ENV: &str = "TALKLOFT_ENGINE_LOG_CHILD";

    /// 로그를 보는 시험의 몸통 `child`(ignored)를 이 시험 바이너리의 자식 프로세스로 돌린다(runtime `settings/tests.rs`
    /// 와 같은 방식). 범위 구독자(`set_default`)로 보면, 병렬로 도는 다른 시험이 구독자 없이 같은 로그 자리를 먼저
    /// 지날 때 tracing 이 그 자리를 「받는 구독자 없음」으로 기억해 두어 줄이 가끔 빠진다.
    fn run_log_child(child: &str) {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                child,
                "--nocapture",
                "--test-threads=1",
            ])
            .env(LOG_CHILD_ENV, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains(&format!("test {child} ... ok")),
            "{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// 자식 프로세스에서 `info` 이상 로그를 전역 구독자로 모은다. 돌려준 함수가 지금까지 모은 글을 낸다.
    /// 자식이 아니면(그냥 `--ignored` 로 돈 것) `None` 이다.
    fn capture_logs() -> Option<impl Fn() -> String> {
        std::env::var_os(LOG_CHILD_ENV)?;
        #[derive(Clone, Default)]
        struct Buf(Arc<std::sync::Mutex<Vec<u8>>>);
        impl std::io::Write for Buf {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let buf = Buf::default();
        let writer = buf.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::set_global_default(subscriber).unwrap();
        Some(move || String::from_utf8(buf.0.lock().unwrap().clone()).unwrap())
    }

    /// 다시 올린 뒤 준비 운전에 든 시간을 남긴다(처음 올릴 때처럼). 그만큼 그 발화가 늦어진다.
    #[test]
    fn the_reload_warm_up_time_is_logged() {
        run_log_child("stt::tests::the_reload_warm_up_time_is_logged_child");
    }

    #[test]
    #[ignore = "자식 프로세스 전용: the_reload_warm_up_time_is_logged 가 띄운다"]
    fn the_reload_warm_up_time_is_logged_child() {
        let Some(logs) = capture_logs() else {
            return;
        };

        let calls = Calls::default();
        let reload = AtomicBool::new(true);
        calls.run(&reload, Ok(Duration::from_millis(420))).unwrap();
        calls.run(&reload, Ok(Duration::from_millis(999))).unwrap();

        let logs = logs();
        assert_eq!(
            logs.matches("reloaded model warmed up").count(),
            1,
            "{logs}"
        );
        assert!(logs.contains("warm_up_ms=420"), "{logs}");
    }

    /// D-42: 받지 않는 필드는 모델을 올릴 때 `info` 한 번. 다 받는 모델은 남기지 않는다.
    #[test]
    fn unused_request_fields_are_logged_once_at_load() {
        run_log_child("stt::tests::unused_request_fields_are_logged_once_at_load_child");
    }

    #[test]
    #[ignore = "자식 프로세스 전용: unused_request_fields_are_logged_once_at_load 가 띄운다"]
    fn unused_request_fields_are_logged_once_at_load_child() {
        let Some(logs) = capture_logs() else {
            return;
        };
        log_unused_fields("whisper-small", stt_capabilities("whisper", true, true));
        log_unused_fields("qwen3-asr", stt_capabilities("qwen3_asr", true, true));
        log_unused_fields("no-prompt", stt_capabilities("other", true, false));
        log_unused_fields("bare", stt_capabilities("other", false, false));
        let logs = logs();
        let lines: Vec<&str> = logs
            .lines()
            .filter(|l| l.contains("model takes no"))
            .collect();
        assert_eq!(lines.len(), 3, "{logs}");
        assert!(lines.iter().all(|l| l.contains("INFO")), "{logs}");
        // 문구는 실제로 빼는 필드만 말한다. Whisper 는 문맥 프롬프트를 받는다.
        assert!(lines[0].contains("whisper-small"), "{logs}");
        assert!(
            lines[0].contains("model takes no vocabulary; requests leave it out"),
            "{logs}"
        );
        assert!(lines[0].contains("vocabulary=false"), "{logs}");
        assert!(lines[0].contains("context_prompt=true"), "{logs}");
        assert!(
            lines[1].contains("model takes no context prompt; requests leave it out"),
            "{logs}"
        );
        assert!(
            lines[2]
                .contains("model takes no vocabulary or context prompt; requests leave them out"),
            "{logs}"
        );
    }

    #[test]
    fn a_failed_warm_up_still_transcribes() {
        let calls = Calls::default();
        let reload = AtomicBool::new(true);

        calls
            .run(&reload, Err(EngineError::Failed("gpu".into())))
            .unwrap();

        assert_eq!((calls.warm_up.get(), calls.transcribe.get()), (1, 1));
        assert!(!reload.load(Ordering::SeqCst));
    }

    /// 취소로 워커를 멈춘 뒤 첫 전사는 모델을 다시 올리면서 준비 운전을 한 번 한다. 다음 전사부터는 하지 않는다.
    /// 모델 파일이 필요하다(없으면 ignored):
    /// `TALKLOFT_TEST_MODEL=<gguf> TALKLOFT_TEST_WAV=<16 kHz mono wav> cargo test -p talkloft-engine --lib reload -- --ignored --nocapture`
    #[test]
    #[ignore = "needs TALKLOFT_TEST_MODEL and TALKLOFT_TEST_WAV"]
    fn first_transcription_after_a_cancel_warms_up_the_reloaded_model() {
        let model = std::env::var_os("TALKLOFT_TEST_MODEL").expect("set TALKLOFT_TEST_MODEL");
        let wav = std::env::var_os("TALKLOFT_TEST_WAV").expect("set TALKLOFT_TEST_WAV");
        let mut reader = hound::WavReader::open(wav).expect("read wav");
        let pcm: Vec<f32> = reader
            .samples::<i16>()
            .map(|s| s.expect("wav sample") as f32 / 32768.0)
            .collect();
        let request = SttRequest {
            pcm: Arc::from(pcm),
            language: Some("ko".into()),
            vocabulary: Vec::new(),
            context_terms: 0,
            context_prompt: None,
        };
        let stt = TranscribeCppStt::load(
            EngineSupervisor::new(true),
            ModelSpec::from_path("test-model", PathBuf::from(model)),
        )
        .expect("load");

        stt.cancel();
        assert!(stt.reload_pending.load(Ordering::SeqCst));
        let started = Instant::now();
        stt.transcribe_blocking(&request)
            .expect("transcribe after reload");
        eprintln!(
            "after cancel: reload + warm-up + transcribe = {:?}",
            started.elapsed()
        );
        assert!(!stt.reload_pending.load(Ordering::SeqCst));
        let started = Instant::now();
        stt.transcribe_blocking(&request)
            .expect("second transcribe");
        eprintln!(
            "next utterance, model already warm: {:?}",
            started.elapsed()
        );
    }

    /// 다른 모델이 올라간 뒤에도 핸들은 자기 모델로 전사한다(엔진이 바꿔 올린다). 서로 다른 모델 두 개가 필요하다
    /// (없으면 ignored):
    /// `cargo build -p talkloft && TALKLOFT_TRANSCRIBE_WORKER_EXE=$PWD/target/debug/talkloft TALKLOFT_TEST_MODEL=<gguf>
    /// TALKLOFT_TEST_MODEL_OTHER=<다른 모델 gguf> cargo test -p talkloft-engine --lib own_model -- --ignored --nocapture`
    #[test]
    #[ignore = "needs TALKLOFT_TEST_MODEL, TALKLOFT_TEST_MODEL_OTHER and TALKLOFT_TRANSCRIBE_WORKER_EXE"]
    fn a_handle_transcribes_on_its_own_model_after_another_was_loaded() {
        let model = std::env::var_os("TALKLOFT_TEST_MODEL").expect("set TALKLOFT_TEST_MODEL");
        let other =
            std::env::var_os("TALKLOFT_TEST_MODEL_OTHER").expect("set TALKLOFT_TEST_MODEL_OTHER");
        let engine = EngineSupervisor::new(true);
        let first = TranscribeCppStt::load(engine.clone(), ModelSpec::from_path("first", model))
            .expect("load first");
        let second = TranscribeCppStt::load(engine.clone(), ModelSpec::from_path("second", other))
            .expect("load second");
        let variant = |stt: &TranscribeCppStt| stt.loaded.variant.clone();
        let current = || engine.loaded().expect("a model is loaded").variant;
        assert_ne!(
            variant(&first),
            variant(&second),
            "pick two different models"
        );
        assert_eq!(current(), variant(&second));

        let silence = SttRequest {
            pcm: Arc::from(vec![0.0f32; WARM_UP_SAMPLES]),
            language: Some("ko".into()),
            vocabulary: Vec::new(),
            context_terms: 0,
            context_prompt: None,
        };
        // 앞 핸들이 쥔 녹음의 다음 조각: 지금 올라간 다른 모델이 아니라 제 모델로 전사한다.
        first
            .transcribe_blocking(&silence)
            .expect("first after second");
        assert_eq!(current(), variant(&first));
        second
            .transcribe_blocking(&silence)
            .expect("second after first");
        assert_eq!(current(), variant(&second));
    }

    /// 요청표를 받은 뒤 엔진에 보내기 전에 온 취소는 그 전사를 멈춘다(모델이 필요하다, 위와 같은 명령).
    #[test]
    #[ignore = "needs TALKLOFT_TEST_MODEL and TALKLOFT_TRANSCRIBE_WORKER_EXE"]
    fn a_cancel_before_the_blocking_call_stops_it() {
        let model = std::env::var_os("TALKLOFT_TEST_MODEL").expect("set TALKLOFT_TEST_MODEL");
        let stt = TranscribeCppStt::load(
            EngineSupervisor::new(true),
            ModelSpec::from_path("test-model", PathBuf::from(model)),
        )
        .expect("load");
        let silence = SttRequest {
            pcm: Arc::from(vec![0.0f32; WARM_UP_SAMPLES * 5]),
            language: Some("ko".into()),
            vocabulary: Vec::new(),
            context_terms: 0,
            context_prompt: None,
        };
        let ticket = stt.ticket();
        stt.engine.cancel();
        let started = Instant::now();
        let result = stt.transcribe_blocking_with(&silence, ticket);
        assert!(matches!(result, Err(EngineError::Cancelled)), "{result:?}");
        eprintln!("cancelled before the call: {:?}", started.elapsed());
        // 취소가 워커를 건드리지 않았으므로(보낸 것이 없다) 다음 전사는 그대로 된다.
        stt.transcribe_blocking(&silence)
            .expect("next transcription");
    }

    /// 블로킹 작업이 시작되기 전에 온 취소: 버려진 전사가 엔진에 가지 않는다(준비 운전도 하지 않아 다음 전사 몫으로
    /// 남는다). 블로킹 스레드를 하나로 묶고 미리 막아 두어 「시작 전」을 만든다. 모델이 필요하다(위와 같은 명령).
    #[test]
    #[ignore = "needs TALKLOFT_TEST_MODEL and TALKLOFT_TRANSCRIBE_WORKER_EXE"]
    fn a_cancel_before_the_blocking_task_starts_sends_nothing() {
        let model = std::env::var_os("TALKLOFT_TEST_MODEL").expect("set TALKLOFT_TEST_MODEL");
        let stt = TranscribeCppStt::load(
            EngineSupervisor::new(true),
            ModelSpec::from_path("test-model", PathBuf::from(model)),
        )
        .expect("load");
        let rt = tokio::runtime::Builder::new_current_thread()
            .max_blocking_threads(1)
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (release, wait) = std::sync::mpsc::channel::<()>();
            let blocker = tokio::task::spawn_blocking(move || wait.recv());
            let cancel = CancelToken::new();
            let task = {
                let stt = stt.clone();
                let cancel = cancel.clone();
                let silence = SttRequest {
                    pcm: Arc::from(vec![0.0f32; WARM_UP_SAMPLES]),
                    language: Some("ko".into()),
                    vocabulary: Vec::new(),
                    context_terms: 0,
                    context_prompt: None,
                };
                tokio::spawn(async move { stt.transcribe(silence, cancel).await })
            };
            // 전사 작업이 블로킹 일을 줄 세우고 기다리기 시작할 때까지 돌린다.
            for _ in 0..10 {
                tokio::task::yield_now().await;
            }
            cancel.cancel();
            let result = task.await.unwrap();
            assert!(
                matches!(result, Err(ProviderError::Cancelled)),
                "{result:?}"
            );
            release.send(()).unwrap();
            blocker.await.unwrap().unwrap();
            // 블로킹 스레드가 하나라 줄 선 순서대로 돈다: 이 작업이 끝나면 버려진 전사의 블로킹 일도 끝났다.
            tokio::task::spawn_blocking(|| ()).await.unwrap();
        });
        // 취소가 워커를 멈췄다고 표시했고, 버려진 전사는 그 표시를 쓰지(준비 운전을 하지) 않았다.
        assert!(stt.reload_pending.load(Ordering::SeqCst));
    }

    #[test]
    fn request_fields_reach_the_run_options() {
        let run = run_options(&request(), ALL, "m");
        assert_eq!(run.language.as_deref(), Some("ko"));
        assert_eq!(run.vocabulary, ["쿠버네티스", "kubectl"]);
        assert_eq!(run.prompt.as_deref(), Some("앞 조각에서 말한 내용"));
    }

    /// D-39: Whisper 는 엔진이 용어를 받는다고 해도 넘기지 않는다. 문맥은 넘긴다. 다른 계열은 그대로 넘긴다.
    #[test]
    fn whisper_gets_no_vocabulary_but_other_models_do() {
        let whisper = stt_capabilities("whisper", true, true);
        assert!(!whisper.vocabulary);
        let run = run_options(&request(), whisper, "whisper-small");
        assert!(run.vocabulary.is_empty());
        assert_eq!(run.prompt.as_deref(), Some("앞 조각에서 말한 내용"));

        let qwen = stt_capabilities("qwen3_asr", true, true);
        assert_eq!(qwen, ALL);
        let run = run_options(&request(), qwen, "qwen3-asr-1.7b");
        assert_eq!(run.vocabulary, ["쿠버네티스", "kubectl"]);

        // 엔진이 받지 않는다고 하면 계열과 상관없이 넘기지 않는다.
        assert!(!stt_capabilities("qwen3_asr", false, true).vocabulary);
    }

    fn dictionary() -> Vec<String> {
        ["React", "useEffect", "Kubernetes", "talkloft", "Tauri"]
            .map(String::from)
            .to_vec()
    }

    /// D-43·D-65: Qwen3-ASR 이 실은 용어 목록을 통째로 맨 앞에 받아쓴 것만 지운다. 허용하는 변형은 앞 공백, 낱말 사이
    /// 구분자(공백·쉼표)의 개수·종류, 덤프 뒤의 공백·문장 부호뿐이다.
    #[test]
    fn a_qwen_vocabulary_echo_is_removed_only_as_the_whole_list_in_front() {
        let terms = dictionary();
        let strip = |text| strip_vocabulary_echo("qwen3_asr", text, &terms, 0);

        assert_eq!(
            strip("React useEffect Kubernetes talkloft Tauri 배포 스크립트 고쳐 줘"),
            Some("배포 스크립트 고쳐 줘")
        );
        assert_eq!(
            strip("  React  useEffect\tKubernetes\ntalkloft Tauri. 배포"),
            Some("배포")
        );
        assert_eq!(
            strip("React useEffect Kubernetes talkloft Tauri,배포"),
            Some("배포")
        );
        assert_eq!(strip("React useEffect Kubernetes talkloft Tauri"), Some(""));
        assert_eq!(
            strip("React useEffect Kubernetes talkloft Tauri?"),
            Some("")
        );
        // 쉼표로 이은 것(D-65). 쉼표 뒤 공백은 없어도 된다.
        assert_eq!(
            strip("React, useEffect, Kubernetes, talkloft, Tauri. 배포"),
            Some("배포")
        );
        assert_eq!(
            strip("React,useEffect , Kubernetes talkloft,Tauri"),
            Some("")
        );

        for text in [
            "React useEffect Kubernetes talkloft 배포", // 일부만
            "React; useEffect; Kubernetes; talkloft; Tauri 배포", // 다른 구분자
            "react useeffect kubernetes talkloft tauri 배포", // 대소문자
            "useEffect React Kubernetes talkloft Tauri 배포", // 순서
            "ReactuseEffect Kubernetes talkloft Tauri 배포", // 낱말 사이 공백 없음
            "React useEffect Kubernetes talkloft Tauri앱 배포", // 마지막 용어에 붙은 말
            "배포 React useEffect Kubernetes talkloft Tauri", // 맨 앞이 아님
            "React에서 useEffect 쓸 때",
        ] {
            assert_eq!(strip(text), None, "{text}");
        }

        // 다른 계열은 용어를 다른 꼴로 싣는다. 실은 용어가 없으면 지울 것도 없다.
        let echo = "React useEffect Kubernetes talkloft Tauri 배포";
        assert_eq!(strip_vocabulary_echo("whisper", echo, &terms, 0), None);
        assert_eq!(strip_vocabulary_echo("qwen3_asr", echo, &[], 0), None);

        // 엔진처럼 빈 용어는 빼고, 여러 낱말 용어는 낱말마다 본다.
        let multi = vec![
            "React Testing Library".to_owned(),
            "  ".to_owned(),
            "Vitest".to_owned(),
            "Playwright".to_owned(),
        ];
        assert_eq!(
            strip_vocabulary_echo(
                "qwen3_asr",
                "React Testing Library Vitest Playwright 시험",
                &multi,
                0
            ),
            Some("시험")
        );
    }

    /// 선택 텍스트 ` alpha beta` 의 용어 둘을 사전 용어 앞에 실은 목록(D-20 맥락 방식).
    fn with_selection() -> Vec<String> {
        ["alpha", "beta"]
            .into_iter()
            .map(String::from)
            .chain(dictionary())
            .collect()
    }

    /// D-65: 맥락 방식의 덤프(2026-11-17 진단 기록 「증상」). 맨 앞의 선택 용어 자리는 그 개수만큼 아무 낱말이어도 되고
    /// (모델이 음차한다), 쉼표로 이어도 지운다. 기록된 다섯 발화의 꼴(쉼표 넷, 공백 하나)에 말소리를 이어 붙인 것이다.
    #[test]
    fn an_echo_with_selection_terms_in_front_is_removed() {
        let terms = with_selection();
        let strip = |text| strip_vocabulary_echo("qwen3_asr", text, &terms, 2);

        for (text, rest) in [
            (
                "알파, 베타, React, useEffect, Kubernetes, talkloft, Tauri 오늘 배포 끝났어.",
                "오늘 배포 끝났어.",
            ),
            (
                "알파 베타 React useEffect Kubernetes talkloft Tauri 회의 자료 보내 줘.",
                "회의 자료 보내 줘.",
            ),
            (
                "알파, 베타, React, useEffect, Kubernetes, talkloft, Tauri. 테스트 다시 돌려 볼게.",
                "테스트 다시 돌려 볼게.",
            ),
            (
                "알파, 베타, React, useEffect, Kubernetes, talkloft, Tauri, 점심 먹고 이어서 하자.",
                "점심 먹고 이어서 하자.",
            ),
            (
                "알파, 베타, React, useEffect, Kubernetes, talkloft, Tauri",
                "",
            ),
            // 원래 철자, 섞인 구분자도 같다.
            (
                "alpha, beta React,useEffect Kubernetes, talkloft, Tauri 확인했어",
                "확인했어",
            ),
        ] {
            assert_eq!(strip(text), Some(rest), "{text}");
        }
    }

    /// D-65: 넓힌 지우기가 정상 발화를 지우지 않는다. 선택 용어 자리 뒤에 사전 용어가 순서대로 다 나와야 하고, 사전 용어가
    /// 2개 이하이면 지우지 않는다.
    #[test]
    fn selection_slots_do_not_strip_normal_speech() {
        let terms = with_selection();
        let strip = |text| strip_vocabulary_echo("qwen3_asr", text, &terms, 2);

        for text in [
            // 정상 발화가 용어로 시작한다.
            "알파 베타 React 쪽 고쳐 줘",
            "React 컴포넌트에서 useEffect 쓸 때 알려 줘",
            "alpha 브랜치에 Kubernetes 설정 올렸어",
            // 일부만 쏟았다.
            "알파, 베타, React, useEffect, Kubernetes 배포",
            "알파, 베타, React, useEffect, Kubernetes, talkloft, Tauri앱 배포",
            // 선택 용어를 빼고 사전 용어만 쏟았다(자리 수가 다르다).
            "React, useEffect, Kubernetes, talkloft, Tauri 배포",
            "알파, React, useEffect, Kubernetes, talkloft, Tauri 배포",
            // 순서가 바뀌었다.
            "알파, 베타, useEffect, React, Kubernetes, talkloft, Tauri 배포",
            "React, useEffect, Kubernetes, talkloft, Tauri, 알파, 베타 배포",
            // 맨 앞이 아니다.
            "그래서 알파, 베타, React, useEffect, Kubernetes, talkloft, Tauri",
        ] {
            assert_eq!(strip(text), None, "{text}");
        }

        // 사전 용어가 2개 이하이면 음차한 선택 용어 자리는 받지 않는다(철자 그대로의 덤프는 아래 시험).
        let two = ["alpha", "beta", "gamma", "React", "Tauri"].map(String::from);
        let echo = "알파, 베타, 감마, React, Tauri 배포";
        assert_eq!(strip_vocabulary_echo("qwen3_asr", echo, &two, 3), None);
        // 같은 목록에서 선택 용어 수를 모르면(0) 앞 낱말이 사전 용어와 맞지 않아 지우지 않는다.
        assert_eq!(strip_vocabulary_echo("qwen3_asr", echo, &two, 0), None);
    }

    /// D-65 리뷰: 선택 용어까지 세어 3개가 넘으면 철자 그대로 공백으로 쏟은 덤프는 D-43 처럼 지운다. 사전 용어가 2개
    /// 이하이거나 사전 용어를 껐을 때(`stt.use_vocabulary: false`, 선택 용어는 그래도 STT 에 간다)도 그렇다. 이 갈래는
    /// D-43 과 같아 쉼표·일부만 쏟은 꼴은 지우지 않는다.
    #[test]
    fn a_verbatim_echo_counting_selection_terms_is_still_removed() {
        let strip = |text, terms: &[&str], context| {
            let terms: Vec<String> = terms.iter().map(|t| (*t).to_owned()).collect();
            strip_vocabulary_echo("qwen3_asr", text, &terms, context).map(str::to_owned)
        };

        // 사전 용어 0개 + 선택 용어 3개.
        let selection_only = ["alpha", "beta", "gamma"];
        assert_eq!(
            strip("alpha beta gamma 배포", &selection_only, 3),
            Some("배포".to_owned())
        );
        // 사전 용어 2개 + 선택 용어 2개.
        let small = ["alpha", "beta", "React", "Tauri"];
        assert_eq!(
            strip("alpha beta React Tauri 배포", &small, 2),
            Some("배포".to_owned())
        );
        assert_eq!(
            strip("  alpha  beta React Tauri.", &small, 2),
            Some(String::new())
        );

        for text in [
            "alpha, beta, React, Tauri 배포", // 쉼표: D-43 규칙은 공백만 받는다
            "알파 베타 React Tauri 배포",     // 음차: 사전 용어가 2개라 자리 규칙도 안 맞는다
            "alpha beta React 배포",          // 일부만
            "beta alpha React Tauri 배포",    // 순서
        ] {
            assert_eq!(strip(text, &small, 2), None, "{text}");
        }
        // 실은 용어가 모두 2개 이하면 어느 규칙도 지우지 않는다.
        assert_eq!(strip("alpha React 배포", &["alpha", "React"], 1), None);
    }

    /// D-43: 실은 용어가 2개 이하면 덤프처럼 보여도 지우지 않는다 — 그 용어로 말을 시작하는 정상 발화와 가를 수
    /// 없다. 빈 용어는 세지 않는다. 3개부터는 통째로 받아쓴 목록을 지운다.
    #[test]
    fn a_vocabulary_of_two_or_fewer_terms_is_never_stripped() {
        let qwen = |text, terms: &[&str]| {
            let terms: Vec<String> = terms.iter().map(|t| (*t).to_owned()).collect();
            strip_vocabulary_echo("qwen3_asr", text, &terms, 0).map(str::to_owned)
        };

        for text in ["React 컴포넌트 고쳐 줘", "React.", "React, Vue 비교"] {
            assert_eq!(qwen(text, &["React"]), None, "{text}");
        }
        assert_eq!(
            qwen("React useEffect 훅에서", &["React", "useEffect"]),
            None
        );
        assert_eq!(
            qwen("React useEffect 훅에서", &["React", " ", "useEffect"]),
            None
        );

        assert_eq!(
            qwen(
                "React useEffect Tauri 배포",
                &["React", "useEffect", "Tauri"]
            ),
            Some("배포".to_owned())
        );
        assert_eq!(
            qwen("React useEffect Tauri.", &["React", "useEffect", "Tauri"]),
            Some(String::new())
        );
    }

    /// D-43: 전사 결과의 텍스트와 첫 조각에서 덤프를 지우고 지웠다고 알린다. 이 요청에 용어를 싣지 않았으면
    /// (`stt.use_vocabulary: false`) 같은 말로 시작해도 그대로 둔다.
    #[test]
    fn the_engine_output_loses_the_echo_of_the_vocabulary_it_was_sent() {
        let terms = dictionary();
        let segments = || {
            vec![
                TimedSegment {
                    t0_ms: 0,
                    t1_ms: 0,
                    text: Sensitive::from(" React useEffect Kubernetes talkloft Tauri 배포 "),
                },
                TimedSegment {
                    t0_ms: 0,
                    t1_ms: 0,
                    text: Sensitive::from("다음"),
                },
            ]
        };
        let text = " React useEffect Kubernetes talkloft Tauri 배포 다음 ";

        let sent = clean_output("qwen3_asr", text, segments(), &terms, 0);
        assert!(sent.vocabulary_echo_removed);
        assert_eq!(sent.text.expose(), "배포 다음");
        assert_eq!(sent.segments[0].text.expose(), "배포");
        assert_eq!(sent.segments[1].text.expose(), "다음");

        let not_sent = clean_output("qwen3_asr", text, segments(), &[], 0);
        assert!(!not_sent.vocabulary_echo_removed);
        assert_eq!(
            not_sent.text.expose(),
            "React useEffect Kubernetes talkloft Tauri 배포 다음"
        );

        let only_echo = clean_output(
            "qwen3_asr",
            "React useEffect Kubernetes talkloft Tauri.",
            Vec::new(),
            &terms,
            0,
        );
        assert!(only_echo.vocabulary_echo_removed);
        assert_eq!(only_echo.text.expose(), "");

        // 선택 용어 수를 받아 첫 조각에서도 그만큼 자리를 둔다(D-65).
        let selection = with_selection();
        let echoed = || {
            vec![TimedSegment {
                t0_ms: 0,
                t1_ms: 0,
                text: Sensitive::from("알파, 베타, React, useEffect, Kubernetes, talkloft, Tauri"),
            }]
        };
        let with_count = clean_output(
            "qwen3_asr",
            "알파, 베타, React, useEffect, Kubernetes, talkloft, Tauri",
            echoed(),
            &selection,
            2,
        );
        assert!(with_count.vocabulary_echo_removed);
        assert_eq!(with_count.text.expose(), "");
        assert_eq!(with_count.segments[0].text.expose(), "");
        let without_count = clean_output(
            "qwen3_asr",
            "알파, 베타, React, useEffect, Kubernetes, talkloft, Tauri",
            echoed(),
            &selection,
            0,
        );
        assert!(!without_count.vocabulary_echo_removed);
    }

    /// D-65: 요청이 알린 선택 용어 수가 지우기까지 간다. 용어를 버린 요청에서는 0이다.
    #[test]
    fn the_context_term_count_follows_the_sent_vocabulary() {
        let req = SttRequest {
            context_terms: 1,
            ..request()
        };
        assert_eq!(sent_context_terms(&req, &run_options(&req, ALL, "m")), 1);
        let dropped = run_options(&req, SttCapabilities::default(), "m");
        assert_eq!(sent_context_terms(&req, &dropped), 0);
    }

    #[test]
    fn unsupported_fields_are_dropped() {
        let run = run_options(&request(), SttCapabilities::default(), "m");
        assert!(run.vocabulary.is_empty());
        assert!(run.prompt.is_none());
        assert_eq!(run.language.as_deref(), Some("ko"));
    }

    /// nemotron-3.5-asr-streaming 은 언어를 `ko-KR` 처럼 지역까지 붙여 알리고 그 표기만 받는다. `ko` 를 그대로
    /// 보내면 엔진이 `unsupported language` 로 모든 조각을 거부한다.
    #[test]
    fn the_language_is_spelled_the_way_the_model_lists_it() {
        let nemotron: Vec<String> = ["en-US", "en-GB", "ko-KR"].map(String::from).into();
        assert_eq!(
            model_language(Some("ko"), &nemotron).as_deref(),
            Some("ko-KR")
        );
        // 같은 언어가 여럿이면 모델이 먼저 알린 것.
        assert_eq!(
            model_language(Some("EN"), &nemotron).as_deref(),
            Some("en-US")
        );
        // 모델이 그대로 받는 값과 자동 감지는 바꾸지 않는다.
        assert_eq!(
            model_language(Some("en-GB"), &nemotron).as_deref(),
            Some("en-GB")
        );
        assert_eq!(model_language(None, &nemotron), None);
        let qwen: Vec<String> = ["en", "ko", "zh"].map(String::from).into();
        assert_eq!(model_language(Some("ko"), &qwen).as_deref(), Some("ko"));
        // 언어를 알리지 않는 모델, 그 언어가 없는 모델에는 받은 값을 그대로 보낸다(없는 언어는 엔진이 거부한다).
        assert_eq!(model_language(Some("ko"), &[]).as_deref(), Some("ko"));
        let english: Vec<String> = ["en-US"].map(String::from).into();
        assert_eq!(model_language(Some("ko"), &english).as_deref(), Some("ko"));
    }

    /// 규칙 3: Debug 로 찍어도 내용이 나가지 않는다.
    #[test]
    fn debug_output_carries_no_content() {
        let result = EngineResult {
            text: Sensitive::from("카나리아 문장 7f3a"),
            language: Some("ko".into()),
            elapsed: Duration::from_millis(5),
            model: "whisper-small".into(),
            segments: vec![TimedSegment {
                t0_ms: 0,
                t1_ms: 900,
                text: Sensitive::from("카나리아 문장 7f3a"),
            }],
            provenance: ModelProvenance {
                id: "whisper-small".into(),
                revision: None,
                quant: None,
                sha256_prefix: None,
                device: "gpu",
                backend: "MTL0".into(),
                verified: false,
            },
            vocabulary_echo_removed: false,
        };
        let out = format!("{result:?}");
        assert!(!out.contains("카나리아"), "{out}");
        assert!(out.contains("<redacted len=12>"), "{out}");
    }

    /// 규칙 12: 카탈로그 모델은 받기가 원래 이름으로 바꿔 둔, 크기가 맞는 파일만 올린다.
    #[test]
    fn catalog_spec_needs_a_verified_download() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let model = crate::catalog::Catalog::builtin()
            .model("whisper-small")
            .unwrap();
        let file = model.file(None).unwrap();
        assert!(matches!(
            ModelSpec::from_catalog(&store, model, None),
            Err(ModelError::Io(_))
        ));
        let path = store.file_path(model, file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let out = std::fs::File::create(&path).unwrap();
        out.set_len(file.size_bytes - 1).unwrap();
        assert!(matches!(
            ModelSpec::from_catalog(&store, model, None),
            Err(ModelError::Verification { .. })
        ));
        out.set_len(file.size_bytes).unwrap();
        // 이름·크기가 맞아도 sha256 을 확인한 기록이 없으면 올리지 않는다.
        assert!(matches!(
            ModelSpec::from_catalog(&store, model, None),
            Err(ModelError::Unverified { .. })
        ));
        // 다른 리비전(다른 sha256)을 검증한 기록도 지금 카탈로그에는 맞지 않는다.
        store.record_verified(model, file, &"0".repeat(64)).unwrap();
        assert!(matches!(
            ModelSpec::from_catalog(&store, model, None),
            Err(ModelError::Unverified { .. })
        ));
        store.record_verified(model, file, &file.sha256).unwrap();
        let spec = ModelSpec::from_catalog(&store, model, None).unwrap();
        assert_eq!(spec.path, path);
        assert_eq!(spec.verified_sha256.as_deref(), Some(file.sha256.as_str()));
        assert_eq!(spec.catalog.unwrap().1.quant, "Q8_0");
        assert!(matches!(
            ModelSpec::from_catalog(&store, model, Some("Q9")),
            Err(ModelError::UnknownQuant { .. })
        ));
    }

    #[test]
    fn engine_errors_map_to_chain_kinds() {
        assert_eq!(
            provider_error(EngineError::Cancelled, &[]),
            ProviderError::Cancelled
        );
        assert_eq!(
            provider_error(
                EngineError::Failed("transcription worker crashed (signal: 6)".into()),
                &[]
            ),
            ProviderError::unavailable("transcription worker crashed (signal: 6)")
        );
    }

    /// `detail` 은 로그·트레이스에 남는다: 프롬프트나 용어가 든 오류 메시지는 길이만.
    #[test]
    fn error_details_never_carry_the_prompt_or_vocabulary() {
        let sensitive = sensitive_values(&request());
        for message in [
            "prompt too long: 앞 조각에서 말한 내용",
            "unknown token near 쿠버네티스",
        ] {
            let ProviderError::Unavailable { detail } =
                provider_error(EngineError::Failed(message.into()), &sensitive)
            else {
                panic!("not unavailable");
            };
            assert!(detail.starts_with("<redacted len="), "{detail}");
        }
    }
}
