//! 앱의 동기화 진입점(`talkloft-host` 의 `SyncDriver`, D-71 작업 C)이 실제 서버와 HTTP 로 맞물리는지: 초대 링크로 첫
//! 기기, 복구본, 연결 코드로 둘째 기기, 첫 동기화 미리보기와 합치기, 받은 값의 변경 기록, 기기 목록·해제, 연결 끊기.
//! 서버는 임시 데이터 폴더로 루프백 임의 포트에 띄우고, 기기는 임시 데이터 폴더와 메모리 키 저장소다(키체인을 쓰지
//! 않는다).

mod support;

use std::ffi::OsString;
use std::sync::Arc;

use secrecy::SecretString;
use support::sync::TestServer;
use talkloft_config::Platform;
use talkloft_config::settings::Change;
use talkloft_host::secrets::{MemorySecretStore, SecretStore};
use talkloft_host::settings::Edit;
use talkloft_host::sync::{FirstSync, SYNC_KEY_SECRET, SyncProblem};
use talkloft_host::{Host, HostOptions, Secrets, SettingsSource};
use talkloft_store::SettingsChangeSource;

struct Device {
    host: Host,
    secrets: Arc<MemorySecretStore>,
    _dir: tempfile::TempDir,
}

fn device(name: &str) -> Device {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    let (host, _) = Host::open(HostOptions {
        data_dir: dir.path().join("data"),
        platform: Platform::MacOs,
        secrets: Secrets::new(secrets.clone(), |_| None::<OsString>),
        device_name: name.to_owned(),
        settings: SettingsSource::Database,
    })
    .unwrap();
    Device {
        host,
        secrets,
        _dir: dir,
    }
}

fn vocabulary(d: &Device) -> Vec<String> {
    d.host
        .stored_settings()
        .unwrap()
        .settings
        .dictionary
        .vocabulary
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_devices_connect_link_sync_and_revoke_over_http() {
    let server = TestServer::start();
    let (a, b) = (device("Mac A"), device("Mac B"));
    let (sa, sb) = (a.host.sync().unwrap(), b.host.sync().unwrap());

    // ① 초대 링크로 첫 기기(새 계정). 키·토큰은 보안 저장소에만, 설정 DB 에는 주소와 ID 만.
    let link = format!("{}/invite/{}", server.url, server.invite());
    let connected = sa.connect_invite(&link).await.unwrap();
    assert_eq!(connected.server_url, server.url);
    assert!(a.secrets.get(SYNC_KEY_SECRET).unwrap().is_some());
    // 같은 초대는 한 번만.
    let again = device("again");
    assert_eq!(
        again
            .host
            .sync()
            .unwrap()
            .connect_invite(&link)
            .await
            .unwrap_err(),
        SyncProblem::InvalidCode
    );

    // ③ 복구본(짧은 암호문구는 거절), ④ 첫 동기화(서버가 비어 합치기).
    assert!(matches!(
        sa.set_recovery(&SecretString::from("짧다".to_owned()))
            .await,
        Err(SyncProblem::Recovery(_))
    ));
    sa.set_recovery(&SecretString::from("열두 글자를 넘는 긴 문구".to_owned()))
        .await
        .unwrap();
    let preview = sa.preview_first().await.unwrap();
    assert_eq!(preview.server_rows, 0);
    let first = sa.first_sync(FirstSync::Merge).await.unwrap();
    assert!(first.accepted > 0, "{first:?}");

    // 둘째 기기: A 의 연결 코드(연결 토큰·동기화 키)로 붙는다.
    let code = sa.link_code().await.unwrap();
    assert!(code.text.starts_with("talkloft-sync:1?"));
    sb.connect_code(&code.text).await.unwrap();
    // 연결 토큰은 한 번만.
    let third = device("third");
    assert_eq!(
        third
            .host
            .sync()
            .unwrap()
            .connect_code(&code.text)
            .await
            .unwrap_err(),
        SyncProblem::InvalidCode
    );
    let preview = sb.preview_first().await.unwrap();
    assert!(preview.server_rows > 0, "{preview:?}");
    sb.first_sync(FirstSync::Merge).await.unwrap();

    // A 가 고친 사전이 B 로 오고, B 의 변경 기록에 출처 `sync` 로 남는다.
    a.host
        .write_settings(Edit::Screen(Change::AddTerm("Zigbee-term".into())))
        .unwrap();
    sa.sync_now().await.unwrap();
    let got = sb.sync_now().await.unwrap();
    assert_eq!(got.applied.get("dictionary"), Some(&1), "{got:?}");
    assert!(vocabulary(&b).contains(&"Zigbee-term".to_owned()));
    let changes = b.host.settings_changes(10).unwrap();
    assert_eq!(changes[0].source, SettingsChangeSource::Sync);

    // 기기 목록과 해제: 해제된 B 는 바로 할 일이 된다(토큰 거절).
    let devices = sa.devices().await.unwrap().devices;
    assert_eq!(devices.len(), 2);
    let b_id = b.host.device_id().to_string();
    assert!(
        devices
            .iter()
            .any(|d| d.device_id == b_id && d.name == "Mac B")
    );
    sa.revoke(&b_id).await.unwrap();
    assert_eq!(sb.sync_now().await.unwrap_err(), SyncProblem::Unauthorized);
    assert!(sb.status().unwrap().needs_attention);

    // 연결 끊기: 서버에서 이 기기를 해제하고 키·상태를 지운다. 로컬 값은 남는다.
    assert!(sa.disconnect().await.unwrap());
    assert!(!sa.connected());
    assert!(a.secrets.get(SYNC_KEY_SECRET).unwrap().is_none());
    assert!(vocabulary(&a).contains(&"Zigbee-term".to_owned()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_restored_from_a_backup_is_noticed_and_rows_are_uploaded_again() {
    let server = TestServer::start();
    let a = device("Mac A");
    let sa = a.host.sync().unwrap();
    sa.connect_invite(&format!("{}/invite/{}", server.url, server.invite()))
        .await
        .unwrap();
    sa.first_sync(FirstSync::Merge).await.unwrap();
    // 받은 순번을 올린다(자기가 올린 행까지 받음).
    sa.sync_now().await.unwrap();
    let account = sa.status().unwrap().connection.unwrap().account_id;
    let before = server.rows(&account).len();

    // 운영자가 서버를 빈 백업으로 되돌린 것과 같다: 그 계정의 봉투와 순번을 지운다.
    server.wipe_rows(&account);
    let outcome = sa.sync_now().await.unwrap();
    assert!(outcome.rewound, "{outcome:?}");
    assert!(!outcome.gave_up);
    assert_eq!(server.rows(&account).len(), before);
}
