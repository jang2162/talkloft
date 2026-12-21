//! 프록시 환경 변수가 켜져 있을 때 동기화 요청이 어디로 가는지 본다(sync.md 「HTTP 와 인증」의 「프록시」).
//!
//! 프록시 환경 변수는 프로세스 전체에 걸리므로 이 파일(시험 바이너리 하나)에는 시험을 하나만 둔다. 다른 시험과
//! 같은 프로세스에서 돌면 그 시험의 요청까지 가짜 프록시로 간다.

mod support;

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use support::sync::*;
use talkloft_sync::{HttpTransport, TransportError};

const T0: i64 = 1_800_000_000_000;

/// 루프백에서 듣는 가짜 프록시. 접속마다 요청 첫 줄을 적고 502 로 끊는다. 첫 줄에는 목적지만 있다
/// (`CONNECT host:443 …`, 평문이면 `POST http://host/path …`).
fn fake_proxy() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut line = String::new();
            let _ = BufReader::new(&stream).read_line(&mut line);
            // 답하기 전에 적는다. 클라이언트가 502 를 받았으면 그 줄은 이미 적혀 있다.
            log.lock().unwrap().push(line.trim_end().to_owned());
            let _ = stream.write_all(b"HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\n\r\n");
        }
    });
    (url, seen)
}

#[test]
fn plain_http_sync_skips_env_proxies_and_remote_https_still_uses_them() {
    let (proxy, seen) = fake_proxy();
    // SAFETY: edition 2024 에서 `set_var`·`remove_var` 는 다른 스레드가 환경을 읽는 동안 부르면 정의되지 않은
    // 동작이라 `unsafe` 다. 가짜 프록시 스레드는 환경을 읽지 않고, 서버·런타임 스레드는 아직 띄우지 않았다.
    unsafe {
        for name in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
            std::env::set_var(name, &proxy);
        }
        // 소문자는 대문자에 가려 읽히지 않지만 돌리는 셸의 값이 섞이지 않게 함께 지운다. `NO_PROXY` 가
        // 루프백을 빼 주면 고치기 전에도 통과하고, `REQUEST_METHOD` 가 있으면 reqwest 가 `HTTP_PROXY` 를 무시한다.
        for name in [
            "http_proxy",
            "https_proxy",
            "all_proxy",
            "NO_PROXY",
            "no_proxy",
            "REQUEST_METHOD",
        ] {
            std::env::remove_var(name);
        }
    }

    // 루프백 `http` 서버: 연결·푸시가 프록시 없이 서버에 닿는다.
    let server = TestServer::start();
    let code = server.invite();
    let mut a = Device::join(
        "A",
        1,
        &shared_key(),
        &server,
        Join::Invite(&code),
        ManualClock::at(T0),
    );
    a.edit(|t| t.put_profile("work", "V", r#"{"v":"A"}"#));
    a.push();
    assert_eq!(server.rows(&a.account_id).len(), 1);
    assert_eq!(*seen.lock().unwrap(), Vec::<String>::new());

    // 원격 `https`: 지금처럼 환경 변수 프록시로 간다(회사망에서는 프록시 없이 밖으로 못 나간다).
    let remote = HttpTransport::new("https://sync.example.invalid").unwrap();
    let result = runtime().block_on(remote.connect_invite("made-up-code", "device-x", "X"));
    assert!(
        matches!(result, Err(TransportError::Unreachable(_))),
        "{result:?}"
    );
    let seen = seen.lock().unwrap().clone();
    assert!(!seen.is_empty());
    for line in &seen {
        assert!(
            line.starts_with("CONNECT sync.example.invalid:443 "),
            "{seen:?}"
        );
    }
}
