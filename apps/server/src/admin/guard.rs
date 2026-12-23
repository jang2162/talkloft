//! 콘솔의 요청 검사(D-91 「콘솔 접근」). 순서: `Host`(DNS 되묶기) → 바꾸는 요청의 `Origin`·JSON(CSRF) → 로그인.
//! `Host`·`Origin` 값은 로그에 남기지 않는다.

use std::net::IpAddr;

use axum::extract::{Request, State};
use axum::http::header::{self, HeaderName, HeaderValue};
use axum::http::uri::Authority;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use reqwest::Url;

use super::{AdminError, Shared, assets, login};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AdminUrlError {
    #[error("not a URL; write it like https://<host>")]
    NotUrl,
    #[error("only http and https addresses are accepted")]
    Scheme,
    #[error("the address must not carry a user name or password")]
    Credentials,
    #[error(
        "plain http is accepted only for loopback and Tailscale (100.64.0.0/10) addresses; use https \
         or an SSH tunnel to the loopback address"
    )]
    PlainHttp,
}

/// `TALKLOFT_ADMIN_PUBLIC_URL` 검사. 관리자 키와 API 키가 지나는 길이라 기기 주소보다 좁다 — 일반 사설망의 평문
/// `http` 는 받지 않는다.
pub fn check_public_url(text: &str) -> Result<Url, AdminUrlError> {
    let url = Url::parse(text).map_err(|_| AdminUrlError::NotUrl)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AdminUrlError::Scheme);
    }
    let Some(host) = url.host_str() else {
        return Err(AdminUrlError::NotUrl);
    };
    if !url.username().is_empty() || url.password().is_some() {
        return Err(AdminUrlError::Credentials);
    }
    if url.scheme() == "http" && !is_loopback(host) && !is_tailscale(host) {
        return Err(AdminUrlError::PlainHttp);
    }
    Ok(url)
}

fn ip(host: &str) -> Option<IpAddr> {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse()
        .ok()
}

fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || ip(host).is_some_and(|ip| ip.is_loopback())
}

fn is_tailscale(host: &str) -> bool {
    matches!(ip(host), Some(IpAddr::V4(v4)) if v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1]))
}

/// 머리말이 하나뿐일 때의 값. 둘 이상이면 어느 것을 믿을지 정할 수 없다.
fn single(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

/// 루프백이거나 공개 주소의 호스트인 `Host` 만.
fn known_host<'a>(headers: &'a HeaderMap, public: Option<&Url>) -> Option<&'a str> {
    let value = single(headers, header::HOST)?;
    if value.contains('@') {
        return None;
    }
    let authority: Authority = value.parse().ok()?;
    let host = authority.host();
    let public = public
        .and_then(Url::host_str)
        .is_some_and(|p| p.eq_ignore_ascii_case(host));
    (public || is_loopback(host)).then_some(value)
}

/// 공개 주소의 origin 이거나, 루프백 `Host` 로 온 같은 출처.
fn same_origin(headers: &HeaderMap, host: &str, public: Option<&Url>) -> bool {
    let Some(origin) = single(headers, header::ORIGIN) else {
        return false;
    };
    let public = public.is_some_and(|u| u.origin().ascii_serialization() == origin);
    let loopback = host
        .parse::<Authority>()
        .is_ok_and(|a| is_loopback(a.host()))
        && origin.eq_ignore_ascii_case(&format!("http://{host}"));
    public || loopback
}

fn is_json(headers: &HeaderMap) -> bool {
    single(headers, header::CONTENT_TYPE).is_some_and(|value| {
        let essence = value.split(';').next().unwrap_or_default();
        essence.trim().eq_ignore_ascii_case("application/json")
    })
}

pub(super) async fn check(State(console): State<Shared>, request: Request, next: Next) -> Response {
    let public = console
        .server
        .options
        .admin
        .as_ref()
        .and_then(|a| a.public_url.as_ref());
    let headers = request.headers();
    let Some(host) = known_host(headers, public) else {
        return AdminError::new(StatusCode::FORBIDDEN, "bad_host").into_response();
    };
    let method = request.method();
    let reads = method == Method::GET || method == Method::HEAD;
    if !reads {
        if !same_origin(headers, host, public) {
            return AdminError::new(StatusCode::FORBIDDEN, "bad_origin").into_response();
        }
        if !is_json(headers) {
            return AdminError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, "not_json").into_response();
        }
    }
    // 로그인 없이 되는 것. 여기 없는 것은 모두 막는다.
    let path = request.uri().path();
    // `/api/login` 의 `GET` 은 405 로 답한다.
    let open = path == "/api/login" || (reads && assets::is_screen_path(path));
    if !open {
        match login::logged_in(&console, request.headers()).await {
            Ok(true) => {}
            Ok(false) => {
                return AdminError::new(StatusCode::UNAUTHORIZED, "not_logged_in").into_response();
            }
            Err(e) => return e.into_response(),
        }
    }
    next.run(request).await
}

/// 해시는 iPhone 에서 창을 열 때 react-aria 가 넣는 `<style>` 하나의 것이다(뒤 화면이 끌리지 않게 하는 `overscroll-behavior`).
/// 그 글이 바뀌면 `apps/server/ui/src/csp.test.ts` 가 새 값을 알린다.
const CSP: &str = "default-src 'self'; \
    style-src 'self' 'sha256-gYiS/BvZvRcK27JIXTuwhZ3hs2+VJ1X+2gUlE+farlg='; \
    frame-ancestors 'none'; base-uri 'none'; form-action 'self'";

/// 모든 응답에 붙인다(거절한 것도).
pub(super) async fn headers(request: Request, next: Next) -> Response {
    let api = request.uri().path().starts_with("/api");
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    let fixed = [
        (header::CONTENT_SECURITY_POLICY, CSP),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
    ];
    for (name, value) in fixed {
        headers.insert(name, HeaderValue::from_static(value));
    }
    if api {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}
