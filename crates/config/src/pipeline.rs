//! 통합 처리(D-74): 기기 설정 `pipeline.*` 과 프로필 `pipeline.mode`. 규칙 원본은 docs/guides/design/config.md 「config.yaml」
//! 의 통합 처리 줄과 docs/guides/design/relay.md 「기기 쪽 설정」.
//!
//! 기기 설정 몫이라 동기화하지 않는다. 프로필의 `pipeline.mode` 만 프로필과 함께 간다 — 릴레이가 없는 기기에 `integrated`
//! 프로필이 오면 그 기기는 단계별로 처리한다([`PipelineConfig::integrated_relay`]). 앱이 사용자 모르게 값을 바꾸지 않으므로
//! 그 경우에도 프로필 값은 그대로 둔다.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::profiles::Profile;
use crate::secret::SecretRef;

/// 세션 열기·조각 요청의 시간 제한 기본값(밀리초, D-74 「와이어 프로토콜」).
pub const DEFAULT_RELAY_TIMEOUT_MS: u32 = 10_000;
/// `finish` 의 시간 제한 기본값(밀리초). 남은 조각 전사 + 정리(발화 예산) + 준비 운전 기다림을 자르는 값이다.
pub const DEFAULT_RELAY_FINISH_TIMEOUT_MS: u32 = 30_000;
/// `timeout_ms` 의 상한(밀리초). 이 기기 모델 STT 한 조각의 기본 시간 제한(60초, config.md 「config.yaml」 규칙)과 같다 —
/// 세션 열기와 조각 요청은 전사를 기다리지 않으므로 이보다 오래 기다릴 까닭이 없다. 판단값이다.
pub const MAX_RELAY_TIMEOUT_MS: u32 = 60_000;
/// `finish_timeout_ms` 의 상한(밀리초). `finish` 는 남은 조각 전사 + 정리 + 준비 운전 기다림(D-60, 모델 올리기)이라
/// 기본 30초보다 길게 둘 수 있게 하되, 릴레이가 멈추면 그 뒤 단계별 폴백까지 사람이 기다리므로 2분에서 자른다. 판단값이다.
pub const MAX_RELAY_FINISH_TIMEOUT_MS: u32 = 120_000;
/// `opus_kbps` 가 받는 범위. Opus 가 받는 비트율이다(`talkloft-opus` 의 `Kbps::MIN`·`Kbps::MAX` 와 같다 — config 는 다른
/// talkloft 크레이트에 의존하지 않으므로 값을 옮겨 둔다).
pub const OPUS_KBPS_RANGE: std::ops::RangeInclusive<u32> = 6..=510;
/// 화면이 릴레이 토큰을 보안 저장소에 넣을 때 쓰는 이름의 앞머리(`keychain:relay-<id>`).
pub const RELAY_SECRET_PREFIX: &str = "relay-";

/// 기기 설정 `pipeline`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct PipelineConfig {
    /// 받아쓰기 처리 방식. 프로필 `pipeline.mode` 가 덮어쓴다.
    pub mode: PipelineMode,
    /// 통합 처리에 쓸 릴레이 ID(`pipeline.relays` 의 키). 기기 `mode` 가 `integrated` 면 필수.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub relays: BTreeMap<String, RelayConfig>,
}

/// 받아쓰기 처리 방식(D-74).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PipelineMode {
    /// 기기가 STT·사전 치환·LLM 을 차례로 부른다(지금 그대로).
    #[default]
    Steps,
    /// 릴레이가 그 발화를 한 번에 처리한다. 닿지 않거나 실패하면 그 발화를 단계별로 처음부터 한다.
    Integrated,
}

impl PipelineMode {
    pub const ALL: [Self; 2] = [Self::Steps, Self::Integrated];

    /// 설정에 쓰는 값.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Steps => "steps",
            Self::Integrated => "integrated",
        }
    }
}

/// `pipeline.relays.<id>`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct RelayConfig {
    /// 릴레이 주소(`http(s)`, 경로 접두어까지, `/v1` 은 붙이지 않는다). `http` 는 루프백·사설망 주소만([`relay_url_problem`]).
    pub base_url: String,
    /// 릴레이 토큰. `keychain:` 참조만 받는다(화면이 만드는 이름은 `keychain:relay-<id>`).
    pub token: SecretRef,
    /// 세션 열기·조각 요청의 시간 제한. 생략하면 [`DEFAULT_RELAY_TIMEOUT_MS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u32>,
    /// `finish` 의 시간 제한. 생략하면 [`DEFAULT_RELAY_FINISH_TIMEOUT_MS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_timeout_ms: Option<u32>,
    /// 조각 업로드의 Opus 비트율. 생략하면 `talkloft-opus` 의 기본값(D-74 작업 G 가 평가로 정한다).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opus_kbps: Option<u32>,
}

impl RelayConfig {
    pub fn timeout_ms(&self) -> u32 {
        self.timeout_ms.unwrap_or(DEFAULT_RELAY_TIMEOUT_MS)
    }

    pub fn finish_timeout_ms(&self) -> u32 {
        self.finish_timeout_ms
            .unwrap_or(DEFAULT_RELAY_FINISH_TIMEOUT_MS)
    }
}

/// 프로필 `pipeline`. 생략한 항목은 기기 설정 `pipeline` 의 값이다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct ProfilePipeline {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<PipelineMode>,
}

impl ProfilePipeline {
    pub fn is_empty(&self) -> bool {
        self.mode.is_none()
    }
}

impl PipelineConfig {
    /// 그 프로필(없으면 기기 값)이 고른 처리 방식. 프로필 `pipeline.mode` 가 기기 값을 덮어쓴다.
    pub fn mode_for(&self, profile: Option<&Profile>) -> PipelineMode {
        profile.and_then(|p| p.pipeline.mode).unwrap_or(self.mode)
    }

    /// 이 발화를 통합 처리로 보낼 릴레이. 방식이 `integrated` 이고 이 기기에 `pipeline.relay` 가 가리키는 릴레이가 있을
    /// 때만 있다. 없으면 단계별로 처리한다 — 동기화로 온 `integrated` 프로필이 릴레이 없는 기기에서 쓰일 때가 그렇다
    /// (보류하지 않는다, D-74 「기기 쪽 설정과 화면」).
    pub fn integrated_relay(&self, profile: Option<&Profile>) -> Option<(&str, &RelayConfig)> {
        if self.mode_for(profile) != PipelineMode::Integrated {
            return None;
        }
        let id = self.relay.as_deref()?;
        self.relays.get(id).map(|relay| (id, relay))
    }
}

/// 릴레이 ID 의 글자 수 상한.
pub const RELAY_ID_MAX_CHARS: usize = 32;

/// 릴레이 ID 의 문제(설정 검증과 연결 화면이 같이 쓴다): 영문 소문자·숫자·`-`·`_`, 1~[`RELAY_ID_MAX_CHARS`]자. ID 는 설정 키
/// 경로(점으로 나누는 `pipeline.relays.<id>`)와 보안 저장소 이름(`relay-<id>`)에 그대로 들어가 점·공백·대문자를 받지 않는다.
/// 검증은 이 문제를 **경고**로 낸다 — 이 규칙 전에 저장된(가져오기 등으로 들어온) ID 가 있는 설정 DB 를 읽지 못하게 만들지
/// 않는다. 새 ID 를 만드는 연결 화면은 이 함수로 거절한다.
pub fn relay_id_problem(id: &str) -> Option<&'static str> {
    let ok = (1..=RELAY_ID_MAX_CHARS).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    (!ok).then_some("릴레이 ID는 영문 소문자, 숫자, `-`, `_`로 1~32자까지 쓸 수 있습니다")
}

/// 릴레이 주소의 문제(설정 검증과 연결 화면이 같이 쓴다). `http(s)` 로 시작하고 호스트가 있어야 하며, userinfo
/// (`user:pw@`)는 받지 않는다. `http` 는 루프백·사설망 주소(`localhost`, `127.0.0.0/8`, `10.0.0.0/8`, `172.16.0.0/12`,
/// `192.168.0.0/16`, Tailscale `100.64.0.0/10`, `::1`, `fc00::/7`)만 받는다 — D-71 의 동기화 서버 주소와 같은 규칙이다.
/// 이름(`relay.home.ts.net` 등)은 그 이름이 가리키는 주소를 알 수 없으므로 `https` 여야 한다.
pub fn relay_url_problem(url: &str) -> Option<&'static str> {
    let (plain, rest) = if let Some(rest) = url.strip_prefix("https://") {
        (false, rest)
    } else if let Some(rest) = url.strip_prefix("http://") {
        (true, rest)
    } else {
        return Some("릴레이 주소는 `http://` 또는 `https://`로 시작합니다");
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Some(
            "릴레이 주소에 사용자 이름·암호(`user:pw@`)를 넣을 수 없습니다. 토큰은 `token`에 입력하세요",
        );
    }
    let host = host_of(authority);
    if host.is_empty() || host.chars().any(char::is_whitespace) {
        return Some("릴레이 주소에 호스트가 없습니다");
    }
    if plain && !is_loopback_or_private(host) {
        return Some(
            "`http` 릴레이 주소는 루프백·사설망(Tailscale `100.64.0.0/10` 포함) IP만 받습니다. 그 밖은 `https`를 사용하세요",
        );
    }
    None
}

/// `host[:port]` 또는 `[v6][:port]` 에서 호스트.
fn host_of(authority: &str) -> &str {
    if let Some(rest) = authority.strip_prefix('[') {
        return rest.split(']').next().unwrap_or("");
    }
    authority.split(':').next().unwrap_or("")
}

fn is_loopback_or_private(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => is_private_v4(ip),
        Ok(IpAddr::V6(ip)) => is_private_v6(ip),
        Err(_) => false,
    }
}

fn is_private_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    // `Ipv4Addr::is_private` 는 10/8·172.16/12·192.168/16 이다. Tailscale CGNAT(100.64.0.0/10)을 더한다.
    ip.is_loopback() || ip.is_private() || (a == 100 && (64..=127).contains(&b))
}

fn is_private_v6(ip: Ipv6Addr) -> bool {
    // 고유 로컬 주소 fc00::/7 (Tailscale 의 fd7a:115c:a1e0::/48 포함).
    ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_http_is_allowed_only_for_loopback_and_private_addresses() {
        for ok in [
            "https://relay.home.ts.net",
            "https://relay.example.com:8443/base",
            "http://localhost:8790",
            "http://127.0.0.1:8790",
            "http://10.0.0.5",
            "http://172.16.0.1",
            "http://172.31.255.255",
            "http://192.168.1.10:8790/relay",
            "http://100.64.0.10",
            "http://100.127.255.254",
            "http://[::1]:8790",
            "http://[fd7a:115c:a1e0::1]:8790",
        ] {
            assert_eq!(relay_url_problem(ok), None, "{ok}");
        }
        for bad in [
            "relay.home.ts.net",
            "ftp://10.0.0.5",
            "http://relay.home.ts.net",
            "http://8.8.8.8",
            "http://172.32.0.1",
            "http://100.128.0.1",
            "http://100.63.0.1",
            "http://[2001:db8::1]",
            "https://",
            "https://user:pw@relay.example.com",
        ] {
            assert!(relay_url_problem(bad).is_some(), "{bad}");
        }
    }
}
