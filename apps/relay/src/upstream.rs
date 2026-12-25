//! 업스트림 묶음과 상태 확인(D-74 「업스트림과 라우팅」). 제공자는 앱과 같은 `talkloft-llm` 코드로 만든다.
//!
//! 상태 확인: 자체 서버 업스트림마다 [`HealthTiming::up_every`](30초)에 한 번 `GET {base_url}/models` 로 본다. 응답이
//! 오면(404 포함, 5xx 밖) 「살아 있음」, 연결·시간 초과·5xx 면 「꺼짐」이고 꺼진 것은 [`HealthTiming::down_every`]
//! (15초)마다 다시 본다. 꺼진 업스트림은 체인에서 건너뛰고 시도 목록에 `skipped_down` 으로 남긴다. 클라우드 업스트림은
//! 확인하지 않는다(요금, 요청 한도) — 실패는 체인이 받는다. 첫 확인이 끝나기 전(`unchecked`)은 건너뛰지 않는다.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use talkloft_config::config_file::{LlmConfig, LlmProviderType};
use talkloft_core::CancelToken;
use talkloft_core::{LlmProvider, SttProvider};
use talkloft_relay_proto::{UpstreamInfo, UpstreamRole, UpstreamStatus};
use tokio::task::JoinHandle;

use crate::config::{ConfigError, Place, RelayConfig};
use crate::keys::KeyRef;

/// STT 업스트림 한 조각의 기본 시간 제한. 앱의 원격 STT 기본값과 같다(host `DEFAULT_REMOTE_STT_TIMEOUT`, D-55).
pub const DEFAULT_STT_TIMEOUT: Duration = Duration::from_secs(10);

/// 로그 target. 상태가 바뀔 때만 한 줄을 낸다.
pub const HEALTH_LOG_TARGET: &str = "talkloft_relay::health";

/// 상태 확인 주기. 시험이 짧게 바꾼다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HealthTiming {
    /// 살아 있는(또는 아직 보지 않은) 업스트림을 다시 보는 간격.
    pub up_every: Duration,
    /// 꺼진 업스트림을 다시 보는 간격.
    pub down_every: Duration,
    /// 확인 요청 하나의 시간 제한.
    pub timeout: Duration,
}

impl Default for HealthTiming {
    fn default() -> Self {
        Self {
            up_every: Duration::from_secs(30),
            down_every: Duration::from_secs(15),
            timeout: Duration::from_secs(5),
        }
    }
}

const UNCHECKED: u8 = 0;
const UP: u8 = 1;
const DOWN: u8 = 2;

/// 업스트림 하나의 지금 상태.
#[derive(Debug, Default)]
pub struct Health(AtomicU8);

impl Health {
    pub fn get(&self) -> UpstreamStatus {
        match self.0.load(Ordering::Relaxed) {
            UP => UpstreamStatus::Up,
            DOWN => UpstreamStatus::Down,
            _ => UpstreamStatus::Unchecked,
        }
    }

    /// 바뀌었으면 `true`.
    pub fn set(&self, status: UpstreamStatus) -> bool {
        let value = match status {
            UpstreamStatus::Up => UP,
            UpstreamStatus::Down => DOWN,
            UpstreamStatus::Unchecked => UNCHECKED,
        };
        self.0.swap(value, Ordering::Relaxed) != value
    }

    pub fn is_down(&self) -> bool {
        self.get() == UpstreamStatus::Down
    }
}

pub struct SttUpstream {
    pub id: String,
    /// 설정에 적은 모델 이름. 없으면 빈 글자(사용량 기록).
    pub model: String,
    pub provider: Arc<dyn SttProvider>,
    pub timeout: Duration,
    pub place: Place,
    pub health: Arc<Health>,
}

pub struct LlmUpstream {
    pub id: String,
    /// 설정에 적은 모델 이름(사용량 기록).
    pub model: String,
    pub provider: Arc<dyn LlmProvider>,
    pub timeout: Duration,
    pub place: Place,
    pub health: Arc<Health>,
    /// 준비 운전 대상인가(D-54): 키 없는 `openai_compatible`.
    pub warmable: bool,
    /// 돌고 있는 준비 운전. 묶음이 바뀌면 함께 버려져, 새 설정의 발화가 앞 서버를 기다리지 않는다.
    pub warming: Mutex<Option<CancelToken>>,
}

/// 설정 한 판으로 만든 업스트림 묶음. 설정을 다시 읽으면 새 묶음으로 바뀌고, 이미 열린 세션은 연 때의 묶음을
/// 끝까지 쓴다. 버리면 상태 확인 작업도 멈춘다.
pub struct Upstreams {
    pub stt: Vec<SttUpstream>,
    pub llm: Vec<LlmUpstream>,
    checks: Mutex<Vec<JoinHandle<()>>>,
}

impl Drop for Upstreams {
    fn drop(&mut self) {
        for task in self
            .checks
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
        {
            task.abort();
        }
    }
}

impl Upstreams {
    /// 키를 읽고 제공자를 만든다. 키를 읽지 못하면 시작하지 않는다 — 서버는 사람이 고칠 때까지 같은 실패를 되풀이한다.
    pub fn build(config: &RelayConfig) -> Result<Self, ConfigError> {
        let mut errors = Vec::new();
        let default_llm_timeout = u64::from(LlmConfig::default().timeout_ms);
        let mut stt = Vec::new();
        for (i, entry) in config.stt.iter().enumerate() {
            let key = resolve(
                &format!("stt[{i}].api_key"),
                entry.api_key.as_ref(),
                &mut errors,
            );
            match talkloft_llm::remote_stt_from_config(&entry.id, &entry.provider, key) {
                Ok(provider) => stt.push(SttUpstream {
                    id: entry.id.clone(),
                    model: entry.provider.model.clone().unwrap_or_default(),
                    provider,
                    timeout: entry.provider.timeout_ms.map_or(DEFAULT_STT_TIMEOUT, |ms| {
                        Duration::from_millis(u64::from(ms))
                    }),
                    place: entry.place.clone(),
                    health: Arc::default(),
                }),
                Err(e) => errors.push(format!("stt[{i}]: {e}")),
            }
        }
        let mut llm = Vec::new();
        for (i, entry) in config.llm.iter().enumerate() {
            let key = resolve(
                &format!("llm[{i}].api_key"),
                entry.api_key.as_ref(),
                &mut errors,
            );
            match talkloft_llm::provider_from_config(&entry.id, &entry.provider, key) {
                Ok(provider) => llm.push(LlmUpstream {
                    id: entry.id.clone(),
                    model: entry.provider.model.clone(),
                    provider,
                    timeout: Duration::from_millis(
                        entry
                            .provider
                            .timeout_ms
                            .map_or(default_llm_timeout, u64::from),
                    ),
                    place: entry.place.clone(),
                    health: Arc::default(),
                    warmable: entry.provider.kind == LlmProviderType::OpenaiCompatible
                        && entry.api_key.is_none(),
                    warming: Mutex::default(),
                }),
                Err(e) => errors.push(format!("llm[{i}]: {e}")),
            }
        }
        if !errors.is_empty() {
            return Err(ConfigError(errors));
        }
        Ok(Self {
            stt,
            llm,
            checks: Mutex::new(Vec::new()),
        })
    }

    /// 자체 서버 업스트림마다 상태 확인 작업을 띄운다. tokio 런타임 안에서 부른다.
    pub fn start_checks(&self, timing: HealthTiming) {
        let client = match reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(timing.timeout)
            .timeout(timing.timeout)
            .build()
        {
            Ok(client) => client,
            Err(e) => {
                tracing::error!(target: HEALTH_LOG_TARGET, error = %e, "cannot build the health check client");
                return;
            }
        };
        let targets = self
            .stt
            .iter()
            .map(|u| (&u.id, &u.place, &u.health))
            .chain(self.llm.iter().map(|u| (&u.id, &u.place, &u.health)));
        let mut checks = self.checks.lock().unwrap_or_else(PoisonError::into_inner);
        for (id, place, health) in targets {
            let Some(url) = place.health_url.clone() else {
                continue;
            };
            let id = id.clone();
            let health = Arc::clone(health);
            let client = client.clone();
            checks.push(tokio::spawn(async move {
                loop {
                    let status = check(&client, &url).await;
                    if health.set(status) {
                        tracing::info!(target: HEALTH_LOG_TARGET, upstream = %id, status = ?status, "upstream status changed");
                    }
                    let wait = if status == UpstreamStatus::Down {
                        timing.down_every
                    } else {
                        timing.up_every
                    };
                    tokio::time::sleep(wait).await;
                }
            }));
        }
    }

    /// `/v1/info` 의 업스트림 목록. 키·주소의 userinfo·경로·쿼리는 없다.
    pub fn info(&self) -> Vec<UpstreamInfo> {
        let row = |id: &str, role, place: &Place, health: &Health| UpstreamInfo {
            id: id.to_owned(),
            role,
            destination: place.destination.clone(),
            host: place.host.clone(),
            retention: place.retention,
            status: if place.is_cloud() {
                UpstreamStatus::Unchecked
            } else {
                health.get()
            },
        };
        self.stt
            .iter()
            .map(|u| row(&u.id, UpstreamRole::Stt, &u.place, &u.health))
            .chain(
                self.llm
                    .iter()
                    .map(|u| row(&u.id, UpstreamRole::Llm, &u.place, &u.health)),
            )
            .collect()
    }

    /// 살아 있는(꺼짐이 아닌) STT 업스트림이 있는가.
    pub fn any_stt_live(&self) -> bool {
        self.stt.iter().any(|u| !u.health.is_down())
    }

    /// LLM 업스트림을 두었는데 모두 꺼져 있다.
    pub fn all_llm_down(&self) -> bool {
        !self.llm.is_empty() && self.llm.iter().all(|u| u.health.is_down())
    }
}

fn resolve(
    at: &str,
    key: Option<&KeyRef>,
    errors: &mut Vec<String>,
) -> Option<talkloft_llm::SecretString> {
    match key?.resolve() {
        Ok(key) => Some(key),
        Err(e) => {
            errors.push(format!("{at}: {e}"));
            None
        }
    }
}

/// 확인 한 번. 응답이 오면 본문은 읽지 않는다.
async fn check(client: &reqwest::Client, url: &str) -> UpstreamStatus {
    match client.get(url).send().await {
        Ok(response) if response.status().is_server_error() => UpstreamStatus::Down,
        Ok(_) => UpstreamStatus::Up,
        Err(_) => UpstreamStatus::Down,
    }
}
