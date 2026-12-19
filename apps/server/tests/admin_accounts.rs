//! 콘솔의 계정·초대·기기 API(D-91 「관리자 콘솔」). 만든 링크는 실제 클라이언트와 기기 포트로 확인한다.

mod support;

use std::process::Command;
use std::sync::{Arc, Mutex, Once};

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use serde_json::{Value, json};
use talkloft_relay_proto::ConnectUri;
use talkloft_server::{AdminOptions, Server, admin};
use talkloft_sync::{HttpTransport, parse_invite_link, parse_recovery_link};
use talkloft_sync_proto::{WrappedKey, path};
use talkloft_sync_server::db::{Access, Authed, NewInvite};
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
    capture_log();
    let dir = tempfile::tempdir().unwrap();
    let mut options = support::options(dir.path(), "sync,relay");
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
            "{:?}{:?}{:?}",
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
            .refused(&path, json!({ "to_account": "nope" }))
            .await,
        (404, "not_found".to_owned())
    );
    assert_eq!(console.snapshot(), snapshot);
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
        ("relay_device_create", &device, true),
        ("device_move", &device, true),
        ("device_revoke", &device, true),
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
