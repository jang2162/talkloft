//! 동기화 구동 시험: 기기마다 임시 데이터 폴더의 실제 host(설정 DB 포함)와 가짜 키 저장소, 서버는 D-71 작업 A 의
//! 메모리 서버다. 네트워크·키체인을 쓰지 않는다.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use talkloft_config::settings::{Change, Entry};
use talkloft_config::{KeyPath, Platform};
use talkloft_sync::proto::{PullRequest, PullResponse, PushRequest, PushResponse};
use talkloft_sync::{MemoryServer, OsRandom};

use super::*;
use crate::secrets::{MemorySecretStore, SecretStore};
use crate::settings::Edit;
use crate::{Host, HostOptions, Secrets, SettingsSource};
use talkloft_core::test_support::{capture_logs, run_log_child};

const ACCOUNT: &str = "01JACCOUNT0000000000000000";

struct Device {
    host: Host,
    secrets: Arc<MemorySecretStore>,
    _dir: tempfile::TempDir,
}

fn device(name: &str) -> Device {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    let (host, _) = Host::open(options(dir.path(), name, Arc::clone(&secrets))).unwrap();
    Device {
        host,
        secrets,
        _dir: dir,
    }
}

fn options(root: &Path, name: &str, store: Arc<MemorySecretStore>) -> HostOptions {
    HostOptions {
        data_dir: root.join("data"),
        platform: Platform::MacOs,
        secrets: Secrets::new(store, |_| None::<OsString>),
        device_name: name.to_owned(),
        settings: SettingsSource::Database,
    }
}

/// 초대·연결 코드로 붙은 것과 같은 상태로 만든다: 설정 DB 의 연결과 보안 저장소의 키·토큰.
fn connect(d: &Device, key: &SyncKey) {
    let mut store = d.host.sync().unwrap().sync_store().unwrap();
    talkloft_sync::connect(
        &mut store,
        "memory://",
        ACCOUNT,
        d.host.device_id(),
        UnixMillis::now(),
    )
    .unwrap();
    d.host
        .sync()
        .unwrap()
        .save_sync_secrets(key, "device-token")
        .unwrap();
}

async fn sync(d: &Device, server: &MemoryServer) -> SyncOutcome {
    d.host
        .sync()
        .unwrap()
        .sync_now_with(&mut server.transport())
        .await
        .unwrap()
}

fn set_key(path: &str, value: Value) -> Change {
    Change::SetKey {
        path: KeyPath::parse(path),
        value,
    }
}

fn messenger_profile() -> Change {
    let Value::Object(body) = json!({ "stt": { "mode": "remote_only", "remote": "dg" } }) else {
        unreachable!()
    };
    Change::AddProfile(Entry {
        key: "chat-remote".into(),
        body,
    })
}

fn dg_provider() -> Change {
    set_key(
        "stt.providers.dg",
        json!({ "type": "deepgram", "api_key": "keychain:dg" }),
    )
}

fn profile_ids(d: &Device) -> Vec<String> {
    d.host
        .stored_settings()
        .unwrap()
        .settings
        .profiles
        .items
        .iter()
        .map(|e| e.key.clone())
        .collect()
}

fn two_devices() -> (MemoryServer, Device, Device) {
    let server = MemoryServer::new();
    let key = SyncKey::generate(&mut OsRandom).unwrap();
    let (a, b) = (device("A"), device("B"));
    connect(&a, &key);
    connect(&b, &key);
    (server, a, b)
}

#[tokio::test]
async fn a_received_profile_pointing_at_a_provider_missing_here_is_held_until_it_is_added() {
    let (server, a, b) = two_devices();
    sync(&b, &server).await;
    a.host
        .write_settings(Edit::Screen(Change::Batch(vec![
            dg_provider(),
            messenger_profile(),
        ])))
        .unwrap();
    let sent = sync(&a, &server).await;
    assert!(sent.accepted > 0, "{sent:?}");

    // B 에는 `dg` 제공자가 없다(제공자 정의는 동기화하지 않는다). 프로필 몫이 통째로 보류된다.
    let held = sync(&b, &server).await;
    let Some(HoldReason::Rejected { message, .. }) = held.held.get("profiles") else {
        panic!("profiles not held: {held:?}");
    };
    assert!(message.contains("stt.remote"), "{message}");
    assert!(!message.contains("keychain:dg"), "{message}");
    assert!(!profile_ids(&b).contains(&"chat-remote".to_owned()));
    assert!(b.host.settings_changes(10).unwrap().is_empty());
    let status = b.host.sync().unwrap().status().unwrap();
    let profiles = status
        .scopes
        .iter()
        .find(|s| s.scope == "profiles")
        .unwrap();
    assert!(matches!(profiles.held, Some(HoldReason::Rejected { .. })));
    // 다른 몫은 그대로 돈다.
    assert!(status.scopes.iter().filter(|s| s.held.is_some()).count() == 1);

    // 사람이 이 기기에 제공자를 더하면 다음 동기화가 다시 얹는다.
    b.host.write_settings(Edit::Screen(dg_provider())).unwrap();
    let applied = sync(&b, &server).await;
    assert!(applied.held.is_empty(), "{applied:?}");
    assert!(applied.changed_settings());
    assert!(profile_ids(&b).contains(&"chat-remote".to_owned()));
    let status = b.host.sync().unwrap().status().unwrap();
    assert!(status.scopes.iter().all(|s| s.held.is_none()), "{status:?}");

    // 받은 값의 커밋은 다른 연결의 것이라 감시가 알아보고 실행 중 설정을 바꾼다.
    let reloaded = b.host.poll_settings().expect("sync commit is seen");
    assert!(reloaded.applied, "{:?}", reloaded.diagnostics);
    assert!(
        b.host
            .assembly()
            .config()
            .profiles
            .get("chat-remote")
            .is_some()
    );
}

#[tokio::test]
async fn a_received_value_is_recorded_with_its_previous_value_and_can_be_undone() {
    let (server, a, b) = two_devices();
    b.host
        .write_settings(Edit::Screen(Change::AddTerm("Tauri".into())))
        .unwrap();
    sync(&b, &server).await;
    sync(&a, &server).await;
    a.host
        .write_settings(Edit::Screen(Change::AddTerm("Zigbee-term".into())))
        .unwrap();
    sync(&a, &server).await;
    let got = sync(&b, &server).await;
    assert_eq!(got.applied.get("dictionary"), Some(&1));

    let changes = b.host.settings_changes(10).unwrap();
    assert_eq!(changes.len(), 1, "one line per pull that changed values");
    let record = &changes[0];
    assert_eq!(record.source, SettingsChangeSource::Sync);
    assert_eq!(record.kinds, ["dictionary"]);
    let before: Value = serde_json::from_str(record.before.expose()).unwrap();
    let words = before["dictionary"]["vocabulary"].as_array().unwrap();
    assert!(words.contains(&json!("Tauri")), "{words:?}");
    assert!(!words.contains(&json!("Zigbee-term")), "{words:?}");

    // 되돌리기는 하나의 새 변경이다(이 기기의 쓰기라 다음 동기화가 퍼뜨린다).
    b.host.write_settings(Edit::Undo(record.id)).unwrap();
    let has = |d: &Device, term: &str| {
        d.host
            .stored_settings()
            .unwrap()
            .settings
            .dictionary
            .vocabulary
            .iter()
            .any(|t| t == term)
    };
    assert!(!has(&b, "Zigbee-term"));
    sync(&b, &server).await;
    sync(&a, &server).await;
    assert!(!has(&a, "Zigbee-term") && has(&a, "Tauri"));

    // 값이 바뀌지 않은 풀은 기록을 남기지 않는다.
    let before = b.host.settings_changes(50).unwrap().len();
    sync(&b, &server).await;
    assert_eq!(b.host.settings_changes(50).unwrap().len(), before);
}

#[tokio::test]
async fn two_fresh_devices_with_the_same_first_values_record_no_change() {
    // 두 기기 모두 같은 처음 값(기본 프로필·사전)을 따로 만들었다. 판은 달라도 값이 같아 변경 기록을 남기지 않는다.
    let (server, a, b) = two_devices();
    sync(&a, &server).await;
    let got = sync(&b, &server).await;
    assert!(got.held.is_empty(), "{got:?}");
    sync(&a, &server).await;
    assert!(a.host.settings_changes(10).unwrap().is_empty());
    assert!(b.host.settings_changes(10).unwrap().is_empty());
}

#[tokio::test]
async fn a_received_profile_with_a_key_this_app_does_not_know_is_held() {
    let (server, a, b) = two_devices();
    sync(&b, &server).await;
    // 더 새 판 앱이 더한 키를 흉내 낸다(이 판이 모르는 키). 그 판에서는 맞는 값이다.
    let mut store = a.host.sync().unwrap().sync_store().unwrap();
    store
        .write(a.host.device_id(), |w| {
            w.put_profile("future", "V", r#"{"stt":{"next_gen_route":"x"}}"#)
        })
        .unwrap();
    sync(&a, &server).await;

    let held = sync(&b, &server).await;
    let Some(HoldReason::Rejected { message, .. }) = held.held.get("profiles") else {
        panic!("profiles not held: {held:?}");
    };
    assert!(message.contains("새 버전 앱"), "{message}");
    assert!(!profile_ids(&b).contains(&"future".to_owned()));
}

fn language_of(d: &Device) -> talkloft_config::settings::Document {
    d.host
        .stored_settings()
        .unwrap()
        .settings
        .dictionary
        .language
}

/// 받아쓰기 언어 고르기(`language` 문서 행)는 사전 몫으로 오간다(D-76 「동기화」). 받은 기기의 실행 중 설정도 그 고르기를
/// 쓴다.
#[tokio::test]
async fn the_language_row_travels_with_the_dictionary_scope() {
    let (server, a, b) = two_devices();
    sync(&b, &server).await;
    let Value::Object(language) = json!({ "mixed": [], "hide": { "vocabulary": ["talkloft"] } })
    else {
        unreachable!()
    };
    a.host
        .write_settings(Edit::Import(Change::MergeItems {
            profiles: None,
            dictionary: Some(talkloft_config::settings::DictionaryValue {
                language: language.clone(),
                ..Default::default()
            }),
        }))
        .unwrap();
    let sent = sync(&a, &server).await;
    assert!(sent.accepted > 0, "{sent:?}");

    let received = sync(&b, &server).await;
    assert!(received.held.is_empty(), "{received:?}");
    assert!(received.changed_settings());
    assert_eq!(language_of(&b), language);
    let reloaded = b.host.poll_settings().expect("sync commit is seen");
    assert!(reloaded.applied, "{:?}", reloaded.diagnostics);
    let stt = b.host.assembly().stt_settings(None);
    assert_eq!(stt.vocabulary.expose(), &Vec::<String>::new());
    // 변경 기록에는 사전 몫으로 남는다.
    let changes = b.host.settings_changes(10).unwrap();
    assert_eq!(changes[0].kinds, ["dictionary"]);
}

/// 1단계부터 쓰던 기기의 2판 설정 DB 를 만든다(아직 3판으로 열지 않는다, `crate::tests::phase1_database`).
fn phase1_dir(name: &str, edited: Option<&str>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    crate::tests::phase1_database(
        || options(dir.path(), name, Arc::new(MemorySecretStore::new())),
        edited,
    );
    dir
}

/// 그 데이터 폴더를 앱처럼 연다(2판이면 이 열기가 3판으로 올린다).
fn open_device(name: &str, dir: tempfile::TempDir) -> Device {
    let secrets = Arc::new(MemorySecretStore::new());
    let (host, _) = Host::open(options(dir.path(), name, Arc::clone(&secrets))).unwrap();
    Device {
        host,
        secrets,
        _dir: dir,
    }
}

fn talkloft_hidden() -> talkloft_config::settings::Document {
    let Value::Object(language) =
        json!({ "hide": { "vocabulary": ["talkloft"], "replacements": ["톡 로프트"] } })
    else {
        unreachable!()
    };
    language
}

/// 판 올림의 hide 는 사전 몫으로 오가 다른 기기에서도 사람이 지운 1단계 항목을 끈다. 한 기기만 지웠어도 그 톰스톤과
/// hide 가 함께 이겨, 두 기기 모두 1단계처럼 그 항목 없이 받아쓴다(D-76 「기존 사용자」).
#[tokio::test]
async fn a_phase1_item_removed_on_one_device_stays_off_on_both_after_upgrading_and_syncing() {
    // B 의 행이 먼저 생겨, 나중에 지운 A 의 톰스톤이 이긴다(실제로는 2판 동안의 동기화가 같은 결과를 낸다).
    let b_dir = phase1_dir("B", None);
    let a_dir = phase1_dir("A", Some(crate::tests::PHASE1_WITHOUT_TALKLOFT));
    let (a, b) = (open_device("A", a_dir), open_device("B", b_dir));
    assert_eq!(language_of(&a), talkloft_hidden());
    assert!(language_of(&b).is_empty(), "B kept every phase 1 item");

    let server = MemoryServer::new();
    let key = SyncKey::generate(&mut OsRandom).unwrap();
    connect(&a, &key);
    connect(&b, &key);
    sync(&a, &server).await;
    let received = sync(&b, &server).await;
    assert!(received.held.is_empty(), "{received:?}");
    sync(&a, &server).await;

    for d in [&a, &b] {
        assert_eq!(language_of(d), talkloft_hidden());
        d.host.poll_settings();
        let stt = d.host.assembly().stt_settings(None);
        assert_eq!(
            stt.vocabulary.expose(),
            &["React", "useEffect", "Kubernetes"]
                .map(String::from)
                .to_vec()
        );
        let input = talkloft_core::Sensitive::new("톡 로프트를".to_owned());
        assert_eq!(
            d.host.assembly().replacer(None).apply(&input).text.expose(),
            "톡 로프트를"
        );
    }
}

/// 판 올림의 hide 는 그 DB 의 처음 값 시각으로 적혀, 먼저 올린 기기에서 사람이 고른 언어 값을 덮지 않는다. 늦게 올린 기기가
/// 지금 시각으로 썼다면 그 기기의 판 올림 값이 사람의 값을 이겼을 것이다.
#[tokio::test]
async fn a_language_choice_made_after_upgrading_beats_another_devices_upgrade_hide() {
    let b_dir = phase1_dir("B", Some(crate::tests::PHASE1_WITHOUT_TALKLOFT));
    let a_dir = phase1_dir("A", Some(crate::tests::PHASE1_WITHOUT_TALKLOFT));
    let a = open_device("A", a_dir);
    let Value::Object(mixed) = json!({ "mixed": [] }) else {
        unreachable!()
    };
    a.host
        .write_settings(Edit::Import(Change::MergeItems {
            profiles: None,
            dictionary: Some(talkloft_config::settings::DictionaryValue {
                language: mixed,
                ..Default::default()
            }),
        }))
        .unwrap();
    let mut chosen = talkloft_hidden();
    chosen.insert("mixed".into(), json!([]));
    assert_eq!(language_of(&a), chosen, "the merge keeps the upgrade hide");
    // B 는 사람이 A 에서 고른 뒤에 앱을 올린다.
    let b = open_device("B", b_dir);
    assert_eq!(language_of(&b), talkloft_hidden());

    let server = MemoryServer::new();
    let key = SyncKey::generate(&mut OsRandom).unwrap();
    connect(&a, &key);
    connect(&b, &key);
    sync(&b, &server).await;
    sync(&a, &server).await;
    sync(&b, &server).await;
    assert_eq!(language_of(&a), chosen);
    assert_eq!(language_of(&b), chosen);
}

/// language-packs.md 「확인할 것(작업 C)」의 재현: 새 3판 기기가 다른 기기의 판 올림 `hide` 를 받기 전에 언어를 고르면,
/// 그 기기의 `language` 행(`hide` 없음)이 나중 시각이라 행째 이겨 다른 기기에서 지운 1단계 항목이 되살아난다. 막지
/// 않고 보이게 하는 동작(D-76 C, 「팩에서」 묶음의 「쓰는 중」)이라 그 대가를 시험으로 고정한다. 바뀌면 문서를 고친다.
#[tokio::test]
async fn a_language_choice_made_before_receiving_the_upgrade_hide_wins_and_revives_the_item() {
    let a = open_device(
        "A",
        phase1_dir("A", Some(crate::tests::PHASE1_WITHOUT_TALKLOFT)),
    );
    assert_eq!(language_of(&a), talkloft_hidden());
    let b = device("B");
    b.host
        .write_settings(Edit::Screen(Change::SetLanguageKey {
            path: KeyPath::root().key("mixed"),
            value: json!([]),
        }))
        .unwrap();

    let server = MemoryServer::new();
    let key = SyncKey::generate(&mut OsRandom).unwrap();
    connect(&a, &key);
    connect(&b, &key);
    sync(&a, &server).await;
    sync(&b, &server).await;
    sync(&a, &server).await;
    let chosen = {
        let Value::Object(m) = json!({ "mixed": [] }) else {
            unreachable!()
        };
        m
    };
    assert_eq!(language_of(&a), chosen, "B's later row wins on A");
    assert_eq!(language_of(&b), chosen);
    a.host.poll_settings();
    let stt = a.host.assembly().stt_settings(None);
    assert!(
        stt.vocabulary.expose().contains(&"talkloft".to_owned()),
        "the item removed on A is used again: {:?}",
        stt.vocabulary.expose()
    );
}

/// 이 기기에 없는 언어 팩을 고른 받은 값은 사전 몫째 보류한다(D-76 「동기화」, D-71 「합친 결과가 이 기기에서 틀릴 때」).
#[tokio::test]
async fn a_received_language_pack_missing_here_holds_the_dictionary_scope() {
    let (server, a, b) = two_devices();
    sync(&b, &server).await;
    // 다른 기기가 가져온 팩(`ja`)을 고른 것을 흉내 낸다. 그 기기에서는 맞는 값이다.
    let mut store = a.host.sync().unwrap().sync_store().unwrap();
    store
        .write(a.host.device_id(), |w| {
            w.put_document("language", r#"{"primary":"ja","mixed":[]}"#)
        })
        .unwrap();
    sync(&a, &server).await;

    let held = sync(&b, &server).await;
    let Some(HoldReason::Rejected {
        message,
        missing_language_packs,
    }) = held.held.get("dictionary")
    else {
        panic!("dictionary not held: {held:?}");
    };
    // 없는 팩은 사유 코드로 따로 온다(「동기화」 화면이 「이 기기에 없는 언어 팩」 문구로 보인다). 다른 문제가 없으니
    // 진단 줄은 비고, 팩 본문은 없다(`id` 만).
    assert_eq!(missing_language_packs, &["ja".to_owned()]);
    assert!(message.is_empty(), "{message}");
    assert!(language_of(&b).is_empty());
    assert!(b.host.settings_changes(10).unwrap().is_empty());
}

/// D-76 「동기화」: 가져온 팩 본문은 동기화하지 않는다. 받은 선택이 이 기기에 없는 팩을 가리키면 보류하고, 사람이 이 기기에서
/// 같은 팩을 가져오면 다음 동기화가 얹는다. 가져온 쪽의 `language_pack` 행은 다른 기기로 가지 않는다.
#[tokio::test]
async fn importing_the_missing_pack_here_lets_the_next_sync_apply_the_held_choice() {
    let (server, a, b) = two_devices();
    sync(&b, &server).await;
    let mut ja = talkloft_config::packs::bundled_pack("ko").unwrap().clone();
    ja.id = "ja".into();
    a.host
        .write_settings(Edit::Import(Change::PutLanguagePack(Box::new(ja.clone()))))
        .unwrap();
    a.host
        .write_settings(Edit::Screen(Change::Batch(vec![
            Change::SetLanguageKey {
                path: talkloft_config::KeyPath::root().key("primary"),
                value: serde_json::json!("ja"),
            },
            Change::SetLanguageKey {
                path: talkloft_config::KeyPath::root().key("mixed"),
                value: serde_json::json!([]),
            },
        ])))
        .unwrap();
    sync(&a, &server).await;

    let held = sync(&b, &server).await;
    assert!(held.held.contains_key("dictionary"), "{held:?}");
    let b_store = b.host.sync().unwrap().sync_store().unwrap();
    assert!(
        b_store.read_all().unwrap().language_packs.is_empty(),
        "팩 본문은 오지 않는다"
    );
    drop(b_store);

    b.host
        .write_settings(Edit::Import(Change::PutLanguagePack(Box::new(ja))))
        .unwrap();
    let applied = sync(&b, &server).await;
    assert!(applied.held.is_empty(), "{applied:?}");
    assert_eq!(
        language_of(&b).get("primary"),
        Some(&serde_json::json!("ja"))
    );
}

/// 가져온 팩 `ja` 를 만든다(내장 `ko` 를 `id` 만 바꾼 것).
fn ja_pack() -> talkloft_config::packs::LanguagePack {
    let mut ja = talkloft_config::packs::bundled_pack("ko").unwrap().clone();
    ja.id = "ja".into();
    ja
}

fn profile_with_language(key: &str, language: Value) -> Change {
    let Value::Object(body) = json!({ "language": language }) else {
        unreachable!()
    };
    Change::AddProfile(Entry {
        key: key.into(),
        body,
    })
}

/// D-76 작업 F: 프로필의 `language` 도 같다. 이 기기에 없는 가져온 팩을 고른 받은 프로필은 프로필 몫째 보류하고,
/// 사유에는 팩 `id` 만 있다. 같은 팩을 가져오면 다음 동기화가 얹고 그 프로필이 그 팩으로 받아쓴다.
#[tokio::test]
async fn a_received_profile_language_missing_here_is_held_until_the_pack_is_imported() {
    let (server, a, b) = two_devices();
    sync(&b, &server).await;
    a.host
        .write_settings(Edit::Import(Change::PutLanguagePack(Box::new(ja_pack()))))
        .unwrap();
    a.host
        .write_settings(Edit::Screen(profile_with_language(
            "notes-ja",
            json!({ "primary": "ja", "mixed": [] }),
        )))
        .unwrap();
    sync(&a, &server).await;

    let held = sync(&b, &server).await;
    let Some(HoldReason::Rejected {
        message,
        missing_language_packs,
    }) = held.held.get("profiles")
    else {
        panic!("profiles not held: {held:?}");
    };
    assert_eq!(missing_language_packs, &["ja".to_owned()]);
    assert!(message.is_empty(), "{message}");
    assert!(!held.held.contains_key("dictionary"), "{held:?}");
    assert!(!profile_ids(&b).contains(&"notes-ja".to_owned()));
    // 화면이 읽는 상태에도 같은 사유가 남는다(다음 실행의 「동기화」 화면).
    let status = b.host.sync().unwrap().status().unwrap();
    let profiles = status
        .scopes
        .iter()
        .find(|s| s.scope == "profiles")
        .unwrap();
    assert!(
        matches!(&profiles.held, Some(HoldReason::Rejected { missing_language_packs, .. }) if missing_language_packs == &["ja".to_owned()]),
        "{status:?}"
    );

    b.host
        .write_settings(Edit::Import(Change::PutLanguagePack(Box::new(ja_pack()))))
        .unwrap();
    let applied = sync(&b, &server).await;
    assert!(applied.held.is_empty(), "{applied:?}");
    assert!(profile_ids(&b).contains(&"notes-ja".to_owned()));
    let reloaded = b.host.poll_settings().expect("sync commit is seen");
    assert!(reloaded.applied, "{:?}", reloaded.diagnostics);
    let assembly = b.host.assembly();
    let config = assembly.config();
    let (primary, _) = config.language_choice(config.profiles.get("notes-ja"));
    assert_eq!(primary, "ja");
}

/// 없는 팩과 다른 문제(없는 제공자)가 함께 있으면 팩은 `id` 로, 다른 문제는 진단 줄로 남는다 — 팩을 가져와도 제공자를
/// 더해야 풀린다는 것이 화면에 보인다.
#[tokio::test]
async fn a_missing_pack_and_another_problem_keep_both_in_the_hold_reason() {
    let (server, a, b) = two_devices();
    sync(&b, &server).await;
    a.host
        .write_settings(Edit::Import(Change::PutLanguagePack(Box::new(ja_pack()))))
        .unwrap();
    a.host
        .write_settings(Edit::Screen(Change::Batch(vec![
            dg_provider(),
            messenger_profile(),
            profile_with_language("notes-ja", json!({ "primary": "ja", "mixed": [] })),
        ])))
        .unwrap();
    sync(&a, &server).await;

    let held = sync(&b, &server).await;
    let Some(HoldReason::Rejected {
        message,
        missing_language_packs,
    }) = held.held.get("profiles")
    else {
        panic!("profiles not held: {held:?}");
    };
    assert_eq!(missing_language_packs, &["ja".to_owned()]);
    assert!(message.contains("stt.remote"), "{message}");
    assert!(!message.contains("language.primary"), "{message}");
}

/// D-76 작업 F 의 끝까지 도는 시험: A 에서 고른 받아쓰기 언어·팩 항목 끄기(`hide`)·프로필 `language` 가 B 로 가고,
/// B 에서 바꾼 것이 A 로 돌아온다. 두 기기의 실행 중 설정이 같은 팩으로 받아쓴다.
#[tokio::test]
async fn language_choice_hide_and_profile_language_round_trip_between_two_devices() {
    let (server, a, b) = two_devices();
    sync(&b, &server).await;
    // 내장 팩(`ko`·`en`)이 아닌 가져온 팩도 고르기와 함께 오가는지 보려고 두 기기 모두에 가져온 `ja` 를 둔다(가져온 팩
    // 본문은 동기화하지 않는다, D-76).
    for d in [&a, &b] {
        d.host
            .write_settings(Edit::Import(Change::PutLanguagePack(Box::new(ja_pack()))))
            .unwrap();
    }
    a.host
        .write_settings(Edit::Screen(Change::Batch(vec![
            Change::SetLanguageKey {
                path: KeyPath::root().key("primary"),
                value: json!("ja"),
            },
            Change::SetLanguageKey {
                path: KeyPath::root().key("mixed"),
                value: json!([]),
            },
            profile_with_language("notes-ko", json!({ "primary": "ko", "mixed": ["en"] })),
        ])))
        .unwrap();
    sync(&a, &server).await;
    let received = sync(&b, &server).await;
    assert!(received.held.is_empty(), "{received:?}");
    assert_eq!(language_of(&b), language_of(&a));
    b.host.poll_settings().expect("sync commit is seen");
    let assembly = b.host.assembly();
    let config = assembly.config();
    assert_eq!(config.language_choice(None).0, "ja");
    let (primary, mixed) = config.language_choice(config.profiles.get("notes-ko"));
    assert_eq!((primary, mixed), ("ko", &["en".to_owned()][..]));

    // B 에서 한국어 팩 항목 하나를 끄면 A 로 돌아간다(`hide` 는 `language` 행에 있다).
    b.host
        .write_settings(Edit::Screen(Change::HidePackItem {
            kind: talkloft_config::settings::PackItemKind::Vocabulary,
            key: "talkloft".into(),
        }))
        .unwrap();
    sync(&b, &server).await;
    let back = sync(&a, &server).await;
    assert!(back.held.is_empty(), "{back:?}");
    assert_eq!(language_of(&a), language_of(&b));
    assert_eq!(
        language_of(&a).get("hide"),
        Some(&json!({ "vocabulary": ["talkloft"] }))
    );
    assert_eq!(language_of(&a).get("primary"), Some(&json!("ja")));
}

/// 더 새 판 앱이 `language` 에 더한 키(이 판이 모르는 키)는 프로필의 모르는 키와 같이 보류한다(D-71 C 의 게이트).
#[tokio::test]
async fn a_received_language_row_with_a_key_this_app_does_not_know_is_held() {
    let (server, a, b) = two_devices();
    sync(&b, &server).await;
    let mut store = a.host.sync().unwrap().sync_store().unwrap();
    store
        .write(a.host.device_id(), |w| {
            w.put_document("language", r#"{"primary":"ko","auto_switch":true}"#)
        })
        .unwrap();
    sync(&a, &server).await;

    let held = sync(&b, &server).await;
    let Some(HoldReason::Rejected {
        message,
        missing_language_packs,
    }) = held.held.get("dictionary")
    else {
        panic!("dictionary not held: {held:?}");
    };
    assert!(message.contains("새 버전 앱"), "{message}");
    assert!(missing_language_packs.is_empty());
    assert!(language_of(&b).is_empty());
}

/// 리뷰 재현: 이 기기에 이미 있던 모르는 키(오타)가 받은 프로필이 앞에 끼어 자리가 밀려도 「더 새 판」이 아니다.
#[tokio::test]
async fn an_unknown_key_already_here_is_not_mistaken_for_a_newer_one_when_profiles_shift() {
    let (server, a, b) = two_devices();
    sync(&b, &server).await;
    sync(&a, &server).await;
    let mut store = b.host.sync().unwrap().sync_store().unwrap();
    store
        .write(b.host.device_id(), |w| {
            w.put_profile("zz-local", "zzzz", r#"{"stt":{"typo_route":"x"}}"#)
        })
        .unwrap();
    // B 는 아직 올리지 않았다. A 가 목록 앞에 들어갈 프로필을 올린다.
    let mut store = a.host.sync().unwrap().sync_store().unwrap();
    store
        .write(a.host.device_id(), |w| w.put_profile("aa-clean", "A", "{}"))
        .unwrap();
    sync(&a, &server).await;

    let got = sync(&b, &server).await;
    assert!(got.held.is_empty(), "{got:?}");
    assert!(
        profile_ids(&b).contains(&"aa-clean".to_owned()),
        "{got:?} {:?}",
        profile_ids(&b)
    );
    assert!(profile_ids(&b).contains(&"zz-local".to_owned()));
}

#[tokio::test]
async fn status_reads_only_the_settings_db_and_flags_errors_that_need_attention() {
    let (server, a, _b) = two_devices();
    let fresh = device("C");
    let status = fresh.host.sync().unwrap().status().unwrap();
    assert!(status.connection.is_none());
    assert!(!fresh.host.sync().unwrap().connected());
    assert_eq!(
        fresh.host.sync().unwrap().sync_now().await.unwrap_err(),
        SyncProblem::NotConnected
    );
    assert!(
        fresh
            .host
            .sync()
            .unwrap()
            .status()
            .unwrap()
            .last_error
            .is_none()
    );

    a.host
        .write_settings(Edit::Screen(Change::AddTerm("Rust".into())))
        .unwrap();
    assert!(a.host.sync().unwrap().has_pending());
    sync(&a, &server).await;
    assert!(!a.host.sync().unwrap().has_pending());
    let status = a.host.sync().unwrap().status().unwrap();
    assert_eq!(status.pending, 0);
    assert!(status.last_synced_at.is_some());
    assert_eq!(status.scopes.len(), 4);
    let history = status.scopes.iter().find(|s| s.scope == "history").unwrap();
    assert!(!history.enabled, "the history scope starts off");
    assert!(!status.needs_attention);

    // 오프라인은 이어져도 하루가 지나기 전에는 할 일이 아니다.
    let mut offline = server.transport();
    offline.set_offline(true);
    let error = a
        .host
        .sync()
        .unwrap()
        .sync_now_with(&mut offline)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), "unreachable");
    let status = a.host.sync().unwrap().status().unwrap();
    assert_eq!(status.last_error.as_ref().unwrap().kind, "unreachable");
    assert!(!status.needs_attention);

    // 해제된 기기(토큰 거절)는 바로 할 일이다. 다시 성공하면 풀린다.
    let error = a
        .host
        .sync()
        .unwrap()
        .sync_now_with(&mut Refused)
        .await
        .unwrap_err();
    assert_eq!(error, SyncProblem::Unauthorized);
    assert!(a.host.sync().unwrap().status().unwrap().needs_attention);
    sync(&a, &server).await;
    let status = a.host.sync().unwrap().status().unwrap();
    assert!(status.last_error.is_none() && !status.needs_attention);
}

struct Refused;

impl Transport for Refused {
    async fn push(&mut self, _: PushRequest) -> Result<PushResponse, TransportError> {
        Err(TransportError::Unauthorized)
    }
    async fn pull(&mut self, _: PullRequest) -> Result<PullResponse, TransportError> {
        Err(TransportError::Unauthorized)
    }
    async fn rotate_key(
        &mut self,
        _: talkloft_sync::proto::RotateKey,
    ) -> Result<(), TransportError> {
        Err(TransportError::Unauthorized)
    }
    async fn recovery_key(
        &mut self,
    ) -> Result<talkloft_sync::proto::RecoveryKeyResponse, TransportError> {
        Err(TransportError::Unauthorized)
    }
}

#[tokio::test]
async fn connecting_refuses_bad_links_and_public_http_before_any_request() {
    let d = device("A");
    assert_eq!(
        d.host
            .sync()
            .unwrap()
            .connect_invite("not a link")
            .await
            .unwrap_err(),
        SyncProblem::BadInvite
    );
    assert_eq!(
        d.host
            .sync()
            .unwrap()
            .connect_invite("http://8.8.8.8:1/invite/abc")
            .await
            .unwrap_err(),
        SyncProblem::ServerUrl(ServerUrlError::InsecureHttp)
    );
    let code = LinkCode {
        server_url: "http://sync.example.com".into(),
        link_token: "t".into(),
        key: SyncKey::generate(&mut OsRandom).unwrap(),
    };
    assert_eq!(
        d.host
            .sync()
            .unwrap()
            .connect_code(&code.to_text())
            .await
            .unwrap_err(),
        SyncProblem::ServerUrl(ServerUrlError::InsecureHttp)
    );
    assert!(matches!(
        d.host
            .sync()
            .unwrap()
            .connect_code("talkloft-sync:9?x")
            .await
            .unwrap_err(),
        SyncProblem::BadLinkCode(LinkCodeError::NewerFormat { .. })
    ));
    assert!(!d.host.sync().unwrap().connected());
    assert!(d.secrets.get(SYNC_KEY_SECRET).unwrap().is_none());
}

#[tokio::test]
async fn disconnect_clears_the_sync_state_and_secrets_but_keeps_local_values() {
    let (server, a, _b) = two_devices();
    a.host
        .write_settings(Edit::Screen(Change::AddTerm("Rust".into())))
        .unwrap();
    sync(&a, &server).await;
    // 서버(`memory://`)에는 HTTP 로 닿지 않는다 — 해제는 못 했어도 이 기기 쪽은 지운다.
    assert!(!a.host.sync().unwrap().disconnect().await.unwrap());
    assert!(!a.host.sync().unwrap().connected());
    assert!(a.secrets.get(SYNC_KEY_SECRET).unwrap().is_none());
    assert!(a.secrets.get(SYNC_TOKEN_SECRET).unwrap().is_none());
    assert!(
        a.host
            .stored_settings()
            .unwrap()
            .settings
            .dictionary
            .vocabulary
            .contains(&"Rust".to_owned())
    );
}

fn say(d: &Device, text: &str) -> talkloft_store::UtteranceId {
    let id = talkloft_store::UtteranceId::new();
    let mut fields =
        talkloft_store::UtteranceFields::new(talkloft_store::UtteranceStatus::Inserted);
    fields.final_text = Some(SensitiveText::new(text));
    fields.selected_text = Some(SensitiveText::new("selected elsewhere"));
    d.host
        .store()
        .lock()
        .unwrap()
        .insert_utterance(&talkloft_store::NewUtterance {
            id,
            device_id: d.host.device_id(),
            fields,
        })
        .unwrap();
    id
}

#[tokio::test]
async fn received_history_arrives_through_the_driver_once_both_turn_it_on() {
    let (server, a, b) = two_devices();
    let id = say(&a, "hello from a");
    sync(&a, &server).await;
    sync(&b, &server).await;
    assert!(
        b.host
            .store()
            .lock()
            .unwrap()
            .get_utterance(&id)
            .unwrap()
            .is_none()
    );

    for d in [&a, &b] {
        d.host
            .sync()
            .unwrap()
            .set_scope(Scope::History, true)
            .unwrap();
    }
    assert!(a.host.sync().unwrap().has_pending());
    assert_eq!(a.host.sync().unwrap().status().unwrap().pending, 2);
    sync(&a, &server).await;
    let got = sync(&b, &server).await;
    assert!(got.changed_history());
    assert!(!got.changed_settings(), "history rows are not settings");
    let row = b
        .host
        .store()
        .lock()
        .unwrap()
        .get_utterance(&id)
        .unwrap()
        .unwrap();
    assert_eq!(
        row.fields.final_text,
        Some(SensitiveText::new("hello from a"))
    );
    assert_eq!(row.fields.selected_text, None);
    assert_eq!(b.host.sync().unwrap().status().unwrap().pending, 0);
}

#[tokio::test]
async fn a_history_scope_without_a_history_database_is_a_problem_not_a_silent_skip() {
    let dir = tempfile::tempdir().unwrap();
    drop(SettingsStore::open(SettingsStore::path_in(dir.path())).unwrap());
    let driver = SyncDriver::new(
        dir.path(),
        Platform::MacOs,
        Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>),
        DeviceId::from_ulid(7u128.into()),
        "cli",
    );
    let mut store = driver.sync_store().unwrap();
    talkloft_sync::connect(
        &mut store,
        "memory://",
        ACCOUNT,
        driver.device_id(),
        UnixMillis::now(),
    )
    .unwrap();
    let key = SyncKey::generate(&mut OsRandom).unwrap();
    driver.save_sync_secrets(&key, "device-token").unwrap();
    let server = MemoryServer::new();
    driver.sync_now_with(&mut server.transport()).await.unwrap();
    driver.set_scope(Scope::History, true).unwrap();
    let error = driver
        .sync_now_with(&mut server.transport())
        .await
        .unwrap_err();
    assert_eq!(error, SyncProblem::HistoryUnavailable);
    assert_eq!(error.kind(), "history_unavailable");
}

#[test]
fn the_stored_sync_key_round_trips_and_bad_text_is_missing() {
    let key = SyncKey::generate(&mut OsRandom).unwrap();
    let back = decode_key(&encode_key(&key)).unwrap();
    assert_eq!(back.expose_bytes(), key.expose_bytes());
    assert!(decode_key("1.short").is_none());
    assert!(decode_key("0.AAAA").is_none());
    assert!(decode_key("nope").is_none());
}

#[test]
fn sync_futures_can_run_on_a_multi_threaded_runtime() {
    fn send<T: Send>(_: &T) {}
    let d = device("A");
    send(&d.host.sync().unwrap().sync_now());
    send(&d.host.sync().unwrap().first_sync(FirstSync::Merge));
    send(&d.host.sync().unwrap().connect_invite("x"));
    send(&d.host.sync().unwrap().link_code());
    send(&d.host.sync().unwrap().preview_first());
    send(&d.host.sync().unwrap().devices());
    send(&d.host.sync().unwrap().disconnect());
}

// ---- 키 교체와 복구(D-79) ----

const PASSPHRASE: &str = "correct horse battery staple";

fn secret(d: &Device, name: &str) -> Option<String> {
    d.secrets
        .get(name)
        .unwrap()
        .map(|s| s.expose_secret().to_owned())
}

fn key_of(d: &Device) -> SyncKey {
    decode_key(&secret(d, SYNC_KEY_SECRET).unwrap()).unwrap()
}

fn terms(d: &Device) -> Vec<String> {
    d.host
        .stored_settings()
        .unwrap()
        .settings
        .dictionary
        .vocabulary
        .to_vec()
}

fn add_term(d: &Device, term: &str) {
    d.host
        .write_settings(Edit::Screen(Change::AddTerm(term.into())))
        .unwrap();
}

/// 서버의 복구본을 둔다(연결 흐름 ③ 과 같은 값, 작은 Argon2id 매개변수).
fn put_recovery(server: &MemoryServer, key: &SyncKey) {
    let params = talkloft_sync::RecoveryParams {
        memory_kib: 8,
        iterations: 1,
        parallelism: 1,
    };
    let wrapped =
        talkloft_sync::wrap_key_with(key, PASSPHRASE, ACCOUNT, params, &mut OsRandom).unwrap();
    server.put_recovery_key(wrapped).unwrap();
}

fn fast(d: &Device) {
    d.host.sync().unwrap().use_fast_recovery_params();
}

#[tokio::test]
async fn rotating_the_key_locks_out_the_old_key_until_the_passphrase_brings_the_new_one() {
    let (server, a, b) = two_devices();
    fast(&a);
    add_term(&a, "Rust");
    sync(&a, &server).await;
    sync(&b, &server).await;
    let k1 = key_of(&a);

    let outcome = a
        .host
        .sync()
        .unwrap()
        .rotate_key_with(
            &mut server.transport(),
            Some(&SecretString::from(PASSPHRASE)),
        )
        .await
        .unwrap();
    assert_eq!((outcome.key_version, outcome.recovery_set), (2, true));
    assert!(outcome.sync.is_ok(), "{outcome:?}");
    let k2 = key_of(&a);
    assert_eq!(k2.version(), 2);
    assert_ne!(k2.expose_bytes(), k1.expose_bytes());
    // 다시 봉하기가 끝나 옛 키·새 키 자리는 비었다.
    for name in [
        SYNC_PREVIOUS_KEY_SECRET,
        SYNC_NEXT_KEY_SECRET,
        SYNC_NEXT_RECOVERY_SECRET,
    ] {
        assert_eq!(secret(&a, name), None, "{name}");
    }
    assert!(server.rows().values().all(|(_, e)| e.key_version == 2));
    assert_eq!(server.recovery().map(|w| w.key_version), Some(2));
    let status = a.host.sync().unwrap().status().unwrap();
    assert_eq!(status.key_version, Some(2));
    assert!(
        status.rotating == Some(false) && !status.needs_attention,
        "{status:?}"
    );

    // 옛 키의 B: 모든 몫이 보류되고 바로 할 일이다. B 의 변경은 올라가지 않는다.
    add_term(&b, "Leaked");
    let held = sync(&b, &server).await;
    assert!(
        matches!(
            held.held.get("dictionary"),
            Some(HoldReason::KeyVersion { found: 2, have: 1 })
        ),
        "{held:?}"
    );
    assert_eq!(held.sent, 0);
    let status = b.host.sync().unwrap().status().unwrap();
    assert!(status.needs_attention, "{status:?}");

    // 틀린 암호문구는 다시 넣을 수 있다. 맞으면 새 키를 되찾고 보류가 풀린다.
    let driver = b.host.sync().unwrap();
    assert_eq!(
        driver
            .recover_key_with(
                &mut server.transport(),
                &SecretString::from("wrong passphrase here")
            )
            .await
            .unwrap_err(),
        SyncProblem::WrongPassphrase
    );
    assert_eq!(key_of(&b).version(), 1);
    driver
        .recover_key_with(&mut server.transport(), &SecretString::from(PASSPHRASE))
        .await
        .unwrap();
    assert_eq!(key_of(&b).expose_bytes(), k2.expose_bytes());
    let status = driver.status().unwrap();
    assert!(status.scopes.iter().all(|s| s.held.is_none()), "{status:?}");
    sync(&b, &server).await;
    sync(&a, &server).await;
    assert!(terms(&a).contains(&"Leaked".to_owned()));
    assert!(terms(&b).contains(&"Rust".to_owned()));
}

#[tokio::test]
async fn recovery_refuses_a_missing_or_stale_recovery_key() {
    let (server, _a, b) = two_devices();
    let driver = b.host.sync().unwrap();
    let pass = SecretString::from(PASSPHRASE);
    assert_eq!(
        driver
            .recover_key_with(&mut server.transport(), &pass)
            .await
            .unwrap_err(),
        SyncProblem::NoRecoveryKey
    );
    // 옛 키 판을 감싼 복구본(정직한 서버는 키를 바꿀 때 지우거나 바꾸지만, 그렇지 않은 서버도 있다).
    put_recovery(&server, &key_of(&b));
    let mut stale = StaleRecovery(server.transport());
    assert_eq!(
        driver
            .recover_key_with(&mut stale, &pass)
            .await
            .unwrap_err(),
        SyncProblem::RecoveryStale
    );
    // 서버가 키 판 올리기에 복구본을 주지 않으면 옛 복구본이 지워진다.
    let k1 = key_of(&b);
    let k2 = k1.next(&mut OsRandom).unwrap();
    driver
        .client(&k1)
        .announce_rotation(&mut server.transport(), &k2.derive(), None)
        .await
        .unwrap();
    assert_eq!(
        driver
            .recover_key_with(&mut server.transport(), &pass)
            .await
            .unwrap_err(),
        SyncProblem::NoRecoveryKey
    );
}

/// 복구본을 계정의 키 판보다 낮게 돌려주는 서버.
struct StaleRecovery(talkloft_sync::MemoryTransport);

impl Transport for StaleRecovery {
    async fn push(&mut self, r: PushRequest) -> Result<PushResponse, TransportError> {
        self.0.push(r).await
    }
    async fn pull(&mut self, r: PullRequest) -> Result<PullResponse, TransportError> {
        self.0.pull(r).await
    }
    async fn rotate_key(
        &mut self,
        r: talkloft_sync::proto::RotateKey,
    ) -> Result<(), TransportError> {
        self.0.rotate_key(r).await
    }
    async fn recovery_key(
        &mut self,
    ) -> Result<talkloft_sync::proto::RecoveryKeyResponse, TransportError> {
        let mut response = self.0.recovery_key().await?;
        response.key_version += 1;
        Ok(response)
    }
}

/// 키 판 올리기가 처음 한 번 닿지 않는 서버(교체 도중 끊김).
struct DropsFirstRotation(talkloft_sync::MemoryTransport, bool);

impl Transport for DropsFirstRotation {
    async fn push(&mut self, r: PushRequest) -> Result<PushResponse, TransportError> {
        self.0.push(r).await
    }
    async fn pull(&mut self, r: PullRequest) -> Result<PullResponse, TransportError> {
        self.0.pull(r).await
    }
    async fn rotate_key(
        &mut self,
        r: talkloft_sync::proto::RotateKey,
    ) -> Result<(), TransportError> {
        // 서버는 받았는데 답이 오지 않았다: 다음 시도는 같은 교체를 다시 보낸다.
        let result = self.0.rotate_key(r).await;
        if !self.1 {
            self.1 = true;
            result?;
            return Err(TransportError::Unreachable("dropped".into()));
        }
        result
    }
    async fn recovery_key(
        &mut self,
    ) -> Result<talkloft_sync::proto::RecoveryKeyResponse, TransportError> {
        self.0.recovery_key().await
    }
}

#[tokio::test]
async fn an_interrupted_rotation_resumes_with_the_same_key_on_the_next_sync() {
    let (server, a, b) = two_devices();
    fast(&a);
    add_term(&a, "Rust");
    sync(&a, &server).await;
    sync(&b, &server).await;
    let k1 = key_of(&a);
    let driver = a.host.sync().unwrap();
    let mut flaky = DropsFirstRotation(server.transport(), false);
    let err = driver
        .rotate_key_with(&mut flaky, Some(&SecretString::from(PASSPHRASE)))
        .await
        .unwrap_err();
    assert!(matches!(err, SyncProblem::Unreachable(_)), "{err:?}");
    // 서버는 2판인데 A 의 지금 키는 아직 1판이다. 새 키는 남아 있고, 그 사이에도 A 는 옛 키 봉투를 읽는다.
    assert_eq!(server.key_version(), 2);
    assert_eq!(key_of(&a).version(), 1);
    let next = decode_key(&secret(&a, SYNC_NEXT_KEY_SECRET).unwrap()).unwrap();
    assert_eq!(driver.status().unwrap().rotating, Some(true));

    // 다음 동기화가 같은 새 키로 이어 해 끝낸다(복구본도 이어 둔 것으로).
    let outcome = sync(&a, &server).await;
    assert!(outcome.held.is_empty(), "{outcome:?}");
    assert_eq!(key_of(&a).expose_bytes(), next.expose_bytes());
    assert!(server.rows().values().all(|(_, e)| e.key_version == 2));
    assert_eq!(server.recovery().map(|w| w.key_version), Some(2));
    assert_eq!(driver.status().unwrap().rotating, Some(false));
    assert_ne!(next.expose_bytes(), k1.expose_bytes());

    // 그동안 다른 기기가 먼저 바꿨다면: B 의 교체는 충돌이고 B 의 새 키는 버린다.
    fast(&b);
    let err = b
        .host
        .sync()
        .unwrap()
        .rotate_key_with(&mut server.transport(), None)
        .await
        .unwrap_err();
    assert_eq!(err, SyncProblem::KeyConflict);
    assert_eq!(secret(&b, SYNC_NEXT_KEY_SECRET), None);
    assert_eq!(key_of(&b).version(), 1);
}

#[tokio::test]
async fn a_second_rotation_waits_until_the_old_envelopes_are_resealed() {
    let (server, a, _b) = two_devices();
    let driver = a.host.sync().unwrap();
    let k1 = key_of(&a);
    // 지난 교체의 옛 키가 아직 있다(다시 봉하기가 끝나지 않음).
    let k2 = k1.next(&mut OsRandom).unwrap();
    driver.write_key(SYNC_PREVIOUS_KEY_SECRET, &k1).unwrap();
    driver.write_key(SYNC_KEY_SECRET, &k2).unwrap();
    assert_eq!(
        driver
            .rotate_key_with(&mut server.transport(), None)
            .await
            .unwrap_err(),
        SyncProblem::RotationInProgress
    );
    assert_eq!(secret(&a, SYNC_NEXT_KEY_SECRET), None);
}

#[tokio::test]
async fn disconnecting_forgets_every_key_secret() {
    let (_server, a, _b) = two_devices();
    let driver = a.host.sync().unwrap();
    let k1 = key_of(&a);
    driver.write_key(SYNC_PREVIOUS_KEY_SECRET, &k1).unwrap();
    driver.write_key(SYNC_NEXT_KEY_SECRET, &k1).unwrap();
    driver
        .write_secret(SYNC_NEXT_RECOVERY_SECRET, SecretString::from("{}"))
        .unwrap();
    driver.disconnect().await.unwrap();
    for name in KEY_SECRETS.into_iter().chain([SYNC_TOKEN_SECRET]) {
        assert_eq!(secret(&a, name), None, "{name}");
    }
}

/// 카나리아: 동기화 키(옛·새)·복구 암호문구·복구본의 암호문이 키 교체·복구 중의 로그(가장 자세한 단계까지)와 화면·CLI 가
/// 내보내는 값(상태, 교체 결과, 동기화 결과의 JSON), 변경 기록 어디에도 없다. 로그는 이 시험 바이너리를 자식 프로세스로
/// 다시 띄워 전역 구독자로 본다(`talkloft_core::test_support`, 병렬 시험이 로그 자리를 먼저 지나 빠지지 않게).
#[test]
fn rotation_and_recovery_leave_no_secret_in_logs_or_output() {
    run_log_child("sync::tests::rotation_and_recovery_leave_no_secret_in_logs_or_output_child");
}

#[test]
#[ignore = "자식 프로세스 전용: rotation_and_recovery_leave_no_secret_in_logs_or_output 이 띄운다"]
fn rotation_and_recovery_leave_no_secret_in_logs_or_output_child() {
    let Some(captured) = capture_logs() else {
        return;
    };
    let canary = "canary-passphrase-4f1c9e";
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let mut exposed: Vec<String> = Vec::new();
    rt.block_on(async {
        let (server, a, b) = two_devices();
        fast(&a);
        add_term(&a, "Rust");
        exposed.push(format!("{:?}", sync(&a, &server).await));
        sync(&b, &server).await;
        let k1 = secret(&a, SYNC_KEY_SECRET).unwrap();
        let outcome = a
            .host
            .sync()
            .unwrap()
            .rotate_key_with(&mut server.transport(), Some(&SecretString::from(canary)))
            .await
            .unwrap();
        exposed.push(serde_json::to_string(&outcome).unwrap());
        let k2 = secret(&a, SYNC_KEY_SECRET).unwrap();
        let held = sync(&b, &server).await;
        exposed.push(serde_json::to_string(&held).unwrap());
        b.host
            .sync()
            .unwrap()
            .recover_key_with(&mut server.transport(), &SecretString::from(canary))
            .await
            .unwrap();
        exposed.push(serde_json::to_string(&sync(&b, &server).await).unwrap());
        for d in [&a, &b] {
            exposed.push(serde_json::to_string(&d.host.sync().unwrap().status().unwrap()).unwrap());
            exposed.push(format!("{:?}", d.host.settings_changes(50).unwrap()));
        }
        let recovery = server.recovery().unwrap();
        exposed.push(captured.text());
        let text = exposed.join("\n");
        assert!(text.contains("sync key changed"), "the log was captured");
        for (what, needle) in [
            ("old key", k1.split_once('.').unwrap().1.to_owned()),
            ("new key", k2.split_once('.').unwrap().1.to_owned()),
            ("passphrase", canary.to_owned()),
            ("recovery ciphertext", recovery.ciphertext.clone()),
        ] {
            assert!(!text.contains(&needle), "{what} leaked");
        }
    });
}

/// 리뷰 F2: 복구 초대로 붙어 암호문구를 틀린 새 기기(키 없이 연결됨)가 뒤에 맞히면 `fresh` 다 — 화면이 몫 고르기와 첫
/// 동기화(④)로 간다. 다른 기기가 키를 바꿔 옛 키만 있던 기기는 `fresh` 가 아니다(평소처럼 합친다).
#[tokio::test]
async fn recovering_a_key_on_a_device_without_one_starts_the_connect_flow() {
    let (server, a, b) = two_devices();
    put_recovery(&server, &key_of(&a));
    // 복구 초대로 막 붙은 기기: 토큰은 있고 키는 없다.
    let fresh = device("R");
    {
        let mut store = fresh.host.sync().unwrap().sync_store().unwrap();
        talkloft_sync::connect(
            &mut store,
            "memory://",
            ACCOUNT,
            fresh.host.device_id(),
            UnixMillis::now(),
        )
        .unwrap();
    }
    let driver = fresh.host.sync().unwrap();
    driver
        .write_secret(SYNC_TOKEN_SECRET, SecretString::from("device-token"))
        .unwrap();
    assert_eq!(
        driver
            .recover_key_with(
                &mut server.transport(),
                &SecretString::from("wrong passphrase here")
            )
            .await
            .unwrap_err(),
        SyncProblem::WrongPassphrase
    );
    let status = driver.status().unwrap();
    assert_eq!(status.needs_key, Some(true), "{status:?}");
    assert!(status.needs_attention);
    let recovered = driver
        .recover_key_with(&mut server.transport(), &SecretString::from(PASSPHRASE))
        .await
        .unwrap();
    assert!(recovered.fresh);
    assert_eq!(driver.status().unwrap().needs_key, Some(false));

    // 옛 키가 있던 기기의 되찾기는 `fresh` 가 아니다.
    let recovered = b
        .host
        .sync()
        .unwrap()
        .recover_key_with(&mut server.transport(), &SecretString::from(PASSPHRASE))
        .await
        .unwrap();
    assert!(!recovered.fresh);
}

/// 리뷰 F4: 상태는 보안 저장소를 읽지 않으므로, 이번 실행에서 아직 키를 보지 않았으면 키 칸은 「모름」(`None`)이다.
#[tokio::test]
async fn key_fields_are_unknown_until_this_run_has_seen_the_keys() {
    let (server, a, _b) = two_devices();
    let status = a.host.sync().unwrap().status().unwrap();
    assert_eq!(
        (status.key_version, status.needs_key, status.rotating),
        (None, None, None)
    );
    sync(&a, &server).await;
    let status = a.host.sync().unwrap().status().unwrap();
    assert_eq!(
        (status.key_version, status.needs_key, status.rotating),
        (Some(1), Some(false), Some(false))
    );
}

/// 리뷰 F5: 교체가 지금 키를 쓴 뒤 진행을 비우기 전에 끊겼다(새 키 자리가 남고 `sync_row` 는 옛 행 이름의 순번). 다음
/// 동기화가 진행을 다시 비우고 수렴한다. 다시 비우지 않아도 다시 봉한 행을 같은 풀에서 받아 `sync_row` 가 새 순번으로
/// 바뀌어 풀린다 — 이 시험은 그 수렴을 지키고, 다시 비우기 자체를 가르지는 못한다(판단 기록 「구분력」).
#[tokio::test]
async fn a_rotation_cut_after_the_key_switch_resets_progress_on_the_next_sync() {
    let (server, a, b) = two_devices();
    add_term(&a, "Rust");
    sync(&a, &server).await;
    sync(&b, &server).await;
    let driver = a.host.sync().unwrap();
    let k1 = key_of(&a);
    let k2 = k1.next(&mut OsRandom).unwrap();
    driver
        .client(&k1)
        .announce_rotation(&mut server.transport(), &k2.derive(), None)
        .await
        .unwrap();
    driver.write_key(SYNC_PREVIOUS_KEY_SECRET, &k1).unwrap();
    driver.write_key(SYNC_KEY_SECRET, &k2).unwrap();
    driver.write_key(SYNC_NEXT_KEY_SECRET, &k2).unwrap();
    assert!(
        !driver.sync_store().unwrap().sync_rows().unwrap().is_empty(),
        "progress still points at the old row names"
    );
    let outcome = sync(&a, &server).await;
    assert!(!outcome.gave_up, "{outcome:?}");
    assert!(outcome.held.is_empty(), "{outcome:?}");
    assert_eq!(secret(&a, SYNC_NEXT_KEY_SECRET), None);
    assert_eq!(
        secret(&a, SYNC_PREVIOUS_KEY_SECRET),
        None,
        "reseal finished"
    );
    assert!(server.rows().values().all(|(_, e)| e.key_version == 2));
    assert!(!driver.has_pending());
}

/// 동기화에 `server_url` 로 연결한 상태(HTTP 로 묻는 시험용).
fn connect_to(d: &Device, server_url: &str) {
    let mut store = d.host.sync().unwrap().sync_store().unwrap();
    talkloft_sync::connect(
        &mut store,
        server_url,
        ACCOUNT,
        d.host.device_id(),
        UnixMillis::now(),
    )
    .unwrap();
    d.secrets
        .set(SYNC_TOKEN_SECRET, &SecretString::from("device-token"))
        .unwrap();
}

async fn info_server(status: u16, body: Value) -> wiremock::MockServer {
    let server = wiremock::MockServer::start().await;
    wiremock::Mock::given(wiremock::matchers::path("/v1/info"))
        .and(wiremock::matchers::header(
            "authorization",
            "Bearer device-token",
        ))
        .respond_with(wiremock::ResponseTemplate::new(status).set_body_json(body))
        .mount(&server)
        .await;
    server
}

fn info(upstreams: Value) -> Value {
    json!({ "protocol": talkloft_llm::relay_proto::PROTOCOL_VERSION, "relay_version": "0.1.1",
        "bundle_schema": 1, "upstreams": upstreams })
}

fn one_upstream() -> Value {
    json!([{ "id": "stt", "role": "stt", "destination": { "kind": "own_server" },
        "host": "127.0.0.1:1", "retention": "not_stored", "status": "up" }])
}

#[tokio::test]
async fn the_offer_is_none_for_old_or_closed_servers() {
    let d = device("A");
    let driver = d.host.sync().unwrap();
    assert!(matches!(
        driver.relay_offer().await,
        Err(RelayOfferFailure::NotConnected)
    ));
    assert_eq!(
        driver.relay_credentials().unwrap_err(),
        SyncProblem::NotConnected
    );
    for (status, body) in [(404, json!({})), (401, json!({})), (200, info(json!([])))] {
        let d = device("A");
        let server = info_server(status, body).await;
        connect_to(&d, &server.uri());
        let failure = d.host.sync().unwrap().relay_offer().await.unwrap_err();
        assert!(matches!(failure, RelayOfferFailure::NoRelay), "{status}");
        assert_eq!(failure.code(), "no_relay");
    }
    let closed = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", listener.local_addr().unwrap())
    };
    connect_to(&d, &closed);
    let failure = d.host.sync().unwrap().relay_offer().await.unwrap_err();
    assert!(
        matches!(failure, RelayOfferFailure::Check(RelayCheckError::Connect)),
        "{failure:?}"
    );
    assert!(!format!("{failure:?} {failure}").contains("device-token"));
}

#[tokio::test]
async fn the_offer_tells_whether_to_preselect_and_whether_it_is_already_used() {
    let d = device("A");
    let server = info_server(200, info(one_upstream())).await;
    connect_to(&d, &server.uri());
    let driver = d.host.sync().unwrap();
    let (url, token) = driver.relay_credentials().unwrap();
    assert_eq!(
        (url.as_str(), token.expose_secret()),
        (server.uri().as_str(), "device-token")
    );

    let offer = driver.relay_offer().await.unwrap();
    assert_eq!(offer.server_url, server.uri());
    assert_eq!(offer.info.upstreams.len(), 1);
    assert!(offer.preselected && !offer.already_used);
    let shown = format!("{offer:?}");
    assert!(!shown.contains(&server.uri()) && !shown.contains("device-token"));

    // 다른 릴레이를 쓰고 있으면 처음 값이 꺼짐이다.
    let other = crate::relay::connect_token(
        &d.host,
        "office",
        "https://office.ts.net",
        SecretString::from("office-token"),
    )
    .unwrap();
    assert!(other.replaced.is_none());
    let offer = driver.relay_offer().await.unwrap();
    assert!(!offer.preselected && !offer.already_used);

    crate::relay::connect_token(&d.host, "home", &url, token).unwrap();
    let offer = driver.relay_offer().await.unwrap();
    assert!(!offer.preselected && offer.already_used);
}

#[test]
fn an_upper_case_sync_scheme_is_given_to_the_relay_in_lower_case() {
    let d = device("A");
    connect_to(&d, "HTTPS://Sync.ts.net");
    let (url, token) = d.host.sync().unwrap().relay_credentials().unwrap();
    assert_eq!(url, "https://Sync.ts.net");
    crate::relay::connect_token(&d.host, "home", &url, token).unwrap();
}

/// 받기는 되고 올리기만 실패하는 서버.
struct NoPush(talkloft_sync::MemoryTransport);

impl Transport for NoPush {
    async fn push(&mut self, _: PushRequest) -> Result<PushResponse, TransportError> {
        Err(TransportError::Server("HTTP 500".into()))
    }
    async fn pull(&mut self, request: PullRequest) -> Result<PullResponse, TransportError> {
        self.0.pull(request).await
    }
    async fn rotate_key(
        &mut self,
        request: talkloft_sync::proto::RotateKey,
    ) -> Result<(), TransportError> {
        self.0.rotate_key(request).await
    }
    async fn recovery_key(
        &mut self,
    ) -> Result<talkloft_sync::proto::RecoveryKeyResponse, TransportError> {
        self.0.recovery_key().await
    }
}

/// 저장 한도는 저절로 풀리지 않으므로 바로 할 일이다. 자리가 나면 풀린다.
#[tokio::test]
async fn a_used_up_storage_limit_is_a_todo_at_once() {
    let (server, a, _b) = two_devices();
    sync(&a, &server).await;
    server.set_storage_limit(Some(1));
    a.host
        .write_settings(Edit::Screen(Change::AddTerm("Rust".into())))
        .unwrap();
    let driver = a.host.sync().unwrap();
    let error = driver
        .sync_now_with(&mut server.transport())
        .await
        .unwrap_err();
    assert_eq!(error, SyncProblem::LimitExceeded);
    let status = driver.status().unwrap();
    assert!(status.needs_attention && status.pending > 0);
    assert_eq!(status.last_error.unwrap().kind, "limit_exceeded");
    server.set_storage_limit(None);
    sync(&a, &server).await;
    assert!(!driver.status().unwrap().needs_attention);
}

/// 올리기만 계속 실패하면 받기가 되어도 하루 뒤 할 일이 된다. 앱을 다시 켜도 처음 실패한 때부터 센다.
#[tokio::test]
async fn failing_uploads_become_a_todo_after_a_day_even_across_restarts() {
    let (server, a, _b) = two_devices();
    sync(&a, &server).await;
    let driver = a.host.sync().unwrap();
    let since = a.host.data_dir().join(super::failing::FILE);
    assert!(!since.exists(), "a healthy device writes nothing");
    a.host
        .write_settings(Edit::Screen(Change::AddTerm("Rust".into())))
        .unwrap();
    let mut no_push = NoPush(server.transport());
    driver.sync_now_with(&mut no_push).await.unwrap_err();
    assert!(!driver.status().unwrap().needs_attention);
    assert!(since.exists());

    let yesterday = UnixMillis::now().0 - SYNC_TROUBLE_AFTER_MS - 1;
    std::fs::write(&since, yesterday.to_string()).unwrap();
    *driver.sync_memory() = SyncMemory::default();
    driver.sync_now_with(&mut no_push).await.unwrap_err();
    let status = driver.status().unwrap();
    assert!(status.last_synced_at.unwrap() > yesterday);
    assert!(status.needs_attention);

    sync(&a, &server).await;
    assert!(!driver.status().unwrap().needs_attention);
    assert!(!since.exists());
}

/// 안내대로 하면 풀린다: 막힌 용어를 도로 삭제하면 동기화가 되고 할 일도 업로드 대기도 사라진다.
#[tokio::test]
async fn deleting_what_did_not_fit_clears_the_todo() {
    let (server, a, _b) = two_devices();
    let term = |t: &str| t.to_owned();
    a.host
        .write_settings(Edit::Screen(Change::AddTerm(term("온보딩"))))
        .unwrap();
    sync(&a, &server).await;
    let stored: usize = (server.rows().into_values())
        .map(|(_, e)| e.row_id.len() + e.nonce.len() + e.ciphertext.len())
        .sum();
    server.set_storage_limit(Some(stored + 50));
    a.host
        .write_settings(Edit::Screen(Change::AddTerm(term("새 용어"))))
        .unwrap();
    let driver = a.host.sync().unwrap();
    let error = driver
        .sync_now_with(&mut server.transport())
        .await
        .unwrap_err();
    assert_eq!(error, SyncProblem::LimitExceeded);
    for t in ["새 용어", "온보딩"] {
        a.host
            .write_settings(Edit::Screen(Change::RemoveTerm(term(t))))
            .unwrap();
    }
    for _ in 0..2 {
        sync(&a, &server).await;
        let status = driver.status().unwrap();
        assert!(status.last_error.is_none() && !status.needs_attention);
        assert_eq!(status.pending, 0);
    }
}
