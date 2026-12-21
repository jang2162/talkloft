//! 릴레이 토큰을 받은 서버에 묶는 기록(D-93). 토큰 항목 `relay-<id>` 의 꼴은 그대로 두고, 따로 된 항목
//! `relay_origin.<id>` 에 받은 origin 과 토큰의 SHA-256 을 둔다. 기록은 참조의 **이름**으로 찾으므로 다른 릴레이 칸이나
//! 제공자가 같은 이름을 써도 걸린다. 기록·지문·주소는 로그와 오류에 싣지 않는다.

use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use talkloft_config::pipeline::RELAY_SECRET_PREFIX;

use super::{SecretError, SecretStore, StoreError};

/// 앱이 제 비밀을 두는 이름의 접두어(D-94). 저장소에 새 비밀을 더할 때는 이 가운데 하나를 쓰거나 여기에 더한다.
const RECORD_PREFIX: &str = "relay_origin.";
const RESERVED_PREFIXES: [&str; 2] = ["talkloft-sync-", RECORD_PREFIX];

/// `name` 이 `prefix` 로 시작하는가. 저장소가 이름의 대소문자를 가리지 않을 수 있어 가리지 않고 견준다(D-94 결정 5).
fn strip_prefix<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
    let head = name.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &name[prefix.len()..])
}

/// 앱이 쓰는 이름이라 키 참조로 풀지도, API 키로 넣고 지우지도 못한다(D-94).
pub(super) fn is_reserved(name: &str) -> bool {
    RESERVED_PREFIXES
        .iter()
        .any(|prefix| strip_prefix(name, prefix).is_some())
}

/// 릴레이 토큰의 이름(`relay-<id>`)인가.
pub(crate) fn is_token_name(name: &str) -> bool {
    strip_prefix(name, RELAY_SECRET_PREFIX).is_some()
}

/// 기록 꼴의 판. 다른 판은 「읽지 못함」이다.
const VERSION: u32 = 1;

/// `(스킴, 호스트, 포트)`.
pub(super) type Origin = (String, String, u16);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    v: u32,
    origin: Origin,
    token_sha256: String,
}

/// `relay-<id>` 의 기록 항목 이름. 릴레이 토큰 이름이 아니면 `None`.
fn entry(name: &str) -> Option<String> {
    strip_prefix(name, RELAY_SECRET_PREFIX).map(|id| format!("{RECORD_PREFIX}{id}"))
}

fn fingerprint(token: &SecretString) -> String {
    Sha256::digest(token.expose_secret().trim().as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// `token`(`name` 에서 읽은 것)을 보낼 수 있는 곳. `None` 이면 묶이지 않았다 — 릴레이 토큰이 아니거나, 기록이 없거나 지문이
/// 다른(앞 판이나 API 키 화면이 넣은) 옛 토큰이라 그대로 보낸다.
pub(super) fn bound_origin(
    store: &dyn SecretStore,
    name: &str,
    token: &SecretString,
) -> Result<Option<Origin>, SecretError> {
    let Some(entry) = entry(name) else {
        return Ok(None);
    };
    let unreadable = |source| SecretError::Store {
        name: name.to_owned(),
        source,
    };
    let Some(text) = store.get(&entry).map_err(unreadable)? else {
        return Ok(None);
    };
    let record = serde_json::from_str::<Record>(text.expose_secret())
        .ok()
        .filter(|record| record.v == VERSION)
        .ok_or_else(|| unreadable(StoreError::new("unreadable token origin record")))?;
    Ok((record.token_sha256 == fingerprint(token)).then_some(record.origin))
}

/// `token` 을 `destination` 의 것으로 적는다. 토큰을 넣기 **전에** 부른다 — 사이에 멈춰도 기록 없는 토큰이 생기지 않는다.
/// 읽지 못하는 주소면 적지 않고 실패한다.
pub(super) fn write(
    store: &dyn SecretStore,
    name: &str,
    token: &SecretString,
    destination: &str,
) -> Result<(), SecretError> {
    let Some(entry) = entry(name) else {
        return Ok(());
    };
    let failed = |source| SecretError::Store {
        name: name.to_owned(),
        source,
    };
    let origin = origin(destination).ok_or_else(|| failed(StoreError::new("no origin")))?;
    let record = Record {
        v: VERSION,
        origin,
        token_sha256: fingerprint(token),
    };
    let text = serde_json::to_string(&record).expect("a record of strings and numbers");
    store.set(&entry, &SecretString::from(text)).map_err(failed)
}

pub(super) fn delete(store: &dyn SecretStore, name: &str) -> Result<(), StoreError> {
    match entry(name) {
        Some(entry) => store.delete(&entry).map(drop),
        None => Ok(()),
    }
}

/// 두 주소의 origin(스킴·호스트·포트)이 같은가. 어느 한쪽이라도 읽지 못하면 다르다 — 토큰이 모르는 곳으로 가는 쪽이
/// 더 나쁘다.
pub fn same_origin(a: &str, b: &str) -> bool {
    origin(a).is_some_and(|a| origin(b) == Some(a))
}

/// `http(s)` 주소의 origin. 스킴·호스트의 대소문자, 호스트 끝의 점, 기본 포트를 정규화한다. 요청을 보내는 URL 파서와
/// 다르게 읽을 수 있는 글자(`\`, `%`, userinfo, 공백)가 있으면 `None` 이다.
pub(crate) fn origin(url: &str) -> Option<Origin> {
    let (scheme, rest) = url.trim().split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains(['@', '\\', '%']) || authority.contains(char::is_whitespace) {
        return None;
    }
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        match after {
            "" => (host, None),
            _ => (host, Some(after.strip_prefix(':')?)),
        }
    } else {
        match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    let port = match port {
        None | Some("") => default_port,
        Some(port) => port.parse().ok()?,
    };
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    (!host.is_empty()).then_some((scheme, host, port))
}
