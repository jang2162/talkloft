//! 콘솔의 릴레이 API(D-91 「릴레이 설정과 API 키」): 읽기, 저장, 되돌리기, 시험. 업스트림은 모두 루프백의 가짜 서버다.

mod support;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::Request;
use serde_json::{Value, json};
use talkloft_server::{AdminOptions, Server, admin};
use talkloft_sync_server::db::{DayKey, TokenCounts, UpstreamCounts, UpstreamKey, UsageBatch};
use tower::ServiceExt;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const HOST: &str = "localhost:8788";
const ORIGIN: &str = "http://localhost:8788";
const KEY: &str = "KEY-CANARY-CONSOLE";
const HOME: &str = "http://127.0.0.1:9/v1";

/// 이 시험 실행 파일의 모든 로그. DB·파일 일은 다른 스레드에서 해 스레드마다 모으면 놓친다.
static LOG: Mutex<Vec<u8>> = Mutex::new(Vec::new());

struct Capture;

impl std::io::Write for Capture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        LOG.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn capture_log() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer(|| Capture)
            .init();
    });
}

fn log_text() -> String {
    String::from_utf8_lossy(&LOG.lock().unwrap()).into_owned()
}

struct Console {
    router: Router,
    server: Arc<Server>,
    cookie: String,
    /// 받은 응답의 본문 전부.
    replies: Mutex<String>,
    dir: tempfile::TempDir,
}

async fn console_of(roles: &str, yaml: Option<&str>, timeout: Option<Duration>) -> Console {
    capture_log();
    let dir = tempfile::tempdir().unwrap();
    if let Some(yaml) = yaml {
        support::write_relay_yaml(dir.path(), yaml);
    }
    let mut options = support::options(dir.path(), roles);
    options.admin = Some(AdminOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        public_url: None,
    });
    let server = Arc::new(Server::open(options).unwrap());
    let key = server.db.set_admin_key(1).unwrap();
    let router = match timeout {
        Some(timeout) => admin::router_with_test_timeout(server.clone(), timeout),
        None => admin::router(server.clone()),
    };
    let login = router
        .clone()
        .oneshot(request("POST", "/api/login", "", &json!({ "key": key })))
        .await
        .unwrap();
    let set = login.headers()["set-cookie"].to_str().unwrap();
    let cookie = set.split(';').next().unwrap().to_owned();
    Console {
        router,
        server,
        cookie,
        replies: Mutex::default(),
        dir,
    }
}

async fn console() -> Console {
    console_of("sync,relay", None, None).await
}

async fn console_with(yaml: &str) -> Console {
    console_of("sync,relay", Some(yaml), None).await
}

fn request(method: &str, path: &str, cookie: &str, body: &Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header("content-type", "application/json")
        .header("cookie", cookie)
        .body(Body::from(body.to_string()))
        .unwrap()
}

impl Console {
    async fn send(&self, method: &str, path: &str, body: Value) -> (u16, Value) {
        let response = self
            .router
            .clone()
            .oneshot(request(method, path, &self.cookie, &body))
            .await
            .unwrap();
        let status = response.status().as_u16();
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        *self.replies.lock().unwrap() += &String::from_utf8_lossy(&body);
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn relay(&self) -> Value {
        let (status, reply) = self.send("GET", "/api/relay", Value::Null).await;
        assert_eq!(status, 200, "{reply}");
        reply
    }

    async fn revision(&self) -> String {
        self.relay().await["revision"].as_str().unwrap().to_owned()
    }

    async fn save(&self, stt: Value, llm: Value) -> (u16, Value) {
        let revision = self.revision().await;
        let body = json!({ "revision": revision, "stt": stt, "llm": llm });
        self.send("POST", "/api/relay/save", body).await
    }

    async fn saved(&self, stt: Value, llm: Value) -> Value {
        let (status, reply) = self.save(stt, llm).await;
        assert_eq!(status, 200, "{reply}");
        reply
    }

    async fn restore(&self) -> (u16, Value) {
        let body = json!({ "revision": self.revision().await });
        self.send("POST", "/api/relay/restore", body).await
    }

    async fn test(&self, role: &str, entry: Value) -> (u16, Value) {
        let body = json!({ "role": role, "entry": entry });
        self.send("POST", "/api/relay/test", body).await
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join("relay").join(name)
    }

    /// 릴레이 폴더의 파일과 도는 업스트림.
    fn snapshot(&self) -> impl PartialEq + std::fmt::Debug {
        let mut files = Vec::new();
        for folder in [self.file(""), self.file("keys")] {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                if entry.path().is_file() {
                    files.push((entry.path(), std::fs::read(entry.path()).unwrap()));
                }
            }
        }
        files.sort();
        let upstreams = self.server.relay.as_ref().unwrap().app().upstreams();
        let running: Vec<String> = upstreams.info().into_iter().map(|u| u.id).collect();
        (files, running)
    }
}

fn entry(id: &str, settings: Value, key: Value) -> Value {
    json!({ "id": id, "previous_id": id, "settings": settings, "allow_cloud": false, "key": key })
}

fn settings(base_url: &str) -> Value {
    json!({ "type": "openai_compatible", "base_url": base_url, "model": "m" })
}

fn set(key: &str) -> Value {
    json!({ "action": "set", "value": key })
}

fn keep() -> Value {
    json!({ "action": "keep" })
}

fn none() -> Value {
    json!({ "action": "none" })
}

fn home(key: Value) -> Value {
    entry("home", settings(HOME), key)
}

fn code(reply: &(u16, Value)) -> (u16, &str) {
    (reply.0, reply.1["error"].as_str().unwrap_or_default())
}

/// `TALKLOFT_TEST_NOPE` 는 어디에도 없는 환경 변수다.
fn missing_key_yaml(base_url: &str) -> String {
    format!(
        "llm:\n  - id: home\n    type: openai_compatible\n    base_url: {base_url}\n    model: m\n    api_key: env:TALKLOFT_TEST_NOPE\n"
    )
}

/// 정리와 음성 인식에 답하는 가짜 서버.
async fn upstream() -> MockServer {
    let server = MockServer::start().await;
    let answer = json!({ "choices": [{ "message": { "content": "ok" } }] });
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/audio/transcriptions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "text": "" })))
        .mount(&server)
        .await;
    server
}

/// 시험 요청만 센다. 저장하면 도는 `/models` 상태 확인은 뺀다.
async fn posted(server: &MockServer) -> Vec<Bytes> {
    let requests = server.received_requests().await.unwrap();
    requests
        .into_iter()
        .filter(|r| r.method.as_str() == "POST")
        .map(|r| Bytes::from(r.body))
        .collect()
}

#[tokio::test]
async fn an_empty_relay_reads_as_empty() {
    let console = console().await;
    assert_eq!(
        console.relay().await,
        json!({
            "revision": "none", "state": "empty", "problems": [], "editable": true,
            "previous": null, "stt": [], "llm": [],
        })
    );
}

/// `status` 는 상태 확인이 뒤에서 바꿔, 두 답 사이에 `unchecked` 가 `down` 이 된다.
fn without_status(mut reply: Value) -> Value {
    for role in ["stt", "llm"] {
        for item in reply[role].as_array_mut().unwrap() {
            item.as_object_mut().unwrap().remove("status");
        }
    }
    reply
}

#[tokio::test]
async fn a_saved_entry_reads_back_and_restores() {
    let console = console().await;
    let mut first = entry(
        "a",
        json!({ "type": "openai_compatible", "base_url": HOME, "model": "m", "timeout_ms": 1234 }),
        set(KEY),
    );
    first["previous_id"] = Value::Null;
    let reply = console.saved(json!([]), json!([first])).await;
    assert_eq!(reply["state"], "ready");
    assert_eq!(reply["previous"], Value::Null);
    let item = &reply["llm"][0];
    assert_eq!(
        item,
        &json!({
            "id": "a",
            "settings": { "type": "openai_compatible", "base_url": HOME, "model": "m", "timeout_ms": 1234 },
            "allow_cloud": false,
            "key": "saved",
            "place": { "host": "127.0.0.1:9", "cloud": false, "vendor": null, "by_name": false },
            "status": item["status"],
        })
    );
    assert!(
        ["up", "down", "unchecked"].contains(&item["status"].as_str().unwrap()),
        "{item}"
    );
    assert_eq!(
        without_status(reply.clone()),
        without_status(console.relay().await)
    );

    // 받은 `settings` 를 그대로 돌려보내면 잃는 칸이 없다.
    let back = entry("a", item["settings"].clone(), keep());
    let mut renamed = back.clone();
    renamed["id"] = json!("b");
    let second = console.saved(json!([]), json!([renamed])).await;
    assert_eq!(second["llm"][0]["settings"], item["settings"]);
    assert_eq!(second["previous"], json!({ "stt": [], "llm": ["a"] }));

    let (status, restored) = console.restore().await;
    assert_eq!(status, 200, "{restored}");
    assert_eq!(restored["llm"][0]["id"], "a");
    assert_eq!(restored["previous"], json!({ "stt": [], "llm": ["b"] }));
}

#[tokio::test]
async fn references_places_and_missing_keys_are_told_apart() {
    let console = console_with(
        "stt:\n  - id: d\n    type: deepgram\n    allow_cloud: true\n    api_key: env:PATH\n\
         llm:\n  - id: n\n    type: openai_compatible\n    base_url: http://gpu.home:11434/v1\n    model: m\n    allow_cloud: true\n\
         \x20 - id: l\n    type: openai_compatible\n    base_url: http://LocalHost:11434/v1\n    model: m\n    api_key: env:TALKLOFT_TEST_NOPE\n",
    )
    .await;
    let reply = console.relay().await;
    assert_eq!(reply["state"], "missing_keys");
    assert_eq!(reply["editable"], true);
    assert_eq!(
        reply["problems"],
        json!(["llm[1].api_key: the key cannot be read"])
    );
    assert_eq!(reply["stt"][0]["key"], "server");
    assert_eq!(reply["stt"][0]["allow_cloud"], true);
    assert_eq!(reply["stt"][0]["settings"], json!({ "type": "deepgram" }));
    assert_eq!(
        reply["stt"][0]["place"],
        json!({ "host": "api.deepgram.com", "cloud": true, "vendor": "deepgram", "by_name": true })
    );
    assert_eq!(reply["llm"][0]["key"], "none");
    assert_eq!(reply["llm"][0]["place"]["by_name"], true);
    assert_eq!(reply["llm"][1]["key"], "server");
    assert_eq!(reply["llm"][1]["place"]["by_name"], false);
    let (_, overview) = console.send("GET", "/api/overview", Value::Null).await;
    assert_eq!(
        overview["relay"]["problems"],
        json!(["llm[1].api_key: the key cannot be read"])
    );
    assert_eq!(overview["relay"]["configured"], 3);
    let replies = console.replies.lock().unwrap().clone();
    for secret in ["env:", "file:", "PATH", "TALKLOFT_TEST_NOPE"] {
        assert!(!replies.contains(secret), "{secret}: {replies}");
    }
}

#[tokio::test]
async fn a_stale_revision_is_refused() {
    let console = console().await;
    console.saved(json!([]), json!([home(none())])).await;
    let before = console.snapshot();
    let body = json!({ "revision": "none", "stt": [], "llm": [] });
    let reply = console.send("POST", "/api/relay/save", body).await;
    assert_eq!(code(&reply), (409, "stale"));
    let body = json!({ "revision": "none" });
    let reply = console.send("POST", "/api/relay/restore", body).await;
    assert_eq!(code(&reply), (409, "stale"));
    assert_eq!(console.snapshot(), before);
}

#[tokio::test]
async fn an_invalid_file_is_shown_and_not_editable() {
    let console = console_with("llm:\n  - id: a\n").await;
    let reply = console.relay().await;
    assert_eq!(reply["state"], "invalid");
    assert_eq!(reply["editable"], false);
    assert_eq!((&reply["stt"], &reply["llm"]), (&json!([]), &json!([])));
    let why = reply["problems"][0].as_str().unwrap();
    assert!(why.starts_with("llm[0]"), "{why}");
    let reply = console.save(json!([]), json!([home(none())])).await;
    assert_eq!(code(&reply), (409, "not_editable"));
}

#[tokio::test]
async fn there_may_be_no_previous_file() {
    let console = console().await;
    assert_eq!(code(&console.restore().await), (409, "no_previous"));
}

#[tokio::test]
async fn a_changed_address_needs_the_key_to_save() {
    let console = console().await;
    console.saved(json!([]), json!([home(set(KEY))])).await;
    let moved = entry("home", settings("http://127.0.0.1:10/v1"), keep());
    let reply = console.save(json!([]), json!([moved])).await;
    assert_eq!(code(&reply), (422, "key_required"));
    assert_eq!(reply.1["problems"], json!(["llm[0]"]));
}

#[tokio::test]
async fn a_cloud_entry_needs_confirmation() {
    let console = console().await;
    let cloud = entry("c", json!({ "type": "anthropic", "model": "m" }), set(KEY));
    let reply = console.save(json!([]), json!([cloud])).await;
    assert_eq!(code(&reply), (422, "cloud_not_confirmed"));
    assert_eq!(reply.1["problems"], json!(["llm[0]"]));
}

#[tokio::test]
async fn invalid_settings_are_refused_with_their_place() {
    let console = console().await;
    let bad = entry("x", json!({ "type": "openai_compatible" }), none());
    let reply = console.save(json!([]), json!([bad.clone()])).await;
    assert_eq!(code(&reply), (422, "invalid"));
    let why = reply.1["problems"][0].as_str().unwrap();
    assert!(why.starts_with("llm[0]"), "{why}");
    assert_eq!(code(&console.test("llm", bad).await), (422, "invalid"));

    // 읽지 못하는 키를 잇는 저장은 자리를 알린다.
    let console = console_with(&missing_key_yaml(HOME)).await;
    let reply = console.save(json!([]), json!([home(keep())])).await;
    assert_eq!(code(&reply), (422, "missing_key"));
    assert_eq!(reply.1["problems"], json!(["llm[0].api_key"]));
}

#[tokio::test]
async fn restoring_to_a_file_with_an_unreadable_key_names_its_place() {
    let console = console().await;
    console.saved(json!([]), json!([home(none())])).await;
    std::fs::write(console.file("relay.previous.yaml"), missing_key_yaml(HOME)).unwrap();
    let reply = console.restore().await;
    assert_eq!(code(&reply), (422, "missing_key"));
    assert_eq!(reply.1["problems"], json!(["llm[0].api_key"]));
}

/// 손으로 고치다 흔히 내는 틀림. 진단에 위치가 붙어도 데이터 폴더의 경로는 답에 없다.
#[tokio::test]
async fn a_broken_file_never_shows_where_it_lives() {
    let broken = [
        "stt: [",
        "- a\n",
        "other: 1\n",
        "llm: []\nllm: []\n",
        "hello\n",
    ];
    for yaml in broken {
        let console = console_with(yaml).await;
        let folders = [
            console.dir.path().to_path_buf(),
            std::fs::canonicalize(console.dir.path()).unwrap(),
        ];
        let relay = console.relay().await;
        assert_eq!(relay["editable"], false, "{yaml:?}");
        assert_ne!(relay["problems"], json!([]), "{yaml:?}");
        console.send("GET", "/api/overview", Value::Null).await;

        std::fs::write(console.file("relay.yaml"), "llm: []\n").unwrap();
        std::fs::write(console.file("relay.previous.yaml"), yaml).unwrap();
        assert_eq!(code(&console.restore().await), (422, "invalid"), "{yaml:?}");

        let replies = console.replies.lock().unwrap().clone();
        for folder in &folders {
            let folder = folder.to_str().unwrap();
            assert!(!replies.contains(folder), "{yaml:?}: {replies}");
        }
    }
    // 줄과 칸은 고칠 자리라 남는다.
    let console = console_with("stt: [").await;
    let why = console.relay().await["problems"][0].clone();
    let why = why.as_str().unwrap();
    assert!(why.starts_with("relay.yaml:"), "{why}");
}

/// 되돌리기의 까닭은 고칠 파일인 직전 판을 가리킨다.
#[tokio::test]
async fn a_broken_previous_file_is_named_in_the_refusal() {
    let console = console_with("llm: []\n").await;
    std::fs::write(console.file("relay.previous.yaml"), "stt: [").unwrap();
    let (status, reply) = console.restore().await;
    assert_eq!(status, 422, "{reply}");
    let why = reply["problems"][0].as_str().unwrap();
    assert!(why.starts_with("relay.previous.yaml:"), "{why}");
}

/// 키가 필요한 종류는 키 없이 보내지 않는다.
#[tokio::test]
async fn an_anthropic_test_without_a_key_sends_nothing() {
    let console = console().await;
    let server = upstream().await;
    let settings = json!({ "type": "anthropic", "base_url": server.uri(), "model": "m" });
    let (status, reply) = console.test("llm", entry("c", settings, none())).await;
    assert_eq!(
        (status, &reply["code"]),
        (200, &json!("missing_key")),
        "{reply}"
    );
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_body_with_unknown_fields_is_refused() {
    let console = console().await;
    let mut extra = home(none());
    extra["api_key"] = json!("file:/etc/passwd");
    let reply = console.save(json!([]), json!([extra])).await;
    assert_eq!(code(&reply), (400, "bad_request"));
    let reply = console
        .save(
            json!([]),
            json!([home(json!({ "action": "keep", "value": "x" }))]),
        )
        .await;
    assert_eq!(code(&reply), (400, "bad_request"));
}

#[tokio::test]
async fn a_relay_that_is_off_answers_relay_off() {
    let console = console_of("sync", None, None).await;
    let replies = [
        console.send("GET", "/api/relay", Value::Null).await,
        console.send("GET", "/api/relay/usage", Value::Null).await,
        console
            .send(
                "POST",
                "/api/relay/save",
                json!({ "revision": "none", "stt": [], "llm": [] }),
            )
            .await,
        console
            .send("POST", "/api/relay/restore", json!({ "revision": "none" }))
            .await,
        console.test("llm", home(none())).await,
    ];
    for reply in replies {
        assert_eq!(code(&reply), (404, "relay_off"));
    }
}

#[tokio::test]
async fn testing_sends_one_request_and_saves_nothing() {
    let console = console().await;
    let server = upstream().await;
    let url = format!("{}/v1", server.uri());
    let before = console.snapshot();

    let (status, reply) = console
        .test("stt", entry("s", settings(&url), set(KEY)))
        .await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(
        (&reply["ok"], &reply["code"]),
        (&json!(true), &json!("connected"))
    );
    assert!(reply["elapsed_ms"].is_u64(), "{reply}");
    let sent = posted(&server).await;
    assert_eq!(sent.len(), 1);
    // 16 kHz 16비트 모노 1초 무음의 WAV.
    let wav = sent[0]
        .windows(4)
        .position(|w| w == b"RIFF")
        .expect("no wav in the request");
    let pcm = &sent[0][wav + 44..wav + 44 + 32_000];
    assert!(pcm.iter().all(|&b| b == 0));

    let (status, reply) = console
        .test("llm", entry("l", settings(&url), none()))
        .await;
    assert_eq!(
        (status, &reply["code"]),
        (200, &json!("connected")),
        "{reply}"
    );
    let sent = posted(&server).await;
    assert_eq!(sent.len(), 2);
    assert!(String::from_utf8_lossy(&sent[1]).contains("키 확인 문장입니다"));

    assert_eq!(console.snapshot(), before);
}

#[tokio::test]
async fn testing_a_changed_address_without_the_key_sends_nothing() {
    let console = console().await;
    console.saved(json!([]), json!([home(set(KEY))])).await;
    let other = upstream().await;
    let moved = entry("home", settings(&format!("{}/v1", other.uri())), keep());
    let reply = console.test("llm", moved).await;
    assert_eq!(code(&reply), (422, "key_required"));
    assert!(other.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn each_failure_has_its_code() {
    let console = console().await;
    let server = MockServer::start().await;
    for (status, route) in [(401, "denied"), (404, "nothing"), (500, "broken")] {
        Mock::given(path(format!("/{route}/chat/completions")))
            .respond_with(ResponseTemplate::new(status).set_body_string("BODY-CANARY"))
            .mount(&server)
            .await;
        Mock::given(path(format!("/{route}/audio/transcriptions")))
            .respond_with(ResponseTemplate::new(status).set_body_string("BODY-CANARY"))
            .mount(&server)
            .await;
    }
    Mock::given(path("/page/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>BODY-CANARY</html>"))
        .mount(&server)
        .await;
    Mock::given(path("/page/audio/transcriptions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>BODY-CANARY</html>"))
        .mount(&server)
        .await;
    let closed = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}/v1", listener.local_addr().unwrap())
    };
    let cases = [
        (format!("{}/denied", server.uri()), "auth_failed"),
        (format!("{}/nothing", server.uri()), "not_found"),
        (format!("{}/broken", server.uri()), "failed"),
        (format!("{}/page", server.uri()), "bad_response"),
        (closed, "unreachable"),
    ];
    for (url, expected) in cases {
        for role in ["stt", "llm"] {
            let (status, reply) = console.test(role, entry("t", settings(&url), none())).await;
            assert_eq!(status, 200, "{reply}");
            assert_eq!(
                (&reply["ok"], &reply["code"]),
                (&json!(false), &json!(expected)),
                "{role}"
            );
        }
    }
    let replies = console.replies.lock().unwrap().clone();
    assert!(!replies.contains("BODY-CANARY"), "{replies}");
    assert!(!replies.contains(&server.uri()), "{replies}");

    let console = console_with(&missing_key_yaml(HOME)).await;
    let (status, reply) = console.test("llm", home(keep())).await;
    assert_eq!(
        (status, &reply["code"]),
        (200, &json!("missing_key")),
        "{reply}"
    );
}

#[tokio::test]
async fn a_failing_test_does_not_block_saving() {
    let console = console().await;
    let (_, reply) = console.test("llm", home(none())).await;
    assert_eq!(reply["ok"], false);
    console.saved(json!([]), json!([home(none())])).await;
}

#[tokio::test]
async fn the_test_is_bounded() {
    // 연결은 받지만 답하지 않는다.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", silent.local_addr().unwrap());
    let console = console_of("sync,relay", None, Some(Duration::from_millis(500))).await;
    for role in ["stt", "llm"] {
        let started = Instant::now();
        let (_, reply) = console.test(role, entry("t", settings(&url), none())).await;
        assert_eq!(reply["code"], "unreachable", "{role}: {reply}");
        assert!(started.elapsed() < Duration::from_secs(10), "{role}");
    }
}

/// 시험이 네트워크를 기다리는 동안 저장은 멈추지 않는다.
#[tokio::test]
async fn a_running_test_does_not_hold_up_saving() {
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", silent.local_addr().unwrap());
    let console = console().await;
    let testing = console.test("llm", entry("t", settings(&url), none()));
    let saving = async {
        // 시험의 연결이 들어온 뒤에 저장한다.
        let _held = silent.accept().await.unwrap();
        tokio::time::timeout(
            Duration::from_secs(5),
            console.saved(json!([]), json!([home(none())])),
        )
        .await
        .expect("saving waited for the test");
    };
    tokio::select! {
        reply = testing => panic!("the test ended first: {reply:?}"),
        () = saving => {}
    }
}

#[tokio::test]
async fn no_response_error_or_log_carries_a_key_or_reference() {
    let console = console().await;
    let server = upstream().await;
    let url = format!("{}/v1", server.uri());
    let good = entry("canary-upstream", settings(&url), set(KEY));
    console.saved(json!([]), json!([good.clone()])).await;
    console.test("llm", good.clone()).await;
    console
        .test("llm", entry("canary-upstream", settings(&url), keep()))
        .await;
    let bad = entry("x", json!({ "type": "openai_compatible" }), set(KEY));
    let reply = console.save(json!([]), json!([good, bad])).await;
    assert_eq!(code(&reply), (422, "invalid"));
    // 값이 문자열이 아니면 본문을 읽지 못한다. 까닭에 값을 되읊지 않는다.
    console
        .save(
            json!([]),
            json!([home(json!({ "action": "set", "value": [KEY] }))]),
        )
        .await;
    console.relay().await;
    console.send("GET", "/api/relay/usage", Value::Null).await;
    console.restore().await;

    let replies = console.replies.lock().unwrap().clone();
    let log = log_text();
    for secret in [KEY, "env:", "file:"] {
        assert!(!replies.contains(secret), "{secret}: {replies}");
    }
    assert!(!log.contains(KEY), "{log}");
    let audit: Vec<&str> = log
        .lines()
        .filter(|l| l.contains("talkloft_server::admin") && l.contains("relay."))
        .collect();
    for action in ["relay.save", "relay.test", "relay.restore"] {
        assert!(audit.iter().any(|l| l.contains(action)), "{action}: {log}");
    }
    // 대상은 역할과 개수까지다. 항목 ID 는 운영자가 적는 글이다.
    for line in audit {
        assert!(!line.contains("canary-upstream"), "{line}");
        assert!(!line.contains(&url), "{line}");
    }
}

/// 운영자가 쓴 `file:` 참조는 키 폴더 밖이면 콘솔이 저장한 키가 아니다. 경로는 답에 없다.
#[tokio::test]
async fn a_file_reference_outside_the_key_folder_is_the_servers() {
    let outside = tempfile::tempdir().unwrap();
    let file = outside.path().join("operator-key");
    std::fs::write(&file, KEY).unwrap();
    let yaml = missing_key_yaml(HOME).replace(
        "env:TALKLOFT_TEST_NOPE",
        &format!("file:{}", file.display()),
    );
    let console = console_with(&yaml).await;
    let reply = console.relay().await;
    assert_eq!(reply["llm"][0]["key"], "server");
    let replies = console.replies.lock().unwrap().clone();
    for secret in [KEY, "file:", "operator-key"] {
        assert!(!replies.contains(secret), "{secret}: {replies}");
    }
}

/// 저장과 시험은 운영자가 쓴 참조를 읽지만 로그에 남기지 않는다. 시작 로그는 뺀다.
#[tokio::test]
async fn saving_and_testing_log_no_reference() {
    let outside = tempfile::tempdir().unwrap();
    let file = outside.path().join("operator-key");
    std::fs::write(&file, KEY).unwrap();
    let server = upstream().await;
    let url = format!("{}/v1", server.uri());
    let yaml = format!(
        "llm:\n  - id: a\n    type: openai_compatible\n    base_url: {url}\n    model: m\n    api_key: env:PATH\n  - id: b\n    type: openai_compatible\n    base_url: {url}\n    model: m\n    api_key: file:{}\n",
        file.display()
    );
    let console = console_with(&yaml).await;
    let opened = log_text().len();
    let kept = json!([
        entry("a", settings(&url), keep()),
        entry("b", settings(&url), keep())
    ]);
    console.saved(json!([]), kept).await;
    console
        .test("llm", entry("a", settings(&url), keep()))
        .await;
    console
        .test("llm", entry("b", settings(&url), keep()))
        .await;
    console.restore().await;

    let log = log_text().split_off(opened);
    for secret in [KEY, "env:", "file:", "operator-key"] {
        assert!(!log.contains(secret), "{secret}: {log}");
    }
}

/// 이번 달에 부른 것을 계정, 기기, 모델을 합쳐 추론 서버마다 하나로 낸다. 설정에 없는 것도 남긴다.
#[tokio::test]
async fn usage_is_summed_by_inference_server() {
    let console = console().await;
    let empty = console.send("GET", "/api/relay/usage", Value::Null).await;
    assert_eq!((empty.0, &empty.1["upstreams"]), (200, &json!([])));
    console.saved(json!([]), json!([home(none())])).await;

    let first = talkloft_server::usage::today().first_of_month();
    let last_month = first.yesterday().unwrap().to_string();
    let (a, b) = (
        console.server.db.create_account("a", true, 1).unwrap(),
        console.server.db.create_account("b", true, 2).unwrap(),
    );
    let mut batch = UsageBatch::default();
    let mut add = |account: &str, day: &str, role, upstream: &str, model: &str| {
        let key = UpstreamKey {
            day: DayKey {
                account: account.to_owned(),
                device: "d".to_owned(),
                day: day.to_owned(),
            },
            role,
            upstream: upstream.to_owned(),
            model: model.to_owned(),
        };
        let counts = UpstreamCounts {
            calls: 10,
            failed_calls: 2,
            unknown_token_calls: 1,
            audio_ms: 100,
            tokens: TokenCounts {
                input: 1_000,
                output: 100,
                estimated_input: 10,
                estimated_output: 1,
            },
        };
        batch.upstreams.insert(key, counts);
    };
    let day = first.to_string();
    add(&a, &day, "llm", "home", "m1");
    add(&a, &day, "llm", "home", "m2");
    add(&b, &day, "llm", "home", "m1");
    add(&b, &last_month, "llm", "home", "m1");
    add(&b, &day, "llm", "removed", "m");
    // 역할이 다르면 이름이 같아도 다른 서버다.
    add(&b, &day, "stt", "home", "w");
    console.server.db.add_usage(&batch).unwrap();

    let (status, reply) = console.send("GET", "/api/relay/usage", Value::Null).await;
    assert_eq!(status, 200, "{reply}");
    assert!(reply["resets_at"].as_i64().unwrap() > 0);
    let row = |role: &str, upstream: &str, n: u64| {
        json!({ "role": role, "upstream": upstream, "calls": 10 * n, "failed_calls": 2 * n,
            "unknown_token_calls": n, "audio_ms": 100 * n, "input_tokens": 1_010 * n,
            "output_tokens": 101 * n, "estimated_tokens": 11 * n })
    };
    assert_eq!(
        reply["upstreams"],
        json!([
            row("llm", "home", 3),
            row("llm", "removed", 1),
            row("stt", "home", 1)
        ])
    );
}

#[tokio::test]
async fn relay_usage_needs_a_login() {
    let mut console = console().await;
    console.cookie.clear();
    let reply = console.send("GET", "/api/relay/usage", Value::Null).await;
    assert_eq!(reply.0, 401, "{reply:?}");
}
