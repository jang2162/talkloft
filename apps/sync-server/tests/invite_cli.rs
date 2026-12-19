//! 관리 명령 `invite create` 의 출력.

use std::process::{Command, Output};

fn create_invite(public_url: Option<&str>) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_talkloft-sync-server"));
    command
        .args(["--data-dir", dir.path().to_str().unwrap()])
        .args(["invite", "create"])
        .env_remove("TALKLOFT_SYNC_PUBLIC_URL");
    if let Some(url) = public_url {
        command.env("TALKLOFT_SYNC_PUBLIC_URL", url);
    }
    let output = command.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    output
}

#[test]
fn the_public_url_becomes_the_invite_link() {
    let output = create_invite(Some("https://sync.example.com/"));
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains("link: https://sync.example.com/invite/"),
        "{text}"
    );
}

/// compose 는 정하지 않은 주소를 빈 값으로 넘긴다. 주소 없는 링크를 찍지 않고 코드와 안내를 보인다.
#[test]
fn an_empty_public_url_shows_the_code_and_a_note() {
    for url in [None, Some("")] {
        let output = create_invite(url);
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(
            text.contains("code: ") && !text.contains("link: "),
            "{text}"
        );
        let note = String::from_utf8(output.stderr).unwrap();
        assert!(note.contains("--public-url"), "{note}");
    }
}
