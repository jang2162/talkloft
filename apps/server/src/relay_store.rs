//! 릴레이 설정(`<데이터 폴더>/relay/relay.yaml`)을 읽어 도는 릴레이에 적용한다. 설정이 틀리거나 키를 읽지 못해도
//! 서버는 뜬다(D-91 「서버 하나」): 처음이면 추론 서버가 없는 상태가 되고, 다시 읽기였으면 앞 업스트림을 계속 쓴다.

mod save;
mod view;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use talkloft_relay::config::ConfigError;
use talkloft_relay::{
    AppState, HealthTiming, RelayConfig, SessionSettings, TokenAuth, Upstreams, UsageSink,
};

/// 데이터 폴더 안의 릴레이 폴더. API 키 파일이 함께 드는 자리라 0700 이다.
pub const RELAY_DIR: &str = "relay";

pub(crate) const CONFIG_FILE: &str = "relay.yaml";

pub use save::{Draft, DraftEntry, KeyChange, SaveError};
pub use view::{RelayView, SavedKey, ViewEntry};

/// `relay.yaml` 의 지금 상태. 까닭의 줄에는 자리·종류, 파일 경로, 키 참조가 있고 주소·비밀은 없어 로그에 남긴다.
/// 콘솔에는 [`RelayStore::view`] 가 참조와 경로를 뗀 것만 낸다.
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
    /// 저장·되돌리기·다시 읽기가 한 번에 하나만 돈다.
    changing: Mutex<()>,
    #[cfg(test)]
    fail_at: Mutex<Option<save::Step>>,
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
        usage: Arc<dyn UsageSink>,
    ) -> anyhow::Result<Self> {
        // 폴더 일로는 멈추지 않는다: 동기화는 릴레이 설정과 상관없이 돌고, 설정은 읽을 수 있으면 쓴다.
        if let Err(e) = prepare_private_dir(dir) {
            tracing::error!(error = %e, dir = %dir.display(), "cannot prepare the relay folder");
        }
        let empty = Upstreams::build(&RelayConfig::empty())?;
        let app = AppState::new(auth, empty, settings, usage);
        let sweeper = app.spawn_sweeper();
        let store = Self {
            config: dir.join(CONFIG_FILE),
            app,
            timing,
            sweeper,
            changing: Mutex::new(()),
            #[cfg(test)]
            fail_at: Mutex::new(None),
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
        let _changing = self.lock();
        self.apply("keeping the previous upstreams")
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 도는 업스트림을 바꾼다. 앞 묶음은 열린 세션이 끝까지 쓴다.
    fn install(&self, upstreams: Upstreams) {
        let (stt, llm) = (upstreams.stt.len(), upstreams.llm.len());
        if stt + llm == 0 {
            tracing::info!("relay.yaml is missing or lists no upstream; the relay has none");
        } else {
            tracing::info!(stt, llm, "relay.yaml loaded");
        }
        upstreams.start_checks(self.timing);
        self.app.replace_upstreams(upstreams);
    }

    /// `otherwise` 는 읽지 못했을 때 릴레이가 어떤 상태인지다.
    fn apply(&self, otherwise: &str) -> RelayState {
        let (state, upstreams) = self.read();
        match upstreams {
            Some(upstreams) => self.install(upstreams),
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
        evaluate(RelayConfig::load(&self.config))
    }
}

fn evaluate(config: Result<RelayConfig, ConfigError>) -> (RelayState, Option<Upstreams>) {
    let config = match config {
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

/// `llm[0].api_key: <까닭>` 에서 자리만. 까닭에는 키 참조의 이름·경로가 있다.
fn places(lines: Vec<String>) -> Vec<String> {
    lines
        .into_iter()
        .map(|line| match line.split_once(": ") {
            Some((place, _)) => place.to_owned(),
            None => line,
        })
        .collect()
}

/// 읽지 못한 키의 콘솔용 까닭: 자리와 종류.
pub(crate) fn unreadable(places: Vec<String>) -> Vec<String> {
    places
        .into_iter()
        .map(|place| format!("{place}: the key cannot be read"))
        .collect()
}

/// 검증 오류 앞의 파일 경로를 뗀다. YAML 진단은 경로 뒤에 줄과 칸(`:2:1: `)이 붙어, 파일 이름만 남긴다.
fn without_path(path: &Path, lines: Vec<String>) -> Vec<String> {
    let shown = path.display().to_string();
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    lines
        .into_iter()
        .map(|line| match line.strip_prefix(&shown) {
            Some(rest) => match rest.strip_prefix(": ") {
                Some(why) => why.to_owned(),
                None => format!("{name}{rest}"),
            },
            None => line,
        })
        .collect()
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
