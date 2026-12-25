//! 서버의 메모리와 DB 를 나눠 쓰게 하는 것(D-99). 앞의 셋은 한도를 정하지 않아도 늘 걸리고, 정상 사용은 닿지
//! 않는 값이다. 상태는 메모리에만 있다.
//!
//! - 푸시 본문: 읽기 전에 그 크기만큼 자리를 얻는다. 자리가 나기를 기다리고, 오래 기다렸을 때만 거절한다.
//! - 본문을 받는 시간.
//! - 연결 주소의 동시 DB 조회.
//! - 계정의 1분 요청 수(한도를 정했을 때), 주소마다의 연결 시도(`TRUST_PROXY` 가 있을 때).

use std::collections::HashMap;
use std::hash::Hash;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::http::HeaderMap;
use talkloft_sync_proto::MAX_PUSH_BODY_BYTES;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::{Instant, timeout_at};

/// 이보다 작은 푸시는 작은 자리에서 받는다. 설정과 기록의 꽉 찬 푸시(500행)도 대개 1 MB 를 넘지 않는다.
pub const SMALL_PUSH_BYTES: usize = 4 * 1024 * 1024;
/// 작은 푸시의 본문을 함께 메모리에 두는 양.
pub const SMALL_POOL_BYTES: usize = 32 * 1024 * 1024;
/// 한 계정이 함께 올리는 푸시 수.
pub const PUSHES_PER_ACCOUNT: usize = 4;
/// 자리를 기다리는 시간. 앱의 요청 제한(60초) 안에서 답한다.
pub const PUSH_WAIT: Duration = Duration::from_secs(25);
/// 푸시 본문을 받는 시간. 앱도 60초면 그만둔다.
pub const PUSH_READ: Duration = Duration::from_secs(60);
/// 연결 주소가 함께 하는 DB 조회 수.
pub const CONNECTS_AT_ONCE: usize = 2;
/// 연결 주소가 차례를 기다리는 시간.
pub const CONNECT_WAIT: Duration = Duration::from_secs(10);
/// 주소 하나의 1분 연결 시도 수.
pub const CONNECTS_PER_MINUTE: u64 = 30;

const MINUTE: Duration = Duration::from_secs(60);
/// 자리의 단위. 이보다 작은 본문도 한 단위를 쓴다.
const UNIT: usize = 64 * 1024;
/// 주소 표가 이만큼 차면 지난 것을 치운다. 그래도 차 있으면 비운다.
const MAX_ADDRESSES: usize = 10_000;

fn units(bytes: usize) -> u32 {
    u32::try_from(bytes.div_ceil(UNIT).max(1)).unwrap_or(u32::MAX)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 1분 창 하나에 센 수.
struct Windows<K>(Mutex<HashMap<K, (Instant, u64)>>);

impl<K: Eq + Hash> Windows<K> {
    /// 하나를 더 받는다. 넘으면 창이 끝날 때까지의 시간이다.
    fn count(&self, key: K, most: u64) -> Result<(), Duration> {
        let mut windows = lock(&self.0);
        let now = Instant::now();
        if windows.len() >= MAX_ADDRESSES {
            windows.retain(|_, (since, _)| now - *since < MINUTE);
            if windows.len() >= MAX_ADDRESSES {
                windows.clear();
            }
        }
        let window = windows.entry(key).or_insert((now, 0));
        if now - window.0 >= MINUTE {
            *window = (now, 0);
        }
        if window.1 >= most {
            return Err(MINUTE - (now - window.0));
        }
        window.1 += 1;
        Ok(())
    }
}

pub struct Guard {
    small: Arc<Semaphore>,
    large: Arc<Semaphore>,
    accounts: Mutex<HashMap<String, Arc<Semaphore>>>,
    connects: Arc<Semaphore>,
    requests: Windows<String>,
    addresses: Windows<IpAddr>,
    trusted: Option<TrustedProxies>,
}

/// 푸시 하나의 자리. 처리를 마칠 때까지 쥔다.
pub struct PushRoom {
    _account: OwnedSemaphorePermit,
    _bytes: OwnedSemaphorePermit,
}

impl Guard {
    pub fn new(trusted: Option<TrustedProxies>) -> Self {
        Self {
            small: Arc::new(Semaphore::new(units(SMALL_POOL_BYTES) as usize)),
            // 큰 푸시는 가장 큰 본문 하나만큼이다.
            large: Arc::new(Semaphore::new(units(MAX_PUSH_BODY_BYTES) as usize)),
            accounts: Mutex::default(),
            connects: Arc::new(Semaphore::new(CONNECTS_AT_ONCE)),
            requests: Windows(Mutex::default()),
            addresses: Windows(Mutex::default()),
            trusted,
        }
    }

    /// 본문을 읽기 전에 자리를 얻는다. 크기를 알리지 않은 본문은 가장 큰 것으로 본다. 기다려도 나지 않으면 `None` 이다.
    pub async fn push_room(&self, account: &str, bytes: Option<usize>) -> Option<PushRoom> {
        let until = Instant::now() + PUSH_WAIT;
        let mine = {
            let mut accounts = lock(&self.accounts);
            // 쥐거나 기다리는 요청이 없는 계정은 지운다.
            accounts.retain(|_, s| Arc::strong_count(s) > 1);
            Arc::clone(
                accounts
                    .entry(account.to_owned())
                    .or_insert_with(|| Arc::new(Semaphore::new(PUSHES_PER_ACCOUNT))),
            )
        };
        let account = timeout_at(until, mine.acquire_owned()).await.ok()?.ok()?;
        let bytes = bytes.unwrap_or(MAX_PUSH_BODY_BYTES);
        let pool = if bytes <= SMALL_PUSH_BYTES {
            &self.small
        } else {
            &self.large
        };
        let bytes = Arc::clone(pool).acquire_many_owned(units(bytes));
        let bytes = timeout_at(until, bytes).await.ok()?.ok()?;
        Some(PushRoom {
            _account: account,
            _bytes: bytes,
        })
    }

    /// 연결 주소의 DB 조회 차례. 기다려도 오지 않으면 `None` 이다.
    pub async fn connect_turn(&self) -> Option<OwnedSemaphorePermit> {
        let turn = Arc::clone(&self.connects).acquire_owned();
        tokio::time::timeout(CONNECT_WAIT, turn).await.ok()?.ok()
    }

    /// 계정의 요청 하나. 넘으면 기다릴 시간이다.
    pub fn request(&self, account: &str, most: u64) -> Result<(), Duration> {
        self.requests.count(account.to_owned(), most)
    }

    /// 연결 시도 하나. 믿는 앞단이 정해져 있을 때만 센다 — 없으면 모든 사용자가 앞단의 주소 하나로 보인다.
    pub fn connect(&self, headers: &HeaderMap, peer: Option<IpAddr>) -> Result<(), Duration> {
        let (Some(trusted), Some(peer)) = (&self.trusted, peer) else {
            return Ok(());
        };
        let from = network(trusted.client(headers, peer));
        self.addresses.count(from, CONNECTS_PER_MINUTE)
    }
}

/// IPv6 은 한 사용자가 받는 묶음(/64)으로 센다.
fn network(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(_) => ip,
        IpAddr::V6(v6) => {
            let bits = u128::from(v6) & !u128::from(u64::MAX);
            IpAddr::V6(Ipv6Addr::from(bits))
        }
    }
}

/// `X-Forwarded-For` 를 믿을 앞단의 주소들(`TRUST_PROXY`). 꼴은 sillplate 와 같다: IP, 대역, `loopback`, `linklocal`,
/// `uniquelocal` 의 쉼표 목록. 모든 주소를 믿는 값은 받지 않는다 — 누구나 머리말로 주소를 속일 수 있다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedProxies(Vec<(IpAddr, u8)>);

impl std::str::FromStr for TrustedProxies {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let wrong = || {
            "use a comma-separated list of IP addresses and ranges such as 10.0.0.0/8, or \
             `loopback`, `linklocal`, `uniquelocal`; a range that covers every address is not allowed"
                .to_owned()
        };
        let mut ranges = Vec::new();
        for item in text.split(',').map(str::trim) {
            let named: &[&str] = match item {
                "loopback" => &["127.0.0.0/8", "::1/128"],
                "linklocal" => &["169.254.0.0/16", "fe80::/10"],
                "uniquelocal" => &["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7"],
                _ => &[item],
            };
            for range in named {
                ranges.push(parse_range(range).ok_or_else(wrong)?);
            }
        }
        Ok(Self(ranges))
    }
}

fn parse_range(text: &str) -> Option<(IpAddr, u8)> {
    let (ip, bits) = match text.split_once('/') {
        Some((ip, bits)) => (ip, Some(bits.parse::<u8>().ok()?)),
        None => (text, None),
    };
    let ip: IpAddr = ip.parse().ok()?;
    let most = if ip.is_ipv4() { 32 } else { 128 };
    let bits = bits.unwrap_or(most);
    (1..=most).contains(&bits).then_some((ip, bits))
}

fn within(ip: IpAddr, (network, bits): (IpAddr, u8)) -> bool {
    match (ip, network) {
        (IpAddr::V4(ip), IpAddr::V4(network)) => {
            (u32::from(ip) ^ u32::from(network)).leading_zeros() >= u32::from(bits)
        }
        (IpAddr::V6(ip), IpAddr::V6(network)) => {
            (u128::from(ip) ^ u128::from(network)).leading_zeros() >= u32::from(bits)
        }
        _ => false,
    }
}

impl TrustedProxies {
    fn trusts(&self, ip: IpAddr) -> bool {
        self.0.iter().any(|range| within(ip, *range))
    }

    /// 요청을 보낸 주소. 믿는 앞단이 붙였을 때만 `X-Forwarded-For` 를 오른쪽부터 읽고, 믿지 않는 첫 주소에서 멈춘다.
    /// 그 왼쪽은 보낸 쪽이 지어낼 수 있다.
    fn client(&self, headers: &HeaderMap, peer: IpAddr) -> IpAddr {
        let mut found = peer.to_canonical();
        let forwarded: Vec<&str> = headers
            .get_all("x-forwarded-for")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(','))
            .collect();
        for hop in forwarded.into_iter().rev() {
            if !self.trusts(found) {
                break;
            }
            let Ok(ip) = hop.trim().parse::<IpAddr>() else {
                break;
            };
            found = ip.to_canonical();
        }
        found
    }
}

#[cfg(test)]
mod tests;
