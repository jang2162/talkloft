//! 콘솔의 요청 검사와 로그인(D-91 「콘솔 접근」). 검사는 라우터에 요청을 넣어 보고, 포트를 여는 일은 실행 파일로 본다.

mod support;

use std::io::BufRead;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request};
use serde_json::{Value, json};
use talkloft_server::{AdminOptions, Server, admin};
use talkloft_sync_server::Db;
use tower::ServiceExt;

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
const HOST: &str = "localhost:8788";
const ORIGIN: &str = "http://localhost:8788";
const PUBLIC: &str = "https://admin.example";
const CSP: &str = "default-src 'self'; style-src 'self' 'sha256-gYiS/BvZvRcK27JIXTuwhZ3hs2+VJ1X+2gUlE+farlg='; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";

struct Reply {
    status: u16,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_default()
    }

    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", |v| v.to_str().unwrap())
    }

    /// `이름=값` 만 뗀다.
    fn cookie(&self) -> String {
        let set = self.header("set-cookie");
        set.split(';').next().unwrap().to_owned()
    }
}

struct Console {
    router: Router,
    server: Arc<Server>,
    key: String,
    now: Arc<AtomicI64>,
    dir: tempfile::TempDir,
}

fn console_with(roles: &str, public_url: Option<&str>) -> Console {
    let dir = tempfile::tempdir().unwrap();
    let mut options = support::options(dir.path(), roles);
    options.admin = Some(AdminOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        public_url: public_url.map(|u| admin::check_public_url(u).unwrap()),
    });
    let server = Arc::new(Server::open(options).unwrap());
    let key = server.db.set_admin_key(1).unwrap();
    let now = Arc::new(AtomicI64::new(1_700_000_000_000));
    let clock = now.clone();
    let router = admin::router_with_clock(
        server.clone(),
        Arc::new(move || clock.load(Ordering::SeqCst)),
    );
    Console {
        router,
        server,
        key,
        now,
        dir,
    }
}

fn console() -> Console {
    console_with("sync,relay", Some(PUBLIC))
}

impl Console {
    async fn send(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: impl Into<Body>,
    ) -> Reply {
        let mut request = Request::builder().method(method).uri(path);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = self
            .router
            .clone()
            .oneshot(request.body(body.into()).unwrap())
            .await
            .unwrap();
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap()
            .to_vec();
        Reply {
            status,
            headers,
            body,
        }
    }

    async fn get(&self, path: &str, cookie: &str) -> Reply {
        self.send("GET", path, &[("host", HOST), ("cookie", cookie)], "")
            .await
    }

    async fn post(&self, path: &str, cookie: &str, body: Value) -> Reply {
        let headers = [
            ("host", HOST),
            ("origin", ORIGIN),
            ("content-type", "application/json"),
            ("cookie", cookie),
        ];
        self.send("POST", path, &headers, body.to_string()).await
    }

    async fn login(&self) -> String {
        let reply = self
            .post("/api/login", "", json!({ "key": self.key }))
            .await;
        assert_eq!(reply.status, 204);
        reply.cookie()
    }

    async fn session(&self, cookie: &str) -> u16 {
        self.get("/api/session", cookie).await.status
    }

    fn pass(&self, ms: i64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn every_api_path_needs_a_login() {
    let console = console();
    let forged = "talkloft_admin_session=nope";
    for cookie in ["", forged] {
        for path in [
            "/api/session",
            "/api/overview",
            "/api/unknown",
            "/api/login/",
            "/api",
            "/unknown",
            "/assets",
        ] {
            let reply = console.get(path, cookie).await;
            assert_eq!(reply.status, 401, "GET {path}");
            assert_eq!(reply.json()["error"], "not_logged_in", "GET {path}");
        }
        for path in [
            "/api/logout",
            "/api/overview",
            "/api/session",
            "/",
            "/index.html",
        ] {
            assert_eq!(
                console.post(path, cookie, json!({})).await.status,
                401,
                "POST {path}"
            );
        }
    }
    // 검사와 라우터가 갈려 보일 만한 꼴. 화면 파일이 아닌 것은 로그인 없이 열리지 않는다.
    for path in [
        "/api/overview/",
        "//api/overview",
        "/%61pi/overview",
        "/api%2Foverview",
        "/API/overview",
        "/api/overview;x",
        "/Assets/x",
        "/index.html/",
    ] {
        assert_eq!(console.get(path, "").await.status, 401, "GET {path}");
    }
    let reply = console.get("/assets/../api/overview", "").await;
    assert_eq!(reply.status, 401);
    assert!(reply.json().get("accounts").is_none());
    let read = [("host", HOST)];
    let reply = console.send("HEAD", "/api/overview", &read, "").await;
    assert_eq!(reply.status, 401);
    for method in ["OPTIONS", "TRACE", "PUT", "PROPFIND"] {
        let reply = console.send(method, "/api/overview", &read, "").await;
        assert_eq!(reply.status, 403, "{method}");
        let headers = [
            ("host", HOST),
            ("origin", ORIGIN),
            ("content-type", "application/json"),
        ];
        let reply = console.send(method, "/api/overview", &headers, "").await;
        assert_eq!(reply.status, 401, "{method}");
    }
    // 열어 둔 것은 로그인과 화면 파일뿐이다.
    assert_eq!(console.get("/api/login", "").await.status, 405);
    let page = console.get("/", "").await;
    assert_eq!(page.status, 200);
    assert!(page.header("content-type").starts_with("text/html"));
    // 목록에 없는 `/assets/` 경로는 로그인 없이 어느 처리기에도 가지 않는다.
    assert_eq!(console.get("/assets/none.js", "").await.status, 401);
    let cookie = console.login().await;
    assert_eq!(console.get("/assets/none.js", &cookie).await.status, 404);
    assert_eq!(console.get("/api/unknown", &cookie).await.status, 404);
}

#[tokio::test]
async fn login_takes_only_the_admin_key() {
    let console = console();
    for body in [json!({ "key": "nope" }), json!({ "key": "" })] {
        let reply = console.post("/api/login", "", body).await;
        assert_eq!(reply.status, 401);
        assert_eq!(reply.json(), json!({"error": "bad_key", "problems": []}));
        assert_eq!(reply.header("set-cookie"), "");
    }
    // 붙여 넣으며 딸려 온 공백은 뗀다.
    let spaced = format!(" {}\n", console.key);
    let reply = console
        .post("/api/login", "", json!({ "key": spaced }))
        .await;
    assert_eq!(reply.status, 204);
    let reply = console.post("/api/login", "", json!({ "k": 1 })).await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json()["error"], "bad_request");
    let big = "x".repeat(256 * 1024);
    let reply = console.post("/api/login", "", json!({ "key": big })).await;
    assert_eq!(reply.status, 413);
}

#[tokio::test]
async fn the_cookie_is_http_only_and_strict() {
    let console = console();
    let cookie_for = async |host: &str, origin: &str| {
        let headers = [
            ("host", host),
            ("origin", origin),
            ("content-type", "application/json"),
        ];
        let body = json!({ "key": console.key }).to_string();
        let reply = console.send("POST", "/api/login", &headers, body).await;
        assert_eq!(reply.status, 204);
        reply.header("set-cookie").to_owned()
    };
    let plain = cookie_for(HOST, ORIGIN).await;
    for part in ["HttpOnly", "SameSite=Strict", "Path=/"] {
        assert!(plain.split("; ").any(|p| p == part), "{plain}");
    }
    assert!(plain.starts_with("talkloft_admin_session="), "{plain}");
    assert!(!plain.contains("Secure"), "{plain}");
    assert!(!plain.contains(&console.key), "{plain}");
    let tls = cookie_for("admin.example", PUBLIC).await;
    assert!(tls.split("; ").any(|p| p == "Secure"), "{tls}");
}

#[tokio::test]
async fn logout_ends_only_that_login() {
    let console = console();
    let (first, second) = (console.login().await, console.login().await);
    assert_ne!(first, second);
    assert_eq!(console.session(&first).await, 204);
    let reply = console.post("/api/logout", &first, json!({})).await;
    assert_eq!(reply.status, 204);
    assert!(reply.header("set-cookie").contains("Max-Age=0"));
    assert_eq!(console.session(&first).await, 401);
    assert_eq!(console.session(&second).await, 204);
    // 다른 쿠키와 함께 와도 제 것을 찾는다.
    let mixed = format!("theme=dark; {second}; other=1");
    assert_eq!(console.session(&mixed).await, 204);
}

#[tokio::test]
async fn a_login_ends_after_30_idle_minutes_or_12_hours() {
    let console = console();
    let cookie = console.login().await;
    console.pass(30 * MINUTE - 1);
    assert_eq!(console.session(&cookie).await, 204);
    console.pass(30 * MINUTE - 1);
    assert_eq!(console.session(&cookie).await, 204);
    console.pass(30 * MINUTE);
    assert_eq!(console.session(&cookie).await, 401);

    let cookie = console.login().await;
    for _ in 0..24 {
        console.pass(29 * MINUTE);
        assert_eq!(console.session(&cookie).await, 204);
    }
    // 11시간 36분. 12시간 직전까지는 살아 있다.
    console.pass(12 * HOUR - 24 * 29 * MINUTE - 1);
    assert_eq!(console.session(&cookie).await, 204);
    console.pass(1);
    assert_eq!(console.session(&cookie).await, 401);
}

#[tokio::test]
async fn a_new_admin_key_ends_open_logins_at_once() {
    let console = console();
    let cookie = console.login().await;
    assert_eq!(console.session(&cookie).await, 204);
    let other = Db::open_in(console.dir.path()).unwrap();
    let new_key = other.set_admin_key(2).unwrap();
    assert_eq!(console.session(&cookie).await, 401);
    assert_eq!(console.get("/api/overview", &cookie).await.status, 401);
    let reply = console
        .post("/api/login", "", json!({ "key": console.key }))
        .await;
    assert_eq!(reply.status, 401);
    let reply = console
        .post("/api/login", "", json!({ "key": new_key }))
        .await;
    assert_eq!(reply.status, 204);
}

#[tokio::test]
async fn an_unknown_host_is_refused() {
    let console = console();
    let refused = [
        "evil.example",
        "localhost.evil.example",
        "evil@localhost",
        "127.0.0.1.evil.example",
        "192.168.0.10:8788",
        "100.64.0.7:8788",
        "localhost.",
        "admin.example.",
        "0.0.0.0",
        "127.1",
        "::1",
        "[::ffff:127.0.0.1]",
        "foo.localhost",
        "%6cocalhost",
        "",
    ];
    for host in refused {
        for path in ["/", "/api/session", "/api/login"] {
            let reply = console.send("GET", path, &[("host", host)], "").await;
            assert_eq!(reply.status, 403, "{host} {path}");
            assert_eq!(reply.json()["error"], "bad_host", "{host} {path}");
        }
    }
    let reply = console.send("GET", "/", &[], "").await;
    assert_eq!(reply.status, 403);
    let reply = console
        .send("GET", "/", &[("host", HOST), ("host", HOST)], "")
        .await;
    assert_eq!(reply.status, 403);
    for host in [
        "127.0.0.1:9000",
        "127.0.0.2",
        "localhost",
        "LOCALHOST:8788",
        "[::1]:8788",
        "admin.example",
        "Admin.Example:443",
    ] {
        let reply = console.send("GET", "/", &[("host", host)], "").await;
        assert_eq!(reply.status, 200, "{host}");
    }
}

#[tokio::test]
async fn changes_need_json_and_a_matching_origin() {
    let console = console();
    let body = json!({ "key": console.key }).to_string();
    let login = async |headers: &[(&str, &str)]| {
        console
            .send("POST", "/api/login", headers, body.clone())
            .await
    };
    let json_type = ("content-type", "application/json");
    let refused: [(&str, Option<&str>); 7] = [
        (HOST, None),
        (HOST, Some("https://evil.example")),
        (HOST, Some("null")),
        (HOST, Some("http://localhost:3000")),
        (HOST, Some("https://localhost:8788")),
        ("admin.example", Some("http://admin.example")),
        ("127.0.0.1:8788", Some("http://localhost:8788")),
    ];
    for (host, origin) in refused {
        let mut headers = vec![("host", host), json_type];
        headers.extend(origin.map(|o| ("origin", o)));
        let reply = login(&headers).await;
        assert_eq!(reply.status, 403, "{host} {origin:?}");
        assert_eq!(reply.json()["error"], "bad_origin", "{host} {origin:?}");
    }
    for (host, origin) in [
        ("localhost:9000", "http://localhost:9000"),
        ("[::1]:8788", "http://[::1]:8788"),
        // 앞단이 Host 를 바꿔도 공개 주소의 origin 이면 된다.
        ("127.0.0.1:8788", PUBLIC),
    ] {
        let reply = login(&[("host", host), ("origin", origin), json_type]).await;
        assert_eq!(reply.status, 204, "{host} {origin}");
    }
    for content_type in [Some("text/plain"), Some("application/jsonx"), None] {
        let mut headers = vec![("host", HOST), ("origin", ORIGIN)];
        headers.extend(content_type.map(|t| ("content-type", t)));
        let reply = login(&headers).await;
        assert_eq!(reply.status, 415, "{content_type:?}");
        assert_eq!(reply.json()["error"], "not_json");
    }
    let with_charset = ("content-type", "application/json; charset=utf-8");
    let reply = login(&[("host", HOST), ("origin", ORIGIN), with_charset]).await;
    assert_eq!(reply.status, 204);
    // 로그인한 뒤에도 POST 가 아닌 바꾸기는 같은 검사를 지난다.
    let cookie = console.login().await;
    for method in ["PUT", "DELETE", "PATCH"] {
        let headers = [("host", HOST), ("cookie", cookie.as_str()), json_type];
        let reply = console.send(method, "/api/logout", &headers, "{}").await;
        assert_eq!(reply.status, 403, "{method}");
    }
    assert_eq!(console.session(&cookie).await, 204);
}

#[test]
fn public_urls_are_https_loopback_or_tailscale() {
    for url in [
        "https://admin.example",
        "https://192.168.0.10:8788",
        "http://127.0.0.1:8788",
        "http://localhost:8788",
        "http://[::1]:8788",
        "http://100.64.0.7:8788",
        "http://100.127.255.254",
    ] {
        assert!(admin::check_public_url(url).is_ok(), "{url}");
    }
    for url in [
        "http://192.168.0.10:8788",
        "http://10.0.0.2",
        "http://100.63.0.1",
        "http://100.128.0.1",
        "http://admin.example",
        "ftp://x",
        "https://u:p@x",
        "https://u@x",
        "admin.example",
        "",
    ] {
        let error = admin::check_public_url(url).expect_err(url);
        let text = error.to_string();
        assert!(
            !url.is_empty() && !text.contains(url) || url.is_empty(),
            "{text}"
        );
    }
}

#[tokio::test]
async fn every_reply_carries_the_security_headers() {
    let console = console();
    let cookie = console.login().await;
    let replies = [
        (console.get("/", "").await, false),
        (console.get("/api/overview", &cookie).await, true),
        (console.get("/api/overview", "").await, true),
        (console.get("/api/unknown", &cookie).await, true),
        (console.get("/api/logout", &cookie).await, true),
        (
            console
                .send("GET", "/", &[("host", "evil.example")], "")
                .await,
            false,
        ),
    ];
    for (reply, api) in replies {
        assert_eq!(reply.header("content-security-policy"), CSP);
        assert_eq!(reply.header("x-content-type-options"), "nosniff");
        assert_eq!(reply.header("referrer-policy"), "no-referrer");
        if api {
            assert_eq!(reply.header("cache-control"), "no-store");
        }
    }
}

/// 화면이 빌드돼 있으면 첫 화면이 부르는 파일까지 본다. 없으면 안내 화면뿐이다.
#[tokio::test]
async fn screen_files_carry_the_security_headers() {
    let console = console();
    let page = console.get("/", "").await;
    let html = String::from_utf8_lossy(&page.body).into_owned();
    let mut paths: Vec<&str> = html
        .split(['"', '\''])
        .filter(|part| part.starts_with("/assets/") || *part == "/favicon.svg")
        .collect();
    if !html.contains("console UI was not built") {
        assert!(paths.iter().any(|p| p.ends_with(".js")), "{html}");
        assert!(paths.iter().any(|p| p.ends_with(".css")), "{html}");
    }
    paths.extend(["/", "/index.html"]);
    for path in paths {
        let reply = console.get(path, "").await;
        assert_eq!(reply.status, 200, "{path}");
        assert_eq!(reply.header("content-security-policy"), CSP, "{path}");
        assert_eq!(reply.header("x-content-type-options"), "nosniff", "{path}");
        assert_eq!(reply.header("referrer-policy"), "no-referrer", "{path}");
        // 해시가 든 자산만 오래 두고, 그것을 가리키는 화면은 늘 새로 받는다.
        let cache = if path.starts_with("/assets/") {
            "public, max-age=31536000, immutable"
        } else {
            "no-store"
        };
        assert_eq!(reply.header("cache-control"), cache, "{path}");
    }
}

#[tokio::test]
async fn the_overview_counts_accounts_devices_and_upstreams() {
    let console = console();
    let cookie = console.login().await;
    let db = &console.server.db;
    let account = db.create_account("a", true, 1).unwrap();
    db.create_account("b", true, 1).unwrap();
    db.create_relay_device(&account, "one", 1).unwrap();
    let (gone, _) = db.create_relay_device(&account, "two", 1).unwrap();
    db.revoke(&account, &gone, 2).unwrap();

    let overview = console.get("/api/overview", &cookie).await.json();
    assert_eq!(
        overview,
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "roles": {"sync": true, "relay": true},
            "public_url": null,
            "accounts": 2,
            "devices": 1,
            "relay": {"state": "empty", "problems": [], "configured": 0, "running": 0},
        })
    );

    let yaml = "llm:\n  - id: home\n    type: openai_compatible\n    base_url: http://127.0.0.1:9/v1\n    model: m\n";
    support::write_relay_yaml(console.dir.path(), yaml);
    let relay = console.get("/api/overview", &cookie).await.json()["relay"].clone();
    // 파일은 읽히지만 아직 다시 읽지 않았다.
    assert_eq!(
        relay,
        json!({"state": "ready", "problems": [], "configured": 1, "running": 0})
    );
    console.server.relay.as_ref().unwrap().reload();
    let keyed = format!("{yaml}    api_key: env:TALKLOFT_TEST_NOPE\n");
    support::write_relay_yaml(console.dir.path(), &keyed);
    let relay = console.get("/api/overview", &cookie).await.json()["relay"].clone();
    assert_eq!(relay["state"], "missing_keys");
    assert_eq!(
        (&relay["configured"], &relay["running"]),
        (&json!(1), &json!(1))
    );
    assert!(
        relay["problems"][0]
            .as_str()
            .unwrap()
            .starts_with("llm[0].api_key: ")
    );

    support::write_relay_yaml(console.dir.path(), "stt: [");
    let relay = console.get("/api/overview", &cookie).await.json()["relay"].clone();
    assert_eq!(relay["state"], "invalid");
    assert_eq!(relay["configured"], 0);
    assert!(!relay["problems"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn a_relay_that_is_off_says_so() {
    let console = console_with("sync", None);
    let cookie = console.login().await;
    let overview = console.get("/api/overview", &cookie).await.json();
    assert_eq!(overview["roles"], json!({"sync": true, "relay": false}));
    assert_eq!(
        overview["relay"],
        json!({"state": "off", "problems": [], "configured": 0, "running": 0})
    );
}

thread_local! {
    static LOG: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// 이 스레드의 로그를 모은다. 스레드마다 다른 구독자(`set_default`)는 함께 도는 시험이 먼저 지난 줄을 놓칠 수 있어,
/// 구독자는 하나를 걸고 버퍼를 스레드마다 둔다.
struct ThisThread;

impl std::io::Write for ThisThread {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        LOG.with_borrow_mut(|log| log.extend_from_slice(buf));
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn logins_are_audited_without_secrets() {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(|| ThisThread)
        .init();

    let console = console();
    console
        .post("/api/login", "", json!({ "key": "WRONGCANARY" }))
        .await;
    let cookie = console.login().await;
    console.post("/api/logout", &cookie, json!({})).await;
    let headers = [("host", "HOSTCANARY"), ("origin", "http://ORIGINCANARY")];
    console.send("POST", "/api/login", &headers, "{}").await;

    let log = String::from_utf8(LOG.take()).unwrap();
    let lines: Vec<&str> = log
        .lines()
        .filter(|l| l.contains("talkloft_server::admin"))
        .collect();
    for (action, ok) in [("login", false), ("login", true), ("logout", true)] {
        let found = lines.iter().any(|l| {
            l.contains(&format!("action=\"{action}\"")) && l.contains(&format!("ok={ok}"))
        });
        assert!(found, "{action} {ok}: {log}");
    }
    let value = cookie.split_once('=').unwrap().1;
    let lower = log.to_lowercase();
    for secret in [
        console.key.as_str(),
        value,
        "WRONGCANARY",
        "HOSTCANARY",
        "ORIGINCANARY",
    ] {
        assert!(!lower.contains(&secret.to_lowercase()), "{secret}: {log}");
    }
}

#[tokio::test]
async fn the_console_is_closed_by_default() {
    let dir = tempfile::tempdir().unwrap();
    let server = support::open(dir.path(), "sync,relay");
    assert!(
        talkloft_server::bind_admin(&server)
            .await
            .unwrap()
            .is_none()
    );

    let console = console();
    let listener = talkloft_server::bind_admin(&console.server).await.unwrap();
    assert!(listener.is_some());
}

// ---- 실행 파일 ----

fn binary(data_dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_talkloft-server"));
    for name in [
        "TALKLOFT_DATA_DIR",
        "TALKLOFT_PUBLIC_URL",
        "TALKLOFT_ROLES",
        "TALKLOFT_ADMIN_LISTEN",
        "TALKLOFT_ADMIN_PUBLIC_URL",
        "PUBLIC_URL",
        "HOST",
        "PORT",
        "MIGRATE_ON_START",
    ] {
        command.env_remove(name);
    }
    command.env("TALKLOFT_LISTEN", "127.0.0.1:0");
    command.arg("--data-dir").arg(data_dir).arg("serve");
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

struct Running {
    child: Child,
    lines: std::sync::mpsc::Receiver<String>,
}

impl Running {
    fn start(command: &mut Command) -> Self {
        let mut child = command.spawn().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self { child, lines }
    }

    /// `needle` 이 든 줄까지의 로그.
    fn until(&self, needle: &str) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut seen = Vec::new();
        while let Ok(line) = self
            .lines
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            let done = line.contains(needle);
            seen.push(line);
            if done {
                return seen;
            }
        }
        panic!("no `{needle}` in {seen:?}");
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `listen=주소` 칸.
fn listen_of(line: &str) -> std::net::SocketAddr {
    line.split_whitespace()
        .find_map(|w| w.strip_prefix("listen="))
        .unwrap()
        .parse()
        .unwrap()
}

fn status_of(addr: std::net::SocketAddr, path: &str) -> String {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    reply.lines().next().unwrap_or_default().to_owned()
}

#[test]
fn serve_opens_the_console_only_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let closed = Running::start(&mut binary(dir.path()));
    let lines = closed.until("talkloft-server listening");
    assert!(!lines.iter().any(|l| l.contains("admin")), "{lines:?}");
    drop(closed);

    // compose 는 정하지 않은 값을 빈 값으로 넘긴다.
    let empty = Running::start(
        binary(dir.path())
            .env("TALKLOFT_ADMIN_LISTEN", "")
            .env("TALKLOFT_ADMIN_PUBLIC_URL", ""),
    );
    let lines = empty.until("talkloft-server listening");
    assert!(!lines.iter().any(|l| l.contains("admin")), "{lines:?}");
    drop(empty);

    let open = Running::start(binary(dir.path()).env("TALKLOFT_ADMIN_LISTEN", "127.0.0.1:0"));
    let lines = open.until("talkloft-server listening");
    let console = lines
        .iter()
        .find(|l| l.contains("admin console listening"))
        .unwrap_or_else(|| panic!("{lines:?}"));
    let console = listen_of(console);
    let device = listen_of(lines.last().unwrap());
    assert!(
        lines.iter().any(|l| l.contains("admin-key create")),
        "{lines:?}"
    );
    assert!(status_of(console, "/api/session").contains("401"));
    assert!(status_of(console, "/").contains("200"));
    assert!(status_of(device, "/api/session").contains("404"));
    drop(open);

    Db::open_in(dir.path()).unwrap().set_admin_key(1).unwrap();
    let keyed = Running::start(binary(dir.path()).env("TALKLOFT_ADMIN_LISTEN", "127.0.0.1:0"));
    let lines = keyed.until("talkloft-server listening");
    assert!(
        !lines.iter().any(|l| l.contains("admin-key create")),
        "{lines:?}"
    );
}

/// 끝나야 하는 `serve`. 끝나지 않으면 죽이고 실패한다.
fn refused(command: &mut Command) -> String {
    let mut child = command.spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("serve kept running");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let output = child.wait_with_output().unwrap();
    assert!(!output.status.success(), "{output:?}");
    let log = String::from_utf8(output.stdout).unwrap();
    assert!(!log.contains("talkloft-server listening"), "{log}");
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn serve_stops_when_the_console_cannot_open() {
    let dir = tempfile::tempdir().unwrap();
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = taken.local_addr().unwrap().to_string();
    let error = refused(binary(dir.path()).env("TALKLOFT_ADMIN_LISTEN", &addr));
    assert!(
        error.contains("admin console") && error.contains(&addr),
        "{error}"
    );

    let error = refused(
        binary(dir.path())
            .env("TALKLOFT_ADMIN_LISTEN", "127.0.0.1:0")
            .env("TALKLOFT_ADMIN_PUBLIC_URL", "http://admin.example"),
    );
    assert!(error.contains("TALKLOFT_ADMIN_PUBLIC_URL"), "{error}");
    assert!(!error.contains("admin.example"), "{error}");
}
