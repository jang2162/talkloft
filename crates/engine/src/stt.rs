//! 엔진 수준 STT API(providers.md 「STT 제공자」).
//!
//! core 의 `SttProvider` 는 이 타입을 그대로 감싼다: `SttRequest` → [`EngineRequest`],
//! [`EngineResult`] → `SttResult`, `capabilities()` → `SttCapabilities`. 블로킹 호출이므로 core 쪽에서
//! `spawn_blocking` 으로 부르고, 취소 토큰이 울리면 [`TranscribeCppStt::cancel`] 을 부른다.
//!
//! 받아쓴 텍스트·문맥 프롬프트·용어는 core 의 `Sensitive<String>` 대상이다(규칙 3). core 가 들어오기
//! 전이라 여기서는 `String` 으로 두되, 이 모듈의 타입은 `Debug` 가 길이만 출력한다.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use tracing::{info, warn};
use transcribe_cpp::{Backend, RunOptions};

use crate::catalog::{CatalogModel, ModelFile};
use crate::models::{LocalState, ModelError, ModelStore};
use crate::supervisor::{DeviceSelector, EngineError, EngineSupervisor, LoadSpec, LoadedInfo};

/// 준비 운전에 쓰는 무음 길이: 16 kHz 로 1초(models.md 「올리기와 준비 운전」).
pub const WARM_UP_SAMPLES: usize = 16_000;

/// PCM 조각 하나와 매개변수. providers.md 의 `SttRequest` 와 같은 모양이다.
#[derive(Clone, Default)]
pub struct EngineRequest {
    /// 16 kHz mono.
    pub pcm: Arc<[f32]>,
    /// `"ko"` 같은 고정 언어, 또는 `None`(자동 감지).
    pub language: Option<String>,
    /// 우선순위 순 용어 목록.
    pub vocabulary: Vec<String>,
    /// 앞 조각까지의 전사 텍스트.
    pub context_prompt: Option<String>,
}

impl fmt::Debug for EngineRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EngineRequest")
            .field("samples", &self.pcm.len())
            .field("language", &self.language)
            .field("vocabulary_terms", &self.vocabulary.len())
            .field(
                "context_prompt_len",
                &self.context_prompt.as_ref().map(|p| p.chars().count()),
            )
            .finish()
    }
}

/// 전사 결과. providers.md 의 `SttResult` 에 조각 시각을 더했다.
#[derive(Clone, PartialEq)]
pub struct EngineResult {
    pub text: String,
    /// 모델이 감지한 언어. 감지하지 않았으면 요청의 언어.
    pub language: Option<String>,
    /// 워커에 보낸 때부터 결과를 받은 때까지.
    pub elapsed: Duration,
    /// 기록용 모델 ID.
    pub model: String,
    /// 모델이 시각을 주는 경우의 조각들(Whisper 는 segment 단위). 없으면 비어 있다.
    pub segments: Vec<TimedSegment>,
}

impl fmt::Debug for EngineResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EngineResult")
            .field("text", &Redacted(&self.text))
            .field("language", &self.language)
            .field("elapsed", &self.elapsed)
            .field("model", &self.model)
            .field("segments", &self.segments)
            .finish()
    }
}

/// 원본 오디오 기준 밀리초.
#[derive(Clone, PartialEq, Eq)]
pub struct TimedSegment {
    pub t0_ms: i64,
    pub t1_ms: i64,
    pub text: String,
}

impl fmt::Debug for TimedSegment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TimedSegment")
            .field("t0_ms", &self.t0_ms)
            .field("t1_ms", &self.t1_ms)
            .field("text", &Redacted(&self.text))
            .finish()
    }
}

/// core 의 `Sensitive<String>` 과 같은 출력(logging.md 「구현 규칙」).
struct Redacted<'a>(&'a str);

impl fmt::Debug for Redacted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<redacted len={}>", self.0.chars().count())
    }
}

/// providers.md 의 `SttCapabilities`. 올린 모델에 실제로 물어본 값이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct EngineCapabilities {
    pub vocabulary: bool,
    pub context_prompt: bool,
    /// 로컬 엔진이라 언제나 `false`.
    pub audio_leaves_device: bool,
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
    /// transcribe.cpp 가 보고한 백엔드(예: `"Metal"`, `"CPU"`).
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
    spec: Arc<ModelSpec>,
    loaded: Arc<LoadedInfo>,
}

impl fmt::Debug for TranscribeCppStt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TranscribeCppStt")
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

    pub fn capabilities(&self) -> EngineCapabilities {
        EngineCapabilities {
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
    /// 모델이 받지 않는 매개변수(용어 목록, 문맥 프롬프트)는 버리고 경고 로그만 남긴다(providers.md).
    pub fn transcribe(&self, request: EngineRequest) -> Result<EngineResult, EngineError> {
        let capabilities = self.capabilities();
        let run = run_options(&request, capabilities, &self.spec.id);
        let started = Instant::now();
        let transcript = self.engine.transcribe(request.pcm.to_vec(), run)?;
        let elapsed = started.elapsed();
        Ok(EngineResult {
            text: transcript.text.trim().to_string(),
            language: transcript.language.or(request.language),
            elapsed,
            model: self.spec.id.clone(),
            segments: transcript
                .segments
                .into_iter()
                .map(|s| TimedSegment {
                    t0_ms: s.t0_ms,
                    t1_ms: s.t1_ms,
                    text: s.text,
                })
                .collect(),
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

fn run_options(
    request: &EngineRequest,
    capabilities: EngineCapabilities,
    model: &str,
) -> RunOptions {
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
            run.prompt = Some(prompt.clone());
        } else {
            warn!(
                model,
                prompt_chars = prompt.chars().count(),
                "model takes no context prompt; dropped it"
            );
        }
    }
    run
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> EngineRequest {
        EngineRequest {
            pcm: Arc::from(vec![0.0f32; 160]),
            language: Some("ko".into()),
            vocabulary: vec!["쿠버네티스".into(), "kubectl".into()],
            context_prompt: Some("앞 조각에서 말한 내용".into()),
        }
    }

    const ALL: EngineCapabilities = EngineCapabilities {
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
        let none = EngineCapabilities {
            vocabulary: false,
            context_prompt: false,
            audio_leaves_device: false,
        };
        let run = run_options(&request(), none, "m");
        assert!(run.vocabulary.is_empty());
        assert!(run.prompt.is_none());
        assert_eq!(run.language.as_deref(), Some("ko"));
    }

    /// 규칙 3: Debug 로 찍어도 내용이 나가지 않는다.
    #[test]
    fn debug_output_carries_no_content() {
        let req = format!("{:?}", request());
        assert!(
            !req.contains("쿠버네티스") && !req.contains("앞 조각"),
            "{req}"
        );
        let result = EngineResult {
            text: "카나리아 문장 7f3a".into(),
            language: Some("ko".into()),
            elapsed: Duration::from_millis(5),
            model: "whisper-small".into(),
            segments: vec![TimedSegment {
                t0_ms: 0,
                t1_ms: 900,
                text: "카나리아 문장 7f3a".into(),
            }],
        };
        let out = format!("{result:?}");
        assert!(!out.contains("카나리아"), "{out}");
        assert!(out.contains("<redacted len=12>"), "{out}");
    }
}
