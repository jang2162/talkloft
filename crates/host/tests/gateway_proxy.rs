//! 프록시 환경 변수가 켜져 있을 때 게이트웨이 제공자(「릴레이 주소 쓰기」로 만든 `openai_compatible` STT·LLM, 키
//! `keychain:relay-<id>`)의 요청이 어디로 가는지 본다(D-97). 조립(`Assembly`)부터 지나므로 host 가 키 참조로 판정한 것이
//! llm 의 클라이언트까지 가는지를 함께 본다.
//!
//! 프록시 환경 변수는 프로세스 전체에 걸리므로 이 파일(시험 바이너리 하나)에는 시험을 하나만 둔다. 본보기는
//! `crates/llm/tests/relay_proxy.rs` 다.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, UdpSocket};
use std::sync::{Arc, Mutex};

use secrecy::SecretString;
use serde_json::json;
use talkloft_config::Platform;
use talkloft_config::pipeline::relay_url_problem;
use talkloft_core::{CancelToken, ChatMessage, ChatRole, LlmRequest, Sensitive, SttRequest};
use talkloft_host::secrets::{MemorySecretStore, SecretStore};
use talkloft_host::{Assembly, Secrets, SttCheckRequest};

/// `ip` 에서 듣는 가짜 서버. 접속마다 요청 첫 줄을 적고 `status` 로 답한 뒤 끊는다. 첫 줄에는 목적지만 있다:
/// 프록시가 받으면 `CONNECT host:443 …`·`POST http://host/path …`, 서버가 직접 받으면 `POST /path …` 다.
fn recorder(ip: IpAddr, status: &'static str) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind((ip, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            // 머리를 끝까지 읽고 답한다. 본문을 다 보내기 전에 끊으면 클라이언트가 답 대신 쓰기 오류를 볼 수 있다.
            let mut length = 0;
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header == "\r\n" {
                    break;
                }
                if let Some((name, value)) = header.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    length = value.trim().parse().unwrap_or(0);
                }
            }
            let _ = std::io::copy(&mut (&mut reader).take(length), &mut std::io::sink());
            // 답하기 전에 적는다. 클라이언트가 답을 받았으면 그 줄은 이미 적혀 있다.
            log.lock().unwrap().push(line.trim_end().to_owned());
            let answer =
                format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    (port, seen)
}

/// 이 기계의 사설망 IPv4(config `relay_url_problem` 이 `http` 로 받는 주소). 그 주소로 가는 연결은 OS 가 루프백으로
/// 돌려 기계 밖으로 나가지 않는다. UDP `connect` 는 경로만 고르고 패킷을 보내지 않는다. 없으면 `None` 이다.
fn own_private_ipv4() -> Option<IpAddr> {
    [
        "10.255.255.1:9",
        "192.168.255.1:9",
        "172.31.255.1:9",
        "100.127.255.1:9",
    ]
    .into_iter()
    .find_map(|target| {
        let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
        socket.connect(target).ok()?;
        let ip = socket.local_addr().ok()?.ip();
        let private = !ip.is_loopback()
            && !ip.is_unspecified()
            && relay_url_problem(&format!("http://{ip}")).is_none();
        private.then_some(ip)
    })
}

fn stt_request() -> SttRequest {
    SttRequest {
        pcm: vec![0.0_f32; 1600].into(),
        language: None,
        vocabulary: Vec::new(),
        context_terms: 0,
        context_prompt: None,
    }
}

fn llm_request() -> LlmRequest {
    LlmRequest {
        system: Sensitive::new("s".to_owned()),
        messages: vec![ChatMessage {
            role: ChatRole::User,
            content: Sensitive::new("u".to_owned()),
        }],
        temperature: 0.0,
        max_output_tokens: 8,
    }
}

/// `gateway` 를 주소로 하는 STT·LLM 제공자를 둘씩 둔다: `relay-*` 는 키가 릴레이 토큰(`keychain:relay-home`), `other-*` 는
/// 직접 넣은 키(`keychain:openai`)다. `remote-llm` 은 릴레이 토큰을 원격 `https` 게이트웨이에 쓴다.
fn assembly(gateway: &str) -> (Assembly, Secrets) {
    let mut set = talkloft_config::settings::initial_settings(Platform::MacOs)
        .to_config_set(Platform::MacOs)
        .unwrap()
        .value;
    let provider = |base_url: &str, key: &str| json!({ "type": "openai_compatible", "base_url": base_url, "model": "relay", "api_key": key });
    for (id, key) in [
        ("relay-stt", "keychain:relay-home"),
        ("other-stt", "keychain:openai"),
    ] {
        set.config.stt.providers.insert(
            id.into(),
            serde_json::from_value(provider(gateway, key)).unwrap(),
        );
    }
    for (id, base_url, key) in [
        ("relay-llm", gateway, "keychain:relay-home"),
        ("other-llm", gateway, "keychain:openai"),
        (
            "remote-llm",
            "https://relay.example.invalid/v1",
            "keychain:relay-home",
        ),
    ] {
        set.config.llm.providers.insert(
            id.into(),
            serde_json::from_value(provider(base_url, key)).unwrap(),
        );
    }
    // 체인에 두어 조립이 미리 만들게 한다(`Assembly::llm_provider`).
    set.config.llm.chain = ["relay-llm", "other-llm", "remote-llm"]
        .map(str::to_owned)
        .to_vec();
    let store = Arc::new(MemorySecretStore::new());
    // 지어낸 값이다. 연결 기록(D-93)이 없는 릴레이 토큰이라 어느 주소에도 실린다(0.2.0 이하에서 연결한 토큰과 같다).
    store
        .set("relay-home", &SecretString::from("relay-token-made-up"))
        .unwrap();
    store
        .set("openai", &SecretString::from("sk-made-up"))
        .unwrap();
    let secrets = Secrets::new(store, |_| None::<OsString>);
    (Assembly::build(Arc::new(set), &secrets).unwrap(), secrets)
}

/// STT 는 전사 요청과 설정 화면의 연결 확인(`SttCheckRequest`, 같은 주소로 가는 전사 요청)을, LLM 은 정리 요청(`client`)과
/// 준비 운전(`warm_up_client`)을 한 번씩 보낸다. 결과는 보지 않는다(가짜 서버라 모두 실패한다).
async fn send(assembly: &Assembly, secrets: &Secrets, stt: Option<&str>, llm: &str) {
    if let Some(id) = stt {
        let stt = assembly.remote_stt(id).unwrap();
        let _ = stt.transcribe(stt_request(), CancelToken::new()).await;
        let check = SttCheckRequest::resolving(assembly.config(), secrets, Some(id)).unwrap();
        let _ = check.send().await;
    }
    let llm = assembly.llm_provider(llm).unwrap();
    let _ = llm.complete(llm_request(), CancelToken::new()).await;
    let _ = llm.warm_up(CancelToken::new()).await;
}

/// 게이트웨이 주소는 이 기계의 사설망 IPv4 다(`http://<그 주소>:<포트>/v1`). 고치기 전 판정(루프백만)은 이 주소를 프록시로
/// 보냈고, 고친 판정은 키가 릴레이 토큰일 때만 프록시를 뺀다. 그 주소가 없는 기계(오프라인, IPv6 만)에서는 직접 연결
/// 부분만 건너뛰고 나머지(릴레이 키가 아니면 프록시, 원격 `https` 는 `CONNECT`)는 그대로 본다.
#[tokio::test]
async fn relay_token_gateways_on_private_http_skip_env_proxies() {
    let loopback = IpAddr::from([127, 0, 0, 1]);
    let (proxy_port, via_proxy) = recorder(loopback, "502 Bad Gateway");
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

    let own = own_private_ipv4();
    let (gateway, direct) = match own {
        Some(ip) => {
            let (port, direct) = recorder(ip, "418 I'm a teapot");
            (format!("http://{ip}:{port}"), Some(direct))
        }
        // CI 에서는 건너뛰지 않는다. 시험 도구는 통과한 시험의 출력을 가리므로, 건너뛰어도 CI 로그에 흔적이 남지 않는다.
        // GitHub 러너는 `CI=true` 를 둔다.
        None if std::env::var_os("CI").is_some() => panic!(
            "gateway_proxy: no private IPv4 on this CI machine, so the direct-connection check cannot run"
        ),
        None => {
            eprintln!(
                "gateway_proxy: no private IPv4 on this machine, skipped the direct-connection check"
            );
            // 릴레이 키가 아닌 제공자만 보낸다. 프록시가 받으므로 이 주소로는 패킷이 가지 않는다.
            ("http://100.64.0.1:8787".to_owned(), None)
        }
    };
    let (assembly, secrets) = assembly(&format!("{gateway}/v1"));

    if let Some(direct) = &direct {
        // 릴레이 토큰을 쓰는 게이트웨이: 사설망 `http` 라 가짜 게이트웨이에 직접 닿는다.
        send(&assembly, &secrets, Some("relay-stt"), "relay-llm").await;
        assert_eq!(
            *direct.lock().unwrap(),
            vec![
                "POST /v1/audio/transcriptions HTTP/1.1".to_owned(),
                "POST /v1/audio/transcriptions HTTP/1.1".to_owned(),
                "POST /v1/chat/completions HTTP/1.1".to_owned(),
                "POST /v1/chat/completions HTTP/1.1".to_owned(),
            ]
        );
        assert_eq!(*via_proxy.lock().unwrap(), Vec::<String>::new());
        direct.lock().unwrap().clear();
    }

    // 같은 주소라도 직접 넣은 키를 쓰는 제공자는 지금처럼 프록시로 간다.
    send(&assembly, &secrets, Some("other-stt"), "other-llm").await;
    assert_eq!(
        *via_proxy.lock().unwrap(),
        vec![
            format!("POST {gateway}/v1/audio/transcriptions HTTP/1.1"),
            format!("POST {gateway}/v1/audio/transcriptions HTTP/1.1"),
            format!("POST {gateway}/v1/chat/completions HTTP/1.1"),
            format!("POST {gateway}/v1/chat/completions HTTP/1.1"),
        ]
    );
    if let Some(direct) = &direct {
        assert_eq!(*direct.lock().unwrap(), Vec::<String>::new());
    }
    via_proxy.lock().unwrap().clear();

    // 원격 `https` 게이트웨이: 릴레이 토큰이어도 지금처럼 프록시로 간다(회사망에서는 프록시 없이 밖으로 못 나간다).
    send(&assembly, &secrets, None, "remote-llm").await;
    assert_eq!(
        *via_proxy.lock().unwrap(),
        vec!["CONNECT relay.example.invalid:443 HTTP/1.1".to_owned(); 2]
    );
}
