//! 환경 변수와 명령 옵션에서 서버 설정을 정한다(D-99 「운영 약속」). `serve`·`health`·`config check` 가 같은 함수를 써서
//! 상태 확인이 서버와 다른 주소를 보지 않는다.
//!
//! 순서는 명령 옵션, 새 이름, 옛 이름, 기본값이다. 빈 값은 없는 값이다 — compose 는 정하지 않은 값을 빈 값으로 넘긴다.

use std::net::{IpAddr, SocketAddr};

use talkloft_server::admin::check_public_url;
use talkloft_server::{AdminOptions, DEFAULT_LISTEN, Roles, TrustedProxies};

const PUBLIC_URL: &str = "PUBLIC_URL";
const OLD_PUBLIC_URL: &str = "TALKLOFT_PUBLIC_URL";
const LISTEN: &str = "TALKLOFT_LISTEN";
const MIGRATE_ON_START: &str = "MIGRATE_ON_START";
const MAX_SESSIONS: &str = "TALKLOFT_RELAY_MAX_SESSIONS";
const TRUST_PROXY: &str = "TRUST_PROXY";

/// 환경 변수를 읽는 자리. 시험이 바꿔 넣는다.
pub struct Env<'a>(&'a dyn Fn(&str) -> Option<String>);

/// 프로세스의 환경.
pub const PROCESS: Env<'static> =
    Env(&|name| std::env::var_os(name).map(|v| v.to_string_lossy().into_owned()));

impl Env<'_> {
    fn get(&self, name: &str) -> Option<String> {
        given((self.0)(name))
    }
}

fn given(value: Option<String>) -> Option<String> {
    let value = value?.trim().to_owned();
    (!value.is_empty()).then_some(value)
}

/// `serve` 의 옵션. 없는 것은 환경 변수에서 온다.
#[derive(Default)]
pub struct Flags {
    pub listen: Option<SocketAddr>,
    pub public_url: Option<String>,
    pub roles: Option<String>,
    pub admin_listen: Option<String>,
    pub admin_public_url: Option<String>,
}

pub struct Settings {
    pub listen: SocketAddr,
    pub public_url: Option<String>,
    pub roles: Roles,
    pub admin: Option<AdminOptions>,
    pub migrate_on_start: bool,
    pub max_sessions: usize,
    pub trust_proxy: Option<TrustedProxies>,
}

impl Settings {
    /// 틀린 것을 모두 모아 돌려준다. 하나 고치고 다시 띄워 다음 것을 보게 하지 않는다.
    pub fn resolve(flags: Flags, env: &Env<'_>) -> Result<Self, Vec<String>> {
        let mut problems = Vec::new();
        let listen = keep(listen(flags.listen, env), &mut problems);
        let roles = given(flags.roles)
            .or_else(|| env.get("TALKLOFT_ROLES"))
            .map_or(
                Ok(Roles {
                    sync: true,
                    relay: true,
                }),
                |v| v.parse(),
            )
            .map_err(|e: String| format!("TALKLOFT_ROLES: {e}"));
        let roles = keep(roles, &mut problems);
        let admin_url =
            given(flags.admin_public_url).or_else(|| env.get("TALKLOFT_ADMIN_PUBLIC_URL"));
        let admin = given(flags.admin_listen)
            .or_else(|| env.get("TALKLOFT_ADMIN_LISTEN"))
            .map(|listen| admin(&listen, admin_url))
            .transpose();
        let admin = keep(admin, &mut problems);
        let migrate_on_start = keep(migrate_on_start(env), &mut problems);
        let max_sessions = keep(max_sessions(env), &mut problems);
        let trust_proxy = env
            .get(TRUST_PROXY)
            .map(|v| v.parse().map_err(|e| format!("{TRUST_PROXY}: {e}")))
            .transpose();
        let trust_proxy = keep(trust_proxy, &mut problems);
        match (
            listen,
            roles,
            admin,
            migrate_on_start,
            max_sessions,
            trust_proxy,
        ) {
            (
                Some(listen),
                Some(roles),
                Some(admin),
                Some(migrate_on_start),
                Some(max_sessions),
                Some(trust_proxy),
            ) => Ok(Self {
                listen,
                public_url: public_url(flags.public_url, env),
                roles,
                admin,
                migrate_on_start,
                max_sessions,
                trust_proxy,
            }),
            _ => Err(problems),
        }
    }
}

fn keep<T>(result: Result<T, String>, problems: &mut Vec<String>) -> Option<T> {
    result.map_err(|e| problems.push(e)).ok()
}

/// 기기 주소의 듣기 주소. `HOST`·`PORT` 는 `TALKLOFT_LISTEN`(이미지가 스스로 넣는다)의 그 반쪽을 바꾼다.
pub fn listen(flag: Option<SocketAddr>, env: &Env<'_>) -> Result<SocketAddr, String> {
    if let Some(listen) = flag {
        return Ok(listen);
    }
    let base = env.get(LISTEN).unwrap_or_else(|| DEFAULT_LISTEN.to_owned());
    let mut listen: SocketAddr = base
        .parse()
        .map_err(|_| format!("{LISTEN}: use an IP address and a port, such as 0.0.0.0:8787"))?;
    if let Some(host) = env.get("HOST") {
        let ip: IpAddr = host
            .parse()
            .map_err(|_| "HOST: use the IP address to listen on, such as 0.0.0.0".to_owned())?;
        listen.set_ip(ip);
    }
    if let Some(port) = env.get("PORT") {
        listen.set_port(
            port.parse()
                .map_err(|_| "PORT: use a number from 0 to 65535".to_owned())?,
        );
    }
    Ok(listen)
}

/// 기기가 이 서버에 닿는 주소. 옵션을 빈 값으로 주면 환경 변수도 보지 않는다.
pub fn public_url(flag: Option<String>, env: &Env<'_>) -> Option<String> {
    match flag {
        Some(url) => given(Some(url)),
        None => env.get(PUBLIC_URL).or_else(|| env.get(OLD_PUBLIC_URL)),
    }
}

/// DB 를 열 때 판을 올리는가. 기본은 참이다 — 컨테이너 하나에 파일 DB 하나라 먼저 돌 단계가 따로 없다.
pub fn migrate_on_start(env: &Env<'_>) -> Result<bool, String> {
    match env.get(MIGRATE_ON_START).as_deref() {
        None | Some("true") => Ok(true),
        Some("false") => Ok(false),
        Some(_) => Err(format!("{MIGRATE_ON_START}: use `true` or `false`")),
    }
}

/// 릴레이가 동시에 여는 세션 수.
fn max_sessions(env: &Env<'_>) -> Result<usize, String> {
    let Some(value) = env.get(MAX_SESSIONS) else {
        return Ok(talkloft_relay::session::MAX_SESSIONS);
    };
    value
        .parse()
        .ok()
        .filter(|n| (1..=10_000).contains(n))
        .ok_or_else(|| format!("{MAX_SESSIONS}: use a number from 1 to 10000"))
}

/// 옛 이름을 쓰는 설정의 안내. 값은 싣지 않는다.
pub fn renamed(env: &Env<'_>) -> Option<&'static str> {
    let old = env.get(OLD_PUBLIC_URL)?;
    match env.get(PUBLIC_URL) {
        None => Some(
            "TALKLOFT_PUBLIC_URL is now called PUBLIC_URL; the old name works until the next major release",
        ),
        Some(new) if new != old => {
            Some("PUBLIC_URL and TALKLOFT_PUBLIC_URL are both set and differ; using PUBLIC_URL")
        }
        Some(_) => None,
    }
}

fn admin(listen: &str, public_url: Option<String>) -> Result<AdminOptions, String> {
    Ok(AdminOptions {
        listen: listen
            .parse()
            .map_err(|e| format!("TALKLOFT_ADMIN_LISTEN: {e}"))?,
        public_url: public_url
            .map(|url| check_public_url(&url))
            .transpose()
            .map_err(|e| format!("TALKLOFT_ADMIN_PUBLIC_URL: {e}"))?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with<T>(values: &[(&str, &str)], check: impl FnOnce(&Env<'_>) -> T) -> T {
        let get = |name: &str| {
            let found = values.iter().find(|(n, _)| *n == name);
            found.map(|(_, v)| (*v).to_owned())
        };
        check(&Env(&get))
    }

    #[test]
    fn host_and_port_replace_half_of_the_listen_address() {
        let image = ("TALKLOFT_LISTEN", "0.0.0.0:8787");
        for (values, expected) in [
            (vec![], "127.0.0.1:8787"),
            (vec![image], "0.0.0.0:8787"),
            (vec![image, ("HOST", ""), ("PORT", " ")], "0.0.0.0:8787"),
            (vec![image, ("PORT", "3000")], "0.0.0.0:3000"),
            (vec![image, ("HOST", "127.0.0.1")], "127.0.0.1:8787"),
            (vec![("HOST", "::"), ("PORT", "3000")], "[::]:3000"),
        ] {
            let found = with(&values, |env| listen(None, env)).unwrap();
            assert_eq!(found.to_string(), expected, "{values:?}");
        }
        let flag = "127.0.0.1:1".parse().unwrap();
        let found = with(&[("PORT", "3000")], |env| listen(Some(flag), env));
        assert_eq!(found, Ok(flag));
    }

    #[test]
    fn the_new_public_url_wins_and_the_old_name_is_announced() {
        let old = ("TALKLOFT_PUBLIC_URL", "https://old");
        let new = ("PUBLIC_URL", "https://new");
        for (values, url, note) in [
            (vec![], None, None),
            (vec![new], Some("https://new"), None),
            (vec![old], Some("https://old"), Some("is now called")),
            (
                vec![old, ("PUBLIC_URL", "")],
                Some("https://old"),
                Some("is now called"),
            ),
            (vec![old, new], Some("https://new"), Some("differ")),
            (
                vec![old, ("PUBLIC_URL", "https://old")],
                Some("https://old"),
                None,
            ),
        ] {
            with(&values, |env| {
                assert_eq!(public_url(None, env).as_deref(), url, "{values:?}");
                assert_eq!(public_url(Some(String::new()), env), None);
                let found = renamed(env);
                assert_eq!(found.is_some(), note.is_some(), "{values:?}: {found:?}");
                assert!(
                    found.unwrap_or("").contains(note.unwrap_or("")),
                    "{found:?}"
                );
            });
        }
    }

    #[test]
    fn every_wrong_value_is_reported_at_once() {
        let values = [
            ("HOST", "my-laptop"),
            ("TALKLOFT_ROLES", "both"),
            ("TALKLOFT_ADMIN_LISTEN", "8788"),
            ("MIGRATE_ON_START", "yes"),
            ("TALKLOFT_RELAY_MAX_SESSIONS", "none"),
            ("TRUST_PROXY", "everyone"),
        ];
        let problems = with(&values, |env| Settings::resolve(Flags::default(), env))
            .err()
            .unwrap();
        assert_eq!(problems.len(), 6, "{problems:?}");
        for (name, value) in values {
            assert!(problems.iter().any(|p| p.starts_with(name)), "{problems:?}");
            assert!(!problems.iter().any(|p| p.contains(value)), "{problems:?}");
        }
    }
}
