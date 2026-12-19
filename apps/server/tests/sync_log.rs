//! 서버 로그에 요청 본문·토큰·초대 코드·기기 이름이 남지 않는다(D-71 「서버」, phase2 「보안과 프라이버시」).
//! 시각, 계정·기기 ID, 요청 종류, 크기, 결과만 남는다. 전역 로그 받개를 걸므로 시험 파일을 따로 둔다.

mod support;

use std::io::Write;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use support::sync::*;
use talkloft_sync::{HttpTransport, Transport};
use talkloft_sync_proto::{Envelope, PROTOCOL_VERSION, PullRequest, PushRequest, PushRow, path};
use talkloft_sync_server::http::REQUEST_LOG_TARGET;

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

#[test]
fn request_log_keeps_kind_size_result_and_ids_but_no_bodies_or_secrets() {
    let captured = Captured::default();
    let writer = captured.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .init();

    let server = TestServer::start();
    let rt = runtime();
    let code = server.invite();
    let device_name = "Kim's-secret-laptop";
    let anonymous = HttpTransport::new(&server.url).unwrap();
    // 브라우저로 연 초대 링크(경로에 코드가 든다).
    rt.block_on(async {
        reqwest::get(format!("{}{}{code}", server.url, path::INVITE_LINK_PREFIX))
            .await
            .unwrap()
    });
    let connected = rt
        .block_on(anonymous.connect_invite(&code, "DEV1", device_name))
        .unwrap();
    let mut t = anonymous.with_device_token(connected.device_token.clone());
    let link = rt.block_on(t.create_link_token()).unwrap().link_token;
    let row_id = "ROWIDMARKERqwertyuiop";
    let ciphertext = STANDARD.encode("CIPHERTEXT-MARKER-0123456789");
    rt.block_on(t.push(PushRequest {
        protocol: PROTOCOL_VERSION,
        rows: vec![PushRow {
            base_seq: None,
            envelope: Envelope {
                row_id: row_id.into(),
                collection: "vocabulary_term".into(),
                key_version: 1,
                nonce: STANDARD.encode([3u8; 24]),
                ciphertext: ciphertext.clone(),
            },
            replaces: None,
        }],
    }))
    .unwrap();
    rt.block_on(t.pull(PullRequest {
        protocol: PROTOCOL_VERSION,
        since: 0,
        limit: 10,
    }))
    .unwrap();
    // 실패한 요청도 한 줄이다.
    let _ = rt.block_on(
        HttpTransport::new(&server.url)
            .unwrap()
            .with_device_token("WRONG-TOKEN-MARKER")
            .devices(),
    );
    drop(server);

    let log = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    let request_lines: Vec<&str> = log
        .lines()
        .filter(|l| l.contains(REQUEST_LOG_TARGET))
        .collect();
    // 초대 안내·초대 연결·연결 토큰·푸시·풀·거절된 기기 목록.
    assert_eq!(request_lines.len(), 6, "{log}");
    let push = request_lines
        .iter()
        .find(|l| l.contains("kind=/v1/push"))
        .unwrap();
    for field in [
        "status=200",
        "request_bytes=",
        "response_bytes=",
        "elapsed_ms=",
    ] {
        assert!(push.contains(field), "{push}");
    }
    assert!(
        push.contains(&format!("account=\"{}\"", connected.account_id)),
        "{push}"
    );
    assert!(push.contains("device=\"DEV1\""), "{push}");
    assert!(
        request_lines
            .iter()
            .any(|l| l.contains("kind=/invite/{code}") && l.contains("status=200")),
        "{log}"
    );
    assert!(
        request_lines
            .iter()
            .any(|l| l.contains("status=401") && l.contains("Unauthorized")),
        "{log}"
    );

    for secret in [
        code.as_str(),
        connected.device_token.as_str(),
        link.as_str(),
        "WRONG-TOKEN-MARKER",
        device_name,
        row_id,
        ciphertext.as_str(),
        "CIPHERTEXT-MARKER",
        "vocabulary_term",
    ] {
        assert!(!log.contains(secret), "log contains {secret:?}:\n{log}");
    }
}
