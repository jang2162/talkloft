//! `TranscribeCppStt`: core 의 [`SttProvider`] 구현(providers.md 「STT 제공자」).
//!
//! 블로킹 엔진 API([`TranscribeCppStt::transcribe_blocking`])와, 그것을 `spawn_blocking` 으로 감싸
//! 취소 토큰에 연결한 async trait 구현이 함께 있다. 블로킹 API 는 평가 도구처럼 조각 시각까지 필요한
//! 쪽이 쓴다.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use talkloft_core::{
    async_trait, CancelToken, ProviderError, Sensitive, SttCapabilities, SttProvider, SttRequest,
    SttResult,
};
use tracing::{info, warn};
use transcribe_cpp::{Backend, RunOptions};

use crate::catalog::{CatalogModel, ModelFile};
use crate::models::{LocalState, ModelError, ModelStore};
use crate::supervisor::{
    redact_error_detail, DeviceSelector, EngineError, EngineSupervisor, LoadSpec, LoadedInfo,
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
    /// sha256 앞 12자.
    pub sha256_prefix: Option<String>,
    /// `"gpu"` 또는 `"cpu"`. GPU 실패 뒤 CPU 로 옮겨 가면 바뀐다.
    pub device: &'static str,
    /// transcribe.cpp 가 보고한 백엔드(예: `"MTL0"`, `"CPU"`).
    pub backend: String,
    /// 카탈로그 모델이라 sha256 검증을 거친 파일인가.
    pub verified: bool,
}

/// 무엇을 올릴지. 카탈로그 모델은 받기에서 검증을 통과한 파일만 쓴다(규칙 12).
#[derive(Debug, Clone)]
pub struct ModelSpec {
    pub id: String,
    pub path: PathBuf,
    pub catalog: Option<(CatalogModel, ModelFile)>,
}

impl ModelSpec {
    /// 받아 둔 카탈로그 모델. 원래 이름의 파일은 받기가 크기·sha256 을 확인한 뒤에만 생기므로, 여기서는
    /// 크기만 다시 본다(2 GB 를 매번 해시하지 않으려고). 전체 확인은 `talkloft models verify`.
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
            LocalState::Present { bytes } if bytes == file.size_bytes => Ok(Self {
                id: model.id.clone(),
                path: store.file_path(model, &file),
                catalog: Some((model.clone(), file)),
            }),
            LocalState::Present { bytes } => Err(ModelError::Verification {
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
    loaded: Arc<LoadedInfo>,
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
        let loaded = engine.load(LoadSpec {
            path: spec.path.clone(),
            backend,
            device: DeviceSelector::Auto,
        })?;
        let stt = Self {
            engine,
            provider_id: Arc::from(spec.id.as_str()),
            spec: Arc::new(spec),
            loaded: Arc::new(loaded),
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
        self.engine
            .transcribe(vec![0.0; WARM_UP_SAMPLES], RunOptions::default())?;
        Ok(started.elapsed())
    }

    pub fn model_id(&self) -> &str {
        &self.spec.id
    }

    /// 올린 모델에 물어본 기능.
    pub fn engine_capabilities(&self) -> SttCapabilities {
        SttCapabilities {
            vocabulary: self.loaded.supports_vocabulary,
            context_prompt: self.loaded.supports_context_prompt,
            audio_leaves_device: false,
        }
    }

    /// 지금 올라가 있는 장치 기준의 기록용 정보.
    pub fn provenance(&self) -> ModelProvenance {
        let current = self.engine.loaded();
        let loaded = current.as_ref().unwrap_or(&self.loaded);
        let catalog = self.spec.catalog.as_ref();
        ModelProvenance {
            id: self.spec.id.clone(),
            revision: catalog.map(|(m, _)| m.revision.clone()),
            quant: catalog.map(|(_, f)| f.quant.clone()),
            sha256_prefix: catalog.map(|(_, f)| f.sha256.chars().take(12).collect()),
            device: if loaded.on_gpu { "gpu" } else { "cpu" },
            backend: loaded.backend.clone(),
            verified: catalog.is_some(),
        }
    }

    /// PCM 조각 하나를 전사한다. 블로킹이다.
    ///
    /// 받은 필드를 그대로 쓴다. 모델이 받지 않는 필드를 비우는 것은 `SttChain` 이 [`SttCapabilities`] 를
    /// 보고 한다. 그래도 들어오면 버리고 경고 로그만 남긴다(providers.md).
    pub fn transcribe_blocking(&self, request: &SttRequest) -> Result<EngineResult, EngineError> {
        let run = run_options(request, self.engine_capabilities(), &self.spec.id);
        let started = Instant::now();
        let transcript = self.engine.transcribe(request.pcm.to_vec(), run)?;
        let elapsed = started.elapsed();
        // 실행 직후에 읽어야 이번 실행의 장치다(다시 시도로 CPU 로 옮겨 갔을 수 있다).
        let provenance = self.provenance();
        Ok(EngineResult {
            text: Sensitive::new(transcript.text.trim().to_string()),
            language: transcript.language.or_else(|| request.language.clone()),
            elapsed,
            model: self.spec.id.clone(),
            segments: transcript
                .segments
                .into_iter()
                .map(|s| TimedSegment {
                    t0_ms: s.t0_ms,
                    t1_ms: s.t1_ms,
                    text: Sensitive::new(s.text),
                })
                .collect(),
            provenance,
        })
    }

    /// 진행 중인 전사와 그 뒤에 줄 선 전사를 멈춘다. 워커를 죽이므로 다음 전사는 모델을 다시 올린다.
    pub fn cancel(&self) {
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
    /// 블로킹 작업은 워커가 죽은 것을 보고 스스로 끝난다.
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
        let work = tokio::task::spawn_blocking(move || this.transcribe_blocking(&req));
        tokio::select! {
            joined = work => match joined {
                Ok(Ok(result)) => Ok(SttResult {
                    text: result.text,
                    language: result.language,
                    elapsed: result.elapsed,
                    model: result.model,
                }),
                Ok(Err(error)) => Err(provider_error(error, &sensitive)),
                Err(join) => Err(ProviderError::unavailable(format!("engine task failed: {join}"))),
            },
            () = cancel.cancelled() => {
                self.cancel();
                Err(ProviderError::Cancelled)
            }
        }
    }
}

fn sensitive_values(req: &SttRequest) -> Vec<String> {
    req.context_prompt
        .iter()
        .map(|p| p.expose().clone())
        .chain(req.vocabulary.iter().cloned())
        .collect()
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
            context_prompt: Some(Sensitive::from("앞 조각에서 말한 내용")),
        }
    }

    const ALL: SttCapabilities = SttCapabilities {
        vocabulary: true,
        context_prompt: true,
        audio_leaves_device: false,
    };

    #[test]
    fn request_fields_reach_the_run_options() {
        let run = run_options(&request(), ALL, "m");
        assert_eq!(run.language.as_deref(), Some("ko"));
        assert_eq!(run.vocabulary, ["쿠버네티스", "kubectl"]);
        assert_eq!(run.prompt.as_deref(), Some("앞 조각에서 말한 내용"));
    }

    #[test]
    fn unsupported_fields_are_dropped() {
        let run = run_options(&request(), SttCapabilities::default(), "m");
        assert!(run.vocabulary.is_empty());
        assert!(run.prompt.is_none());
        assert_eq!(run.language.as_deref(), Some("ko"));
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
        };
        let out = format!("{result:?}");
        assert!(!out.contains("카나리아"), "{out}");
        assert!(out.contains("<redacted len=12>"), "{out}");
    }

    /// 규칙 12: 카탈로그 모델은 받기가 원래 이름으로 바꿔 둔, 크기가 맞는 파일만 올린다.
    #[test]
    fn catalog_spec_needs_the_downloaded_file() {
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
        let spec = ModelSpec::from_catalog(&store, model, None).unwrap();
        assert_eq!(spec.path, path);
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
