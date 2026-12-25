//! 콘솔의 계정·초대·기기 API(D-91 「관리자 콘솔」). 만든 링크는 실제 클라이언트와 기기 포트로 확인한다.

mod support;

use std::process::Command;
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use serde_json::{Value, json};
use talkloft_relay_proto::ConnectUri;
use talkloft_server::{AdminOptions, Server, admin};
use talkloft_sync::{HttpTransport, parse_invite_link, parse_recovery_link};
use talkloft_sync_proto::{WrappedKey, path};
use talkloft_sync_server::db::{
    Access, Authed, DayKey, LimitKind, NewInvite, TokenCounts, UsageBatch, UsageCounts,
};
use talkloft_sync_server::{Db, now_ms};
use tower::ServiceExt;

const HOST: &str = "localhost:8788";
const ORIGIN: &str = "http://localhost:8788";
const PUBLIC: &str = "https://talk.example.com";
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// 이 시험 실행 파일의 모든 로그. DB 일은 다른 스레드에서 해 스레드마다 모으면 놓친다.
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
    _dir: tempfile::TempDir,
}

async fn console_with(public_url: Option<&str>) -> Console {
    console_of(public_url, "sync,relay").await
}

async fn console_of(public_url: Option<&str>, roles: &str) -> Console {
    capture_log();
    let dir = tempfile::tempdir().unwrap();
    let mut options = support::options(dir.path(), roles);
    options.public_url = public_url.map(str::to_owned);
    options.admin = Some(AdminOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        public_url: None,
    });
    let server = Arc::new(Server::open(options).unwrap());
    let key = server.db.set_admin_key(1).unwrap();
    let mut console = Console {
        router: admin::router(server.clone()),
        server,
        cookie: String::new(),
        _dir: dir,
    };
    let login = console
        .router
        .clone()
        .oneshot(request("POST", "/api/login", "", &json!({ "key": key })))
        .await
        .unwrap();
    let set = login.headers()["set-cookie"].to_str().unwrap();
    console.cookie = set.split(';').next().unwrap().to_owned();
    console
}

async fn console() -> Console {
    console_with(Some(PUBLIC)).await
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
    async fn send(&self, method: &str, path: &str, cookie: &str, body: Value) -> (u16, Value) {
        let response = self
            .router
            .clone()
            .oneshot(request(method, path, cookie, &body))
            .await
            .unwrap();
        let status = response.status().as_u16();
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        self.send("POST", path, &self.cookie, body).await
    }

    /// 성공해야 하는 요청.
    async fn ok(&self, path: &str, body: Value) -> Value {
        let (status, reply) = self.post(path, body).await;
        assert!(status == 200 || status == 204, "{path}: {status} {reply}");
        reply
    }

    /// 거절해야 하는 요청. `(상태, 오류 코드)`.
    async fn refused(&self, path: &str, body: Value) -> (u16, String) {
        let (status, reply) = self.post(path, body).await;
        let code = reply["error"].as_str().unwrap_or_default().to_owned();
        (status, code)
    }

    async fn list(&self) -> Value {
        let (status, reply) = self
            .send("GET", "/api/accounts", &self.cookie, Value::Null)
            .await;
        assert_eq!(status, 200, "{reply}");
        reply
    }

    fn db(&self) -> &Db {
        &self.server.db
    }

    fn account(&self, name: &str) -> String {
        self.db().create_account(name, true, now_ms()).unwrap()
    }

    fn relay_device(&self, account: &str) -> (String, String) {
        self.db()
            .create_relay_device(account, "relay", now_ms())
            .unwrap()
    }

    /// 초대로 붙은 동기화 기기가 있는 계정. `(계정, 기기 토큰)`.
    fn synced(&self, device_id: &str) -> (String, String) {
        let new = NewInvite {
            account_name: "synced",
            note: "",
            relay_enabled: true,
            ttl_ms: DAY_MS,
        };
        let (_, code) = self.db().create_invite(now_ms(), &new).unwrap();
        let connected = self
            .db()
            .redeem_invite(&code, device_id, "mac", now_ms())
            .unwrap();
        (connected.account_id, connected.device_token)
    }

    fn set_recovery_key(&self, account: &str, device_id: &str) {
        let who = Authed {
            account_id: account.to_owned(),
            device_id: device_id.to_owned(),
        };
        self.db().put_recovery_key(&who, &wrapped()).unwrap();
    }

    /// 콘솔이 바꿀 수 있는 것 전부. 거절한 요청 뒤에 그대로인지 본다.
    fn snapshot(&self) -> String {
        format!(
            "{:?}{:?}{:?}{:?}",
            self.db().all_limits().unwrap(),
            self.db().accounts().unwrap(),
            self.db().all_devices(None).unwrap(),
            self.db().invites().unwrap()
        )
    }
}

fn wrapped() -> WrappedKey {
    serde_json::from_value(json!({
        "format": 1, "key_version": 1,
        "memory_kib": 19456, "iterations": 2, "parallelism": 1,
        "kdf": "argon2id",
        "salt": "c2FsdHNhbHRzYWx0c2FsdA",
        "nonce": "bm9uY2Vub25jZW5vbmNlbm9uY2Vub25j",
        "ciphertext": "Y2lwaGVy",
    }))
    .unwrap()
}

/// 한도 여섯 칸이 모두 「제한 없음」인 본문.
fn no_limits() -> Value {
    json!({ "audio_ms": null, "tokens": null, "concurrent": null, "storage_bytes": null,
        "devices": null, "requests_per_minute": null })
}

fn with_limit(kind: &str, value: Value) -> Value {
    let mut body = no_limits();
    body[kind] = value;
    body
}

fn text(value: &Value) -> &str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("not text: {value}"))
}

fn assert_link(reply: &Value) -> String {
    let link = text(&reply["link"]).to_owned();
    let size = reply["qr"]["size"].as_u64().unwrap();
    assert!(size >= 21 && (size - 17).is_multiple_of(4), "{size}");
    let (expected_size, expected) = talkloft_server::qr::qr_path(&link).unwrap();
    assert_eq!(size, u64::from(expected_size));
    assert_eq!(text(&reply["qr"]["path"]), expected);
    link
}

#[tokio::test]
async fn every_path_needs_a_login() {
    let console = console().await;
    let account = console.account("a");
    let (device, _) = console.relay_device(&account);
    let before = console.snapshot();
    let (status, _) = console.send("GET", "/api/accounts", "", Value::Null).await;
    assert_eq!(status, 401);
    for path in [
        "/api/invites".to_owned(),
        "/api/invites/x/delete".to_owned(),
        "/api/accounts".to_owned(),
        format!("/api/accounts/{account}/update"),
        format!("/api/accounts/{account}/recovery-invite"),
        format!("/api/accounts/{account}/delete"),
        format!("/api/accounts/{account}/limits"),
        format!("/api/accounts/{account}/relay-devices"),
        format!("/api/accounts/{account}/devices/{device}/move"),
        format!("/api/accounts/{account}/devices/{device}/revoke"),
    ] {
        let body = json!({ "name": "b", "account_name": "b", "relay_enabled": true,
            "expires_in_days": 1, "confirm_name": "a", "to_account": account });
        assert_eq!(console.send("POST", &path, "", body).await.0, 401, "{path}");
    }
    assert_eq!(console.snapshot(), before);
}

#[tokio::test]
async fn the_list_shows_accounts_devices_and_open_invites() {
    let console = console().await;
    let empty = console.account("empty");
    let (account, _) = console.synced("devfull");
    console.set_recovery_key(&account, "devfull");
    let (relay, _) = console.relay_device(&account);
    let (gone, _) = console.relay_device(&account);
    console.db().revoke(&account, &gone, now_ms()).unwrap();
    let new = NewInvite {
        account_name: "soon",
        note: "memo",
        relay_enabled: false,
        ttl_ms: DAY_MS,
    };
    let (open, _) = console.db().create_invite(now_ms(), &new).unwrap();
    let old = NewInvite { ttl_ms: -1, ..new };
    let (expired, _) = console.db().create_invite(now_ms(), &old).unwrap();
    let (recover, _) = console
        .db()
        .create_recovery_invite(&account, now_ms(), DAY_MS, "")
        .unwrap();

    let list = console.list().await;
    let accounts = list["accounts"].as_array().unwrap();
    assert_eq!(accounts.len(), 2);
    let find = |id: &str| accounts.iter().find(|a| a["id"] == id).unwrap();
    let bare = find(&empty);
    assert_eq!(bare["name"], "empty");
    assert_eq!(bare["devices"], json!([]));
    assert_eq!(bare["last_seen_at"], Value::Null);
    assert_eq!(bare["has_recovery_key"], false);
    let full = find(&account);
    assert_eq!(full["relay_enabled"], true);
    assert_eq!(full["has_recovery_key"], true);
    assert_eq!(full["rows"], 0);
    assert!(full["created_at"].as_i64().unwrap() > 0);
    assert!(full["last_seen_at"].as_i64().unwrap() > 0);
    let devices = full["devices"].as_array().unwrap();
    let mut kinds: Vec<(&str, &str, &str)> = devices
        .iter()
        .map(|d| (text(&d["id"]), text(&d["name"]), text(&d["access"])))
        .collect();
    kinds.sort_by_key(|k| k.2);
    assert_eq!(
        kinds,
        [("devfull", "mac", "full"), (&*relay, "relay", "relay")]
    );
    for device in devices {
        assert!(device["connected_at"].as_i64().unwrap() > 0);
        assert!(device["last_seen_at"].as_i64().unwrap() > 0);
    }

    // 쓴 초대(`synced`)는 없다.
    let invites = list["invites"].as_array().unwrap();
    assert_eq!(invites.len(), 3, "{invites:?}");
    let find = |id: &str| invites.iter().find(|i| i["id"] == id).unwrap();
    assert_eq!(
        find(&open.id),
        &json!({ "id": open.id, "kind": "new", "account_name": "soon", "note": "memo",
            "relay_enabled": false, "recover_account_id": null,
            "expires_at": open.expires_at, "expired": false })
    );
    assert_eq!(find(&expired.id)["expired"], true);
    assert_eq!(find(&recover.id)["kind"], "recover");
    assert_eq!(find(&recover.id)["recover_account_id"], json!(account));
}

#[tokio::test]
async fn invites_are_made_and_deleted() {
    let console = console().await;
    let before = now_ms();
    for days in [1, 90] {
        let reply = console
            .ok(
                "/api/invites",
                json!({ "account_name": "home", "relay_enabled": false, "expires_in_days": days }),
            )
            .await;
        let link = assert_link(&reply);
        assert!(link.starts_with(&format!("{PUBLIC}{}", path::INVITE_LINK_PREFIX)));
        let expires = reply["expires_at"].as_i64().unwrap();
        assert!(expires >= before + days * DAY_MS && expires <= now_ms() + days * DAY_MS);
        let id = text(&reply["id"]);
        let stored = console.db().invites().unwrap();
        let stored = stored.iter().find(|i| i.id == id).unwrap();
        assert_eq!(stored.account_name, "home");
        assert!(!stored.relay_enabled);
    }

    let snapshot = console.snapshot();
    for days in [json!(0), json!(91)] {
        let body = json!({ "account_name": "x", "relay_enabled": true, "expires_in_days": days });
        assert_eq!(
            console.refused("/api/invites", body).await,
            (422, "bad_expiry".to_owned())
        );
    }
    let long = "x".repeat(65);
    for name in ["", "   ", "a\nb", &long] {
        let body = json!({ "account_name": name, "relay_enabled": true, "expires_in_days": 1 });
        assert_eq!(
            console.refused("/api/invites", body).await,
            (422, "bad_name".to_owned()),
            "{name:?}"
        );
    }
    assert_eq!(console.snapshot(), snapshot);

    let id = console.db().invites().unwrap()[0].id.clone();
    let delete = format!("/api/invites/{id}/delete");
    console.ok(&delete, json!({})).await;
    assert_eq!(console.db().invites().unwrap().len(), 1);
    assert_eq!(
        console.refused(&delete, json!({})).await,
        (404, "not_found".to_owned())
    );
}

#[tokio::test]
async fn accounts_are_made_and_changed() {
    let console = console().await;
    let reply = console
        .ok(
            "/api/accounts",
            json!({ "name": " home ", "relay_enabled": false }),
        )
        .await;
    let id = text(&reply["id"]).to_owned();
    let account = || console.db().accounts().unwrap().remove(0);
    assert_eq!(account().name, "home");
    assert!(!account().relay_enabled);
    assert_eq!(
        console
            .refused(
                "/api/accounts",
                json!({ "name": "", "relay_enabled": true })
            )
            .await,
        (422, "bad_name".to_owned())
    );
    assert_eq!(console.db().accounts().unwrap().len(), 1);

    let update = format!("/api/accounts/{id}/update");
    console.ok(&update, json!({ "relay_enabled": true })).await;
    assert_eq!(
        (account().name.as_str(), account().relay_enabled),
        ("home", true)
    );
    console.ok(&update, json!({ "name": "office" })).await;
    assert_eq!(
        (account().name.as_str(), account().relay_enabled),
        ("office", true)
    );
    console.ok(&update, json!({})).await;
    // 이름이 틀리면 함께 온 값도 바꾸지 않는다.
    assert_eq!(
        console
            .refused(&update, json!({ "name": "", "relay_enabled": false }))
            .await,
        (422, "bad_name".to_owned())
    );
    assert!(account().relay_enabled);
    for body in [
        json!({}),
        json!({ "name": "x" }),
        json!({ "relay_enabled": true }),
    ] {
        assert_eq!(
            console.refused("/api/accounts/nope/update", body).await,
            (404, "not_found".to_owned())
        );
    }
}

#[tokio::test]
async fn a_recovery_invite_needs_a_recovery_key() {
    let console = console().await;
    let (account, _) = console.synced("devfull");
    let make = format!("/api/accounts/{account}/recovery-invite");
    let body = json!({ "expires_in_days": 3 });
    let snapshot = console.snapshot();
    assert_eq!(
        console.refused(&make, body.clone()).await,
        (409, "no_recovery_key".to_owned())
    );
    assert_eq!(console.snapshot(), snapshot);
    console.set_recovery_key(&account, "devfull");
    assert_eq!(
        console
            .refused(&make, json!({ "expires_in_days": 0 }))
            .await,
        (422, "bad_expiry".to_owned())
    );
    assert_eq!(
        console
            .refused("/api/accounts/nope/recovery-invite", body.clone())
            .await,
        (404, "not_found".to_owned())
    );
    let link = assert_link(&console.ok(&make, body).await);
    assert!(link.starts_with(&format!("{PUBLIC}{}", path::RECOVER_LINK_PREFIX)));
    let invite = console.db().invites().unwrap().pop().unwrap();
    assert_eq!(invite.recover_account_id, Some(account));
    assert_eq!(invite.expires_at - invite.created_at, 3 * DAY_MS);
}

#[tokio::test]
async fn deleting_an_account_needs_its_name() {
    let console = console().await;
    let account = console.account("home");
    console.relay_device(&account);
    let delete = format!("/api/accounts/{account}/delete");
    let snapshot = console.snapshot();
    for name in ["Home", "hom", ""] {
        assert_eq!(
            console
                .refused(&delete, json!({ "confirm_name": name }))
                .await,
            (422, "name_mismatch".to_owned())
        );
    }
    assert_eq!(console.snapshot(), snapshot);
    console.ok(&delete, json!({ "confirm_name": "home" })).await;
    assert!(console.db().accounts().unwrap().is_empty());
    assert!(console.db().all_devices(None).unwrap().is_empty());
    assert_eq!(
        console
            .refused(&delete, json!({ "confirm_name": "home" }))
            .await,
        (404, "not_found".to_owned())
    );
}

#[tokio::test]
async fn relay_devices_are_made_even_when_relay_is_off() {
    let console = console().await;
    let account = console.db().create_account("off", false, 1).unwrap();
    let make = format!("/api/accounts/{account}/relay-devices");
    let reply = console.ok(&make, json!({ "name": "phone" })).await;
    let uri = ConnectUri::parse(&assert_link(&reply)).unwrap();
    assert_eq!(uri.base_url, PUBLIC);
    let devices = console.db().all_devices(Some(&account)).unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].id, text(&reply["device_id"]));
    assert_eq!(devices[0].access, Access::Relay);
    // 화면은 목록의 이 값으로 「릴레이가 꺼져 있다」를 안다.
    assert_eq!(console.list().await["accounts"][0]["relay_enabled"], false);
    assert_eq!(
        console.refused(&make, json!({ "name": "" })).await,
        (422, "bad_name".to_owned())
    );
    assert_eq!(
        console
            .refused("/api/accounts/nope/relay-devices", json!({ "name": "p" }))
            .await,
        (404, "not_found".to_owned())
    );
    assert_eq!(console.db().all_devices(None).unwrap().len(), 1);
}

#[tokio::test]
async fn only_relay_devices_move() {
    let console = console().await;
    let (from, _) = console.synced("devfull");
    let to = console.account("to");
    let (relay, _) = console.relay_device(&from);
    let snapshot = console.snapshot();
    let body = json!({ "to_account": to });
    assert_eq!(
        console
            .refused(
                &format!("/api/accounts/{from}/devices/devfull/move"),
                body.clone()
            )
            .await,
        (422, "not_relay_device".to_owned())
    );
    // 다른 계정의 기기 ID.
    assert_eq!(
        console
            .refused(
                &format!("/api/accounts/{to}/devices/{relay}/move"),
                body.clone()
            )
            .await,
        (404, "not_found".to_owned())
    );
    let path = format!("/api/accounts/{from}/devices/{relay}/move");
    assert_eq!(
        console
            .refused(&path, json!({ "to_account": "이름-카나리아-to" }))
            .await,
        (404, "not_found".to_owned())
    );
    assert_eq!(console.snapshot(), snapshot);
    // 거절한 요청의 본문 값은 감사 줄에 남지 않는다.
    assert!(!log_text().contains("카나리아-to"), "{}", log_text());
    console.ok(&path, body).await;
    let moved = console.db().all_devices(Some(&to)).unwrap();
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].id, relay);
}

#[tokio::test]
async fn revoking_says_whether_to_rotate_the_key() {
    let console = console().await;
    let (account, _) = console.synced("devfull");
    let other = console.account("other");
    let (relay, _) = console.relay_device(&account);
    let snapshot = console.snapshot();
    for device in ["devfull", relay.as_str()] {
        let path = format!("/api/accounts/{other}/devices/{device}/revoke");
        assert_eq!(
            console.refused(&path, json!({})).await,
            (404, "not_found".to_owned())
        );
    }
    assert_eq!(console.snapshot(), snapshot);
    for (device, advised) in [("devfull", true), (relay.as_str(), false)] {
        let path = format!("/api/accounts/{account}/devices/{device}/revoke");
        let reply = console.ok(&path, json!({})).await;
        assert_eq!(
            reply,
            json!({ "key_rotation_advised": advised }),
            "{device}"
        );
        // 이미 해제한 기기.
        assert_eq!(
            console.refused(&path, json!({})).await,
            (404, "not_found".to_owned())
        );
    }
    assert!(
        console
            .db()
            .all_devices(Some(&account))
            .unwrap()
            .iter()
            .all(|d| d.revoked_at.is_some())
    );
}

/// 기기 ID 는 계정 안에서만 유일하다(동기화 기기는 제 ID 를 정해 보낸다).
#[tokio::test]
async fn the_same_device_id_in_two_accounts_is_told_apart() {
    let console = console().await;
    let other = console.account("other");
    let (id, _) = console.relay_device(&other);
    let (account, _) = console.synced(&id);
    let path = format!("/api/accounts/{account}/devices/{id}/revoke");
    let reply = console.ok(&path, json!({})).await;
    assert_eq!(reply, json!({ "key_rotation_advised": true }));
    let kept = console.db().all_devices(Some(&other)).unwrap();
    assert_eq!(kept[0].revoked_at, None);
}

#[tokio::test]
async fn links_need_a_public_url() {
    for url in [None, Some("example.com"), Some("  ")] {
        let console = console_with(url).await;
        let (account, _) = console.synced("devfull");
        console.set_recovery_key(&account, "devfull");
        let snapshot = console.snapshot();
        for (path, body) in [
            (
                "/api/invites".to_owned(),
                json!({ "account_name": "a", "relay_enabled": true, "expires_in_days": 1 }),
            ),
            (
                format!("/api/accounts/{account}/recovery-invite"),
                json!({ "expires_in_days": 1 }),
            ),
            (
                format!("/api/accounts/{account}/relay-devices"),
                json!({ "name": "p" }),
            ),
        ] {
            assert_eq!(
                console.refused(&path, body).await,
                (409, "no_public_url".to_owned()),
                "{url:?} {path}"
            );
        }
        assert_eq!(console.snapshot(), snapshot, "{url:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_made_in_the_console_connects_a_real_client() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    // 끝의 `/` 는 링크에 겹쳐 남지 않는다.
    let console = console_with(Some(&format!("{url}/"))).await;
    let router = console.server.device_router();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let reply = console
        .ok(
            "/api/invites",
            json!({ "account_name": "home", "relay_enabled": true, "expires_in_days": 1 }),
        )
        .await;
    let (server, code) = parse_invite_link(text(&reply["link"])).unwrap();
    assert_eq!(server, url);
    let anonymous = HttpTransport::new(&server).unwrap();
    let connected = anonymous
        .connect_invite(&code, "deva", "mac")
        .await
        .unwrap();
    let transport = anonymous.with_device_token(connected.device_token);
    assert_eq!(transport.devices().await.unwrap().devices.len(), 1);
    transport.put_recovery_key(&wrapped()).await.unwrap();

    let account = connected.account_id;
    let reply = console
        .ok(
            &format!("/api/accounts/{account}/recovery-invite"),
            json!({ "expires_in_days": 1 }),
        )
        .await;
    let (server, code) = parse_recovery_link(text(&reply["link"])).unwrap();
    let recovered = HttpTransport::new(&server)
        .unwrap()
        .connect_recover(&code, "devb", "new mac")
        .await
        .unwrap();
    assert_eq!(recovered.account_id, account);

    let reply = console
        .ok(
            &format!("/api/accounts/{account}/relay-devices"),
            json!({ "name": "phone" }),
        )
        .await;
    let uri = ConnectUri::parse(text(&reply["link"])).unwrap();
    let info = reqwest::Client::new()
        .get(format!("{}/v1/info", uri.base_url))
        .bearer_auth(&uri.token)
        .send()
        .await
        .unwrap();
    assert_eq!(info.status().as_u16(), 200);
}

/// 만든 링크에서 비밀만 뗀다.
fn secret_of(link: &str) -> String {
    match ConnectUri::parse(link) {
        Ok(uri) => uri.token,
        Err(_) => link.rsplit('/').next().unwrap().to_owned(),
    }
}

#[tokio::test]
async fn secrets_never_come_back() {
    let console = console().await;
    let (account, device_token) = console.synced("devfull");
    console.set_recovery_key(&account, "devfull");
    let mut secrets = vec![device_token];
    let invite = json!({ "account_name": "a", "relay_enabled": true, "expires_in_days": 1 });
    for (path, body) in [
        ("/api/invites".to_owned(), invite),
        (
            format!("/api/accounts/{account}/recovery-invite"),
            json!({ "expires_in_days": 1 }),
        ),
        (
            format!("/api/accounts/{account}/relay-devices"),
            json!({ "name": "p" }),
        ),
    ] {
        let link = text(&console.ok(&path, body).await["link"]).to_owned();
        let secret = secret_of(&link);
        assert!(secret.len() >= 16, "{secret}");
        secrets.push(secret);
    }
    let mut replies = vec![console.list().await];
    let (_, overview) = console
        .send("GET", "/api/overview", &console.cookie, Value::Null)
        .await;
    replies.push(overview);
    for (path, body) in [
        ("/api/invites/nope/delete".to_owned(), json!({})),
        (
            format!("/api/accounts/{account}/delete"),
            json!({ "confirm_name": "no" }),
        ),
        (
            format!("/api/accounts/{account}/devices/devfull/move"),
            json!({ "to_account": account }),
        ),
    ] {
        replies.push(console.post(&path, body).await.1);
    }
    let seen = format!("{}{}", json!(replies), log_text());
    for secret in &secrets {
        assert!(!seen.contains(secret), "{secret}");
    }
}

#[tokio::test]
async fn names_do_not_reach_the_log() {
    let console = console().await;
    let reply = console
        .ok(
            "/api/accounts",
            json!({ "name": "NAME-CANARY", "relay_enabled": true }),
        )
        .await;
    let id = text(&reply["id"]).to_owned();
    console
        .ok(
            "/api/invites",
            json!({ "account_name": "INVITE-CANARY", "relay_enabled": true, "expires_in_days": 1 }),
        )
        .await;
    console
        .ok(
            &format!("/api/accounts/{id}/update"),
            json!({ "name": "RENAME-CANARY" }),
        )
        .await;
    console
        .ok(
            &format!("/api/accounts/{id}/relay-devices"),
            json!({ "name": "DEVICE-CANARY" }),
        )
        .await;
    let delete = format!("/api/accounts/{id}/delete");
    console
        .refused(&delete, json!({ "confirm_name": "CONFIRM-CANARY" }))
        .await;
    console
        .ok(&delete, json!({ "confirm_name": "RENAME-CANARY" }))
        .await;
    let log = log_text();
    assert!(!log.contains("CANARY"), "{log}");
    assert!(!log.contains(PUBLIC), "{log}");
}

#[tokio::test]
async fn changes_are_audited_with_ids_and_results() {
    let console = console().await;
    let invite = console
        .ok(
            "/api/invites",
            json!({ "account_name": "a", "relay_enabled": true, "expires_in_days": 1 }),
        )
        .await;
    let invite = text(&invite["id"]).to_owned();
    console
        .ok(&format!("/api/invites/{invite}/delete"), json!({}))
        .await;
    let (account, _) = console.synced("devaudit");
    console.set_recovery_key(&account, "devaudit");
    let made = console
        .ok(
            "/api/accounts",
            json!({ "name": "b", "relay_enabled": true }),
        )
        .await;
    let made = text(&made["id"]).to_owned();
    let base = format!("/api/accounts/{account}");
    console
        .ok(&format!("{base}/update"), json!({ "relay_enabled": true }))
        .await;
    console
        .ok(
            &format!("{base}/recovery-invite"),
            json!({ "expires_in_days": 1 }),
        )
        .await;
    let bad = with_limit("tokens", json!(-1));
    console.refused(&format!("{base}/limits"), bad).await;
    console.ok(&format!("{base}/limits"), no_limits()).await;
    let device = console
        .ok(&format!("{base}/relay-devices"), json!({ "name": "p" }))
        .await;
    let device = text(&device["device_id"]).to_owned();
    console
        .ok(
            &format!("{base}/devices/{device}/move"),
            json!({ "to_account": made }),
        )
        .await;
    console
        .ok(
            &format!("/api/accounts/{made}/devices/{device}/revoke"),
            json!({}),
        )
        .await;
    let created = format!("{account}/{device}");
    let moved = format!("{account}/{device}>{made}");
    let revoked = format!("{made}/{device}");
    console
        .refused(&format!("{base}/delete"), json!({ "confirm_name": "no" }))
        .await;
    console
        .ok(
            &format!("{base}/delete"),
            json!({ "confirm_name": "synced" }),
        )
        .await;

    let log = log_text();
    for (action, id, ok) in [
        ("invite_create", &invite, true),
        ("invite_delete", &invite, true),
        ("account_create", &made, true),
        ("account_update", &account, true),
        ("recovery_invite_create", &account, true),
        ("account_limits", &account, false),
        ("account_limits", &account, true),
        ("relay_device_create", &created, true),
        ("device_move", &moved, true),
        ("device_revoke", &revoked, true),
        ("account_delete", &account, false),
        ("account_delete", &account, true),
    ] {
        let found = log.lines().any(|l| {
            l.contains(&format!("action=\"{action}\""))
                && l.contains(&format!("id=\"{id}\""))
                && l.contains(&format!("ok={ok}"))
        });
        assert!(found, "{action} {id} {ok}: {log}");
    }
}

/// 요청이 끊겨 핸들러가 버려져도, 시작한 일은 끝까지 가고 감사 줄도 남는다. 다른 연결이 쓰기 잠금을 쥐어 일을
/// 붙잡아 두고 그사이에 요청을 버린다.
#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_request_is_still_audited() {
    let console = console().await;
    let account = console.account("drop");
    let other = console.account("other");
    let doomed = console.account("doomed");
    let (moving, _) = console.relay_device(&account);
    let (revoking, _) = console.relay_device(&account);
    let (synced, _) = console.synced("devdrop");
    console.set_recovery_key(&synced, "devdrop");
    let new = NewInvite {
        account_name: "i",
        note: "",
        relay_enabled: true,
        ttl_ms: DAY_MS,
    };
    let (invite, _) = console.db().create_invite(now_ms(), &new).unwrap();
    let database = console._dir.path().join("server.db");

    let base = format!("/api/accounts/{account}");
    let cases = [
        (
            "/api/invites".to_owned(),
            json!({ "account_name": "n", "relay_enabled": true, "expires_in_days": 1 }),
            "invite_create",
            None,
        ),
        (
            format!("/api/invites/{}/delete", invite.id),
            json!({}),
            "invite_delete",
            Some(invite.id.clone()),
        ),
        (
            "/api/accounts".to_owned(),
            json!({ "name": "n", "relay_enabled": true }),
            "account_create",
            None,
        ),
        (
            format!("{base}/update"),
            json!({ "name": "renamed" }),
            "account_update",
            Some(account.clone()),
        ),
        (
            format!("/api/accounts/{synced}/recovery-invite"),
            json!({ "expires_in_days": 1 }),
            "recovery_invite_create",
            Some(synced.clone()),
        ),
        (
            format!("{base}/limits"),
            no_limits(),
            "account_limits",
            Some(account.clone()),
        ),
        (
            format!("{base}/relay-devices"),
            json!({ "name": "p" }),
            "relay_device_create",
            Some(format!("{account}/")),
        ),
        (
            format!("{base}/devices/{moving}/move"),
            json!({ "to_account": other }),
            "device_move",
            Some(format!("{account}/{moving}>{other}")),
        ),
        (
            format!("{base}/devices/{revoking}/revoke"),
            json!({}),
            "device_revoke",
            Some(format!("{account}/{revoking}")),
        ),
        (
            format!("/api/accounts/{doomed}/delete"),
            json!({ "confirm_name": "doomed" }),
            "account_delete",
            Some(doomed.clone()),
        ),
    ];
    for (path, body, action, target) in cases {
        // 만드는 일의 대상은 만든 뒤에야 알아, 이 시험만 쓰는 이름으로 DB 에서 찾는다. 다른 시험의 줄을 세면
        // 일이 끝나기 전에 다음 경우로 넘어간다.
        let audited = || {
            let target = target.clone().or_else(|| match action {
                "invite_create" => {
                    let invites = console.db().invites().unwrap();
                    invites
                        .into_iter()
                        .find(|i| i.account_name == "n")
                        .map(|i| i.id)
                }
                _ => {
                    let accounts = console.db().accounts().unwrap();
                    accounts.into_iter().find(|a| a.name == "n").map(|a| a.id)
                }
            });
            let Some(target) = target else {
                return 0;
            };
            let action = format!("action=\"{action}\"");
            let target = format!("id=\"{target}");
            log_text()
                .lines()
                .filter(|l| l.contains(&action) && l.contains(&target) && l.contains("ok=true"))
                .count()
        };
        let before = audited();
        let lock = rusqlite::Connection::open(&database).unwrap();
        lock.execute_batch("BEGIN IMMEDIATE").unwrap();
        let sent = console
            .router
            .clone()
            .oneshot(request("POST", &path, &console.cookie, &body));
        let dropped = tokio::time::timeout(Duration::from_secs(1), sent).await;
        assert!(dropped.is_err(), "{path}: answered while locked");
        lock.execute_batch("COMMIT").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while audited() == before && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(audited() > before, "{action} {target:?}: {}", log_text());
    }
}

/// 모르는 칸은 거절한다. 화면의 오타가 「저장됨」으로 보이면 안 된다.
#[tokio::test]
async fn unknown_fields_are_refused() {
    let console = console().await;
    let account = console.account("a");
    let (device, _) = console.relay_device(&account);
    let (synced, _) = console.synced("devfull");
    console.set_recovery_key(&synced, "devfull");
    let before = console.snapshot();
    let base = format!("/api/accounts/{account}");
    for (path, mut body) in [
        (
            "/api/invites".to_owned(),
            json!({ "account_name": "b", "relay_enabled": true, "expires_in_days": 1 }),
        ),
        ("/api/invites/x/delete".to_owned(), json!({})),
        (
            "/api/accounts".to_owned(),
            json!({ "name": "b", "relay_enabled": true }),
        ),
        (format!("{base}/update"), json!({})),
        (
            format!("/api/accounts/{synced}/recovery-invite"),
            json!({ "expires_in_days": 1 }),
        ),
        (format!("{base}/delete"), json!({ "confirm_name": "a" })),
        (format!("{base}/limits"), no_limits()),
        (format!("{base}/relay-devices"), json!({ "name": "p" })),
        (
            format!("{base}/devices/{device}/move"),
            json!({ "to_account": synced }),
        ),
        (format!("{base}/devices/{device}/revoke"), json!({})),
        ("/api/logout".to_owned(), json!({})),
        ("/api/login".to_owned(), json!({ "key": "k" })),
    ] {
        body["relay_enable"] = json!(false);
        assert_eq!(
            console.refused(&path, body).await,
            (400, "bad_request".to_owned()),
            "{path}"
        );
    }
    assert_eq!(console.snapshot(), before);
    // 로그아웃이 거절됐으니 로그인은 그대로다.
    console.list().await;
}

/// 꺼진 역할의 링크는 기기에서 404 라 만들지 않는다.
#[tokio::test]
async fn links_need_their_role() {
    let invite = json!({ "account_name": "b", "relay_enabled": true, "expires_in_days": 1 });
    let off = (409, "role_off".to_owned());
    for (roles, sync, relay) in [("sync", true, false), ("relay", false, true)] {
        let console = console_of(Some(PUBLIC), roles).await;
        let (account, _) = console.synced("devfull");
        console.set_recovery_key(&account, "devfull");
        let before = console.snapshot();
        let recovery = format!("/api/accounts/{account}/recovery-invite");
        let device = format!("/api/accounts/{account}/relay-devices");
        for (path, body, on) in [
            ("/api/invites", invite.clone(), sync),
            (&recovery, json!({ "expires_in_days": 1 }), sync),
            (&device, json!({ "name": "p" }), relay),
        ] {
            if !on {
                assert_eq!(console.refused(path, body).await, off, "{roles} {path}");
            }
        }
        assert_eq!(console.snapshot(), before, "{roles}");
        if sync {
            console.ok("/api/invites", invite.clone()).await;
            console.ok(&recovery, json!({ "expires_in_days": 1 })).await;
        }
        if relay {
            console.ok(&device, json!({ "name": "p" })).await;
        }
    }
}

/// 명령도 콘솔과 같은 기간 검사를 쓴다.
#[test]
fn the_command_takes_the_same_expiry_range() {
    let dir = tempfile::tempdir().unwrap();
    let run = |days: &str| {
        Command::new(env!("CARGO_BIN_EXE_talkloft-server"))
            .env_remove("TALKLOFT_PUBLIC_URL")
            .arg("--data-dir")
            .arg(dir.path())
            .args(["invite", "create", "--expires-in-days", days])
            .output()
            .unwrap()
    };
    for days in ["0", "91"] {
        let output = run(days);
        assert!(!output.status.success(), "{days}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains("1 to 90"), "{error}");
    }
    assert!(
        Db::open_in(dir.path())
            .unwrap()
            .invites()
            .unwrap()
            .is_empty()
    );
    assert!(run("90").status.success());
}

/// `(계정, 기기, 날, 음성 ms, 알린 토큰, 추정 토큰)` 을 적는다.
fn record(db: &Db, rows: &[(&str, &str, &str, u64, u64, u64)]) {
    let mut batch = UsageBatch::default();
    for (account, device, day, audio_ms, told, estimated) in rows {
        let key = DayKey {
            account: (*account).to_owned(),
            device: (*device).to_owned(),
            day: (*day).to_owned(),
        };
        let counts = UsageCounts {
            audio_ms: *audio_ms,
            tokens: TokenCounts {
                input: *told,
                output: 1,
                estimated_input: *estimated,
                estimated_output: 0,
            },
            ..UsageCounts::default()
        };
        batch.days.insert(key, counts);
    }
    db.add_usage(&batch).unwrap();
}

#[tokio::test]
async fn usage_is_told_by_device_and_account_for_this_month() {
    let console = console().await;
    let (account, _) = console.synced("devfull");
    let other = console.account("other");
    let idle = console.account("idle");
    let (relay, _) = console.relay_device(&account);
    let (revoked, _) = console.relay_device(&account);
    let (moved, _) = console.relay_device(&account);
    let first = talkloft_server::usage::today().first_of_month();
    let day = first.to_string();
    let today = talkloft_server::usage::today().to_string();
    let last_month = first.yesterday().unwrap().to_string();
    record(
        console.db(),
        &[
            (&account, "devfull", &day, 1_000, 10, 0),
            (&account, "devfull", &last_month, 500_000, 9_000, 0),
            (&account, &relay, &today, 200, 20, 5),
            (&account, &revoked, &day, 30, 0, 0),
            (&account, &moved, &day, 4, 0, 0),
        ],
    );
    console.db().revoke(&account, &revoked, now_ms()).unwrap();
    console
        .db()
        .move_relay_device(&account, &moved, &other)
        .unwrap();
    record(console.db(), &[(&other, &moved, &day, 7, 0, 0)]);

    let list = console.list().await;
    let next = first.last_of_month().tomorrow().unwrap();
    let next = next.to_zoned(jiff::tz::TimeZone::UTC).unwrap();
    assert_eq!(list["resets_at"], next.timestamp().as_millisecond());
    let find = |id: &str| {
        let accounts = list["accounts"].as_array().unwrap();
        accounts.iter().find(|a| a["id"] == id).unwrap()
    };
    let used = |audio_ms: u64, tokens: u64, estimated: u64| json!({ "audio_ms": audio_ms, "tokens": tokens, "estimated_tokens": estimated });
    let device = |account: &str, id: &str| {
        let devices = find(account)["devices"].as_array().unwrap();
        devices.iter().find(|d| d["id"] == id).unwrap()["usage"].clone()
    };
    assert_eq!(device(&account, "devfull"), used(1_000, 11, 0));
    assert_eq!(device(&account, &relay), used(200, 26, 5));
    let mut whole = used(1_234, 39, 5);
    whole["gone"] = used(34, 2, 0);
    assert_eq!(find(&account)["usage"], whole);
    // 옮긴 기기의 새 몫은 새 계정의 것이다.
    assert_eq!(device(&other, &moved), used(7, 1, 0));
    assert_eq!(find(&other)["usage"]["gone"], used(0, 0, 0));
    let mut nothing = used(0, 0, 0);
    nothing["gone"] = used(0, 0, 0);
    assert_eq!(find(&idle)["usage"], nothing);
    assert_eq!(find(&idle)["limits"], json!({}));
}

#[tokio::test]
async fn limits_are_set_and_removed() {
    let console = console().await;
    let account = console.account("a");
    let path = format!("/api/accounts/{account}/limits");
    let limits = async || console.list().await["accounts"][0]["limits"].clone();
    assert_eq!(limits().await, json!({}));

    let all = json!({ "audio_ms": 108_000_000, "tokens": 0, "concurrent": 2,
        "storage_bytes": 200_000_000, "devices": 5, "requests_per_minute": 300 });
    console.ok(&path, all.clone()).await;
    assert_eq!(limits().await, all);
    // 명령과 받아쓰기의 길이 같은 값을 본다.
    let seen = console.db().limits(&account).unwrap();
    assert_eq!(seen.audio_ms, Some(108_000_000));
    assert_eq!(seen.get(LimitKind::Tokens), Some(0));

    console.ok(&path, with_limit("devices", json!(3))).await;
    assert_eq!(limits().await, json!({ "devices": 3 }));

    let missing = console.refused("/api/accounts/nope/limits", no_limits());
    assert_eq!(missing.await, (404, "not_found".to_owned()));
}

/// 빠진 칸을 제한 없음으로 읽으면 그 한도가 지워진다.
#[tokio::test]
async fn a_missing_or_bad_limit_changes_nothing() {
    let console = console().await;
    let account = console.account("a");
    let path = format!("/api/accounts/{account}/limits");
    console.ok(&path, with_limit("tokens", json!(7))).await;
    let before = console.snapshot();
    for kind in LimitKind::ALL {
        let mut body = no_limits();
        body.as_object_mut().unwrap().remove(kind.name()).unwrap();
        assert_eq!(
            console.refused(&path, body).await,
            (400, "bad_request".to_owned()),
            "{}",
            kind.name()
        );
        for bad in [
            json!(-1),
            json!(1.5),
            json!("7"),
            json!(true),
            json!(u64::MAX),
        ] {
            assert_eq!(
                console
                    .refused(&path, with_limit(kind.name(), bad.clone()))
                    .await,
                (422, "bad_limit".to_owned()),
                "{} {bad}",
                kind.name()
            );
        }
    }
    assert_eq!(console.refused(&path, json!({})).await.0, 400);
    assert_eq!(console.snapshot(), before);
}

/// 이미 쓴 양보다 낮춰도 받고, 저장된 것은 그대로다.
#[tokio::test]
async fn lowering_a_limit_keeps_what_is_stored() {
    let console = console().await;
    let (account, _) = console.synced("devfull");
    let who = Authed {
        account_id: account.clone(),
        device_id: "devfull".to_owned(),
    };
    let push: Vec<talkloft_sync_proto::PushRow> =
        serde_json::from_value(json!([{ "base_seq": null, "envelope": {
        "row_id": "r1", "collection": "profile", "key_version": 1,
        "nonce": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", "ciphertext": "Y2lwaGVy" } }]))
        .unwrap();
    console.db().push(&who, push).unwrap();
    let read = async || {
        let account = console.list().await["accounts"][0].clone();
        (
            account["rows"].clone(),
            account["storage_bytes"].as_u64().unwrap(),
        )
    };
    let before = read().await;
    assert_eq!(before.0, 1);
    assert!(before.1 > 1, "{before:?}");
    let path = format!("/api/accounts/{account}/limits");
    console
        .ok(&path, with_limit("storage_bytes", json!(1)))
        .await;
    assert_eq!(read().await, before);
}

/// 한도의 값은 감사 줄에도 다른 로그에도 없다.
#[tokio::test]
async fn limit_values_do_not_reach_the_log() {
    let console = console().await;
    let account = console.account("a");
    let path = format!("/api/accounts/{account}/limits");
    let body = with_limit("tokens", json!(918_273_645_u64));
    console.ok(&path, body).await;
    let bad = with_limit("tokens", json!(-918_273_646_i64));
    assert_eq!(console.refused(&path, bad).await.0, 422);
    // 모르는 칸 때문에 본문을 읽지 못한 요청도 값을 되읊지 않는다.
    let mut unknown = with_limit("tokens", json!(918_273_647_u64));
    unknown["x"] = json!(1);
    assert_eq!(console.refused(&path, unknown).await.0, 400);
    console.list().await;
    let log = log_text();
    assert!(!log.contains("91827364"), "{log}");
}
