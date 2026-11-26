//! 연결 코드(QR 과 같은 내용의 글자, D-71 「계정과 기기 연결」)와 서버 주소 검사(D-71 「서버」).
//!
//! 연결 코드는 `talkloft-sync:1?server=<서버 주소>&token=<연결 토큰>&key=<키 판>.<동기화 키>` 다. `1` 은 이 형식의
//! 판이고, 값은 URL 쿼리 인코딩이며, 동기화 키는 base64url(채움 없음) 32바이트다. 카메라로 읽는 것은 호스트 몫이다.
//! 연결 코드에는 동기화 키가 들어 있어 로그·설정 DB 에 쓰지 않는다 — `Debug` 는 서버 주소만 낸다.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::Url;
use zeroize::Zeroizing;

use crate::key::{KEY_LEN, SyncKey};

/// 연결 코드의 앞부분(URI 스킴).
pub const LINK_CODE_SCHEME: &str = "talkloft-sync";

/// 연결 코드 형식의 판.
pub const LINK_CODE_VERSION: u32 = 1;

/// 새 기기를 붙일 때 건네는 것: 서버 주소, 일회용 연결 토큰(10분, 한 번), 동기화 키.
#[derive(Clone)]
pub struct LinkCode {
    pub server_url: String,
    pub link_token: String,
    pub key: SyncKey,
}

impl std::fmt::Debug for LinkCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkCode")
            .field("server_url", &self.server_url)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LinkCodeError {
    /// `talkloft-sync:` 로 시작하지 않거나 URI 가 아니다.
    #[error("not a talkloft sync link code")]
    NotALinkCode,
    /// 더 새 판 앱이 만든 연결 코드다.
    #[error("link code format {found} is newer than this app ({supported})")]
    NewerFormat { found: u32, supported: u32 },
    /// 칸이 빠졌거나 모양이 틀렸다. 값은 싣지 않는다.
    #[error("link code is missing or has a malformed `{0}`")]
    Malformed(&'static str),
}

impl LinkCode {
    /// 연결 코드 글자. QR 에 같은 글자를 싣는다. 동기화 키가 들어 있어 지워지는 버퍼로 준다.
    pub fn to_text(&self) -> Zeroizing<String> {
        let key = Zeroizing::new(URL_SAFE_NO_PAD.encode(self.key.expose_bytes()));
        let mut url = Url::parse(&format!("{LINK_CODE_SCHEME}:{LINK_CODE_VERSION}"))
            .expect("the scheme and version form a valid URI");
        url.query_pairs_mut()
            .append_pair("server", &self.server_url)
            .append_pair("token", &self.link_token)
            .append_pair("key", &format!("{}.{}", self.key.version(), key.as_str()));
        Zeroizing::new(url.to_string())
    }

    /// 붙여 넣은(또는 QR 로 읽은) 연결 코드. 앞뒤 공백은 뗀다.
    pub fn parse(text: &str) -> Result<Self, LinkCodeError> {
        let text = text.trim();
        let url = Url::parse(text).map_err(|_| LinkCodeError::NotALinkCode)?;
        if url.scheme() != LINK_CODE_SCHEME {
            return Err(LinkCodeError::NotALinkCode);
        }
        let version: u32 = url
            .path()
            .parse()
            .map_err(|_| LinkCodeError::Malformed("version"))?;
        if version > LINK_CODE_VERSION {
            return Err(LinkCodeError::NewerFormat {
                found: version,
                supported: LINK_CODE_VERSION,
            });
        }
        if version == 0 {
            return Err(LinkCodeError::Malformed("version"));
        }
        let mut server = None;
        let mut token = None;
        let mut key = None;
        for (name, value) in url.query_pairs() {
            match name.as_ref() {
                "server" => server = Some(value.into_owned()),
                "token" => token = Some(value.into_owned()),
                "key" => key = Some(Zeroizing::new(value.into_owned())),
                _ => {}
            }
        }
        let server_url = server
            .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
            .ok_or(LinkCodeError::Malformed("server"))?;
        let link_token = token
            .filter(|t| {
                !t.is_empty()
                    && t.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            })
            .ok_or(LinkCodeError::Malformed("token"))?;
        let key = key.ok_or(LinkCodeError::Malformed("key"))?;
        let (key_version, encoded) = key.split_once('.').ok_or(LinkCodeError::Malformed("key"))?;
        let key_version: u32 = key_version
            .parse()
            .ok()
            .filter(|v| *v >= 1)
            .ok_or(LinkCodeError::Malformed("key"))?;
        let bytes = Zeroizing::new(
            URL_SAFE_NO_PAD
                .decode(encoded)
                .map_err(|_| LinkCodeError::Malformed("key"))?,
        );
        let bytes: &[u8; KEY_LEN] = bytes
            .as_slice()
            .try_into()
            .map_err(|_| LinkCodeError::Malformed("key"))?;
        Ok(Self {
            server_url,
            link_token,
            key: SyncKey::from_bytes(key_version, bytes),
        })
    }
}

/// 서버 주소를 받아도 되는가(D-71 「서버」): `https` 는 받는다. `http` 는 루프백·사설망 주소(`10/8`, `172.16/12`,
/// `192.168/16`, Tailscale 의 `100.64/10`, IPv6 의 `fc00::/7`)와 `localhost` 일 때만 받는다. 이름(도메인)은
/// 이 자리에서 풀지 않으므로 `http` 로는 받지 않는다 — 사설망의 이름은 `https`(Tailscale 의 `*.ts.net` 인증서)나
/// 주소로 쓴다. 받으면 끝의 `/` 를 뗀 주소를 돌려준다.
pub fn check_server_url(url: &str) -> Result<String, ServerUrlError> {
    let trimmed = url.trim().trim_end_matches('/');
    let parsed = Url::parse(trimmed).map_err(|_| ServerUrlError::NotAUrl)?;
    if parsed.query().is_some() || parsed.fragment().is_some() || !parsed.username().is_empty() {
        return Err(ServerUrlError::NotAUrl);
    }
    let host = parsed.host_str().ok_or(ServerUrlError::NotAUrl)?;
    match parsed.scheme() {
        "https" => Ok(trimmed.to_owned()),
        "http" => {
            // IPv6 주소는 `[...]` 로 온다.
            let bare = host.trim_start_matches('[').trim_end_matches(']');
            let private = match bare.parse::<IpAddr>() {
                Ok(IpAddr::V4(ip)) => private_v4(ip),
                Ok(IpAddr::V6(ip)) => private_v6(ip),
                Err(_) => host.eq_ignore_ascii_case("localhost"),
            };
            if private {
                Ok(trimmed.to_owned())
            } else {
                Err(ServerUrlError::InsecureHttp)
            }
        }
        _ => Err(ServerUrlError::Scheme),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ServerUrlError {
    #[error("not a server address")]
    NotAUrl,
    #[error("server address must start with https:// or http://")]
    Scheme,
    /// `http` 인데 루프백·사설망 주소가 아니다. 공개망에서는 `https` 만 받는다.
    #[error("http:// is accepted only for loopback and private network addresses")]
    InsecureHttp,
}

fn private_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_loopback() || ip.is_private() || (a == 100 && (64..128).contains(&b))
}

fn private_v6(ip: Ipv6Addr) -> bool {
    ip.is_loopback()
        || (ip.segments()[0] & 0xfe00) == 0xfc00
        || ip
            .to_ipv4_mapped()
            .is_some_and(|v4| private_v4(v4) && !IpAddr::V4(v4).is_unspecified())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> SyncKey {
        SyncKey::from_bytes(1, &[7u8; KEY_LEN])
    }

    #[test]
    fn link_code_round_trips_and_hides_the_key_in_debug() {
        let code = LinkCode {
            server_url: "https://sync.example.ts.net/talkloft".into(),
            link_token: "tok-_9".into(),
            key: key(),
        };
        let text = code.to_text();
        assert!(text.starts_with("talkloft-sync:1?"), "{}", text.as_str());
        let back = LinkCode::parse(&format!("  {}\n", text.as_str())).unwrap();
        assert_eq!(back.server_url, code.server_url);
        assert_eq!(back.link_token, code.link_token);
        assert_eq!(back.key.version(), 1);
        assert_eq!(back.key.expose_bytes(), code.key.expose_bytes());
        let shown = format!("{back:?}");
        assert!(!shown.contains("tok-_9"), "{shown}");
        assert!(!shown.contains("BwcH"), "{shown}");
    }

    #[test]
    fn link_code_refuses_other_text_newer_formats_and_bad_fields() {
        assert_eq!(
            LinkCode::parse("https://example.com/invite/abc").unwrap_err(),
            LinkCodeError::NotALinkCode
        );
        assert_eq!(
            LinkCode::parse("talkloft-sync:2?server=https://a&token=t&key=1.AA").unwrap_err(),
            LinkCodeError::NewerFormat {
                found: 2,
                supported: 1
            }
        );
        let good_key = URL_SAFE_NO_PAD.encode([1u8; KEY_LEN]);
        for (text, field) in [
            (
                format!("talkloft-sync:1?token=t&key=1.{good_key}"),
                "server",
            ),
            (
                format!("talkloft-sync:1?server=ftp://a&token=t&key=1.{good_key}"),
                "server",
            ),
            (
                format!("talkloft-sync:1?server=https://a&token=a%20b&key=1.{good_key}"),
                "token",
            ),
            (
                "talkloft-sync:1?server=https://a&token=t&key=1.AAAA".to_owned(),
                "key",
            ),
            (
                format!("talkloft-sync:1?server=https://a&token=t&key=0.{good_key}"),
                "key",
            ),
            (
                format!("talkloft-sync:1?server=https://a&token=t&key={good_key}"),
                "key",
            ),
        ] {
            assert_eq!(
                LinkCode::parse(&text).unwrap_err(),
                LinkCodeError::Malformed(field),
                "{text}"
            );
        }
    }

    #[test]
    fn server_url_takes_https_and_private_http_only() {
        for ok in [
            "https://sync.example.com",
            "https://sync.example.com/talkloft/",
            "http://127.0.0.1:8787",
            "http://localhost:8787",
            "http://10.0.0.5",
            "http://172.20.1.1",
            "http://192.168.0.10:8787",
            "http://100.101.102.103:8787",
            "http://[::1]:8787",
            "http://[fd7a:115c:a1e0::1]:8787",
        ] {
            assert!(check_server_url(ok).is_ok(), "{ok}");
        }
        assert_eq!(
            check_server_url("https://sync.example.com/").unwrap(),
            "https://sync.example.com"
        );
        for (bad, error) in [
            ("http://sync.example.com", ServerUrlError::InsecureHttp),
            ("http://8.8.8.8", ServerUrlError::InsecureHttp),
            ("http://100.128.0.1", ServerUrlError::InsecureHttp),
            ("http://172.32.0.1", ServerUrlError::InsecureHttp),
            ("http://[2001:db8::1]", ServerUrlError::InsecureHttp),
            ("http://myhost.ts.net", ServerUrlError::InsecureHttp),
            ("ftp://10.0.0.1", ServerUrlError::Scheme),
            ("sync.example.com", ServerUrlError::NotAUrl),
            ("https://u:p@sync.example.com", ServerUrlError::NotAUrl),
        ] {
            assert_eq!(check_server_url(bad), Err(error), "{bad}");
        }
    }
}
