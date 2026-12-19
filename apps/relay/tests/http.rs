//! 인증·본문 상한·`/v1/info`·게이트웨이 주소의 맞물림 시험.

mod support;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::json;
use support::*;
use talkloft_relay::{
    AppState, AuthError, Caller, RelayConfig, SessionSettings, TokenAuth, Upstreams,
};
use talkloft_relay_proto::{
    CHUNK_CONTENT_TYPE, MAX_CHUNK_BODY_BYTES, PROTOCOL_HEADER, PROTOCOL_VERSION, RelayInfo,
    UpstreamStatus, path,
};

/// 본문을 다 읽기 전에 거절될 요청. 서버가 답을 쓰고 연결을 닫으면 클라이언트가 아직 본문을 쓰는 중이라 쓰기가 RST 에
/// 막힐 수 있다(동기화 서버 판단 기록 「시험이 가끔 실패함」과 같은 경합). 기대한 상태 또는 끊긴 연결 둘 다 「거절됨」이다.
async fn rejected_before_reading(request: reqwest::RequestBuilder, status: u16) {
    match request.send().await {
        Ok(response) => assert_eq!(response.status().as_u16(), status),
        Err(e) => {
            let mut source: Option<&dyn std::error::Error> = Some(&e);
            let mut reset = false;
            while let Some(err) = source {
                if let Some(io) = err.downcast_ref::<std::io::Error>() {
                    reset |= matches!(
                        io.kind(),
                        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe
                    );
                }
                source = err.source();
            }
            assert!(reset, "unexpected error: {e:?}");
        }
    }
}

#[tokio::test]
async fn every_endpoint_but_health_needs_a_live_token() {
    let stt = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(&[("whisper", &stt)], &[]));
    let http = reqwest::Client::new();
    let health = http
        .get(format!("{}{}", relay.url, path::HEALTH))
        .send()
        .await
        .unwrap();
    assert_eq!(health.status().as_u16(), 200);
    for (method, route) in [
        ("POST", path::SESSIONS.to_owned()),
        ("GET", path::INFO.to_owned()),
        ("POST", path::finish("01JABCDEFGHJKMNPQRSTVWXYZ0")),
        ("POST", "/v1/chat/completions".to_owned()),
        ("POST", "/v1/audio/transcriptions".to_owned()),
        ("GET", "/v1/models".to_owned()),
    ] {
        let url = format!("{}{route}", relay.url);
        let request = if method == "GET" {
            http.get(&url)
        } else {
            http.post(&url)
        };
        let reply = request.send().await.unwrap();
        assert_eq!(reply.status().as_u16(), 401, "{route}");
        let body: serde_json::Value = reply.json().await.unwrap();
        assert_eq!(body["error"], "unauthorized");
    }
    let wrong = relay.client("not-a-relay-token-0123456789");
    assert_eq!(wrong.get(path::INFO).await.status, 401);
}

#[tokio::test]
async fn a_revoked_token_stops_working_at_once_and_sessions_belong_to_their_token() {
    let stt = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(&[("whisper", &stt)], &[]));
    let phone = relay.client(&relay.token("phone"));
    let laptop = relay.client(&relay.token("laptop"));
    let session = phone.open_ok(&bundle()).await;
    // 다른 토큰은 그 세션이 없는 것처럼 본다.
    let other = laptop.chunk(&session, 0, opus_chunk(0.2)).await;
    assert_eq!((other.status, other.error()), (404, "not_found"));
    assert_eq!(phone.chunk(&session, 0, opus_chunk(0.2)).await.status, 200);

    relay.auth.remove(&phone.token);
    let after = phone.chunk(&session, 1, opus_chunk(0.2)).await;
    assert_eq!((after.status, after.error()), (401, "unauthorized"));
    assert_eq!(phone.get(path::INFO).await.status, 401);
    assert_eq!(laptop.get(path::INFO).await.status, 200);
}

#[tokio::test]
async fn only_authenticated_requests_may_send_large_bodies() {
    let stt = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(&[("whisper", &stt)], &[]));
    let http = reqwest::Client::new();
    let big = vec![7u8; MAX_CHUNK_BODY_BYTES];
    // 토큰 없는 큰 조각·전사 요청은 본문을 읽기 전에 401 이다.
    rejected_before_reading(
        http.post(format!(
            "{}{}",
            relay.url,
            path::chunk("01JABCDEFGHJKMNPQRSTVWXYZ0", 0)
        ))
        .header(PROTOCOL_HEADER, "1")
        .header("content-type", CHUNK_CONTENT_TYPE)
        .body(big.clone()),
        401,
    )
    .await;
    rejected_before_reading(
        http.post(format!("{}{}", relay.url, path::SESSIONS))
            .bearer_auth("wrong-token-wrong-token-0000")
            .body(big.clone()),
        401,
    )
    .await;
    // 인증됐어도 작은 상한의 주소(`finish`)는 16 KiB 를 넘는 본문을 413 으로 끊는다.
    let client = relay.client(&relay.token("laptop"));
    let session = client.open_ok(&bundle()).await;
    rejected_before_reading(
        http.post(format!("{}{}", relay.url, path::finish(&session)))
            .bearer_auth(&client.token)
            .header("content-type", "application/json")
            .body(vec![b' '; 16 * 1024 + 1]),
        413,
    )
    .await;
    // 모르는 주소는 본문을 읽지 않고 404 다.
    rejected_before_reading(
        http.post(format!("{}/v1/nowhere", relay.url))
            .bearer_auth(&client.token)
            .body(vec![b' '; 64 * 1024]),
        404,
    )
    .await;
    // 인증된 조각은 큰 상한까지 받는다(작은 상한을 넘는 정상 조각).
    let chunk = opus_chunk(8.0);
    assert!(chunk.len() > 16 * 1024);
    assert_eq!(client.chunk(&session, 0, chunk).await.status, 200);
    let over = client
        .chunk(&session, 1, vec![0u8; MAX_CHUNK_BODY_BYTES + 1])
        .await;
    assert_eq!((over.status, over.error()), (413, "too_large"));
}

#[tokio::test]
async fn info_reports_each_upstream_without_secrets() {
    let stt = FakeUpstream::start();
    let llm = FakeUpstream::start();
    let mut config = yaml(&[("whisper", &stt)], &[("ollama", &llm)]);
    config.push_str(
        "  - id: claude\n    type: anthropic\n    model: claude-haiku-5-5\n    api_key: env:TALKLOFT_RELAY_TEST_KEY\n    allow_cloud: true\n",
    );
    // SAFETY: 이 시험만 이 변수를 쓴다.
    unsafe { std::env::set_var("TALKLOFT_RELAY_TEST_KEY", "sk-SECRET-KEY-CANARY") };
    let relay = TestRelay::start(&config);
    relay.wait_status("whisper", UpstreamStatus::Up).await;
    let client = relay.client(&relay.token("laptop"));
    let reply = client.get(path::INFO).await;
    assert_eq!(reply.status, 200);
    assert!(!reply.text.contains("CANARY"), "{}", reply.text);
    let info: RelayInfo = serde_json::from_value(reply.body).unwrap();
    assert_eq!(info.protocol, PROTOCOL_VERSION);
    assert_eq!(info.bundle_schema, talkloft_relay::bundle::BUNDLE_SCHEMA);
    assert_eq!(info.relay_version, env!("CARGO_PKG_VERSION"));
    let rows: Vec<serde_json::Value> = info
        .upstreams
        .iter()
        .map(|u| serde_json::to_value(u).unwrap())
        .collect();
    assert_eq!(rows[0]["id"], "whisper");
    assert_eq!(rows[0]["role"], "stt");
    assert_eq!(rows[0]["destination"], json!({ "kind": "own_server" }));
    assert_eq!(rows[0]["host"], stt.served.addr.to_string());
    assert_eq!(rows[0]["retention"], "unknown");
    assert_eq!(rows[0]["status"], "up");
    assert_eq!(rows[2]["id"], "claude");
    assert_eq!(
        rows[2]["destination"],
        json!({ "kind": "cloud", "vendor": "anthropic" })
    );
    assert_eq!(rows[2]["host"], "api.anthropic.com");
    assert_eq!(rows[2]["retention"], "vendor_policy");
    assert_eq!(rows[2]["status"], "unchecked");
}

#[tokio::test]
async fn the_gateway_routes_openai_requests_to_live_upstreams() {
    let broken = FakeUpstream::start();
    broken.state.fail.store(true, Ordering::SeqCst);
    let stt = FakeUpstream::start();
    stt.say(&["게이트웨이로 받아 적었다"]);
    let llm = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(
        &[("broken", &broken), ("whisper", &stt)],
        &[("broken-llm", &broken), ("ollama", &llm)],
    ));
    let client = relay.client(&relay.token("desktop"));

    let wav = talkloft_llm::encode_wav(&vec![0.1f32; 16_000]);
    let form = reqwest::multipart::Form::new()
        .part(
            "file",
            reqwest::multipart::Part::bytes(wav).file_name("audio.wav"),
        )
        .text("model", "anything")
        .text("response_format", "json")
        .text("language", "ko")
        .text("prompt", "React, useEffect");
    let reply = client
        .send(
            client
                .http
                .post(format!("{}/v1/audio/transcriptions", client.url))
                .multipart(form),
        )
        .await;
    assert_eq!(reply.status, 200, "{reply:?}");
    assert_eq!(reply.body, json!({ "text": "게이트웨이로 받아 적었다" }));
    assert_eq!(broken.state.stt_calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        stt.state.stt_prompts.lock().unwrap()[0].as_deref(),
        Some("React, useEffect")
    );

    let reply = client
        .post_json(
            "/v1/chat/completions",
            &json!({
                "model": "relay",
                "messages": [
                    { "role": "system", "content": "Clean up the transcript." },
                    { "role": "user", "content": "<TRANSCRIPT>정리할 글</TRANSCRIPT>" },
                ],
                "temperature": 0.0,
                "max_tokens": 64,
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{reply:?}");
    assert_eq!(reply.body["choices"][0]["message"]["content"], "정리할 글");
    assert_eq!(reply.body["choices"][0]["finish_reason"], "stop");
    assert_eq!(reply.body["usage"]["completion_tokens"], 7);
    let sent = llm.state.llm_bodies.lock().unwrap()[0].clone();
    assert_eq!(sent["messages"][0]["role"], "system");
    assert_eq!(sent["max_tokens"], 64);

    let models = client.get("/v1/models").await;
    assert_eq!(models.body["data"][0]["id"], "relay");

    // 모두 실패하면 5xx(앱은 `Unavailable` 로 받아 자기 체인의 다음 칸으로 간다).
    llm.state.fail.store(true, Ordering::SeqCst);
    let reply = client
        .post_json(
            "/v1/chat/completions",
            &json!({ "messages": [{ "role": "user", "content": "x" }] }),
        )
        .await;
    assert_eq!(reply.status, 500, "{reply:?}");
    let bad = client
        .send(
            client
                .http
                .post(format!("{}/v1/audio/transcriptions", client.url))
                .multipart(reqwest::multipart::Form::new().text("model", "x")),
        )
        .await;
    assert_eq!((bad.status, bad.error()), (400, "bad_request"));
}

#[tokio::test]
async fn the_app_provider_works_against_the_gateway() {
    // 앱의 `openai_compatible` 제공자 코드가 게이트웨이에 그대로 붙는다(D-74 「게이트웨이」).
    use talkloft_core::{CancelToken, ChatMessage, ChatRole, LlmRequest, Sensitive, SttRequest};
    let stt = FakeUpstream::start();
    stt.say(&["앱 제공자로 받아 적었다"]);
    let llm = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(&[("whisper", &stt)], &[("ollama", &llm)]));
    let token = relay.token("desktop");
    let key = || Some(talkloft_llm::SecretString::from(token.clone()));
    let base = format!("{}/v1", relay.url);
    let mut stt_config =
        talkloft_config::config_file::SttProviderConfig::openai_compatible(&base, "relay");
    stt_config.timeout_ms = Some(5000);
    let app_stt = talkloft_llm::remote_stt_from_config("relay-home", &stt_config, key()).unwrap();
    let result = app_stt
        .transcribe(
            SttRequest {
                pcm: std::sync::Arc::from(vec![0.0f32; 8000]),
                language: Some("ko".into()),
                vocabulary: Vec::new(),
                context_terms: 0,
                context_prompt: None,
            },
            CancelToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(result.text.expose(), "앱 제공자로 받아 적었다");

    let llm_config: talkloft_config::config_file::LlmProviderConfig =
        serde_json::from_value(json!({
            "type": "openai_compatible", "base_url": base, "model": "relay"
        }))
        .unwrap();
    let app_llm = talkloft_llm::provider_from_config("relay-home", &llm_config, key()).unwrap();
    let result = app_llm
        .complete(
            LlmRequest {
                system: Sensitive::new("system".to_owned()),
                messages: vec![ChatMessage {
                    role: ChatRole::User,
                    content: Sensitive::new("<TRANSCRIPT>앱 글</TRANSCRIPT>".to_owned()),
                }],
                temperature: 0.0,
                max_output_tokens: 32,
            },
            CancelToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(result.text.expose(), "앱 글");
    assert_eq!(result.model, "fake-llm");
}

#[tokio::test]
async fn the_same_device_id_in_two_accounts_does_not_share_sessions() {
    let stt = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(&[("whisper", &stt)], &[]));
    let a = relay.client(&relay.auth.issue("a", "phone"));
    let b = relay.client(&relay.auth.issue("b", "phone"));
    let session = a.open_ok(&bundle()).await;
    let other = b.chunk(&session, 0, opus_chunk(0.2)).await;
    assert_eq!((other.status, other.error()), (404, "not_found"));
    // 상한은 (계정, 기기)마다 센다.
    for _ in 1..4 {
        a.open_ok(&bundle()).await;
    }
    b.open_ok(&bundle()).await;
    let fifth = a.open(&open_request(&bundle())).await;
    assert_eq!((fifth.status, fifth.error()), (429, "too_large"));
}

#[tokio::test]
async fn an_empty_relay_answers_info_and_refuses_sessions() {
    let relay = TestRelay::start("");
    let client = relay.client(&relay.token("laptop"));
    let info = client.get(path::INFO).await;
    assert_eq!(info.status, 200, "{info:?}");
    assert_eq!(info.body["upstreams"], json!([]));
    let open = client.open(&open_request(&bundle())).await;
    assert_eq!((open.status, open.error()), (503, "no_upstream"));
}

struct BrokenAuth;

impl TokenAuth for BrokenAuth {
    fn authenticate(&self, _: &str, _: i64) -> Result<Option<Caller>, AuthError> {
        Err(AuthError)
    }
}

#[tokio::test]
async fn a_failed_token_lookup_is_500_not_401() {
    let served = Served::start(|| {
        let upstreams = Upstreams::build(&RelayConfig::empty()).unwrap();
        talkloft_relay::http::router(AppState::new(
            Arc::new(BrokenAuth),
            upstreams,
            SessionSettings::default(),
        ))
    });
    let reply = reqwest::Client::new()
        .get(format!("{}{}", served.url, path::INFO))
        .bearer_auth("some-token-some-token-000")
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status().as_u16(), 500);
    let body: serde_json::Value = reply.json().await.unwrap();
    assert_eq!(body["error"], "internal");
}
