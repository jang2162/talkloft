//! 2판(D-71): `updated_by`, 로컬 쓰기 시각 규칙, 받은 판 쓰기, 동기화 상태 표, 1판에서 올리기.

use rusqlite::Connection;
use rusqlite_migration::Migrations;

use super::super::{MIGRATION_SLICE, SETTINGS_SCHEMA_VERSION, SettingsStore, open_app};
use super::*;
use crate::types::next_ulid;

fn device() -> DeviceId {
    DeviceId::from_ulid(next_ulid(std::time::SystemTime::now()).unwrap())
}

fn temp() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = SettingsStore::path_in(dir.path());
    (dir, path)
}

fn received(table: SettingsTable, key: &str, at: i64, by: DeviceId) -> SettingsRow {
    SettingsRow {
        table,
        key: key.to_owned(),
        device_id: by,
        created_at: UnixMillis(at),
        updated_at: UnixMillis(at),
        updated_by: by,
        deleted_at: None,
        position: table.has_position().then(|| "V".to_owned()),
        body: table.has_body().then(|| SensitiveText::new("{}")),
    }
}

fn row(store: &SettingsStore, table: SettingsTable, key: &str) -> SettingsRow {
    store
        .rows(table)
        .unwrap()
        .into_iter()
        .find(|r| r.key == key)
        .unwrap()
}

fn has_column(conn: &Connection, table: &str, column: &str) -> bool {
    conn.prepare(&format!(
        "SELECT 1 FROM pragma_table_info('{table}') WHERE name = ?1"
    ))
    .unwrap()
    .exists([column])
    .unwrap()
}

fn has_table(conn: &Connection, table: &str) -> bool {
    conn.prepare("SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ?1")
        .unwrap()
        .exists([table])
        .unwrap()
}

// --- 1판에서 올리기 (distribution.md 「버전과 호환」) ---

#[test]
fn upgrade_from_1_backs_up_first_and_fills_updated_by_with_the_creator() {
    let (dir, path) = temp();
    let creator = device();
    let v1 = Migrations::from_slice(&MIGRATION_SLICE[..1]);
    let old = open_app(&path, &v1, 1).unwrap();
    for (table, columns, values) in [
        ("settings_document", "name, body", "'profiles', '{}'"),
        ("profile", "id, position, body", "'work', 'V', '{}'"),
        ("vocabulary_term", "term, position", "'Kubernetes', 'V'"),
        (
            "replacement",
            "match_text, position, body",
            "'쿠버', 'V', '{}'",
        ),
    ] {
        old.conn
            .execute(
                &format!(
                    "INSERT INTO {table} (device_id, created_at, updated_at, {columns}) \
                     VALUES (?1, 10, 20, {values})"
                ),
                [creator.to_string()],
            )
            .unwrap();
    }
    drop(old);

    // 1판에서 지금 판(3판, D-76 이 더한 `language_pack`)까지 한 번에 오른다. 백업은 올리기 전 판 하나다.
    let store = SettingsStore::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), SETTINGS_SCHEMA_VERSION);
    assert!(!store.created());

    // 백업은 올리기 전 1판 그대로다.
    let backup = Connection::open(dir.path().join("settings.db.bak-1")).unwrap();
    let version: u32 = backup
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 1);
    assert!(!has_column(&backup, "profile", "updated_by"));
    assert!(!has_table(&backup, "sync_row"));
    let terms: i64 = backup
        .query_row("SELECT count(*) FROM vocabulary_term", [], |r| r.get(0))
        .unwrap();
    assert_eq!(terms, 1);

    // 올린 DB: 1판 행의 updated_by 는 처음 만든 기기이고, 시각은 그대로다.
    for table in SettingsTable::ALL {
        let rows = store.rows(table).unwrap();
        assert_eq!(rows.len(), 1, "{table:?}");
        assert_eq!(rows[0].updated_by, creator, "{table:?}");
        assert_eq!(rows[0].updated_at, UnixMillis(20), "{table:?}");
    }
    for table in ["sync_state", "sync_row", "sync_scope"] {
        assert!(has_table(&store.conn, table), "{table}");
    }
    assert_eq!(store.sync_connection().unwrap(), None);
    drop(store);

    // 다시 열면 올릴 것이 없어 백업을 더 만들지 않는다.
    drop(SettingsStore::open(&path).unwrap());
    assert!(!dir.path().join("settings.db.bak-1-2").exists());
    assert!(!dir.path().join("settings.db.bak-2").exists());
}

// --- updated_by ---

#[test]
fn updated_by_follows_the_last_writer_and_device_id_stays_the_creator() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let (a, b) = (device(), device());
    store
        .write_at(a, UnixMillis(1_000), |w| {
            w.put_vocabulary_term("React", "V")
        })
        .unwrap();
    store
        .write_at(b, UnixMillis(2_000), |w| {
            w.put_vocabulary_term("React", "W")
        })
        .unwrap();
    let r = row(&store, SettingsTable::VocabularyTerm, "React");
    assert_eq!((r.device_id, r.updated_by), (a, b));
    assert_eq!(r.updated_at, UnixMillis(2_000));

    store
        .write_at(a, UnixMillis(3_000), |w| w.delete_vocabulary_term("React"))
        .unwrap();
    let r = row(&store, SettingsTable::VocabularyTerm, "React");
    assert_eq!((r.device_id, r.updated_by), (a, a));
    assert_eq!(r.deleted_at, Some(UnixMillis(3_000)));
    // read_all 의 행도 같은 열을 싣는다.
    store
        .write_at(b, UnixMillis(4_000), |w| {
            w.put_vocabulary_term("React", "V")
        })
        .unwrap();
    assert_eq!(store.read_all().unwrap().vocabulary_terms[0].updated_by, b);
}

// --- 로컬 쓰기 시각 (D-71 「시계가 틀린 기기 대책」) ---

#[test]
fn local_write_after_a_received_future_row_is_stamped_just_after_it() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let (me, fast) = (device(), device());
    let future = 9_000_000;
    store
        .write_at(me, UnixMillis(1_000), |w| {
            w.put_received(&received(
                SettingsTable::VocabularyTerm,
                "React",
                future,
                fast,
            ))?;
            w.put_received(&received(
                SettingsTable::VocabularyTerm,
                "Vue",
                future + 50,
                fast,
            ))
        })
        .unwrap();

    // 시계가 늦은 이 기기가 받은 행을 고치면 받은 판 + 1 이다. 함께 고친 새 행도 같은 시각이다.
    store
        .write_at(me, UnixMillis(2_000), |w| {
            w.put_vocabulary_term("React", "W")?;
            w.put_vocabulary_term("Svelte", "X")
        })
        .unwrap();
    let react = row(&store, SettingsTable::VocabularyTerm, "React");
    let svelte = row(&store, SettingsTable::VocabularyTerm, "Svelte");
    assert_eq!(react.updated_at, UnixMillis(future + 1));
    assert_eq!(react.updated_by, me);
    assert_eq!(svelte.updated_at, UnixMillis(future + 1));
    assert_eq!(
        svelte.created_at,
        UnixMillis(future + 1),
        "new row in the same transaction"
    );
    // 고치지 않은 행(Vue 는 더 나중)은 시각에 끼지 않는다.
    assert_eq!(
        row(&store, SettingsTable::VocabularyTerm, "Vue").updated_at,
        UnixMillis(future + 50)
    );

    // 받은 행을 건드리지 않는 쓰기는 이 기기 시각 그대로다.
    store
        .write_at(me, UnixMillis(3_000), |w| {
            w.put_vocabulary_term("Solid", "Y")
        })
        .unwrap();
    assert_eq!(
        row(&store, SettingsTable::VocabularyTerm, "Solid").updated_at,
        UnixMillis(3_000)
    );
    // 같은 값을 다시 넣으면 고친 행이 아니라 시각을 끌어올리지 않는다.
    store
        .write_at(me, UnixMillis(4_000), |w| {
            w.put_vocabulary_term("Vue", "V")?;
            w.put_vocabulary_term("Angular", "Z")
        })
        .unwrap();
    assert_eq!(
        row(&store, SettingsTable::VocabularyTerm, "Angular").updated_at,
        UnixMillis(4_000)
    );
}

#[test]
fn deleting_a_received_future_row_moves_the_tombstone_time_too() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let (me, fast) = (device(), device());
    store
        .write_at(me, UnixMillis(1_000), |w| {
            w.put_received(&received(SettingsTable::Profile, "work", 50_000, fast))
        })
        .unwrap();
    store
        .write_at(me, UnixMillis(2_000), |w| w.delete_profile("work"))
        .unwrap();
    let r = row(&store, SettingsTable::Profile, "work");
    assert_eq!(r.updated_at, UnixMillis(50_001));
    assert_eq!(r.deleted_at, Some(UnixMillis(50_001)));
    assert_eq!(
        r.created_at,
        UnixMillis(50_000),
        "existing row keeps created_at"
    );
}

#[test]
fn rewriting_the_same_row_twice_in_one_transaction_does_not_bump_the_time() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let me = device();
    store
        .write_at(me, UnixMillis(1_000), |w| {
            w.put_vocabulary_term("React", "V")?;
            w.put_vocabulary_term("React", "W")
        })
        .unwrap();
    assert_eq!(
        row(&store, SettingsTable::VocabularyTerm, "React").updated_at,
        UnixMillis(1_000)
    );
}

// --- 받은 판 쓰기 ---

#[test]
fn put_received_writes_the_stamp_verbatim_and_keeps_the_creator() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let (me, other) = (device(), device());
    store
        .write_at(me, UnixMillis(1_000), |w| -> Result<()> {
            w.put_document("profiles", r#"{"default":"a"}"#)?;
            w.put_profile("work", "V", "{}")?;
            w.put_vocabulary_term("React", "V")?;
            w.put_replacement("쿠버", "V", "{}")?;
            Ok(())
        })
        .unwrap();
    let keys = [
        (SettingsTable::Document, "profiles"),
        (SettingsTable::Profile, "work"),
        (SettingsTable::VocabularyTerm, "React"),
        (SettingsTable::Replacement, "쿠버"),
    ];
    store
        .write_at(me, UnixMillis(2_000), |w| -> Result<()> {
            for (table, key) in keys {
                let mut r = received(table, key, 500, other);
                r.deleted_at = Some(UnixMillis(500));
                w.put_received(&r)?;
                w.put_received(&received(table, "new", 700, other))?;
            }
            Ok(())
        })
        .unwrap();
    for (table, key) in keys {
        let r = row(&store, table, key);
        // 받은 판은 이 기기 시각(1_000)보다 이르지만 그대로 쓴다 — 무엇이 이기는지는 talkloft-sync 가 정했다.
        assert_eq!(r.updated_at, UnixMillis(500), "{table:?}");
        assert_eq!(r.updated_by, other, "{table:?}");
        assert_eq!(r.deleted_at, Some(UnixMillis(500)), "{table:?}");
        assert_eq!(
            (r.device_id, r.created_at),
            (me, UnixMillis(1_000)),
            "{table:?}"
        );
        let new = row(&store, table, "new");
        assert_eq!(
            (new.device_id, new.created_at),
            (other, UnixMillis(700)),
            "{table:?}"
        );
        assert_eq!(new.position.is_some(), table.has_position(), "{table:?}");
        assert_eq!(new.body.is_some(), table.has_body(), "{table:?}");
    }
}

#[test]
fn put_received_rejects_a_position_position_between_would_not_make() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let mut r = received(SettingsTable::VocabularyTerm, "React", 1, device());
    r.position = Some("V0".to_owned());
    let err = store.write(device(), |w| w.put_received(&r)).unwrap_err();
    assert!(matches!(err, crate::Error::InvalidPosition), "{err:?}");
}

// --- 동기화 상태 표 ---

#[test]
fn sync_state_round_trips_and_disconnect_clears_only_the_state() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let (me, other) = (device(), device());
    store
        .write_at(me, UnixMillis(1_000), |w| -> Result<()> {
            w.put_vocabulary_term("React", "V")?;
            w.set_sync_connection("https://sync.example", "acct", me, UnixMillis(1_000))?;
            w.set_pull_seq(42, UnixMillis(1_000))?;
            w.set_sync_row(&SyncRowState {
                table: SettingsTable::VocabularyTerm,
                key: "React".to_owned(),
                server_seq: 41,
                synced: SyncStamp {
                    updated_at: UnixMillis(900),
                    updated_by: other,
                },
            })?;
            w.set_sync_scope(
                &SyncScopeState {
                    scope: "dictionary".to_owned(),
                    enabled: true,
                    held_reason: Some(r#"{"kind":"newer_schema"}"#.to_owned()),
                    held_from_seq: Some(40),
                },
                UnixMillis(1_000),
            )?;
            Ok(())
        })
        .unwrap();
    assert_eq!(
        store.sync_connection().unwrap(),
        Some(SyncConnection {
            server_url: "https://sync.example".to_owned(),
            account_id: "acct".to_owned(),
            device_id: me,
            pull_seq: 42,
        })
    );
    assert_eq!(store.sync_rows().unwrap()[0].server_seq, 41);
    assert_eq!(store.sync_rows().unwrap()[0].synced.updated_by, other);
    assert_eq!(store.sync_scopes().unwrap()[0].held_from_seq, Some(40));

    // 연결을 다시 걸어도 받은 순번은 그대로다.
    store
        .write_at(me, UnixMillis(2_000), |w| {
            w.set_sync_connection("https://other.example", "acct", me, UnixMillis(2_000))
        })
        .unwrap();
    assert_eq!(store.sync_connection().unwrap().unwrap().pull_seq, 42);

    store
        .write_at(me, UnixMillis(3_000), |w| w.clear_sync_state())
        .unwrap();
    assert_eq!(store.sync_connection().unwrap(), None);
    assert!(store.sync_rows().unwrap().is_empty());
    assert!(store.sync_scopes().unwrap().is_empty());
    assert_eq!(
        store.read_all().unwrap().vocabulary_terms.len(),
        1,
        "local values stay"
    );
}
