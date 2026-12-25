//! 실행 하나 동안 사는 호스트 중립 상태(D-72): 기록 DB, 이 기기 ID, 설정 DB 와 그 쓰기 경로, 지금 설정으로 만든
//! 구성과 실행 중 교체(D-27). 데이터 폴더와 기기 이름은 값으로 받는다 — 위치를 OS 로 정하고 호스트 이름을 읽는 일은
//! 부르는 쪽(데스크톱은 `talkloft-runtime`, Android 는 `talkloft-ffi`)이 한다.

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use talkloft_config::config_file::UiConfig;
use talkloft_config::settings::{Change, Settings};
use talkloft_config::{Diagnostic, Diagnostics, Platform};
use talkloft_core::TraceRecorder;
use talkloft_store::{DeviceId, SettingsChange, SettingsChangeId, SettingsStore, Store};

use crate::assembly::{Assembly, AssemblyError, KeyProblem};
use crate::device::{self, DeviceError};
use crate::secrets::Secrets;
use crate::settings::{
    Edit, LoadedSettings, SettingsDb, Unreadable, UnreadableKind, WriteError, Written,
};

/// 기록 DB 파일 이름. 데이터 폴더 바로 아래에 둔다(storage.md 의 `data/talkloft.db`).
pub const DB_FILE: &str = "talkloft.db";

/// 설정을 어디서 얻는가.
#[derive(Debug, Clone)]
pub enum SettingsSource {
    /// 앱: 데이터 폴더의 설정 DB. 없으면 만들고 처음 값을 넣고, 판이 낮으면 올린다. 쓰기 경로와 2초 감시를 쓴다.
    Database,
    /// CLI(`talkloft eval`): 이미 읽은 값. 설정 DB를 만들거나 쓰지 않는다(config.md 「CLI가 설정을 읽는 자리」).
    /// 값이 커서(몫 여섯) 상자에 담는다.
    Fixed(Box<Settings>),
}

/// [`Host::open`] 에 넘기는 것.
#[derive(Debug, Clone)]
pub struct HostOptions {
    /// 설정 DB, 기록 DB, `device_id` 가 있는(없으면 만드는) 폴더.
    pub data_dir: PathBuf,
    pub platform: Platform,
    pub secrets: Secrets,
    /// 이 기기를 처음 등록할 때 `device` 행의 `name`. 데스크톱은 호스트 이름이다.
    pub device_name: String,
    pub settings: SettingsSource,
}

#[derive(Debug, thiserror::Error)]
pub enum HostError {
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

/// 시작할 때 사용자에게 알릴 것.
#[derive(Debug, Clone)]
pub struct StartupReport {
    /// 이번 실행에서 설정 DB를 새로 만들어 처음 값을 넣었다. 첫 실행 안내가 쓴다.
    pub settings_created: bool,
    pub warnings: Vec<Diagnostic>,
    pub key_problems: Vec<KeyProblem>,
}

/// 쓰기 경로로 설정을 바꾼 결과.
#[derive(Debug)]
pub struct SettingsWritten {
    pub written: Written,
    /// 실행 중 구성을 바꾼 결과. 커밋한 설정으로 구성을 만들지 못했으면 `applied: false` 와 `assembly_error` 이고, 이전
    /// 구성을 계속 쓴다(값은 이미 저장됐다).
    pub outcome: ReloadOutcome,
}

/// 설정 DB 읽기([`Host::stored_settings`], [`Host::settings_changes`], [`Host::settings_change`])의 오류.
#[derive(Debug, thiserror::Error)]
pub enum SettingsReadError {
    /// 설정 DB 없이 연 host(`talkloft eval`)다.
    #[error("이 실행은 설정 DB 없이 떴습니다")]
    NoDatabase,
    /// 저장된 값을 읽지 못했거나 검증에 실패했다(다른 판 실행 파일이 쓴 틀린 값 등). 실행 중 구성은 그대로다.
    #[error("저장된 설정을 읽지 못했습니다:\n{0}")]
    Stored(Diagnostics),
    #[error("설정 DB: {0}")]
    Store(#[from] talkloft_store::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum SettingsWriteError {
    #[error(transparent)]
    Write(#[from] WriteError),
    /// 설정 DB 없이 연 host(`talkloft eval`)다.
    #[error("이 실행은 설정 DB 없이 떴습니다(쓰기 경로가 없습니다)")]
    NoDatabase,
}

/// 설정을 다시 읽은 결과.
#[derive(Debug)]
pub struct ReloadOutcome {
    /// 새 설정으로 바꿨는가. 아니면 이전 구성을 그대로 쓴다.
    pub applied: bool,
    /// 설정의 오류와 경고(몫·키 경로).
    pub diagnostics: Diagnostics,
    /// 설정은 맞는데 구성을 만들지 못했다. 이때도 이전 구성을 쓴다.
    pub assembly_error: Option<AssemblyError>,
    pub key_problems: Vec<KeyProblem>,
}

/// 실행 하나 동안 사는 것: 저장소, 이 기기 ID, 트레이스 기록기, 지금 설정으로 만든 구성과 설정 DB.
pub struct Host {
    data_dir: PathBuf,
    platform: Platform,
    secrets: Secrets,
    store: Arc<Mutex<Store>>,
    device_id: DeviceId,
    traces: TraceRecorder,
    current: RwLock<Arc<Assembly>>,
    /// 지금 구성과 함께 바꿔 넣은 화면 언어(D-70). 받아쓰기 흐름의 구성(`Assembly`)에는 없다.
    ui: RwLock<UiConfig>,
    /// 앱의 설정 DB 연결. 쓰기 경로와 `data_version` 감시가 같은 연결을 쓴다(config.md 「다른 프로세스가 쓴
    /// 변경」). `SettingsSource::Fixed` 면 없다.
    settings: Option<Mutex<SettingsDb>>,
    fixed: Option<Settings>,
    /// 이번 실행에서 설정 DB를 새로 만들어 처음 값을 넣었다([`StartupReport::settings_created`] 와 같다).
    settings_created: bool,
    /// 서버에 붙일 때 보내는 기기 이름(D-71 기기 목록). `device` 행의 이름과 같은 값이다.
    device_name: String,
    /// 동기화 진입점([`crate::sync`]). 설정 DB 없이 떴으면 없다.
    sync: Option<crate::sync::SyncDriver>,
    /// 실행 중 설정 바꾸기(쓰기, 다시 읽기)를 하나씩 한다. 겹치면 먼저 읽은 쪽이 나중에 바꿔 넣어 오래된 구성이 이길
    /// 수 있다(config.md 「다시 읽기는 한 번에 하나씩」).
    pub(crate) reload_lock: Mutex<()>,
}

// 폴더와 기기 ID 만 찍는다. 구성은 `Assembly` 의 `Debug` 를 따른다.
impl fmt::Debug for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Host")
            .field("data_dir", &self.data_dir)
            .field("device_id", &self.device_id)
            .field("assembly", &self.assembly())
            .finish_non_exhaustive()
    }
}

impl Host {
    /// 데이터 폴더와 기록 DB를 열고 이 기기를 등록한 뒤, 설정을 읽고(설정 DB면 열고, 없으면 만들어 처음 값을
    /// 넣고) 구성을 만든다. 설정 DB를 읽지 못하면 [`HostError::Settings`] — 스스로 초기화하거나 기본값으로 받아쓰지
    /// 않는다(config.md 「시작할 때 설정 DB를 읽지 못하면」).
    pub fn open(options: HostOptions) -> Result<(Self, StartupReport), HostError> {
        let HostOptions {
            data_dir,
            platform,
            secrets,
            device_name,
            settings,
        } = options;
        std::fs::create_dir_all(&data_dir).map_err(|source| HostError::DataDir {
            path: data_dir.clone(),
            source,
        })?;
        let store = Store::open(data_dir.join(DB_FILE))?;
        let device_id = device::ensure_device(&store, &data_dir, &device_name)?;
        let store = Arc::new(Mutex::new(store));
        let (db, fixed, loaded, settings_created) = match settings {
            SettingsSource::Database => {
                let opened =
                    SettingsDb::open(&SettingsStore::path_in(&data_dir), platform, device_id)
                        .map_err(HostError::Settings)?;
                (Some(opened.db), None, opened.loaded, opened.created)
            }
            SettingsSource::Fixed(settings) => {
                let settings = *settings;
                let loaded = LoadedSettings::check(settings.clone(), platform).map_err(|d| {
                    HostError::Settings(Unreadable::from_diagnostics(UnreadableKind::Invalid, d))
                })?;
                (None, Some(settings), loaded, false)
            }
        };
        let settings_db = db.is_some();
        let assembly = Assembly::build(Arc::clone(&loaded.set), &secrets)?;
        let ui = loaded.ui.clone();
        let report = StartupReport {
            settings_created,
            warnings: loaded.warnings,
            key_problems: assembly.key_problems().to_vec(),
        };
        let host = Self {
            traces: TraceRecorder::new(Arc::clone(&store), device_id),
            current: RwLock::new(Arc::new(assembly)),
            ui: RwLock::new(ui),
            settings: db.map(Mutex::new),
            fixed,
            settings_created,
            reload_lock: Mutex::new(()),
            sync: settings_db.then(|| {
                crate::sync::SyncDriver::new(
                    data_dir.clone(),
                    platform,
                    secrets.clone(),
                    device_id,
                    device_name.clone(),
                )
            }),
            device_name,
            data_dir,
            platform,
            secrets,
            store,
            device_id,
        };
        Ok((host, report))
    }

    /// 지금 구성. 발화 하나는 시작할 때 받은 것을 끝까지 쓴다.
    pub fn assembly(&self) -> Arc<Assembly> {
        Arc::clone(&self.current.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// 지금 화면 언어 설정(`ui`). 구성을 바꿔 넣을 때 함께 바뀐다 — 새 구성을 만들지 못하면 이전 값 그대로다.
    pub fn ui(&self) -> UiConfig {
        self.ui
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// 설정 DB를 다시 읽어 구성을 새로 만든다. 설정이 틀렸거나 구성을 만들지 못하면 이전 구성을 그대로 쓴다. 키는
    /// 새 구성을 만들 때 다시 읽는다 — 설정 창에서 키를 넣은 뒤에도 이것을 부른다. `SettingsSource::Fixed` 면 그 값으로
    /// 다시 만든다.
    ///
    /// 여러 곳에서 동시에 불러도 하나씩 돈다: 읽기부터 바꿔 넣기까지 잠근다. 블로킹이다(DB 읽기·키 읽기).
    pub fn reload(&self) -> ReloadOutcome {
        let _reloading = self
            .reload_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let read = match (&self.settings, &self.fixed) {
            (Some(db), _) => db.lock().unwrap_or_else(PoisonError::into_inner).read(),
            (None, Some(settings)) => LoadedSettings::check(settings.clone(), self.platform),
            (None, None) => unreachable!("설정은 둘 중 하나로 얻는다"),
        };
        self.replace(read)
    }

    /// 다른 프로세스(CLI 등)가 설정 DB에 커밋했으면 다시 읽어 구성을 바꾼다. 바뀌지 않았으면 `None`. 앱이 2초마다
    /// 부른다(config.md 「다른 프로세스가 쓴 변경」). 앱 자신의 쓰기로는 다시 읽지 않는다.
    pub fn poll_settings(&self) -> Option<ReloadOutcome> {
        let db = self.settings.as_ref()?;
        let _reloading = self
            .reload_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let read = db.lock().unwrap_or_else(PoisonError::into_inner).poll()?;
        Some(self.replace(read))
    }

    /// 쓰기 경로(config.md 「쓰기 경로」). 커밋한 뒤 실행 중인 구성을 바꾼다 — 진행 중인 발화는 시작할 때 받은
    /// 구성을 끝까지 쓰고 다음 발화부터 새 구성을 쓴다([`Host::assembly`]). 단축키·STT·로그를 다시 거는 것은
    /// 부르는 쪽(앱)이 한다.
    pub fn write_settings(&self, edit: Edit) -> Result<SettingsWritten, SettingsWriteError> {
        let db = self
            .settings
            .as_ref()
            .ok_or(SettingsWriteError::NoDatabase)?;
        let _reloading = self
            .reload_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let written = db
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .write(edit)?;
        let outcome = self.replace(Ok(written.loaded.clone()));
        Ok(SettingsWritten { written, outcome })
    }

    /// 플레이그라운드 「프로필로 저장」을 쓰기 경로로 쓰고 실행 중 설정을 바꾼다([`write_settings`](Self::write_settings)
    /// 와 같다, 출처 `playground`). `make` 는 쓰기 잠금 안에서 다시 읽은 저장된 값을 받는다
    /// ([`crate::settings::write_playground`]).
    pub fn write_settings_playground(
        &self,
        make: impl FnOnce(&Settings) -> Result<Change, String>,
    ) -> Result<SettingsWritten, SettingsWriteError> {
        let db = self
            .settings
            .as_ref()
            .ok_or(SettingsWriteError::NoDatabase)?;
        let _reloading = self
            .reload_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let written = db
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .write_playground(make)?;
        let outcome = self.replace(Ok(written.loaded.clone()));
        Ok(SettingsWritten { written, outcome })
    }

    /// 이번 실행에서 설정 DB를 새로 만들어 처음 값을 넣었는가. 첫 실행 안내의 안내 모드가 쓴다(onboarding.md
    /// 「준비 상태와 다시 실행」). 설정 DB 없이 띄웠으면 `false`.
    pub fn settings_created(&self) -> bool {
        self.settings_created
    }

    /// 지금 설정 DB에 저장된 값과, 그것에 기본값을 채워 검증한 설정. 설정 화면의 가져오기·되돌리기 미리보기의 바탕이다
    /// (`talkloft_config::settings::import`, [`crate::settings::undo_preview`]). 실행 중 구성과 달리 다른 프로세스가
    /// 방금 쓴 값도 감시를 기다리지 않고 보인다. 쓰기 경로와 같은 연결에서 읽는다.
    pub fn stored_settings(&self) -> Result<LoadedSettings, SettingsReadError> {
        self.with_settings_db(|db| db.read().map_err(SettingsReadError::Stored))
    }

    /// 최근 변경 기록(새 것부터, 최대 `limit` 개. 설정 DB에는 최근 50개만 남는다).
    pub fn settings_changes(&self, limit: u32) -> Result<Vec<SettingsChange>, SettingsReadError> {
        self.with_settings_db(|db| Ok(db.store().recent_changes(limit)?))
    }

    /// 변경 기록 하나. 없으면(밀려났거나 모르는 ID) `None`.
    pub fn settings_change(
        &self,
        id: &SettingsChangeId,
    ) -> Result<Option<SettingsChange>, SettingsReadError> {
        self.with_settings_db(|db| Ok(db.store().get_change(id)?))
    }

    fn with_settings_db<T>(
        &self,
        read: impl FnOnce(&SettingsDb) -> Result<T, SettingsReadError>,
    ) -> Result<T, SettingsReadError> {
        let db = self
            .settings
            .as_ref()
            .ok_or(SettingsReadError::NoDatabase)?;
        read(&db.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// 읽은 설정으로 구성을 바꿔 넣는다. `reload_lock` 을 쥔 채 부른다.
    fn replace(&self, read: Result<LoadedSettings, Diagnostics>) -> ReloadOutcome {
        let previous = self.assembly();
        let loaded = match read {
            Ok(loaded) => loaded,
            Err(diagnostics) => {
                return ReloadOutcome {
                    applied: false,
                    diagnostics,
                    assembly_error: None,
                    key_problems: previous.key_problems().to_vec(),
                };
            }
        };
        let diagnostics = Diagnostics(loaded.warnings);
        let ui = loaded.ui;
        match Assembly::build(loaded.set, &self.secrets) {
            Ok(assembly) => {
                let key_problems = assembly.key_problems().to_vec();
                *self.current.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(assembly);
                *self.ui.write().unwrap_or_else(PoisonError::into_inner) = ui;
                ReloadOutcome {
                    applied: true,
                    diagnostics,
                    assembly_error: None,
                    key_problems,
                }
            }
            Err(error) => ReloadOutcome {
                applied: false,
                diagnostics,
                assembly_error: Some(error),
                key_problems: previous.key_problems().to_vec(),
            },
        }
    }

    pub fn data_dir(&self) -> &std::path::Path {
        &self.data_dir
    }

    pub fn platform(&self) -> Platform {
        self.platform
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

    /// 이 기기 이름(시작할 때 받은 값).
    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    /// 동기화 진입점. 설정 DB 없이 떴으면(`talkloft eval`) `None`.
    pub fn sync(&self) -> Option<&crate::sync::SyncDriver> {
        self.sync.as_ref()
    }

    pub fn trace_recorder(&self) -> &TraceRecorder {
        &self.traces
    }
}
