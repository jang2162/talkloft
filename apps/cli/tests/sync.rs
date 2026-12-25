//! `talkloft sync status·now` 를 실행 파일로 돌리는 시험(D-71). 설정 DB는 앱 대신 `common::settings_db` 가 만든다.
//! 서버에 닿는 동기화(`now` 가 연결한 뒤)는 보안 저장소(키체인)를 읽으므로 여기서 돌리지 않는다 — host 시험이 메모리
//! 서버로 본다.

mod common;

use std::path::PathBuf;
use std::process::Output;

use common::Sandbox;
use serde_json::Value;
use talkloft_store::{SettingsStore, UnixMillis};

struct Home {
    sandbox: Sandbox,
}

impl Home {
    fn new() -> Self {
        let home = Self {
            sandbox: Sandbox::new(),
        };
        common::settings_db(&home.data_dir(), &[]);
        home
    }

    fn data_dir(&self) -> PathBuf {
        self.sandbox.path().join("data")
    }

    fn talkloft(&self, args: &[&str]) -> Output {
        let data_dir = self.data_dir();
        let mut all = vec!["sync"];
        all.extend_from_slice(args);
        all.extend(["--data-dir", data_dir.to_str().unwrap()]);
        self.sandbox.command().args(&all).output().unwrap()
    }
}

fn json_of(o: &Output) -> Value {
    let text = String::from_utf8(o.stdout.clone()).unwrap();
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text}"))
}

#[test]
fn status_before_connecting_says_so_and_now_sends_nothing() {
    let home = Home::new();
    let status = home.talkloft(&["status", "--json"]);
    assert!(status.status.success());
    let value = json_of(&status);
    assert_eq!(value["connection"], Value::Null);
    assert_eq!(value["pending"], 0);

    let text = home.talkloft(&["status"]);
    assert!(
        String::from_utf8_lossy(&text.stdout).contains("연결하지 않았습니다"),
        "{text:?}"
    );

    let now = home.talkloft(&["now", "--json"]);
    assert!(!now.status.success());
    assert_eq!(json_of(&now)["error"]["kind"], "not_connected");
}

#[test]
fn status_after_connecting_reads_the_settings_db_only() {
    let home = Home::new();
    let path = SettingsStore::path_in(home.data_dir());
    let mut store = SettingsStore::open_existing(&path).unwrap();
    // 앱이 초대로 붙은 것과 같은 연결(서버에 닿지 않는 주소 — status 는 묻지 않는다).
    let device = "01JAAAAAAAAAAAAAAAAAAAAAAA".parse().unwrap();
    store
        .write(device, |w| {
            w.set_sync_connection(
                "http://127.0.0.1:9",
                "01JACCOUNT0000000000000000",
                device,
                UnixMillis::now(),
            )
        })
        .unwrap();
    drop(store);

    let value = json_of(&home.talkloft(&["status", "--json"]));
    assert_eq!(value["connection"]["server_url"], "http://127.0.0.1:9");
    // 처음 값(기본 프로필·사전·프롬프트)은 아직 올리지 않았다.
    assert!(value["pending"].as_u64().unwrap() > 0, "{value}");
    let scopes: Vec<&str> = value["scopes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["scope"].as_str().unwrap())
        .collect();
    assert_eq!(scopes, ["profiles", "dictionary", "prompts", "history"]);
    // 기록 몫(D-71 작업 D)은 사람이 켤 때까지 꺼져 있다.
    assert_eq!(value["scopes"][3]["enabled"], false);
    assert_eq!(value["last_error"], Value::Null);
    // 키 칸은 보안 저장소를 읽지 않으므로 「모름」이다(D-79 리뷰 F4). 글 출력도 그렇게 밝힌다.
    for field in ["key_version", "needs_key", "rotating"] {
        assert_eq!(value[field], Value::Null, "{field}: {value}");
    }
    let text = home.talkloft(&["status"]);
    assert!(
        String::from_utf8_lossy(&text.stdout).contains("보안 저장소를 읽지 않습니다"),
        "{text:?}"
    );
}

#[test]
fn status_without_a_settings_db_fails_without_creating_one() {
    let sandbox = Sandbox::new();
    let data_dir = sandbox.path().join("empty");
    std::fs::create_dir_all(&data_dir).unwrap();
    let out = sandbox
        .command()
        .args(["sync", "status", "--json", "--data-dir"])
        .arg(&data_dir)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(json_of(&out)["error"]["message"].is_string());
    assert!(!SettingsStore::path_in(&data_dir).exists());
}

/// D-79: 키 교체·복구 명령은 복구 암호문구를 인자로 받지 않고, 서버에 닿기 전의 오류는 서버 없이 끝난다.
#[test]
fn key_commands_take_the_passphrase_from_stdin_only_and_fail_before_any_request() {
    use std::io::Write;
    let home = Home::new();
    // 복구본을 어떻게 할지 정하지 않은 키 교체는 clap 이 거절한다.
    let rotate = home.talkloft(&["rotate-key"]);
    assert!(!rotate.status.success());
    assert!(
        String::from_utf8_lossy(&rotate.stderr).contains("--passphrase-stdin"),
        "{rotate:?}"
    );

    let run_with_stdin = |args: &[&str], input: &str| -> Output {
        let data_dir = home.data_dir();
        let mut all = vec!["sync"];
        all.extend_from_slice(args);
        all.extend(["--data-dir", data_dir.to_str().unwrap()]);
        let mut child = home
            .sandbox
            .command()
            .args(&all)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    let canary = "canary-cli-passphrase-77";
    // 복구 초대 링크의 모양이 틀리면 서버에 묻지 않고 끝난다. 암호문구는 출력 어디에도 없다.
    let bad = run_with_stdin(
        &["recover", "https://example.com/invite/abc", "--json"],
        &format!("{canary}\n"),
    );
    assert!(!bad.status.success());
    assert_eq!(json_of(&bad)["error"]["kind"], "bad_recovery_link");
    let unlock = run_with_stdin(&["unlock", "--json"], &format!("{canary}\n"));
    assert!(!unlock.status.success());
    assert_eq!(json_of(&unlock)["error"]["kind"], "not_connected");
    for o in [&bad, &unlock] {
        let all = format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        assert!(!all.contains(canary), "{all}");
    }
    // 빈 표준 입력은 암호문구가 없는 것이다.
    let empty = run_with_stdin(&["unlock", "--json"], "");
    assert!(!empty.status.success());
    assert_eq!(json_of(&empty)["error"]["kind"], "cli");
}
