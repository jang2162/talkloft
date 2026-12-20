//! 릴레이 토큰은 받은 서버에만 간다(D-93 「완료 조건」). 루프백의 가짜 서버 둘을 띄우고, 연결한 뒤 설정을 바꿔 실제
//! 요청(원격 STT·LLM·통합 처리·연결 확인 둘)까지 보낸 다음, 다른 서버가 받은 어느 요청에도 토큰이 없는지 본다.
//! 보안 저장소는 메모리다.

use std::ffi::OsString;
use std::sync::Arc;

use secrecy::SecretString;
use serde_json::{Value, json};
use talkloft_config::settings::{
    Change, ExportOptions, ImportFile, ImportMode, ImportOptions, Part, export, import,
};
use talkloft_config::{KeyPath, Platform};
use talkloft_core::{CancelToken, ChatMessage, ChatRole, LlmRequest, Sensitive, SttRequest};
use talkloft_host::relay::UtteranceMeta;
use talkloft_host::relay::{check, connect_token};
use talkloft_host::secrets::MemorySecretStore;
use talkloft_host::settings::Edit;
use talkloft_host::{Host, HostOptions, Secrets, SettingsSource, SttCheckRequest};
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, ResponseTemplate};

const OLD_TOKEN: &str = "OldOldOldOldOldOldOld-CANARY_9999";
const TOKEN: &str = "AbCdEfGhIjKlMnOpQrStUv-CANARY_0123";

struct Opened {
    _dir: tempfile::TempDir,
    host: Host,
}

fn open() -> Opened {
    let dir = tempfile::tempdir().unwrap();
    let (host, _) = Host::open(HostOptions {
        data_dir: dir.path().to_owned(),
        platform: Platform::MacOs,
        secrets: Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>),
        device_name: "test-host".to_owned(),
        settings: SettingsSource::Database,
    })
    .unwrap();
    Opened { _dir: dir, host }
}

async fn server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(any())
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&server)
        .await;
    server
}

fn write(host: &Host, path: &str, value: Value) {
    host.write_settings(Edit::Screen(Change::SetKey {
        path: KeyPath::parse(path),
        value,
    }))
    .unwrap();
}

fn connect_to(host: &Host, server: &MockServer, token: &str) {
    connect_token(host, "home", &server.uri(), SecretString::from(token)).unwrap();
}

fn provider(server: &MockServer) -> Value {
    json!({ "type": "openai_compatible", "base_url": format!("{}/v1", server.uri()), "model": "relay", "api_key": "keychain:relay-home" })
}

/// 게이트웨이 제공자 둘(원격 STT, LLM)을 `server` 에 두고 릴레이 토큰을 키로 쓴다.
fn gateway(host: &Host, server: &MockServer) {
    write(host, "stt.providers.gw", provider(server));
    write(host, "stt.remote", json!("gw"));
    write(host, "llm.providers.gate", provider(server));
    write(host, "llm.chain", json!(["gate"]));
}

/// 토큰을 싣는 다섯 길을 모두 지난다. 결과는 보지 않는다(가짜 서버라 실패해도 요청은 나간다).
async fn send_everything(host: &Host, relay: &str) {
    let assembly = host.assembly();
    let set = assembly.config().clone();

    let _ = assembly
        .remote_stt("gw")
        .unwrap()
        .transcribe(
            SttRequest {
                pcm: vec![0.0_f32; 1600].into(),
                language: None,
                vocabulary: Vec::new(),
                context_terms: 0,
                context_prompt: None,
            },
            CancelToken::new(),
        )
        .await;
    let _ = assembly
        .llm_provider("gate")
        .unwrap()
        .complete(
            LlmRequest {
                system: Sensitive::new("s".to_owned()),
                messages: vec![ChatMessage {
                    role: ChatRole::User,
                    content: Sensitive::new("u".to_owned()),
                }],
                temperature: 0.0,
                max_output_tokens: 8,
            },
            CancelToken::new(),
        )
        .await;
    let start = assembly
        .integrated_pipeline_via(relay, None, None, UtteranceMeta::default())
        .unwrap();
    let _ = start
        .pipeline
        .provider
        .open(start.pipeline.start, CancelToken::new())
        .await;
    let _ = check(&set, host.secrets(), relay).await;
    let _ = SttCheckRequest::resolving(&set, host.secrets(), Some("gw"))
        .unwrap()
        .send()
        .await;
}

/// `server` 가 받은 요청 가운데 머리 어딘가에 `token` 이 든 것의 경로.
async fn carrying(server: &MockServer, token: &str) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| {
            request
                .headers
                .iter()
                .any(|(_, value)| value.to_str().is_ok_and(|v| v.contains(token)))
        })
        .map(|request| request.url.path().to_owned())
        .collect()
}

/// 대조군: 같은 서버로 보낼 때는 다섯 요청 모두 토큰을 싣는다(그래야 「안 갔다」가 뜻이 있다).
async fn assert_sends_to(host: &Host, server: &MockServer, token: &str) {
    server.received_requests().await.unwrap();
    let before = carrying(server, token).await.len();
    send_everything(host, "home").await;
    let sent = carrying(server, token).await;
    assert_eq!(sent.len() - before, 5, "{sent:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn changing_a_gateway_address_does_not_carry_the_token_along() {
    let (a, b) = (server().await, server().await);
    let opened = open();
    connect_to(&opened.host, &a, TOKEN);
    gateway(&opened.host, &a);
    assert_sends_to(&opened.host, &a, TOKEN).await;

    gateway(&opened.host, &b);
    send_everything(&opened.host, "home").await;
    assert_eq!(carrying(&b, TOKEN).await, Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn another_relay_slot_naming_the_token_does_not_get_it() {
    let (a, b) = (server().await, server().await);
    let opened = open();
    connect_to(&opened.host, &a, TOKEN);
    gateway(&opened.host, &a);
    write(
        &opened.host,
        "pipeline.relays.other",
        json!({ "base_url": b.uri(), "token": "keychain:relay-home" }),
    );
    send_everything(&opened.host, "other").await;
    assert_eq!(carrying(&b, TOKEN).await, Vec::<String>::new());
}

/// 옛 서버(B)를 쓰던 설정을 새 서버(A)로 옮겨 연결한 뒤, 가져오기를 되돌린다.
#[tokio::test(flavor = "multi_thread")]
async fn undoing_an_import_does_not_send_the_new_token_to_the_old_server() {
    let (a, b) = (server().await, server().await);
    let opened = open();
    connect_to(&opened.host, &b, OLD_TOKEN);
    gateway(&opened.host, &b);
    // 되돌릴 수 있는 쓰기(가져오기) 하나로 주소를 A 로 옮긴다.
    opened
        .host
        .write_settings(Edit::Import(Change::Batch(vec![
            Change::SetKey {
                path: KeyPath::parse("stt.providers.gw"),
                value: provider(&a),
            },
            Change::SetKey {
                path: KeyPath::parse("llm.providers.gate"),
                value: provider(&a),
            },
            Change::SetKey {
                path: KeyPath::parse("pipeline.relays.home.base_url"),
                value: json!(a.uri()),
            },
        ])))
        .unwrap();
    connect_to(&opened.host, &a, TOKEN);
    assert_sends_to(&opened.host, &a, TOKEN).await;

    let id = opened.host.settings_changes(1).unwrap()[0].id;
    opened.host.write_settings(Edit::Undo(id)).unwrap();
    send_everything(&opened.host, "home").await;
    assert_eq!(carrying(&b, TOKEN).await, Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn importing_an_old_backup_does_not_send_the_new_token_to_the_old_server() {
    let (a, b) = (server().await, server().await);
    let opened = open();
    connect_to(&opened.host, &b, OLD_TOKEN);
    gateway(&opened.host, &b);
    let backup = export(
        &opened.host.stored_settings().unwrap().settings,
        &[Part::Config],
        &ExportOptions {
            platform: Platform::MacOs,
            redact: false,
        },
    );

    connect_to(&opened.host, &a, TOKEN);
    gateway(&opened.host, &a);
    assert_sends_to(&opened.host, &a, TOKEN).await;

    let files: Vec<ImportFile> = backup
        .into_iter()
        .map(|file| ImportFile {
            part: Part::Config,
            path: "config.yaml".into(),
            text: file.text,
        })
        .collect();
    let imported = import(
        &files,
        &opened.host.stored_settings().unwrap().settings,
        &ImportOptions::new(ImportMode::Replace, Platform::MacOs),
    )
    .unwrap();
    opened
        .host
        .write_settings(Edit::Import(imported.change))
        .unwrap();
    let relay = &opened
        .host
        .stored_settings()
        .unwrap()
        .set
        .config
        .pipeline
        .relays["home"];
    assert_eq!(
        relay.base_url,
        b.uri(),
        "the backup restored the old address"
    );
    send_everything(&opened.host, "home").await;
    assert_eq!(carrying(&b, TOKEN).await, Vec::<String>::new());
}
