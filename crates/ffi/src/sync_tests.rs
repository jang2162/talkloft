//! 동기화 겉면(D-75 작업 E): 부르는 때의 판정([`should_run`]), 연결하지 않았을 때·모양이 틀린 입력의 거절, 그리고 루프백
//! 임의 포트에 띄운 **실제 동기화 서버**(`talkloft-sync-server`, 임시 데이터 폴더)와 ffi 겉면만으로 두 기기를 끝까지
//! 돌리는 시험(초대 → 복구 암호문구 → 첫 동기화 → 바뀐 5초 뒤 → 연결 코드 → 둘째 기기의 미리보기·합치기 → 기기 목록·해제
//! → 복구 초대 → 연결 끊기). 서버는 시험이 끝나면 멈춘다. 키체인·실제 데이터 폴더를 건드리지 않는다.

use std::sync::Arc;
use std::time::Duration;

use crate::sync::{KEYBOARD_INTERVAL, should_run};
use crate::tests::open;
use crate::*;

/// 실제 서버 하나(임시 데이터 폴더, `127.0.0.1:0`). 버리면 멈추고 그 스레드를 기다린다.
struct Server {
    url: String,
    db: Arc<talkloft_sync_server::Db>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
    _dir: tempfile::TempDir,
}

impl Server {
    fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(talkloft_sync_server::Db::open_in(dir.path()).unwrap());
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let (addr_tx, addr_rx) = std::sync::mpsc::channel();
        let served = Arc::clone(&db);
        let thread = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                let listener = talkloft_sync_server::bind("127.0.0.1:0".parse().unwrap())
                    .await
                    .unwrap();
                addr_tx.send(listener.local_addr().unwrap()).unwrap();
                talkloft_sync_server::serve(served, listener, async {
                    let _ = stopped.await;
                })
                .await
                .unwrap();
            });
        });
        let addr = addr_rx.recv().unwrap();
        Self {
            url: format!("http://{addr}"),
            db,
            stop: Some(stop),
            thread: Some(thread),
            _dir: dir,
        }
    }

    fn invite(&self) -> String {
        let code = self
            .db
            .create_invite(
                talkloft_sync_server::now_ms(),
                &talkloft_sync_server::db::NewInvite {
                    account_name: "",
                    note: "",
                    relay_enabled: true,
                    ttl_ms: 3_600_000,
                },
            )
            .unwrap()
            .1;
        format!("{}/invite/{code}", self.url)
    }

    fn recovery_invite(&self, account_id: &str) -> String {
        let code = self
            .db
            .create_recovery_invite(account_id, talkloft_sync_server::now_ms(), 3_600_000, "")
            .unwrap()
            .1;
        format!("{}/recover/{code}", self.url)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn text(value: &str) -> Arc<SensitiveText> {
    SensitiveText::new(value.to_owned())
}

fn sync_error(code: &str) -> TalkloftError {
    TalkloftError::Sync { code: code.into() }
}

const PASSPHRASE: &str = "correct horse battery staple";
const SYNC_SECRETS: [&str; 2] = ["talkloft-sync-device-token", "talkloft-sync-key"];

async fn add_app_profile(device: &crate::tests::Opened, id: &str, package: &str) {
    device.core.add_profile(id.into(), None).await.unwrap();
    device
        .core
        .set_profile_key(
            id.into(),
            "match.android_package".into(),
            SettingValue::TextList {
                values: vec![package.into()],
            },
        )
        .await
        .unwrap();
}

/// 이 패키지에서 앱 매칭으로 고른 프로필(실행 중 구성의 매처, 칩 없음).
fn app_match(device: &crate::tests::Opened, package: &str) -> Option<String> {
    device
        .core
        .choose_profile(Some(package.into()), None)
        .filter(|c| c.source == ProfileChoiceSource::AppMatch)
        .map(|c| c.profile_id)
}

#[test]
fn the_trigger_asks_the_server_only_when_it_should() {
    use SyncTrigger::*;
    let minute = Some(KEYBOARD_INTERVAL);
    let soon = Some(Duration::from_secs(5));
    // (trigger, connected, first_pending, running, pending, since) → 묻는가
    let table = [
        (Periodic, true, false, false, false, None, true),
        (SettingsOpened, true, false, false, false, None, true),
        (Periodic, false, false, false, true, None, false),
        // 연결 흐름 ④(첫 동기화 고르기)를 기다리는 동안은 어떤 때도 묻지 않는다.
        (Periodic, true, true, false, true, None, false),
        (SettingsOpened, true, true, false, true, None, false),
        // 겹쳐 돌지 않는다.
        (Periodic, true, false, true, true, None, false),
        // 바뀐 5초 뒤에는 올릴 것이 있을 때만.
        (Changed, true, false, false, false, None, false),
        (Changed, true, false, false, true, soon, true),
        // IME 가 뜰 때는 마지막으로 물은 지 1분이 지났을 때만.
        (Keyboard, true, false, false, false, None, true),
        (Keyboard, true, false, false, false, soon, false),
        (Keyboard, true, false, false, false, minute, true),
        // 설정 화면(앞에 올 때)도 같은 1분 간격이다(D-75 작업 E 판단 기록).
        (SettingsOpened, true, false, false, false, soon, false),
        (SettingsOpened, true, false, false, false, minute, true),
    ];
    for (trigger, connected, first, running, pending, since, expected) in table {
        assert_eq!(
            should_run(trigger, connected, first, running, pending, since),
            expected,
            "{trigger:?} connected={connected} first={first} running={running} pending={pending} since={since:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_connection_nothing_reaches_a_server_and_calls_say_not_connected() {
    let opened = open().await;
    let core = &opened.core;
    let status = core.sync_status().unwrap();
    assert_eq!(status.connection, None);
    assert!(!status.first_pending && !status.needs_attention);
    // 몫은 연결한 뒤에 정한다(연결 전 상태는 설정 DB 의 동기화 표가 비어 몫을 싣지 않는다).
    assert!(status.scopes.is_empty());
    for trigger in [
        SyncTrigger::Keyboard,
        SyncTrigger::SettingsOpened,
        SyncTrigger::Changed,
        SyncTrigger::Periodic,
    ] {
        assert_eq!(core.sync_on(trigger).await.unwrap(), None);
    }
    assert_eq!(
        core.sync_now().await.unwrap_err(),
        sync_error("not_connected")
    );
    assert_eq!(
        core.sync_set_scope(SyncScope::History, true)
            .await
            .unwrap_err(),
        sync_error("not_connected")
    );
    assert_eq!(
        core.sync_link_code().await.unwrap_err(),
        sync_error("not_connected")
    );
    assert!(!core.sync_leave_flow());
}

#[tokio::test(flavor = "multi_thread")]
async fn malformed_inputs_are_refused_without_echoing_them() {
    let opened = open().await;
    let core = &opened.core;
    let cases = [
        ("https://sync.example.com/not-an-invite", "bad_invite"),
        ("talkloft-sync:garbage-SECRET-7f3a", "bad_link_code"),
        // 공개망 주소의 평문 http 는 받지 않는다(D-71, 설정 검증과 같은 규칙).
        ("http://sync.example.com/invite/abc", "insecure_http"),
    ];
    for (input, code) in cases {
        let error = core.sync_connect(text(input)).await.unwrap_err();
        assert_eq!(error, sync_error(code), "{input}");
        assert!(!format!("{error} {error:?}").contains("SECRET"));
    }
    let error = core
        .sync_connect_recovery(
            text("https://sync.example.com/invite/abc"),
            text(PASSPHRASE),
        )
        .await
        .unwrap_err();
    assert_eq!(error, sync_error("bad_recovery_link"));
    assert!(opened.secrets.names().is_empty());
    assert_eq!(core.sync_status().unwrap().connection, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_android_devices_sync_through_a_real_server_with_only_the_ffi_surface() {
    let server = Server::start();
    let (a, b) = (open().await, open().await);

    // ① 초대 링크로 첫 기기. 키·토큰은 SecretStore 에만, 설정 DB 에는 주소와 ID 만.
    let invite = server.invite();
    let status = a.core.sync_connect(text(&invite)).await.unwrap();
    let connection = status.connection.clone().unwrap();
    assert_eq!(connection.server_url, server.url);
    assert_eq!(connection.device_id, a.core.device_id());
    assert!(status.first_pending);
    for name in SYNC_SECRETS {
        assert!(a.secrets.value(name).is_some(), "{name}");
    }
    // 같은 초대는 한 번만. 이미 붙은 기기는 다시 붙지 않는다.
    assert_eq!(
        a.core.sync_connect(text(&invite)).await.unwrap_err(),
        sync_error("already_connected")
    );
    // 연결 흐름 ④를 기다리는 동안 부르는 때(IME·설정 화면·주기)는 서버에 묻지 않는다.
    assert_eq!(a.core.sync_on(SyncTrigger::Periodic).await.unwrap(), None);
    assert_eq!(a.core.sync_on(SyncTrigger::Keyboard).await.unwrap(), None);

    // ③ 복구 암호문구(짧으면 거절), ④ 첫 동기화(서버가 비어 고를 것이 없다).
    assert_eq!(
        a.core
            .sync_set_recovery(text("too short"))
            .await
            .unwrap_err(),
        sync_error("recovery")
    );
    a.core.sync_set_recovery(text(PASSPHRASE)).await.unwrap();
    assert_eq!(a.core.sync_preview_first().await.unwrap().server_rows, 0);
    let first = a.core.sync_first(FirstSyncMode::Merge).await.unwrap();
    assert!(!first.status.first_pending);
    assert!(first.status.last_synced_at_ms.is_some());
    assert!(first.status.last_error.is_none());

    // 바뀐 5초 뒤: 올릴 것이 있으면 한 번 묻고, 그 뒤 올릴 것이 없으면 묻지 않는다.
    a.core.add_term("Kubernetes".into()).await.unwrap();
    assert!(a.core.sync_status().unwrap().pending > 0);
    let changed = a.core.sync_on(SyncTrigger::Changed).await.unwrap().unwrap();
    assert_eq!(changed.status.pending, 0);
    assert_eq!(a.core.sync_on(SyncTrigger::Changed).await.unwrap(), None);
    // IME 가 뜰 때·설정 화면을 열 때는 마지막으로 물은 지 1분이 안 됐으면 묻지 않는다.
    assert_eq!(a.core.sync_on(SyncTrigger::Keyboard).await.unwrap(), None);
    assert_eq!(
        a.core.sync_on(SyncTrigger::SettingsOpened).await.unwrap(),
        None
    );
    // 겹쳐 돌지 않는다: 같은 때 둘이 오면 하나만 서버에 묻는다.
    let (one, two) = tokio::join!(
        a.core.sync_on(SyncTrigger::Periodic),
        a.core.sync_on(SyncTrigger::Periodic)
    );
    let ran = [one.unwrap(), two.unwrap()]
        .iter()
        .filter(|r| r.is_some())
        .count();
    assert_eq!(ran, 1);

    // 받은 값이 열린 코어의 실행 중 구성(앱 매칭)에 바로 들어가는지 보려고 A 에 대상 앱이 있는 프로필을 둔다.
    add_app_profile(&a, "work", "com.example.work").await;
    a.core.sync_now().await.unwrap();

    // 「새 기기 연결」: 연결 코드는 SensitiveText 로만 온다.
    let link = a.core.sync_link_code().await.unwrap();
    let code = link.link_code.expose();
    assert!(code.starts_with("talkloft-sync:"));
    assert!(link.expires_at_ms > talkloft_sync_server::now_ms());
    assert!(!format!("{link:?}").contains(&code));

    // 둘째 기기: 연결 코드로 붙고, 이 기기에도 값이 있어 미리보기가 두 방식의 수를 보인다. 합치면 A 의 용어가 온다.
    let joined = b
        .core
        .sync_connect(text(&format!("  {code}\n")))
        .await
        .unwrap();
    assert!(joined.first_pending);
    assert_eq!(
        joined.connection.as_ref().map(|c| c.server_url.as_str()),
        Some(server.url.as_str())
    );
    let preview = b.core.sync_preview_first().await.unwrap();
    assert!(preview.server_rows > 0);
    assert!(!preview.merge.is_empty() && !preview.replace.is_empty());
    let merged = b.core.sync_first(FirstSyncMode::Merge).await.unwrap();
    assert!(!merged.status.first_pending);
    assert!(
        b.core
            .dictionary()
            .unwrap()
            .terms
            .contains(&"Kubernetes".to_owned())
    );
    // 받은 프로필이 저장만 되지 않고 실행 중 구성에도 들어갔다(`after_sync` 의 `poll_settings`) — 키보드의 프로필 칩과
    // 받아쓰기 시작이 쓰는 매처가 그 패키지를 고른다.
    assert_eq!(app_match(&b, "com.example.work"), Some("work".to_owned()));
    // 첫 동기화 뒤의 평소 동기화도 같다.
    add_app_profile(&a, "chat", "com.example.chat").await;
    a.core.sync_now().await.unwrap();
    assert_eq!(app_match(&b, "com.example.chat"), None);
    b.core.sync_now().await.unwrap();
    assert_eq!(app_match(&b, "com.example.chat"), Some("chat".to_owned()));
    // 같은 연결 코드는 한 번만.
    let c = open().await;
    assert_eq!(
        c.core.sync_connect(text(&code)).await.unwrap_err(),
        sync_error("invalid_code")
    );

    // 기록 몫은 처음에 꺼져 있고(D-71 작업 D) 켜고 끌 수 있다(설정 DB 만 쓴다). 나머지 몫은 켜져 있다.
    let scopes = b.core.sync_status().unwrap().scopes;
    assert_eq!(scopes.len(), 4);
    for scope in &scopes {
        assert_eq!(
            scope.enabled,
            scope.scope != SyncScope::History,
            "{scope:?}"
        );
    }
    let on = b
        .core
        .sync_set_scope(SyncScope::History, true)
        .await
        .unwrap();
    assert!(
        on.scopes
            .iter()
            .any(|s| s.scope == SyncScope::History && s.enabled)
    );
    b.core
        .sync_set_scope(SyncScope::History, false)
        .await
        .unwrap();

    // 기기 목록·해제. 해제된 기기는 서버에 닿지 못하고 그것이 할 일로 보인다.
    let devices = a.core.sync_devices().await.unwrap();
    assert_eq!(devices.devices.len(), 2);
    assert_eq!(devices.devices.iter().filter(|d| d.this_device).count(), 1);
    a.core.sync_revoke(b.core.device_id()).await.unwrap();
    assert_eq!(
        a.core
            .sync_devices()
            .await
            .unwrap()
            .revoked_since_key_change,
        1
    );
    assert_eq!(
        b.core.sync_now().await.unwrap_err(),
        sync_error("unauthorized")
    );
    let refused = b.core.sync_status().unwrap();
    assert!(refused.needs_attention);
    assert_eq!(
        refused.last_error.map(|e| e.problem),
        Some("unauthorized".to_owned())
    );
    // 연결 끊기: 서버에서는 이미 해제돼 `false`, 이 기기의 키·토큰은 지운다. 로컬 값은 남는다.
    assert_eq!(
        b.core.sync_disconnect(false).await.unwrap(),
        SyncDisconnectView::Disconnected {
            revoked: false,
            keyless_providers: Vec::new()
        }
    );
    assert!(b.secrets.names().is_empty());
    assert_eq!(b.core.sync_status().unwrap().connection, None);
    assert!(
        b.core
            .dictionary()
            .unwrap()
            .terms
            .contains(&"Kubernetes".to_owned())
    );

    // 복구 초대(D-79): 모든 기기를 잃은 셋째 기기가 복구 암호문구로 키를 되찾는다. 틀리면 키 없이 연결된 채로 남는다.
    let account = a
        .core
        .host()
        .sync()
        .unwrap()
        .status()
        .unwrap()
        .connection
        .unwrap()
        .account_id;
    let d = open().await;
    let recover = server.recovery_invite(&account);
    assert_eq!(
        d.core
            .sync_connect_recovery(text(&recover), text("not the right passphrase"))
            .await
            .unwrap_err(),
        sync_error("wrong_passphrase")
    );
    let locked = d.core.sync_status().unwrap();
    assert!(locked.connection.is_some() && locked.needs_key);
    let unlocked = d.core.sync_recover_key(text(PASSPHRASE)).await.unwrap();
    assert!(unlocked.fresh);
    assert!(unlocked.status.first_pending && !unlocked.status.needs_key);
    d.core.sync_first(FirstSyncMode::Replace).await.unwrap();
    assert!(
        d.core
            .dictionary()
            .unwrap()
            .terms
            .contains(&"Kubernetes".to_owned())
    );

    // 첫 기기의 연결 끊기: 서버에서 해제되고 키·토큰이 지워진다.
    assert_eq!(
        a.core.sync_disconnect(false).await.unwrap(),
        SyncDisconnectView::Disconnected {
            revoked: true,
            keyless_providers: Vec::new()
        }
    );
    for name in SYNC_SECRETS {
        assert_eq!(a.secrets.value(name), None, "{name}");
    }
    drop(server);
}

const LOG_CHILD: &str = "sync_tests::sync_secrets_stay_out_of_the_log_child";

// ---- 동기화 서버의 릴레이(D-91 「앱의 연결」) ----

/// 초대 링크로 붙은 기기 하나.
async fn connected(server: &Server) -> crate::tests::Opened {
    let device = open().await;
    device
        .core
        .sync_connect(text(&server.invite()))
        .await
        .unwrap();
    device
}

/// 다른 주소의 게이트웨이 제공자(`relay-home` 토큰을 키로 쓴다).
async fn add_old_gateway(device: &crate::tests::Opened) {
    device
        .core
        .connect_relay(
            "home".into(),
            SensitiveText::new(
                "talkloft-relay:1:AbCdEfGh_ijklmnop-0123456789:https://old.example.com".into(),
            ),
        )
        .await
        .unwrap();
    device
        .core
        .set_setting(
            "llm.providers.gw".into(),
            SettingValue::Map {
                entries: [
                    ("type", "openai_compatible"),
                    ("base_url", "https://old.example.com/v1"),
                    ("model", "m"),
                    ("api_key", "keychain:relay-home"),
                ]
                .into_iter()
                .map(|(key, value)| SettingEntry {
                    key: key.to_owned(),
                    value: SettingValue::Text {
                        value: value.to_owned(),
                    },
                })
                .collect(),
            },
        )
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_a_relay_offers_nothing() {
    let server = Server::start();
    let device = connected(&server).await;
    assert_eq!(device.core.sync_relay_offer().await.unwrap(), None);
    // 연결하지 않았으면 묻지 않고 거절한다.
    let other = open().await;
    assert_eq!(
        other.core.sync_relay_offer().await.unwrap_err(),
        sync_error("not_connected")
    );
    assert!(
        other
            .core
            .sync_shared_relays()
            .await
            .unwrap()
            .relays
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn using_the_sync_relay_copies_the_token_and_disconnecting_sync_removes_it_first() {
    let server = Server::start();
    let device = connected(&server).await;
    let used = device.core.sync_use_relay("home".into()).await.unwrap();
    assert!(used.written.applied && !used.replaced_other);
    assert!(used.keys_removed.is_empty());
    let pipeline = device.core.pipeline_settings().unwrap();
    assert_eq!(pipeline.mode, "steps");
    assert_eq!(pipeline.relay.as_deref(), Some("home"));
    assert_eq!(pipeline.relays[0].base_url, server.url);
    assert_eq!(
        device.secrets.value("relay-home"),
        device.secrets.value("talkloft-sync-device-token")
    );
    assert_eq!(
        device.core.sync_shared_relays().await.unwrap().relays,
        ["home"]
    );
    // 릴레이를 먼저 끊는다 — 동기화를 먼저 끊으면 견줄 토큰이 없어 사본이 남는다.
    assert_eq!(
        device.core.sync_disconnect(false).await.unwrap(),
        SyncDisconnectView::Disconnected {
            revoked: true,
            keyless_providers: Vec::new()
        }
    );
    assert!(device.core.pipeline_settings().unwrap().relays.is_empty());
    assert!(device.secrets.names().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn both_connect_paths_report_the_removed_keys_and_the_replaced_relay() {
    let server = Server::start();
    let device = connected(&server).await;
    add_old_gateway(&device).await;
    let used = device.core.sync_use_relay("home".into()).await.unwrap();
    assert!(used.replaced_other);
    assert_eq!(used.keys_removed, ["llm.providers.gw"]);

    let other = open().await;
    add_old_gateway(&other).await;
    let linked = other
        .core
        .connect_relay(
            "home".into(),
            SensitiveText::new(
                "talkloft-relay:1:AbCdEfGh_ijklmnop-9876543210:https://new.example.com".into(),
            ),
        )
        .await
        .unwrap();
    assert_eq!(linked.keys_removed, ["llm.providers.gw"]);
    assert!(!linked.replaced_other);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_token_that_cannot_be_stored_is_told_apart_and_sync_stays() {
    let server = Server::start();
    let device = connected(&server).await;
    add_old_gateway(&device).await;
    device.secrets.refuse_writes("relay-home");
    assert_eq!(
        device.core.sync_use_relay("home".into()).await.unwrap_err(),
        TalkloftError::RelayUnfinished {
            code: "relay_token_not_stored".into(),
            reason: None,
            provider: None,
            keys_removed: vec!["llm.providers.gw".into()],
            replaced_other: true,
        }
    );
    assert!(device.core.sync_status().unwrap().connection.is_some());
    // 같은 주소에 토큰만 없으면 앞 연결이 두지 못한 것이다 — 옛 릴레이 해제를 부탁하지 않는다.
    device.secrets.allow_writes();
    let again = device.core.sync_use_relay("home".into()).await.unwrap();
    assert!(!again.replaced_other);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sync_disconnect_that_fails_after_the_relays_says_which_are_gone() {
    let server = Server::start();
    let device = connected(&server).await;
    device.core.sync_use_relay("home".into()).await.unwrap();
    device.secrets.break_name("talkloft-sync-key");
    let view = device.core.sync_disconnect(false).await.unwrap();
    assert!(
        matches!(&view, SyncDisconnectView::SyncFailed { relays, .. } if relays == &["home"]),
        "{view:?}"
    );
    assert!(device.core.pipeline_settings().unwrap().relays.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_relay_token_blocks_disconnecting_sync_until_forced() {
    let server = Server::start();
    let device = connected(&server).await;
    device.core.sync_use_relay("home".into()).await.unwrap();
    device.secrets.break_name("relay-home");
    assert_eq!(
        device.core.sync_disconnect(false).await.unwrap(),
        SyncDisconnectView::RelayBlocked {
            cause: SyncRelayBlock::Secret,
            keyless_providers: Vec::new()
        }
    );
    assert!(device.core.sync_status().unwrap().connection.is_some());
    assert_eq!(
        device.core.sync_disconnect(true).await.unwrap(),
        SyncDisconnectView::Disconnected {
            revoked: true,
            keyless_providers: Vec::new()
        }
    );
    assert_eq!(device.core.sync_status().unwrap().connection, None);
    // 릴레이 토큰은 이 기기에 남는다.
    assert!(device.secrets.value("relay-home").is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_relay_is_in_use_only_while_its_token_goes_there_and_disconnecting_names_who_loses_it()
{
    let server = Server::start();
    let device = connected(&server).await;
    assert!(!device.core.sync_relay_in_use().await.unwrap());
    device.core.sync_use_relay("home".into()).await.unwrap();
    assert!(device.core.sync_relay_in_use().await.unwrap());
    // 릴레이 주소만 바뀌면 토큰을 보내지 않으므로 「쓰는 중」이 아니고, 다시 쓰면 돌아온다.
    device
        .core
        .set_setting(
            "pipeline.relays.home.base_url".into(),
            SettingValue::Text {
                value: "https://old.example.com".into(),
            },
        )
        .await
        .unwrap();
    assert!(!device.core.sync_relay_in_use().await.unwrap());
    device.core.sync_use_relay("home".into()).await.unwrap();
    assert!(device.core.sync_relay_in_use().await.unwrap());

    device
        .core
        .set_setting(
            "llm.providers.gw".into(),
            SettingValue::Map {
                entries: [
                    ("type", "openai_compatible"),
                    ("base_url", server.url.as_str()),
                    ("model", "m"),
                    ("api_key", "keychain:relay-home"),
                ]
                .into_iter()
                .map(|(key, value)| SettingEntry {
                    key: key.to_owned(),
                    value: SettingValue::Text {
                        value: value.to_owned(),
                    },
                })
                .collect(),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        device
            .core
            .sync_shared_relays()
            .await
            .unwrap()
            .keyless_providers,
        ["gw"]
    );
    assert_eq!(
        device.core.sync_disconnect(false).await.unwrap(),
        SyncDisconnectView::Disconnected {
            revoked: true,
            keyless_providers: vec!["gw".into()]
        }
    );
}

/// 동기화 비밀(초대 코드, 복구 초대 코드, 연결 코드와 그 안의 연결 토큰·동기화 키, 보안 저장소의 동기화 키·기기 토큰,
/// 맞는·틀린 복구 암호문구)이 `TRACE` 까지의 어느 로그 줄에도 없다. 로그는 이 시험 바이너리를 자식 프로세스로 다시 띄워
/// 전역 구독자(`install_log_sink`, Android 와 같은 길)로 본다 — 범위 구독자는 줄을 잃어 「없다」가 거짓으로 통과할 수 있다
/// (workspace.md 「시험」, `talkloft_core::test_support`). 캡처가 실제로 돌았는지 「줄이 있다」 단언을 먼저 둔다.
#[test]
fn sync_secrets_stay_out_of_the_log() {
    talkloft_core::test_support::run_log_child(LOG_CHILD);
}

#[test]
#[ignore = "자식 프로세스 전용: sync_secrets_stay_out_of_the_log 가 띄운다"]
fn sync_secrets_stay_out_of_the_log_child() {
    if std::env::var_os(talkloft_core::test_support::LOG_CHILD_ENV).is_none() {
        return;
    }
    let lines = Arc::new(std::sync::Mutex::new(Vec::new()));
    crate::install_log_sink(
        Box::new(crate::tests::Captured(Arc::clone(&lines))),
        LogLevel::Trace,
    )
    .unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mut secrets: Vec<(&str, String)> = Vec::new();
    rt.block_on(async {
        let server = Server::start();
        let (a, b, d) = (open().await, open().await, open().await);
        let invite = server.invite();
        secrets.push(("invite code", invite.rsplit('/').next().unwrap().to_owned()));
        a.core.sync_connect(text(&invite)).await.unwrap();
        a.core.sync_set_recovery(text(PASSPHRASE)).await.unwrap();
        a.core.sync_first(FirstSyncMode::Merge).await.unwrap();
        a.core.add_term("Kubernetes".into()).await.unwrap();
        a.core.sync_on(SyncTrigger::Changed).await.unwrap();

        let code = a.core.sync_link_code().await.unwrap().link_code.expose();
        let query = |name: &str| {
            code.split(['?', '&'])
                .find_map(|pair| pair.strip_prefix(&format!("{name}=")))
                .unwrap()
                .to_owned()
        };
        secrets.push(("link token", query("token")));
        secrets.push((
            "link key",
            query("key").split_once('.').unwrap().1.to_owned(),
        ));
        secrets.push(("link code", code.clone()));
        // 틀린 연결 입력의 거절도 그 글자를 남기지 않는다.
        let bad = format!("{code}&broken");
        b.core
            .sync_connect(text(&bad[..bad.len() / 2]))
            .await
            .unwrap_err();
        b.core.sync_connect(text(&code)).await.unwrap();
        b.core.sync_first(FirstSyncMode::Merge).await.unwrap();

        let stored = |name: &str| a.secrets.value(name).unwrap();
        secrets.push((
            "sync key",
            stored("talkloft-sync-key")
                .split_once('.')
                .unwrap()
                .1
                .to_owned(),
        ));
        secrets.push(("device token A", stored("talkloft-sync-device-token")));
        secrets.push((
            "device token B",
            b.secrets.value("talkloft-sync-device-token").unwrap(),
        ));

        let account = a
            .core
            .host()
            .sync()
            .unwrap()
            .status()
            .unwrap()
            .connection
            .unwrap()
            .account_id;
        let recover = server.recovery_invite(&account);
        secrets.push((
            "recovery invite code",
            recover.rsplit('/').next().unwrap().to_owned(),
        ));
        const WRONG: &str = "wrong-passphrase-CANARY-7731";
        d.core
            .sync_connect_recovery(text(&recover), text(WRONG))
            .await
            .unwrap_err();
        d.core.sync_recover_key(text(PASSPHRASE)).await.unwrap();
        // 동기화 서버의 릴레이: 쓰기의 성공과 토큰 저장 실패, 제안의 성공·401·5xx 도 토큰을 남기지 않는다.
        a.core.sync_use_relay("home".into()).await.unwrap();
        a.secrets.refuse_writes("relay-home");
        a.core.sync_use_relay("home".into()).await.unwrap_err();
        a.secrets.allow_writes();
        let account = account_id(&b);
        for (status, offered) in [(200, true), (401, false), (503, false)] {
            let relay = info_server(status).await;
            point_sync_at(&b, &relay.uri(), &account);
            let offer = b.core.sync_relay_offer().await;
            assert_eq!(matches!(offer, Ok(Some(_))), offered, "{offer:?}");
        }
        secrets.push(("wrong passphrase", WRONG.to_owned()));
        secrets.push(("passphrase", PASSPHRASE.to_owned()));
        a.core.sync_disconnect(false).await.unwrap();
        drop(server);
    });
    let lines = lines.lock().unwrap();
    // 캡처가 실제로 돌았다: 동기화·연결·실패 줄이 있다.
    for expected in ["sync finished", "sync connected", "sync call failed"] {
        assert!(
            lines.iter().any(|(_, _, m)| m.starts_with(expected)),
            "{expected}: {} lines",
            lines.len()
        );
    }
    assert!(secrets.len() >= 8);
    for (what, secret) in &secrets {
        assert!(secret.len() >= 8, "{what} is too short to search for");
        for (_, target, message) in lines.iter() {
            assert!(
                !message.contains(secret.as_str()),
                "{what} in a {target} line"
            );
        }
    }
}

/// 끊기를 부른 쪽이 사라져도(화면 회전으로 코루틴 취소) 릴레이만 끊기고 동기화가 남지 않는다.
#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_disconnect_still_finishes_both_steps() {
    let server = Server::start();
    let device = connected(&server).await;
    device.core.sync_use_relay("home".into()).await.unwrap();
    // 한 번만 폴링하고 버린다.
    let dropped = tokio::time::timeout(Duration::ZERO, device.core.sync_disconnect(false)).await;
    assert!(dropped.is_err());
    tokio::time::timeout(Duration::from_secs(20), async {
        while device.core.sync_status().unwrap().connection.is_some() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("sync disconnect goes on after the caller is gone");
    assert!(device.core.pipeline_settings().unwrap().relays.is_empty());
}

fn account_id(device: &crate::tests::Opened) -> String {
    let status = device.core.host().sync().unwrap().status().unwrap();
    status.connection.unwrap().account_id
}

/// 붙은 기기의 동기화 서버 주소를 바꾼다(시험 서버에는 릴레이가 없다). 토큰은 그대로다.
fn point_sync_at(device: &crate::tests::Opened, url: &str, account: &str) {
    let path = std::path::Path::new(&device.data_dir).join("settings.db");
    let id = device.core.host().device_id();
    let now = talkloft_store::UnixMillis::now();
    talkloft_store::SettingsStore::open_existing(path)
        .unwrap()
        .write_at(id, now, |w| w.set_sync_connection(url, account, id, now))
        .unwrap();
}

/// `/v1/info` 만 있는 릴레이 흉내.
async fn info_server(status: u16) -> wiremock::MockServer {
    let server = wiremock::MockServer::start().await;
    let body = serde_json::json!({
        "protocol": 1, "relay_version": "0.1.1", "bundle_schema": 1,
        "upstreams": [{ "id": "stt", "role": "stt", "destination": { "kind": "own_server" },
            "host": "127.0.0.1:1", "retention": "not_stored", "status": "up" }]
    });
    wiremock::Mock::given(wiremock::matchers::path("/v1/info"))
        .respond_with(wiremock::ResponseTemplate::new(status).set_body_json(body))
        .mount(&server)
        .await;
    server
}

#[tokio::test(flavor = "multi_thread")]
async fn the_offer_comes_from_the_server_and_its_refusals_are_told_apart() {
    let server = Server::start();
    let device = connected(&server).await;
    let account = account_id(&device);
    let relay = info_server(200).await;
    point_sync_at(&device, &relay.uri(), &account);
    let offer = device.core.sync_relay_offer().await.unwrap().unwrap();
    assert!(offer.preselected && !offer.already_used);
    assert_eq!(offer.disclosure.relay, "home");

    let relay = info_server(401).await;
    point_sync_at(&device, &relay.uri(), &account);
    assert_eq!(device.core.sync_relay_offer().await.unwrap(), None);

    let relay = info_server(503).await;
    point_sync_at(&device, &relay.uri(), &account);
    assert_eq!(
        device.core.sync_relay_offer().await.unwrap_err(),
        TalkloftError::Network {
            kind: "status".into()
        }
    );
}

/// 되돌리기 등으로 릴레이 칸만 사라진 사본도 지우고, 그것을 키로 쓰던 제공자를 알린다(D-93 결정 5).
#[tokio::test(flavor = "multi_thread")]
async fn disconnecting_sync_names_the_providers_that_lost_a_leftover_copy() {
    let server = Server::start();
    let device = connected(&server).await;
    device.core.sync_use_relay("home".into()).await.unwrap();
    let entry = |key: &str, value: &str| crate::views::SettingEntry {
        key: key.into(),
        value: crate::views::SettingValue::Text {
            value: value.into(),
        },
    };
    device
        .core
        .set_setting(
            "llm.providers.gw".into(),
            crate::views::SettingValue::Map {
                entries: vec![
                    entry("type", "openai_compatible"),
                    entry("base_url", &server.url),
                    entry("model", "m"),
                    entry("api_key", "keychain:relay-home"),
                ],
            },
        )
        .await
        .unwrap();
    device
        .core
        .set_setting(
            "llm.chain".into(),
            crate::views::SettingValue::TextList {
                values: vec!["gw".into()],
            },
        )
        .await
        .unwrap();
    device
        .core
        .remove_setting("pipeline.relay".into())
        .await
        .unwrap();
    device
        .core
        .remove_setting("pipeline.relays.home".into())
        .await
        .unwrap();

    assert_eq!(
        device.core.sync_disconnect(false).await.unwrap(),
        SyncDisconnectView::Disconnected {
            revoked: true,
            keyless_providers: vec!["gw".into()]
        }
    );
    assert!(device.secrets.value("relay-home").is_none());
    // 설정은 쓰지 않고 토큰만 지웠으므로, 구성을 다시 만들어야 그 제공자가 키 없음이 된다.
    let host = device.core.host();
    let problems = host.assembly();
    assert!(problems.key_problems().iter().any(|p| p.provider == "gw"));
}
