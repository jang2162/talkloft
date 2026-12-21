//! 프록시 환경 변수가 켜져 있을 때 릴레이 요청이 어디로 가는지 본다(D-96, relay.md 「`RelayPipeline`(`talkloft-llm`)」).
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

/// `127.0.0.1` 에서 듣는 가짜 서버. 접속마다 요청 첫 줄을 적고 `status` 로 답한 뒤 끊는다. 첫 줄에는 목적지만 있다:
/// 프록시가 받으면 `CONNECT host:443 …`·`GET http://host/path …`, 서버가 직접 받으면 `GET /path …` 다.
fn recorder(status: &'static str) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut line = String::new();
            let _ = BufReader::new(&stream).read_line(&mut line);
            // 답하기 전에 적는다. 클라이언트가 답을 받았으면 그 줄은 이미 적혀 있다.
            log.lock().unwrap().push(line.trim_end().to_owned());
            let answer =
                format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    (port, seen)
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

/// 릴레이 주소는 `http://[::ffff:127.0.0.1]:<포트>`(IPv4-mapped IPv6)다. 패킷이 이 기계 밖으로 나가지 않으면서 고치기
/// 전후를 가르는 주소다.
/// - 고치기 전 판정(`is_loopback`)은 이 주소를 루프백으로 보지 않는다(`Ipv6Addr::is_loopback` 은 `::1` 만 참). 그래서
///   프록시로 갔다. 고친 판정은 스킴 `http` 로 프록시를 빼므로 `127.0.0.1` 리스너에 직접 닿는다.
/// - 클라이언트는 이 주소에 AF_INET6 소켓을 열고(hyper-util `Domain::for_address`), `IPV6_V6ONLY` 가 꺼진 소켓은
///   IPv4-mapped 목적지에 IPv4 로 붙는다. macOS 는 `net.inet6.ip6.v6only`, Linux 는 `net.ipv6.bindv6only` 가 그 기본값을
///   정하고 둘 다 기본 0 이다. 그래서 리스너는 `[::]` 가 아니라 `127.0.0.1` 이면 된다.
/// - 설정 검증(`relay_url_problem`)은 이 주소를 릴레이 주소로 받지 않는다. 판정과 배선만 보려는 시험용 주소다. 사설망
///   주소(`10.x`, `fd00::`)를 쓰면 SYN 이 기본 경로로 나가고 연결 시간 제한 3초를 기다린다.
#[tokio::test]
async fn plain_http_relays_skip_env_proxies_and_remote_https_still_uses_them() {
    let (proxy_port, via_proxy) = recorder("502 Bad Gateway");
    let (relay_port, direct) = recorder("418 I'm a teapot");
    let proxy = format!("http://127.0.0.1:{proxy_port}");
    // SAFETY: edition 2024 에서 `set_var`·`remove_var` 는 다른 스레드가 환경을 읽는 동안 부르면 정의되지 않은
    // 동작이라 `unsafe` 다. 가짜 서버 스레드는 환경을 읽지 않고, 클라이언트는 아직 만들지 않았다.
    unsafe {
        for name in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
            std::env::set_var(name, &proxy);
        }
        // 소문자는 대문자에 가려 읽히지 않지만 돌리는 셸의 값이 섞이지 않게 함께 지운다. `NO_PROXY` 가 이 주소를 빼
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
    let relay = format!("http://[::ffff:127.0.0.1]:{relay_port}");

    // 연결 확인(`relay_info`). 릴레이가 직접 받으면 418, 프록시를 거치면 502 다.
    let check = relay_info(&relay, Some(&token())).await;
    assert_eq!(check.unwrap_err(), RelayCheckError::Status(418));

    // 발화(`RelayPipeline`). 세션 열기가 릴레이에 직접 닿는다.
    let pipeline = RelayPipeline::new("home", &relay, Some(token()), None).unwrap();
    let error = pipeline
        .open(start(), CancelToken::new())
        .await
        .err()
        .expect("the fake relay refuses every session");
    assert_eq!(error, ProviderError::unavailable("http 418"));
    assert_eq!(
        *direct.lock().unwrap(),
        vec![
            "GET /v1/info HTTP/1.1".to_owned(),
            "POST /v1/pipeline/sessions HTTP/1.1".to_owned(),
        ]
    );
    assert_eq!(*via_proxy.lock().unwrap(), Vec::<String>::new());

    // 원격 `https`: 지금처럼 환경 변수 프록시로 간다(회사망에서는 프록시 없이 밖으로 못 나간다). 이것이 프록시
    // 설정이 이 프로세스에 걸려 있다는 대조군이기도 하다.
    let check = relay_info("https://relay.example.invalid", Some(&token())).await;
    assert!(check.is_err());
    assert_eq!(
        *via_proxy.lock().unwrap(),
        vec!["CONNECT relay.example.invalid:443 HTTP/1.1".to_owned()]
    );
}
