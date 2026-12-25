//! 키·봉투·보류·몫 켜고 끄기 단위 시험. 세 기기 흉내는 `tests/three_devices.rs`.

use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use talkloft_store::{
    DeviceId, SensitiveText, SettingsRow, SettingsStore, SettingsTable, SettingsWrite, UnixMillis,
};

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
    let k = SyncKey::from_bytes(1, &[0xAB; 32]);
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
    // 나머지는 올바른 복구본이라, 거절은 매개변수 상한에서만 나온다(솔트·논스가 틀리면 다른 자리에서 같은 종류의
    // 오류가 나 상한을 가르지 못한다).
    let good = wrap_key_with(
        &key(),
        "correct horse battery",
        "acct",
        FAST,
        &mut Counter(11),
    )
    .unwrap();
    assert!(unwrap_key(&good, "correct horse battery", "acct").is_ok());
    for (memory_kib, iterations, parallelism) in [(1024 * 1024 + 1, 1, 1), (64, 65, 1), (64, 1, 17)]
    {
        let mut wrapped = good.clone();
        wrapped.memory_kib = memory_kib;
        wrapped.iterations = iterations;
        wrapped.parallelism = parallelism;
        match unwrap_key(&wrapped, "correct horse battery", "acct") {
            Err(RecoveryError::Unsupported(message)) => {
                assert!(message.contains("memory_kib"), "{message}")
            }
            other => panic!("{memory_kib} {iterations} {parallelism}: {other:?}"),
        }
    }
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
fn key_version_is_bound_into_the_envelope() {
    // 같은 키 바이트를 판만 바꿔 쓰면 하위 키가 같다. 봉투의 판을 바꿔도 열리지 않아야 판이 연관 데이터에 든 것이다.
    let bytes = [7u8; 32];
    let v1 = SyncKey::from_bytes(1, &bytes).derive();
    let v2 = SyncKey::from_bytes(2, &bytes).derive();
    let mut envelope = seal(&v1, "acct", &term("React", 1), &mut Counter(12)).unwrap();
    assert!(open(&v1, "acct", &envelope).is_ok());
    envelope.key_version = 2;
    assert!(matches!(
        open(&v2, "acct", &envelope),
        Err(OpenError::Undecryptable)
    ));
}

#[test]
fn settings_row_debug_hides_the_key() {
    let text = format!("{:?}", term("Kubernetes-secret-term", 1));
    assert!(!text.contains("Kubernetes"), "{text}");
    assert!(text.contains("key_len"), "{text}");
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
    // 기록 몫(`utterance` 등, 작업 D)은 이제 아는 컬렉션이다. 나중 판이 더할 컬렉션을 흉내 낸다.
    let id = row_id(&keys, "stats_snapshot", "01H");
    let plain = serde_json::json!({
        "collection": "stats_snapshot", "key": "01H", "updated_at": 1,
        "updated_by": dev(1).to_string(), "deleted_at": null, "position": null, "body": "{}",
        "schema": talkloft_store::SETTINGS_SCHEMA_VERSION
    });
    let envelope = seal_raw(&keys, "acct", "stats_snapshot", &id, &plain, [4; 24]);
    assert_eq!(
        open(&keys, "acct", &envelope).unwrap(),
        Opened::UnknownCollection("stats_snapshot".into())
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

/// D-76 작업 F: 판이 다른 기기 사이. 더 새 판 앱이 올린 `language` 문서 행(받아쓰기 언어 고르기)은 `newer_schema` 로
/// 보류한다. 더 새 판의 평문은 읽지 않아 자연 키(`language`)를 모르므로, 문서 컬렉션이 걸친 몫 셋(프로필·사전·
/// 프롬프트)을 모두 보류하고 같은 풀의 용어·프로필도 얹지 않는다(sync.md 「보류」). (3판 기기 → 2판 기기를 옛 판 실행
/// 파일 없이 「지금 판 + 1 → 지금 판」으로 흉내 낸다. 봉투의 `schema` 는 쓴 앱의 판이라 두 경우가 같은 길을 탄다.)
#[test]
fn newer_schema_language_row_holds_every_scope_of_the_document_collection() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    let mut b = rig(&server, 2);
    a.edit(10, |w| w.put_vocabulary_term("React", "V"));
    a.edit(10, |w| w.put_profile("work", "V", "{}"));
    a.sync();

    let keys = key().derive();
    let id = row_id(&keys, "settings_document", "language");
    let plain = serde_json::json!({"schema": talkloft_store::SETTINGS_SCHEMA_VERSION + 1});
    server.replace(
        &id,
        seal_raw(&keys, "acct", "settings_document", &id, &plain, [6; 24]),
    );

    let report = b.sync();
    let held = &report.pulls[0].held;
    let newer = HoldReason::NewerSchema {
        found: talkloft_store::SETTINGS_SCHEMA_VERSION + 1,
        supported: talkloft_store::SETTINGS_SCHEMA_VERSION,
    };
    for scope in [Scope::Profiles, Scope::Dictionary, Scope::Prompts] {
        assert_eq!(held.get(&scope), Some(&newer), "{scope:?}: {held:?}");
    }
    assert!(!b.has(SettingsTable::VocabularyTerm, "React"));
    assert!(!b.has(SettingsTable::Document, "language"));
    assert!(!b.has(SettingsTable::Profile, "work"));
}

struct Refuse(bool);

impl ApplyGate for Refuse {
    fn check(&mut self, change: &ScopeChange, _write: &SettingsWrite<'_>) -> Result<(), Refusal> {
        if self.0 && change.scope == Scope::Profiles {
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
        Some(HoldReason::Rejected { message, .. }) if message.contains("cloud")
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

/// 행 하나의 (바꾸기 전 본문, 바꾼 뒤 본문).
type BodyChange = (Option<String>, Option<String>);

/// 바꾸기 전·바꾼 뒤를 적어 두고, 호스트가 할 일처럼 같은 트랜잭션에 변경 기록을 남긴다.
#[derive(Default)]
struct Recording {
    seen: Vec<(Scope, Vec<BodyChange>)>,
}

impl ApplyGate for Recording {
    fn check(&mut self, change: &ScopeChange, write: &SettingsWrite<'_>) -> Result<(), Refusal> {
        let body = |r: &SettingsRow| r.body.as_ref().map(|b| b.expose().to_owned());
        let pairs: Vec<_> = change
            .rows
            .iter()
            .map(|c| (c.before.as_ref().and_then(body), body(&c.after)))
            .collect();
        if !pairs.is_empty() {
            let before = serde_json::json!(pairs.iter().map(|p| p.0.clone()).collect::<Vec<_>>());
            write
                .record_change(
                    talkloft_store::SettingsChangeSource::Import,
                    &[change.scope.name()],
                    &before.to_string(),
                )
                .map_err(|e| e.to_string())?;
        }
        self.seen.push((change.scope, pairs));
        Ok(())
    }
}

#[test]
fn gate_gets_the_rows_before_they_were_replaced_in_the_same_transaction() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    let mut b = rig(&server, 2);
    a.edit(10, |w| w.put_profile("work", "V", r#"{"v":1}"#));
    a.sync();
    let mut gate = Recording::default();
    b.sync_with(&mut gate);
    assert_eq!(
        gate.seen,
        [(Scope::Profiles, vec![(None, Some(r#"{"v":1}"#.to_owned()))])]
    );

    a.edit(20, |w| w.put_profile("work", "V", r#"{"v":2}"#));
    a.sync();
    let mut gate = Recording::default();
    b.sync_with(&mut gate);
    assert_eq!(
        gate.seen,
        [(
            Scope::Profiles,
            vec![(Some(r#"{"v":1}"#.to_owned()), Some(r#"{"v":2}"#.to_owned()))]
        )]
    );
    // 호스트가 같은 트랜잭션에 남긴 변경 기록은 커밋되고, 바꾸기 전 값을 담는다.
    let changes = b.store.recent_changes(10).unwrap();
    assert_eq!(changes.len(), 2);
    assert!(
        changes[0].before.expose().contains(r#"{\"v\":1}"#),
        "{}",
        changes[0].before.expose()
    );

    // 바뀐 것이 없는 풀에서는 gate 가 불리지 않거나 빈 변경만 받는다 — 변경 기록이 늘지 않는다.
    let mut gate = Recording::default();
    b.sync_with(&mut gate);
    assert!(gate.seen.iter().all(|(_, rows)| rows.is_empty()));
    assert_eq!(b.store.recent_changes(10).unwrap().len(), 2);
}

/// 순번이 늘지 않는 쪽을 주는 서버. 고치기 전 클라이언트는 이것을 끝없이 부르므로 몇 번 뒤에 패닉으로 끊는다.
struct StuckPages {
    calls: u32,
    reversed: bool,
    envelope: talkloft_sync_proto::Envelope,
}

impl Transport for StuckPages {
    async fn push(
        &mut self,
        _request: talkloft_sync_proto::PushRequest,
    ) -> Result<talkloft_sync_proto::PushResponse, TransportError> {
        unreachable!("pull fails first")
    }

    async fn pull(
        &mut self,
        request: talkloft_sync_proto::PullRequest,
    ) -> Result<talkloft_sync_proto::PullResponse, TransportError> {
        self.calls += 1;
        assert!(
            self.calls < 10,
            "client kept pulling a page that does not advance"
        );
        let row = |seq| talkloft_sync_proto::PulledRow {
            seq,
            envelope: self.envelope.clone(),
        };
        let rows = if self.reversed {
            vec![row(request.since + 2), row(request.since + 1)]
        } else {
            vec![row(request.since)]
        };
        Ok(talkloft_sync_proto::PullResponse {
            protocol: talkloft_sync_proto::PROTOCOL_VERSION,
            rows,
            has_more: true,
            last_seq: request.since + 2,
            key_version: 1,
        })
    }

    async fn rotate_key(
        &mut self,
        _request: talkloft_sync_proto::RotateKey,
    ) -> Result<(), TransportError> {
        unreachable!("not used")
    }

    async fn recovery_key(
        &mut self,
    ) -> Result<talkloft_sync_proto::RecoveryKeyResponse, TransportError> {
        unreachable!("not used")
    }
}

#[test]
fn pull_stops_on_a_page_whose_sequence_does_not_increase() {
    for reversed in [false, true] {
        let server = MemoryServer::new();
        let mut a = rig(&server, 1);
        let envelope = seal(&key().derive(), "acct", &term("React", 1), &mut Counter(13)).unwrap();
        let mut stuck = StuckPages {
            calls: 0,
            reversed,
            envelope,
        };
        let err = block_on(a.client.pull(&mut a.store, &mut stuck, &mut AcceptAll)).unwrap_err();
        assert!(
            matches!(err, SyncError::Transport(TransportError::Server(_))),
            "{reversed}: {err:?}"
        );
        assert_eq!(a.pull_seq(), 0, "nothing is recorded from a bad page");
        assert!(
            a.store
                .rows(SettingsTable::VocabularyTerm)
                .unwrap()
                .is_empty()
        );
    }
}

/// 받은 행 이름을 엉뚱하게 바꿔 돌려주는 서버.
struct WrongAccepted(MemoryTransport);

impl Transport for WrongAccepted {
    async fn push(
        &mut self,
        request: talkloft_sync_proto::PushRequest,
    ) -> Result<talkloft_sync_proto::PushResponse, TransportError> {
        let mut response = self.0.push(request).await?;
        for accepted in &mut response.accepted {
            accepted.row_id = "not-a-row-we-sent".to_owned();
        }
        Ok(response)
    }

    async fn pull(
        &mut self,
        request: talkloft_sync_proto::PullRequest,
    ) -> Result<talkloft_sync_proto::PullResponse, TransportError> {
        self.0.pull(request).await
    }

    async fn rotate_key(
        &mut self,
        _request: talkloft_sync_proto::RotateKey,
    ) -> Result<(), TransportError> {
        unreachable!("not used")
    }

    async fn recovery_key(
        &mut self,
    ) -> Result<talkloft_sync_proto::RecoveryKeyResponse, TransportError> {
        unreachable!("not used")
    }
}

#[test]
fn accepted_rows_we_did_not_send_are_not_recorded_as_synced() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    a.edit(10, |w| w.put_vocabulary_term("React", "V"));
    let mut wrong = WrongAccepted(server.transport());
    let report = block_on(a.client.push(&mut a.store, &mut wrong)).unwrap();
    assert_eq!(report.accepted, 1);
    // 이 기기는 그 행을 서버와 맞춘 것으로 적지 않는다 — 적으면 그 변경을 다시 올리지 않아 잃는다.
    assert_eq!(pending(&a.store).unwrap().len(), 1);
    assert!(a.store.sync_rows().unwrap().is_empty());
}

/// 이 칸(`missing_language_packs`, D-76 작업 F)이 생기기 전 판이 `sync_scope.held_reason` 에 적은 `HoldReason` 의 사본.
/// 옛 판과 새 판이 같은 설정 DB 를 번갈아 열 수 있어 두 방향 모두 읽혀야 한다.
#[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum OldHoldReason {
    NewerSchema { found: u32, supported: u32 },
    KeyVersion { found: u32, have: u32 },
    Unreadable,
    Rejected { message: String },
}

#[test]
fn stored_hold_reasons_round_trip_between_the_old_and_new_shapes() {
    // 옛 꼴을 새 판이 빈 목록으로 읽고, 다시 쓰면 바이트가 같다.
    let old = r#"{"kind":"rejected","message":"x"}"#;
    let read: HoldReason = serde_json::from_str(old).unwrap();
    assert_eq!(
        read,
        HoldReason::Rejected {
            message: "x".into(),
            missing_language_packs: Vec::new(),
        }
    );
    assert_eq!(serde_json::to_string(&read).unwrap(), old);

    // 새 꼴(팩 칸이 있음)을 옛 판이 Rejected 로 읽는다. 모르는 칸은 버려진다.
    let new = serde_json::to_string(&HoldReason::Rejected {
        message: "y".into(),
        missing_language_packs: vec!["ja".into()],
    })
    .unwrap();
    assert_eq!(
        new,
        r#"{"kind":"rejected","message":"y","missing_language_packs":["ja"]}"#
    );
    assert_eq!(
        serde_json::from_str::<OldHoldReason>(&new).unwrap(),
        OldHoldReason::Rejected {
            message: "y".into()
        }
    );
}

// ---- 저장 한도를 넘은 계정 ----

fn stored(server: &MemoryServer) -> usize {
    let sizes = server
        .rows()
        .into_values()
        .map(|(_, e)| e.row_id.len() + e.nonce.len() + e.ciphertext.len());
    sizes.sum()
}

fn profile_body(n: usize) -> String {
    format!(r#"{{"note":"{}"}}"#, "x".repeat(n))
}

fn try_sync(r: &mut Rig) -> Result<SyncReport, SyncError> {
    block_on(
        r.client
            .sync_now(&mut r.store, &mut r.transport, &mut AcceptAll),
    )
}

fn storage_full(result: Result<SyncReport, SyncError>) -> bool {
    matches!(
        result,
        Err(SyncError::Transport(TransportError::LimitExceeded(
            AccountLimit::Storage
        )))
    )
}

/// 지운 항목의 본문이 자리를 차지한 계정은 다음 푸시가 그 자리를 비우고 올라간다. 지운 기기도 다른 기기도 값이 바뀌지 않는다.
#[test]
fn a_full_account_makes_room_from_what_was_deleted() {
    let server = MemoryServer::new();
    let (mut a, mut b) = (rig(&server, 1), rig(&server, 2));
    a.edit(10, |w| {
        w.put_profile("old", "V", &profile_body(3_000))?;
        w.put_profile("kept", "W", &profile_body(100))
    });
    a.sync();
    b.sync();
    a.edit(20, |w| w.delete_profile("old"));
    a.sync();
    b.sync();
    // 한도가 없으면 지운 항목은 앞처럼 본문째 남고, 푸시는 한 요청이다.
    let before = stored(&server);
    assert!(before > 3_000, "{before}");

    server.set_storage_limit(Some(before));
    b.edit(30, |w| w.put_profile("new", "X", &profile_body(2_000)));
    assert!(b.sync().pushes.iter().map(|p| p.accepted).sum::<usize>() >= 1);
    assert!(stored(&server) < before, "{}", stored(&server));
    a.sync();
    b.sync();
    for r in [&a, &b] {
        assert!(r.has(SettingsTable::Profile, "new") && r.has(SettingsTable::Profile, "kept"));
        assert!(!r.has(SettingsTable::Profile, "old"));
        let rows = r.store.rows(SettingsTable::Profile).unwrap();
        let old = rows.iter().find(|r| r.key == "old").unwrap();
        // 이미 지운 기기는 제 행을 그대로 둔다(판이 같다).
        assert_eq!(old.body.as_ref().unwrap().expose(), profile_body(3_000));
    }
    // 비운 것을 되풀이해 올리지 않는다.
    let seq = server.last_seq();
    a.sync();
    b.sync();
    assert_eq!(server.last_seq(), seq);
}

/// 늘어나는 변경과 함께 있어도 지우기는 올라가고, 늘어나는 쪽만 한도 오류로 남아 자리가 나면 올라간다.
#[test]
fn deletions_go_up_even_when_growth_is_refused() {
    let server = MemoryServer::new();
    let (mut a, mut b) = (rig(&server, 1), rig(&server, 2));
    a.edit(10, |w| w.put_profile("old", "V", &profile_body(500)));
    a.sync();
    b.sync();
    server.set_storage_limit(Some(stored(&server)));
    a.edit(20, |w| {
        w.delete_profile("old")?;
        w.put_profile("huge", "W", &profile_body(5_000))
    });
    assert!(storage_full(try_sync(&mut a)));
    b.sync();
    assert!(!b.has(SettingsTable::Profile, "old"));
    assert!(
        a.has(SettingsTable::Profile, "huge"),
        "nothing is lost here"
    );
    // 되풀이해도 서버의 것을 다시 쓰지 않는다.
    let seq = server.last_seq();
    assert!(storage_full(try_sync(&mut a)));
    assert_eq!(server.last_seq(), seq);
    server.set_storage_limit(None);
    a.sync();
    b.sync();
    assert!(b.has(SettingsTable::Profile, "huge"));
}

/// 지운 항목을 다시 만들면, 그 사이 다른 기기가 내용을 비웠어도 새 값이 이긴다.
#[test]
fn an_item_added_again_survives_the_emptied_deletion() {
    let server = MemoryServer::new();
    let (mut a, mut b) = (rig(&server, 1), rig(&server, 2));
    a.edit(10, |w| w.put_profile("p", "V", &profile_body(2_000)));
    a.edit(20, |w| w.delete_profile("p"));
    a.sync();
    b.sync();
    server.set_storage_limit(Some(stored(&server)));
    b.edit(30, |w| w.put_profile("q", "W", &profile_body(500)));
    b.sync();
    a.edit(40, |w| w.put_profile("p", "V", &profile_body(300)));
    a.sync();
    b.sync();
    for r in [&a, &b] {
        let rows = r.store.rows(SettingsTable::Profile).unwrap();
        let p = rows.iter().find(|r| r.key == "p").unwrap();
        assert!(p.deleted_at.is_none());
        assert_eq!(p.body.as_ref().unwrap().expose(), profile_body(300));
    }
}

/// 크기를 재는 시험은 실제 시각의 자릿수를 쓴다.
const NOW: i64 = 1_800_000_000_000;

fn term_state(r: &Rig, key: &str) -> Option<bool> {
    let rows = r.store.rows(SettingsTable::VocabularyTerm).unwrap();
    rows.iter()
        .find(|t| t.key == key)
        .map(|t| t.deleted_at.is_none())
}

/// 가득 찬 계정에서 추가했다가 막혀 도로 지운 용어. 서버에도 다른 기기에도 없던 것이라 자리를 요구하지 않는다.
#[test]
fn undoing_what_did_not_fit_clears_the_limit() {
    let server = MemoryServer::new();
    let (mut a, mut b) = (rig(&server, 1), rig(&server, 2));
    a.edit(NOW + 10, |w| {
        for term in ["분기 보고서", "온보딩", "스프린트"] {
            w.put_vocabulary_term(term, "V")?;
        }
        Ok(true)
    });
    a.sync();
    b.sync();
    let full = stored(&server);
    server.set_storage_limit(Some(full + 100));
    a.edit(NOW + 20, |w| {
        w.put_vocabulary_term("새 용어", "V")?;
        w.put_vocabulary_term("다른 용어", "V")
    });
    assert!(storage_full(try_sync(&mut a)));
    a.edit(NOW + 30, |w| {
        for term in ["새 용어", "다른 용어", "분기 보고서", "온보딩"] {
            w.delete_vocabulary_term(term)?;
        }
        Ok(true)
    });
    for _ in 0..3 {
        a.sync();
    }
    assert!(stored(&server) <= full, "{} {full}", stored(&server));
    assert_eq!(pending_count(&a.store, None).unwrap(), 0);
    b.sync();
    assert_eq!(term_state(&b, "온보딩"), Some(false));
    assert_eq!(term_state(&b, "새 용어"), None);
    // 자리가 나면 지운 표시도 올라간다.
    server.set_storage_limit(None);
    a.sync();
    b.sync();
    assert_eq!(term_state(&b, "새 용어"), Some(false));
}

/// 용어는 봉투에 본문이 없어, 지운 때가 더해지는 만큼 다른 칸을 줄이지 않으면 지울수록 저장량이 는다. 치환은 본문이 있어
/// 한도에 막히기 전까지 내용을 지키고, 막히면 준다.
#[test]
fn deleting_short_items_does_not_take_more_room() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    let items: Vec<String> = (0..40)
        .map(|n| "가".repeat(n % 8 + 1) + &n.to_string())
        .collect();
    a.edit(NOW + 10, |w| {
        for item in &items {
            w.put_vocabulary_term(item, "V")?;
            w.put_replacement(item, "V", r#"{"to":"x"}"#)?;
        }
        Ok(true)
    });
    a.sync();
    let before = stored(&server);
    a.edit(NOW + 20, |w| {
        for item in &items {
            w.delete_vocabulary_term(item)?;
        }
        Ok(true)
    });
    a.sync();
    let terms_gone = stored(&server);
    assert!(terms_gone < before, "{before} -> {terms_gone}");

    a.edit(NOW + 30, |w| {
        for item in &items {
            w.delete_replacement(item)?;
        }
        w.put_profile("큰 것", "V", &profile_body(5_000))
    });
    server.set_storage_limit(Some(terms_gone));
    assert!(storage_full(try_sync(&mut a)));
    let all_gone = stored(&server);
    assert!(all_gone < terms_gone, "{terms_gone} -> {all_gone}");
}

/// 올리지 않고 둔 지운 표시도 이 기기에는 남아, 다른 기기가 같은 용어를 올리면 나중 쪽이 이긴다.
#[test]
fn a_deletion_kept_back_still_competes_when_the_term_arrives_later() {
    for (theirs, survives) in [(15, false), (40, true)] {
        let server = MemoryServer::new();
        let (mut a, mut b) = (rig(&server, 1), rig(&server, 2));
        a.edit(10, |w| w.put_vocabulary_term("먼저", "V"));
        a.sync();
        b.sync();
        server.set_storage_limit(Some(stored(&server)));
        a.edit(20, |w| w.put_vocabulary_term("같은 말", "V"));
        assert!(storage_full(try_sync(&mut a)));
        a.edit(30, |w| w.delete_vocabulary_term("같은 말"));
        a.sync();
        server.set_storage_limit(Some(stored(&server) + 400));
        b.edit(theirs, |w| w.put_vocabulary_term("같은 말", "V"));
        b.sync();
        a.sync();
        b.sync();
        for r in [&a, &b] {
            assert_eq!(term_state(r, "같은 말"), Some(survives), "{theirs}");
        }
    }
}

/// 서버가 옛 사본으로 돌아가면 이미 올렸던 지운 표시도 올린 적 없는 것이 된다. 그것을 두고 있던 동안 다른 기기가 옛 값을
/// 다시 올려도 되살아나지 않는다.
#[test]
fn a_deletion_kept_back_survives_a_rewound_server() {
    let server = MemoryServer::new();
    let (mut a, mut b) = (rig(&server, 1), rig(&server, 2));
    a.edit(10, |w| w.put_vocabulary_term("먼저", "V"));
    a.sync();
    let old = server.snapshot();
    a.edit(20, |w| w.put_vocabulary_term("지울 말", "V"));
    a.sync();
    b.sync();
    a.edit(30, |w| w.delete_vocabulary_term("지울 말"));
    a.sync();
    server.restore(&old);
    server.set_storage_limit(Some(stored(&server)));
    a.sync();
    assert_eq!(server.rows().len(), 1);
    server.set_storage_limit(None);
    b.sync();
    a.sync();
    b.sync();
    for r in [&a, &b] {
        assert_eq!(term_state(r, "지울 말"), Some(false));
    }
}

/// 가득 찬 계정에서 지운 표시를 둔 채 동기화 키를 바꿔도 교체가 끝나고, 새 키를 받은 기기와 같아진다.
#[test]
fn a_deletion_kept_back_does_not_stop_a_key_change() {
    let server = MemoryServer::new();
    let (mut a, mut b) = (rig(&server, 1), rig(&server, 2));
    a.edit(10, |w| w.put_vocabulary_term("먼저", "V"));
    a.sync();
    b.sync();
    server.set_storage_limit(Some(stored(&server)));
    a.edit(20, |w| w.put_vocabulary_term("취소한 말", "V"));
    assert!(storage_full(try_sync(&mut a)));
    a.edit(30, |w| w.delete_vocabulary_term("취소한 말"));
    a.sync();

    let next = key().next(&mut Counter(9)).unwrap();
    block_on(
        a.client
            .announce_rotation(&mut a.transport, &next.derive(), None),
    )
    .unwrap();
    a.client = SyncClient::new(next.derive(), a.device, Counter(500), Fixed(40))
        .with_previous(key().derive());
    reset_for_new_key(&mut a.store, a.device, UnixMillis(40)).unwrap();
    assert_eq!(
        a.sync().resealed.map(|r| (r.resealed, r.left)),
        Some((1, 0))
    );
    b.client = SyncClient::new(next.derive(), b.device, Counter(600), Fixed(41));
    reset_for_new_key(&mut b.store, b.device, UnixMillis(41)).unwrap();
    b.sync();
    assert_eq!(term_state(&b, "먼저"), Some(true));
    server.set_storage_limit(None);
    a.sync();
    b.sync();
    assert_eq!(term_state(&b, "취소한 말"), Some(false));
    assert!(server.rows().values().all(|(_, e)| e.key_version == 2));
}
