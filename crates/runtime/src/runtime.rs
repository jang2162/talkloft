//! 앱과 CLI 가 같은 방식으로 core 를 띄우는 진입점.

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use talkloft_audio::{AudioCapture, AudioError, LevelCallback, VadResources};
use talkloft_config::{Diagnostic, Diagnostics, Platform};
use talkloft_core::TraceRecorder;
use talkloft_engine::TranscribeCppStt;
use talkloft_engine::models::ModelStore;
use talkloft_engine::supervisor::{EngineSupervisor, SupervisorOptions};
use talkloft_store::{DeviceId, Store};

use crate::assembly::{Assembly, AssemblyError, KeyProblem};
use crate::audio;
use crate::device::{self, DeviceError};
use crate::paths::{Paths, PathsError};
use crate::secrets::Secrets;
use crate::settings::{self, ConfigError};
use crate::stt::{self, SttError};

/// [`Runtime::start`] 에 넘기는 것. [`RuntimeOptions::system`] 이 앱·CLI 의 기본값이다.
#[derive(Debug, Clone)]
pub struct RuntimeOptions {
    pub paths: Paths,
    pub platform: Platform,
    pub secrets: Secrets,
    /// 앱 리소스 폴더(Tauri `resource_dir`). Silero VAD 모델을 여기서 찾는다. CLI 는 `None`.
    pub resource_dir: Option<PathBuf>,
    /// 엔진 워커를 띄우는 방법. 엔진을 만드는 곳은 [`Runtime::start`] 한 곳뿐이다.
    pub engine: SupervisorOptions,
}

impl RuntimeOptions {
    /// 이 OS 의 기본 폴더, OS 보안 저장소, GPU 허용.
    pub fn system() -> Result<Self, RuntimeError> {
        Ok(Self {
            paths: Paths::resolve()?,
            platform: Platform::current(),
            secrets: Secrets::system(),
            resource_dir: None,
            engine: SupervisorOptions {
                gpu_allowed: true,
                ..SupervisorOptions::default()
            },
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    #[error(transparent)]
    Paths(#[from] PathsError),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("{}: 데이터 폴더를 만들지 못했다: {source}", path.display())]
    DataDir {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("기록 DB 를 열지 못했다: {0}")]
    Store(#[from] talkloft_store::Error),
    #[error(transparent)]
    Device(#[from] DeviceError),
    #[error(transparent)]
    Assembly(#[from] AssemblyError),
}

/// 시작할 때 사용자에게 알릴 것.
#[derive(Debug, Clone)]
pub struct StartupReport {
    /// 이번에 만든 기본 설정 파일. 비어 있지 않으면 첫 실행이다.
    pub created_files: Vec<PathBuf>,
    pub warnings: Vec<Diagnostic>,
    pub key_problems: Vec<KeyProblem>,
}

/// 설정을 다시 읽은 결과.
#[derive(Debug)]
pub struct ReloadOutcome {
    /// 새 설정으로 바꿨는가. 아니면 이전 구성을 그대로 쓴다.
    pub applied: bool,
    /// 설정 파일의 오류와 경고(파일·줄·키 경로).
    pub diagnostics: Diagnostics,
    /// 설정은 맞는데 구성을 만들지 못했다. 이때도 이전 구성을 쓴다.
    pub assembly_error: Option<AssemblyError>,
    pub key_problems: Vec<KeyProblem>,
}

/// 실행 하나 동안 사는 것: 저장소, 이 기기 ID, 트레이스 기록기, 엔진, 지금 설정으로 만든 구성.
pub struct Runtime {
    paths: Paths,
    platform: Platform,
    secrets: Secrets,
    store: Arc<Mutex<Store>>,
    device_id: DeviceId,
    traces: TraceRecorder,
    engine: EngineSupervisor,
    models: ModelStore,
    vad: VadResources,
    current: RwLock<Arc<Assembly>>,
    /// 다시 읽기를 하나씩 한다. 설정 감시와 화면 「다시 읽기」가 겹치면 먼저 읽은 쪽이 나중에 바꿔 넣어
    /// 오래된 구성이 이길 수 있다.
    pub(crate) reload_lock: Mutex<()>,
}

// 경로와 기기 ID 만 찍는다. 구성은 `Assembly` 의 `Debug` 를 따른다.
impl fmt::Debug for Runtime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Runtime")
            .field("paths", &self.paths)
            .field("device_id", &self.device_id)
            .field("assembly", &self.assembly())
            .finish_non_exhaustive()
    }
}

impl Runtime {
    /// 설정을 읽고(첫 실행이면 기본 파일을 만들고) 저장소를 열고 이 기기를 등록하고 구성을 만든다.
    ///
    /// 엔진 워커는 띄우지 않고 마이크도 열지 않는다. 둘 다 느리거나 권한 창을 띄우므로 [`Runtime::load_stt`],
    /// [`Runtime::open_capture`] 로 부르는 쪽이 정한 때에 한다. 시작할 때 설정이 틀렸으면 쓸 이전 설정이
    /// 없으므로 오류다.
    pub fn start(options: RuntimeOptions) -> Result<(Self, StartupReport), RuntimeError> {
        let RuntimeOptions {
            paths,
            platform,
            secrets,
            resource_dir,
            engine,
        } = options;
        let startup = settings::load_config(&paths.config_dir, platform)?;
        std::fs::create_dir_all(&paths.data_dir).map_err(|source| RuntimeError::DataDir {
            path: paths.data_dir.clone(),
            source,
        })?;
        let store = Store::open(paths.db_path())?;
        let device_id = device::ensure_device(&store, &paths.data_dir, &device::host_name())?;
        let store = Arc::new(Mutex::new(store));
        let assembly = Assembly::build(Arc::clone(&startup.set), &secrets)?;
        let report = StartupReport {
            created_files: startup.created,
            warnings: startup.warnings,
            key_problems: assembly.key_problems().to_vec(),
        };
        let runtime = Self {
            traces: TraceRecorder::new(Arc::clone(&store), device_id),
            models: ModelStore::new(&paths.data_dir),
            vad: audio::vad_resources(resource_dir.as_deref()),
            engine: EngineSupervisor::with_options(engine),
            current: RwLock::new(Arc::new(assembly)),
            reload_lock: Mutex::new(()),
            paths,
            platform,
            secrets,
            store,
            device_id,
        };
        Ok((runtime, report))
    }

    /// 지금 구성. 발화 하나는 시작할 때 받은 것을 끝까지 쓴다.
    pub fn assembly(&self) -> Arc<Assembly> {
        Arc::clone(&self.current.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// 설정 폴더를 다시 읽는다(파일 감시는 앱 몫). 설정이 틀렸거나 구성을 만들지 못하면 이전 구성을
    /// 그대로 쓴다. 키는 새 구성을 만들 때 다시 읽는다 — 설정 창에서 키를 넣은 뒤에도 이것을 부른다.
    ///
    /// 여러 곳에서 동시에 불러도 하나씩 돈다: 읽기부터 바꿔 넣기까지 잠근다. 블로킹이다(파일 읽기·키 읽기).
    pub fn reload(&self) -> ReloadOutcome {
        let _reloading = self
            .reload_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let previous = self.assembly();
        let reload =
            settings::reload_config(&self.paths.config_dir, self.platform, previous.config());
        if !reload.applied {
            return ReloadOutcome {
                applied: false,
                diagnostics: reload.diagnostics,
                assembly_error: None,
                key_problems: previous.key_problems().to_vec(),
            };
        }
        match Assembly::build(reload.active, &self.secrets) {
            Ok(assembly) => {
                let key_problems = assembly.key_problems().to_vec();
                *self.current.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(assembly);
                ReloadOutcome {
                    applied: true,
                    diagnostics: reload.diagnostics,
                    assembly_error: None,
                    key_problems,
                }
            }
            Err(error) => ReloadOutcome {
                applied: false,
                diagnostics: reload.diagnostics,
                assembly_error: Some(error),
                key_problems: previous.key_problems().to_vec(),
            },
        }
    }

    /// 지금 설정의 `stt.providers.<provider_name>` 을 올린다. 블로킹이고 수 초가 걸린다.
    pub fn load_stt(&self, provider_name: &str) -> Result<TranscribeCppStt, SttError> {
        stt::load_stt(
            &self.engine,
            &self.models,
            self.assembly().config(),
            provider_name,
        )
    }

    /// 지금 설정의 장치로 마이크 스트림을 연다. 녹음 하나는 `RecordingSource::start` 로 시작한다.
    pub fn open_capture(
        &self,
        levels: Option<LevelCallback>,
    ) -> Result<Arc<Mutex<AudioCapture>>, AudioError> {
        audio::open_capture(self.assembly().config(), &self.vad, levels)
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    pub fn secrets(&self) -> &Secrets {
        &self.secrets
    }

    pub fn store(&self) -> &Arc<Mutex<Store>> {
        &self.store
    }

    pub fn device_id(&self) -> DeviceId {
        self.device_id
    }

    pub fn trace_recorder(&self) -> &TraceRecorder {
        &self.traces
    }

    pub fn engine(&self) -> &EngineSupervisor {
        &self.engine
    }

    pub fn models(&self) -> &ModelStore {
        &self.models
    }

    pub fn vad_resources(&self) -> &VadResources {
        &self.vad
    }
}
