//! `RelayPipeline` 을 가짜 릴레이(wiremock, 루프백)에 대고 본다. 실제 릴레이와 맞물리는 것은 host 의 동등 시험
//! (`crates/host/tests/relay_parity.rs`)이 본다.

use std::io::Read as _;

use serde_json::{Value, json};
use talkloft_core::{AudioChunk, PipelineBundle};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

const TOKEN: &str = "relay-token-CANARY-0123456789";

fn pipeline(server: &MockServer, token: Option<&str>) -> RelayPipeline {
    RelayPipeline::new(
        "home",
        &format!("{}/relay", server.uri()),
        token.map(SecretString::from),
        None,
    )
    .unwrap()
}

fn start() -> PipelineStart {
    PipelineStart {
        bundle: PipelineBundle {
            schema: 2,
            value: Sensitive::new(json!({ "dictionary": { "vocabulary": ["BUNDLE-CANARY"] } })),
        },
        profile_id: Some("coding".into()),
        app_id: Some("com.example.editor".into()),
        language: Some("ko".into()),
        started_at_ms: 1_764_000_000_000,
    }
}

fn chunk(seconds: f32) -> AudioChunk {
    let n = (16_000.0 * seconds) as usize;
    AudioChunk {
        pcm: (0..n)
            .map(|i| (i as f32 * 0.05).sin() * 0.2)
            .collect::<Vec<f32>>()
            .into(),
        start_ms: 0,
        end_ms: (seconds * 1000.0) as u64,
        weak: None,
    }
}

fn opened(warming: bool) -> ResponseTemplate {
    ResponseTemplate::new(201).set_body_json(json!({
        "protocol": 1, "session_id": "01JSESSION", "warming": warming
    }))
}

fn ack(transcribed: u32, warming: bool) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "protocol": 1, "transcribed": transcribed, "warming": warming
    }))
}

fn outcome_json() -> Value {
    json!({
        "protocol": 1,
        "raw_text": "리액트 써",
        "replaced_text": "React 써",
        "final_text": "React 써.",
        "status": "fallback",
        "trace": {
            "chunks": [
                { "upstream": "gpu", "model": "whisper", "stt_ms": 40, "vocabulary_sent": 2, "text": "리액트" },
                { "upstream": "gpu", "model": "whisper", "stt_ms": 30, "vocabulary_sent": 2, "text": "써" }
            ],
            "stt_failed_attempts": [
                { "chunk": 1, "upstream": "spare", "outcome": "skipped_down", "elapsed_ms": 0 }
            ],
            "llm_attempts": [
                { "chunk": null, "upstream": "ollama", "outcome": "timeout", "elapsed_ms": 2000 }
            ],
            "llm_upstream": null, "llm_model": null, "llm_ms": null,
            "llm_input_tokens": null, "llm_output_tokens": null,
            "llm_skipped_reason": "fallback_timeout",
            "prompt_version_id": "pv-relay"
        }
    })
}

fn error(status: u16, code: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(json!({
        "protocol": 1, "error": code, "message": "x"
    }))
}

/// 세션 하나의 왕복: 열기(gzip, 토큰, 경로 접두어), 조각 둘(순번, Opus 틀, 판 헤더), `finish`(조각 수), 결과 옮김.
#[tokio::test]
async fn a_session_round_trips_through_the_wire_types() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/relay/v1/pipeline/sessions"))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
        .and(header("content-encoding", "gzip"))
        .respond_with(opened(true))
        .expect(1)
        .mount(&server)
        .await;
    for (n, transcribed) in [(0, 0), (1, 1)] {
        Mock::given(method("POST"))
            .and(path(format!(
                "/relay/v1/pipeline/sessions/01JSESSION/chunks/{n}"
            )))
            .and(header("content-type", CHUNK_CONTENT_TYPE))
            .and(header(PROTOCOL_HEADER, "1"))
            .respond_with(ack(transcribed, n == 0))
            .expect(1)
            .mount(&server)
            .await;
    }
    Mock::given(method("POST"))
        .and(path("/relay/v1/pipeline/sessions/01JSESSION/finish"))
        .respond_with(ResponseTemplate::new(200).set_body_json(outcome_json()))
        .expect(1)
        .mount(&server)
        .await;

    let relay = pipeline(&server, Some(TOKEN));
    let mut session = relay.open(start(), CancelToken::new()).await.unwrap();
    assert!(session.warming(), "세션을 연 답의 warming");
    let first = session
        .chunk(&chunk(1.0), CancelToken::new())
        .await
        .unwrap();
    assert_eq!(
        first,
        ChunkAck {
            transcribed: 0,
            warming: true
        }
    );
    session
        .chunk(&chunk(0.5), CancelToken::new())
        .await
        .unwrap();
    let released = Instant::now();
    let outcome = session.finish(released, CancelToken::new()).await.unwrap();

    assert_eq!(outcome.final_text.expose(), "React 써.");
    assert_eq!(outcome.replaced_text.expose(), "React 써");
    assert_eq!(
        outcome.status,
        PipelineStatus::Fallback(FallbackReason::Failed(ErrorKind::Timeout))
    );
    let t = &outcome.trace;
    assert_eq!(t.chunks.len(), 2);
    assert_eq!(t.chunks[0].vocabulary_sent, 2);
    assert_eq!(t.chunks[1].text.expose(), "써");
    assert_eq!(t.stt_failed_attempts[0].chunk, Some(1));
    assert_eq!(t.stt_failed_attempts[0].outcome, "skipped_down");
    assert_eq!(t.llm_attempts[0].provider, "ollama");
    assert_eq!(t.llm_skipped_reason.as_deref(), Some("fallback_timeout"));
    assert_eq!(t.prompt_version_id.as_deref(), Some("pv-relay"));

    let requests = server.received_requests().await.unwrap();
    let mut open = Vec::new();
    flate2::read::GzDecoder::new(&requests[0].body[..])
        .read_to_end(&mut open)
        .unwrap();
    let open: Value = serde_json::from_slice(&open).unwrap();
    assert_eq!(open["protocol"], 1);
    assert_eq!(open["bundle"]["schema"], 2);
    assert_eq!(
        open["bundle"]["value"]["dictionary"]["vocabulary"][0],
        "BUNDLE-CANARY"
    );
    assert_eq!(open["utterance"]["profile_id"], "coding");
    assert_eq!(open["utterance"]["language"], "ko");
    assert_eq!(open["utterance"]["started_at_ms"], 1_764_000_000_000_u64);
    // 조각 본문은 talkloft-opus 의 틀이다 — 릴레이가 푸는 함수로 풀린다.
    let pcm = talkloft_opus::decode(&requests[1].body, 16_000 * 30).unwrap();
    assert!(pcm.len() >= 16_000 - 320, "{}", pcm.len());
    let finish: Value = serde_json::from_slice(&requests[3].body).unwrap();
    assert_eq!(finish["chunks"], 2);
    assert_eq!(finish["protocol"], 1);
    assert!(finish["release_age_ms"].as_u64().unwrap() < 5_000);
}

/// 오류 응답은 `ErrorResponse` 의 분류로 옮긴다(relay.md 「오류」 표). 401 은 본문과 상관없이 `Auth` 다.
#[tokio::test]
async fn relay_errors_map_to_device_classes() {
    let cases = [
        (error(401, "unauthorized"), ProviderError::auth("http 401")),
        (
            error(503, "no_upstream"),
            ProviderError::unavailable("no_upstream"),
        ),
        (error(400, "schema"), ProviderError::unavailable("schema")),
        (
            error(400, "protocol"),
            ProviderError::unavailable("protocol"),
        ),
        (
            error(429, "too_large"),
            ProviderError::unavailable("too_large"),
        ),
        (
            error(402, "limit_exceeded"),
            ProviderError::unavailable("limit_exceeded"),
        ),
        // 이 앱보다 새 서버의 분류. 옛 앱이 `limit_exceeded` 를 만날 때도 이 길이다.
        (
            error(402, "from_a_newer_server"),
            ProviderError::unavailable("http 402"),
        ),
        (
            ResponseTemplate::new(502).set_body_string("<html>proxy</html>"),
            ProviderError::unavailable("http 502"),
        ),
        // 리다이렉트는 따라가지 않는다(토큰과 오디오가 설정하지 않은 주소로 가지 않게).
        (
            ResponseTemplate::new(307).insert_header("location", "http://127.0.0.1:1/"),
            ProviderError::unavailable("http 307"),
        ),
        (
            ResponseTemplate::new(201).set_body_string("not json"),
            ProviderError::invalid_output("malformed response"),
        ),
        (
            ResponseTemplate::new(201).set_body_json(json!({
                "protocol": 2, "session_id": "S", "warming": false
            })),
            ProviderError::unavailable("protocol"),
        ),
        (
            ResponseTemplate::new(201).set_body_json(json!({
                "protocol": 1, "session_id": "../x", "warming": false
            })),
            ProviderError::invalid_output("bad session id"),
        ),
    ];
    for (reply, expected) in cases {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(reply)
            .mount(&server)
            .await;
        let error = pipeline(&server, Some(TOKEN))
            .open(start(), CancelToken::new())
            .await
            .err()
            .expect("열기가 실패해야 한다");
        assert_eq!(error, expected);
        assert!(!error.to_string().contains("CANARY"));
    }
}

/// 토큰을 얻지 못했으면 요청을 보내지 않고 `Auth` 다(core 가 그 발화를 단계별로 한다).
#[tokio::test]
async fn a_missing_token_fails_as_auth_without_sending() {
    let server = MockServer::start().await;
    let error = pipeline(&server, None)
        .open(start(), CancelToken::new())
        .await
        .err()
        .unwrap();
    assert_eq!(error, ProviderError::auth(MISSING_TOKEN));
    assert!(server.received_requests().await.unwrap().is_empty());
}

/// 버리면 `cancel` 요청을 한 번 띄운다(기다리지 않는다). 결과를 낸 세션은 버릴 것이 없다.
#[tokio::test]
async fn cancel_is_sent_once_and_not_after_finish() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/relay/v1/pipeline/sessions"))
        .respond_with(opened(false))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/relay/v1/pipeline/sessions/01JSESSION/cancel"))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "protocol": 1 })))
        .expect(1)
        .mount(&server)
        .await;
    let mut session = pipeline(&server, Some(TOKEN))
        .open(start(), CancelToken::new())
        .await
        .unwrap();
    session.cancel();
    session.cancel();
    for _ in 0..100 {
        if server.received_requests().await.unwrap().len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
    server.verify().await;
}

/// 취소 토큰이 켜지면 답을 기다리지 않고 `Cancelled` 다.
#[tokio::test]
async fn a_cancelled_request_returns_at_once() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(opened(false).set_delay(Duration::from_secs(30)))
        .mount(&server)
        .await;
    let cancel = CancelToken::new();
    let relay = pipeline(&server, Some(TOKEN));
    let open = relay.open(start(), cancel.clone());
    let trigger = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        cancel.cancel();
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(open, trigger)
    })
    .await
    .unwrap();
    assert_eq!(result.err(), Some(ProviderError::Cancelled));
}

#[test]
fn fallback_reasons_read_back_from_the_skipped_reason() {
    for reason in [
        FallbackReason::NoProviders,
        FallbackReason::BudgetExhausted,
        FallbackReason::Failed(ErrorKind::Timeout),
        FallbackReason::Failed(ErrorKind::Unavailable),
        FallbackReason::Failed(ErrorKind::Auth),
        FallbackReason::Failed(ErrorKind::InvalidOutput),
    ] {
        assert_eq!(fallback_reason(Some(reason.as_skipped_reason())), reason);
    }
}

fn info_json(protocol: u32) -> Value {
    json!({
        "protocol": protocol,
        "relay_version": "0.1.0",
        "bundle_schema": 2,
        "upstreams": [{
            "id": "gpu", "role": "stt", "destination": { "kind": "own_server" },
            "host": "10.0.0.5:8080", "retention": "not_stored", "status": "up"
        }]
    })
}

/// 연결 확인은 `/v1/info` 한 번이고 실패는 분류 이름(`code`)으로 나뉜다.
#[tokio::test]
async fn relay_info_checks_the_connection() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/relay/v1/info"))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(info_json(1)))
        .mount(&server)
        .await;
    let base = format!("{}/relay", server.uri());
    let info = relay_info(&base, Some(&SecretString::from(TOKEN)))
        .await
        .unwrap();
    assert_eq!(info.upstreams[0].id, "gpu");

    let wrong = relay_info(&base, Some(&SecretString::from("other-token-0123456789")))
        .await
        .unwrap_err();
    // 맞는 토큰이 아니면 wiremock 은 404 다. 실제 릴레이의 401 은 아래에서 본다.
    assert_eq!(wrong, RelayCheckError::Status(404));
    assert_eq!(
        relay_info(&base, None).await.unwrap_err(),
        RelayCheckError::MissingToken
    );
    assert_eq!(
        relay_info("ftp://x", Some(&SecretString::from(TOKEN)))
            .await
            .unwrap_err()
            .code(),
        "invalid_address"
    );

    for (reply, expected) in [
        (ResponseTemplate::new(401), RelayCheckError::Unauthorized),
        (
            ResponseTemplate::new(200).set_body_json(info_json(2)),
            RelayCheckError::Protocol(2),
        ),
        (
            ResponseTemplate::new(200).set_body_string("{}"),
            RelayCheckError::Malformed,
        ),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(reply)
            .mount(&server)
            .await;
        assert_eq!(
            relay_info(&server.uri(), Some(&SecretString::from(TOKEN)))
                .await
                .unwrap_err(),
            expected
        );
    }
    // 듣지 않는 주소.
    assert_eq!(
        relay_info("http://127.0.0.1:1", Some(&SecretString::from(TOKEN)))
            .await
            .unwrap_err(),
        RelayCheckError::Connect
    );
}

#[test]
fn bad_bitrates_and_addresses_are_build_errors() {
    assert_eq!(
        RelayPipeline::new("home", "http://127.0.0.1:1", None, Some(5)).err(),
        Some(BuildError::OpusBitrate)
    );
    assert_eq!(
        RelayPipeline::new("home", "ftp://x", None, None).err(),
        Some(BuildError::InvalidBaseUrl)
    );
    // Debug 에 토큰이 없다.
    let relay =
        RelayPipeline::new("home", "http://127.0.0.1:1", Some(TOKEN.into()), Some(24)).unwrap();
    assert!(!format!("{relay:?}").contains("CANARY"));
}

/// 한도 머리말이 있는 402 는 무엇이 언제 풀리는지까지 옮긴다. 머리말이 없거나 모르는 값이면 앞과 같다. 분류는 어느 쪽이든
/// `Unavailable` 이라 폴백과 기록이 달라지지 않는다.
#[tokio::test]
async fn a_used_up_limit_says_which_and_when_it_resets() {
    use talkloft_core::{ErrorKind, RelayLimit};
    let cases = [
        (Some("audio-month"), Some(RelayLimit::Audio)),
        (Some("tokens-month"), Some(RelayLimit::Tokens)),
        (Some("something-new"), None),
        (None, None),
    ];
    for (header, expected) in cases {
        let server = MockServer::start().await;
        let mut reply = error(402, "limit_exceeded").insert_header("retry-after", "86400");
        if let Some(header) = header {
            reply = reply.insert_header("talkloft-limit", header);
        }
        Mock::given(method("POST"))
            .respond_with(reply)
            .mount(&server)
            .await;
        let error = pipeline(&server, Some(TOKEN))
            .open(start(), CancelToken::new())
            .await
            .err()
            .expect("열기가 실패해야 한다");
        assert_eq!(error.kind(), ErrorKind::Unavailable, "{header:?}");
        assert_eq!(error.detail(), Some("limit_exceeded"), "{header:?}");
        let hit = error.limit_hit();
        assert_eq!(hit.map(|h| h.limit), expected, "{header:?}");
        if let Some(hit) = hit {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as i64;
            let at = hit.resets_at_ms.unwrap();
            assert_eq!(at % 60_000, 0);
            assert!((at - now - 86_400_000).abs() <= 31_000, "{at} {now}");
        }
    }
}
