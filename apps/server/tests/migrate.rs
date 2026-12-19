//! 옛 서버 둘의 데이터를 새 데이터 폴더로 옮긴다(D-91 「배포와 옮기기」). 원본은 옛 스키마를 SQL 로 만든다.

mod support;

use std::collections::BTreeMap;
#[cfg(unix)]
use std::io::BufRead;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};
use talkloft_server::migrate::{MigrateSources, migrate};
use talkloft_server::{RelayState, Server};
use talkloft_sync_server::token::hash;
use tower::ServiceExt;

const NOW: i64 = 5_000_000;
const SYNC_V1: &str = include_str!("../../sync-server/src/migrations/0001_init.sql");
const SYNC_V2: &str = include_str!("../../sync-server/src/migrations/0002_key_rotation.sql");
/// 옛 릴레이의 `relay.db` 1판.
const RELAY_V1: &str = "CREATE TABLE token (name TEXT PRIMARY KEY, token_hash BLOB NOT NULL UNIQUE,
    created_at INTEGER NOT NULL, last_used_at INTEGER) STRICT;";

const SYNC_TOKEN: &str = "sync-device-token-aaaaaaaaaaaaaaaaaaaaaaaaaa";
const RELAY_TOKEN: &str = "relay-device-token-bbbbbbbbbbbbbbbbbbbbbbbbb";

const YAML: &str = "llm:\n  - id: home\n    type: openai_compatible\n    base_url: http://127.0.0.1:9/v1\n    model: m\n";

/// 닫지 않고 쥐고 있으면 행이 `-wal` 에만 남는다.
fn open_wal(path: &Path) -> Connection {
    let conn = Connection::open(path).unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    conn.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    conn
}

fn sync_db(dir: &Path, version: u32) -> Connection {
    std::fs::create_dir_all(dir).unwrap();
    let conn = open_wal(&dir.join("sync.db"));
    conn.execute_batch(SYNC_V1).unwrap();
    if version >= 2 {
        conn.execute_batch(SYNC_V2).unwrap();
    }
    conn.pragma_update(None, "user_version", version).unwrap();
    conn.execute(
        "INSERT INTO account (id, created_at, last_seq) VALUES ('ACCOUNT01', 100, 7)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO device (account_id, id, name, token_hash, connected_at, last_seen_at)
         VALUES ('ACCOUNT01', 'DEV1', 'Mac', ?1, 100, 200)",
        params![hash(SYNC_TOKEN)],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO envelope (account_id, row_id, seq, collection, key_version, nonce, ciphertext)
         VALUES ('ACCOUNT01', 'row-1', 7, 'settings', 1, 'bm9uY2U', 'Y2lwaGVy')",
        [],
    )
    .unwrap();
    conn
}

fn relay_db(dir: &Path) -> Connection {
    std::fs::create_dir_all(dir).unwrap();
    let conn = open_wal(&dir.join("relay.db"));
    conn.execute_batch(RELAY_V1).unwrap();
    conn.pragma_update(None, "user_version", 1).unwrap();
    conn.execute(
        "INSERT INTO token (name, token_hash, created_at, last_used_at) VALUES ('pixel', ?1, 300, 400)",
        params![hash(RELAY_TOKEN)],
    )
    .unwrap();
    conn
}

/// 옛 서버 둘의 원본과 빈 대상.
struct Old {
    root: tempfile::TempDir,
}

impl Old {
    fn new() -> Self {
        let old = Self {
            root: tempfile::tempdir().unwrap(),
        };
        drop(sync_db(&old.sync(), 2));
        drop(relay_db(&old.relay()));
        std::fs::write(old.config(), YAML).unwrap();
        old
    }
    fn sync(&self) -> PathBuf {
        self.root.path().join("old-sync")
    }
    fn relay(&self) -> PathBuf {
        self.root.path().join("old-relay")
    }
    fn config(&self) -> PathBuf {
        self.root.path().join("relay.yaml")
    }
    fn target(&self) -> PathBuf {
        self.root.path().join("data")
    }
    fn all(&self) -> MigrateSources {
        MigrateSources {
            sync_data: Some(self.sync()),
            relay_data: Some(self.relay()),
            relay_config: Some(self.config()),
        }
    }
}

/// 폴더 아래의 모든 경로와 내용. 폴더는 빈 값이다.
fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return found;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.insert(path.clone(), Vec::new());
            found.extend(tree(&path));
        } else {
            found.insert(path.clone(), std::fs::read(&path).unwrap());
        }
    }
    found
}

fn names(dir: &Path) -> Vec<String> {
    tree(dir)
        .keys()
        .map(|p| p.strip_prefix(dir).unwrap().display().to_string())
        .collect()
}

async fn send(server: &Server, method: &str, path: &str, token: &str) -> (u16, serde_json::Value) {
    let body = if path == "/v1/pull" {
        r#"{"protocol":1,"since":0,"limit":100}"#
    } else {
        r#"{"protocol":1}"#
    };
    let request = axum::http::Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {token}"))
        .body(axum::body::Body::from(body))
        .unwrap();
    let response = server.device_router().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (status, serde_json::from_slice(&body).unwrap_or_default())
}

#[tokio::test]
async fn old_tokens_keep_working_after_the_move() {
    let old = Old::new();
    let report = migrate(&old.target(), &old.all(), NOW).unwrap();
    assert_eq!((report.accounts, report.relay_devices), (2, 1));
    assert_eq!(report.unreadable_keys, Vec::<String>::new());
    assert_eq!(
        names(&old.target()),
        ["relay", "relay/relay.yaml", "server.db"]
    );

    let server = support::open(&old.target(), "sync,relay");
    assert_eq!(server.relay.as_ref().unwrap().state(), RelayState::Ready);
    assert_eq!(
        send(&server, "POST", "/v1/devices", SYNC_TOKEN).await.0,
        200
    );
    let (status, pull) = send(&server, "POST", "/v1/pull", SYNC_TOKEN).await;
    assert_eq!(status, 200, "{pull}");
    assert_eq!(pull["last_seq"], 7);
    assert_eq!(pull["rows"][0]["seq"], 7);
    assert_eq!(pull["rows"][0]["envelope"]["row_id"], "row-1");
    assert_eq!(pull["rows"][0]["envelope"]["nonce"], "bm9uY2U");
    assert_eq!(pull["rows"][0]["envelope"]["ciphertext"], "Y2lwaGVy");

    assert_eq!(send(&server, "GET", "/v1/info", RELAY_TOKEN).await.0, 200);
    assert_eq!(
        send(&server, "POST", "/v1/devices", RELAY_TOKEN).await.0,
        401
    );
    assert_eq!(send(&server, "GET", "/v1/info", SYNC_TOKEN).await.0, 401);

    let accounts = server.db.accounts().unwrap();
    let synced = accounts.iter().find(|a| a.id == "ACCOUNT01").unwrap();
    assert!(!synced.relay_enabled);
    let imported = accounts.iter().find(|a| a.id != "ACCOUNT01").unwrap();
    assert_eq!(imported.name, "가져온 릴레이 기기");
    assert!(imported.relay_enabled);
    assert_eq!(imported.created_at, NOW);
    let devices = server.db.all_devices(Some(&imported.id)).unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].name, "pixel");
    assert_eq!(devices[0].connected_at, 300);
    assert_eq!(devices[0].access, talkloft_sync_server::db::Access::Relay);
}

#[tokio::test]
async fn a_first_version_sync_db_is_moved_too() {
    let old = Old::new();
    std::fs::remove_dir_all(old.sync()).unwrap();
    drop(sync_db(&old.sync(), 1));
    migrate(&old.target(), &old.all(), NOW).unwrap();
    let server = support::open(&old.target(), "sync");
    let (status, pull) = send(&server, "POST", "/v1/pull", SYNC_TOKEN).await;
    assert_eq!(status, 200, "{pull}");
    assert_eq!(pull["rows"][0]["seq"], 7);
}

/// 원본을 연 채 두어 행이 `-wal` 에만 있게 한다. 원본 폴더는 파일이 늘지도 바뀌지도 않고, 쓸 수 없어도 된다.
#[test]
fn rows_still_in_the_wal_are_moved_and_the_sources_do_not_change() {
    let root = tempfile::tempdir().unwrap();
    let (sync, relay) = (root.path().join("s"), root.path().join("r"));
    let sync_conn = sync_db(&sync, 2);
    let relay_conn = relay_db(&relay);
    for wal in [sync.join("sync.db-wal"), relay.join("relay.db-wal")] {
        assert!(std::fs::metadata(&wal).unwrap().len() > 0);
    }
    // `-shm` 없이 사본만 옮겨 온 원본.
    let (sync_copy, relay_copy) = (root.path().join("sc"), root.path().join("rc"));
    for (from, to, name) in [
        (&sync, &sync_copy, "sync.db"),
        (&relay, &relay_copy, "relay.db"),
    ] {
        std::fs::create_dir_all(to).unwrap();
        for file in [name.to_owned(), format!("{name}-wal")] {
            std::fs::copy(from.join(&file), to.join(&file)).unwrap();
        }
    }
    drop((sync_conn, relay_conn));
    #[cfg(unix)]
    let _locked = [ReadOnly::new(&sync_copy), ReadOnly::new(&relay_copy)];

    let before = (tree(&sync_copy), tree(&relay_copy));
    let target = root.path().join("data");
    let sources = MigrateSources {
        sync_data: Some(sync_copy.clone()),
        relay_data: Some(relay_copy.clone()),
        relay_config: None,
    };
    let report = migrate(&target, &sources, NOW).unwrap();
    assert_eq!((report.accounts, report.relay_devices), (2, 1));
    assert_eq!((tree(&sync_copy), tree(&relay_copy)), before);
    assert_eq!(names(&target), ["server.db"]);
    let conn = Connection::open(target.join("server.db")).unwrap();
    let rows: i64 = conn
        .query_row("SELECT count(*) FROM envelope", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 1);
}

/// 원본 폴더와 파일의 쓰기 권한을 뺀다.
#[cfg(unix)]
struct ReadOnly(PathBuf);

#[cfg(unix)]
impl ReadOnly {
    fn new(dir: &Path) -> Self {
        Self::set(dir, 0o400, 0o500);
        Self(dir.to_owned())
    }
    fn set(dir: &Path, file: u32, folder: u32) {
        use std::os::unix::fs::PermissionsExt;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(file)).unwrap();
        }
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(folder)).unwrap();
    }
}

#[cfg(unix)]
impl Drop for ReadOnly {
    fn drop(&mut self) {
        Self::set(&self.0, 0o600, 0o700);
    }
}

#[test]
fn each_source_is_optional() {
    let old = Old::new();
    let only = |sync_data, relay_data, relay_config| MigrateSources {
        sync_data,
        relay_data,
        relay_config,
    };
    let cases = [
        (
            only(Some(old.sync()), None, None),
            (1, 0),
            vec!["server.db"],
        ),
        (
            only(None, Some(old.relay()), None),
            (1, 1),
            vec!["server.db"],
        ),
        (
            only(None, None, Some(old.config())),
            (0, 0),
            vec!["relay", "relay/relay.yaml", "server.db"],
        ),
    ];
    for (i, (sources, counts, files)) in cases.into_iter().enumerate() {
        let target = old.root.path().join(format!("data{i}"));
        let report = migrate(&target, &sources, NOW).unwrap();
        assert_eq!((report.accounts, report.relay_devices), counts, "{i}");
        assert_eq!(names(&target), files, "{i}");
    }
    assert!(migrate(&old.target(), &only(None, None, None), NOW).is_err());
    assert!(!old.target().exists());
}

#[test]
fn a_used_target_is_refused_untouched() {
    for used in [
        "server.db",
        "server.db-wal",
        "relay/relay.yaml",
        "sync.db",
        "relay.db",
    ] {
        let old = Old::new();
        let path = old.target().join(used);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"already here").unwrap();
        let before = tree(&old.target());
        assert!(migrate(&old.target(), &old.all(), NOW).is_err(), "{used}");
        assert_eq!(tree(&old.target()), before, "{used}");
    }
    // 두 번째 실행.
    let old = Old::new();
    migrate(&old.target(), &old.all(), NOW).unwrap();
    let before = tree(&old.target());
    assert!(migrate(&old.target(), &old.all(), NOW).is_err());
    assert_eq!(tree(&old.target()), before);
}

/// 원본과 같은 폴더나 그 안을 대상으로 주면 원본 폴더에 아무것도 만들지 않는다.
#[test]
fn a_target_in_a_source_folder_is_refused() {
    let old = Old::new();
    let before = tree(old.root.path());
    let mut targets = vec![old.sync(), old.relay(), old.sync().join("new/data")];
    targets.push(old.sync().join("../old-sync"));
    #[cfg(unix)]
    {
        let link = old.root.path().join("link");
        std::os::unix::fs::symlink(old.relay(), &link).unwrap();
        targets.push(link);
    }
    let sources = MigrateSources {
        relay_config: None,
        ..old.all()
    };
    for target in targets {
        let error = migrate(&target, &sources, NOW).unwrap_err();
        assert!(error.to_string().contains("source"), "{target:?}: {error}");
    }
    #[cfg(unix)]
    std::fs::remove_file(old.root.path().join("link")).unwrap();
    assert_eq!(tree(old.root.path()), before);
}

/// 실패한 옮기기는 대상에 파일도 임시 폴더도 남기지 않는다.
#[test]
fn a_failed_move_leaves_the_target_empty() {
    type Break = fn(&Old);
    let cases: [(&str, Break); 7] = [
        ("broken relay.db", |old| {
            std::fs::remove_dir_all(old.relay()).unwrap();
            std::fs::create_dir_all(old.relay()).unwrap();
            std::fs::write(old.relay().join("relay.db"), [7u8; 4096]).unwrap();
        }),
        ("no sync.db", |old| {
            std::fs::remove_file(old.sync().join("sync.db")).unwrap()
        }),
        ("empty sync.db", |old| {
            std::fs::remove_dir_all(old.sync()).unwrap();
            std::fs::create_dir_all(old.sync()).unwrap();
            std::fs::write(old.sync().join("sync.db"), b"").unwrap();
        }),
        ("newer sync.db", |old| {
            let conn = Connection::open(old.sync().join("sync.db")).unwrap();
            conn.pragma_update(None, "user_version", 9).unwrap();
        }),
        ("no relay.db", |old| {
            std::fs::remove_file(old.relay().join("relay.db")).unwrap()
        }),
        ("no relay.yaml", |old| {
            std::fs::remove_file(old.config()).unwrap()
        }),
        ("invalid relay.yaml", |old| {
            std::fs::write(old.config(), "stt: [").unwrap()
        }),
    ];
    for (what, broken) in cases {
        let old = Old::new();
        std::fs::create_dir_all(old.target()).unwrap();
        broken(&old);
        assert!(migrate(&old.target(), &old.all(), NOW).is_err(), "{what}");
        assert_eq!(names(&old.target()), Vec::<String>::new(), "{what}");
    }
}

/// 마지막 이름 바꾸기 단계에서 실패해도 `server.db` 를 남기지 않는다.
#[test]
fn a_relay_folder_that_cannot_be_made_fails_the_whole_move() {
    let old = Old::new();
    std::fs::create_dir_all(old.target()).unwrap();
    std::fs::write(old.target().join("relay"), b"a file").unwrap();
    assert!(migrate(&old.target(), &old.all(), NOW).is_err());
    assert_eq!(names(&old.target()), ["relay"]);
}

/// 앞 실행이 중간에 죽어 남긴 임시 폴더는 다음 실행을 막지 않고 데이터로 읽지도 않는다.
#[test]
fn a_leftover_temporary_folder_is_ignored() {
    let old = Old::new();
    let left = old.target().join(".migrate-left");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::write(left.join("sync.db"), b"half").unwrap();
    std::fs::write(left.join("sync.db-wal"), b"half").unwrap();
    let report = migrate(&old.target(), &old.all(), NOW).unwrap();
    assert_eq!((report.accounts, report.relay_devices), (2, 1));
    assert_eq!(std::fs::read(left.join("sync.db")).unwrap(), b"half");
}

#[test]
fn references_that_cannot_be_read_are_reported() {
    let old = Old::new();
    let yaml = format!("{YAML}    api_key: env:TALKLOFT_TEST_NOPE\n");
    std::fs::write(old.config(), &yaml).unwrap();
    let report = migrate(&old.target(), &old.all(), NOW).unwrap();
    assert_eq!(report.unreadable_keys.len(), 1);
    assert!(
        report.unreadable_keys[0].starts_with("llm[0].api_key: "),
        "{:?}",
        report.unreadable_keys
    );
    assert_eq!(
        std::fs::read_to_string(old.target().join("relay/relay.yaml")).unwrap(),
        yaml
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(old.target().join("relay"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
    }
}

#[cfg(unix)]
/// 원본을 쥔 다른 프로세스 노릇. 아래 시험이 이 시험 바이너리를 다시 띄운다.
#[test]
#[ignore = "a helper process for a_source_held_by_another_process_is_refused"]
fn hold_a_source() {
    let Ok(db) = std::env::var("TALKLOFT_TEST_HOLD") else {
        return;
    };
    let conn = open_wal(Path::new(&db));
    conn.execute_batch("CREATE TABLE IF NOT EXISTS held (v); INSERT INTO held VALUES (1);")
        .unwrap();
    println!("holding");
    // 부모가 표준 입력을 닫거나 이 프로세스를 끝낼 때까지 쥔다.
    let _ = std::io::stdin().read_line(&mut String::new());
}

#[cfg(unix)]
/// 그 PID 로만 끝낸다.
struct Holder(std::process::Child);

#[cfg(unix)]
impl Holder {
    fn new(db: &Path) -> Self {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["hold_a_source", "--exact", "--ignored", "--nocapture"])
            .env("TALKLOFT_TEST_HOLD", db)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let out = std::io::BufReader::new(child.stdout.take().unwrap());
        let held = out.lines().any(|l| l.unwrap().contains("holding"));
        let holder = Self(child);
        assert!(held, "the helper did not open {db:?}");
        holder
    }
}

#[cfg(unix)]
impl Drop for Holder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// 도는 옛 서버의 원본은 거절하고 건드리지 않는다. 죽고 남은 `-wal` 은 옮긴다.
#[cfg(unix)]
#[test]
fn a_source_held_by_another_process_is_refused() {
    for (folder, file) in [("old-sync", "sync.db"), ("old-relay", "relay.db")] {
        let old = Old::new();
        let db = old.root.path().join(folder).join(file);
        let holder = Holder::new(&db);
        let before = (tree(&old.sync()), tree(&old.relay()));
        let error = migrate(&old.target(), &old.all(), NOW).unwrap_err();
        let shown = format!("{error:#}");
        assert!(
            shown.contains("still running") && shown.contains(&db.display().to_string()),
            "{shown}"
        );
        assert_eq!(names(&old.target()), Vec::<String>::new(), "{file}");
        assert_eq!((tree(&old.sync()), tree(&old.relay())), before, "{file}");

        drop(holder);
        let wal = db.with_file_name(format!("{file}-wal"));
        assert!(std::fs::metadata(wal).unwrap().len() > 0);
        migrate(&old.target(), &old.all(), NOW).unwrap();
    }
}

/// 서버가 DB 를 만들기 전에 죽으면 잠금 파일만 남는다. 그 폴더로도 옮기고, 임시 폴더의 잠금 파일은 새 폴더로
/// 오지 않는다.
#[test]
fn a_folder_with_only_a_lock_file_takes_the_move() {
    let old = Old::new();
    let target = old.target();
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("server.db.lock"), b"").unwrap();
    let sources = old.all();
    migrate(&target, &sources, NOW).unwrap();
    assert_eq!(
        names(&target),
        ["relay", "relay/relay.yaml", "server.db", "server.db.lock"]
    );

    let fresh = old.root.path().join("fresh");
    migrate(&fresh, &sources, NOW).unwrap();
    assert_eq!(names(&fresh), ["relay", "relay/relay.yaml", "server.db"]);
    assert!(!old.sync().join("server.db.lock").exists());
}
