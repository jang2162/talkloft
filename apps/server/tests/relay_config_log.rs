//! `relay.yaml` 을 읽은 결과의 로그: 거절한 까닭을 줄마다 남기되 주소·비밀번호는 싣지 않고, 읽은 것과 비어 있는
//! 것을 가른다. 전역 로그 받개를 걸므로 시험 파일을 따로 둔다.

mod support;

use std::io::Write;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Captured {
    /// 앞서 가져간 뒤에 남은 로그.
    fn take(&self) -> String {
        String::from_utf8(std::mem::take(&mut *self.0.lock().unwrap())).unwrap()
    }
}

/// URL 을 읽으면 호스트가 소문자가 되므로 대소문자를 가리지 않는다.
fn leaks(log: &str) -> bool {
    log.to_ascii_lowercase().contains("canary")
}

const CLOUD: &str = "llm:\n  - id: a\n    type: openai_compatible\n    base_url: http://HOSTCANARY.example/v1\n    model: m\n  - id: b\n    type: openai_compatible\n    base_url: http://u:PWCANARY@127.0.0.1/v1\n    model: m\n";

const READY: &str = "llm:\n  - id: home\n    type: openai_compatible\n    base_url: http://127.0.0.1:9/v1\n    model: m\n";

#[tokio::test]
async fn the_log_says_why_a_config_was_refused_without_addresses() {
    let captured = Captured::default();
    let writer = captured.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .init();

    let dir = tempfile::tempdir().unwrap();
    let path = support::write_relay_yaml(dir.path(), CLOUD);
    let server = support::open(dir.path(), "relay");
    let relay = server.relay.as_ref().unwrap();
    let log = captured.take();
    for place in ["llm[0]", "llm[1].base_url"] {
        let line = log.lines().find(|l| l.contains(place)).expect(&log);
        assert!(line.contains("starting with no upstreams"), "{line}");
    }
    assert!(!leaks(&log), "{log}");

    relay.reload();
    let log = captured.take();
    assert!(log.contains("keeping the previous upstreams"), "{log}");
    assert!(log.contains("llm[0]") && !leaks(&log), "{log}");

    std::fs::write(
        &path,
        format!("{READY}    api_key: env:TALKLOFT_TEST_NOPE\n"),
    )
    .unwrap();
    relay.reload();
    let log = captured.take();
    assert!(
        log.contains("llm[0].api_key") && log.contains("TALKLOFT_TEST_NOPE"),
        "{log}"
    );

    std::fs::write(&path, READY).unwrap();
    relay.reload();
    let log = captured.take();
    assert!(
        log.contains("relay.yaml loaded") && log.contains("stt=0 llm=1"),
        "{log}"
    );

    std::fs::remove_file(&path).unwrap();
    relay.reload();
    let log = captured.take();
    assert!(log.contains("missing or lists no upstream"), "{log}");
    assert!(!log.contains("relay.yaml loaded"), "{log}");
}
