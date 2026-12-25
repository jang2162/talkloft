//! 앱과 CLI 가 같은 방식으로 core 를 띄우는 진입점. 호스트 중립 상태(설정 DB·쓰기 경로·실행 중 교체·기기 ID·구성)는
//! `talkloft-host` 의 [`Host`] 가 들고, 여기는 그 위에 데스크톱 것(데이터 폴더 위치, 엔진 워커, 모델, VAD 자원,
//! 마이크)을 얹는다(D-72).

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use talkloft_audio::{AudioCapture, AudioError, LevelCallback, VadResources};
use talkloft_config::Platform;
use talkloft_config::config_file::UiConfig;
use talkloft_config::settings::{Change, Settings};
use talkloft_core::TraceRecorder;
use talkloft_engine::TranscribeCppStt;
use talkloft_engine::models::ModelStore;
use talkloft_engine::supervisor::{EngineSupervisor, SupervisorOptions};
use talkloft_host::{Host, HostError, HostOptions};
use talkloft_store::{DeviceId, SettingsChange, SettingsChangeId, Store};

pub use talkloft_host::{
    ReloadOutcome, SettingsReadError, SettingsSource, SettingsWriteError, SettingsWritten,
    StartupReport,
};

use crate::audio;
use crate::device::{self, DeviceError};
use crate::paths::{Paths, PathsError};
use crate::secrets::{self, Secrets};
use crate::settings::{Edit, LoadedSettings, Unreadable};
use crate::stt::{self, SttError};
use talkloft_host::{Assembly, AssemblyError};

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
    pub settings: SettingsSource,
}

impl RuntimeOptions {
    /// 이 OS 의 기본 폴더, OS 보안 저장소, GPU 허용, 설정 DB.
    pub fn system() -> Result<Self, RuntimeError> {
        Ok(Self {
            paths: Paths::resolve()?,
            platform: Platform::current(),
            secrets: secrets::system(),
            resource_dir: None,
            engine: SupervisorOptions {
                gpu_allowed: true,
                ..SupervisorOptions::default()
            },
            settings: SettingsSource::Database,
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    #[error(transparent)]
    Paths(#[from] PathsError),
    /// 설정 DB를 읽지 못했다. 앱은 받아쓰기를 시작하지 않고 선택지 셋을 보인다(config.md 「시작할 때 설정 DB를
    /// 읽지 못하면」). 기록 DB·`device_id` 는 이미 열어 두었다.
    #[error(transparent)]
    Settings(Unreadable),
    #[error("{}: 데이터 폴더를 만들지 못했습니다: {source}", path.display())]
    DataDir {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("기록 DB를 열지 못했습니다: {0}")]
    Store(#[from] talkloft_store::Error),
    #[error(transparent)]
    Device(#[from] DeviceError),
    #[error(transparent)]
    Assembly(#[from] AssemblyError),
}

// 앱·CLI 가 변종으로 가르므로(`RuntimeError::Settings`) host 의 오류를 같은 이름의 변종으로 옮긴다.
impl From<HostError> for RuntimeError {
    fn from(error: HostError) -> Self {
        match error {
            HostError::Settings(unreadable) => Self::Settings(unreadable),
            HostError::DataDir { path, source } => Self::DataDir { path, source },
            HostError::Store(error) => Self::Store(error),
            HostError::Device(error) => Self::Device(error),
            HostError::Assembly(error) => Self::Assembly(error),
        }
    }
}

/// 실행 하나 동안 사는 것: [`Host`](저장소, 이 기기 ID, 트레이스 기록기, 지금 설정으로 만든 구성)와 엔진.
pub struct Runtime {
    host: Host,
    paths: Paths,
    engine: EngineSupervisor,
    models: ModelStore,
    vad: VadResources,
}

// 경로와 기기 ID 만 찍는다. 구성은 `Assembly` 의 `Debug` 를 따른다.
impl fmt::Debug for Runtime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Runtime")
            .field("paths", &self.paths)
            .field("device_id", &self.device_id())
            .field("assembly", &self.assembly())
            .finish_non_exhaustive()
    }
}

impl Runtime {
    /// 데이터 폴더와 기록 DB를 열고 이 기기를 등록한 뒤, 설정을 읽고(앱이면 설정 DB를 열고, 없으면 만들어 처음 값을
    /// 넣고) 구성을 만든다([`Host::open`]).
    ///
    /// 엔진 워커는 띄우지 않고 마이크도 열지 않는다. 둘 다 느리거나 권한 창을 띄우므로 [`Runtime::load_stt`],
    /// [`Runtime::open_capture`] 로 부르는 쪽이 정한 때에 한다. 설정 DB를 읽지 못하면 [`RuntimeError::Settings`] —
    /// 앱이 스스로 초기화하거나 기본값으로 받아쓰지 않는다(config.md 「시작할 때 설정 DB를 읽지 못하면」).
    pub fn start(options: RuntimeOptions) -> Result<(Self, StartupReport), RuntimeError> {
        let RuntimeOptions {
            paths,
            platform,
            secrets,
            resource_dir,
            engine,
            settings,
        } = options;
        let (host, report) = Host::open(HostOptions {
            data_dir: paths.data_dir.clone(),
            platform,
            secrets,
            device_name: device::host_name(),
            settings,
        })?;
        let runtime = Self {
            models: ModelStore::new(&paths.data_dir),
            vad: audio::vad_resources(resource_dir.as_deref()),
            engine: EngineSupervisor::with_options(engine),
            host,
            paths,
        };
        Ok((runtime, report))
    }

    /// 아래의 호스트 중립 상태. 받아쓰기 흐름 밖의 도구(동기화 등)가 host 의 진입점을 직접 부를 때 쓴다.
    pub fn host(&self) -> &Host {
        &self.host
    }

    /// 지금 구성. 발화 하나는 시작할 때 받은 것을 끝까지 쓴다.
    pub fn assembly(&self) -> Arc<Assembly> {
        self.host.assembly()
    }

    /// 지금 화면 언어 설정(`ui`). 구성을 바꿔 넣을 때 함께 바뀐다 — 새 구성을 만들지 못하면 이전 값 그대로다.
    pub fn ui(&self) -> UiConfig {
        self.host.ui()
    }

    /// 설정 DB를 다시 읽어 구성을 새로 만든다([`Host::reload`]).
    pub fn reload(&self) -> ReloadOutcome {
        self.host.reload()
    }

    /// 다른 프로세스(CLI 등)가 설정 DB에 커밋했으면 다시 읽어 구성을 바꾼다([`Host::poll_settings`]). 앱이 2초마다
    /// 부른다.
    pub fn poll_settings(&self) -> Option<ReloadOutcome> {
        self.host.poll_settings()
    }

    /// 쓰기 경로([`Host::write_settings`]). 단축키·STT·로그를 다시 거는 것은 부르는 쪽(앱)이 한다.
    pub fn write_settings(&self, edit: Edit) -> Result<SettingsWritten, SettingsWriteError> {
        self.host.write_settings(edit)
    }

    /// 플레이그라운드 「프로필로 저장」([`Host::write_settings_playground`]).
    pub fn write_settings_playground(
        &self,
        make: impl FnOnce(&Settings) -> Result<Change, String>,
    ) -> Result<SettingsWritten, SettingsWriteError> {
        self.host.write_settings_playground(make)
    }

    /// 이번 실행에서 설정 DB를 새로 만들어 처음 값을 넣었는가([`Host::settings_created`]).
    pub fn settings_created(&self) -> bool {
        self.host.settings_created()
    }

    /// 지금 설정 DB에 저장된 값([`Host::stored_settings`]).
    pub fn stored_settings(&self) -> Result<LoadedSettings, SettingsReadError> {
        self.host.stored_settings()
    }

    /// 최근 변경 기록([`Host::settings_changes`]).
    pub fn settings_changes(&self, limit: u32) -> Result<Vec<SettingsChange>, SettingsReadError> {
        self.host.settings_changes(limit)
    }

    /// 변경 기록 하나([`Host::settings_change`]).
    pub fn settings_change(
        &self,
        id: &SettingsChangeId,
    ) -> Result<Option<SettingsChange>, SettingsReadError> {
        self.host.settings_change(id)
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
        self.host.secrets()
    }

    pub fn store(&self) -> &Arc<Mutex<Store>> {
        self.host.store()
    }

    pub fn device_id(&self) -> DeviceId {
        self.host.device_id()
    }

    pub fn trace_recorder(&self) -> &TraceRecorder {
        self.host.trace_recorder()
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
