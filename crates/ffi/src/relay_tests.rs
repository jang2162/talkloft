//! 릴레이 연결 겉면(D-74 작업 F)을 Rust 라이브러리로 부르는 시험. 릴레이는 시험 안에서 루프백 임의 포트에 띄운 실제
//! `talkloft-relay`(메모리의 토큰 표)이고, 그 뒤의 업스트림은 가짜 서버(wiremock)다. 실제 STT·LLM·키체인은 쓰지 않는다.
//! 받아쓰기 세션이 릴레이를 거쳐 끝까지 도는 시험은 `session_tests.rs` 에 있고 여기의 [`RunningRelay`] 를 쓴다.

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use crate::tests::{Opened, open};
use crate::*;

pub(crate) const RELAY_ID: &str = "home";

/// 루프백 임의 포트(`127.0.0.1:0`)에 띄운 릴레이. 업스트림 STT `gpu`·LLM `gpu-llm` 은 가짜 서버를 가리킨다.
pub(crate) struct RunningRelay {
    pub(crate) url: String,
    pub(crate) token: String,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
}

impl RunningRelay {
    pub(crate) async fn start(upstream: &str) -> Self {
        let auth = std::sync::Arc::new(talkloft_relay::test_support::StaticTokens::default());
        let token = auth.issue("acct", "ffi");
        let yaml = format!(
            "stt:\n  - id: gpu\n    type: openai_compatible\n    base_url: {upstream}/v1\n    model: fake-whisper\n    timeout_ms: 3000\n\
             llm:\n  - id: gpu-llm\n    type: openai_compatible\n    base_url: {upstream}/v1\n    model: fake-llm\n    timeout_ms: 3000\n"
        );
        let config = talkloft_relay::RelayConfig::parse(Path::new("relay.yaml"), &yaml).unwrap();
        let upstreams = talkloft_relay::Upstreams::build(&config).unwrap();
        upstreams.start_checks(talkloft_relay::HealthTiming {
            up_every: Duration::from_secs(30),
            down_every: Duration::from_secs(15),
            timeout: Duration::from_secs(2),
        });
        let state = talkloft_relay::AppState::new(
            auth,
            upstreams,
            talkloft_relay::SessionSettings::default(),
            std::sync::Arc::new(talkloft_relay::NoUsage),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            talkloft_relay::serve(state, listener, async {
                let _ = stopped.await;
            })
            .await
            .unwrap();
        });
        Self {
            url,
            token,
            stop: Some(stop),
            task,
        }
    }

    /// `device create` 가 보이는 연결 URI.
    pub(crate) fn uri(&self) -> String {
        format!("talkloft-relay:1:{}:{}", self.token, self.url)
    }

    pub(crate) async fn shut_down(mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        let _ = tokio::time::timeout(Duration::from_secs(5), &mut self.task).await;
    }
}

/// 가짜 업스트림: STT 는 `stt_text`, LLM 은 `llm_text`. 준비 운전(`max_tokens: 1`)은 `warm_delay` 뒤에 답한다.
#[derive(Clone)]
pub(crate) struct FakeUpstream {
    pub(crate) stt_text: String,
    pub(crate) llm_text: String,
    pub(crate) warm_delay: Duration,
}

impl Respond for FakeUpstream {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let path = request.url.path();
        if path.ends_with("/audio/transcriptions") {
            ResponseTemplate::new(200).set_body_json(json!({ "text": self.stt_text }))
        } else if path.ends_with("/chat/completions") {
            let body: Value = serde_json::from_slice(&request.body).unwrap();
            if body["max_tokens"] == json!(1) {
                return ResponseTemplate::new(200)
                    .set_body_json(chat("Hi"))
                    .set_delay(self.warm_delay);
            }
            ResponseTemplate::new(200).set_body_json(chat(&self.llm_text))
        } else {
            // `/models`(릴레이 상태 확인): 404 도 살아 있음이다.
            ResponseTemplate::new(404)
        }
    }
}

fn chat(text: &str) -> Value {
    json!({
        "model": "fake-llm",
        "choices": [{ "message": { "role": "assistant", "content": text }, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 11, "completion_tokens": 7 },
    })
}

pub(crate) async fn upstream(fake: FakeUpstream) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(fake.clone())
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(fake)
        .mount(&server)
        .await;
    server
}

/// 지금은 아무도 듣지 않는 루프백 주소(임의 포트를 잡았다 놓음).
pub(crate) async fn closed_url() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    url
}

fn config_error(code: &str, key_path: &str) -> TalkloftError {
    TalkloftError::Config {
        code: code.into(),
        key_path: key_path.into(),
    }
}

/// 저장된 설정의 `pipeline`(JSON).
fn stored_pipeline(opened: &Opened) -> Value {
    let loaded = opened.core.host().stored_settings().unwrap();
    serde_json::to_value(&loaded.set.config.pipeline).unwrap()
}

const TOKEN: &str = "AbCdEfGh_ijklmnop-0123456789";

fn uri(base_url: &str) -> String {
    format!("talkloft-relay:1:{TOKEN}:{base_url}")
}

#[tokio::test(flavor = "multi_thread")]
async fn connect_puts_the_token_in_the_secret_store_and_a_reference_in_the_settings() {
    let opened = open().await;
    let result = opened
        .core
        .connect_relay(
            RELAY_ID.into(),
            SensitiveText::new(uri("https://relay.home.ts.net/")),
        )
        .await
        .unwrap();
    assert!(result.written.applied);
    assert_eq!(opened.secrets.value("relay-home").as_deref(), Some(TOKEN));
    let pipeline = stored_pipeline(&opened);
    assert_eq!(
        pipeline,
        json!({
            "mode": "steps",
            "relay": "home",
            "relays": { "home": { "base_url": "https://relay.home.ts.net", "token": "keychain:relay-home" } },
        })
    );
    // 토큰은 설정 어디에도 없다.
    let stored = opened.core.host().stored_settings().unwrap();
    let all = serde_json::to_string(&stored.set.config).unwrap();
    assert!(!all.contains(TOKEN));
    // 처리 방식은 사람이 확인해 따로 쓴다(규칙 6).
    let view = opened.core.pipeline_settings().unwrap();
    assert_eq!(view.mode, "steps");
    assert_eq!(view.relay.as_deref(), Some("home"));
    assert_eq!(
        view.relays,
        [RelayView {
            id: "home".into(),
            base_url: "https://relay.home.ts.net".into()
        }]
    );
    assert!(!format!("{view:?}").contains(TOKEN));
}

#[tokio::test(flavor = "multi_thread")]
async fn reconnecting_keeps_the_other_relay_fields() {
    let opened = open().await;
    opened
        .core
        .connect_relay(
            RELAY_ID.into(),
            SensitiveText::new(uri("http://100.101.102.103:8300")),
        )
        .await
        .unwrap();
    opened
        .core
        .set_setting(
            "pipeline.relays.home.timeout_ms".into(),
            SettingValue::Integer { value: 5000 },
        )
        .await
        .unwrap();
    let second = "ZZZZzzzz_new-token-000000000";
    opened
        .core
        .connect_relay(
            RELAY_ID.into(),
            SensitiveText::new(format!(
                "talkloft-relay:1:{second}:https://relay.example.org"
            )),
        )
        .await
        .unwrap();
    assert_eq!(opened.secrets.value("relay-home").as_deref(), Some(second));
    assert_eq!(
        stored_pipeline(&opened)["relays"]["home"],
        json!({ "base_url": "https://relay.example.org", "token": "keychain:relay-home", "timeout_ms": 5000 })
    );
}

/// URI·ID·주소가 틀리면 아무것도 쓰지 않는다(토큰도). 주소 규칙은 설정 검증과 같은 함수다.
#[tokio::test(flavor = "multi_thread")]
async fn bad_links_ids_and_addresses_are_refused_before_anything_is_written() {
    let opened = open().await;
    let cases = [
        (
            RELAY_ID,
            "https://relay.home.ts.net".to_owned(),
            config_error("relay_uri_scheme", ""),
        ),
        (
            RELAY_ID,
            format!("talkloft-relay:x:{TOKEN}:https://r"),
            config_error("relay_uri_version", ""),
        ),
        (
            RELAY_ID,
            format!("talkloft-relay:9:{TOKEN}:https://r"),
            config_error("relay_uri_newer", ""),
        ),
        (
            RELAY_ID,
            "talkloft-relay:1:short:https://r".to_owned(),
            config_error("relay_uri_token", ""),
        ),
        (
            RELAY_ID,
            format!("talkloft-relay:1:{TOKEN}:ftp://r"),
            config_error("relay_uri_address", ""),
        ),
        // http 는 루프백·사설망 IP 만(D-71 과 같은 규칙), 이름 주소·userinfo 는 안 된다.
        (
            RELAY_ID,
            uri("http://relay.example.org"),
            config_error("invalid", "pipeline.relays.home.base_url"),
        ),
        (
            RELAY_ID,
            uri("http://8.8.8.8:8300"),
            config_error("invalid", "pipeline.relays.home.base_url"),
        ),
        // userinfo 는 URI 가 먼저 거절한다.
        (
            RELAY_ID,
            uri("https://user:pw@relay.example.org"),
            config_error("relay_uri_address", ""),
        ),
        (
            "",
            uri("https://relay.example.org"),
            config_error("relay_id", "pipeline.relays"),
        ),
        (
            "my.relay",
            uri("https://relay.example.org"),
            config_error("relay_id", "pipeline.relays"),
        ),
        (
            "Home",
            uri("https://relay.example.org"),
            config_error("relay_id", "pipeline.relays"),
        ),
    ];
    for (id, link, expected) in cases {
        let error = opened
            .core
            .connect_relay(id.into(), SensitiveText::new(link.clone()))
            .await
            .expect_err(&link);
        assert_eq!(error, expected, "{id} {link}");
        assert!(!format!("{error:?}").contains(TOKEN));
    }
    // 거절한 연결은 토큰을 한 번도 보안 저장소에 넣지 않는다(넣었다 지운 것도 아니다).
    assert!(opened.secrets.set_calls().is_empty());
    assert!(opened.secrets.names().is_empty());
    assert_eq!(stored_pipeline(&opened), json!({ "mode": "steps" }));
    // 사설망·루프백 http 는 받는다.
    for (n, link) in [
        "http://127.0.0.1:8300",
        "http://192.168.0.10",
        "http://[::1]:8300",
    ]
    .iter()
    .enumerate()
    {
        let id = format!("r{n}");
        opened
            .core
            .connect_relay(id, SensitiveText::new(uri(link)))
            .await
            .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn disconnect_turns_integrated_off_and_removes_the_relay_and_its_token() {
    let opened = open().await;
    opened
        .core
        .connect_relay(
            RELAY_ID.into(),
            SensitiveText::new(uri("https://relay.home.ts.net")),
        )
        .await
        .unwrap();
    opened
        .core
        .set_setting(
            "pipeline.mode".into(),
            SettingValue::Text {
                value: "integrated".into(),
            },
        )
        .await
        .unwrap();
    let removed = opened.core.disconnect_relay(RELAY_ID.into()).await.unwrap();
    assert!(removed.deleted);
    assert!(removed.write.applied);
    assert_eq!(stored_pipeline(&opened), json!({ "mode": "steps" }));
    assert!(opened.secrets.value("relay-home").is_none());
    // 두 번째는 지울 것이 없다.
    assert!(
        !opened
            .core
            .disconnect_relay(RELAY_ID.into())
            .await
            .unwrap()
            .deleted
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn check_reports_the_relay_and_feeds_the_disclosure() {
    let upstream = upstream(FakeUpstream {
        stt_text: String::new(),
        llm_text: String::new(),
        warm_delay: Duration::ZERO,
    })
    .await;
    let relay = RunningRelay::start(&upstream.uri()).await;
    let opened = open().await;
    opened
        .core
        .connect_relay(RELAY_ID.into(), SensitiveText::new(relay.uri()))
        .await
        .unwrap();
    let check = opened.core.check_relay(RELAY_ID.into()).await.unwrap();
    assert_eq!(check.relay, "home");
    assert!(check.reads_bundle);
    assert_eq!(check.protocol, 1);
    let host = upstream.address().to_string();
    assert_eq!(
        check
            .upstreams
            .iter()
            .map(|u| (
                u.id.as_str(),
                u.role,
                u.destination.clone(),
                u.host.as_str()
            ))
            .collect::<Vec<_>>(),
        [
            (
                "gpu",
                RelayUpstreamRole::Stt,
                RelayDestinationView::OwnServer,
                host.as_str()
            ),
            (
                "gpu-llm",
                RelayUpstreamRole::Llm,
                RelayDestinationView::OwnServer,
                host.as_str()
            ),
        ]
    );
    assert!(!format!("{check:?}").contains(&relay.token));

    // 통합 처리가 아니면 전송 표시가 없다.
    assert_eq!(opened.core.pipeline_disclosure(None, None).unwrap(), None);
    opened
        .core
        .set_setting(
            "pipeline.mode".into(),
            SettingValue::Text {
                value: "integrated".into(),
            },
        )
        .await
        .unwrap();
    let without = opened
        .core
        .pipeline_disclosure(None, None)
        .unwrap()
        .unwrap();
    assert_eq!(without.relay, "home");
    assert_eq!(without.relay_host, "127.0.0.1");
    assert!(
        without.sends.audio && without.sends.dictionary && without.sends.style_and_instructions
    );
    assert_eq!(without.upstreams, None);
    let with = opened
        .core
        .pipeline_disclosure(None, Some(check.clone()))
        .unwrap()
        .unwrap();
    assert_eq!(with.upstreams.as_deref(), Some(check.upstreams.as_slice()));
    assert!(with.cloud_vendors.is_empty());
    // 클라우드 업스트림을 신고하면 그 회사 이름을 함께 보인다(겹치지 않게).
    let mut cloud = check.clone();
    for u in &mut cloud.upstreams {
        u.destination = RelayDestinationView::Cloud {
            vendor: "deepgram".into(),
        };
    }
    let with = opened
        .core
        .pipeline_disclosure(None, Some(cloud))
        .unwrap()
        .unwrap();
    assert_eq!(with.cloud_vendors, ["deepgram"]);
    // 프로필이 단계별을 고르면 그 프로필로는 보내지 않는다.
    let profile = opened.core.profiles().unwrap()[0].id.clone();
    opened
        .core
        .set_profile_key(
            profile.clone(),
            "pipeline.mode".into(),
            SettingValue::Text {
                value: "steps".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        opened
            .core
            .pipeline_disclosure(Some(profile), None)
            .unwrap(),
        None
    );
    assert_eq!(
        opened
            .core
            .pipeline_disclosure(Some("ghost".into()), None)
            .unwrap_err(),
        config_error("no_profile", "")
    );
    relay.shut_down().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn check_failures_are_codes() {
    let opened = open().await;
    assert_eq!(
        opened.core.check_relay("home".into()).await.unwrap_err(),
        config_error("unknown_relay", "pipeline.relays")
    );
    opened
        .core
        .connect_relay(
            RELAY_ID.into(),
            SensitiveText::new(uri(&closed_url().await)),
        )
        .await
        .unwrap();
    assert_eq!(
        opened.core.check_relay(RELAY_ID.into()).await.unwrap_err(),
        TalkloftError::Network {
            kind: "connect".into()
        }
    );
    // 토큰을 읽지 못하면 묻지 않는다.
    opened
        .core
        .delete_api_key("relay-home".into())
        .await
        .unwrap();
    assert_eq!(
        opened.core.check_relay(RELAY_ID.into()).await.unwrap_err(),
        TalkloftError::Auth {
            reference: "keychain:relay-home".into()
        }
    );
    // 토큰이 틀리면 릴레이가 거절한다.
    let upstream = upstream(FakeUpstream {
        stt_text: String::new(),
        llm_text: String::new(),
        warm_delay: Duration::ZERO,
    })
    .await;
    let relay = RunningRelay::start(&upstream.uri()).await;
    opened
        .core
        .connect_relay(RELAY_ID.into(), SensitiveText::new(uri(&relay.url)))
        .await
        .unwrap();
    assert_eq!(
        opened.core.check_relay(RELAY_ID.into()).await.unwrap_err(),
        TalkloftError::Network {
            kind: "unauthorized".into()
        }
    );
    relay.shut_down().await;
}

/// 설정 DB 의 기기 설정 문서 쓰기를 `when`(새 본문 `NEW.body` 에 대한 SQL 조건)일 때 실패하게 한다. 쓰기 경로는 그 트랜잭션을
/// 버리고 오류를 낸다 — 연결이 중간에 실패했을 때 무엇이 남는지 본다.
fn fail_settings_writes_when(opened: &Opened, when: &str) {
    let conn = rusqlite::Connection::open(Path::new(&opened.data_dir).join("settings.db")).unwrap();
    conn.execute_batch(&format!(
        "CREATE TRIGGER fail_insert BEFORE INSERT ON settings_document WHEN {when} \
           BEGIN SELECT RAISE(ABORT, 'injected'); END;\n\
         CREATE TRIGGER fail_update BEFORE UPDATE ON settings_document WHEN {when} \
           BEGIN SELECT RAISE(ABORT, 'injected'); END;"
    ))
    .unwrap();
}

/// 설정 쓰기가 실패하면 토큰을 넣지 않는다. 연결은 `pipeline.relays.<id>` 와 `pipeline.relay` 를 한 번의 쓰기로 쓰므로(host
/// `relay::connect`) 어느 칸이 걸려도 쓰기 전체가 버려진다 — 토큰 없는 릴레이가 남지 않는다. 두 조건은 그 두 칸이다.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_connect_leaves_neither_a_token_nor_a_relay_entry() {
    for (step, when) in [
        ("first", "instr(NEW.body, '\"relays\"') > 0"),
        ("second", "instr(NEW.body, '\"relay\":') > 0"),
    ] {
        let opened = open().await;
        fail_settings_writes_when(&opened, when);
        let error = opened
            .core
            .connect_relay(
                RELAY_ID.into(),
                SensitiveText::new(uri("https://relay.home.ts.net")),
            )
            .await
            .expect_err(step);
        assert_eq!(
            error,
            TalkloftError::Storage {
                code: "settings_db".into()
            },
            "{step}"
        );
        assert!(opened.secrets.set_calls().is_empty(), "{step}");
        assert!(opened.secrets.names().is_empty(), "{step}: token left");
        assert_eq!(
            stored_pipeline(&opened),
            json!({ "mode": "steps" }),
            "{step}: relay entry left"
        );
        assert!(
            opened.core.pipeline_settings().unwrap().relays.is_empty(),
            "{step}"
        );
    }
}

/// 설정이 바뀐 뒤의 실패는 까닭과 지운 키를 싣고, 필수 키 거절은 그 제공자의 칸을 가리킨다.
#[test]
fn link_failures_keep_what_the_screen_has_to_tell() {
    use talkloft_host::relay::RelayLinkError;
    let removed = vec![("stt", "gpu".to_owned())];
    assert_eq!(
        crate::relay::link_error(RelayLinkError::NotApplied {
            reason: Some(talkloft_host::AssemblyError::UnknownLlmProvider(
                "gw".into()
            )),
            keys_removed: removed.clone(),
        }),
        TalkloftError::RelayUnfinished {
            code: "relay_not_applied".into(),
            reason: Some("unknown_llm_provider".into()),
            provider: Some("gw".into()),
            keys_removed: vec!["stt.providers.gpu".into()],
            replaced_other: false,
        }
    );
    assert_eq!(
        crate::relay::link_error(RelayLinkError::TokenNotStored {
            source: talkloft_host::SecretError::EmptyName,
            keys_removed: removed,
        }),
        TalkloftError::RelayUnfinished {
            code: "relay_token_not_stored".into(),
            reason: None,
            provider: None,
            keys_removed: vec!["stt.providers.gpu".into()],
            replaced_other: false,
        }
    );
    assert_eq!(
        crate::relay::link_error(RelayLinkError::KeyRequired {
            providers: vec!["dg".into()]
        }),
        TalkloftError::RelayKeyRequired {
            providers: vec!["dg".into()]
        }
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_offer_shows_what_would_be_sent_without_writing_settings() {
    use talkloft_host::relay::relay_proto::RelayInfo;
    use talkloft_host::sync::RelayOffer;
    let opened = open().await;
    let set = opened.core.host().stored_settings().unwrap().set;
    let view = crate::relay::offer_view(
        &set,
        RelayOffer {
            server_url: "https://sync.example.com".into(),
            info: RelayInfo {
                protocol: 1,
                relay_version: "1".into(),
                bundle_schema: 1,
                upstreams: Vec::new(),
            },
            preselected: true,
            already_used: false,
        },
    )
    .unwrap();
    assert_eq!(view.disclosure.relay_host, "sync.example.com");
    assert!(view.disclosure.sends.audio && view.preselected && !view.already_used);
    assert!(opened.core.pipeline_settings().unwrap().relays.is_empty());
}

const LOG_CHILD: &str =
    "relay_tests::connect_and_check_failures_keep_the_token_out_of_the_log_child";

/// 연결·연결 확인의 실패 길이 토큰을 로그에 남기지 않는다. 로그 출구는 Kotlin 의 logcat 자리([`crate::tests::Captured`])다.
///
/// 로그는 이 시험 바이너리를 자식 프로세스로 다시 띄워 전역 구독자(`install_log_sink`, Android 와 같은 길)로 본다
/// (`talkloft_core::test_support::run_log_child`). 범위 구독자(`with_default`)로 보면, 병렬로 도는 다른 시험이
/// 구독자 없이 같은 `info!`·`warn!` 자리를 먼저 지날 때 tracing 이 그 자리를 「받는 구독자 없음」으로 기억해 두어 줄이
/// 빠진다 — 빠진 줄은 토큰이 있어도 보이지 않고, 너무 많이 빠지면 줄 수 단언이 가끔 실패한다(2026-11-28 판단 기록).
#[test]
fn connect_and_check_failures_keep_the_token_out_of_the_log() {
    talkloft_core::test_support::run_log_child(LOG_CHILD);
}

#[test]
#[ignore = "자식 프로세스 전용: connect_and_check_failures_keep_the_token_out_of_the_log 이 띄운다"]
fn connect_and_check_failures_keep_the_token_out_of_the_log_child() {
    use secrecy::SecretString;

    // 구독자는 `capture_logs` 대신 Android 와 같은 `install_log_sink` 로 건다. 자식인지만 도우미의 환경 변수로 본다.
    if std::env::var_os(talkloft_core::test_support::LOG_CHILD_ENV).is_none() {
        return;
    }
    const CANARY: &str = "CANARYrelaytoken_0123456789";
    let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    crate::install_log_sink(
        Box::new(crate::tests::Captured(std::sync::Arc::clone(&lines))),
        LogLevel::Trace,
    )
    .unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let opened = rt.block_on(open());
    let closed = rt.block_on(closed_url());
    let host = opened.core.host();
    let link = |rest: &str| SecretString::from(format!("talkloft-relay:{rest}"));
    for bad in [
        format!("9:{CANARY}:https://r"),
        format!("x:{CANARY}:https://r"),
        format!("1:{CANARY}:ftp://r"),
        format!("1:{CANARY}:http://8.8.8.8"),
    ] {
        crate::relay::connect(host, RELAY_ID, &link(&bad)).unwrap_err();
    }
    crate::relay::connect(host, "Bad.Id", &link(&format!("1:{CANARY}:https://r"))).unwrap_err();
    // 연결은 되고 확인이 실패한다(아무도 듣지 않는 주소).
    crate::relay::connect(host, RELAY_ID, &link(&format!("1:{CANARY}:{closed}"))).unwrap();
    assert_eq!(
        crate::relay::check(host, rt.handle(), RELAY_ID).unwrap_err(),
        TalkloftError::Network {
            kind: "connect".into()
        }
    );
    // 설정 쓰기가 실패한 연결.
    fail_settings_writes_when(&opened, "instr(NEW.body, '\"other\"') > 0");
    crate::relay::connect(host, "other", &link(&format!("1:{CANARY}:https://r"))).unwrap_err();

    let lines = lines.lock().unwrap();
    // 실패 길마다 줄이 실제로 잡혔는지 먼저 본다 — 빠진 줄은 아래 검사를 비껴간다.
    for (expected, count) in [
        ("relay connection link refused", 3),
        ("relay address refused", 1),
        ("relay id refused", 1),
        ("relay connected", 1),
        ("relay check failed", 1),
        ("ffi 호출이 실패했다", 1),
    ] {
        let seen = lines
            .iter()
            .filter(|(_, _, message)| message.starts_with(expected))
            .count();
        assert!(seen >= count, "{expected}: {seen} lines in {lines:?}");
    }
    for (_, target, message) in lines.iter() {
        assert!(!message.contains(CANARY), "{target}: token in the log");
    }
}

/// 이 규칙 전에(가져오기 등으로) 들어온 대문자·점 릴레이 ID 도 설정은 읽히고(경고), Android 에서 끊을 수 있다. 새로 연결하는
/// ID 는 같은 규칙(config `relay_id_problem`)으로 거절한다.
#[tokio::test(flavor = "multi_thread")]
async fn an_imported_relay_id_outside_the_shape_can_still_be_disconnected() {
    use talkloft_config::KeyPath;
    use talkloft_config::settings::Change;
    use talkloft_host::settings::Edit;

    const ODD: &str = "My.Relay";
    // 쓰기 경로는 새 꼴 밖 ID 를 거절한다(host `new_relay_id_problems`). 규칙 전에 들어온 ID 를 흉내 내려고 꼴 안의
    // 자리표시 ID 로 쓴 뒤 설정 DB 의 본문을 직접 바꾼다.
    const PLACEHOLDER: &str = "legacy-placeholder";
    let opened = open().await;
    let host = opened.core.host();
    let pipeline = KeyPath::root().key("pipeline");
    for (path, value) in [
        (
            pipeline.key("relays").key(PLACEHOLDER),
            json!({ "base_url": "https://relay.example.org", "token": format!("keychain:relay-{PLACEHOLDER}") }),
        ),
        (pipeline.key("relay"), json!(PLACEHOLDER)),
        (pipeline.key("mode"), json!("integrated")),
    ] {
        let written = host
            .write_settings(Edit::Screen(Change::SetKey { path, value }))
            .unwrap();
        assert!(written.outcome.applied);
    }
    let conn = rusqlite::Connection::open(Path::new(&opened.data_dir).join("settings.db")).unwrap();
    let renamed = conn
        .execute(
            "UPDATE settings_document SET body = replace(body, ?1, ?2) WHERE name = 'config'",
            [PLACEHOLDER, ODD],
        )
        .unwrap();
    assert_eq!(renamed, 1);
    drop(conn);
    // 새로 들이는 같은 꼴 밖 ID 는 쓰기 경로가 거절한다.
    assert!(
        host.write_settings(Edit::Import(Change::SetKey {
            path: pipeline.key("relays").key("Other.Relay"),
            value: json!({ "base_url": "https://relay.example.org", "token": "keychain:relay-Other.Relay" }),
        }))
        .is_err()
    );
    opened
        .core
        .set_api_key("relay-My.Relay".into(), TOKEN.into())
        .await
        .unwrap();
    assert_eq!(
        opened
            .core
            .connect_relay(ODD.into(), SensitiveText::new(uri("https://r")))
            .await
            .unwrap_err(),
        config_error("relay_id", "pipeline.relays")
    );
    let removed = opened.core.disconnect_relay(ODD.into()).await.unwrap();
    assert!(removed.deleted);
    assert_eq!(stored_pipeline(&opened), json!({ "mode": "steps" }));
    // 없는 릴레이는 꼴을 본다.
    assert_eq!(
        opened
            .core
            .disconnect_relay("Ghost.Id".into())
            .await
            .unwrap_err(),
        config_error("relay_id", "pipeline.relays")
    );
}

/// 연결한 뒤 주소가 바뀌면 키 상태·릴레이 연결 확인·원격 STT 연결 확인이 「키 없음」이 아닌 「다른 서버」를 낸다(D-93).
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_address_reports_another_server_not_a_missing_key() {
    let opened = open().await;
    let link = "talkloft-relay:1:DeviceTokenDeviceToken01:http://127.0.0.1:1";
    opened
        .core
        .connect_relay(RELAY_ID.into(), SensitiveText::new(link.into()))
        .await
        .unwrap();
    for (key_path, value) in [
        ("pipeline.relays.home.base_url", "http://127.0.0.1:2"),
        ("stt.providers.gw.type", "openai_compatible"),
    ] {
        if key_path.ends_with(".type") {
            let entry = |key: &str, value: &str| SettingEntry {
                key: key.into(),
                value: SettingValue::Text {
                    value: value.into(),
                },
            };
            opened
                .core
                .set_setting(
                    "stt.providers.gw".into(),
                    SettingValue::Map {
                        entries: vec![
                            entry("type", value),
                            entry("base_url", "http://127.0.0.1:2/v1"),
                            entry("model", "m"),
                            entry("api_key", "keychain:relay-home"),
                        ],
                    },
                )
                .await
                .unwrap();
        } else {
            opened
                .core
                .set_setting(
                    key_path.into(),
                    SettingValue::Text {
                        value: value.into(),
                    },
                )
                .await
                .unwrap();
        }
    }
    opened
        .core
        .set_setting(
            "stt.remote".into(),
            SettingValue::Text { value: "gw".into() },
        )
        .await
        .unwrap();

    match opened.core.check_relay(RELAY_ID.into()).await {
        Err(TalkloftError::Config { code, .. }) => assert_eq!(code, "token_other_server"),
        other => panic!("{other:?}"),
    }
    let check = opened.core.check_stt(None).await.unwrap();
    assert_eq!(check.code, "token_other_server");
    let key = opened
        .core
        .api_keys()
        .await
        .unwrap()
        .into_iter()
        .find(|k| k.name == "relay-home")
        .unwrap();
    assert_eq!(key.state, KeyState::OtherServer);
    assert_eq!(key.other_server_providers, ["gw"]);
}

/// 예약 이름은 「앱이 쓰는 이름」(D-94), 읽지 못한 릴레이 기록은 「토큰을 읽지 못함」이다. 둘 다 「키 없음」이 아니다.
#[tokio::test(flavor = "multi_thread")]
async fn reserved_names_and_unreadable_tokens_have_their_own_codes() {
    let opened = open().await;
    let link = "talkloft-relay:1:DeviceTokenDeviceToken01:http://127.0.0.1:1";
    opened
        .core
        .connect_relay(RELAY_ID.into(), SensitiveText::new(link.into()))
        .await
        .unwrap();
    for name in ["talkloft-sync-key", "relay_origin.home"] {
        assert_eq!(
            opened
                .core
                .set_api_key(name.into(), TOKEN.into())
                .await
                .unwrap_err(),
            config_error("secret_name_reserved", "")
        );
        assert_eq!(
            opened.core.delete_api_key(name.into()).await.unwrap_err(),
            config_error("secret_name_reserved", "")
        );
    }
    crate::callbacks::SecretStore::set(&opened.secrets, "relay_origin.home".into(), "{}".into())
        .unwrap();
    match opened.core.check_relay(RELAY_ID.into()).await {
        Err(TalkloftError::Config { code, .. }) => assert_eq!(code, "token_unreadable"),
        other => panic!("{other:?}"),
    }
}
