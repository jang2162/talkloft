//! 키·봉투·보류·몫 켜고 끄기 단위 시험. 세 기기 흉내는 `tests/three_devices.rs`.

use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use talkloft_store::{
    DeviceId, SensitiveText, SettingsRow, SettingsStore, SettingsTable, SettingsWrite, UnixMillis,
};
use talkloft_sync_proto::WrappedKey;

use super::*;
use crate::envelope::{OpenError, Opened, open, row_id, seal, seal_raw};
use crate::wire::decode;

struct Counter(u64);

impl RandomSource for Counter {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), RandomUnavailable> {
        for b in out {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            *b = (self.0 >> 56) as u8;
        }
        Ok(())
    }
}

struct Fixed(i64);

impl Clock for Fixed {
    fn now(&self) -> UnixMillis {
        UnixMillis(self.0)
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(out) => out,
        Poll::Pending => panic!("memory transport completes immediately"),
    }
}

fn dev(n: u128) -> DeviceId {
    DeviceId::from_ulid(n.into())
}

fn key() -> SyncKey {
    SyncKey::generate(&mut Counter(1)).unwrap()
}

const FAST: RecoveryParams = RecoveryParams {
    memory_kib: 64,
    iterations: 1,
    parallelism: 1,
};

fn term(key: &str, at: i64) -> SettingsRow {
    SettingsRow {
        table: SettingsTable::VocabularyTerm,
        key: key.to_owned(),
        device_id: dev(1),
        created_at: UnixMillis(at),
        updated_at: UnixMillis(at),
        updated_by: dev(1),
        deleted_at: None,
        position: Some("V".to_owned()),
        body: None,
    }
}

// --- 키 ---

#[test]
fn subkeys_are_deterministic_and_separate() {
    let k = key();
    let (a, b) = (k.derive(), k.derive());
    assert_eq!(a.enc, b.enc);
    assert_eq!(a.mac, b.mac);
    assert_ne!(a.enc, a.mac);
    assert_ne!(&a.enc, k.expose_bytes());
    let other = SyncKey::generate(&mut Counter(2)).unwrap();
    assert_ne!(other.derive().enc, a.enc);
}

#[test]
fn debug_never_shows_key_bytes() {
    let k = SyncKey::from_bytes(1, [0xAB; 32]);
    let text = format!("{k:?} {:?}", k.derive());
    assert!(
        !text.contains("171") && !text.to_lowercase().contains("ab, "),
        "{text}"
    );
    assert!(text.contains("version"));
}

#[test]
fn recovery_wrap_round_trips_and_refuses_the_wrong_passphrase_or_account() {
    let k = key();
    let wrapped =
        wrap_key_with(&k, "correct horse battery", "acct", FAST, &mut Counter(3)).unwrap();
    assert_eq!(wrapped.kdf, "argon2id");
    assert_eq!((wrapped.memory_kib, wrapped.iterations), (64, 1));
    let opened = unwrap_key(&wrapped, "correct horse battery", "acct").unwrap();
    assert_eq!(opened.expose_bytes(), k.expose_bytes());
    assert_eq!(opened.version(), 1);
    assert!(matches!(
        unwrap_key(&wrapped, "correct horse batterx", "acct"),
        Err(RecoveryError::WrongPassphrase)
    ));
    assert!(matches!(
        unwrap_key(&wrapped, "correct horse battery", "other"),
        Err(RecoveryError::WrongPassphrase)
    ));
    let mut bumped = wrapped.clone();
    bumped.key_version = 2;
    assert!(matches!(
        unwrap_key(&bumped, "correct horse battery", "acct"),
        Err(RecoveryError::WrongPassphrase)
    ));
}

#[test]
fn recovery_passphrase_has_a_minimum_length_and_is_normalized() {
    let k = key();
    let short = "가".repeat(MIN_PASSPHRASE_CHARS - 1);
    assert!(matches!(
        wrap_key_with(&k, &short, "acct", FAST, &mut Counter(4)),
        Err(RecoveryError::PassphraseTooShort)
    ));
    // 「한글 복구 암호문구입니다」를 NFC 로 감싸고 NFD(자모 분리)로 연다.
    let nfc = "한글 복구 암호문구입니다";
    let nfd: String = unicode_normalization::UnicodeNormalization::nfd(nfc).collect();
    assert_ne!(nfc, nfd);
    let wrapped = wrap_key_with(&k, nfc, "acct", FAST, &mut Counter(5)).unwrap();
    assert_eq!(
        unwrap_key(&wrapped, &nfd, "acct").unwrap().expose_bytes(),
        k.expose_bytes()
    );
}

#[test]
fn recommended_params_are_argon2id_64_mib_3_passes() {
    assert_eq!(
        RecoveryParams::RECOMMENDED,
        RecoveryParams {
            memory_kib: 65_536,
            iterations: 3,
            parallelism: 1
        }
    );
    assert_eq!(MIN_PASSPHRASE_CHARS, 12);
}

#[test]
fn unwrap_refuses_parameters_that_would_stall_the_device() {
    let wrapped = WrappedKey {
        format: 1,
        key_version: 1,
        kdf: "argon2id".into(),
        memory_kib: 4 * 1024 * 1024,
        iterations: 1,
        parallelism: 1,
        salt: String::new(),
        nonce: String::new(),
        ciphertext: String::new(),
    };
    assert!(matches!(
        unwrap_key(&wrapped, "correct horse battery", "acct"),
        Err(RecoveryError::Unsupported(_))
    ));
}

// --- 봉투 ---

#[test]
fn envelope_round_trips_and_hides_the_natural_key() {
    let keys = key().derive();
    let mut row = term("Kubernetes", 1_000);
    row.deleted_at = Some(UnixMillis(1_000));
    let envelope = seal(&keys, "acct", &row, &mut Counter(6)).unwrap();
    assert_eq!(envelope.collection, "vocabulary_term");
    assert!(!envelope.row_id.contains("Kubernetes"));
    let bytes = decode(&envelope.ciphertext).unwrap();
    assert!(!bytes.windows(10).any(|w| w == b"Kubernetes"));
    assert_eq!(open(&keys, "acct", &envelope).unwrap(), Opened::Row(row));
}

#[test]
fn row_id_is_the_same_on_every_device_and_depends_on_collection() {
    let a = key().derive();
    let b = key().derive();
    assert_eq!(row_id(&a, "profile", "work"), row_id(&b, "profile", "work"));
    assert_ne!(
        row_id(&a, "profile", "work"),
        row_id(&a, "replacement", "work")
    );
    // 칸 경계가 섞이지 않는다.
    assert_ne!(row_id(&a, "ab", "c"), row_id(&a, "a", "bc"));
    let other = SyncKey::generate(&mut Counter(9)).unwrap().derive();
    assert_ne!(
        row_id(&a, "profile", "work"),
        row_id(&other, "profile", "work")
    );
}

#[test]
fn moved_or_tampered_envelopes_do_not_open() {
    let keys = key().derive();
    let envelope = seal(&keys, "acct", &term("React", 1), &mut Counter(7)).unwrap();
    let other_row = seal(&keys, "acct", &term("Vue", 1), &mut Counter(8)).unwrap();

    let mut moved = envelope.clone();
    moved.row_id = other_row.row_id.clone();
    assert!(matches!(
        open(&keys, "acct", &moved),
        Err(OpenError::Undecryptable)
    ));

    let mut recollected = envelope.clone();
    recollected.collection = "replacement".into();
    assert!(matches!(
        open(&keys, "acct", &recollected),
        Err(OpenError::Undecryptable)
    ));

    assert!(matches!(
        open(&keys, "other", &envelope),
        Err(OpenError::Undecryptable)
    ));

    let mut flipped = envelope.clone();
    let mut bytes = decode(&flipped.ciphertext).unwrap();
    bytes[0] ^= 1;
    flipped.ciphertext = crate::wire::encode(&bytes);
    assert!(matches!(
        open(&keys, "acct", &flipped),
        Err(OpenError::Undecryptable)
    ));

    let wrong_key = SyncKey::generate(&mut Counter(10)).unwrap().derive();
    assert!(matches!(
        open(&wrong_key, "acct", &envelope),
        Err(OpenError::Undecryptable)
    ));

    let mut next_version = envelope;
    next_version.key_version = 2;
    assert!(matches!(
        open(&keys, "acct", &next_version),
        Err(OpenError::KeyVersion { found: 2, have: 1 })
    ));
}

#[test]
fn content_that_does_not_match_its_row_name_is_refused() {
    let keys = key().derive();
    // 키를 가진 쪽이 Vue 의 평문을 React 의 행 이름으로 잠갔다.
    let id = row_id(&keys, "vocabulary_term", "React");
    let plain = serde_json::json!({
        "collection": "vocabulary_term", "key": "Vue", "updated_at": 1,
        "updated_by": dev(1).to_string(), "deleted_at": null, "position": "V", "body": null,
        "schema": talkloft_store::SETTINGS_SCHEMA_VERSION
    });
    let envelope = seal_raw(&keys, "acct", "vocabulary_term", &id, &plain, [1; 24]);
    assert!(matches!(
        open(&keys, "acct", &envelope),
        Err(OpenError::Malformed(_))
    ));

    // 테이블에 없는 열(용어의 body)도 거부한다.
    let id = row_id(&keys, "vocabulary_term", "Vue");
    let mut with_body = plain.clone();
    with_body["body"] = "{}".into();
    let envelope = seal_raw(&keys, "acct", "vocabulary_term", &id, &with_body, [2; 24]);
    assert!(matches!(
        open(&keys, "acct", &envelope),
        Err(OpenError::Malformed(_))
    ));
}

#[test]
fn newer_schema_rows_are_not_read() {
    let keys = key().derive();
    let id = row_id(&keys, "profile", "work");
    // 더 새 판은 모양이 달라도(모르는 칸) 판만 보고 멈춘다.
    let plain =
        serde_json::json!({"schema": talkloft_store::SETTINGS_SCHEMA_VERSION + 1, "shape": "new"});
    let envelope = seal_raw(&keys, "acct", "profile", &id, &plain, [3; 24]);
    assert_eq!(
        open(&keys, "acct", &envelope).unwrap(),
        Opened::NewerSchema {
            found: talkloft_store::SETTINGS_SCHEMA_VERSION + 1
        }
    );
}

#[test]
fn unknown_collections_are_skipped() {
    let keys = key().derive();
    let id = row_id(&keys, "utterance", "01H");
    let plain = serde_json::json!({
        "collection": "utterance", "key": "01H", "updated_at": 1,
        "updated_by": dev(1).to_string(), "deleted_at": null, "position": null, "body": "{}",
        "schema": talkloft_store::SETTINGS_SCHEMA_VERSION
    });
    let envelope = seal_raw(&keys, "acct", "utterance", &id, &plain, [4; 24]);
    assert_eq!(
        open(&keys, "acct", &envelope).unwrap(),
        Opened::UnknownCollection("utterance".into())
    );
}

// --- 클라이언트: 보류, 몫 켜고 끄기 ---

struct Rig {
    _dir: tempfile::TempDir,
    store: SettingsStore,
    client: SyncClient<Counter, Fixed>,
    transport: MemoryTransport,
    device: DeviceId,
}

fn rig(server: &MemoryServer, n: u128) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SettingsStore::open(SettingsStore::path_in(dir.path())).unwrap();
    let device = dev(n);
    connect(&mut store, "memory://", "acct", device, UnixMillis(1)).unwrap();
    Rig {
        _dir: dir,
        store,
        client: SyncClient::new(key().derive(), device, Counter(n as u64 + 100), Fixed(1)),
        transport: server.transport(),
        device,
    }
}

impl Rig {
    fn edit(
        &mut self,
        at: i64,
        f: impl FnOnce(&mut SettingsWrite<'_>) -> talkloft_store::Result<bool>,
    ) {
        self.store.write_at(self.device, UnixMillis(at), f).unwrap();
    }

    fn sync_with(&mut self, gate: &mut impl ApplyGate) -> SyncReport {
        block_on(
            self.client
                .sync_now(&mut self.store, &mut self.transport, gate),
        )
        .unwrap()
    }

    fn sync(&mut self) -> SyncReport {
        self.sync_with(&mut AcceptAll)
    }

    fn has(&self, table: SettingsTable, key: &str) -> bool {
        self.store
            .rows(table)
            .unwrap()
            .iter()
            .any(|r| r.key == key && r.deleted_at.is_none())
    }

    fn pull_seq(&self) -> u64 {
        self.store.sync_connection().unwrap().unwrap().pull_seq
    }
}

#[test]
fn newer_schema_row_holds_its_scope_and_keeps_pulling_it() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    let mut b = rig(&server, 2);
    a.edit(10, |w| w.put_vocabulary_term("React", "V"));
    a.edit(10, |w| w.put_profile("work", "V", "{}"));
    a.sync();

    // 더 새 판 앱이 프로필 하나를 올렸다.
    let keys = key().derive();
    let id = row_id(&keys, "profile", "home");
    let plain = serde_json::json!({"schema": talkloft_store::SETTINGS_SCHEMA_VERSION + 1});
    server.replace(
        &id,
        seal_raw(&keys, "acct", "profile", &id, &plain, [5; 24]),
    );
    let newer_seq = server.last_seq();

    let report = b.sync();
    assert_eq!(
        report.pulls[0].held.get(&Scope::Profiles),
        Some(&HoldReason::NewerSchema {
            found: talkloft_store::SETTINGS_SCHEMA_VERSION + 1,
            supported: talkloft_store::SETTINGS_SCHEMA_VERSION
        })
    );
    // 사전은 받고, 프로필 몫은 하나도 얹지 않는다(몫 단위 보류).
    assert!(b.has(SettingsTable::VocabularyTerm, "React"));
    assert!(!b.has(SettingsTable::Profile, "work"));
    // 받은 순번은 보류된 몫의 가장 이른 행 앞이다 — 다음 풀이 다시 받는다.
    assert!(b.pull_seq() < newer_seq);
    let scope = b
        .store
        .sync_scopes()
        .unwrap()
        .into_iter()
        .find(|s| s.scope == "profiles")
        .unwrap();
    assert!(scope.held_reason.unwrap().contains("newer_schema"));

    // 보류된 몫의 이 기기 변경은 올리지 않는다(올리면 옛 판으로 덮는다).
    b.edit(20, |w| w.put_profile("mine", "V", "{}"));
    let before = server.rows().len();
    b.sync();
    assert_eq!(server.rows().len(), before);
}

struct Refuse(bool);

impl ApplyGate for Refuse {
    fn check(&mut self, scope: Scope, _write: &SettingsWrite<'_>) -> Result<(), String> {
        if self.0 && scope == Scope::Profiles {
            Err("stt provider `cloud` does not exist on this device".into())
        } else {
            Ok(())
        }
    }
}

#[test]
fn gate_refusal_rolls_back_the_scope_and_a_later_pass_applies_it() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    let mut b = rig(&server, 2);
    a.edit(10, |w| w.put_profile("work", "V", r#"{"stt":"cloud"}"#));
    a.edit(10, |w| w.put_vocabulary_term("React", "V"));
    a.sync();

    let report = b.sync_with(&mut Refuse(true));
    assert!(matches!(
        report.pulls[0].held.get(&Scope::Profiles),
        Some(HoldReason::Rejected { message }) if message.contains("cloud")
    ));
    assert!(
        !b.has(SettingsTable::Profile, "work"),
        "refused scope is rolled back"
    );
    assert!(b.has(SettingsTable::VocabularyTerm, "React"));

    // 사람이 이 기기에서 고친 뒤(제공자 추가) 다음 동기화가 다시 얹는다.
    let report = b.sync_with(&mut Refuse(false));
    assert!(report.pulls[0].held.is_empty());
    assert!(b.has(SettingsTable::Profile, "work"));
    let scope = b
        .store
        .sync_scopes()
        .unwrap()
        .into_iter()
        .find(|s| s.scope == "profiles")
        .unwrap();
    assert_eq!(scope.held_reason, None);
    assert_eq!(b.pull_seq(), server.last_seq());
}

#[test]
fn disabled_scope_is_neither_pushed_nor_applied_and_enabling_refetches_it() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    let mut b = rig(&server, 2);
    set_scope_enabled(&mut a.store, a.device, Scope::Prompts, false, UnixMillis(1)).unwrap();
    a.edit(10, |w| w.put_document("prompt_rules", r#""a""#));
    a.sync();
    assert!(server.rows().is_empty(), "disabled scope is not pushed");
    set_scope_enabled(&mut a.store, a.device, Scope::Prompts, true, UnixMillis(1)).unwrap();
    a.sync();
    assert_eq!(server.rows().len(), 1);

    set_scope_enabled(&mut b.store, b.device, Scope::Prompts, false, UnixMillis(1)).unwrap();
    let report = b.sync();
    assert_eq!(report.pulls[0].skipped, 1);
    assert!(!b.has(SettingsTable::Document, "prompt_rules"));
    assert_eq!(b.pull_seq(), server.last_seq());
    set_scope_enabled(&mut b.store, b.device, Scope::Prompts, true, UnixMillis(1)).unwrap();
    assert_eq!(b.pull_seq(), 0, "enabling rewinds the cursor");
    b.sync();
    assert!(b.has(SettingsTable::Document, "prompt_rules"));
}

#[test]
fn not_connected_device_does_not_talk_to_the_server() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    disconnect(&mut a.store, a.device).unwrap();
    let err = block_on(
        a.client
            .sync_now(&mut a.store, &mut a.transport, &mut AcceptAll),
    )
    .unwrap_err();
    assert!(matches!(err, SyncError::NotConnected));
    assert_eq!(server.last_seq(), 0);
}

#[test]
fn pull_pages_through_more_rows_than_one_request_carries() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    let mut b = rig(&server, 2);
    let n = talkloft_sync_proto::MAX_ROWS_PER_REQUEST as usize + 7;
    a.store
        .write_at(
            a.device,
            UnixMillis(10),
            |w| -> talkloft_store::Result<()> {
                for i in 0..n {
                    w.put_vocabulary_term(&format!("term{i:04}"), "V")?;
                }
                Ok(())
            },
        )
        .unwrap();
    let report = a.sync();
    assert_eq!(report.pushes[0].accepted, n, "push is chunked");
    let report = b.sync();
    assert_eq!(report.pulls[0].received, n);
    assert_eq!(b.store.read_all().unwrap().vocabulary_terms.len(), n);
}

#[test]
fn received_rows_keep_received_stamps() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    let mut b = rig(&server, 2);
    a.edit(10_000, |w| {
        w.put_replacement("쿠버", "V", r#"{"to":"Kubernetes"}"#)
    });
    a.sync();
    b.sync();
    let row = b
        .store
        .rows(SettingsTable::Replacement)
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(
        (row.updated_at, row.updated_by),
        (UnixMillis(10_000), a.device)
    );
    assert_eq!(row.body, Some(SensitiveText::new(r#"{"to":"Kubernetes"}"#)));
}
