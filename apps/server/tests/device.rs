//! 기기 주소 하나(D-91 「서버 하나」): 두 서버의 주소가 함께 열리고, 기기 토큰 하나가 둘에 통하며, 해제하면 둘 다
//! 끊긴다. 실제 서버를 루프백 임의 포트에 띄워 HTTP 로 본다.

mod support;

use serde_json::{Value, json};
use support::relay::Served;
use talkloft_relay_proto::path as relay_path;
use talkloft_server::Server;
use talkloft_sync_proto::{MAX_SMALL_BODY_BYTES, PROTOCOL_VERSION, path as sync_path};
use talkloft_sync_server::Db;
use talkloft_sync_server::db::NewInvite;

const SYNC_PATHS: [&str; 8] = [
    sync_path::PUSH,
    sync_path::PULL,
    sync_path::DEVICES,
    sync_path::LINK_TOKEN,
    sync_path::REVOKE_DEVICE,
    sync_path::RECOVERY_KEY,
    sync_path::RECOVERY_KEY_GET,
    sync_path::KEY_ROTATE,
];

struct Running {
    served: Served,
    db: std::sync::Arc<Db>,
    _dir: tempfile::TempDir,
}

fn start(roles: &'static str) -> Running {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_owned();
    let (tx, rx) = std::sync::mpsc::channel();
    let served = Served::start(move || {
        let server: Server = support::open(&data, roles);
        tx.send(server.db.clone()).unwrap();
        server.device_router()
    });
    let db = rx.recv().unwrap();
    Running {
        served,
        db,
        _dir: dir,
    }
}

/// 새 계정의 `full` 기기: (계정 ID, 토큰).
fn full_device(db: &Db, device_id: &str) -> (String, String) {
    let now = talkloft_sync_server::now_ms();
    let invite = NewInvite {
        account_name: "",
        note: "",
        relay_enabled: true,
        ttl_ms: 60_000,
    };
    let (_, code) = db.create_invite(now, &invite).unwrap();
    let connected = db.redeem_invite(&code, device_id, "Mac", now).unwrap();
    (connected.account_id, connected.device_token)
}

async fn get(running: &Running, path: &str, token: Option<&str>) -> (u16, String) {
    let mut request = reqwest::Client::new().get(format!("{}{path}", running.served.url));
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let response = request.send().await.unwrap();
    (response.status().as_u16(), response.text().await.unwrap())
}

async fn post(running: &Running, path: &str, token: Option<&str>, body: Vec<u8>) -> (u16, String) {
    let mut request = reqwest::Client::new()
        .post(format!("{}{path}", running.served.url))
        .header("content-type", "application/json")
        .body(body);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let response = request.send().await.unwrap();
    (response.status().as_u16(), response.text().await.unwrap())
}

fn empty() -> Vec<u8> {
    serde_json::to_vec(&json!({ "protocol": PROTOCOL_VERSION })).unwrap()
}

#[tokio::test]
async fn one_token_works_for_both_and_revoking_stops_both() {
    let running = start("sync,relay");
    let (account, token) = full_device(&running.db, "DEV1");
    let t = Some(token.as_str());
    assert_eq!(post(&running, sync_path::DEVICES, t, empty()).await.0, 200);
    assert_eq!(get(&running, relay_path::INFO, t).await.0, 200);

    running
        .db
        .revoke(&account, "DEV1", talkloft_sync_server::now_ms())
        .unwrap();
    assert_eq!(post(&running, sync_path::DEVICES, t, empty()).await.0, 401);
    assert_eq!(get(&running, relay_path::INFO, t).await.0, 401);
}

#[tokio::test]
async fn a_relay_device_gets_401_from_every_sync_path() {
    let running = start("sync,relay");
    let now = talkloft_sync_server::now_ms();
    let account = running.db.create_account("phones", true, now).unwrap();
    let (_, token) = running
        .db
        .create_relay_device(&account, "phone", now)
        .unwrap();
    let t = Some(token.as_str());
    assert_eq!(get(&running, relay_path::INFO, t).await.0, 200);
    for path in SYNC_PATHS {
        let (status, body) = post(&running, path, t, empty()).await;
        assert_eq!(status, 401, "{path}: {body}");
    }
}

#[tokio::test]
async fn a_role_that_is_off_is_404() {
    // 둘 다 켜면 릴레이의 주소는 릴레이가 답한다(토큰이 없어 401).
    let both = start("sync,relay");
    for path in [relay_path::INFO, "/v1/models"] {
        let (status, body) = get(&both, path, None).await;
        assert_eq!(status, 401, "{path}: {body}");
        assert!(body.contains("relay token"), "{path}: {body}");
    }
    for path in [
        relay_path::SESSIONS,
        "/v1/audio/transcriptions",
        "/v1/chat/completions",
    ] {
        let (status, body) = post(&both, path, None, empty()).await;
        assert_eq!(status, 401, "{path}: {body}");
        assert!(body.contains("relay token"), "{path}: {body}");
    }

    let sync = start("sync");
    let (_, token) = full_device(&sync.db, "DEV1");
    let (status, body) = get(&sync, relay_path::INFO, Some(&token)).await;
    assert_eq!(status, 404, "{body}");
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["error"], "not_found");
    let open = post(&sync, relay_path::SESSIONS, Some(&token), empty()).await;
    assert_eq!(open.0, 404);

    let relay = start("relay");
    let (_, token) = full_device(&relay.db, "DEV1");
    assert_eq!(get(&relay, relay_path::INFO, Some(&token)).await.0, 200);
    let push = post(&relay, sync_path::PUSH, Some(&token), empty()).await;
    assert_eq!(push.0, 404);
    assert_eq!(get(&relay, "/invite/x", None).await.0, 404);

    for running in [&both, &sync, &relay] {
        let health = get(running, sync_path::HEALTH, None).await;
        assert_eq!(health, (200, "ok".to_owned()));
    }
}

#[tokio::test]
async fn health_and_ready_answer_for_every_role() {
    for roles in ["sync,relay", "sync", "relay"] {
        let running = start(roles);
        for (path, status, checks) in [
            ("/health", "ok", Value::Null),
            (
                "/ready",
                "ready",
                json!({ "database": "ok", "migrations": "ok" }),
            ),
        ] {
            let (code, body) = get(&running, path, None).await;
            assert_eq!(code, 200, "{roles} {path}: {body}");
            let body: Value = serde_json::from_str(&body).unwrap();
            assert_eq!(body["status"], status);
            assert_eq!(body["checks"], checks);
        }
        assert_eq!(post(&running, "/health", None, empty()).await.0, 405);
    }
}

/// 릴레이 설정이 틀려도 동기화는 돌므로 준비된 것이다. DB 가 옛 판이거나 읽히지 않으면 아니다.
#[tokio::test]
async fn ready_follows_the_database_and_not_the_relay() {
    let dir = tempfile::tempdir().unwrap();
    support::write_relay_yaml(dir.path(), "stt: [");
    let data = dir.path().to_owned();
    let served = Served::start(move || support::open(&data, "sync,relay").device_router());
    let ready = || async {
        let response = reqwest::get(format!("{}/ready", served.url)).await.unwrap();
        let kind = response.headers()["content-type"]
            .to_str()
            .unwrap()
            .to_owned();
        let code = response.status().as_u16();
        let body: Value = response.json().await.unwrap();
        (code, kind, body)
    };
    assert_eq!(ready().await.0, 200);

    let path = dir.path().join("server.db");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.pragma_update(None, "user_version", 1).unwrap();
    let (code, kind, body) = ready().await;
    assert_eq!((code, kind.as_str()), (503, "application/problem+json"));
    assert_eq!(body["code"], "unavailable");
    let checks = json!({ "database": "ok", "migrations": "failed" });
    assert_eq!(body["checks"], checks);

    db.execute_batch("ALTER TABLE account RENAME TO gone")
        .unwrap();
    let (code, _, body) = ready().await;
    assert_eq!(code, 503);
    assert_eq!(body["checks"]["database"], "failed");
    // 까닭은 이름만이다. SQL 이나 경로를 싣지 않는다.
    assert!(!body.to_string().contains("account"), "{body}");
    let health = reqwest::get(format!("{}/health", served.url))
        .await
        .unwrap();
    assert_eq!(health.status(), 200);
}

/// 본문 길이를 `declared` 로 알리고 `sent` 만 보낸 요청의 답. 서버가 읽지 않는 본문을 보내면 서버가 먼저 닫아
/// 보내기가 끊길 수 있어, 서버가 읽는 만큼만 보낸다.
fn status_of(
    running: &Running,
    path: &str,
    token: Option<&str>,
    declared: usize,
    sent: usize,
) -> u16 {
    use std::io::{BufRead, BufReader, Write};

    let addr = running.served.addr;
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    let auth = token.map_or(String::new(), |t| format!("Authorization: Bearer {t}\r\n"));
    write!(
        stream,
        "POST {path} HTTP/1.1\r\nHost: {addr}\r\n{auth}Content-Type: application/json\r\n\
         Content-Length: {declared}\r\n\r\n"
    )
    .unwrap();
    stream.write_all(&vec![b' '; sent]).unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    line.split(' ').nth(1).unwrap().parse().unwrap()
}

#[tokio::test]
async fn body_limits_stay_per_path() {
    let running = start("sync,relay");
    let big = 2 * 1024 * 1024;
    // 토큰이 없으면 본문을 읽기 전에 401 이다.
    for path in [sync_path::PUSH, relay_path::SESSIONS] {
        let status = status_of(&running, path, None, big, 0);
        assert_eq!(status, 401, "{path}");
    }
    let (_, token) = full_device(&running.db, "DEV1");
    let t = Some(token.as_str());
    // 큰 상한은 그 경로에만 있다: 푸시는 다 읽고 꼴을 따지고, 풀은 작은 상한에서 끊는다.
    let push = post(&running, sync_path::PUSH, t, vec![b' '; big]).await;
    assert_eq!(push.0, 400, "{}", push.1);
    let over = MAX_SMALL_BODY_BYTES + 1;
    assert_eq!(status_of(&running, sync_path::PULL, t, over, over), 413);
}
