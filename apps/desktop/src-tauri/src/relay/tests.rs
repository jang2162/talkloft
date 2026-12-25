//! 「릴레이」 화면 시험. 설정은 임시 데이터 폴더의 설정 DB, 토큰은 메모리 보안 저장소다. 연결 확인은 시험 안에서 루프백
//! 임의 포트(`127.0.0.1:0`)에 띄운 실제 `talkloft-relay`(메모리의 토큰 표)로 하고, 그 뒤의 업스트림은 가짜 서버(wiremock)다.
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
use talkloft_runtime::sync::{RelayOffer, RelayOfferFailure, SYNC_TOKEN_SECRET};
use talkloft_runtime::{Paths, Runtime, RuntimeOptions, SettingsSource};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::settings_screen::stt;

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
        let auth = Arc::new(talkloft_relay::test_support::StaticTokens::default());
        let token = auth.issue("acct", "desktop");
        let yaml = format!(
            "stt:\n  - id: gpu\n    type: openai_compatible\n    base_url: {upstream}/v1\n    model: fake-whisper\n\
             llm:\n  - id: gpu-llm\n    type: openai_compatible\n    base_url: {upstream}/v1\n    model: fake-llm\n"
        );
        let config = talkloft_relay::RelayConfig::parse(Path::new("relay.yaml"), &yaml).unwrap();
        let upstreams = talkloft_relay::Upstreams::build(&config).unwrap();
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

fn connected(result: Result<LinkResult>) -> host_relay::Connected {
    match result.unwrap() {
        Ok(connected) => connected,
        Err(failure) => panic!("refused: {failure:?}"),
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
        let failure = connect_flow(runtime.host(), &SecretString::from(link))
            .unwrap()
            .expect_err(link);
        let LinkFailure::Rejected(errors) = failure else {
            panic!("{link}: {failure:?}");
        };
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

// ---- 동기화 서버의 릴레이(D-91 「앱의 연결」) ----

const DEVICE_TOKEN: &str = "device-token-0123456789";
const SERVER: &str = "https://home.ts.net";

/// 동기화에 연결한 것처럼 기기 토큰을 둔다. 끊기·견주기는 설정 DB 의 연결이 아니라 이 토큰을 본다.
fn hold_device_token(runtime: &Runtime) {
    runtime
        .secrets()
        .store()
        .set(SYNC_TOKEN_SECRET, &SecretString::from(DEVICE_TOKEN))
        .unwrap();
}

fn use_server(runtime: &Runtime) -> UsedSyncRelay {
    use_sync_relay(runtime.host(), SERVER, SecretString::from(DEVICE_TOKEN)).unwrap()
}

fn offer(preselected: bool) -> RelayOffer {
    RelayOffer {
        server_url: SERVER.to_owned(),
        info: serde_json::from_value(json!({
            "protocol": talkloft_llm::relay_proto::PROTOCOL_VERSION,
            "relay_version": "0.1.1",
            "bundle_schema": 1,
            "upstreams": [{ "id": "stt", "role": "stt", "destination": { "kind": "own_server" },
                "host": "127.0.0.1:1", "retention": "not_stored", "status": "up" }],
        }))
        .unwrap(),
        preselected,
        already_used: false,
    }
}

#[test]
fn the_offer_carries_the_disclosure_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let view = offer_view(&set(&runtime), Ok(offer(true)));
    let SyncRelayOfferView::Offer {
        host,
        disclosure,
        preselected,
        already_used,
    } = view
    else {
        panic!("{view:?}");
    };
    assert_eq!(host, "home.ts.net");
    assert!(preselected && !already_used);
    assert!(disclosure.audio && disclosure.dictionary);
    assert_eq!(disclosure.relay_host, "home.ts.net");
    assert_eq!(disclosure.upstreams.unwrap().len(), 1);
    assert!(set(&runtime).config.pipeline.relays.is_empty());

    assert_eq!(
        offer_view(&set(&runtime), Err(RelayOfferFailure::NoRelay)),
        SyncRelayOfferView::None {
            code: "no_relay".to_owned()
        }
    );
}

#[test]
fn using_the_server_relay_copies_the_device_token_and_keeps_the_mode() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    hold_device_token(&runtime);
    let used = use_server(&runtime);
    assert!(used.result.is_ok() && !used.replaced_other);
    let config = set(&runtime);
    assert_eq!(
        config.config.pipeline.relay.as_deref(),
        Some(DESKTOP_RELAY_ID)
    );
    assert_eq!(config.config.pipeline.mode, PipelineMode::Steps);
    assert_eq!(
        host_relay::synced_relays(runtime.host()).unwrap(),
        [DESKTOP_RELAY_ID]
    );
    // 다시 써도 「다른 릴레이를 바꿨다」가 아니다.
    assert!(!use_server(&runtime).replaced_other);
}

#[test]
fn using_the_server_relay_over_another_one_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    connect_fake(&runtime);
    hold_device_token(&runtime);
    assert!(use_server(&runtime).replaced_other);
}

#[test]
fn connect_failures_keep_what_the_screen_has_to_say() {
    let not_applied = link_refusal(RelayLinkError::NotApplied {
        reason: Some(talkloft_runtime::AssemblyError::UnknownLlmProvider(
            "local".to_owned(),
        )),
        keys_removed: vec![("llm", "local".to_owned())],
    })
    .unwrap();
    assert_eq!(
        not_applied,
        LinkFailure::NotApplied {
            reason: Some(NotAppliedReason {
                code: "unknown_llm_provider".to_owned(),
                provider: "local".to_owned(),
            }),
            keys_removed: vec![GatewayUserView {
                part: GatewayPart::Llm,
                provider: "local".to_owned()
            }],
        }
    );
    let stored = link_refusal(RelayLinkError::TokenNotStored {
        source: talkloft_runtime::SecretError::EmptyKey,
        keys_removed: vec![("stt", "remote".to_owned())],
    })
    .unwrap();
    assert!(
        matches!(stored, LinkFailure::TokenNotStored { keys_removed } if keys_removed.len() == 1)
    );
    assert_eq!(
        link_refusal(RelayLinkError::KeyRequired {
            providers: vec!["dg".to_owned()]
        })
        .unwrap(),
        LinkFailure::KeyRequired {
            providers: vec!["dg".to_owned()]
        }
    );
}

#[test]
fn releasing_before_a_sync_disconnect_removes_only_the_shared_relay() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    hold_device_token(&runtime);
    use_server(&runtime);
    let uri = SecretString::from("talkloft-relay:1:AbCdEfGhIjKlMnOpQr:https://office.ts.net");
    host_relay::connect(runtime.host(), "office", &uri).unwrap();
    assert_eq!(
        release_synced_relays(runtime.host()).unwrap().relays,
        [DESKTOP_RELAY_ID]
    );
    assert_eq!(
        set(&runtime)
            .config
            .pipeline
            .relays
            .keys()
            .collect::<Vec<_>>(),
        ["office"]
    );
}

/// 동기화 끊기는 릴레이를 먼저 끊는다. 못 끊으면 동기화를 두고 까닭을 돌려주고, 「그래도 끊기」는 동기화만이라도 끊는다.
#[tokio::test]
async fn a_sync_disconnect_releases_the_relays_first() {
    use std::sync::Mutex;
    for (fails, force, order, disconnected) in [
        (false, false, vec!["release", "disconnect"], true),
        (true, false, vec!["release"], false),
        (true, true, vec!["release", "disconnect"], true),
    ] {
        let log = Mutex::new(Vec::new());
        let view = disconnect_releasing_relays(
            force,
            async {
                log.lock().unwrap().push("release");
                Ok(if fails {
                    Err(RelayBlocked {
                        error: CommandError::Keychain,
                        errors: Vec::new(),
                        released: Vec::new(),
                        keyless_providers: Vec::new(),
                    })
                } else {
                    Ok(SyncReleased::default())
                })
            },
            async {
                log.lock().unwrap().push("disconnect");
                Ok(true)
            },
        )
        .await
        .unwrap();
        assert_eq!(*log.lock().unwrap(), order, "fails={fails} force={force}");
        assert_eq!(
            matches!(view, SyncDisconnectView::Disconnected { revoked: true, .. }),
            disconnected,
            "{view:?}"
        );
    }
}

/// 릴레이를 끊은 뒤 동기화 끊기가 실패하면 끊은 것을 함께 알린다. 끊은 것이 없으면 명령 오류 그대로다.
#[tokio::test]
async fn a_failed_sync_disconnect_says_which_relays_are_already_gone() {
    let home = || vec!["home".to_owned()];
    let failed = || async { Err::<bool, _>(CommandError::Keychain) };
    let expected = SyncDisconnectView::SyncFailed {
        error: CommandError::Keychain,
        relays: home(),
        keyless_providers: Vec::new(),
    };
    let released = |relays| SyncReleased {
        relays,
        ..SyncReleased::default()
    };
    let view =
        disconnect_releasing_relays(false, async { Ok(Ok(released(home()))) }, failed()).await;
    assert_eq!(view, Ok(expected.clone()));
    let partly = async {
        Ok(Err(RelayBlocked {
            error: CommandError::SettingsWrite,
            errors: Vec::new(),
            released: home(),
            keyless_providers: Vec::new(),
        }))
    };
    let view = disconnect_releasing_relays(true, partly, failed()).await;
    assert_eq!(view, Ok(expected));
    let view =
        disconnect_releasing_relays(false, async { Ok(Ok(released(Vec::new()))) }, failed()).await;
    assert_eq!(view, Err(CommandError::Keychain));
    // 끊은 릴레이가 없어도 키를 잃은 제공자가 있으면 알린다.
    let lost = SyncReleased {
        removed_copies: true,
        keyless_providers: vec!["gw".to_owned()],
        ..SyncReleased::default()
    };
    let view = disconnect_releasing_relays(false, async { Ok(Ok(lost)) }, failed()).await;
    assert_eq!(
        view,
        Ok(SyncDisconnectView::SyncFailed {
            error: CommandError::Keychain,
            relays: Vec::new(),
            keyless_providers: vec!["gw".to_owned()],
        })
    );
}

/// 첫 쓰기만 되는 설정.
struct WritesOnce<'a>(&'a Runtime, std::cell::Cell<u32>);

impl RelaySettings for WritesOnce<'_> {
    fn stored_settings(&self) -> std::result::Result<LoadedSettings, SettingsReadError> {
        self.0.host().stored_settings()
    }

    fn write_settings(
        &self,
        edit: Edit,
    ) -> std::result::Result<SettingsWritten, SettingsWriteError> {
        self.1.set(self.1.get() + 1);
        if self.1.get() > 1 {
            return Err(SettingsWriteError::NoDatabase);
        }
        self.0.host().write_settings(edit)
    }

    fn secrets(&self) -> &Secrets {
        self.0.secrets()
    }
}

#[test]
fn a_half_done_release_reports_only_what_it_removed() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    hold_device_token(&runtime);
    for id in ["home", "office"] {
        host_relay::connect_token(runtime.host(), id, SERVER, SecretString::from(DEVICE_TOKEN))
            .unwrap();
        // 게이트웨이는 그때 쓰는 릴레이의 토큰을 키로 쓴다 — 먼저 끊기는 `home` 에 하나 둔다.
        if id == "home" {
            write(&runtime, gateway_llm_change(&set(&runtime)).unwrap());
        }
    }
    assert!(
        !shared_relays(runtime.host())
            .unwrap()
            .keyless_providers
            .is_empty()
    );
    let target = WritesOnce(&runtime, std::cell::Cell::new(0));
    let failure = release_synced_relays(&target).unwrap_err();
    assert_eq!(failure.released, ["home"]);
    assert_eq!(failure.keyless_providers, ["local"]);
}

#[test]
fn the_screen_result_carries_the_replaced_relay_and_the_removed_keys() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    connect_fake(&runtime);
    write(&runtime, gateway_llm_change(&set(&runtime)).unwrap());
    let used = use_server(&runtime);
    let shown = || Ok(screen_view(&set(&runtime), None, true));
    let removed = vec![GatewayUserView {
        part: GatewayPart::Llm,
        provider: "local".to_owned(),
    }];
    match connected_view(used.result, used.replaced_other, shown).unwrap() {
        RelayConnected::Connected {
            replaced_other,
            keys_removed,
            ..
        } => {
            assert!(replaced_other);
            assert_eq!(keys_removed, removed);
        }
        other => panic!("{other:?}"),
    }
    for failure in [
        LinkFailure::NotApplied {
            reason: None,
            keys_removed: removed.clone(),
        },
        LinkFailure::TokenNotStored {
            keys_removed: removed.clone(),
        },
    ] {
        match connected_view(Err(failure), true, shown).unwrap() {
            RelayConnected::NotApplied {
                replaced_other,
                keys_removed,
                ..
            }
            | RelayConnected::TokenNotStored {
                replaced_other,
                keys_removed,
                ..
            } => assert!(replaced_other && keys_removed == removed),
            other => panic!("{other:?}"),
        }
    }
}

/// 연결한 뒤 주소가 바뀌면 화면 세 곳(릴레이 연결 확인, 원격 STT 연결 확인, API 키 상태)이 「키 없음」이 아닌
/// 「다른 서버」를 낸다(D-93 결정 4). 어느 요청도 나가지 않는다.
#[tokio::test]
async fn a_changed_address_is_shown_as_another_server_not_a_missing_key() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let connected = connected(connect_flow(
        runtime.host(),
        &SecretString::from("talkloft-relay:1:DeviceTokenDeviceToken01:http://127.0.0.1:1"),
    ));
    assert!(!connected.reconnected);
    let at = KeyPath::root()
        .key("pipeline")
        .key("relays")
        .key(DESKTOP_RELAY_ID);
    for (path, value) in [
        (at.key("base_url"), json!("http://127.0.0.1:2")),
        (
            KeyPath::parse("stt.providers.gw"),
            json!({ "type": "openai_compatible", "base_url": "http://127.0.0.1:2/v1", "model": "m", "api_key": "keychain:relay-home" }),
        ),
        (KeyPath::parse("stt.remote"), json!("gw")),
    ] {
        write(&runtime, Change::SetKey { path, value });
    }
    let set = set(&runtime);
    assert_eq!(
        check_flow(&set, runtime.secrets()).await,
        RelayCheckView::Failed {
            code: "token_other_server".to_owned()
        }
    );
    let request = stt::check_request(&set, runtime.secrets(), None);
    assert_eq!(
        stt::send_check(request).await,
        stt::RemoteCheck::TokenOtherServer
    );
    let key = crate::settings_screen::api_key_status(&set, runtime.secrets())
        .into_iter()
        .find(|k| k.name == "relay-home")
        .unwrap();
    assert_eq!(key.state, crate::settings_screen::KeyState::OtherServer);
    assert_eq!(key.other_server, ["gw"]);
}

/// 예약 이름은 「키 없음」이 아니라 「쓸 수 없는 이름」이고(D-94), 기록을 읽지 못한 릴레이 토큰은 「토큰을 읽지 못함」이다.
#[tokio::test]
async fn reserved_names_and_unreadable_tokens_are_their_own_states() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    connected(connect_flow(
        runtime.host(),
        &SecretString::from("talkloft-relay:1:DeviceTokenDeviceToken01:http://127.0.0.1:1"),
    ));
    let gw = |key: &str| Change::SetKey {
        path: KeyPath::parse("stt.providers.gw"),
        value: json!({ "type": "openai_compatible", "base_url": "http://127.0.0.1:1/v1", "model": "m", "api_key": key }),
    };
    write(&runtime, gw("keychain:talkloft-sync-device-token"));
    write(
        &runtime,
        Change::SetKey {
            path: KeyPath::parse("stt.remote"),
            value: json!("gw"),
        },
    );
    let config = set(&runtime);
    assert_eq!(
        stt::send_check(stt::check_request(&config, runtime.secrets(), None)).await,
        stt::RemoteCheck::SecretNameReserved
    );
    let states = |config: &ConfigSet| {
        crate::settings_screen::api_key_status(config, runtime.secrets())
            .into_iter()
            .filter(|key| key.name == "relay-home" || key.name.starts_with("talkloft-"))
            .map(|key| key.state)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        states(&config),
        [crate::settings_screen::KeyState::Reserved]
    );

    write(&runtime, gw("keychain:relay-home"));
    runtime
        .secrets()
        .store()
        .set("relay_origin.home", &SecretString::from("{}"))
        .unwrap();
    let config = set(&runtime);
    assert_eq!(
        check_flow(&config, runtime.secrets()).await,
        RelayCheckView::Failed {
            code: "token_unreadable".to_owned()
        }
    );
    assert_eq!(
        stt::send_check(stt::check_request(&config, runtime.secrets(), None)).await,
        stt::RemoteCheck::TokenUnreadable
    );
    assert_eq!(
        states(&config),
        [crate::settings_screen::KeyState::TokenUnreadable]
    );
}

/// 릴레이를 끊었거나 사본을 지웠거나 끊다가 실패했으면 키를 다시 읽는다.
#[test]
fn keys_are_reread_only_when_the_release_may_have_removed_one() {
    let done = |relays: Vec<String>, removed_copies| {
        Ok(SyncReleased {
            relays,
            removed_copies,
            keyless_providers: Vec::new(),
        })
    };
    assert!(!release_changed_keys(&done(Vec::new(), false)));
    assert!(release_changed_keys(&done(vec!["home".to_owned()], false)));
    assert!(release_changed_keys(&done(Vec::new(), true)));
    assert!(release_changed_keys(&Err(RelayBlocked {
        error: CommandError::Keychain,
        errors: Vec::new(),
        released: Vec::new(),
        keyless_providers: Vec::new(),
    })));
}
