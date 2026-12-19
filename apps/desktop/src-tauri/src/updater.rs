//! 자동 업데이트(distribution.md 「자동 업데이트」, D-25).
//!
//! - 확인은 Tauri 업데이터 플러그인이 `tauri.conf.json` 의 `plugins.updater`(GitHub Releases 의 `latest.json`, 업데이터
//!   공개키, `requireSignedVersion`)로 한다. 공개키가 비어 있는 빌드는 확인하지 않는다(네트워크를 쓰지 않는다).
//! - 네트워크는 사용자가 시킨 때만 쓴다(구현 안내 규칙 11): 설정 `updates.auto_check` 를 켰으면 하루 한 번, 아니면 설정
//!   창의 「업데이트 확인」을 누를 때만. 켜는 자리는 첫 실행 안내와 설정 창 「정보」다. 기본값은 꺼짐이다.
//! - 새 판이 있으면 업데이트 파일을 백그라운드로 받아 서명을 확인한 뒤 메모리에 들고 있다가, 앱이 끝날 때(트레이
//!   「종료」·「지금 재시작」) 설치한다. 실행 중에 번들을 바꾸지 않는 까닭은 엔진 워커를 같은 실행 파일로 다시 띄우기
//!   때문이다 — 바꾼 뒤 띄운 워커가 새 판이 되어 옛 판 앱과 말을 맞추지 못한다.
//! - 서명이 맞지 않는 파일은 설치하지 않고 그 이유를 화면에 보인다(플러그인 `Update::download` 가 받은 바이트를 공개키로
//!   확인하고, 설치 직전 `Update::install` 이 다시 확인한다).
//! - 녹음·처리·미리보기 중에는 재시작을 묻지 않는다([`UpdaterCore::view`] 의 `restart_offer`, [`UpdaterCore::restart_check`]).
//!
//! 확인 시각은 데이터 폴더의 상태 파일 `updater.json` 에 둔다. 설정이 아니라 앱 상태라 설정 DB 에 쓰지 않는다(D-27).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;
use tauri_plugin_updater::{Error as PluginError, Update, Updater, UpdaterBuilder, UpdaterExt};
use tauri_specta::Event;

use crate::commands::{CommandError, CommandResult};
use crate::shell::Shell;

pub const STATE_FILE: &str = "updater.json";
const FILE_VERSION: u32 = 1;

/// 자동 확인 간격: 하루 한 번.
pub const AUTO_CHECK_INTERVAL_MS: i64 = 24 * 60 * 60 * 1000;
/// 앱이 뜬 뒤 첫 자동 확인 판정까지. 시작하는 동안(모델 올리기 등)과 겹치지 않게 조금 기다린다.
pub const FIRST_TICK: Duration = Duration::from_secs(30);
/// 자동 확인 판정 주기. 판정은 설정과 상태 파일만 보고 네트워크를 쓰지 않는다 — 켜고 하루가 지났을 때만 요청한다.
pub const TICK: Duration = Duration::from_secs(60);
/// 확인 요청 전체의 시간 제한. 플러그인은 이것을 받기에 넘기지 않는다.
const CHECK_TIMEOUT: Duration = Duration::from_secs(120);
/// 확인과 받기에서 이만큼 한 바이트도 오지 않으면 끊는다. 이것이 없으면 잠자기나 망 전환으로 멈춘 받기가 끝나지 않고,
/// [`UpdaterCore::check`] 의 잠금이 풀리지 않아 앱을 다시 켤 때까지 업데이트 확인도 막힌다. 받기 전체에는 제한을 두지
/// 않는다 — 느린 망에서 늘 실패한다.
const STALL_TIMEOUT: Duration = Duration::from_secs(60);

/// 화면이 보는 업데이트 상태.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UpdatePhase {
    /// 이번 실행에서 아직 확인하지 않았다.
    Idle,
    Checking,
    /// 지금 판이 가장 새것이다.
    UpToDate,
    /// 새 판을 받는 중이다. 크기를 모르면 `percent` 가 없다.
    Downloading {
        version: String,
        percent: Option<u8>,
    },
    /// 새 판을 받아 서명까지 확인했다. 앱을 다시 시작하면(또는 다음에 열 때) 적용된다.
    Ready {
        version: String,
    },
    /// 확인·받기에 실패했다. 받은 것은 설치하지 않는다.
    Failed {
        reason: UpdateFailure,
    },
}

/// 실패 까닭. 화면이 `kind` 로 문구를 고른다. 오류 원문은 로그에만 남긴다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UpdateFailure {
    /// 이 빌드에는 업데이터 공개키가 없다(직접 빌드한 앱). 확인하지 않는다.
    NotConfigured,
    /// 서버에 닿지 못했거나 오류로 답했다.
    Network,
    /// 받은 업데이트 파일의 서명이 앱에 든 공개키와 맞지 않거나(변조·다른 키), 서명한 판이 알린 판과 다르다.
    BadSignature,
    /// 새 판 정보(`latest.json`)를 읽지 못했다.
    BadManifest,
    /// 게시된 최신 Release 에 `latest.json` 이 없다(서버가 성공이 아닌 상태로 답함, 예: 404). 서명·공증하지 않은 판은
    /// 자동 업데이트를 내지 않는다(distribution.md 「출시 빌드 과정」).
    NoRelease,
    /// 새 판에 이 기기(Apple Silicon macOS)용 파일이 없다.
    NoBuildForThisDevice,
    /// 설치한 앱 번들에서 돈 것이 아니라(개발 실행) 받아 둘 자리가 없다.
    NotInstallable,
    /// 그 밖의 오류(로그에 남는다).
    Other,
}

impl UpdateFailure {
    pub fn kind(self) -> &'static str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::Network => "network",
            Self::BadSignature => "bad_signature",
            Self::BadManifest => "bad_manifest",
            Self::NoRelease => "no_release",
            Self::NoBuildForThisDevice => "no_build_for_this_device",
            Self::NotInstallable => "not_installable",
            Self::Other => "other",
        }
    }

    /// 플러그인 오류의 까닭. 서명·서명한 판에 관한 것은 모두 [`UpdateFailure::BadSignature`] 다.
    pub fn of(error: &PluginError) -> Self {
        match error {
            PluginError::Minisign(_)
            | PluginError::Base64(_)
            | PluginError::SignatureUtf8(_)
            | PluginError::SignedVersionMismatch { .. }
            | PluginError::MissingSignedVersion => Self::BadSignature,
            PluginError::TargetNotFound(_)
            | PluginError::TargetsNotFound(_)
            | PluginError::UnsupportedArch
            | PluginError::UnsupportedOs => Self::NoBuildForThisDevice,
            // 플러그인은 성공이 아닌 상태(404 등)의 답을 오류로 남기지 않고 「Release 없음」으로 끝낸다.
            PluginError::ReleaseNotFound => Self::NoRelease,
            PluginError::Serialization(_)
            | PluginError::Semver(_)
            | PluginError::UrlParse(_)
            | PluginError::FormatDate => Self::BadManifest,
            PluginError::Reqwest(_) | PluginError::Network(_) | PluginError::Http(_) => {
                Self::Network
            }
            _ => Self::Other,
        }
    }
}

/// 「정보」 화면의 업데이트 칸.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct UpdateView {
    /// 지금 판(Cargo 작업 공간 판).
    pub current_version: String,
    /// 이 빌드에 업데이터 공개키가 있다. 없으면 확인 단추가 까닭을 보인다.
    pub configured: bool,
    /// 설정 `updates.auto_check`.
    pub auto_check: bool,
    /// 마지막으로 확인에 성공한 UTC 밀리초.
    pub last_checked_ms: Option<f64>,
    pub phase: UpdatePhase,
    /// 받아 둔 새 판이 있고 지금 바쁘지 않다 — 「지금 재시작」을 보인다.
    pub restart_offer: bool,
    /// 받아 둔 새 판이 있지만 녹음·처리·미리보기 중이라 재시작을 묻지 않는다.
    pub restart_waiting: bool,
}

/// 업데이트 상태가 바뀌었다. 「정보」와 홈이 [`UpdateView`] 를 다시 읽는다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, Event)]
pub struct UpdateChanged;

/// 누가 확인을 시켰나. 자동 확인은 끈 동안·하루가 지나지 않은 동안 요청하지 않는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Manual,
    Auto,
}

/// 「지금 재시작」을 하지 않는 까닭.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestartRefused {
    /// 녹음·처리·미리보기 중이다.
    Busy,
    /// 받아 둔 새 판이 없다.
    NothingReady,
}

// ---- 상태 파일 ----

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdaterFile {
    pub version: u32,
    /// 마지막으로 확인을 시도한 UTC 밀리초. 자동 확인의 「하루 한 번」은 이것으로 센다(실패해도 하루를 기다린다).
    pub last_attempt_ms: Option<i64>,
    /// 마지막으로 확인에 성공한 UTC 밀리초(화면의 「마지막 확인」).
    pub last_success_ms: Option<i64>,
}

#[derive(Debug)]
pub struct UpdaterStore {
    path: PathBuf,
}

impl UpdaterStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(STATE_FILE),
        }
    }

    /// 없거나 읽지 못하면 처음 상태다(다음 저장 때 덮는다).
    pub fn load(&self) -> UpdaterFile {
        std::fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(UpdaterFile {
                version: FILE_VERSION,
                ..UpdaterFile::default()
            })
    }

    fn update(&self, change: impl FnOnce(&mut UpdaterFile)) {
        let mut file = self.load();
        file.version = FILE_VERSION;
        change(&mut file);
        if let Err(error) = self.save(&file) {
            // 경로에는 사용자 이름이 들 수 있어 남기지 않는다.
            tracing::warn!(kind = ?error.kind(), "updater state not saved");
        }
    }

    fn save(&self, file: &UpdaterFile) -> io::Result<()> {
        let tmp = self.path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(file).map_err(io::Error::other)?;
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(tmp, &self.path)
    }
}

/// 자동 확인을 할 때인가: 켜져 있고, 한 번도 시도하지 않았거나 마지막 시도에서 하루가 지났다. 시계가 뒤로 갔으면(마지막
/// 시도가 미래) 그때도 한다 — 그러지 않으면 시계가 따라잡을 때까지 확인이 멈춘다.
pub fn auto_check_due(auto_check: bool, last_attempt_ms: Option<i64>, now_ms: i64) -> bool {
    auto_check
        && match last_attempt_ms {
            None => true,
            Some(last) => last > now_ms || now_ms - last >= AUTO_CHECK_INTERVAL_MS,
        }
}

/// 이 실행 파일이 설치된 앱 번들(`<이름>.app/Contents/MacOS/<실행 파일>`) 안에 있다. 플러그인은 그 번들을 통째로 바꿔
/// 설치하므로, 개발 실행(`target/debug`)에서 설치하면 빌드 폴더를 앱으로 바꿔 버린다.
pub fn runs_from_app_bundle(exe: &Path) -> bool {
    let mut up = exe.ancestors().skip(1);
    let (Some(macos), Some(contents), Some(bundle)) = (up.next(), up.next(), up.next()) else {
        return false;
    };
    macos.file_name().is_some_and(|n| n == "MacOS")
        && contents.file_name().is_some_and(|n| n == "Contents")
        && bundle.extension().is_some_and(|e| e == "app")
}

// ---- 상태 기계 ----

type MakeUpdater = Box<dyn Fn() -> Result<Updater, PluginError> + Send + Sync>;

/// 받아 두고 서명을 확인한 업데이트. 앱이 끝날 때 설치한다.
struct Pending {
    update: Update,
    bytes: Vec<u8>,
}

struct Inner {
    phase: UpdatePhase,
    pending: Option<Pending>,
}

/// 앱 쪽 업데이트 상태. Tauri 와는 업데이터를 만드는 함수·바쁨 판정·변경 알림으로만 이어져 가짜 앱으로 시험한다.
pub struct UpdaterCore {
    current_version: String,
    configured: bool,
    installable: bool,
    store: UpdaterStore,
    make: MakeUpdater,
    busy: Box<dyn Fn() -> bool + Send + Sync>,
    changed: Box<dyn Fn() + Send + Sync>,
    inner: Mutex<Inner>,
    /// 확인·받기는 한 번에 하나다. 이미 돌고 있으면 새 요청은 하지 않는다.
    running: tokio::sync::Mutex<()>,
}

pub struct CoreParts {
    pub current_version: String,
    /// 업데이터 공개키가 있다. 없으면 어떤 확인도 요청하지 않는다.
    pub configured: bool,
    /// 받은 것을 설치할 수 있는 실행이다([`runs_from_app_bundle`]).
    pub installable: bool,
    pub data_dir: PathBuf,
    pub make: MakeUpdater,
    pub busy: Box<dyn Fn() -> bool + Send + Sync>,
    pub changed: Box<dyn Fn() + Send + Sync>,
}

impl UpdaterCore {
    pub fn new(parts: CoreParts) -> Arc<Self> {
        Arc::new(Self {
            current_version: parts.current_version,
            configured: parts.configured,
            installable: parts.installable,
            store: UpdaterStore::new(&parts.data_dir),
            make: parts.make,
            busy: parts.busy,
            changed: parts.changed,
            inner: Mutex::new(Inner {
                phase: UpdatePhase::Idle,
                pending: None,
            }),
            running: tokio::sync::Mutex::new(()),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_phase(&self, phase: UpdatePhase) {
        let changed = {
            let mut inner = self.lock();
            let changed = inner.phase != phase;
            inner.phase = phase;
            changed
        };
        if changed {
            (self.changed)();
        }
    }

    pub fn phase(&self) -> UpdatePhase {
        self.lock().phase.clone()
    }

    pub fn view(&self, auto_check: bool) -> UpdateView {
        let busy = (self.busy)();
        let inner = self.lock();
        let ready = inner.pending.is_some();
        UpdateView {
            current_version: self.current_version.clone(),
            configured: self.configured,
            auto_check,
            last_checked_ms: self.store.load().last_success_ms.map(|ms| ms as f64),
            phase: inner.phase.clone(),
            restart_offer: ready && !busy,
            restart_waiting: ready && busy,
        }
    }

    /// 「지금 재시작」을 해도 되는가. 녹음·처리·미리보기 중이면 [`RestartRefused::Busy`].
    pub fn restart_check(&self) -> Result<(), RestartRefused> {
        if self.lock().pending.is_none() {
            return Err(RestartRefused::NothingReady);
        }
        if (self.busy)() {
            return Err(RestartRefused::Busy);
        }
        Ok(())
    }

    /// 자동 확인 판정 한 번. 할 때가 아니면 아무 요청도 하지 않는다. 확인했으면 `true`.
    pub async fn tick(&self, auto_check: bool, now_ms: i64) -> bool {
        if !self.configured || self.lock().pending.is_some() {
            return false;
        }
        if !auto_check_due(auto_check, self.store.load().last_attempt_ms, now_ms) {
            return false;
        }
        self.check(Trigger::Auto, now_ms).await;
        true
    }

    /// 확인하고, 새 판이 있으면 받아 서명을 확인해 들고 있는다. 끝난 단계를 돌려준다.
    pub async fn check(&self, trigger: Trigger, now_ms: i64) -> UpdatePhase {
        if !self.configured {
            if trigger == Trigger::Manual {
                self.set_phase(UpdatePhase::Failed {
                    reason: UpdateFailure::NotConfigured,
                });
            }
            return self.phase();
        }
        let Ok(_running) = self.running.try_lock() else {
            return self.phase();
        };
        // 이미 받아 둔 판이 있으면 다시 받지 않는다(재시작하면 적용된다).
        if self.lock().pending.is_some() {
            return self.phase();
        }
        self.set_phase(UpdatePhase::Checking);
        self.store.update(|f| f.last_attempt_ms = Some(now_ms));
        let found = match (self.make)() {
            Ok(updater) => updater.check().await,
            Err(error) => Err(error),
        };
        let update = match found {
            Ok(None) => {
                self.store.update(|f| f.last_success_ms = Some(now_ms));
                tracing::info!(?trigger, "update check: up to date");
                self.set_phase(UpdatePhase::UpToDate);
                return self.phase();
            }
            Ok(Some(update)) => {
                self.store.update(|f| f.last_success_ms = Some(now_ms));
                update
            }
            Err(error) => return self.fail(&error, "update check failed"),
        };
        let version = update.version.clone();
        tracing::info!(?trigger, %version, "update found");
        if !self.installable {
            tracing::info!("update not downloaded: not running from an app bundle");
            self.set_phase(UpdatePhase::Failed {
                reason: UpdateFailure::NotInstallable,
            });
            return self.phase();
        }
        self.set_phase(UpdatePhase::Downloading {
            version: version.clone(),
            percent: None,
        });
        let mut received: u64 = 0;
        let mut shown: Option<u8> = None;
        let downloaded = update
            .download(
                |chunk, total| {
                    received += chunk as u64;
                    let percent = total
                        .filter(|t| *t > 0)
                        .map(|t| (received.min(t) * 100 / t) as u8);
                    if percent != shown {
                        shown = percent;
                        self.set_phase(UpdatePhase::Downloading {
                            version: version.clone(),
                            percent,
                        });
                    }
                },
                || {},
            )
            .await;
        match downloaded {
            Ok(bytes) => {
                tracing::info!(%version, size = bytes.len(), "update downloaded and verified");
                self.lock().pending = Some(Pending { update, bytes });
                self.set_phase(UpdatePhase::Ready { version });
            }
            Err(error) => return self.fail(&error, "update download rejected"),
        }
        self.phase()
    }

    fn fail(&self, error: &PluginError, what: &'static str) -> UpdatePhase {
        let reason = UpdateFailure::of(error);
        match error {
            // 입출력 오류 문장에는 경로(사용자 이름)가 들 수 있다.
            PluginError::Io(e) => {
                tracing::warn!(reason = reason.kind(), kind = ?e.kind(), "{what}")
            }
            _ => tracing::warn!(reason = reason.kind(), %error, "{what}"),
        }
        self.set_phase(UpdatePhase::Failed { reason });
        self.phase()
    }

    /// 앱이 끝날 때 받아 둔 업데이트를 설치한다(서명을 한 번 더 확인한다). 설치할 것이 없으면 `None`.
    pub fn install_pending(&self) -> Option<Result<String, UpdateFailure>> {
        let pending = self.lock().pending.take()?;
        let version = pending.update.version.clone();
        Some(match pending.update.install(&pending.bytes) {
            Ok(()) => {
                tracing::info!(%version, "update installed; applies on the next start");
                Ok(version)
            }
            Err(error) => {
                let reason = UpdateFailure::of(&error);
                tracing::warn!(reason = reason.kind(), %version, "update not installed");
                Err(reason)
            }
        })
    }
}

/// 설정 창 밖에서 하루 한 번 자동 확인을 판정하는 루프. `auto_check` 는 지금 설정 값을 읽는다.
pub fn spawn_scheduler(core: Arc<UpdaterCore>, auto_check: impl Fn() -> bool + Send + 'static) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_TICK).await;
        loop {
            core.tick(auto_check(), now_ms()).await;
            tokio::time::sleep(TICK).await;
        }
    });
}

pub fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// `tauri.conf.json` 의 `plugins.updater.pubkey` 가 있다.
pub fn configured_pubkey<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> bool {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|c| c.get("pubkey"))
        .and_then(|k| k.as_str())
        .is_some_and(|k| !k.trim().is_empty())
}

/// 앱의 업데이터. 시간 제한만 더하고 주소·공개키는 플러그인 설정을 쓴다.
pub fn make_updater<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> MakeUpdater {
    Box::new(move || limited(app.updater_builder(), STALL_TIMEOUT).build())
}

fn limited(builder: UpdaterBuilder, stall: Duration) -> UpdaterBuilder {
    builder
        .timeout(CHECK_TIMEOUT)
        .configure_client(move |client| client.read_timeout(stall))
}

// ---- 명령 ----

fn core(shell: &State<'_, Shell>) -> CommandResult<(Arc<UpdaterCore>, bool)> {
    let services = shell.services()?;
    let auto_check = services
        .runtime
        .assembly()
        .config()
        .config
        .updates
        .auto_check;
    Ok((Arc::clone(&services.updater), auto_check))
}

/// 「정보」의 업데이트 칸.
#[tauri::command]
#[specta::specta]
pub fn update_status(shell: State<'_, Shell>) -> CommandResult<UpdateView> {
    let (core, auto_check) = core(&shell)?;
    Ok(core.view(auto_check))
}

/// 「업데이트 확인」: 지금 확인하고, 새 판이 있으면 백그라운드로 받는다. 바로 돌아오고 진행은 [`UpdateChanged`] 로 알린다.
#[tauri::command]
#[specta::specta]
pub fn update_check(shell: State<'_, Shell>) -> CommandResult<UpdateView> {
    let (core, auto_check) = core(&shell)?;
    let running = Arc::clone(&core);
    tauri::async_runtime::spawn(async move {
        running.check(Trigger::Manual, now_ms()).await;
    });
    Ok(core.view(auto_check))
}

/// 「지금 재시작」: 받아 둔 새 판을 설치하고 다시 시작한다(설치는 `RunEvent::Exit` 에서). 녹음·처리·미리보기 중이면
/// 하지 않는다.
#[tauri::command]
#[specta::specta]
pub fn update_restart(app: tauri::AppHandle, shell: State<'_, Shell>) -> CommandResult<()> {
    let (core, _) = core(&shell)?;
    match core.restart_check() {
        Ok(()) => {
            tracing::info!("restarting to apply the update");
            app.request_restart();
            Ok(())
        }
        Err(RestartRefused::Busy) => Err(CommandError::DictationBusy),
        Err(RestartRefused::NothingReady) => Err(CommandError::UpdateNotReady),
    }
}

#[cfg(test)]
mod tests;
