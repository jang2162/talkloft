//! 실행 파일의 명령 줄: 관리 명령의 출력과 `serve` 의 배선(D-91). 링크·토큰·관리자 키는 표준 출력에 한 번만 나온다.

mod support;

use std::io::BufRead;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use talkloft_relay_proto::ConnectUri;
use talkloft_sync_server::Db;
use tower::ServiceExt;

/// 이 기계의 환경 값이 새어 들지 않게 비운 실행 파일.
fn binary(data_dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_talkloft-server"));
    for name in [
        "TALKLOFT_DATA_DIR",
        "TALKLOFT_LISTEN",
        "TALKLOFT_PUBLIC_URL",
        "TALKLOFT_ROLES",
        "TALKLOFT_ADMIN_LISTEN",
        "TALKLOFT_ADMIN_PUBLIC_URL",
        "PUBLIC_URL",
        "HOST",
        "PORT",
        "MIGRATE_ON_START",
        "TALKLOFT_RELAY_MAX_SESSIONS",
        "TRUST_PROXY",
    ] {
        command.env_remove(name);
    }
    command.arg("--data-dir").arg(data_dir);
    command
}

fn run(data_dir: &Path, args: &[&str]) -> Output {
    binary(data_dir).args(args).output().unwrap()
}

fn ok(data_dir: &Path, args: &[&str]) -> String {
    let output = run(data_dir, args);
    assert!(output.status.success(), "{args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn fails(data_dir: &Path, args: &[&str]) -> String {
    let output = run(data_dir, args);
    assert!(!output.status.success(), "{args:?}: {output:?}");
    String::from_utf8(output.stderr).unwrap()
}

/// `이름: 값` 줄의 값.
fn field<'a>(text: &'a str, name: &str) -> &'a str {
    text.lines()
        .find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
        .unwrap_or_else(|| panic!("no `{name}` in {text}"))
}

#[test]
fn the_public_url_becomes_the_invite_link() {
    let dir = tempfile::tempdir().unwrap();
    let output = binary(dir.path())
        .args(["invite", "create", "--name", "우리 집"])
        .env("TALKLOFT_PUBLIC_URL", "https://sync.example.com/")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains("link: https://sync.example.com/invite/"),
        "{text}"
    );
    let invite = &Db::open_in(dir.path()).unwrap().invites().unwrap()[0];
    assert_eq!(invite.account_name, "우리 집");
    assert!(invite.relay_enabled);
    assert_eq!(
        invite.expires_at - invite.created_at,
        7 * 24 * 60 * 60 * 1000
    );
    let code = text
        .split("/invite/")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap();
    assert!(!ok(dir.path(), &["invite", "list"]).contains(code));
}

/// compose 는 정하지 않은 주소를 빈 값으로 넘긴다. 주소 없는 링크를 찍지 않고 코드와 안내를 보인다.
#[test]
fn an_empty_public_url_shows_the_code_and_a_note() {
    for url in [None, Some("")] {
        let dir = tempfile::tempdir().unwrap();
        let mut command = binary(dir.path());
        command.args(["invite", "create"]);
        if let Some(url) = url {
            command.env("TALKLOFT_PUBLIC_URL", url);
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(
            text.contains("code: ") && !text.contains("link: "),
            "{text}"
        );
        let note = String::from_utf8(output.stderr).unwrap();
        assert!(note.contains("--public-url"), "{note}");
    }
}

#[test]
fn invites_take_their_options_and_can_be_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let text = ok(
        dir.path(),
        &[
            "invite",
            "create",
            "--note",
            "회사 노트북",
            "--no-relay",
            "--expires-in-days",
            "1",
        ],
    );
    let id = field(&text, "invite");
    let db = Db::open_in(dir.path()).unwrap();
    let invite = &db.invites().unwrap()[0];
    assert!(!invite.relay_enabled);
    assert_eq!(invite.note, "회사 노트북");
    assert_eq!(invite.expires_at - invite.created_at, 24 * 60 * 60 * 1000);

    ok(dir.path(), &["invite", "delete", id]);
    assert!(db.invites().unwrap().is_empty());
    fails(dir.path(), &["invite", "delete", id]);

    // 복구 초대는 계정을 만들지 않는다.
    let account = db.create_account("a", true, 1).unwrap();
    let text = ok(dir.path(), &["invite", "create", "--recover", &account]);
    assert!(text.contains("code: "), "{text}");
    for extra in [["--name", "x"].as_slice(), &["--no-relay"]] {
        let mut args = vec!["invite", "create", "--recover", account.as_str()];
        args.extend(extra);
        fails(dir.path(), &args);
    }
}

#[test]
fn accounts_and_devices_are_managed() {
    let dir = tempfile::tempdir().unwrap();
    let text = ok(dir.path(), &["account", "create", "--name", "우리 집"]);
    let home = field(&text, "account").to_owned();
    let text = ok(
        dir.path(),
        &["account", "create", "--name", "동생", "--no-relay"],
    );
    let other = field(&text, "account").to_owned();
    let db = Db::open_in(dir.path()).unwrap();
    let account = |id: &str| db.accounts().unwrap().into_iter().find(|a| a.id == id);
    assert!(account(&home).unwrap().relay_enabled);
    assert!(!account(&other).unwrap().relay_enabled);

    ok(dir.path(), &["account", "rename", &other, "형"]);
    ok(dir.path(), &["account", "relay", &other, "on"]);
    assert!(account(&other).unwrap().relay_enabled);
    ok(dir.path(), &["account", "relay", &other, "off"]);
    assert!(!account(&other).unwrap().relay_enabled);
    let list = ok(dir.path(), &["account", "list"]);
    assert!(
        list.contains("우리 집") && list.contains("\t형\t"),
        "{list}"
    );

    let text = ok(
        dir.path(),
        &["device", "create", "--account", &home, "--name", "phone"],
    );
    let device = field(&text, "device").to_owned();
    assert!(text.contains("token: "), "{text}");
    let list = ok(dir.path(), &["device", "list", "--account", &home]);
    assert!(list.contains("phone") && list.contains("relay"), "{list}");
    assert!(!list.contains(field(&text, "token")), "{list}");

    ok(
        dir.path(),
        &["device", "move", &home, &device, "--to", &other],
    );
    assert_eq!(db.all_devices(Some(&other)).unwrap().len(), 1);
    ok(dir.path(), &["device", "revoke", &other, &device]);
    assert!(
        db.all_devices(Some(&other)).unwrap()[0]
            .revoked_at
            .is_some()
    );
    fails(dir.path(), &["device", "revoke", &other, &device]);

    let refused = fails(dir.path(), &["account", "delete", &home]);
    assert!(refused.contains("--yes"), "{refused}");
    assert!(account(&home).is_some());
    ok(dir.path(), &["account", "delete", &home, "--yes"]);
    assert!(account(&home).is_none());
}

#[tokio::test]
async fn device_create_prints_a_link_the_app_can_parse() {
    let dir = tempfile::tempdir().unwrap();
    let text = ok(dir.path(), &["account", "create", "--name", "a"]);
    let account = field(&text, "account").to_owned();
    let args = ["device", "create", "--account", &account, "--name", "phone"];

    // 기기가 읽지 못할 주소면 기기를 만들기 전에 거절한다.
    let mut bad = args.to_vec();
    bad.extend(["--public-url", "example.com"]);
    fails(dir.path(), &bad);
    let db = Db::open_in(dir.path()).unwrap();
    assert!(db.all_devices(None).unwrap().is_empty());

    let mut args = args.to_vec();
    args.extend(["--public-url", "https://talk.example.com/"]);
    let text = ok(dir.path(), &args);
    let link = text
        .lines()
        .find(|l| l.starts_with("talkloft-relay:"))
        .unwrap();
    let uri = ConnectUri::parse(link).unwrap();
    assert_eq!(uri.base_url, "https://talk.example.com");
    assert!(text.contains('█'), "no QR code: {text}");

    let server = support::open(dir.path(), "sync,relay");
    let request = axum::http::Request::builder()
        .uri("/v1/info")
        .header("authorization", format!("Bearer {}", uri.token))
        .body(axum::body::Body::empty())
        .unwrap();
    let response = server.device_router().oneshot(request).await.unwrap();
    assert_eq!(response.status(), 200);
}

/// 명령의 경고는 표준 오류로만 나간다. 표준 출력은 키·링크를 파이프로 받는 쪽의 것이다.
#[cfg(unix)]
#[test]
fn a_command_warns_on_stderr_when_it_opens_without_the_lock() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    ok(dir.path(), &["admin-key", "create"]);
    let none = std::fs::Permissions::from_mode(0o000);
    std::fs::set_permissions(dir.path().join("server.db.lock"), none).unwrap();
    let output = run(dir.path(), &["admin-key", "create"]);
    assert!(output.status.success(), "{output:?}");
    let out = String::from_utf8(output.stdout).unwrap();
    assert_eq!(out.lines().count(), 2, "{out}");
    assert!(out.starts_with("admin key: "), "{out}");
    let err = String::from_utf8(output.stderr).unwrap();
    assert!(err.contains("without the lock"), "{err}");
    assert!(!err.contains(field(&out, "admin key")), "{err}");
}

#[test]
fn admin_key_create_prints_the_key_once_and_stores_a_hash() {
    let dir = tempfile::tempdir().unwrap();
    let output = run(dir.path(), &["admin-key", "create"]);
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let key = field(&text, "admin key");
    assert_eq!(text.matches(key).count(), 1);
    assert!(!String::from_utf8_lossy(&output.stderr).contains(key));
    let db = Db::open_in(dir.path()).unwrap();
    assert_eq!(
        db.admin_key_hash().unwrap(),
        Some(talkloft_sync_server::token::hash(key))
    );
    for entry in std::fs::read_dir(dir.path()).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains(key));
    }
}

/// 옛 서버의 폴더에 빈 `server.db` 를 만들면 그 뒤로는 옮길 수 없다.
#[test]
fn admin_commands_refuse_an_old_data_folder() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("sync.db"), b"old").unwrap();
    for args in [
        ["account", "list"].as_slice(),
        &["invite", "create"],
        &["admin-key", "create"],
        &["device", "list"],
    ] {
        let error = fails(dir.path(), args);
        assert!(error.contains("talkloft-server migrate"), "{error}");
    }
    assert!(!dir.path().join("server.db").exists());
}

#[test]
fn admin_commands_refuse_an_unfinished_move() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(".migrate-abc")).unwrap();
    for args in [
        ["account", "list"].as_slice(),
        &["invite", "create"],
        &["admin-key", "create"],
        &["device", "list"],
    ] {
        let error = fails(dir.path(), args);
        assert!(error.contains("did not finish"), "{error}");
    }
    assert!(!dir.path().join("server.db").exists());
}

/// 릴레이가 꺼진 계정의 릴레이 기기 토큰은 401 이다. 만들되 켜는 법을 알린다.
#[test]
fn device_create_warns_when_the_account_has_no_relay() {
    let dir = tempfile::tempdir().unwrap();
    for (flag, warned) in [(Some("--no-relay"), true), (None, false)] {
        let mut args = vec!["account", "create", "--name", "a"];
        args.extend(flag);
        let account = field(&ok(dir.path(), &args), "account").to_owned();
        let output = run(
            dir.path(),
            &["device", "create", "--account", &account, "--name", "p"],
        );
        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("token: "));
        let hint = format!("account relay {account} on");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr).contains(&hint),
            warned,
            "{output:?}"
        );
    }
}

#[test]
fn migrate_names_leftover_temporary_folders() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("data");
    std::fs::create_dir_all(target.join(".migrate-left")).unwrap();
    let config = root.path().join("relay.yaml");
    std::fs::write(&config, "llm: []\n").unwrap();
    let text = ok(
        &target,
        &["migrate", "--relay-config", config.to_str().unwrap()],
    );
    assert!(
        text.contains(".migrate-left") && text.contains("delete"),
        "{text}"
    );
    assert!(target.join(".migrate-left").is_dir());
}

/// 옛 이름 `migrate --…` 과 새 이름이 같은 일을 한다.
#[test]
fn import_legacy_is_the_new_name_of_the_move() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("relay.yaml");
    std::fs::write(&config, "llm: []\n").unwrap();
    let moved = |name: &str| {
        let target = root.path().join(name);
        let args = [name, "--relay-config", config.to_str().unwrap()];
        ok(&target, &args).replace(name, "")
    };
    assert_eq!(moved("import-legacy"), moved("migrate"));
}

/// 판 하나가 앞선 DB. 다음 서버가 열을 더한 것이다.
fn next_version(data_dir: &Path) {
    let conn = rusqlite::Connection::open(data_dir.join("server.db")).unwrap();
    conn.execute_batch("ALTER TABLE account ADD COLUMN later TEXT")
        .unwrap();
    let next = talkloft_sync_server::db::SCHEMA_VERSION + 1;
    conn.pragma_update(None, "user_version", next).unwrap();
}

#[test]
fn migrate_creates_and_upgrades_the_database() {
    let dir = tempfile::tempdir().unwrap();
    let status = || ok(dir.path(), &["migrate", "status"]);
    assert!(status().contains("none yet"));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

    assert!(ok(dir.path(), &["migrate"]).contains("from version 0"));
    assert!(ok(dir.path(), &["migrate"]).contains("nothing to do"));
    assert!(status().contains("up to date"), "{}", status());

    next_version(dir.path());
    let before = std::fs::read(dir.path().join("server.db")).unwrap();
    assert!(status().contains("newer than this server"), "{}", status());
    let error = fails(dir.path(), &["migrate"]);
    assert!(error.contains("newer"), "{error}");
    assert_eq!(std::fs::read(dir.path().join("server.db")).unwrap(), before);
    ok(dir.path(), &["account", "list"]);
}

#[test]
fn migrate_refuses_an_old_data_folder_and_names_the_move() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("sync.db"), b"old").unwrap();
    for args in [["migrate"].as_slice(), &["migrate", "status"]] {
        let error = fails(dir.path(), args);
        assert!(error.contains("import-legacy"), "{error}");
    }
    assert!(!dir.path().join("server.db").exists());
}

/// 판을 올리지 않기로 한 서버와 명령은 옛 판의 DB 를 건드리지 않고 할 일을 알린다.
#[test]
fn without_migrate_on_start_an_old_database_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let refused = |args: &[&str]| {
        let mut command = binary(dir.path());
        command.env("MIGRATE_ON_START", "false").args(args);
        let output = command.output().unwrap();
        assert!(!output.status.success(), "{args:?}: {output:?}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains("talkloft-server migrate`"), "{error}");
    };
    refused(&["serve", "--listen", "127.0.0.1:0"]);
    refused(&["account", "list"]);
    assert!(!dir.path().join("server.db").exists());

    ok(dir.path(), &["migrate"]);
    let conn = rusqlite::Connection::open(dir.path().join("server.db")).unwrap();
    conn.pragma_update(None, "user_version", 2).unwrap();
    refused(&["serve", "--listen", "127.0.0.1:0"]);
    let version: u32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 2);

    conn.pragma_update(
        None,
        "user_version",
        talkloft_sync_server::db::SCHEMA_VERSION,
    )
    .unwrap();
    let off = [("MIGRATE_ON_START", "false")];
    let server = Serve::start_with(dir.path(), None, &off);
    server.wait_for("talkloft-server listening");
}

/// 앞 판으로 되돌린 서버. 새 판이 올린 DB 로도 뜨고 준비됐다고 답한다.
#[test]
fn serve_starts_on_a_newer_database() {
    let dir = tempfile::tempdir().unwrap();
    ok(dir.path(), &["migrate"]);
    next_version(dir.path());
    let server = Serve::start(dir.path(), None);
    server.wait_for("migrated by a newer server");
    let line = server.wait_for("talkloft-server listening");
    let port = port_of(&line);
    assert!(answer(port, "/ready").starts_with("HTTP/1.1 200"));
}

fn port_of(line: &str) -> u16 {
    let listen = line
        .split_whitespace()
        .find_map(|w| w.strip_prefix("listen="))
        .unwrap();
    listen.rsplit(':').next().unwrap().parse().unwrap()
}

fn answer(port: u16, path: &str) -> String {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    reply
}

/// 이미지는 `TALKLOFT_LISTEN` 을 스스로 넣는다. `PORT` 로 바꾼 서버를 `health` 가 같은 자리에서 찾아야 컨테이너가
/// 죽은 것으로 보이지 않는다.
#[test]
fn health_looks_where_serve_listens() {
    let dir = tempfile::tempdir().unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
        .to_string();
    let envs = [
        ("TALKLOFT_LISTEN", "127.0.0.1:1"),
        ("HOST", "0.0.0.0"),
        ("PORT", port.as_str()),
    ];
    let mut command = binary(dir.path());
    let mut child = command
        .envs(envs)
        .arg("serve")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let healthy = loop {
        let mut health = binary(dir.path());
        let output = health.envs(envs).arg("health").output().unwrap();
        if output.status.success() || Instant::now() > deadline {
            break output;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let _ = child.kill();
    let _ = child.wait();
    assert!(healthy.status.success(), "{healthy:?}");
}

#[test]
fn config_check_shows_the_values_and_every_problem() {
    let dir = tempfile::tempdir().unwrap();
    let output = binary(dir.path())
        .args(["config", "check"])
        .env("PORT", "3000")
        .env(
            "TALKLOFT_PUBLIC_URL",
            "https://me:SECRETCANARY@talk.example.com/x@y",
        )
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    for expected in [
        "listen: 127.0.0.1:3000\n",
        "public address: https://****@talk.example.com/x@y\n",
        "sync: on\nrelay: on\nadmin console: off\n",
        "migrate on start: true\n",
        "database: none yet",
    ] {
        assert!(text.contains(expected), "{expected}: {text}");
    }
    let note = String::from_utf8(output.stderr).unwrap();
    assert!(note.contains("is now called PUBLIC_URL"), "{note}");
    assert!(!format!("{text}{note}").contains("SECRETCANARY"));

    support::write_relay_yaml(dir.path(), "stt: [");
    let output = binary(dir.path())
        .args(["config", "check"])
        .env("PORT", "http")
        .env("TALKLOFT_ROLES", "all")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8(output.stderr).unwrap();
    for name in ["PORT", "TALKLOFT_ROLES", "relay.yaml"] {
        assert!(error.contains(name), "{name}: {error}");
    }
}

/// 옛 이름만 쓰는 지금의 compose 도 그대로 돌고, 로그가 새 이름을 알린다.
#[test]
fn serve_announces_the_new_name_of_the_public_url() {
    let dir = tempfile::tempdir().unwrap();
    let old = [("TALKLOFT_PUBLIC_URL", "https://talk.example.com")];
    let server = Serve::start_with(dir.path(), None, &old);
    let line = server.wait_for("is now called PUBLIC_URL");
    assert!(!line.contains("talk.example.com"), "{line}");
    server.wait_for("talkloft-server listening");
}

#[test]
fn check_config_reads_the_file_in_the_data_folder() {
    let dir = tempfile::tempdir().unwrap();
    let text = ok(dir.path(), &["check-config"]);
    assert!(
        text.contains("no upstream") && text.contains("ok"),
        "{text}"
    );

    let yaml = "llm:\n  - id: home\n    type: openai_compatible\n    base_url: http://127.0.0.1:9/v1\n    model: m\n";
    support::write_relay_yaml(dir.path(), yaml);
    let text = ok(dir.path(), &["check-config"]);
    assert!(text.contains("home") && text.ends_with("ok\n"), "{text}");

    support::write_relay_yaml(
        dir.path(),
        &format!("{yaml}    api_key: env:TALKLOFT_TEST_NOPE\n"),
    );
    let error = fails(dir.path(), &["check-config"]);
    assert!(error.contains("llm[0].api_key"), "{error}");

    support::write_relay_yaml(dir.path(), &format!("{yaml}    modle: x\n"));
    let error = fails(dir.path(), &["check-config"]);
    assert!(error.contains("llm[0].modle"), "{error}");
    assert!(!dir.path().join("server.db").exists());
}

#[test]
fn migrate_prints_the_counts_and_the_warnings() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("data");
    let error = fails(&target, &["import-legacy"]);
    assert!(error.contains("--sync-data"), "{error}");

    let config = root.path().join("relay.yaml");
    std::fs::write(
        &config,
        "llm:\n  - id: c\n    type: anthropic\n    model: m\n    api_key: env:TALKLOFT_TEST_NOPE\n    allow_cloud: true\n",
    )
    .unwrap();
    let text = ok(
        &target,
        &["migrate", "--relay-config", config.to_str().unwrap()],
    );
    for expected in [
        "Stop the old servers",
        "do not go back",
        "accounts: 0",
        "relay devices: 0",
        "llm[0].api_key",
    ] {
        assert!(text.contains(expected), "{expected}: {text}");
    }
}

/// 띄운 서버. 버리면 그 PID 를 끝낸다.
struct Serve {
    child: Child,
    lines: Receiver<String>,
}

impl Serve {
    fn start(data_dir: &Path, roles: Option<&str>) -> Self {
        Self::start_with(data_dir, roles, &[])
    }

    fn start_with(data_dir: &Path, roles: Option<&str>, envs: &[(&str, &str)]) -> Self {
        let mut command = binary(data_dir);
        command.envs(envs.iter().copied());
        command
            .args(["serve", "--listen", "127.0.0.1:0"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(roles) = roles {
            command.env("TALKLOFT_ROLES", roles);
        }
        let mut child = command.spawn().unwrap();
        let out = child.stdout.take().unwrap();
        let (send, lines) = channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        Self { child, lines }
    }

    /// `text` 가 든 다음 로그 줄.
    fn wait_for(&self, text: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = self
                .lines
                .recv_timeout(left)
                .unwrap_or_else(|e| panic!("no `{text}` line: {e}"));
            if line.contains(text) {
                return line;
            }
        }
    }

    #[cfg(unix)]
    fn signal(&self, name: &str) {
        let sent = Command::new("kill")
            .args([name, &self.child.id().to_string()])
            .status()
            .unwrap();
        assert!(sent.success());
    }
}

impl Drop for Serve {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(unix)]
#[test]
fn hangup_reads_relay_yaml_again() {
    let dir = tempfile::tempdir().unwrap();
    let server = Serve::start(dir.path(), None);
    server.wait_for("talkloft-server listening");
    support::write_relay_yaml(
        dir.path(),
        "llm:\n  - id: home\n    type: openai_compatible\n    base_url: http://127.0.0.1:9/v1\n    model: m\n",
    );
    server.signal("-HUP");
    let line = server.wait_for("relay.yaml loaded");
    assert!(line.contains("llm=1"), "{line}");
}

/// 받지 않는 `SIGHUP` 은 프로세스를 끝낸다. 뒤이어 보낸 `SIGTERM` 에 정상 종료하면 살아남은 것이다(번호가 낮은
/// `SIGHUP` 이 먼저 닿는다).
#[cfg(unix)]
#[test]
fn hangup_does_not_end_a_server_without_the_relay() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = Serve::start(dir.path(), Some("sync"));
    server.wait_for("talkloft-server listening");
    server.signal("-HUP");
    server.signal("-TERM");
    server.wait_for("talkloft-server stopped");
    let status = server.child.wait().unwrap();
    assert!(status.success(), "{status}");
}

#[test]
fn empty_roles_mean_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let server = Serve::start(dir.path(), Some(""));
    let line = server.wait_for("talkloft-server listening");
    assert!(line.contains("sync=true relay=true"), "{line}");
    assert!(!line.contains("127.0.0.1:0 "), "{line}");
}

/// 듣는다는 로그가 나온 때에는 이미 신호를 받는다. 기기 포트와 콘솔 포트가 모두 멈춰야 `stopped` 가 찍힌다.
#[cfg(unix)]
#[test]
fn a_stop_signal_right_after_listening_stops_both_ports_cleanly() {
    for signal in ["-INT", "-TERM"] {
        for _ in 0..5 {
            let dir = tempfile::tempdir().unwrap();
            let admin = [("TALKLOFT_ADMIN_LISTEN", "127.0.0.1:0")];
            let mut server = Serve::start_with(dir.path(), None, &admin);
            server.wait_for("admin console listening");
            server.wait_for("talkloft-server listening");
            server.signal(signal);
            server.wait_for("talkloft-server stopped");
            let status = server.child.wait().unwrap();
            assert!(status.success(), "{signal}: {status}");
        }
    }
}

fn usage(data_dir: &Path, args: &[&str]) -> serde_json::Value {
    let args = [&["usage", "--json"], args].concat();
    serde_json::from_str(&ok(data_dir, &args)).unwrap()
}

/// 릴레이를 켠 서버와 거기에 붙은 기기. 업스트림은 하나다.
#[cfg(unix)]
fn serve_with_relay(
    dir: &Path,
    upstream: &support::relay::FakeUpstream,
) -> (Serve, support::relay::Client) {
    support::write_relay_yaml(
        dir,
        &support::relay::yaml(&[("whisper", upstream)], &[("ollama", upstream)]),
    );
    let account = field(
        &ok(dir, &["account", "create", "--name", "Home"]),
        "account",
    )
    .to_owned();
    let made = ok(
        dir,
        &["device", "create", "--account", &account, "--name", "Phone"],
    );
    let server = Serve::start(dir, None);
    let port = port_of(&server.wait_for("talkloft-server listening"));
    let client = support::relay::Client {
        url: format!("http://127.0.0.1:{port}"),
        token: field(&made, "token").to_owned(),
        http: reqwest::Client::new(),
    };
    (server, client)
}

/// `SIGTERM` 이면 방금 받은 것과 열려 있던 세션까지 적고 끝난다.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_server_writes_the_last_usage() {
    use std::sync::atomic::Ordering;
    let upstream = support::relay::FakeUpstream::start();
    let dir = tempfile::tempdir().unwrap();
    let (mut server, client) = serve_with_relay(dir.path(), &upstream);
    assert_eq!(client.transcribe().await.status, 200);
    let session = client.open_ok(&support::relay::bundle()).await;
    client
        .chunk(&session, 0, support::relay::opus_chunk(0.5))
        .await;
    let started = Instant::now();
    while upstream.state.stt_calls.load(Ordering::SeqCst) < 2 {
        assert!(started.elapsed() < Duration::from_secs(10));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // 가짜 업스트림이 받은 뒤 답이 서버에 닿을 틈.
    tokio::time::sleep(Duration::from_millis(300)).await;
    server.signal("-TERM");
    server.wait_for("talkloft-server stopped");
    assert!(server.child.wait().unwrap().success());
    let row = &usage(dir.path(), &[])["rows"][0];
    assert_eq!(
        (&row["utterances"], &row["gateway_requests"]),
        (&1.into(), &1.into())
    );
    assert_eq!(row["audio_ms"], 1_513);
}

/// 갑자기 죽으면 마지막 몇 초만 잃는다. DB 는 멀쩡하다.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_killed_server_loses_only_the_last_seconds() {
    let upstream = support::relay::FakeUpstream::start();
    let dir = tempfile::tempdir().unwrap();
    let (mut server, client) = serve_with_relay(dir.path(), &upstream);
    assert_eq!(client.transcribe().await.status, 200);
    let started = Instant::now();
    while usage(dir.path(), &[])["rows"]
        .as_array()
        .unwrap()
        .is_empty()
    {
        assert!(started.elapsed() < Duration::from_secs(20), "never written");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(client.transcribe().await.status, 200);
    server.signal("-KILL");
    server.child.wait().unwrap();
    assert_eq!(usage(dir.path(), &[])["rows"][0]["gateway_requests"], 1);
}

#[test]
fn usage_shows_a_month_by_account_device_and_upstream() {
    let dir = tempfile::tempdir().unwrap();
    let home = field(
        &ok(dir.path(), &["account", "create", "--name", "Home"]),
        "account",
    )
    .to_owned();
    let work = field(
        &ok(dir.path(), &["account", "create", "--name", "Work"]),
        "account",
    )
    .to_owned();
    let made = ok(
        dir.path(),
        &["device", "create", "--account", &home, "--name", "Phone"],
    );
    let phone = field(&made, "device").to_owned();
    let db = rusqlite::Connection::open(dir.path().join("server.db")).unwrap();
    for (account, device, day, audio) in [
        (&home, phone.as_str(), "2026-11-30", 1),
        (&home, phone.as_str(), "2026-12-01", 20),
        (&home, "gone", "2026-12-31", 300),
        (&work, "D", "2026-12-15", 4_000),
    ] {
        db.execute(
            "INSERT INTO usage_day (account_id, device_id, day, audio_ms) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![account, device, day, audio],
        )
        .unwrap();
    }
    db.execute(
        "INSERT INTO upstream_day (account_id, device_id, day, role, upstream, model, calls, failed_calls)
         VALUES (?1, ?2, '2026-12-01', 'llm', 'claude', 'm', 5, 2)",
        [&home, &phone],
    )
    .unwrap();

    let table = ok(dir.path(), &["usage", "--month", "2026-12"]);
    let lines: Vec<Vec<&str>> = table.lines().map(|l| l.split('\t').collect()).collect();
    assert_eq!(lines.len(), 3, "{table}");
    let audio = lines[0].iter().position(|c| *c == "audio_ms").unwrap();
    assert_eq!((lines[1][1], lines[1][audio]), ("Home", "320"));
    assert_eq!((lines[2][1], lines[2][audio]), ("Work", "4000"));

    let by_device = usage(
        dir.path(),
        &["--month", "2026-12", "--by-device", "--account", &home],
    );
    let rows = by_device["rows"].as_array().unwrap();
    assert_eq!(
        (by_device["month"].as_str(), rows.len()),
        (Some("2026-12"), 2)
    );
    let named = rows.iter().find(|r| r["device"] == phone.as_str()).unwrap();
    assert_eq!(
        (&named["device_name"], &named["audio_ms"]),
        (&"Phone".into(), &20.into())
    );
    // 다른 계정으로 옮긴 기기는 이름이 없다.
    let gone = rows.iter().find(|r| r["device"] == "gone").unwrap();
    assert!(gone["device_name"].is_null());

    let upstream = usage(dir.path(), &["--month", "2026-12", "--upstream"]);
    assert_eq!(upstream["rows"][0]["upstream"], "claude");
    assert_eq!(upstream["rows"][0]["failed_calls"], 2);

    assert!(ok(dir.path(), &["usage", "--month", "2026-01"]).contains("no usage in 2026-01"));
    for wrong in ["2026", "2026-13", "2026-12-01", "26-12-1"] {
        let error = fails(dir.path(), &["usage", "--month", wrong]);
        assert!(error.contains("2026-12"), "{wrong}: {error}");
    }
    assert!(fails(dir.path(), &["usage", "--account", "nope"]).contains("no account nope"));
}

#[test]
fn account_limits_are_shown_changed_and_removed() {
    let dir = tempfile::tempdir().unwrap();
    let made = ok(dir.path(), &["account", "create", "--name", "Home"]);
    let id = field(&made, "account").to_owned();
    let limit = |args: &[&str]| ok(dir.path(), &[&["account", "limit", &id], args].concat());
    let shown = limit(&[]);
    assert!(shown.lines().all(|l| l.ends_with(": no limit")), "{shown}");

    let shown = limit(&["--audio-hours", "30", "--tokens", "0"]);
    assert_eq!(field(&shown, "audio hours per month"), "30");
    assert_eq!(field(&shown, "tokens per month"), "0");
    let shown = limit(&["--audio-hours", "none", "--concurrent", "2"]);
    assert_eq!(field(&shown, "audio hours per month"), "no limit");
    assert_eq!(field(&shown, "tokens per month"), "0");
    assert_eq!(field(&shown, "dictations at once"), "2");

    let command = ["account", "limit", id.as_str(), "--tokens"];
    for wrong in ["many", "1.5", "-1", "99999999999999"] {
        fails(dir.path(), &[command.as_slice(), &[wrong]].concat());
    }
    let error = fails(dir.path(), &["account", "limit", "nope", "--tokens", "1"]);
    assert!(error.contains("nope"), "{error}");
}

/// 믿는 프록시 뒤에서는 연결 시도를 보낸 주소마다 센다. 정하지 않으면 세지 않는다.
#[tokio::test(flavor = "multi_thread")]
async fn connection_attempts_are_counted_by_address_behind_a_trusted_proxy() {
    let attempt = async |port: u16, from: &str| {
        let body = r#"{"protocol":1,"code":"x","device_id":"D1","device_name":"Mac"}"#;
        let request = reqwest::Client::new()
            .post(format!("http://127.0.0.1:{port}/v1/connect/invite"))
            .header("content-type", "application/json")
            .header("x-forwarded-for", from)
            .body(body);
        request.send().await.unwrap().status().as_u16()
    };
    for (proxy, last) in [("loopback", 429), ("", 403)] {
        let dir = tempfile::tempdir().unwrap();
        let server = Serve::start_with(dir.path(), None, &[("TRUST_PROXY", proxy)]);
        let port = port_of(&server.wait_for("talkloft-server listening"));
        for _ in 0..30 {
            assert_eq!(attempt(port, "203.0.113.1").await, 403);
        }
        assert_eq!(attempt(port, "203.0.113.1").await, last, "{proxy:?}");
        assert_eq!(attempt(port, "203.0.113.2").await, 403);
    }
}
