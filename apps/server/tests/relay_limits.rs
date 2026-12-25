//! 릴레이 한도(D-99): 한도를 정한 계정만 막고, 받아들인 발화는 끝까지 하며, 무엇을 넘었는지와 언제 풀리는지를 머리말로
//! 알린다.

mod support;

use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::json;
use support::relay::*;
use talkloft_relay_proto::limit;
use talkloft_sync_server::db::LimitKind;

struct Home {
    relay: TestRelay,
    upstream: FakeUpstream,
    client: Client,
    account: String,
}

fn home() -> Home {
    let upstream = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(&[("whisper", &upstream)], &[("ollama", &upstream)]));
    let token = relay.token("laptop");
    Home {
        account: relay.owner(&token).0,
        client: relay.client(&token),
        relay,
        upstream,
    }
}

impl Home {
    fn limit(&self, kind: LimitKind, value: Option<u64>) {
        self.relay
            .db
            .set_limits(&self.account, &[(kind, value)])
            .unwrap();
    }

    async fn dictate(&self) -> Reply {
        let session = self.client.open_ok(&bundle()).await;
        self.client.chunk(&session, 0, opus_chunk(0.5)).await;
        self.client.finish(&session, 1).await
    }
}

/// 세션 열기의 답: 상태, 오류 분류, 두 머리말.
async fn refused(client: &Client) -> (u16, String, Option<String>, Option<u64>) {
    let response = client
        .http
        .post(format!("{}/v1/pipeline/sessions", client.url))
        .bearer_auth(&client.token)
        .json(&open_request(&bundle()))
        .send()
        .await
        .unwrap();
    let header = |name: &str| {
        let value = response.headers().get(name)?;
        Some(value.to_str().unwrap().to_owned())
    };
    let (which, retry) = (header(limit::HEADER), header("retry-after"));
    let status = response.status().as_u16();
    let body: serde_json::Value = response.json().await.unwrap();
    // 옛 앱은 모르는 칸이 있으면 본문을 읽지 못한다.
    assert_eq!(body.as_object().unwrap().len(), 3, "{body}");
    (
        status,
        body["error"].as_str().unwrap().to_owned(),
        which,
        retry.map(|s| s.parse().unwrap()),
    )
}

#[tokio::test]
async fn an_open_session_finishes_after_the_month_is_used_up() {
    let home = home();
    home.limit(LimitKind::AudioMs, Some(1_000));
    let open = home.client.open_ok(&bundle()).await;
    // 그 사이 다른 발화가 한도를 다 쓴다. 아직 DB 에 쓰지 않은 몫도 센다.
    assert_eq!(home.dictate().await.status, 200);
    assert_eq!(home.dictate().await.status, 200);
    let (status, error, which, retry) = refused(&home.client).await;
    assert_eq!((status, error.as_str()), (402, "limit_exceeded"));
    assert_eq!(which.as_deref(), Some(limit::AUDIO));
    let retry = retry.unwrap();
    assert!((1..=31 * 24 * 60 * 60).contains(&retry), "{retry}");

    home.client.chunk(&open, 0, opus_chunk(0.5)).await;
    home.client.chunk(&open, 1, opus_chunk(0.5)).await;
    let outcome = home.client.finish(&open, 2).await;
    assert_eq!(
        (outcome.status, &outcome.body["status"]),
        (200, &"ok".into())
    );

    // 쓴 뒤에도 같다. 한도를 올리거나 없애면 다음 요청부터 받는다.
    assert!(home.relay.usage.flush());
    assert_eq!(refused(&home.client).await.0, 402);
    home.limit(LimitKind::AudioMs, Some(10_000));
    assert_eq!(home.dictate().await.status, 200);
    home.limit(LimitKind::AudioMs, Some(0));
    assert_eq!(refused(&home.client).await.0, 402);
    home.limit(LimitKind::AudioMs, None);
    assert_eq!(home.dictate().await.status, 200);
}

#[tokio::test]
async fn last_months_usage_does_not_count() {
    let home = home();
    home.limit(LimitKind::AudioMs, Some(1_000));
    let device = home.relay.owner(&home.client.token).1;
    let db = rusqlite::Connection::open(home.relay.data_dir().join("server.db")).unwrap();
    let yesterday_of_month = talkloft_server::usage::today()
        .first_of_month()
        .yesterday()
        .unwrap()
        .to_string();
    db.execute(
        "INSERT INTO usage_day (account_id, device_id, day, audio_ms) VALUES (?1, ?2, ?3, 9000000)",
        [&home.account, &device, &yesterday_of_month],
    )
    .unwrap();
    assert_eq!(home.dictate().await.status, 200);
}

#[tokio::test]
async fn the_gateway_follows_the_same_limits_without_calling_an_upstream() {
    let home = home();
    home.limit(LimitKind::AudioMs, Some(0));
    home.limit(LimitKind::Tokens, Some(0));
    for reply in [home.client.transcribe().await, home.client.chat().await] {
        assert_eq!((reply.status, reply.error()), (402, "limit_exceeded"));
    }
    assert_eq!(home.upstream.state.stt_calls.load(Ordering::SeqCst), 0);
    assert_eq!(home.upstream.state.llm_calls.load(Ordering::SeqCst), 0);

    // 발화의 가운데서 한도에 닿으면 그 발화는 이어진다.
    home.limit(LimitKind::AudioMs, Some(1_500));
    home.limit(LimitKind::Tokens, None);
    for _ in 0..4 {
        assert_eq!(home.client.transcribe().await.status, 200);
    }
    // 다른 기기가 새로 시작하지는 못한다.
    let other = home.relay.client(&home.relay.token("phone"));
    assert_eq!(other.transcribe().await.status, 402);

    // 앱의 정리 요청은 한도 안에서 그대로 되고, 요청 하나로 한도를 크게 넘기지는 못한다.
    home.limit(LimitKind::Tokens, Some(1_000));
    assert_eq!(home.client.chat().await.status, 200);
    let calls = home.upstream.state.llm_calls.load(Ordering::SeqCst);
    let long = json!({
        "messages": [{ "role": "user", "content": "word ".repeat(100_000) }],
        "max_tokens": 100,
    });
    let reply = home.client.post_json("/v1/chat/completions", &long).await;
    assert_eq!((reply.status, reply.error()), (402, "limit_exceeded"));
    assert_eq!(home.upstream.state.llm_calls.load(Ordering::SeqCst), calls);
}

#[tokio::test]
async fn used_up_tokens_stop_only_dictations_that_are_cleaned() {
    let home = home();
    home.limit(LimitKind::Tokens, Some(10));
    assert_eq!(home.dictate().await.status, 200);
    let (status, _, which, _) = refused(&home.client).await;
    assert_eq!((status, which.as_deref()), (402, Some(limit::TOKENS)));
    let mut plain = bundle();
    plain.profile.llm.enabled = false;
    let reply = home.client.open(&open_request(&plain)).await;
    assert_eq!(reply.status, 201, "{reply:?}");
}

#[tokio::test]
async fn one_account_cannot_take_every_session() {
    let home = home();
    home.limit(LimitKind::Concurrent, Some(2));
    let first = home.client.open_ok(&bundle()).await;
    let phone = home.relay.client(&home.relay.token("phone"));
    phone.open_ok(&bundle()).await;
    // 기기 상한과 같은 답이고, 기다리면 풀리므로 달마다의 머리말이 없다.
    let (status, error, which, retry) = refused(&home.client).await;
    assert_eq!((status, error.as_str()), (429, "too_large"));
    assert_eq!((which, retry), (None, None));
    assert_eq!(home.client.transcribe().await.status, 429);

    let stranger = home.relay.client(&home.relay.token_of_new_account("D"));
    stranger.open_ok(&bundle()).await;
    home.client.finish(&first, 0).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    home.client.open_ok(&bundle()).await;
}

/// 콘솔에서 이미 쓴 양보다 낮춘 한도를, 도는 릴레이가 다음 발화부터 지킨다. 콘솔과 릴레이는 같은 DB 를 연다.
#[tokio::test]
async fn a_limit_lowered_in_the_console_holds_from_the_next_dictation() {
    let home = home();
    assert_eq!(home.dictate().await.status, 200);
    let mut options = support::options(home.relay.data_dir(), "sync");
    options.admin = Some(talkloft_server::AdminOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        public_url: None,
    });
    let server = std::sync::Arc::new(talkloft_server::Server::open(options).unwrap());
    let key = server.db.set_admin_key(1).unwrap();
    let console = Served::start(move || talkloft_server::admin::router(server));
    let at = |path: &str| format!("http://localhost:{}{path}", console.addr.port());
    let http = reqwest::Client::new();
    let login = http
        .post(at("/api/login"))
        .header("origin", at(""))
        .json(&json!({ "key": key }));
    let login = login.send().await.unwrap();
    assert_eq!(login.status(), 204);
    let set = login.headers()["set-cookie"].to_str().unwrap();
    let cookie = set.split(';').next().unwrap().to_owned();
    let limit = async |audio_ms: Option<u64>| {
        let body = json!({ "audio_ms": audio_ms, "tokens": null, "concurrent": null,
            "storage_bytes": null, "devices": null, "requests_per_minute": null });
        let sent = http
            .post(at(&format!("/api/accounts/{}/limits", home.account)))
            .header("origin", at(""))
            .header("cookie", &cookie)
            .json(&body);
        assert_eq!(sent.send().await.unwrap().status(), 204);
    };
    limit(Some(1)).await;
    let (status, _, which, _) = refused(&home.client).await;
    assert_eq!((status, which.as_deref()), (402, Some(limit::AUDIO)));
    limit(None).await;
    assert_eq!(home.dictate().await.status, 200);
}

/// 앱의 제공자 셋(통합 처리, 게이트웨이의 음성 인식과 정리)이 실제 서버의 거절에서 무엇이 언제 풀리는지 읽는다. 분류는
/// 앞과 같아 폴백이 달라지지 않는다.
#[tokio::test]
async fn the_app_reads_which_limit_was_reached_and_when_it_resets() {
    use talkloft_core::{
        CancelToken, ChatMessage, ChatRole, ErrorKind, LlmRequest, PipelineBundle,
        PipelineProvider, PipelineStart, ProviderError, RelayLimit, Sensitive, SttRequest,
    };
    let home = home();
    home.limit(LimitKind::AudioMs, Some(0));
    home.limit(LimitKind::Tokens, Some(0));
    let key = || Some(talkloft_llm::SecretString::from(home.client.token.clone()));
    let base = format!("{}/v1", home.relay.url);
    let mut errors: Vec<(RelayLimit, ProviderError)> = Vec::new();

    let pipeline = talkloft_llm::RelayPipeline::new("home", &home.relay.url, key(), None).unwrap();
    let wire = wire(&bundle());
    let start = PipelineStart {
        bundle: PipelineBundle {
            schema: wire.schema,
            value: Sensitive::new(wire.value),
        },
        profile_id: None,
        app_id: None,
        language: None,
        started_at_ms: 0,
    };
    let opened = pipeline.open(start, CancelToken::new()).await;
    errors.push((RelayLimit::Audio, opened.err().unwrap()));

    let config = talkloft_config::config_file::SttProviderConfig::openai_compatible(&base, "relay");
    let stt = talkloft_llm::remote_stt_from_config("relay-home", &config, key()).unwrap();
    let request = SttRequest {
        pcm: std::sync::Arc::from(vec![0.0f32; 8000]),
        language: None,
        vocabulary: Vec::new(),
        context_terms: 0,
        context_prompt: None,
    };
    let heard = stt.transcribe(request, CancelToken::new()).await;
    errors.push((RelayLimit::Audio, heard.err().unwrap()));

    let config: talkloft_config::config_file::LlmProviderConfig = serde_json::from_value(json!({
        "type": "openai_compatible", "base_url": base, "model": "relay"
    }))
    .unwrap();
    let llm = talkloft_llm::provider_from_config("relay-home", &config, key()).unwrap();
    let request = LlmRequest {
        system: Sensitive::new("system".to_owned()),
        messages: vec![ChatMessage {
            role: ChatRole::User,
            content: Sensitive::new("글".to_owned()),
        }],
        temperature: 0.0,
        max_output_tokens: 32,
    };
    let cleaned = llm.complete(request, CancelToken::new()).await;
    errors.push((RelayLimit::Tokens, cleaned.err().unwrap()));

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    for (limit, error) in errors {
        assert_eq!(error.kind(), ErrorKind::Unavailable);
        let hit = error.limit_hit().unwrap_or_else(|| panic!("{error:?}"));
        assert_eq!(hit.limit, limit);
        // 다음 달 1일 0시(UTC)다.
        let resets = hit.resets_at_ms.unwrap();
        assert_eq!(resets % 86_400_000, 0, "{resets}");
        assert!(resets > now && resets - now <= 31 * 86_400_000);
    }
}
