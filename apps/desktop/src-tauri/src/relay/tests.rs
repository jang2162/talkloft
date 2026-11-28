//! 「릴레이」 화면 시험. 설정은 임시 데이터 폴더의 설정 DB, 토큰은 메모리 보안 저장소다. 연결 확인은 시험 안에서 루프백
//! 임의 포트(`127.0.0.1:0`)에 띄운 실제 `talkloft-relay`(임시 데이터 폴더)로 하고, 그 뒤의 업스트림은 가짜 서버(wiremock)다.
//! 연결·끊기는 명령과 같은 흐름([`connect_flow`]·[`disconnect_flow`])을 host 로 부른다 — 명령은 그 흐름을 앱의 쓰기 경로로
//! 부를 뿐이다.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use talkloft_config::Platform;
use talkloft_engine::supervisor::SupervisorOptions;
use talkloft_runtime::secrets::MemorySecretStore;
use talkloft_runtime::{Paths, Runtime, RuntimeOptions, SettingsSource};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

fn start(root: &Path) -> Runtime {
    Runtime::start(RuntimeOptions {
        paths: Paths::new(root.join("data")),
        platform: Platform::MacOs,
        secrets: Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>),
        resource_dir: None,
        engine: SupervisorOptions::default(),
        settings: SettingsSource::Database,
    })
    .unwrap()
    .0
}

fn set(runtime: &Runtime) -> ConfigSet {
    runtime.stored_settings().unwrap().set.as_ref().clone()
}

fn write(runtime: &Runtime, change: Change) {
    runtime.write_settings(Edit::Screen(change)).unwrap();
}

/// 루프백 임의 포트에 띄운 릴레이. 업스트림 STT `gpu`·LLM `gpu-llm` 은 가짜 서버다.
struct RunningRelay {
    url: String,
    token: String,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
    _dir: tempfile::TempDir,
}

impl RunningRelay {
    async fn start(upstream: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(talkloft_relay::Db::open_in(dir.path()).unwrap());
        let token = db
            .create("desktop", talkloft_relay::now_ms())
            .unwrap()
            .token;
        let yaml = format!(
            "stt:\n  - id: gpu\n    type: openai_compatible\n    base_url: {upstream}/v1\n    model: fake-whisper\n\
             llm:\n  - id: gpu-llm\n    type: openai_compatible\n    base_url: {upstream}/v1\n    model: fake-llm\n"
        );
        let config = talkloft_relay::RelayConfig::parse(Path::new("relay.yaml"), &yaml).unwrap();
        let upstreams = talkloft_relay::Upstreams::build(&config).unwrap();
        let state = talkloft_relay::AppState::new(
            db,
            upstreams,
            talkloft_relay::SessionSettings::default(),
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
            _dir: dir,
        }
    }

    fn uri(&self) -> SecretString {
        SecretString::from(format!("talkloft-relay:1:{}:{}", self.token, self.url))
    }

    async fn shut_down(mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        let _ = tokio::time::timeout(Duration::from_secs(5), &mut self.task).await;
    }
}

fn connected(
    result: Result<std::result::Result<host_relay::Connected, Vec<FieldError>>>,
) -> host_relay::Connected {
    match result.unwrap() {
        Ok(connected) => connected,
        Err(errors) => panic!("refused: {errors:?}"),
    }
}

/// 데스크톱 연결 → 연결 확인 → 전송 표시 → 끊기가 루프백 릴레이로 끝까지 돈다.
#[tokio::test]
async fn a_desktop_connect_is_checked_against_a_loopback_relay() {
    let upstream = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&upstream)
        .await;
    let relay = RunningRelay::start(&upstream.uri()).await;
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());

    let first = connected(connect_flow(runtime.host(), &relay.uri()));
    assert!(!first.reconnected);
    let view = screen_view(&set(&runtime), None, false);
    let shown = view.relay.as_ref().expect("relay shown");
    assert_eq!(shown.id, DESKTOP_RELAY_ID);
    assert_eq!(shown.base_url, relay.url);
    assert!(shown.in_use);
    assert!(!view.integrated, "connecting does not turn integrated on");
    // 처음 값은 이 기기 모델이라 데스크톱의 지금 음성 인식은 아무 데도 가지 않는다(단계별).
    assert_eq!(view.steps_disclosure, None);
    let disclosure = view.disclosure.as_ref().expect("disclosure before check");
    assert!(disclosure.audio && disclosure.dictionary && disclosure.style_and_instructions);
    assert_eq!(disclosure.upstreams, None);
    assert!(!format!("{view:?}").contains(&relay.token));

    match check_flow(&set(&runtime), runtime.secrets()).await {
        RelayCheckView::Ok {
            reads_bundle,
            disclosure: Some(disclosure),
            ..
        } => {
            assert!(reads_bundle);
            let upstreams = disclosure.upstreams.expect("upstreams after check");
            let mut ids: Vec<(String, GatewayPart)> =
                upstreams.iter().map(|u| (u.id.clone(), u.role)).collect();
            ids.sort_by(|a, b| a.0.cmp(&b.0));
            assert_eq!(
                ids,
                [
                    ("gpu".to_owned(), GatewayPart::Stt),
                    ("gpu-llm".to_owned(), GatewayPart::Llm)
                ]
            );
            assert!(upstreams.iter().all(|u| u.vendor.is_none()));
            assert!(disclosure.cloud_vendors.is_empty());
        }
        other => panic!("check failed: {other:?}"),
    }

    // 같은 화면에서 다른 링크를 붙이면 그 릴레이에 다시 연결한다(ID 는 그대로, 토큰이 바뀜).
    let wrong = SecretString::from(format!(
        "talkloft-relay:1:{}:{}",
        "WrongTokenWrongToken0123", relay.url
    ));
    assert!(connected(connect_flow(runtime.host(), &wrong)).reconnected);
    assert_eq!(
        check_flow(&set(&runtime), runtime.secrets()).await,
        RelayCheckView::Failed {
            code: "unauthorized".to_owned()
        }
    );

    assert!(disconnect_flow(runtime.host()).unwrap());
    let view = screen_view(&set(&runtime), None, false);
    assert_eq!(view.relay, None);
    assert_eq!(
        check_flow(&set(&runtime), runtime.secrets()).await,
        RelayCheckView::Failed {
            code: "unknown_relay".to_owned()
        }
    );
    assert!(!disconnect_flow(runtime.host()).unwrap());
    relay.shut_down().await;
}

#[test]
fn bad_links_are_field_errors_with_codes() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let cases = [
        (
            "https://relay.home.ts.net",
            FieldErrorCode::RelayUriScheme,
            "",
        ),
        (
            "talkloft-relay:9:AbCdEfGhIjKlMnOpQr:https://a.example",
            FieldErrorCode::RelayUriNewer,
            "",
        ),
        (
            "talkloft-relay:1:AbCdEfGhIjKlMnOpQr:http://relay.example.com",
            FieldErrorCode::RelayAddress,
            "pipeline.relays.home.base_url",
        ),
    ];
    for (link, code, path) in cases {
        let errors = connect_flow(runtime.host(), &SecretString::from(link))
            .unwrap()
            .expect_err(link);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, Some(code), "{link}");
        assert_eq!(errors[0].path, path);
    }
    assert!(set(&runtime).config.pipeline.relays.is_empty());
}

fn connect_fake(runtime: &Runtime) {
    let uri = SecretString::from("talkloft-relay:1:AbCdEfGhIjKlMnOpQr:https://relay.home.ts.net");
    connected(connect_flow(runtime.host(), &uri));
}

#[test]
fn integrated_needs_a_relay_and_turning_it_off_removes_the_key() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let errors = integrated_change(true, &set(&runtime)).unwrap_err();
    assert_eq!(errors[0].code, Some(FieldErrorCode::NoRelay));
    assert_eq!(errors[0].path, MODE_KEY);

    connect_fake(&runtime);
    write(&runtime, integrated_change(true, &set(&runtime)).unwrap());
    assert!(screen_view(&set(&runtime), None, false).integrated);
    write(&runtime, integrated_change(false, &set(&runtime)).unwrap());
    assert_eq!(set(&runtime).config.pipeline.mode, PipelineMode::Steps);

    // 끊기는 통합 처리를 끈다.
    write(&runtime, integrated_change(true, &set(&runtime)).unwrap());
    disconnect_flow(runtime.host()).unwrap();
    assert_eq!(set(&runtime).config.pipeline.mode, PipelineMode::Steps);
}

#[test]
fn a_profile_picks_integrated_only_with_a_relay_and_a_synced_one_is_steps_here() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let id = set(&runtime).profiles.profiles[0].id.clone();
    let errors =
        profile_pipeline_change(&id, Some(PipelineChoice::Integrated), &set(&runtime)).unwrap_err();
    assert_eq!(errors[0].code, Some(FieldErrorCode::NoRelay));
    assert_eq!(errors[0].part, "profiles");

    // 동기화로 온 값처럼 칸을 지나지 않고 쓴 `integrated` 프로필: 릴레이가 없으니 단계별이다.
    write(
        &runtime,
        Change::SetProfileKey {
            id: id.clone(),
            path: KeyPath::parse(MODE_KEY),
            value: json!("integrated"),
        },
    );
    let config = set(&runtime);
    let profile = config.profiles.get(&id).unwrap();
    assert!(steps_without_relay(&config, profile));

    // 연결하면 그 프로필은 곧바로 릴레이로 간다(부작용 ①) — 화면이 그 프로필을 알린다.
    connect_fake(&runtime);
    let config = set(&runtime);
    assert!(!steps_without_relay(
        &config,
        config.profiles.get(&id).unwrap()
    ));
    let view = screen_view(&config, None, false);
    assert_eq!(
        view.integrated_profiles
            .iter()
            .map(|p| p.id.as_str())
            .collect::<Vec<_>>(),
        [id.as_str()]
    );
    write(
        &runtime,
        profile_pipeline_change(&id, None, &config).unwrap(),
    );
    assert_eq!(set(&runtime).profiles.get(&id).unwrap().pipeline.mode, None);
    write(
        &runtime,
        profile_pipeline_change(&id, Some(PipelineChoice::Steps), &set(&runtime)).unwrap(),
    );
    assert_eq!(
        set(&runtime).profiles.get(&id).unwrap().pipeline.mode,
        Some(PipelineMode::Steps)
    );
}

#[test]
fn use_relay_writes_the_gateway_into_the_own_server_slots() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let loaded = runtime.stored_settings().unwrap();
    assert_eq!(
        gateway_stt_change(&loaded).unwrap_err()[0].code,
        Some(FieldErrorCode::NoRelay)
    );
    assert_eq!(
        gateway_llm_change(&loaded.set).unwrap_err()[0].code,
        Some(FieldErrorCode::NoRelay)
    );
    connect_fake(&runtime);
    let gateway = gateway_view(&set(&runtime)).unwrap();
    assert_eq!(gateway.base_url, "https://relay.home.ts.net/v1");

    write(
        &runtime,
        gateway_stt_change(&runtime.stored_settings().unwrap()).unwrap(),
    );
    write(&runtime, gateway_llm_change(&set(&runtime)).unwrap());
    let config = set(&runtime);
    let remote_id = config
        .config
        .stt
        .remote
        .clone()
        .expect("stt.remote written");
    let remote = &config.config.stt.providers[&remote_id];
    assert_eq!(
        remote.base_url.as_deref(),
        Some("https://relay.home.ts.net/v1")
    );
    assert_eq!(
        remote.api_key,
        Some(talkloft_config::SecretRef::Keychain("relay-home".into()))
    );
    let local = &config.config.llm.providers[settings_screen::llm::LOCAL_PROVIDER];
    assert_eq!(
        local.base_url.as_deref(),
        Some("https://relay.home.ts.net/v1")
    );
    assert_eq!(
        local.api_key,
        Some(talkloft_config::SecretRef::Keychain("relay-home".into()))
    );
    // 끊기 전에 화면이 「이 제공자는 키가 없어진다」를 보인다.
    let users = screen_view(&config, None, true).gateway_users;
    assert_eq!(users.len(), 2, "{users:?}");

    // 이미 있는 「내 서버」면 주소·키만 바꾸고 모델은 그대로다.
    write(
        &runtime,
        Change::Batch(vec![
            Change::SetKey {
                path: KeyPath::parse(&format!("stt.providers.{remote_id}.model")),
                value: json!("whisper-large"),
            },
            Change::SetKey {
                path: KeyPath::parse(&format!("stt.providers.{remote_id}.base_url")),
                value: json!("http://100.64.0.9:8080/v1"),
            },
            Change::RemoveKey {
                path: KeyPath::parse(&format!("stt.providers.{remote_id}.api_key")),
            },
        ]),
    );
    write(
        &runtime,
        gateway_stt_change(&runtime.stored_settings().unwrap()).unwrap(),
    );
    let config = set(&runtime);
    let remote = &config.config.stt.providers[&remote_id];
    assert_eq!(remote.model.as_deref(), Some("whisper-large"));
    assert_eq!(
        remote.base_url.as_deref(),
        Some("https://relay.home.ts.net/v1")
    );
    assert_eq!(
        remote.api_key,
        Some(talkloft_config::SecretRef::Keychain("relay-home".into()))
    );
}

/// 화면이 다루는 릴레이가 이미 있으면(가져오기 등으로 다른 ID) 새 릴레이를 늘리지 않고 그 ID 로 다시 연결한다.
#[test]
fn a_paste_reconnects_the_relay_on_screen_instead_of_adding_one() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let uri = SecretString::from("talkloft-relay:1:AbCdEfGhIjKlMnOpQr:https://relay.office.ts.net");
    host_relay::connect(runtime.host(), "office", &uri).unwrap();
    let again =
        SecretString::from("talkloft-relay:1:ZyXwVuTsRqPoNmLkJi:https://relay2.office.ts.net");
    assert!(connected(connect_flow(runtime.host(), &again)).reconnected);
    let config = set(&runtime);
    assert_eq!(
        config.config.pipeline.relays.keys().collect::<Vec<_>>(),
        ["office"]
    );
    assert_eq!(
        config.config.pipeline.relays["office"].base_url,
        "https://relay2.office.ts.net"
    );
}

/// `local` 이 다른 종류(`anthropic`)면 주소·키만 바꾸지 않고 `openai_compatible` 게이트웨이로 통째로 쓴다.
#[test]
fn use_relay_for_llm_rewrites_a_local_of_another_kind() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    connect_fake(&runtime);
    write(
        &runtime,
        Change::SetKey {
            path: KeyPath::parse("llm.providers.local"),
            value: json!({ "type": "anthropic", "model": "claude-haiku-5-5", "api_key": "keychain:anthropic" }),
        },
    );
    write(&runtime, gateway_llm_change(&set(&runtime)).unwrap());
    let config = set(&runtime);
    let local = &config.config.llm.providers[settings_screen::llm::LOCAL_PROVIDER];
    assert_eq!(
        local.kind,
        talkloft_config::config_file::LlmProviderType::OpenaiCompatible
    );
    assert_eq!(
        local.base_url.as_deref(),
        Some("https://relay.home.ts.net/v1")
    );
    assert_eq!(local.model, GATEWAY_MODEL);
}
