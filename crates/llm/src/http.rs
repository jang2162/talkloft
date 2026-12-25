//! 두 제공자가 함께 쓰는 HTTP 호출과 오류 분류 (providers.md 「체인과 폴백」 오류 분류 표).
//!
//! `ProviderError` 의 `detail` 은 로그와 트레이스(`llm_attempts_json`)에 그대로 남는다. 그래서 여기서
//! 만드는 `detail` 은 고정된 짧은 분류 문자열과 HTTP 상태 코드뿐이다. 응답 본문, `reqwest`·`serde_json`
//! 의 오류 문구(URL·입력 일부가 들어간다)는 옮기지 않는다(D-24).

use std::time::{SystemTime, UNIX_EPOCH};

use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderName, HeaderValue, RETRY_AFTER};
use reqwest::{Client, RequestBuilder, Response, StatusCode, Url};
use secrecy::{ExposeSecret, SecretString};
use serde::de::DeserializeOwned;
use talkloft_core::{CancelToken, LimitHit, ProviderError, RelayLimit};
use talkloft_relay_proto::limit;

use crate::BuildError;

pub(crate) const EMPTY_RESPONSE: &str = "empty response";
pub(crate) const TRUNCATED: &str = "truncated";
pub(crate) const CONTENT_FILTERED: &str = "content filtered";
pub(crate) const REFUSED: &str = "refused";
/// 서버가 준 종료 사유 값은 detail 에 옮기지 않는다. 열거값이어야 하지만 서버가 아무 문자열이나 줄 수 있다.
pub(crate) const ABNORMAL_STOP: &str = "abnormal stop";
pub(crate) const MISSING_API_KEY: &str = "missing api key";
const INVALID_API_KEY: &str = "invalid api key";
const MALFORMED_RESPONSE: &str = "malformed response";
const RESPONSE_TOO_LARGE: &str = "response too large";

/// 성공 응답 본문을 이만큼까지만 읽는다. 정리 응답은 `max_output_tokens` 로 수 KB 안쪽이라 넉넉하다.
/// 상한이 없으면 고장 난(또는 악의적인) 서버가 체인 타임아웃까지 메모리를 끝없이 채울 수 있다.
pub(crate) const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const CONNECT_FAILED: &str = "connect failed";
const REQUEST_FAILED: &str = "request failed";

/// 리다이렉트는 따라가지 않는다. 따라가면 키와 받아쓴 내용이 사용자가 설정하지 않은 주소로 간다
/// (규칙 11). 3xx 는 [`classify_status`] 에서 `Unavailable` 이 된다.
///
/// `direct` 이면 프록시를 쓰지 않는다. LLM·STT 제공자는 [`provider_skips_proxy`] 일 때(루프백, 키가 릴레이 토큰이면 사설망
/// `http` 도), 릴레이는 [`relay_skips_proxy`] 일 때다. reqwest 는 기능 플래그와 상관없이 `HTTP_PROXY`·`ALL_PROXY`
/// 를 따르고 기본 `NO_PROXY` 에 localhost 예외가 없어, 로컬 서버로 가는 요청 본문(받아쓴 내용)이
/// 프록시로 나간다 — `text_leaves_device = false` 표시가 거짓이 된다. 그 밖의 LLM·STT 제공자 주소는 사용자가 둔
/// 프록시를 따른다(회사망에서는 프록시 없이 밖으로 못 나간다).
///
/// 클라이언트 타임아웃은 두지 않는다. 제공자별 타임아웃과 발화 예산은 `LlmChain` 이 이 future 를
/// 버리는 것으로 지킨다(providers.md 「체인과 폴백」). 여기서 따로 두면 두 값이 갈린다.
pub(crate) fn client(direct: bool) -> Result<Client, BuildError> {
    builder(direct).build().map_err(|_| BuildError::Client)
}

/// 원격 STT 의 클라이언트. [`client`] 와 같고 연결 시간 제한만 더한다(D-55). 꺼진 사설망 상대(Tailscale)에게 연결이
/// 응답 없이 걸려도 칸의 시간 제한 전체를 기다리지 않고 `Unavailable`(`connect failed`)로 다음 칸에 넘긴다.
pub(crate) fn client_with_connect_timeout(
    direct: bool,
    connect_timeout: std::time::Duration,
) -> Result<Client, BuildError> {
    builder(direct)
        .connect_timeout(connect_timeout)
        .build()
        .map_err(|_| BuildError::Client)
}

fn builder(direct: bool) -> reqwest::ClientBuilder {
    let builder = Client::builder().redirect(reqwest::redirect::Policy::none());
    if direct { builder.no_proxy() } else { builder }
}

/// `http(s)` 주소만 받고, 뒤에 붙일 경로가 마지막 조각을 갈아 끼우지 않도록 `/` 로 끝나게 한다.
pub(crate) fn base_url(text: &str) -> Result<Url, BuildError> {
    let mut url = Url::parse(text.trim()).map_err(|_| BuildError::InvalidBaseUrl)?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(BuildError::InvalidBaseUrl);
    }
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    Ok(url)
}

pub(crate) fn endpoint(base: &Url, path: &str) -> Result<Url, BuildError> {
    base.join(path).map_err(|_| BuildError::InvalidBaseUrl)
}

/// `localhost`·루프백 주소면 요청이 이 기기 밖으로 나가지 않는다. 같은 망의 다른 기기는 나가는 것으로 본다.
pub(crate) fn is_loopback(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// LLM·STT 제공자의 요청이 프록시를 쓰지 않는가. 루프백이면 쓰지 않는다. 키가 릴레이 토큰(`relay_token`, host 가 키 참조의
/// 이름으로 판정한다)이면 스킴이 `http` 이고 호스트가 루프백·사설망 IP 일 때도 쓰지 않는다(D-97) — 평문 요청의 토큰과
/// 오디오·받아쓴 내용을 프록시가 읽지 않게 한다. 제공자 주소는 릴레이 주소와 달리 `http` 를 사설망으로 막지 않으므로
/// (D-96 처럼 `http` 전부가 아니라) 호스트를 릴레이 주소 검사(config `relay_url_problem`)로 다시 본다.
pub(crate) fn provider_skips_proxy(base: &Url, relay_token: bool) -> bool {
    is_loopback(base)
        || (relay_token
            && base.scheme() == "http"
            && talkloft_config::pipeline::relay_url_problem(base.as_str()).is_none())
}

/// 릴레이 요청이 프록시를 쓰지 않는가(D-96): 스킴이 `http` 이거나 호스트가 루프백이면 쓰지 않는다. 릴레이 주소의 `http`
/// 는 루프백·사설망 주소만 받으므로(config `relay_url_problem`), 평문 요청은 모두 같은 망 안으로 간다. 평문을
/// 프록시에 넘기면 토큰과 오디오·받아쓴 내용을 프록시가 읽는다. 읽을 수 없는 주소는 `false` 다(요청도 만들지 못한다).
pub(crate) fn relay_skips_proxy(base_url: &str) -> bool {
    let Ok(url) = Url::parse(base_url.trim()) else {
        return false;
    };
    url.scheme() == "http" || is_loopback(&url)
}

/// 키를 헤더 값으로. 로그용 출력에서 가려지도록 민감 표시를 붙인다.
pub(crate) fn secret_header(
    prefix: &str,
    key: &SecretString,
) -> Result<HeaderValue, ProviderError> {
    let mut value = HeaderValue::from_str(&format!("{prefix}{}", key.expose_secret()))
        .map_err(|_| ProviderError::auth(INVALID_API_KEY))?;
    value.set_sensitive(true);
    Ok(value)
}

/// 키를 싣는 헤더의 꼴(D-73). 어느 꼴이든 값에 민감 표시를 붙인다([`secret_header`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyHeader {
    /// `Authorization: Bearer <키>`(OpenAI 형식).
    Bearer,
    /// `Authorization: Token <키>`(Deepgram).
    Token,
    /// `<이름>: <키>`(ElevenLabs `xi-api-key`). 이름은 소문자 상수다.
    Named(&'static str),
}

/// 키를 `header` 꼴로 요청에 싣는다. 헤더로 보낼 수 없는 키면 `Auth`(`invalid api key`)다.
pub(crate) fn with_key(
    request: RequestBuilder,
    header: KeyHeader,
    key: &SecretString,
) -> Result<RequestBuilder, ProviderError> {
    Ok(match header {
        KeyHeader::Bearer => request.header(AUTHORIZATION, secret_header("Bearer ", key)?),
        KeyHeader::Token => request.header(AUTHORIZATION, secret_header("Token ", key)?),
        KeyHeader::Named(name) => {
            request.header(HeaderName::from_static(name), secret_header("", key)?)
        }
    })
}

/// 본문을 바이트 그대로 보내는 요청(Deepgram: 본문 = WAV, D-73).
pub(crate) fn with_bytes_body(
    request: RequestBuilder,
    body: Vec<u8>,
    content_type: &'static str,
) -> RequestBuilder {
    request
        .header(CONTENT_TYPE, HeaderValue::from_static(content_type))
        .body(body)
}

/// 요청 한 건이 실패한 까닭. 상태 코드를 그대로 들고 있어 연결 확인(D-55)이 결과를 나눌 수 있다. 체인에 넘길 때는
/// [`CallError::into_provider_error`] 로 오류 분류 표대로 바꾼다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CallError {
    Status(StatusCode),
    /// 릴레이가 계정의 한도로 거절했다(402 와 한도 머리말).
    Limit(LimitHit),
    Connect,
    Request,
    Timeout,
    TooLarge,
    Malformed,
    Cancelled,
}

impl CallError {
    pub(crate) fn into_provider_error(self) -> ProviderError {
        match self {
            Self::Status(status) => classify_status(status),
            Self::Limit(hit) => ProviderError::LimitExceeded(hit),
            Self::Connect => ProviderError::unavailable(CONNECT_FAILED),
            Self::Request => ProviderError::unavailable(REQUEST_FAILED),
            Self::Timeout => ProviderError::Timeout,
            Self::TooLarge => ProviderError::invalid_output(RESPONSE_TOO_LARGE),
            Self::Malformed => ProviderError::invalid_output(MALFORMED_RESPONSE),
            Self::Cancelled => ProviderError::Cancelled,
        }
    }
}

/// 정리 요청의 실패. `unrecognized` 는 200 이지만 LLM 의 답이 아니었다는 표시다 — 발화 처리는 `error` 만 보고, 연결
/// 확인([`crate::check_llm`])만 이 둘을 가른다.
pub(crate) struct Failure {
    pub(crate) error: ProviderError,
    pub(crate) unrecognized: bool,
}

impl From<ProviderError> for Failure {
    fn from(error: ProviderError) -> Self {
        Self {
            error,
            unrecognized: false,
        }
    }
}

/// 정리 요청의 [`send_json`]. 읽지 못한 본문(JSON 이 아니거나 너무 큼)은 LLM 의 답이 아니다.
pub(crate) async fn send_answer<T: DeserializeOwned>(
    request: RequestBuilder,
    cancel: &CancelToken,
) -> Result<T, Failure> {
    send_json_detailed(request, cancel)
        .await
        .map_err(|error| Failure {
            unrecognized: matches!(error, CallError::Malformed | CallError::TooLarge),
            error: error.into_provider_error(),
        })
}

/// 요청을 보내고 성공 응답 본문을 `T` 로 읽는다. `cancel` 이 오면 요청 future 를 버려 연결을 끊고
/// 곧바로 `Cancelled` 를 낸다.
pub(crate) async fn send_json<T: DeserializeOwned>(
    request: RequestBuilder,
    cancel: &CancelToken,
) -> Result<T, ProviderError> {
    send_json_detailed(request, cancel)
        .await
        .map_err(CallError::into_provider_error)
}

/// [`send_json`] 과 같고 실패를 [`CallError`] 로 낸다.
pub(crate) async fn send_json_detailed<T: DeserializeOwned>(
    request: RequestBuilder,
    cancel: &CancelToken,
) -> Result<T, CallError> {
    if cancel.is_cancelled() {
        return Err(CallError::Cancelled);
    }
    let call = async {
        let response = request.send().await.map_err(classify_transport)?;
        let status = response.status();
        if !status.is_success() {
            // 오류 본문은 읽지 않는다. 요청 내용이나 키를 되돌려 주는 서버가 있다.
            return Err(limit_hit(&response).map_or(CallError::Status(status), CallError::Limit));
        }
        let body = read_capped(response, MAX_RESPONSE_BYTES).await?;
        serde_json::from_slice(&body).map_err(|_| CallError::Malformed)
    };
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err(CallError::Cancelled),
        result = call => result,
    }
}

/// 릴레이 계정의 한도로 거절한 응답이면 그 한도. 머리말이 없거나 모르는 값이면 `None` 이라 다른 402 와 같다 — 402 를 쓰는
/// 다른 서비스와, 이 앱이 모르는 한도를 새로 둔 서버가 그렇다.
pub(crate) fn limit_hit(response: &Response) -> Option<LimitHit> {
    if response.status() != StatusCode::PAYMENT_REQUIRED {
        return None;
    }
    let limit = match response.headers().get(limit::HEADER)?.to_str().ok()? {
        limit::AUDIO => RelayLimit::Audio,
        limit::TOKENS => RelayLimit::Tokens,
        _ => return None,
    };
    let wait = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok()?.parse::<u32>().ok());
    Some(LimitHit {
        limit,
        resets_at_ms: wait.and_then(resets_at_ms),
    })
}

/// `Retry-After` 초 뒤. 서버가 초 단위로 버림하고 오는 데도 시간이 걸리므로 분에 맞춘다. 그대로 두면 1일 0시가 앞 날로 보인다.
fn resets_at_ms(wait: u32) -> Option<i64> {
    const MINUTE: i64 = 60_000;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    let at = i64::try_from(now.as_millis()).ok()? + i64::from(wait) * 1000;
    Some((at + MINUTE / 2) / MINUTE * MINUTE)
}

/// 본문을 조각으로 읽다가 `limit` 을 넘으면 그 자리에서 멈춘다(`Content-Length` 를 믿지 않는다).
pub(crate) async fn read_capped(
    mut response: Response,
    limit: usize,
) -> Result<Vec<u8>, CallError> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(classify_transport)? {
        if body.len() + chunk.len() > limit {
            return Err(CallError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn classify_status(status: StatusCode) -> ProviderError {
    let detail = format!("http {}", status.as_u16());
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => ProviderError::auth(detail),
        // 429·5xx 는 설계 표 그대로다. 표에 없는 4xx(400 잘못된 매개변수, 404 없는 모델 등)와 3xx 도
        // 「이 제공자로는 이번 발화를 처리할 수 없다」라 같은 분류로 다음 제공자에 넘긴다. `Auth` 로 두면
        // 키 문제가 아닌데 사용자 알림이 뜨고, `InvalidOutput` 은 출력 검사 실패와 섞인다.
        _ => ProviderError::unavailable(detail),
    }
}

/// 연결 단계의 실패(거부, 연결 시간 제한)를 시간 초과보다 먼저 본다. 연결 시간 제한은 reqwest 가 `is_timeout` 과
/// `is_connect` 를 함께 켜는데, 설계는 그것을 `Unavailable`(`connect failed`)로 둔다(D-55) — 서버에 닿지 못한
/// 것이지 처리가 늦은 것이 아니다. 클라이언트 타임아웃을 두지 않는 LLM 쪽은 이 순서와 상관없다.
pub(crate) fn classify_transport(error: reqwest::Error) -> CallError {
    if error.is_connect() {
        CallError::Connect
    } else if error.is_timeout() {
        CallError::Timeout
    } else {
        CallError::Request
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 릴레이는 평문(`http`)이면 호스트와 상관없이, `https` 면 루프백일 때만 프록시를 쓰지 않는다(D-96).
    #[test]
    fn relay_requests_skip_proxies_for_plain_http_and_loopback() {
        for (url, skips) in [
            ("http://100.64.0.1:8787", true),
            ("http://10.0.0.2", true),
            ("http://192.168.1.5", true),
            ("http://[fd00::1]", true),
            ("http://localhost:1", true),
            ("https://127.0.0.1", true),
            ("https://LOCALHOST:8443/relay", true),
            ("https://[::1]:8443", true),
            ("https://relay.example.ts.net", false),
            ("https://100.64.0.1", false),
            ("not a url", false),
            ("", false),
        ] {
            assert_eq!(relay_skips_proxy(url), skips, "{url}");
        }
    }

    #[test]
    fn key_header_is_marked_sensitive() {
        let value = secret_header("Bearer ", &SecretString::from("sk-test")).unwrap();
        assert!(value.is_sensitive());
        // 민감 표시가 붙은 헤더 값은 `Debug` 로 찍어도 내용이 나오지 않는다(reqwest 요청 로그 경로).
        assert_eq!(format!("{value:?}"), "Sensitive");
    }

    /// 세 꼴 모두 헤더 이름·값이 맞고 값에 민감 표시가 붙는다. 요청을 실제로 보내지 않고 만든 요청의 헤더를 본다.
    #[test]
    fn every_key_header_form_is_sensitive() {
        let key = SecretString::from("sk-test");
        let client = Client::new();
        for (form, name, value) in [
            (KeyHeader::Bearer, "authorization", "Bearer sk-test"),
            (KeyHeader::Token, "authorization", "Token sk-test"),
            (KeyHeader::Named("xi-api-key"), "xi-api-key", "sk-test"),
        ] {
            let request = with_key(client.post("http://127.0.0.1:1/"), form, &key)
                .unwrap()
                .build()
                .unwrap();
            let header = request.headers().get(name).expect(name);
            assert_eq!(header, value, "{form:?}");
            assert!(header.is_sensitive(), "{form:?}");
            assert_eq!(format!("{header:?}"), "Sensitive", "{form:?}");
        }
        // 헤더로 보낼 수 없는 키(줄바꿈)는 보내지 않고 `Auth` 다. 키는 오류에 싣지 않는다.
        let bad = SecretString::from("sk-\nCANARY");
        let error =
            with_key(client.post("http://127.0.0.1:1/"), KeyHeader::Token, &bad).unwrap_err();
        assert_eq!(error, ProviderError::auth(INVALID_API_KEY));
    }

    #[test]
    fn a_bytes_body_is_sent_as_is_with_its_content_type() {
        let request = with_bytes_body(
            Client::new().post("http://127.0.0.1:1/"),
            vec![1, 2, 3],
            "audio/wav",
        )
        .build()
        .unwrap();
        assert_eq!(request.headers().get("content-type").unwrap(), "audio/wav");
        assert_eq!(
            request.body().and_then(|b| b.as_bytes()),
            Some(&[1u8, 2, 3][..])
        );
    }

    /// 이름 풀이를 끝내지 않는 resolver. reqwest 의 `connect_timeout` 은 이름 풀이를 포함한 연결 단계 전체를 감싸므로
    /// (`connect.rs` 의 `with_timeout`), 이것으로 「연결이 응답 없이 걸림」을 네트워크 없이 결정적으로 만든다.
    struct NeverResolves;

    impl reqwest::dns::Resolve for NeverResolves {
        fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
            Box::pin(std::future::pending())
        }
    }

    /// 연결 시간 제한은 reqwest 가 `is_connect` 와 `is_timeout` 을 함께 켜고, 설계는 그것을 `Connect`
    /// (`Unavailable`, `connect failed`)로 둔다(D-55). `classify_transport` 의 두 분기를 뒤집으면 `Timeout` 이 되어 실패한다.
    #[tokio::test]
    async fn connect_timeout_is_classified_as_connect_not_timeout() {
        // 프록시를 쓰지 않는다. 환경·시스템 프록시가 있으면 reqwest 는 이름 풀이 대신 프록시에 연결해 이 시험이 프록시의
        // 상태를 재게 된다(`HTTP_PROXY=http://127.0.0.1:9` 면 연결 거부로 `is_timeout` 이 거짓이다).
        let client = builder(false)
            .no_proxy()
            .connect_timeout(std::time::Duration::from_millis(50))
            .dns_resolver(NeverResolves)
            .build()
            .unwrap();
        // 바깥 시간 제한은 시험이 걸려 멈추지 않게 하는 안전판이다. 연결 시간 제한(50ms)이 먼저 끝나야 한다.
        let error = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            client.get("http://never-resolves.invalid/").send(),
        )
        .await
        .expect("connect_timeout did not fire")
        .unwrap_err();
        assert!(error.is_connect() && error.is_timeout(), "{error:?}");
        assert_eq!(classify_transport(error), CallError::Connect);
    }
}
