//! 서버를 여는 규칙(D-91): 틀린 릴레이 설정은 동기화를 멈추지 않고, 다시 읽기에 실패하면 앞 설정을 쓰며, 옛 서버의
//! 데이터 폴더는 옮기기 전에는 열지 않는다.

mod support;

use talkloft_server::{RelayState, Server};
use talkloft_sync_server::db::NewInvite;
use tower::ServiceExt;

const READY: &str = "llm:\n  - id: home\n    type: openai_compatible\n    base_url: http://127.0.0.1:9/v1\n    model: m\n";

fn no_key() -> String {
    format!("{READY}    api_key: env:TALKLOFT_TEST_NOPE\n")
}

async fn send(server: &Server, method: &str, path: &str, token: &str) -> (u16, serde_json::Value) {
    let request = axum::http::Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {token}"))
        .body(axum::body::Body::from(r#"{"protocol":1}"#))
        .unwrap();
    let response = server.device_router().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (status, serde_json::from_slice(&body).unwrap_or_default())
}

fn device_token(server: &Server) -> String {
    let now = talkloft_sync_server::now_ms();
    let invite = NewInvite {
        account_name: "",
        note: "",
        relay_enabled: true,
        ttl_ms: 60_000,
    };
    let (_, code) = server.db.create_invite(now, &invite).unwrap();
    server
        .db
        .redeem_invite(&code, "DEV1", "Mac", now)
        .unwrap()
        .device_token
}

fn upstreams(server: &Server) -> usize {
    let relay = server.relay.as_ref().unwrap();
    relay.app().upstreams().info().len()
}

#[tokio::test]
async fn a_broken_relay_yaml_does_not_stop_sync() {
    let dir = tempfile::tempdir().unwrap();
    let path = support::write_relay_yaml(dir.path(), "stt: [");
    let server = support::open(dir.path(), "sync,relay");
    let state = server.relay.as_ref().unwrap().state();
    assert!(
        matches!(&state, RelayState::Invalid(why) if !why.is_empty()),
        "{state:?}"
    );
    let token = device_token(&server);
    assert_eq!(send(&server, "POST", "/v1/devices", &token).await.0, 200);
    let (status, info) = send(&server, "GET", "/v1/info", &token).await;
    assert_eq!(status, 200);
    assert_eq!(info["upstreams"], serde_json::json!([]));
    assert_eq!(std::fs::read(path).unwrap(), b"stt: [");
}

#[tokio::test]
async fn an_unreadable_key_leaves_the_relay_empty() {
    let dir = tempfile::tempdir().unwrap();
    support::write_relay_yaml(dir.path(), &no_key());
    let server = support::open(dir.path(), "sync,relay");
    let state = server.relay.as_ref().unwrap().state();
    assert!(
        matches!(&state, RelayState::MissingKeys(why) if why.len() == 1 && why[0].starts_with("llm[0].api_key: ")),
        "{state:?}"
    );
    assert_eq!(upstreams(&server), 0);
}

#[tokio::test]
async fn a_failed_reload_keeps_the_running_upstreams() {
    let dir = tempfile::tempdir().unwrap();
    let path = support::write_relay_yaml(dir.path(), READY);
    let server = support::open(dir.path(), "sync,relay");
    let relay = server.relay.as_ref().unwrap();
    assert_eq!(relay.state(), RelayState::Ready);
    assert_eq!(upstreams(&server), 1);

    std::fs::write(&path, "stt: [").unwrap();
    assert!(matches!(relay.reload(), RelayState::Invalid(_)));
    assert_eq!(upstreams(&server), 1);
    std::fs::write(&path, no_key()).unwrap();
    assert!(matches!(relay.reload(), RelayState::MissingKeys(_)));
    assert_eq!(upstreams(&server), 1);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(relay.reload(), RelayState::Empty);
    assert_eq!(upstreams(&server), 0);
    std::fs::write(&path, READY).unwrap();
    assert_eq!(relay.reload(), RelayState::Ready);
    assert_eq!(upstreams(&server), 1);
}

#[tokio::test]
async fn an_old_data_folder_is_refused_with_the_migrate_hint() {
    for old in ["sync.db", "relay.db"] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(old), b"old").unwrap();
        let error = Server::open(support::options(dir.path(), "sync,relay"))
            .err()
            .expect("an old folder must be refused");
        assert!(
            error.to_string().contains("talkloft-server migrate"),
            "{error}"
        );
        assert!(!dir.path().join("server.db").exists(), "{old}");
        assert!(!dir.path().join("server.db.lock").exists(), "{old}");
    }
    // 옮긴 뒤(server.db 가 있다)에는 옛 파일이 남아 있어도 연다.
    let dir = tempfile::tempdir().unwrap();
    drop(support::open(dir.path(), "sync"));
    std::fs::write(dir.path().join("sync.db"), b"old").unwrap();
    drop(support::open(dir.path(), "sync,relay"));
}

#[cfg(unix)]
#[tokio::test]
async fn the_relay_folder_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    drop(support::open(dir.path(), "sync,relay"));
    let mode = std::fs::metadata(dir.path().join("relay"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
}

/// 릴레이 폴더를 쓸 수 없어도 서버는 뜨고 동기화는 돈다.
#[tokio::test]
async fn a_relay_folder_that_cannot_be_made_does_not_stop_sync() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("relay"), b"a file").unwrap();
    let server = support::open(dir.path(), "sync,relay");
    let state = server.relay.as_ref().unwrap().state();
    assert!(matches!(state, RelayState::Invalid(_)), "{state:?}");
    let token = device_token(&server);
    assert_eq!(send(&server, "POST", "/v1/devices", &token).await.0, 200);
}

/// 권한을 바꿀 수 없는 폴더(`uchg`)의 설정은 읽을 수 있으면 그대로 쓴다. `chmod` 거절을 root 없이 만들 수 있는 것은
/// macOS 뿐이다.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_refused_chmod_does_not_stop_the_server() {
    use std::os::unix::fs::PermissionsExt;

    struct Unlock(std::path::PathBuf);
    impl Drop for Unlock {
        fn drop(&mut self) {
            let _ = std::process::Command::new("chflags")
                .arg("nouchg")
                .arg(&self.0)
                .status();
        }
    }

    let dir = tempfile::tempdir().unwrap();
    support::write_relay_yaml(dir.path(), READY);
    let relay = dir.path().join("relay");
    std::fs::set_permissions(&relay, std::fs::Permissions::from_mode(0o755)).unwrap();
    let locked = std::process::Command::new("chflags")
        .arg("uchg")
        .arg(&relay)
        .status()
        .unwrap();
    assert!(locked.success());
    let _unlock = Unlock(relay.clone());
    assert!(std::fs::set_permissions(&relay, std::fs::Permissions::from_mode(0o700)).is_err());

    let server = support::open(dir.path(), "sync,relay");
    assert_eq!(server.relay.as_ref().unwrap().state(), RelayState::Ready);
    assert_eq!(upstreams(&server), 1);
    let token = device_token(&server);
    assert_eq!(send(&server, "POST", "/v1/devices", &token).await.0, 200);
}

/// 이미 0700 이면 `chmod` 를 부르지 않는다(부르면 모드가 같아도 ctime 이 바뀐다).
#[cfg(unix)]
#[tokio::test]
async fn a_private_relay_folder_is_left_alone() {
    use std::os::unix::fs::MetadataExt;

    let dir = tempfile::tempdir().unwrap();
    drop(support::open(dir.path(), "sync,relay"));
    let changed = || {
        let m = std::fs::metadata(dir.path().join("relay")).unwrap();
        (m.ctime(), m.ctime_nsec())
    };
    let before = changed();
    std::thread::sleep(std::time::Duration::from_millis(20));
    drop(support::open(dir.path(), "sync,relay"));
    assert_eq!(changed(), before);
}

/// 옮기다 죽었거나 옮기는 중인 폴더를 빈 서버로 열지 않는다.
#[tokio::test]
async fn an_unfinished_move_is_refused() {
    for with_config in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".migrate-abc")).unwrap();
        if with_config {
            support::write_relay_yaml(dir.path(), READY);
        }
        let error = Server::open(support::options(dir.path(), "sync,relay"))
            .err()
            .expect("an unfinished move must be refused");
        assert!(error.to_string().contains("did not finish"), "{error}");
        // 안내서처럼 남은 폴더만 지우게 한다. 통째로 비우면 키와 설정까지 지워진다.
        assert!(error.to_string().contains(".migrate-"), "{error}");
        assert!(!error.to_string().contains("empty this folder"), "{error}");
        assert!(!dir.path().join("server.db").exists());
        assert!(!dir.path().join("server.db.lock").exists());
    }
    // 옮기기를 마친 폴더에 남은 것은 상관없다.
    let dir = tempfile::tempdir().unwrap();
    drop(support::open(dir.path(), "sync"));
    std::fs::create_dir(dir.path().join(".migrate-abc")).unwrap();
    drop(support::open(dir.path(), "sync,relay"));
}
