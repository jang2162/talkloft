//! 릴레이 설정(`<데이터 폴더>/relay/relay.yaml`)을 읽어 도는 릴레이에 적용한다. 설정이 틀리거나 키를 읽지 못해도
//! 서버는 뜬다(D-91 「서버 하나」): 처음이면 추론 서버가 없는 상태가 되고, 다시 읽기였으면 앞 업스트림을 계속 쓴다.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use talkloft_relay::{AppState, HealthTiming, RelayConfig, SessionSettings, TokenAuth, Upstreams};

/// 데이터 폴더 안의 릴레이 폴더. API 키 파일이 함께 드는 자리라 0700 이다.
pub const RELAY_DIR: &str = "relay";

const CONFIG_FILE: &str = "relay.yaml";

/// `relay.yaml` 의 지금 상태. 까닭의 줄에는 자리와 키 참조가 있고 주소가 있을 수 있어 로그에 남기지 않는 것이 있다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayState {
    /// 파일이 없거나 업스트림이 하나도 없다.
    Empty,
    Ready,
    MissingKeys(Vec<String>),
    Invalid(Vec<String>),
}

pub struct RelayStore {
    config: PathBuf,
    app: AppState,
    timing: HealthTiming,
    sweeper: tokio::task::JoinHandle<()>,
}

impl Drop for RelayStore {
    fn drop(&mut self) {
        self.sweeper.abort();
    }
}

impl RelayStore {
    /// `dir` 은 릴레이 폴더다(없으면 만든다). tokio 런타임 안에서 부른다.
    pub fn open(
        dir: &Path,
        auth: Arc<dyn TokenAuth>,
        settings: SessionSettings,
        timing: HealthTiming,
    ) -> anyhow::Result<Self> {
        create_private_dir(dir).with_context(|| format!("create {}", dir.display()))?;
        let empty = Upstreams::build(&RelayConfig::empty())?;
        let app = AppState::new(auth, empty, settings);
        let sweeper = app.spawn_sweeper();
        let store = Self {
            config: dir.join(CONFIG_FILE),
            app,
            timing,
            sweeper,
        };
        store.reload();
        Ok(store)
    }

    pub fn app(&self) -> &AppState {
        &self.app
    }

    /// 지금 파일의 상태. 도는 업스트림은 바꾸지 않는다.
    pub fn state(&self) -> RelayState {
        self.read().0
    }

    /// 파일을 다시 읽는다. `Ready`·`Empty` 일 때만 업스트림을 바꾼다.
    pub fn reload(&self) -> RelayState {
        let (state, upstreams) = self.read();
        match upstreams {
            Some(upstreams) => {
                upstreams.start_checks(self.timing);
                self.app.replace_upstreams(upstreams);
                tracing::info!("relay.yaml loaded");
            }
            None => match &state {
                // 까닭은 자리와 키 참조(`env:`·`file:`)뿐이다.
                RelayState::MissingKeys(why) => {
                    for reason in why {
                        tracing::error!(reason = %reason, "relay.yaml not loaded; missing key");
                    }
                }
                // 검증 문구에는 업스트림 주소가 들 수 있어 수만 남긴다.
                RelayState::Invalid(why) => {
                    tracing::error!(errors = why.len(), "relay.yaml not loaded; it is invalid");
                }
                RelayState::Empty | RelayState::Ready => {}
            },
        }
        state
    }

    fn read(&self) -> (RelayState, Option<Upstreams>) {
        let config = match RelayConfig::load(&self.config) {
            Ok(config) => config,
            Err(e) => return (RelayState::Invalid(e.0), None),
        };
        let missing = config.missing_keys();
        if !missing.is_empty() {
            return (RelayState::MissingKeys(missing), None);
        }
        let state = if config == RelayConfig::empty() {
            RelayState::Empty
        } else {
            RelayState::Ready
        };
        match Upstreams::build(&config) {
            Ok(upstreams) => (state, Some(upstreams)),
            Err(e) => (RelayState::Invalid(e.0), None),
        }
    }
}

fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}
