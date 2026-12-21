//! 프록시 환경 변수가 켜져 있을 때 릴레이 요청이 어디로 가는지 본다(D-96, relay.md 「기기 쪽 클라이언트」).
//!
//! 프록시 환경 변수는 프로세스 전체에 걸리므로 이 파일(시험 바이너리 하나)에는 시험을 하나만 둔다. 다른 시험과
//! 같은 프로세스에서 돌면 그 시험의 요청까지 가짜 프록시로 간다.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use serde_json::json;
use talkloft_core::{
    CancelToken, PipelineBundle, PipelineProvider, PipelineStart, ProviderError, Sensitive,
};
use talkloft_llm::{RelayCheckError, RelayPipeline, SecretString, relay_info};

/// 루프백에서 듣는 가짜 프록시. 접속마다 요청 첫 줄을 적고 502 로 끊는다. 첫 줄에는 목적지만 있다
/// (`CONNECT host:443 …`, 평문이면 `GET http://host/path …`).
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

fn token() -> SecretString {
    SecretString::from("relay-token-made-up")
}

fn start() -> PipelineStart {
    PipelineStart {
        bundle: PipelineBundle {
            schema: 2,
            value: Sensitive::new(json!({})),
        },
        profile_id: None,
        app_id: None,
        language: None,
        started_at_ms: 1_764_000_000_000,
    }
}

/// 사설망 주소는 시험 기계에서 닿지 않아도 된다. 프록시를 거치지 않으면 직접 연결하다 실패하고(연결 시간 제한 3초
/// 안), 거치면 가짜 프록시가 그 줄을 적고 502 로 답한다. 가르는 것은 가짜 프록시의 기록과 오류 분류다.
#[tokio::test]
async fn plain_http_relays_skip_env_proxies_and_remote_https_still_uses_them() {
    let (proxy, seen) = fake_proxy();
    // SAFETY: edition 2024 에서 `set_var`·`remove_var` 는 다른 스레드가 환경을 읽는 동안 부르면 정의되지 않은
    // 동작이라 `unsafe` 다. 가짜 프록시 스레드는 환경을 읽지 않고, 클라이언트는 아직 만들지 않았다.
    unsafe {
        for name in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
            std::env::set_var(name, &proxy);
        }
        // 소문자는 대문자에 가려 읽히지 않지만 돌리는 셸의 값이 섞이지 않게 함께 지운다. `NO_PROXY` 가 사설망을 빼
        // 주면 고치기 전에도 통과하고, `REQUEST_METHOD` 가 있으면 reqwest 가 환경 변수 프록시를 모두 무시한다.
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

    // 사설망 `http` 릴레이의 연결 확인(`relay_info`). 프록시를 거치면 `Status(502)` 다.
    let check = relay_info("http://[fd00::1]:9", Some(&token())).await;
    assert_eq!(check.unwrap_err(), RelayCheckError::Connect);

    // 사설망 `http` 릴레이의 발화(`RelayPipeline`). 프록시를 거치면 `http 502` 다.
    let pipeline =
        RelayPipeline::new("home", "http://10.255.255.1:9", Some(token()), None).unwrap();
    let error = pipeline
        .open(start(), CancelToken::new())
        .await
        .err()
        .expect("nothing listens on the relay address");
    assert_eq!(error, ProviderError::unavailable("connect failed"));
    assert_eq!(*seen.lock().unwrap(), Vec::<String>::new());

    // 원격 `https`: 지금처럼 환경 변수 프록시로 간다(회사망에서는 프록시 없이 밖으로 못 나간다). 이것이 프록시
    // 설정이 이 프로세스에 걸려 있다는 대조군이기도 하다.
    let check = relay_info("https://relay.example.invalid", Some(&token())).await;
    assert!(check.is_err());
    assert_eq!(
        *seen.lock().unwrap(),
        vec!["CONNECT relay.example.invalid:443 HTTP/1.1".to_owned()]
    );
}
