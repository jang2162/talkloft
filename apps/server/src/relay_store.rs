//! 릴레이 설정(`<데이터 폴더>/relay/relay.yaml`)을 읽어 도는 릴레이에 적용한다. 설정이 틀리거나 키를 읽지 못해도
//! 서버는 뜬다(D-91 「서버 하나」): 처음이면 추론 서버가 없는 상태가 되고, 다시 읽기였으면 앞 업스트림을 계속 쓴다.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use talkloft_relay::{AppState, HealthTiming, RelayConfig, SessionSettings, TokenAuth, Upstreams};

/// 데이터 폴더 안의 릴레이 폴더. API 키 파일이 함께 드는 자리라 0700 이다.
pub const RELAY_DIR: &str = "relay";

pub(crate) const CONFIG_FILE: &str = "relay.yaml";

/// `relay.yaml` 의 지금 상태. 까닭의 줄에는 자리·종류와 키 참조만 있고 주소·비밀은 없어 로그에 남긴다.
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
        // 폴더 일로는 멈추지 않는다: 동기화는 릴레이 설정과 상관없이 돌고, 설정은 읽을 수 있으면 쓴다.
        if let Err(e) = prepare_private_dir(dir) {
            tracing::error!(error = %e, dir = %dir.display(), "cannot prepare the relay folder");
        }
        let empty = Upstreams::build(&RelayConfig::empty())?;
        let app = AppState::new(auth, empty, settings);
        let sweeper = app.spawn_sweeper();
        let store = Self {
            config: dir.join(CONFIG_FILE),
            app,
            timing,
            sweeper,
        };
        store.apply("starting with no upstreams");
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
        self.apply("keeping the previous upstreams")
    }

    /// `otherwise` 는 읽지 못했을 때 릴레이가 어떤 상태인지다.
    fn apply(&self, otherwise: &str) -> RelayState {
        let (state, upstreams) = self.read();
        match upstreams {
            Some(upstreams) => {
                if state == RelayState::Empty {
                    tracing::info!(
                        "relay.yaml is missing or lists no upstream; the relay has none"
                    );
                } else {
                    let (stt, llm) = (upstreams.stt.len(), upstreams.llm.len());
                    tracing::info!(stt, llm, "relay.yaml loaded");
                }
                upstreams.start_checks(self.timing);
                self.app.replace_upstreams(upstreams);
            }
            None => {
                if let RelayState::MissingKeys(why) | RelayState::Invalid(why) = &state {
                    for reason in why {
                        tracing::error!(reason = %reason, "relay.yaml not loaded; {otherwise}");
                    }
                }
            }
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

/// 폴더를 만들고 0700 으로 둔다. 이미 0700 이면 `chmod` 를 부르지 않는다(남의 폴더나 읽기 전용 마운트에서 거절된다).
pub(crate) fn prepare_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(dir)?.permissions().mode() & 0o777 != 0o700 {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}
