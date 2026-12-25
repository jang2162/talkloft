//! HTTP 전송: `talkloft-sync-server` 와 JSON 으로 주고받는다. 주소·인증·오류 본문은 docs/guides/design/sync.md
//! 「HTTP 와 인증」이 원본이다.
//!
//! 서버 주소가 `https` 가 아니어도 되는지(루프백·사설망만)는 연결 화면이 판단한다(D-71 「서버」). 이 전송은 받은
//! 주소로만 보낸다. 기기 토큰은 `Debug` 에 나오지 않는다.

use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use talkloft_sync_proto::{
    ConnectRequest, ConnectResponse, DeviceList, Empty, ErrorCode, ErrorResponse,
    LinkTokenResponse, PROTOCOL_VERSION, PullRequest, PullResponse, PushRequest, PushResponse,
    PutRecoveryKey, RecoveryKeyResponse, RevokeDevice, RotateKey, WrappedKey, limit, path,
};

use crate::transport::{AccountLimit, Transport, TransportError};

/// 요청 하나가 끝나기를 기다리는 시간. 동기화를 언제 돌릴지 정하는 타이머가 아니라, 닿지 않는 서버에 한 번의
/// 동기화가 매달리지 않게 하는 끊개다.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub struct HttpTransport {
    client: reqwest::Client,
    /// 끝의 `/` 를 뗀 서버 주소. 경로 접두어(리버스 프록시)를 가질 수 있다.
    base: String,
    device_token: Option<String>,
}

impl std::fmt::Debug for HttpTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpTransport")
            .field("base", &self.base)
            .field(
                "device_token",
                &self.device_token.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

impl HttpTransport {
    /// 연결 전(초대·연결 토큰으로 기기 토큰을 받을 때)의 전송.
    pub fn new(server_url: &str) -> Result<Self, TransportError> {
        // 리다이렉트는 따라가지 않는다. 따라가면 연결 코드·봉투·기기 토큰이 사용자가 설정하지 않은 주소로 간다
        // (규칙 11). 3xx 는 `post` 에서 `Server` 가 된다.
        let builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(REQUEST_TIMEOUT);
        let builder = if skips_proxy(server_url) {
            builder.no_proxy()
        } else {
            builder
        };
        let client = builder
            .build()
            .map_err(|e| TransportError::Unreachable(e.to_string()))?;
        Ok(Self {
            client,
            base: server_url.trim_end_matches('/').to_owned(),
            device_token: None,
        })
    }

    /// 연결한 기기의 전송. 푸시·풀과 기기 관리에 기기 토큰을 싣는다.
    pub fn with_device_token(mut self, device_token: impl Into<String>) -> Self {
        self.device_token = Some(device_token.into());
        self
    }

    pub fn server_url(&self) -> &str {
        &self.base
    }

    /// 초대 코드로 첫 기기를 붙인다(새 계정).
    pub async fn connect_invite(
        &self,
        code: &str,
        device_id: &str,
        device_name: &str,
    ) -> Result<ConnectResponse, TransportError> {
        self.connect(path::CONNECT_INVITE, code, device_id, device_name)
            .await
    }

    /// 다른 기기가 만든 연결 토큰으로 이 기기를 붙인다.
    pub async fn connect_link(
        &self,
        link_token: &str,
        device_id: &str,
        device_name: &str,
    ) -> Result<ConnectResponse, TransportError> {
        self.connect(path::CONNECT_LINK, link_token, device_id, device_name)
            .await
    }

    async fn connect(
        &self,
        path: &str,
        code: &str,
        device_id: &str,
        device_name: &str,
    ) -> Result<ConnectResponse, TransportError> {
        let response: ConnectResponse = self
            .post(
                path,
                &ConnectRequest {
                    protocol: PROTOCOL_VERSION,
                    code: code.to_owned(),
                    device_id: device_id.to_owned(),
                    device_name: device_name.to_owned(),
                },
            )
            .await?;
        check_protocol(response.protocol)?;
        Ok(response)
    }

    /// 관리자가 만든 복구 초대로 이 기기를 기존 계정에 붙인다(D-79 「복구」). 키는 받지 않는다 — 붙은 뒤
    /// [`recovery_key`](Transport::recovery_key) 로 복구본을 받아 복구 암호문구로 연다.
    pub async fn connect_recover(
        &self,
        code: &str,
        device_id: &str,
        device_name: &str,
    ) -> Result<ConnectResponse, TransportError> {
        self.connect(path::CONNECT_RECOVER, code, device_id, device_name)
            .await
    }

    /// 새 기기에 건넬 연결 토큰(10분, 한 번).
    pub async fn create_link_token(&self) -> Result<LinkTokenResponse, TransportError> {
        let response: LinkTokenResponse = self.post(path::LINK_TOKEN, &Empty::default()).await?;
        check_protocol(response.protocol)?;
        Ok(response)
    }

    pub async fn devices(&self) -> Result<DeviceList, TransportError> {
        let response: DeviceList = self.post(path::DEVICES, &Empty::default()).await?;
        check_protocol(response.protocol)?;
        Ok(response)
    }

    pub async fn revoke_device(&self, device_id: &str) -> Result<(), TransportError> {
        let response: Empty = self
            .post(
                path::REVOKE_DEVICE,
                &RevokeDevice {
                    protocol: PROTOCOL_VERSION,
                    device_id: device_id.to_owned(),
                },
            )
            .await?;
        check_protocol(response.protocol)
    }

    pub async fn put_recovery_key(&self, wrapped: &WrappedKey) -> Result<(), TransportError> {
        let response: Empty = self
            .post(
                path::RECOVERY_KEY,
                &PutRecoveryKey {
                    protocol: PROTOCOL_VERSION,
                    wrapped: wrapped.clone(),
                },
            )
            .await?;
        check_protocol(response.protocol)
    }

    async fn post<B: Serialize + ?Sized, R: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<R, TransportError> {
        let mut request = self.client.post(format!("{}{path}", self.base)).json(body);
        if let Some(token) = &self.device_token {
            request = request.bearer_auth(token);
        }
        let response = request
            .send()
            .await
            .map_err(|e| TransportError::Unreachable(without_url(e)))?;
        let status = response.status();
        let over = (response.headers().get(limit::HEADER))
            .and_then(|v| v.to_str().ok().map(str::to_owned));
        let bytes = response
            .bytes()
            .await
            .map_err(|e| TransportError::Unreachable(without_url(e)))?;
        if status.is_success() {
            return serde_json::from_slice(&bytes).map_err(|e| {
                TransportError::Server(format!(
                    "unexpected response body from the sync server: {e}"
                ))
            });
        }
        let Ok(error) = serde_json::from_slice::<ErrorResponse>(&bytes) else {
            // 서버 앞단(리버스 프록시)의 오류 쪽이거나 다른 서버다.
            return Err(TransportError::Server(format!("HTTP {status}")));
        };
        Err(match (error.error, over.as_deref()) {
            (ErrorCode::Unauthorized, _) => TransportError::Unauthorized,
            (ErrorCode::Protocol, _) => TransportError::ProtocolMismatch {
                server: error.protocol,
                client: PROTOCOL_VERSION,
            },
            (ErrorCode::InvalidCode, _) => TransportError::InvalidCode,
            (ErrorCode::StaleKey, _) => TransportError::StaleKey,
            (ErrorCode::KeyConflict, _) => TransportError::KeyConflict,
            (ErrorCode::NoRecoveryKey, _) => TransportError::NoRecoveryKey,
            (ErrorCode::LimitExceeded, Some(limit::STORAGE)) => {
                TransportError::LimitExceeded(AccountLimit::Storage)
            }
            (ErrorCode::LimitExceeded, Some(limit::DEVICES)) => {
                TransportError::LimitExceeded(AccountLimit::Devices)
            }
            // 머리말이 없는 429 는 계정의 한도가 아니라 바쁜 서버다.
            (ErrorCode::RateLimited, Some(limit::REQUESTS)) => TransportError::RateLimited,
            _ => TransportError::Server(format!("HTTP {status}: {}", error.message)),
        })
    }
}

impl Transport for HttpTransport {
    async fn push(&mut self, request: PushRequest) -> Result<PushResponse, TransportError> {
        self.post(path::PUSH, &request).await
    }

    async fn pull(&mut self, request: PullRequest) -> Result<PullResponse, TransportError> {
        self.post(path::PULL, &request).await
    }

    async fn rotate_key(&mut self, request: RotateKey) -> Result<(), TransportError> {
        let response: Empty = self.post(path::KEY_ROTATE, &request).await?;
        check_protocol(response.protocol)
    }

    async fn recovery_key(&mut self) -> Result<RecoveryKeyResponse, TransportError> {
        let response: RecoveryKeyResponse =
            self.post(path::RECOVERY_KEY_GET, &Empty::default()).await?;
        check_protocol(response.protocol)?;
        Ok(response)
    }
}

fn check_protocol(found: u32) -> Result<(), TransportError> {
    if found == PROTOCOL_VERSION {
        Ok(())
    } else {
        Err(TransportError::ProtocolMismatch {
            server: found,
            client: PROTOCOL_VERSION,
        })
    }
}

/// 프록시를 거치지 않을 서버 주소인가: 스킴이 `http` 이거나 호스트가 루프백(`localhost`, 루프백 IP)이다.
/// reqwest 는 평문(`http`) 요청에 `HTTP_PROXY`·`ALL_PROXY` 를, `https` 에 `HTTPS_PROXY`·`ALL_PROXY` 를 따르고
/// (`talkloft-engine` 이 `system-proxy` 를 켜는 데스크톱 앱·CLI 빌드에서는 macOS 웹 프록시도, 우회 목록 없이) 기본
/// 예외에 루프백이 없어, 그대로 두면 평문 요청의 연결 코드·기기 토큰을 프록시가 읽는다. `http` 는 연결 화면이 루프백·사설망에만 받으므로(D-71 「서버」) 늘 이 기기나 사설망으로
/// 가고, 사설망에는 프록시가 대개 닿지도 못한다. 원격 `https` 는 회사망처럼 프록시 없이 못 나가는 곳이 있어 따른다.
/// 읽을 수 없는 주소는 요청이 어차피 실패하므로 따르는 쪽에 둔다.
fn skips_proxy(server_url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(server_url.trim()) else {
        return false;
    };
    if url.scheme() == "http" {
        return true;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// reqwest 오류 문구에는 요청 주소가 들어간다. 주소 자체는 비밀이 아니지만 상태 줄·로그에 같은 주소가 되풀이되지
/// 않게 뗀다.
fn without_url(e: reqwest::Error) -> String {
    e.without_url().to_string()
}

/// 초대 링크(`<서버 주소>/invite/<초대 코드>`)를 서버 주소와 코드로 나눈다. 서버 주소에 경로 접두어가 있어도
/// 된다. 모양이 틀리면 `None`.
pub fn parse_invite_link(link: &str) -> Option<(String, String)> {
    split_link(link, path::INVITE_LINK_PREFIX)
}

/// 복구 초대 링크(`<서버 주소>/recover/<복구 초대 코드>`)를 서버 주소와 코드로 나눈다. 모양이 틀리면 `None`.
pub fn parse_recovery_link(link: &str) -> Option<(String, String)> {
    split_link(link, path::RECOVER_LINK_PREFIX)
}

fn split_link(link: &str, prefix: &str) -> Option<(String, String)> {
    let link = link.trim();
    let at = link.rfind(prefix)?;
    let (server, rest) = link.split_at(at);
    let code = &rest[prefix.len()..];
    let scheme_ok = server.starts_with("https://") || server.starts_with("http://");
    let code_ok = !code.is_empty()
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    (scheme_ok && code_ok && server.len() > "https://".len())
        .then(|| (server.to_owned(), code.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invite_link_splits_into_server_and_code() {
        assert_eq!(
            parse_invite_link(" https://sync.example.ts.net/invite/abc-_9 "),
            Some(("https://sync.example.ts.net".into(), "abc-_9".into()))
        );
        assert_eq!(
            parse_invite_link("https://example.com/talkloft/invite/xyz"),
            Some(("https://example.com/talkloft".into(), "xyz".into()))
        );
        assert_eq!(parse_invite_link("https://example.com/invite/"), None);
        assert_eq!(parse_invite_link("ftp://example.com/invite/abc"), None);
        assert_eq!(parse_invite_link("https://example.com/invite/a b"), None);
        assert_eq!(parse_invite_link("abc"), None);
    }

    #[test]
    fn recovery_link_splits_and_is_not_an_invite() {
        assert_eq!(
            parse_recovery_link("https://example.com/talkloft/recover/xyz"),
            Some(("https://example.com/talkloft".into(), "xyz".into()))
        );
        assert_eq!(parse_invite_link("https://example.com/recover/xyz"), None);
        assert_eq!(parse_recovery_link("https://example.com/invite/xyz"), None);
    }

    #[test]
    fn plain_http_and_loopback_skip_the_proxy() {
        let cases = [
            ("http://100.64.0.1:8787", true),
            ("http://10.0.0.2", true),
            ("http://localhost:1", true),
            ("https://127.0.0.1", true),
            ("https://[::1]:8443", true),
            ("https://LOCALHOST", true),
            ("https://sync.example.ts.net", false),
            ("https://100.64.0.1:8787", false),
            ("not a url", false),
        ];
        for (url, skips) in cases {
            assert_eq!(skips_proxy(url), skips, "{url}");
        }
    }

    #[test]
    fn debug_hides_the_device_token() {
        let t = HttpTransport::new("http://127.0.0.1:1")
            .unwrap()
            .with_device_token("secret-token-value");
        let shown = format!("{t:?}");
        assert!(!shown.contains("secret-token-value"), "{shown}");
        assert!(shown.contains("<redacted>"), "{shown}");
    }
}
