//! D-79 키 교체: 교체한 기기가 새 무작위 키(판 + 1)로 서버의 봉투를 모두 다시 봉하고, 옛 키만 가진 기기는 받지도
//! 올리지도 않고 보류한다. 교체 도중 끊겨도 어느 기기도 읽지 못하는 상태가 되지 않는다. 기기마다 실제 설정 DB(임시
//! 폴더), 서버는 메모리 서버다.

mod support;

use support::*;
use talkloft_store::SettingsTable;
use talkloft_sync::envelope::{Opened, open, row_id};
use talkloft_sync::{
    Clock, HoldReason, MemoryServer, Scope, SyncClient, SyncError, SyncKey, TransportError,
    pending, reset_for_new_key,
};

const T0: i64 = 1_800_000_000_000;

fn two_devices() -> (MemoryServer, Device, Device) {
    let server = MemoryServer::new();
    let key = shared_key();
    let a = Device::new("A", 1, &key, &server, ManualClock::at(T0));
    let b = Device::new("B", 2, &key, &server, ManualClock::at(T0 + 1));
    (server, a, b)
}

/// 기기 `d` 가 지금 키 `key` 로 교체를 서버에 알리고, 새 키를 지금 키로(옛 키는 다시 봉하기용으로) 들게 한다. host 의
/// `finish_rotation` 이 보안 저장소로 하는 일과 같은 차례다.
fn rotate(d: &mut Device, key: &SyncKey, next: &SyncKey) {
    block_on(
        SyncClient::new(key.derive(), d.id, Seeded(5), d.clock.clone()).announce_rotation(
            &mut d.transport,
            &next.derive(),
            None,
        ),
    )
    .unwrap();
    adopt(d, next, Some(key));
}

/// 기기 `d` 가 `key` 를 지금 키로 삼는다(연결 코드로 다시 연결했거나 복구 암호문구로 되찾음). 옛 키가 있으면 다시 봉하기용.
fn adopt(d: &mut Device, key: &SyncKey, previous: Option<&SyncKey>) {
    let mut client = SyncClient::new(
        key.derive(),
        d.id,
        Seeded(u64::from(key.version()) * 31),
        d.clock.clone(),
    );
    if let Some(previous) = previous {
        client = client.with_previous(previous.derive());
    }
    d.client = client;
    let now = d.clock.now();
    reset_for_new_key(&mut d.store, d.id, now).unwrap();
}

fn key_versions(server: &MemoryServer) -> Vec<u32> {
    server.rows().values().map(|(_, e)| e.key_version).collect()
}

#[test]
fn rotation_reseals_every_envelope_with_fresh_key_bytes_and_leaves_none_for_the_old_key() {
    let (server, mut a, mut b) = two_devices();
    let k1 = shared_key();
    a.edit(|t| t.put_vocabulary_term("React", "V"));
    a.edit(|t| t.put_profile("work", "V", r#"{"v":1}"#));
    b.edit(|t| t.put_replacement("리액트", "V", r#"{"to":"React"}"#));
    for _ in 0..2 {
        a.sync();
        b.sync();
    }
    let before = server_rows(&server, &k1);
    assert_eq!(before.len(), 3);

    let k2 = k1.next(&mut Seeded(99)).unwrap();
    assert_eq!(k2.version(), 2);
    assert_ne!(
        k2.expose_bytes(),
        k1.expose_bytes(),
        "a new key version never reuses the key bytes"
    );
    rotate(&mut a, &k1, &k2);
    assert_eq!(server.key_version(), 2);
    let report = a.sync();
    let resealed = report.resealed.expect("A still holds the old key");
    assert_eq!((resealed.resealed, resealed.left), (3, 0), "{report:?}");
    assert!(!report.gave_up, "{report:?}");

    // 서버의 봉투는 모두 새 판이고 옛 행 이름은 지워졌다. 옛 키로는 아무것도 열리지 않고, 새 키로 연 행은 그대로다.
    assert_eq!(key_versions(&server), vec![2, 2, 2]);
    let old = k1.derive();
    for (row, (_, envelope)) in server.rows() {
        assert!(open(&old, ACCOUNT, &envelope).is_err());
        assert_ne!(row, row_id(&old, "vocabulary_term", "React"));
    }
    assert_eq!(server_rows(&server, &k2), before);
    assert_eq!(sorted(a.synced_rows()), before);
    assert!(pending(&a.store).unwrap().is_empty());
}

#[test]
fn a_device_with_the_old_key_holds_every_scope_and_sends_nothing() {
    let (server, mut a, mut b) = two_devices();
    let k1 = shared_key();
    a.edit(|t| t.put_vocabulary_term("React", "V"));
    a.sync();
    b.sync();
    let k2 = k1.next(&mut Seeded(99)).unwrap();
    rotate(&mut a, &k1, &k2);
    a.sync();
    let rows_after_rotation = server.rows();

    // 해제한(잃은) 기기처럼 옛 키만 가진 B: 받지도 올리지도 않는다.
    b.clock.advance(10);
    b.edit(|t| t.put_vocabulary_term("Leaked", "V"));
    let report = b.sync();
    let held = &report.pulls[0].held;
    for scope in [Scope::Profiles, Scope::Dictionary, Scope::Prompts] {
        assert_eq!(
            held.get(&scope),
            Some(&HoldReason::KeyVersion { found: 2, have: 1 }),
            "{scope:?}: {report:?}"
        );
    }
    assert_eq!(report.pushes[0].sent, 0, "{report:?}");
    assert_eq!(server.rows(), rows_after_rotation);
    assert!(b.row(SettingsTable::VocabularyTerm, "React").is_some());

    // 새 연결 코드(새 키)로 다시 연결하면 보류가 풀리고 B 의 변경이 새 키로 올라간다.
    adopt(&mut b, &k2, None);
    for _ in 0..2 {
        b.sync();
        a.sync();
    }
    assert!(a.row(SettingsTable::VocabularyTerm, "Leaked").is_some());
    assert_eq!(sorted(b.synced_rows()), server_rows(&server, &k2));
    assert_eq!(sorted(a.synced_rows()), server_rows(&server, &k2));
    assert!(key_versions(&server).iter().all(|v| *v == 2));
}

#[test]
fn a_push_sealed_with_the_old_key_after_the_rotation_is_refused() {
    let (server, mut a, mut b) = two_devices();
    let k1 = shared_key();
    a.edit(|t| t.put_vocabulary_term("React", "V"));
    a.sync();
    b.sync();
    // B 가 받은 뒤, 올리기 전에 A 가 키를 바꿨다(풀과 푸시 사이).
    let k2 = k1.next(&mut Seeded(99)).unwrap();
    rotate(&mut a, &k1, &k2);
    b.edit(|t| t.put_vocabulary_term("Late", "V"));
    let err = block_on(b.client.push(&mut b.store, &mut b.transport)).unwrap_err();
    assert!(
        matches!(err, SyncError::Transport(TransportError::StaleKey)),
        "{err:?}"
    );
    assert!(server.rows().values().all(|(_, e)| e.key_version == 1));
}

#[test]
fn an_interrupted_rotation_leaves_every_row_readable_and_finishes_later() {
    let (server, mut a, mut b) = two_devices();
    let k1 = shared_key();
    a.edit(|t| t.put_vocabulary_term("React", "V"));
    a.edit(|t| t.put_vocabulary_term("Rust", "V"));
    a.sync();
    b.sync();
    let k2 = k1.next(&mut Seeded(99)).unwrap();

    // 서버에 알린 뒤 다시 봉하기 전에 끊겼다: 서버는 2판, 봉투는 모두 1판.
    block_on(
        SyncClient::new(k1.derive(), a.id, Seeded(5), a.clock.clone()).announce_rotation(
            &mut a.transport,
            &k2.derive(),
            None,
        ),
    )
    .unwrap();
    assert_eq!(server.key_version(), 2);
    assert!(key_versions(&server).iter().all(|v| *v == 1));

    // 같은 교체를 다시 알려도 된다(이어 하기). 다른 새 키로 같은 판을 알리면 다른 기기의 교체로 보고 거절한다.
    block_on(
        SyncClient::new(k1.derive(), a.id, Seeded(5), a.clock.clone()).announce_rotation(
            &mut a.transport,
            &k2.derive(),
            None,
        ),
    )
    .unwrap();
    let other = k1.next(&mut Seeded(7)).unwrap();
    let err = block_on(
        SyncClient::new(k1.derive(), b.id, Seeded(5), b.clock.clone()).announce_rotation(
            &mut b.transport,
            &other.derive(),
            None,
        ),
    )
    .unwrap_err();
    assert!(
        matches!(err, SyncError::Transport(TransportError::KeyConflict)),
        "{err:?}"
    );

    // 그사이 새 키로 연결한 C: 아직 옛 판인 봉투는 보류하지 않고 건너뛴다(교체한 기기가 다시 봉해 올린다).
    let mut c = Device::new("C", 3, &k2, &server, ManualClock::at(T0 + 2));
    let report = c.sync();
    assert!(report.pulls[0].held.is_empty(), "{report:?}");
    assert!(c.row(SettingsTable::VocabularyTerm, "React").is_none());

    // A 가 이어 하면(옛 키를 아직 들고 있다) 모든 봉투가 새 판이 되고 C 가 받는다.
    adopt(&mut a, &k2, Some(&k1));
    let report = a.sync();
    assert_eq!(report.resealed.map(|r| (r.resealed, r.left)), Some((2, 0)));
    c.sync();
    assert!(c.row(SettingsTable::VocabularyTerm, "React").is_some());
    assert!(c.row(SettingsTable::VocabularyTerm, "Rust").is_some());
    assert_eq!(sorted(c.synced_rows()), server_rows(&server, &k2));
}

#[test]
fn rows_this_device_does_not_sync_are_resealed_too() {
    // 다시 봉하기는 봉투째 옮긴다: A 가 꺼 둔 몫(프롬프트)의 행도 새 키로 간다 — 그 몫을 켠 다른 기기가 잃지 않게.
    let (server, mut a, mut b) = two_devices();
    let k1 = shared_key();
    b.edit(|t| t.put_document("prompt_rules", r#"{"rules":[]}"#));
    b.sync();
    let now = a.clock.now();
    talkloft_sync::set_scope_enabled(&mut a.store, a.id, Scope::Prompts, false, now).unwrap();
    a.sync();
    assert!(a.row(SettingsTable::Document, "prompt_rules").is_none());

    let k2 = k1.next(&mut Seeded(99)).unwrap();
    rotate(&mut a, &k1, &k2);
    let report = a.sync();
    assert_eq!(report.resealed.map(|r| (r.resealed, r.left)), Some((1, 0)));
    let opened: Vec<_> = server
        .rows()
        .values()
        .map(|(_, e)| open(&k2.derive(), ACCOUNT, e).unwrap())
        .collect();
    assert!(matches!(&opened[..], [Opened::Row(r)] if r.key == "prompt_rules"));
}

#[test]
fn next_key_bumps_the_version_and_refuses_a_repeating_random_source() {
    let k1 = shared_key();
    let k2 = k1.next(&mut Seeded(1)).unwrap();
    let k3 = k2.next(&mut Seeded(2)).unwrap();
    assert_eq!((k2.version(), k3.version()), (2, 3));
    assert_ne!(k2.expose_bytes(), k3.expose_bytes());
    // 고장 난 난수원이 옛 키와 같은 바이트를 내면 키를 만들지 않는다.
    let err = k1.next(&mut Seeded(42)).unwrap_err();
    assert!(
        matches!(err, talkloft_sync::NextKeyError::SameBytes),
        "{err:?}"
    );
}

/// 리뷰 재현(F1): 알린 뒤 다시 봉하기 전에 끊긴 동안 새 연결 코드(새 키)로 붙은 C 가 같은 행을 먼저 올렸다. 다시 봉한
/// 봉투는 새 행 이름에 C 의 행이 있어 거절되지만, 서버는 그 옛 판 봉투를 지우고 교체가 끝난다(옛 키를 버릴 수 있다).
/// 둘 가운데 나중 판이 남는다 — C 의 판이 나중이면 C 의 것, A 가 다시 봉한 옛 판이 나중이면 그것.
#[test]
fn a_row_already_uploaded_with_the_new_key_supersedes_the_old_envelope_and_the_rotation_finishes() {
    for old_is_later in [false, true] {
        let (server, mut a, mut b) = two_devices();
        let k1 = shared_key();
        a.edit(|t| t.put_vocabulary_term("React", "V"));
        a.edit(|t| t.put_vocabulary_term("Rust", "V"));
        a.sync();
        b.sync();
        let k2 = k1.next(&mut Seeded(99)).unwrap();
        block_on(
            SyncClient::new(k1.derive(), a.id, Seeded(5), a.clock.clone()).announce_rotation(
                &mut a.transport,
                &k2.derive(),
                None,
            ),
        )
        .unwrap();

        // C 의 처음 값 `React`: 시계로 A 의 옛 판보다 앞서거나 뒤진다.
        let c_clock = ManualClock::at(if old_is_later { T0 - 1_000 } else { T0 + 1_000 });
        let mut c = Device::new("C", 3, &k2, &server, c_clock);
        c.edit(|t| t.put_vocabulary_term("React", "W"));
        assert!(!c.sync().gave_up);

        adopt(&mut a, &k2, Some(&k1));
        let report = a.sync();
        let resealed = report.resealed.expect("A still holds the old key");
        assert_eq!(resealed.left, 0, "{old_is_later}: {resealed:?}");
        assert_eq!(
            resealed.resealed + resealed.superseded,
            2,
            "{old_is_later}: {resealed:?}"
        );
        assert_eq!(
            resealed.superseded,
            usize::from(!old_is_later),
            "{resealed:?}"
        );
        assert!(
            key_versions(&server).iter().all(|v| *v == 2),
            "{old_is_later}: {:?}",
            key_versions(&server)
        );
        for _ in 0..2 {
            a.sync();
            c.sync();
        }
        let react = server_rows(&server, &k2)
            .into_iter()
            .find(|r| r.key == "React")
            .unwrap();
        let expected = if old_is_later { a.id } else { c.id };
        assert_eq!(react.updated_by, expected, "{old_is_later}");
        assert_eq!(sorted(a.synced_rows()), server_rows(&server, &k2));
        assert_eq!(sorted(c.synced_rows()), server_rows(&server, &k2));
    }
}

/// 리뷰 권고(F3): 다시 봉한 봉투마다 새 논스다. 같은 키로 논스가 겹치면 XChaCha20 키스트림이 다시 쓰인다.
#[test]
fn resealed_envelopes_never_share_a_nonce() {
    let (server, mut a, mut b) = two_devices();
    let k1 = shared_key();
    for term in ["React", "Rust", "Tauri", "Kotlin"] {
        a.edit(|t| t.put_vocabulary_term(term, "V"));
    }
    a.sync();
    b.sync();
    let old_nonces: Vec<String> = server
        .rows()
        .values()
        .map(|(_, e)| e.nonce.clone())
        .collect();
    let k2 = k1.next(&mut Seeded(99)).unwrap();
    rotate(&mut a, &k1, &k2);
    a.sync();
    let mut nonces: Vec<String> = server
        .rows()
        .values()
        .map(|(_, e)| e.nonce.clone())
        .collect();
    assert_eq!(nonces.len(), 4);
    let zero = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, [0u8; 24]);
    assert!(!nonces.contains(&zero));
    assert!(nonces.iter().all(|n| !old_nonces.contains(n)));
    nonces.sort();
    nonces.dedup();
    assert_eq!(nonces.len(), 4, "every resealed envelope has its own nonce");
}
