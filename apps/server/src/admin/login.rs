//! 관리자 키 로그인(D-91 「콘솔 접근」). 로그인은 메모리에만 있어 서버가 다시 뜨면 끝난다. 키와 쿠키 값은 해시끼리
//! 견주고 로그에 남기지 않는다.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header::{self, HeaderMap};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use talkloft_sync_server::token;

use super::{AdminError, AdminJson, Console, Shared, audit, blocking};

/// 쿠키는 포트를 구분하지 않는다. 같은 호스트의 다른 서비스와 섞이지 않게 이 서버의 이름을 쓴다.
const COOKIE: &str = "talkloft_admin_session";
const IDLE_MS: i64 = 30 * 60 * 1000;
const LIFE_MS: i64 = 12 * 60 * 60 * 1000;

struct Session {
    created: i64,
    last_used: i64,
    /// 로그인한 때의 관리자 키 해시. 키를 다시 만들면(다른 프로세스라도) 다음 요청에서 어긋난다.
    key_hash: Vec<u8>,
}

impl Session {
    fn alive(&self, now: i64) -> bool {
        now - self.created < LIFE_MS && now - self.last_used < IDLE_MS
    }
}

/// 쿠키 값의 SHA-256 → 로그인.
#[derive(Default)]
pub(super) struct Sessions(Mutex<HashMap<Vec<u8>, Session>>);

impl Sessions {
    fn lock(&self) -> MutexGuard<'_, HashMap<Vec<u8>, Session>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// 이 서버 이름의 쿠키 값들. 같은 이름이 여럿 올 수 있다.
fn cookies(headers: &HeaderMap) -> impl Iterator<Item = &str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().strip_prefix(COOKIE)?.strip_prefix('='))
}

async fn admin_key_hash(console: &Shared) -> Result<Option<Vec<u8>>, AdminError> {
    let db = console.server.db.clone();
    blocking(move || db.admin_key_hash().map_err(AdminError::internal)).await
}

/// 살아 있는 로그인이면 마지막에 쓴 때를 고치고 참. 지났거나 키가 바뀐 것은 지운다.
pub(super) async fn logged_in(console: &Shared, headers: &HeaderMap) -> Result<bool, AdminError> {
    let ids: Vec<Vec<u8>> = cookies(headers).map(token::hash).collect();
    if ids.is_empty() {
        return Ok(false);
    }
    let current = admin_key_hash(console).await?;
    let now = (console.clock)();
    let mut sessions = console.sessions.lock();
    for id in ids {
        let Some(session) = sessions.get_mut(&id) else {
            continue;
        };
        if session.alive(now) && current.as_ref() == Some(&session.key_hash) {
            session.last_used = now;
            return Ok(true);
        }
        sessions.remove(&id);
    }
    Ok(false)
}

fn set_cookie(value: &str, extra: &str, secure: bool) -> [(header::HeaderName, String); 1] {
    let secure = if secure { "; Secure" } else { "" };
    [(
        header::SET_COOKIE,
        format!("{COOKIE}={value}; HttpOnly; SameSite=Strict; Path=/{extra}{secure}"),
    )]
}

/// 브라우저가 `https` 로 보고 있으면 `Secure` 를 붙인다. 서버는 HTTP 로만 듣고 TLS 는 앞단이라 `Origin` 으로 안다.
fn is_secure(headers: &HeaderMap) -> bool {
    headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|origin| origin.starts_with("https://"))
}

/// 로그인 여부는 검사([`super::guard`])가 이미 봤다.
pub(super) async fn session() -> StatusCode {
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Login {
    key: String,
}

pub(super) async fn login(
    State(console): State<Shared>,
    headers: HeaderMap,
    AdminJson(body): AdminJson<Login>,
) -> Result<Response, AdminError> {
    let current = admin_key_hash(&console).await?;
    let given = token::hash(body.key.trim());
    let Some(key_hash) = current.filter(|hash| *hash == given) else {
        audit("login", "-", false);
        return Err(AdminError::new(StatusCode::UNAUTHORIZED, "bad_key"));
    };
    let value = token::generate().map_err(AdminError::internal)?;
    open(&console, &value, key_hash);
    audit("login", "-", true);
    let cookie = set_cookie(&value, "", is_secure(&headers));
    Ok((StatusCode::NO_CONTENT, cookie).into_response())
}

fn open(console: &Console, value: &str, key_hash: Vec<u8>) {
    let now = (console.clock)();
    let mut sessions = console.sessions.lock();
    sessions.retain(|_, s| s.alive(now));
    sessions.insert(
        token::hash(value),
        Session {
            created: now,
            last_used: now,
            key_hash,
        },
    );
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Logout {}

pub(super) async fn logout(
    State(console): State<Shared>,
    headers: HeaderMap,
    AdminJson(Logout {}): AdminJson<Logout>,
) -> Response {
    let mut sessions = console.sessions.lock();
    for value in cookies(&headers) {
        sessions.remove(&token::hash(value));
    }
    drop(sessions);
    audit("logout", "-", true);
    let cookie = set_cookie("", "; Max-Age=0", is_secure(&headers));
    (StatusCode::NO_CONTENT, cookie).into_response()
}
