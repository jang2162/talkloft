//! 릴레이 연결·끊기 시험. 임시 데이터 폴더의 설정 DB 와 `set` 호출을 적는 메모리 보안 저장소로 실제 쓰기 경로를 지난다.
//! 네트워크는 쓰지 않는다(연결은 릴레이에 묻지 않는다).

use std::ffi::OsString;
use std::path::Path;
use std::sync::{Arc, Mutex};

use secrecy::SecretString;
use serde_json::{Value, json};
use talkloft_config::Platform;

use super::*;
use crate::secrets::{MemorySecretStore, SecretStore, StoreError};
use crate::{HostOptions, SettingsSource};

const TOKEN: &str = "AbCdEfGhIjKlMnOpQrStUv-CANARY_0123";

/// `set` 을 부른 이름을 적는 저장소(거절한 연결이 토큰을 넣지 않았는지 본다).
#[derive(Default)]
struct Recording {
    inner: MemorySecretStore,
    sets: Mutex<Vec<String>>,
}

impl SecretStore for Recording {
    fn get(&self, name: &str) -> Result<Option<SecretString>, StoreError> {
        self.inner.get(name)
    }
    fn set(&self, name: &str, value: &SecretString) -> Result<(), StoreError> {
        self.sets.lock().unwrap().push(name.to_owned());
        self.inner.set(name, value)
    }
    fn delete(&self, name: &str) -> Result<bool, StoreError> {
        self.inner.delete(name)
    }
}

struct Opened {
    _dir: tempfile::TempDir,
    host: Host,
    store: Arc<Recording>,
}

impl Opened {
    fn data_dir(&self) -> &Path {
        self._dir.path()
    }

    fn token(&self, name: &str) -> Option<String> {
        use secrecy::ExposeSecret;
        self.store
            .get(name)
            .unwrap()
            .map(|t| t.expose_secret().to_owned())
    }

    fn sets(&self) -> Vec<String> {
        self.store.sets.lock().unwrap().clone()
    }

    /// 저장된 기기 설정의 `pipeline`(없으면 `null`).
    fn pipeline(&self) -> Value {
        self.host
            .stored_settings()
            .unwrap()
            .settings
            .config
            .get("pipeline")
            .cloned()
            .unwrap_or(Value::Null)
    }

    fn write(&self, path: &str, value: Value) {
        self.host
            .write_settings(Edit::Screen(Change::SetKey {
                path: KeyPath::parse(path),
                value,
            }))
            .unwrap();
    }
}

fn open() -> Opened {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Recording::default());
    let (host, _) = Host::open(HostOptions {
        data_dir: dir.path().to_owned(),
        platform: Platform::MacOs,
        secrets: Secrets::new(Arc::clone(&store) as Arc<dyn SecretStore>, |_| {
            None::<OsString>
        }),
        device_name: "test-host".to_owned(),
        settings: SettingsSource::Database,
    })
    .unwrap();
    Opened {
        _dir: dir,
        host,
        store,
    }
}

fn uri(base_url: &str) -> SecretString {
    SecretString::from(format!("talkloft-relay:1:{TOKEN}:{base_url}"))
}

#[test]
fn connect_puts_the_token_in_the_secret_store_and_one_write_in_the_settings() {
    let opened = open();
    let before = opened.pipeline();
    let connected = connect(&opened.host, "home", &uri("https://relay.home.ts.net")).unwrap();
    assert!(!connected.reconnected);
    assert_eq!(connected.replaced, None);
    assert_eq!(opened.token("relay-home").as_deref(), Some(TOKEN));
    let pipeline = opened.pipeline();
    assert_eq!(pipeline["relay"], "home");
    assert_eq!(
        pipeline["relays"]["home"],
        json!({ "base_url": "https://relay.home.ts.net", "token": "keychain:relay-home" })
    );
    // 「통합 처리로 받아쓰기」는 사람이 고른다 — 연결은 방식을 바꾸지 않는다.
    assert_eq!(pipeline.get("mode"), before.get("mode"));
    assert!(!pipeline.to_string().contains(TOKEN));
}

#[test]
fn reconnecting_keeps_the_other_fields_and_a_second_relay_replaces_the_one_in_use() {
    let opened = open();
    connect(&opened.host, "home", &uri("https://relay.home.ts.net")).unwrap();
    opened.write("pipeline.relays.home.timeout_ms", json!(4000));
    let again = connect(&opened.host, "home", &uri("http://100.64.0.7:8787")).unwrap();
    assert!(again.reconnected);
    assert_eq!(again.replaced, None);
    assert_eq!(
        opened.pipeline()["relays"]["home"],
        json!({ "base_url": "http://100.64.0.7:8787", "token": "keychain:relay-home", "timeout_ms": 4000 })
    );

    let second = connect(&opened.host, "office", &uri("https://relay.office.ts.net")).unwrap();
    assert_eq!(second.replaced.as_deref(), Some("home"));
    let pipeline = opened.pipeline();
    assert_eq!(pipeline["relay"], "office");
    // 앞 릴레이의 설정·토큰은 남는다.
    assert!(pipeline["relays"]["home"].is_object());
    assert!(opened.token("relay-home").is_some());
}

#[test]
fn bad_ids_links_and_addresses_are_refused_before_the_token_is_stored() {
    let opened = open();
    let cases: [(&str, SecretString, &str, &str); 5] = [
        (
            "Home",
            uri("https://relay.home.ts.net"),
            "relay_id",
            "pipeline.relays",
        ),
        (
            "my.relay",
            uri("https://relay.home.ts.net"),
            "relay_id",
            "pipeline.relays",
        ),
        (
            "home",
            SecretString::from("https://relay.home.ts.net"),
            "relay_uri_scheme",
            "",
        ),
        (
            "home",
            SecretString::from(format!("talkloft-relay:9:{TOKEN}:https://a")),
            "relay_uri_newer",
            "",
        ),
        (
            "home",
            uri("http://relay.example.com"),
            "invalid",
            "pipeline.relays.home.base_url",
        ),
    ];
    for (id, link, code, key_path) in cases {
        let error = connect(&opened.host, id, &link).expect_err(code);
        assert_eq!(error.code(), Some(code), "{id} {code}");
        assert_eq!(error.key_path(), key_path, "{code}");
        assert!(!format!("{error:?} {error}").contains(TOKEN), "{code}");
    }
    assert!(opened.sets().is_empty(), "refused connects stored a token");
    assert!(opened.pipeline().get("relays").is_none());
}

/// 설정 DB 의 기기 설정 문서 쓰기를 실패하게 한다. 쓰기 경로는 그 트랜잭션을 버리고 오류를 낸다.
fn fail_settings_writes(opened: &Opened) {
    let conn = rusqlite::Connection::open(opened.data_dir().join("settings.db")).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER fail_insert BEFORE INSERT ON settings_document \
           BEGIN SELECT RAISE(ABORT, 'injected'); END;\n\
         CREATE TRIGGER fail_update BEFORE UPDATE ON settings_document \
           BEGIN SELECT RAISE(ABORT, 'injected'); END;",
    )
    .unwrap();
}

#[test]
fn a_failed_write_leaves_neither_a_token_nor_a_relay_entry() {
    let opened = open();
    let before = opened.pipeline();
    fail_settings_writes(&opened);
    let error = connect(&opened.host, "home", &uri("https://relay.home.ts.net")).unwrap_err();
    assert!(matches!(error, RelayLinkError::Write(_)), "{error:?}");
    assert_eq!(error.code(), None);
    assert_eq!(opened.sets(), ["relay-home"]);
    assert_eq!(opened.token("relay-home"), None, "token left behind");
    assert_eq!(opened.pipeline(), before, "relay entry left behind");
}

#[test]
fn a_failed_reconnect_keeps_the_relay_usable() {
    let opened = open();
    connect(&opened.host, "home", &uri("https://relay.home.ts.net")).unwrap();
    let before = opened.pipeline();
    fail_settings_writes(&opened);
    connect(&opened.host, "home", &uri("https://relay2.home.ts.net")).unwrap_err();
    // 다시 연결이면 토큰을 지우지 않는다 — 지우면 남은 설정이 토큰 없는 릴레이가 된다.
    assert!(opened.token("relay-home").is_some());
    assert_eq!(opened.pipeline(), before);
}

#[test]
fn disconnect_turns_integrated_off_and_removes_the_relay_and_its_token() {
    let opened = open();
    connect(&opened.host, "home", &uri("https://relay.home.ts.net")).unwrap();
    opened.write("pipeline.mode", json!("integrated"));
    let done = disconnect(&opened.host, "home").unwrap();
    assert!(done.token_deleted);
    assert!(done.written.is_some());
    let pipeline = opened.pipeline();
    assert_eq!(pipeline.get("relay"), None);
    assert!(
        pipeline
            .get("relays")
            .is_none_or(|r| r.as_object().is_some_and(|m| m.is_empty()))
    );
    assert_eq!(pipeline["mode"], "steps");
    assert_eq!(opened.token("relay-home"), None);

    // 설정에 없는 릴레이는 토큰만 지운다(없으면 `false`).
    let none = disconnect(&opened.host, "home").unwrap();
    assert!(!none.token_deleted);
    assert!(none.written.is_none());
    assert_eq!(
        disconnect(&opened.host, "Bad.Id").unwrap_err().code(),
        Some("relay_id")
    );
}

#[test]
fn disconnecting_a_relay_not_in_use_leaves_the_mode_and_the_relay_in_use() {
    let opened = open();
    connect(&opened.host, "home", &uri("https://relay.home.ts.net")).unwrap();
    connect(&opened.host, "office", &uri("https://relay.office.ts.net")).unwrap();
    opened.write("pipeline.mode", json!("integrated"));
    disconnect(&opened.host, "home").unwrap();
    let pipeline = opened.pipeline();
    assert_eq!(pipeline["mode"], "integrated");
    assert_eq!(pipeline["relay"], "office");
    assert!(pipeline["relays"].get("home").is_none());
    assert!(opened.token("relay-office").is_some());
}

#[test]
fn gateway_users_are_the_providers_keyed_by_the_relay_token() {
    let opened = open();
    connect(&opened.host, "home", &uri("https://relay.home.ts.net")).unwrap();
    opened.write(
        "stt.providers.remote",
        json!({ "type": "openai_compatible", "base_url": "https://relay.home.ts.net/v1", "model": "relay", "api_key": "keychain:relay-home" }),
    );
    opened.write("llm.providers.local.api_key", json!("keychain:relay-home"));
    let set = opened.host.stored_settings().unwrap().set;
    assert_eq!(
        gateway_users(&set, "home"),
        [("stt", "remote".to_owned()), ("llm", "local".to_owned())]
    );
    assert!(gateway_users(&set, "office").is_empty());
}
