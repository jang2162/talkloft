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
    /// 이 값을 넣는 `set` 은 거절한다.
    refused: Mutex<Option<String>>,
    /// 이 이름의 `get` 은 실패한다.
    locked: Mutex<Option<String>>,
    /// 이 이름의 `delete` 는 실패한다.
    undeletable: Mutex<Option<String>>,
    /// 지금까지의 `get`·`set`·`delete` 와 그 가운데 실패시킬 것.
    calls: Mutex<Vec<String>>,
    fault: Mutex<Option<Fault>>,
}

#[derive(Clone, Copy, Debug)]
enum Fault {
    /// 이 번째(0부터) 호출 하나만 실패한다.
    Only(usize),
    /// 이 번째부터 모두 실패한다(거기서 멈춘 것과 같다).
    From(usize),
}

impl Recording {
    fn refuse(&self, value: &str) {
        *self.refused.lock().unwrap() = Some(value.to_owned());
    }

    fn lock(&self, name: Option<&str>) {
        *self.locked.lock().unwrap() = name.map(str::to_owned);
    }

    /// 이제부터의 호출을 새로 세고 `fault` 를 건다.
    fn fail(&self, fault: Option<Fault>) {
        self.calls.lock().unwrap().clear();
        *self.fault.lock().unwrap() = fault;
    }

    fn call(&self, op: &str, name: &str) -> Result<(), StoreError> {
        let mut calls = self.calls.lock().unwrap();
        let at = calls.len();
        calls.push(format!("{op} {name}"));
        let failed = match *self.fault.lock().unwrap() {
            Some(Fault::Only(n)) => at == n,
            Some(Fault::From(n)) => at >= n,
            None => false,
        };
        if failed {
            return Err(StoreError::new("injected"));
        }
        Ok(())
    }
}

impl SecretStore for Recording {
    fn get(&self, name: &str) -> Result<Option<SecretString>, StoreError> {
        self.call("get", name)?;
        if self.locked.lock().unwrap().as_deref() == Some(name) {
            return Err(StoreError::new("locked"));
        }
        self.inner.get(name)
    }
    fn set(&self, name: &str, value: &SecretString) -> Result<(), StoreError> {
        use secrecy::ExposeSecret;
        self.call("set", name)?;
        if self.refused.lock().unwrap().as_deref() == Some(value.expose_secret()) {
            return Err(StoreError::new("refused"));
        }
        self.sets.lock().unwrap().push(name.to_owned());
        self.inner.set(name, value)
    }
    fn delete(&self, name: &str) -> Result<bool, StoreError> {
        self.call("delete", name)?;
        if self.undeletable.lock().unwrap().as_deref() == Some(name) {
            return Err(StoreError::new("undeletable"));
        }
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
    // 설정을 쓰기 전에는 토큰을 넣지 않는다.
    assert!(opened.sets().is_empty());
    assert_eq!(opened.token("relay-home"), None, "token left behind");
    assert_eq!(opened.pipeline(), before, "relay entry left behind");
}

#[test]
fn a_failed_reconnect_keeps_the_relay_usable() {
    let opened = open();
    connect(&opened.host, "home", &uri("https://relay.home.ts.net")).unwrap();
    put_old_token(&opened);
    let before = opened.pipeline();
    fail_settings_writes(&opened);
    connect(&opened.host, "home", &uri("https://relay2.home.ts.net")).unwrap_err();
    // 다시 연결이면 토큰을 지우지 않는다 — 지우면 남은 설정이 토큰 없는 릴레이가 된다.
    assert_eq!(opened.token("relay-home").as_deref(), Some(OLD_TOKEN));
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

const OLD_TOKEN: &str = "OldOldOldOldOldOldOld-CANARY_9999";

/// 설정 쓰기 직전과 직후에 「저장된 설정 + 지금 보안 저장소」로 앱이 토큰을 보낼 수 있는 `(주소, 토큰)` 을 적는다.
/// 그때 앱이 구성을 다시 만들거나 릴레이 토큰을 읽으면 그대로 나간다.
struct Watching<'a> {
    opened: &'a Opened,
    seen: Mutex<Vec<(String, String)>>,
    writes: Mutex<usize>,
    /// 이 번째부터의 쓰기는 실패한다.
    fail_from: Option<usize>,
}

impl<'a> Watching<'a> {
    fn new(opened: &'a Opened) -> Self {
        Self {
            opened,
            seen: Mutex::default(),
            writes: Mutex::default(),
            fail_from: None,
        }
    }

    /// 저장된 설정과 실행 중 구성(릴레이 토큰은 발화마다 이 구성의 주소로 새로 읽는다) 둘 다 본다.
    fn look(&self) {
        self.look_at(&self.opened.host.stored_settings().unwrap().set);
        self.look_at(self.opened.host.assembly().config());
    }

    fn look_at(&self, set: &talkloft_config::ConfigSet) {
        let mut targets: Vec<(Option<talkloft_config::SecretRef>, String)> = Vec::new();
        for relay in set.config.pipeline.relays.values() {
            targets.push((Some(relay.token.clone()), relay.base_url.clone()));
        }
        for p in set.config.stt.providers.values() {
            targets.push((p.api_key.clone(), p.base_url.clone().unwrap_or_default()));
        }
        for p in set.config.llm.providers.values() {
            targets.push((p.api_key.clone(), p.base_url.clone().unwrap_or_default()));
        }
        let mut seen = self.seen.lock().unwrap();
        for (reference, url) in targets {
            if let Some(talkloft_config::SecretRef::Keychain(name)) = reference
                && let Some(token) = self.opened.token(&name)
            {
                seen.push((url, token));
            }
        }
    }

    fn assert_never_sent(&self, host: &str, token: &str) {
        let seen = self.seen.lock().unwrap();
        assert!(
            !seen.iter().any(|(url, t)| url.contains(host) && t == token),
            "token visible to {host}"
        );
    }
}

impl RelaySettings for Watching<'_> {
    fn stored_settings(&self) -> Result<LoadedSettings, SettingsReadError> {
        self.opened.host.stored_settings()
    }
    fn write_settings(&self, edit: Edit) -> Result<SettingsWritten, SettingsWriteError> {
        let count = {
            let mut writes = self.writes.lock().unwrap();
            *writes += 1;
            *writes
        };
        self.look();
        if self.fail_from.is_some_and(|from| count >= from) {
            return Err(SettingsWriteError::NoDatabase);
        }
        let written = self.opened.host.write_settings(edit);
        self.look();
        written
    }
    fn secrets(&self) -> &Secrets {
        self.opened.host.secrets()
    }
}

/// 게이트웨이 제공자(stt·llm) 둘을 `base` 에 두고 `keychain:relay-home` 을 쓰게 한다.
fn gateway(opened: &Opened, base: &str) {
    opened.write(
        "stt.providers.remote",
        json!({ "type": "openai_compatible", "base_url": format!("{base}/v1"), "model": "relay", "api_key": "keychain:relay-home" }),
    );
    opened.write(
        "llm.providers.gate",
        json!({ "type": "openai_compatible", "base_url": format!("{base}/v1"), "model": "relay", "api_key": "keychain:relay-home" }),
    );
}

fn key_of_provider(opened: &Opened, role: &str, id: &str) -> Option<String> {
    let set = opened.host.stored_settings().unwrap().set;
    let key = match role {
        "stt" => set.config.stt.providers[id].api_key.clone(),
        _ => set.config.llm.providers[id].api_key.clone(),
    };
    key.map(|k| match k {
        talkloft_config::SecretRef::Keychain(name) => name,
        other => panic!("{other:?}"),
    })
}

fn put_old_token(opened: &Opened) {
    opened
        .store
        .inner
        .set("relay-home", &SecretString::from(OLD_TOKEN))
        .unwrap();
}

#[test]
fn a_new_token_is_not_sent_to_the_old_server() {
    // 토큰으로 잇기와 링크로 잇기 둘 다, 그리고 앞 릴레이 칸이 있거나(다시 연결) 없는(끊은 뒤) 때.
    for by_link in [false, true] {
        for existed in [false, true] {
            let opened = open();
            if existed {
                connect(&opened.host, "home", &uri("https://a.ts.net")).unwrap();
                put_old_token(&opened);
            }
            gateway(&opened, "https://a.ts.net");
            let watching = Watching::new(&opened);
            let connected = if by_link {
                connect(&watching, "home", &uri("https://b.ts.net")).unwrap()
            } else {
                connect_token(
                    &watching,
                    "home",
                    "https://b.ts.net",
                    SecretString::from(TOKEN),
                )
                .unwrap()
            };
            assert_eq!(
                connected.keys_removed,
                [("stt", "remote".to_owned()), ("llm", "gate".to_owned())],
                "{by_link} {existed}"
            );
            assert_eq!(key_of_provider(&opened, "stt", "remote"), None);
            assert_eq!(key_of_provider(&opened, "llm", "gate"), None);
            watching.assert_never_sent("a.ts.net", TOKEN);
            // 앞 서버의 토큰도 새 서버로 가지 않는다.
            watching.assert_never_sent("b.ts.net", OLD_TOKEN);
            assert_eq!(opened.token("relay-home").as_deref(), Some(TOKEN));
            assert_eq!(*watching.writes.lock().unwrap(), 1);
            assert!(!format!("{connected:?}").contains(TOKEN));
        }
    }
}

#[test]
fn a_gateway_on_the_same_server_keeps_its_key() {
    let opened = open();
    gateway(&opened, "https://B.ts.net.:443");
    let connected = connect_token(
        &opened.host,
        "home",
        "https://b.ts.net/",
        SecretString::from(TOKEN),
    )
    .unwrap();
    assert!(connected.keys_removed.is_empty(), "{connected:?}");
    assert_eq!(
        key_of_provider(&opened, "stt", "remote").as_deref(),
        Some("relay-home")
    );
}

#[test]
fn only_the_same_scheme_host_and_port_keeps_a_key() {
    for other in [
        "http://127.0.0.1:2",
        "https://127.0.0.1:1",
        "http://localhost:1",
    ] {
        let opened = open();
        gateway(&opened, other);
        let connected = connect_token(
            &opened.host,
            "home",
            "http://127.0.0.1:1",
            SecretString::from(TOKEN),
        )
        .unwrap();
        assert_eq!(connected.keys_removed.len(), 2, "{other}");
    }
    // 읽지 못하는 주소는 다른 서버로 본다.
    for unreadable in [
        "",
        "b.ts.net",
        "https://x@b.ts.net",
        "https://b.ts.net\\x",
        "https://b.ts.net:x",
    ] {
        assert_eq!(crate::secrets::origin(unreadable), None, "{unreadable}");
    }
    assert!(same_origin("HTTP://[::1]:80/a", "http://[::1]"));
}

/// 키를 남기는 제공자와 지울 제공자가 함께면, 새 토큰을 넣은 뒤 한 번 더 써서 앱이 남은 제공자를 키 있게 다시 만든다.
#[test]
fn a_kept_gateway_is_rebuilt_after_the_new_token_is_stored() {
    let opened = open();
    connect(&opened.host, "home", &uri("https://a.ts.net")).unwrap();
    opened.write(
        "stt.providers.remote",
        json!({ "type": "openai_compatible", "base_url": "https://b.ts.net/v1", "model": "relay", "api_key": "keychain:relay-home" }),
    );
    let watching = Watching::new(&opened);
    connect_token(
        &watching,
        "home",
        "https://b.ts.net",
        SecretString::from(TOKEN),
    )
    .unwrap();
    assert_eq!(*watching.writes.lock().unwrap(), 2);
    watching.assert_never_sent("a.ts.net", TOKEN);
}

#[test]
fn a_failed_write_puts_the_previous_token_back() {
    // 다시 연결(같은 서버·다른 서버)은 앞 토큰으로, 새 릴레이는 아무것도 남기지 않는다.
    for new_url in ["https://a.ts.net", "https://b.ts.net"] {
        let opened = open();
        connect(&opened.host, "home", &uri("https://a.ts.net")).unwrap();
        put_old_token(&opened);
        let before = opened.pipeline();
        fail_settings_writes(&opened);
        let error =
            connect_token(&opened.host, "home", new_url, SecretString::from(TOKEN)).unwrap_err();
        assert!(matches!(error, RelayLinkError::Write(_)), "{error:?}");
        assert_eq!(opened.token("relay-home").as_deref(), Some(OLD_TOKEN));
        assert_eq!(opened.pipeline(), before);

        let error =
            connect_token(&opened.host, "other", new_url, SecretString::from(TOKEN)).unwrap_err();
        assert!(matches!(error, RelayLinkError::Write(_)), "{error:?}");
        assert_eq!(opened.token("relay-other"), None);
    }
}

#[test]
fn a_token_that_cannot_be_put_back_is_reported_and_the_new_one_is_not_left() {
    let opened = open();
    connect(&opened.host, "home", &uri("https://a.ts.net")).unwrap();
    put_old_token(&opened);
    fail_settings_writes(&opened);
    opened.store.refuse(OLD_TOKEN);
    let error = connect_token(
        &opened.host,
        "home",
        "https://a.ts.net",
        SecretString::from(TOKEN),
    )
    .unwrap_err();
    assert!(matches!(error, RelayLinkError::Restore(_)), "{error:?}");
    assert_eq!(error.code(), None);
    let text = format!("{error:?} {error}");
    assert!(!text.contains(TOKEN) && !text.contains(OLD_TOKEN), "{text}");
    assert_eq!(opened.token("relay-home"), None);
}

#[test]
fn connecting_does_not_change_the_pipeline_mode() {
    let opened = open();
    opened.write("pipeline.mode", json!("steps"));
    connect_token(
        &opened.host,
        "home",
        "https://b.ts.net",
        SecretString::from(TOKEN),
    )
    .unwrap();
    assert_eq!(opened.pipeline()["mode"], "steps");
}

#[test]
fn disconnecting_sync_takes_the_shared_relay_with_it() {
    let opened = open();
    // 동기화에 연결하지 않았으면 같은 토큰이 없다.
    connect_token(
        &opened.host,
        "home",
        "https://b.ts.net",
        SecretString::from(TOKEN),
    )
    .unwrap();
    assert!(synced_relays(&opened.host).unwrap().is_empty());

    opened
        .store
        .inner
        .set(crate::sync::SYNC_TOKEN_SECRET, &SecretString::from(TOKEN))
        .unwrap();
    connect(&opened.host, "office", &uri("https://office.ts.net")).unwrap();
    put_named(&opened, "relay-office", OLD_TOKEN);
    connect_token(
        &opened.host,
        "home",
        "https://b.ts.net",
        SecretString::from(TOKEN),
    )
    .unwrap();
    opened.write("pipeline.mode", json!("integrated"));
    assert_eq!(synced_relays(&opened.host).unwrap(), ["home"]);
    assert_eq!(disconnect_synced(&opened.host).unwrap().relays, ["home"]);
    let pipeline = opened.pipeline();
    assert_eq!(pipeline["mode"], "steps");
    assert_eq!(pipeline.get("relay"), None);
    assert!(pipeline["relays"].get("home").is_none());
    assert!(pipeline["relays"]["office"].is_object());
    assert_eq!(opened.token("relay-home"), None);
    assert_eq!(opened.token("relay-office").as_deref(), Some(OLD_TOKEN));
}

#[test]
fn a_token_that_cannot_be_read_is_an_error_not_an_empty_list() {
    let opened = open();
    connect(&opened.host, "home", &uri("https://b.ts.net")).unwrap();
    for name in [crate::sync::SYNC_TOKEN_SECRET, "relay-home"] {
        put_named(&opened, crate::sync::SYNC_TOKEN_SECRET, TOKEN);
        opened.store.lock(Some(name));
        for result in [
            synced_relays(&opened.host),
            disconnect_synced(&opened.host).map(|done| done.relays),
        ] {
            assert!(
                matches!(result, Err(RelayLinkError::Secret(_))),
                "{name} {result:?}"
            );
        }
        opened.store.lock(None);
    }
    assert!(opened.pipeline()["relays"]["home"].is_object());
}

#[test]
fn disconnecting_only_the_relay_leaves_sync_connected() {
    let opened = open();
    put_named(&opened, crate::sync::SYNC_TOKEN_SECRET, TOKEN);
    connect_token(
        &opened.host,
        "home",
        "https://b.ts.net",
        SecretString::from(TOKEN),
    )
    .unwrap();
    disconnect(&opened.host, "home").unwrap();
    assert_eq!(opened.token("relay-home"), None);
    assert_eq!(
        opened.token(crate::sync::SYNC_TOKEN_SECRET).as_deref(),
        Some(TOKEN)
    );
}

fn put_named(opened: &Opened, name: &str, value: &str) {
    opened
        .store
        .inner
        .set(name, &SecretString::from(value))
        .unwrap();
}

/// 저장은 되지만 앱이 구성을 만들지 못하는 설정(검증은 지난다).
fn break_assembly(opened: &Opened) {
    opened.write("llm.providers.local.base_url", json!("not a url"));
}

fn connect_b(target: &impl RelaySettings) -> Result<Connected, RelayLinkError> {
    connect_token(
        target,
        "home",
        "https://b.ts.net",
        SecretString::from(TOKEN),
    )
}

#[test]
fn a_token_is_not_stored_while_the_app_still_runs_the_old_settings() {
    let opened = open();
    connect(&opened.host, "home", &uri("https://a.ts.net")).unwrap();
    gateway(&opened, "https://a.ts.net");
    break_assembly(&opened);
    let watching = Watching::new(&opened);
    // 다시 눌러도(저장된 설정은 이미 새 주소다) 같다.
    for removed in [2, 0] {
        let error = connect_b(&watching).unwrap_err();
        let RelayLinkError::NotApplied { keys_removed, .. } = &error else {
            panic!("{error:?}");
        };
        assert_eq!(keys_removed.len(), removed);
        assert_eq!(error.code(), Some("relay_not_applied"));
        assert!(matches!(
            &error,
            RelayLinkError::NotApplied { reason: Some(why), .. }
                if why.provider() == "local" && why.code() == "llm_provider"
        ));
        assert!(!format!("{error:?} {error}").contains(TOKEN));
        assert_eq!(opened.token("relay-home"), None);
    }
    watching.assert_never_sent("a.ts.net", TOKEN);
    opened.write(
        "llm.providers.local.base_url",
        json!("http://127.0.0.1:1/v1"),
    );
    connect_b(&watching).unwrap();
    watching.assert_never_sent("a.ts.net", TOKEN);
    assert_eq!(opened.token("relay-home").as_deref(), Some(TOKEN));
}

#[test]
fn an_unreadable_previous_token_does_not_block_reconnecting() {
    // 설정에 릴레이가 있을 때와, 읽지 못하는 항목만 남았을 때.
    for existed in [true, false] {
        let opened = open();
        if existed {
            connect(&opened.host, "home", &uri("https://a.ts.net")).unwrap();
        }
        put_old_token(&opened);
        opened.store.lock(Some("relay-home"));
        connect_b(&opened.host).unwrap();
        opened.store.lock(None);
        assert_eq!(opened.token("relay-home").as_deref(), Some(TOKEN));
    }
    let opened = open();
    connect(&opened.host, "home", &uri("https://a.ts.net")).unwrap();
    put_old_token(&opened);
    opened.store.lock(Some("relay-home"));
    fail_settings_writes(&opened);
    let error = connect_b(&opened.host).unwrap_err();
    assert!(matches!(error, RelayLinkError::Restore(_)), "{error:?}");
    opened.store.lock(None);
    assert_eq!(opened.token("relay-home"), None);
}

#[test]
fn a_token_that_cannot_be_stored_after_the_write_still_tells_which_keys_went() {
    let opened = open();
    gateway(&opened, "https://a.ts.net");
    opened.store.refuse(TOKEN);
    let error = connect_b(&opened.host).unwrap_err();
    let RelayLinkError::TokenNotStored { keys_removed, .. } = &error else {
        panic!("{error:?}");
    };
    assert_eq!(keys_removed.len(), 2);
    assert!(!format!("{error:?} {error}").contains(TOKEN));
    assert_eq!(opened.token("relay-home"), None);
    assert_eq!(opened.pipeline()["relay"], "home");
}

#[test]
fn a_failed_rebuild_write_still_leaves_the_relay_connected() {
    let opened = open();
    gateway(&opened, "https://b.ts.net");
    let mut watching = Watching::new(&opened);
    watching.fail_from = Some(2);
    let connected = connect_b(&watching).unwrap();
    assert!(connected.written.outcome.applied);
    assert_eq!(*watching.writes.lock().unwrap(), 2);
    assert_eq!(opened.token("relay-home").as_deref(), Some(TOKEN));
}

#[test]
fn a_blank_token_changes_nothing() {
    let opened = open();
    connect(&opened.host, "home", &uri("https://a.ts.net")).unwrap();
    let before = opened.pipeline();
    let error = connect_token(
        &opened.host,
        "home",
        "https://b.ts.net",
        SecretString::from("  "),
    )
    .unwrap_err();
    assert!(
        matches!(error, RelayLinkError::Secret(SecretError::EmptyKey)),
        "{error:?}"
    );
    assert_eq!(opened.token("relay-home").as_deref(), Some(TOKEN));
    assert_eq!(opened.pipeline(), before);
}

#[test]
fn a_cloud_provider_that_needs_the_token_is_named_and_nothing_changes() {
    let opened = open();
    connect(&opened.host, "home", &uri("https://a.ts.net")).unwrap();
    opened.write(
        "stt.providers.dg",
        json!({ "type": "deepgram", "api_key": "keychain:relay-home" }),
    );
    let before = opened.pipeline();
    let error = connect_b(&opened.host).unwrap_err();
    assert_eq!(error.code(), Some("relay_key_required"));
    assert_eq!(error.key_path(), "stt.providers.dg.api_key");
    assert!(error.to_string().contains("dg"), "{error}");
    assert_eq!(opened.token("relay-home").as_deref(), Some(TOKEN));
    assert_eq!(opened.pipeline(), before);
}

#[test]
fn a_disconnect_that_fails_halfway_can_be_run_again() {
    let opened = open();
    put_named(&opened, crate::sync::SYNC_TOKEN_SECRET, TOKEN);
    connect_b(&opened.host).unwrap();
    let before = opened.pipeline();

    *opened.store.undeletable.lock().unwrap() = Some("relay-home".to_owned());
    let error = disconnect_synced(&opened.host).unwrap_err();
    assert!(matches!(error, RelayLinkError::Secret(_)), "{error:?}");
    assert_eq!(opened.pipeline(), before);
    *opened.store.undeletable.lock().unwrap() = None;

    let mut watching = Watching::new(&opened);
    watching.fail_from = Some(1);
    let error = disconnect_synced(&watching).unwrap_err();
    assert!(matches!(error, RelayLinkError::Write(_)), "{error:?}");
    assert_eq!(opened.token("relay-home").as_deref(), Some(TOKEN));

    assert_eq!(disconnect_synced(&opened.host).unwrap().relays, ["home"]);
    assert_eq!(opened.token("relay-home"), None);
}

/// 토큰 없이 남은 같은 주소의 릴레이(앞 연결의 다시 시도)와 없는 릴레이는 다른 릴레이가 아니고, 주소나 토큰이 다르면
/// 다른 릴레이다. 토큰을 읽지 못하면 다르다고 본다.
#[test]
fn another_relay_means_another_origin_or_another_token() {
    let other = |opened: &Opened| {
        let set = opened.host.stored_settings().unwrap().set;
        let token = SecretString::from(TOKEN);
        replaces_other(&opened.host, &set, "home", "https://b.ts.net", &token)
    };
    assert!(!other(&open()));
    for (address, token, delete, expected) in [
        ("https://b.ts.net", TOKEN, false, false),
        ("https://b.ts.net", TOKEN, true, false),
        ("https://b.ts.net", OLD_TOKEN, false, true),
        ("https://a.ts.net", TOKEN, true, true),
    ] {
        let opened = open();
        connect_token(&opened.host, "home", address, SecretString::from(token)).unwrap();
        if delete {
            opened.host.secrets().delete_api_key("relay-home").unwrap();
        }
        assert_eq!(other(&opened), expected, "{address} delete={delete}");
    }
    let opened = open();
    connect(&opened.host, "home", &uri("https://b.ts.net")).unwrap();
    *opened.store.locked.lock().unwrap() = Some("relay-home".to_owned());
    assert!(other(&opened));
}

#[test]
fn a_half_done_release_reports_only_what_it_removed() {
    let opened = open();
    put_named(&opened, crate::sync::SYNC_TOKEN_SECRET, TOKEN);
    for id in ["home", "office"] {
        connect_token(
            &opened.host,
            id,
            "https://b.ts.net",
            SecretString::from(TOKEN),
        )
        .unwrap();
    }
    for id in ["home", "office"] {
        opened.write(
            &format!("stt.providers.on_{id}"),
            json!({ "type": "openai_compatible", "base_url": "https://b.ts.net", "model": "m", "api_key": format!("keychain:relay-{id}") }),
        );
    }
    let mut watching = Watching::new(&opened);
    watching.fail_from = Some(2);
    let failed = release_synced(&watching).unwrap_err();
    assert!(matches!(failed.error, RelayLinkError::Write(_)));
    assert_eq!(failed.released, ["home"]);
    assert_eq!(failed.keyless_providers, ["on_home"]);
    assert_eq!(release_synced(&opened.host).unwrap().relays, ["office"]);
}

// ---- 토큰을 받은 서버에 묶기(D-93) ----

const A: &str = "https://a.ts.net";
const B: &str = "https://b.ts.net";

fn key(opened: &Opened, name: &str, destination: &str) -> Result<String, SecretError> {
    use secrecy::ExposeSecret;
    opened
        .host
        .secrets()
        .resolve(
            &talkloft_config::SecretRef::Keychain(name.to_owned()),
            destination,
        )
        .map(|k| k.expose_secret().to_owned())
}

fn connect_to(
    target: &impl RelaySettings,
    url: &str,
    token: &str,
) -> Result<Connected, RelayLinkError> {
    connect_token(target, "home", url, SecretString::from(token))
}

fn record(opened: &Opened, name: &str) -> Option<String> {
    use secrecy::ExposeSecret;
    opened
        .store
        .inner
        .get(name)
        .unwrap()
        .map(|v| v.expose_secret().to_owned())
}

#[test]
fn a_connected_token_goes_only_to_the_server_it_came_from() {
    let opened = open();
    connect_to(&opened.host, A, TOKEN).unwrap();
    assert_eq!(
        key(&opened, "relay-home", "https://A.ts.net.:443/v1").unwrap(),
        TOKEN
    );
    for elsewhere in [
        B,
        "http://a.ts.net",
        "https://a.ts.net:8443",
        "",
        "a.ts.net",
    ] {
        let error = key(&opened, "relay-home", elsewhere).unwrap_err();
        assert!(
            matches!(error, SecretError::OtherServer { .. }),
            "{elsewhere} {error:?}"
        );
        assert!(!error.is_missing());
        let text = format!("{error} {error:?}");
        assert!(!text.contains(TOKEN) && !text.contains("ts.net"), "{text}");
    }
    // 기록에는 토큰 값이 없다.
    assert!(
        !record(&opened, "relay_origin.home")
            .unwrap()
            .contains(TOKEN)
    );
    // 순서는 기록 → 토큰이다.
    assert_eq!(opened.sets(), ["relay_origin.home", "relay-home"]);
}

/// 기록이 없는 토큰(앞 판, API 키 화면)과, 토큰만 바뀌어 지문이 다른 토큰은 지금처럼 준다.
#[test]
fn a_token_without_a_matching_record_is_an_old_token() {
    let opened = open();
    put_named(&opened, "relay-home", OLD_TOKEN);
    assert_eq!(key(&opened, "relay-home", B).unwrap(), OLD_TOKEN);

    connect_to(&opened.host, A, TOKEN).unwrap();
    put_named(&opened, "relay-home", OLD_TOKEN);
    assert_eq!(key(&opened, "relay-home", B).unwrap(), OLD_TOKEN);
}

#[test]
fn a_record_that_cannot_be_read_gives_no_token() {
    let opened = open();
    connect_to(&opened.host, A, TOKEN).unwrap();
    for unknown in ["", "not json", "{\"v\":2}", "{\"v\":1,\"origin\":\"x\"}"] {
        put_named(&opened, "relay_origin.home", unknown);
        let error = key(&opened, "relay-home", A).unwrap_err();
        assert!(
            matches!(error, SecretError::Store { .. }),
            "{unknown} {error:?}"
        );
        assert!(!error.is_missing());
        assert!(!format!("{error} {error:?}").contains(TOKEN));
    }
    opened.store.lock(Some("relay_origin.home"));
    assert!(matches!(
        key(&opened, "relay-home", A),
        Err(SecretError::Store { .. })
    ));
}

#[test]
fn a_failed_reconnect_keeps_the_previous_token_bound_to_the_previous_server() {
    let opened = open();
    connect_to(&opened.host, A, TOKEN).unwrap();
    fail_settings_writes(&opened);
    connect_to(&opened.host, B, OLD_TOKEN).unwrap_err();
    assert_eq!(key(&opened, "relay-home", A).unwrap(), TOKEN);
    assert!(matches!(
        key(&opened, "relay-home", B),
        Err(SecretError::OtherServer { .. })
    ));
}

#[test]
fn reconnecting_moves_the_binding() {
    let opened = open();
    connect_to(&opened.host, A, TOKEN).unwrap();
    connect_to(&opened.host, B, TOKEN).unwrap();
    assert_eq!(key(&opened, "relay-home", B).unwrap(), TOKEN);
    assert!(matches!(
        key(&opened, "relay-home", A),
        Err(SecretError::OtherServer { .. })
    ));
}

/// 연결의 저장소 호출을 하나씩 실패시키고, 거기서 멈춘 것처럼 뒤를 모두 실패시켜도, 동기화 토큰이 기록 없이 남지 않는다.
#[test]
fn no_store_failure_leaves_the_sync_token_unbound() {
    let mut stops = std::collections::BTreeSet::new();
    for connected_before in [false, true] {
        for from in [false, true] {
            for at in 0.. {
                let opened = open();
                gateway(&opened, B);
                if connected_before {
                    connect_to(&opened.host, A, OLD_TOKEN).unwrap();
                    gateway(&opened, B);
                }
                let fault = if from {
                    Fault::From(at)
                } else {
                    Fault::Only(at)
                };
                opened.store.fail(Some(fault));
                let result = connect_to(&opened.host, B, TOKEN);
                let calls = opened.store.calls.lock().unwrap().clone();
                opened.store.fail(None);
                let Some(call) = calls.get(at) else { break };

                let stored = opened.token("relay-home");
                if stored.as_deref() == Some(TOKEN) {
                    assert!(
                        matches!(
                            key(&opened, "relay-home", A),
                            Err(SecretError::OtherServer { .. })
                        ),
                        "{connected_before} {from} {at} {call}"
                    );
                }
                stops.insert(format!(
                    "{connected_before} {from} {at:02} {call}: ok={} token={}",
                    result.is_ok(),
                    match stored.as_deref() {
                        Some(TOKEN) => "new",
                        Some(_) => "old",
                        None => "none",
                    }
                ));
            }
        }
    }
    println!("{}", stops.into_iter().collect::<Vec<_>>().join("\n"));
}

#[test]
fn disconnecting_removes_the_record_and_only_warns_when_it_cannot() {
    let opened = open();
    connect_to(&opened.host, A, TOKEN).unwrap();
    disconnect(&opened.host, "home").unwrap();
    assert_eq!(record(&opened, "relay_origin.home"), None);

    connect_to(&opened.host, A, TOKEN).unwrap();
    *opened.store.undeletable.lock().unwrap() = Some("relay_origin.home".to_owned());
    let done = disconnect(&opened.host, "home").unwrap();
    assert!(done.token_deleted);
    assert_eq!(opened.token("relay-home"), None);
    assert!(opened.pipeline()["relays"].get("home").is_none());
}

/// 설정 쓰기에 실패한 끊기는 토큰도 기록도 남긴다.
#[test]
fn a_failed_disconnect_keeps_the_binding() {
    let opened = open();
    connect_to(&opened.host, A, TOKEN).unwrap();
    fail_settings_writes(&opened);
    disconnect(&opened.host, "home").unwrap_err();
    assert_eq!(key(&opened, "relay-home", A).unwrap(), TOKEN);
    assert!(matches!(
        key(&opened, "relay-home", B),
        Err(SecretError::OtherServer { .. })
    ));
}

/// 설정에 없는 릴레이의 사본(제공자나 다른 릴레이 칸이 가리키는 것, `home`)도 동기화를 끊을 때 지운다(D-93 결정 5).
#[test]
fn disconnecting_sync_also_removes_copies_the_settings_no_longer_list() {
    let opened = open();
    put_named(&opened, crate::sync::SYNC_TOKEN_SECRET, TOKEN);
    opened.write(
        "stt.providers.remote",
        json!({ "type": "openai_compatible", "base_url": A, "model": "m", "api_key": "keychain:relay-Gone.x" }),
    );
    opened.write(
        "pipeline.relays.work",
        json!({ "base_url": A, "token": "keychain:relay-old" }),
    );
    for name in ["relay-Gone.x", "relay-old", "relay-home", "relay-unrelated"] {
        put_named(&opened, name, TOKEN);
    }
    put_named(&opened, "relay_origin.home", "{}");
    // 화면의 목록에는 설정에 있는 릴레이만 나온다.
    assert!(synced_relays(&opened.host).unwrap().is_empty());

    let watching = Watching::new(&opened);
    let done = disconnect_synced(&watching).unwrap();
    assert!(done.relays.is_empty());
    // 지운 것이 있으면 부른 쪽이 키를 다시 읽고, 키를 잃은 제공자를 알린다.
    assert!(done.removed_copies);
    assert_eq!(done.keyless_providers, ["remote"]);
    assert_eq!(*watching.writes.lock().unwrap(), 0);
    let again = disconnect_synced(&opened.host).unwrap();
    assert!(!again.removed_copies && again.keyless_providers.is_empty());
    for name in ["relay-Gone.x", "relay-old", "relay-home"] {
        assert_eq!(opened.token(name), None, "{name}");
    }
    assert_eq!(record(&opened, "relay_origin.home"), None);
    assert!(opened.token("relay-unrelated").is_some());
}

/// 설정에 없는 사본을 읽거나 지우지 못해도 끊기는 막히지 않는다.
#[test]
fn a_leftover_copy_that_cannot_be_removed_does_not_block_disconnecting() {
    let opened = open();
    put_named(&opened, crate::sync::SYNC_TOKEN_SECRET, TOKEN);
    put_named(&opened, "relay-home", TOKEN);
    opened.store.lock(Some("relay-home"));
    disconnect_synced(&opened.host).unwrap();
    opened.store.lock(None);
    *opened.store.undeletable.lock().unwrap() = Some("relay-home".to_owned());
    disconnect_synced(&opened.host).unwrap();
}

#[test]
fn the_key_list_shows_which_provider_points_away_from_the_token_server() {
    let opened = open();
    connect_to(&opened.host, A, TOKEN).unwrap();
    gateway(&opened, A);
    opened.write("llm.providers.gate.base_url", json!(B));
    opened.write("llm.chain", json!(["gate"]));
    opened.write("stt.remote", json!("remote"));
    let set = opened.host.stored_settings().unwrap().set;
    let listed = crate::secrets::api_key_status(&set, opened.host.secrets());
    let status: Vec<_> = listed
        .iter()
        .filter(|k| k.reference == talkloft_config::SecretRef::Keychain("relay-home".into()))
        .collect();
    assert_eq!(status.len(), 1, "{listed:?}");
    assert!(
        matches!(status[0].state, Err(SecretError::OtherServer { .. })),
        "{status:?}"
    );
    assert_eq!(status[0].providers, ["gate", "remote"]);
    assert_eq!(status[0].other_server, ["gate"]);
}

/// 기록·지문·주소·토큰은 로그에 나가지 않는다.
#[test]
fn the_binding_never_reaches_the_log() {
    talkloft_core::test_support::run_log_child(
        "relay::link::tests::the_binding_never_reaches_the_log_child",
    );
}

#[test]
#[ignore = "자식 프로세스 전용: the_binding_never_reaches_the_log 가 띄운다"]
fn the_binding_never_reaches_the_log_child() {
    let Some(logs) = talkloft_core::test_support::capture_logs() else {
        return;
    };
    let opened = open();
    connect_to(&opened.host, "https://CANARY-host.ts.net", TOKEN).unwrap();
    gateway(&opened, "https://CANARY-other.ts.net");
    opened.write("llm.chain", json!(["gate"]));
    opened.write("stt.remote", json!("remote"));
    let set = opened.host.stored_settings().unwrap().set;
    crate::secrets::api_key_status(&set, opened.host.secrets());
    let fingerprint: Value =
        serde_json::from_str(&record(&opened, "relay_origin.home").unwrap()).unwrap();
    let fingerprint = fingerprint["token_sha256"].as_str().unwrap().to_owned();
    *opened.store.undeletable.lock().unwrap() = Some("relay_origin.home".to_owned());
    disconnect(&opened.host, "home").unwrap();

    let lines = logs.take();
    assert!(
        lines.iter().any(|l| l.contains("relay disconnected")),
        "{lines:?}"
    );
    assert!(
        lines.iter().any(|l| l.contains("has no API key")),
        "{lines:?}"
    );
    for secret in [
        TOKEN,
        fingerprint.as_str(),
        "CANARY-host",
        "canary-host",
        "canary-other",
        "CANARY-other",
    ] {
        assert!(lines.iter().all(|l| !l.contains(secret)), "{secret}");
    }
}

// ---- 「쓰는 중」의 판정과 끊기 앞 알림 ----

/// 토큰·기록·주소가 모두 맞을 때만 「동기화 서버의 릴레이를 쓰는 중」이다. 그 밖은 화면이 다시 연결하는 단추를 보인다.
#[test]
fn the_sync_relay_is_in_use_only_when_its_token_can_be_sent_there() {
    let opened = open();
    let device = SecretString::from(TOKEN);
    let in_use = |server: &str| {
        let set = opened.host.stored_settings().unwrap().set;
        sync_relay_in_use(opened.host.secrets(), &set, server, &device)
    };
    assert!(!in_use(A));
    connect_to(&opened.host, A, TOKEN).unwrap();
    assert!(in_use(A) && in_use("https://A.ts.net:443/"));
    assert!(!in_use(B));

    // 릴레이 주소만 옛 서버로 돌아갔다(가져오기 되돌리기).
    opened.write("pipeline.relays.home.base_url", json!(B));
    assert!(!in_use(A) && !in_use(B));
    connect_to(&opened.host, A, TOKEN).unwrap();
    assert!(in_use(A));

    // 읽지 못하는 기록, 읽지 못하는 토큰.
    put_named(&opened, "relay_origin.home", "not json");
    assert!(!in_use(A));
    connect_to(&opened.host, A, TOKEN).unwrap();
    assert!(in_use(A));
    opened.store.lock(Some("relay-home"));
    assert!(!in_use(A));
    opened.store.lock(None);

    // 다른 토큰.
    connect_to(&opened.host, A, "another").unwrap();
    assert!(!in_use(A));
}

/// 끊으면 릴레이 토큰을 키로 쓰던 제공자가 키를 잃는다. 끊기 전에도, 끊은 뒤에도 이름을 알린다.
#[test]
fn disconnecting_sync_names_the_gateway_providers_before_and_after() {
    let opened = open();
    put_named(&opened, crate::sync::SYNC_TOKEN_SECRET, TOKEN);
    connect_to(&opened.host, A, TOKEN).unwrap();
    gateway(&opened, A);

    let preview = release_preview(&opened.host).unwrap();
    assert_eq!(preview.relays, ["home"]);
    assert_eq!(preview.keyless_providers, ["gate", "remote"]);
    assert!(opened.token("relay-home").is_some());

    let done = disconnect_synced(&opened.host).unwrap();
    assert_eq!(done.keyless_providers, ["gate", "remote"]);
    assert!(!done.removed_copies);
}
