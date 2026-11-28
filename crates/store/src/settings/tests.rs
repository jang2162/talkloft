use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use rusqlite::Connection;
use rusqlite::config::DbConfig;
use rusqlite_migration::{M, Migrations};
use tempfile::TempDir;

use super::*;
use crate::types::DeviceId;

fn device() -> DeviceId {
    DeviceId::from_ulid(crate::types::next_ulid(std::time::SystemTime::now()).unwrap())
}

fn temp() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = SettingsStore::path_in(dir.path());
    (dir, path)
}

fn columns(conn: &Connection, table: &str) -> BTreeSet<String> {
    let mut stmt = conn
        .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
        .unwrap();
    stmt.query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

/// 시험용 다음 판. 지금 판까지는 실제 마이그레이션이고, 그 위에 `next` 하나를 더한다. 백업 이름은
/// `settings.db.bak-<지금 판>` 이다(지금 판이 바뀌면 아래 시험의 `bak-3` 도 함께 바꾼다).
fn next_version(next: &'static str) -> Migrations<'static> {
    let mut all = MIGRATION_SLICE.to_vec();
    all.push(M::up(next));
    Migrations::new(all)
}

/// [`next_version`] 의 판.
const NEXT: u32 = SETTINGS_SCHEMA_VERSION + 1;

fn put_term(store: &mut SettingsStore, device: DeviceId, term: &str, position: &str) {
    store
        .write(device, |w| w.put_vocabulary_term(term, position))
        .unwrap();
}

fn file_bytes(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

// --- 스키마 ---

#[test]
fn tables_match_storage_md() {
    let (_dir, path) = temp();
    let store = SettingsStore::open(&path).unwrap();
    // 2판(D-71)부터 항목·문서 행에 마지막으로 쓴 기기 updated_by 가 있다.
    let common = [
        "device_id",
        "created_at",
        "updated_at",
        "updated_by",
        "deleted_at",
    ];
    let with = |extra: &[&str]| {
        let mut all = set(extra);
        all.extend(common.iter().map(|c| (*c).to_owned()));
        all
    };
    // storage.md 「설정 DB」 표 + 공통 열.
    assert_eq!(
        columns(&store.conn, "settings_document"),
        with(&["name", "body"])
    );
    assert_eq!(
        columns(&store.conn, "profile"),
        with(&["id", "position", "body"])
    );
    assert_eq!(
        columns(&store.conn, "vocabulary_term"),
        with(&["term", "position"])
    );
    assert_eq!(
        columns(&store.conn, "replacement"),
        with(&["match_text", "position", "body"])
    );
    // settings_change 는 표의 열 + 규칙 14 의 updated_at + 넣은 순서 seq. 실제로 지우므로 deleted_at 이 없다.
    assert_eq!(
        columns(&store.conn, "settings_change"),
        set(&[
            "id",
            "seq",
            "created_at",
            "updated_at",
            "device_id",
            "source",
            "kinds",
            "before"
        ])
    );
    // 3판(D-76): 가져온 언어 팩. 동기화하지 않으므로 updated_by 가 없다.
    assert_eq!(
        columns(&store.conn, "language_pack"),
        set(&[
            "id",
            "device_id",
            "created_at",
            "updated_at",
            "deleted_at",
            "revision",
            "body"
        ])
    );
    // 3판: 판 올림 뒤 할 일. 끝내면 실제로 지우므로 공통 열이 없다(sync_state 와 같은 예외).
    assert_eq!(columns(&store.conn, "settings_upgrade"), set(&["step"]));
    let strict: i64 = store
        .conn
        .query_row(
            "SELECT count(*) FROM pragma_table_list WHERE schema = 'main' AND strict = 1 \
             AND name IN ('settings_document', 'profile', 'vocabulary_term', 'replacement', \
             'settings_change', 'language_pack', 'settings_upgrade')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(strict, 7);
}

/// 2판(D-71)에서 3판(D-76)으로: 판을 올리기 전에 `settings.db.bak-2` 를 남기고(distribution.md 「버전과 호환」), 행은
/// 그대로다. 1단계 처음 사전 네 줄처럼 2판에 있던 사용자 행이 3판에서도 사용자 행이다(D-76 「기존 사용자」).
#[test]
fn version_two_upgrades_to_three_with_a_backup_and_keeps_the_rows() {
    let (dir, path) = temp();
    let v2 = Migrations::new(MIGRATION_SLICE[..2].to_vec());
    let mut store = open_app(&path, &v2, 2).unwrap();
    let id = device();
    put_term(&mut store, id, "React", "V");
    drop(store);

    let store = SettingsStore::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), 3);
    assert_eq!(SETTINGS_SCHEMA_VERSION, 3);
    assert!(!store.created());
    let terms: Vec<String> = store
        .read_all()
        .unwrap()
        .vocabulary_terms
        .into_iter()
        .map(|row| row.term)
        .collect();
    assert_eq!(terms, ["React"]);
    let backup = Connection::open(dir.path().join("settings.db.bak-2")).unwrap();
    let version: u32 = backup
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 2);
    let has_packs: i64 = backup
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'language_pack'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(has_packs, 0, "the backup is the version 2 schema");
}

/// 3판으로 올릴 때 행이 있던 DB 에만 `phase1_dictionary` 할 일이 남는다. 새 DB 와 처음 값을 넣기 전에 멈춘 빈 2판 DB 는
/// 새 사용자와 같아 남지 않는다. 끝내면 지워지고 다시 열어도 생기지 않는다.
#[test]
fn only_a_used_database_gets_the_phase1_dictionary_step_and_finishing_it_removes_it() {
    let (_dir, path) = temp();
    let store = SettingsStore::open(&path).unwrap();
    assert!(store.pending_upgrades().unwrap().is_empty(), "new database");
    drop(store);

    let (_dir, path) = temp();
    let v2 = Migrations::new(MIGRATION_SLICE[..2].to_vec());
    drop(open_app(&path, &v2, 2).unwrap());
    let store = SettingsStore::open(&path).unwrap();
    assert!(
        store.pending_upgrades().unwrap().is_empty(),
        "empty version 2"
    );
    drop(store);

    let (_dir, path) = temp();
    let mut store = open_app(&path, &v2, 2).unwrap();
    let id = device();
    put_term(&mut store, id, "React", "V");
    store
        .write_at(id, UnixMillis(5), |w| w.delete_vocabulary_term("React"))
        .unwrap();
    drop(store);
    let mut store = SettingsStore::open(&path).unwrap();
    assert_eq!(
        store.pending_upgrades().unwrap(),
        [UPGRADE_PHASE1_DICTIONARY]
    );
    let earliest = store.write(id, |w| w.earliest_created_at()).unwrap();
    assert!(earliest.is_some(), "a tombstone still counts");
    assert!(
        store
            .write(id, |w| w.finish_upgrade(UPGRADE_PHASE1_DICTIONARY))
            .unwrap()
    );
    assert!(
        !store
            .write(id, |w| w.finish_upgrade(UPGRADE_PHASE1_DICTIONARY))
            .unwrap()
    );
    drop(store);
    let store = SettingsStore::open(&path).unwrap();
    assert!(
        store.pending_upgrades().unwrap().is_empty(),
        "finished stays finished"
    );
}

// --- 열기 ---

#[test]
fn open_creates_wal_db_with_busy_timeout() {
    let (_dir, path) = temp();
    let store = SettingsStore::open(&path).unwrap();
    assert!(path.exists());
    assert!(store.created());
    assert_eq!(store.schema_version().unwrap(), SETTINGS_SCHEMA_VERSION);
    let mode: String = store
        .conn
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    let timeout: i64 = store
        .conn
        .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
        .unwrap();
    assert_eq!(timeout, 5000);
    drop(store);

    let again = SettingsStore::open(&path).unwrap();
    assert!(!again.created(), "existing DB is not newly created");
}

#[test]
fn upgrade_backs_up_the_previous_version_first() {
    let (dir, path) = temp();
    let mut v1 = SettingsStore::open(&path).unwrap();
    let id = device();
    put_term(&mut v1, id, "Kubernetes", "V");
    drop(v1);

    let v2 = next_version("ALTER TABLE vocabulary_term ADD COLUMN note TEXT;");
    let store = open_app(&path, &v2, NEXT).unwrap();
    assert_eq!(store.schema_version().unwrap(), NEXT);
    assert!(!store.created());

    let backup = dir.path().join("settings.db.bak-3");
    assert!(backup.exists(), "backup before migration");
    let old = Connection::open(&backup).unwrap();
    let version: u32 = old
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        version, SETTINGS_SCHEMA_VERSION,
        "backup is the pre-upgrade schema"
    );
    let term: String = old
        .query_row("SELECT term FROM vocabulary_term", [], |r| r.get(0))
        .unwrap();
    assert_eq!(term, "Kubernetes");
    assert!(
        !columns(&old, "vocabulary_term").contains("note"),
        "backup taken before the migration ran"
    );
}

#[test]
fn backup_includes_commits_still_in_the_wal() {
    let (dir, path) = temp();
    let mut v1 = SettingsStore::open(&path).unwrap();
    put_term(&mut v1, device(), "Kubernetes", "V");
    // 닫을 때 WAL 을 본 파일로 옮겨 쓰지 않게 한다 — 앱이 비정상 종료한 뒤와 같다.
    v1.conn
        .set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
        .unwrap();
    drop(v1);
    assert!(dir.path().join("settings.db-wal").exists());

    let v2 = next_version("ALTER TABLE vocabulary_term ADD COLUMN note TEXT;");
    open_app(&path, &v2, NEXT).unwrap();
    let old = Connection::open(dir.path().join("settings.db.bak-3")).unwrap();
    let count: i64 = old
        .query_row("SELECT count(*) FROM vocabulary_term", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn backup_does_not_overwrite_an_earlier_one() {
    let (dir, path) = temp();
    drop(SettingsStore::open(&path).unwrap());
    let earlier = dir.path().join("settings.db.bak-3");
    std::fs::write(&earlier, b"earlier backup").unwrap();

    let v2 = next_version("ALTER TABLE vocabulary_term ADD COLUMN note TEXT;");
    open_app(&path, &v2, NEXT).unwrap();
    assert_eq!(file_bytes(&earlier), b"earlier backup");
    assert!(dir.path().join("settings.db.bak-3-2").exists());
}

/// 판 올리기가 계속 실패해도 원본이 그대로면 백업이 하나뿐이다(D-41). 원본이 바뀌면 다음 실패 때 새로 만든다.
#[test]
fn repeated_failed_upgrades_reuse_the_backup_until_the_db_changes() {
    let (dir, path) = temp();
    let mut v1 = SettingsStore::open(&path).unwrap();
    put_term(&mut v1, device(), "Kubernetes", "V");
    drop(v1);
    let broken = next_version("ALTER TABLE no_such_table ADD COLUMN x TEXT;");
    let backups = || {
        let mut names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.contains(".bak-"))
            .collect();
        names.sort();
        names
    };

    assert!(open_app(&path, &broken, NEXT).is_err());
    let first = file_bytes(&dir.path().join("settings.db.bak-3"));
    assert!(open_app(&path, &broken, NEXT).is_err());
    assert!(open_app(&path, &broken, NEXT).is_err());
    assert_eq!(
        backups(),
        ["settings.db.bak-3"],
        "same content, no new backup"
    );
    assert_eq!(file_bytes(&dir.path().join("settings.db.bak-3")), first);

    // 이 판을 아는 실행 파일(이전 버전 앱)이 그사이에 썼다. 커밋이 아직 WAL 에만 있어도 바뀐 것으로 본다.
    let mut v1 = SettingsStore::open(&path).unwrap();
    put_term(&mut v1, device(), "Terraform", "V");
    v1.conn
        .set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
        .unwrap();
    drop(v1);
    assert!(open_app(&path, &broken, NEXT).is_err());
    assert_eq!(backups(), ["settings.db.bak-3", "settings.db.bak-3-2"]);
    let newer = Connection::open(dir.path().join("settings.db.bak-3-2")).unwrap();
    let count: i64 = newer
        .query_row("SELECT count(*) FROM vocabulary_term", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 2);
    drop(newer);

    // 비교는 백업 옆에 파일을 남기지 않는다.
    assert!(open_app(&path, &broken, NEXT).is_err());
    assert_eq!(backups(), ["settings.db.bak-3", "settings.db.bak-3-2"]);
}

/// 행 수는 그대로이고 값만 바뀐 원본(UPDATE)도 바뀐 것으로 본다(D-41). 행 수가 달라지는 경우만 보면 값 비교가
/// 깨져도 시험이 통과한다.
#[test]
fn failed_upgrade_backs_up_again_when_only_a_value_changed() {
    let (dir, path) = temp();
    let id = device();
    let mut v1 = SettingsStore::open(&path).unwrap();
    put_term(&mut v1, id, "Kubernetes", "V");
    drop(v1);
    let broken = next_version("ALTER TABLE no_such_table ADD COLUMN x TEXT;");

    assert!(open_app(&path, &broken, NEXT).is_err());
    assert!(dir.path().join("settings.db.bak-3").exists());

    let mut v1 = SettingsStore::open(&path).unwrap();
    put_term(&mut v1, id, "Kubernetes", "W");
    let count: i64 = v1
        .conn
        .query_row("SELECT count(*) FROM vocabulary_term", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1, "same row, new value");
    drop(v1);
    assert!(open_app(&path, &broken, NEXT).is_err());
    assert!(dir.path().join("settings.db.bak-3-2").exists());
}

#[test]
fn fresh_db_is_not_backed_up() {
    let (dir, path) = temp();
    drop(SettingsStore::open(&path).unwrap());
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(
        names.iter().all(|n| !n.contains(".bak-")),
        "nothing to back up at version 0: {names:?}"
    );
}

#[test]
fn newer_schema_is_not_opened_or_touched() {
    let (dir, path) = temp();
    let v2 = next_version("ALTER TABLE vocabulary_term ADD COLUMN note TEXT;");
    drop(open_app(&path, &v2, NEXT).unwrap());
    // 열 때 남은 -wal·-shm 은 닫으면서 정리된다. 본 파일만 비교한다.
    let before = file_bytes(&path);

    for result in [
        SettingsStore::open(&path),
        SettingsStore::open_read_only(&path).map(|ro| ro.0),
        SettingsStore::open_existing(&path),
    ] {
        assert!(
            matches!(
                result,
                Err(SettingsOpenError::TooNew {
                    found: NEXT,
                    supported: SETTINGS_SCHEMA_VERSION
                })
            ),
            "{:?}",
            result.err()
        );
    }
    assert_eq!(file_bytes(&path), before, "newer DB left byte-for-byte");
    assert!(!dir.path().join("settings.db.bak-3").exists());
}

#[test]
fn failed_upgrade_is_reported_and_rolled_back() {
    let (dir, path) = temp();
    let mut v1 = SettingsStore::open(&path).unwrap();
    put_term(&mut v1, device(), "Kubernetes", "V");
    drop(v1);

    let broken = next_version("ALTER TABLE no_such_table ADD COLUMN x TEXT;");
    let err = open_app(&path, &broken, NEXT).err().unwrap();
    assert!(
        matches!(err, SettingsOpenError::UpgradeFailed(_)),
        "{err:?}"
    );
    assert!(dir.path().join("settings.db.bak-3").exists());

    let store = SettingsStore::open(&path).unwrap();
    assert_eq!(
        store.schema_version().unwrap(),
        SETTINGS_SCHEMA_VERSION,
        "migration rolled back"
    );
    assert_eq!(store.read_all().unwrap().vocabulary_terms.len(), 1);
}

#[test]
fn not_a_database_is_unreadable_and_left_alone() {
    let (_dir, path) = temp();
    let garbage =
        b"this is not an sqlite database, just some bytes long enough to have a header....";
    std::fs::write(&path, garbage).unwrap();
    for result in [
        SettingsStore::open(&path),
        SettingsStore::open_read_only(&path).map(|ro| ro.0),
        SettingsStore::open_existing(&path),
    ] {
        assert!(
            matches!(result, Err(SettingsOpenError::Unreadable(_))),
            "{:?}",
            result.err()
        );
    }
    assert_eq!(file_bytes(&path), garbage);
}

#[test]
fn cli_opens_neither_create_nor_upgrade() {
    let (_dir, path) = temp();
    for result in [
        SettingsStore::open_read_only(&path).map(|ro| ro.0),
        SettingsStore::open_existing(&path),
    ] {
        assert!(matches!(result, Err(SettingsOpenError::Missing)));
    }
    assert!(!path.exists(), "CLI does not create the settings DB");

    // 판 0(빈 DB)은 앱이 아직 올리지 않은 것이다.
    Connection::open(&path)
        .unwrap()
        .execute_batch("CREATE TABLE t (x INTEGER);")
        .unwrap();
    for result in [
        SettingsStore::open_read_only(&path).map(|ro| ro.0),
        SettingsStore::open_existing(&path),
    ] {
        assert!(
            matches!(
                result,
                Err(SettingsOpenError::TooOld {
                    found: 0,
                    supported: SETTINGS_SCHEMA_VERSION
                })
            ),
            "{:?}",
            result.err()
        );
    }
    let version: u32 = Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 0, "CLI does not migrate");
}

#[test]
fn read_only_open_cannot_write() {
    let (_dir, path) = temp();
    drop(SettingsStore::open(&path).unwrap());
    let mut ro = SettingsStore::open_read_only(&path).unwrap();
    assert!(!ro.created());
    assert!(ro.read_all().unwrap().vocabulary_terms.is_empty());
    // 바깥에서는 `write` 를 부를 수 없다(`ReadOnlySettingsStore` 의 compile_fail 문서 시험). 안쪽 연결도
    // 읽기 전용으로 열렸는지 본다.
    let err = ro.0.write(device(), |w| w.put_vocabulary_term("x", "V"));
    assert!(err.is_err());

    let mut rw = SettingsStore::open_existing(&path).unwrap();
    put_term(&mut rw, device(), "x", "V");
    assert_eq!(ro.read_all().unwrap().vocabulary_terms.len(), 1);
}

// --- 옆으로 옮기기 ---

fn zoned(text: &str) -> Zoned {
    text.parse().unwrap()
}

#[test]
fn move_aside_moves_the_wal_pair_with_the_same_suffix() {
    let (dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    store
        .write(device(), |w| {
            w.put_document("config", r#"{"language":"ko"}"#)
        })
        .unwrap();
    store
        .conn
        .set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
        .unwrap();
    drop(store);
    let wal = dir.path().join("settings.db-wal");
    assert!(wal.exists(), "commit still lives in the WAL");
    let wal_bytes = file_bytes(&wal);

    let now = zoned("2026-10-17T09:05:03+09:00[+09:00]");
    let moved = SettingsStore::move_aside_at(&path, &now).unwrap();
    assert_eq!(
        moved,
        dir.path().join("settings.db.unreadable-20261017-090503")
    );
    assert!(!path.exists());
    assert!(!wal.exists());
    assert!(!dir.path().join("settings.db-shm").exists());
    assert_eq!(
        file_bytes(
            &dir.path()
                .join("settings.db.unreadable-20261017-090503-wal")
        ),
        wal_bytes
    );
    assert!(
        dir.path()
            .join("settings.db.unreadable-20261017-090503-shm")
            .exists()
    );

    // 옮긴 파일을 그대로 열면 WAL 에만 있던 커밋까지 보인다(`settings export --db`).
    let old = SettingsStore::open_read_only(&moved).unwrap();
    let docs = old.read_all().unwrap().documents;
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].body.expose(), r#"{"language":"ko"}"#);
    drop(old);

    // 새 설정 DB는 옛 WAL 과 짝지어지지 않는다.
    let fresh = SettingsStore::open(&path).unwrap();
    assert!(fresh.created());
    assert!(fresh.read_all().unwrap().documents.is_empty());
}

#[test]
fn move_aside_never_overwrites() {
    let (dir, path) = temp();
    let now = zoned("2026-10-17T09:05:03+09:00[+09:00]");
    std::fs::write(&path, b"first").unwrap();
    let first = SettingsStore::move_aside_at(&path, &now).unwrap();
    std::fs::write(&path, b"second").unwrap();
    std::fs::write(dir.path().join("settings.db-wal"), b"second wal").unwrap();
    let second = SettingsStore::move_aside_at(&path, &now).unwrap();

    assert_ne!(first, second);
    assert_eq!(file_bytes(&first), b"first");
    assert_eq!(file_bytes(&second), b"second");
    assert_eq!(
        second,
        dir.path().join("settings.db.unreadable-20261017-090503-2")
    );
    assert_eq!(
        file_bytes(
            &dir.path()
                .join("settings.db.unreadable-20261017-090503-2-wal")
        ),
        b"second wal"
    );
}

#[test]
fn move_aside_without_a_db_fails_without_moving() {
    let (dir, path) = temp();
    std::fs::write(dir.path().join("settings.db-wal"), b"orphan").unwrap();
    assert!(SettingsStore::move_aside(&path).is_err());
    assert!(dir.path().join("settings.db-wal").exists());
}

// --- 읽기·쓰기 ---

#[test]
fn read_all_returns_live_rows_in_position_then_key_order() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let id = device();
    store
        .write(id, |w| {
            w.put_document("profiles", r#"{"default":"dev"}"#)?;
            w.put_document("config", "{}")?;
            w.put_profile("slack", "W", r#"{"match":{"app":"Slack"}}"#)?;
            w.put_profile("dev", "V", "{}")?;
            // 같은 position 이면 키 순.
            w.put_vocabulary_term("b", "V")?;
            w.put_vocabulary_term("a", "V")?;
            w.put_vocabulary_term("first", "1")?;
            w.put_replacement("쿠버", "V", r#"{"to":"Kubernetes"}"#)?;
            w.put_replacement("gone", "W", r#"{"to":"x"}"#)?;
            w.delete_replacement("gone")?;
            Ok::<_, Error>(())
        })
        .unwrap();

    let snap = store.read_all().unwrap();
    let names: Vec<_> = snap.documents.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["config", "profiles"]);
    let profiles: Vec<_> = snap.profiles.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(profiles, ["dev", "slack"]);
    assert_eq!(
        snap.profiles[1].body.expose(),
        r#"{"match":{"app":"Slack"}}"#
    );
    let terms: Vec<_> = snap
        .vocabulary_terms
        .iter()
        .map(|t| t.term.as_str())
        .collect();
    assert_eq!(terms, ["first", "a", "b"]);
    assert_eq!(snap.replacements.len(), 1, "tombstone excluded");
    assert_eq!(snap.replacements[0].match_text, "쿠버");

    let doc = &snap.documents[0];
    assert_eq!(doc.device_id, id);
    assert_eq!(doc.created_at, doc.updated_at);
    assert_eq!(doc.deleted_at, None);
    // 본문은 사용자가 쓴 설정이라 Debug 에 내용이 나오지 않는다.
    assert!(!format!("{snap:?}").contains("Slack"));
}

#[test]
fn tombstone_then_put_revives_the_same_row() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let first_device = device();
    put_term(&mut store, first_device, "Kubernetes", "V");
    let created: i64 = store
        .conn
        .query_row("SELECT created_at FROM vocabulary_term", [], |r| r.get(0))
        .unwrap();

    std::thread::sleep(Duration::from_millis(5));
    let deleted = store
        .write(device(), |w| w.delete_vocabulary_term("Kubernetes"))
        .unwrap();
    assert!(deleted);
    assert!(store.read_all().unwrap().vocabulary_terms.is_empty());
    let (deleted_at, updated_at): (Option<i64>, i64) = store
        .conn
        .query_row(
            "SELECT deleted_at, updated_at FROM vocabulary_term WHERE term = 'Kubernetes'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(deleted_at, Some(updated_at), "row kept as a tombstone");
    assert!(updated_at > created);
    let again = store
        .write(device(), |w| w.delete_vocabulary_term("Kubernetes"))
        .unwrap();
    assert!(!again, "already deleted");

    std::thread::sleep(Duration::from_millis(5));
    put_term(&mut store, device(), "Kubernetes", "W");
    let snap = store.read_all().unwrap();
    assert_eq!(snap.vocabulary_terms.len(), 1);
    let term = &snap.vocabulary_terms[0];
    assert_eq!(term.created_at.0, created, "revived, not recreated");
    assert_eq!(term.device_id, first_device, "device_id is the creator's");
    assert_eq!(term.deleted_at, None);
    assert_eq!(term.position, "W");
    assert!(term.updated_at.0 > updated_at);
    let rows: i64 = store
        .conn
        .query_row("SELECT count(*) FROM vocabulary_term", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 1);
}

#[test]
fn every_item_table_tombstones_and_revives() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let id = device();
    store
        .write(id, |w| {
            w.put_document("config", "{}")?;
            w.put_profile("dev", "V", "{}")?;
            w.put_replacement("쿠버", "V", "{}")?;
            assert!(w.delete_document("config")?);
            assert!(w.delete_profile("dev")?);
            assert!(w.delete_replacement("쿠버")?);
            assert_eq!(w.read_all()?, SettingsSnapshot::default());
            assert!(w.put_document("config", "{}")?);
            assert!(w.put_profile("dev", "V", "{}")?);
            assert!(w.put_replacement("쿠버", "V", "{}")?);
            Ok::<_, Error>(())
        })
        .unwrap();
    let snap = store.read_all().unwrap();
    assert_eq!(
        (
            snap.documents.len(),
            snap.profiles.len(),
            snap.replacements.len()
        ),
        (1, 1, 1)
    );
}

#[test]
fn unchanged_put_does_not_touch_the_row() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let id = device();
    store
        .write(id, |w| w.put_profile("dev", "V", r#"{"a":1}"#))
        .unwrap();
    let before = store.read_all().unwrap().profiles[0].clone();
    std::thread::sleep(Duration::from_millis(5));
    let changed = store
        .write(id, |w| w.put_profile("dev", "V", r#"{"a":1}"#))
        .unwrap();
    assert!(!changed);
    assert_eq!(store.read_all().unwrap().profiles[0], before);

    let changed = store
        .write(id, |w| w.put_profile("dev", "V", r#"{"a":2}"#))
        .unwrap();
    assert!(changed);
    let after = &store.read_all().unwrap().profiles[0];
    assert!(after.updated_at > before.updated_at);
    assert_eq!(after.created_at, before.created_at);
}

#[derive(Debug)]
struct Invalid;

impl From<Error> for Invalid {
    fn from(_: Error) -> Self {
        Invalid
    }
}

#[test]
fn failed_validation_rolls_back_everything() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let result: Result<(), Invalid> = store.write(device(), |w| {
        w.put_document("config", "{}")?;
        w.put_vocabulary_term("x", "V")?;
        w.record_change(SettingsChangeSource::Import, &["config"], "{}")?;
        // 검증 실패.
        Err(Invalid)
    });
    assert!(result.is_err());
    assert_eq!(store.read_all().unwrap(), SettingsSnapshot::default());
    assert!(store.recent_changes(10).unwrap().is_empty());
}

#[test]
fn rows_written_in_one_transaction_share_one_timestamp() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    store
        .write(device(), |w| {
            w.put_document("config", "{}")?;
            std::thread::sleep(Duration::from_millis(5));
            w.put_vocabulary_term("x", "V")?;
            w.record_change(
                SettingsChangeSource::Import,
                &["config", "dictionary"],
                "{}",
            )
        })
        .unwrap();
    let snap = store.read_all().unwrap();
    let change = &store.recent_changes(1).unwrap()[0];
    assert_eq!(
        snap.documents[0].updated_at,
        snap.vocabulary_terms[0].updated_at
    );
    assert_eq!(change.created_at, snap.documents[0].created_at);
}

// --- 변경 기록 ---

#[test]
fn settings_change_keeps_the_latest_50() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let id = device();
    let mut ids = Vec::new();
    for i in 0..SETTINGS_CHANGE_KEEP {
        let change = store
            .write(id, |w| {
                w.record_change(
                    SettingsChangeSource::Import,
                    &["dictionary"],
                    &format!(r#"{{"n":{i}}}"#),
                )
            })
            .unwrap();
        ids.push(change.id);
    }
    assert_eq!(store.recent_changes(100).unwrap().len(), 50);
    assert!(store.get_change(&ids[0]).unwrap().is_some());

    // 51번째.
    let newest = store
        .write(id, |w| {
            w.record_change(SettingsChangeSource::Undo, &["config", "profiles"], "{}")
        })
        .unwrap();
    let all = store.recent_changes(100).unwrap();
    assert_eq!(all.len(), 50);
    assert_eq!(all[0], newest, "newest first");
    assert_eq!(all[49].id, ids[1]);
    assert!(store.get_change(&ids[0]).unwrap().is_none(), "oldest gone");
    let rows: i64 = store
        .conn
        .query_row("SELECT count(*) FROM settings_change", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 50, "deleted for real, not tombstoned");

    // 50개 지우기를 여러 번 지나도 넣은 순서가 겹치지 않는다(`seq` 를 행 수로 세면 52번째에서 겹친다).
    let mut last = newest.clone();
    for i in 0..9 {
        last = store
            .write(id, |w| {
                w.record_change(
                    SettingsChangeSource::AgentApply,
                    &["dictionary"],
                    &format!(r#"{{"more":{i}}}"#),
                )
            })
            .unwrap();
    }
    let all = store.recent_changes(100).unwrap();
    assert_eq!(all.len(), 50);
    assert_eq!(all[0], last, "the 60th is newest");
    assert_eq!(all[49].id, ids[10]);

    let got = store.get_change(&newest.id).unwrap().unwrap();
    assert_eq!(got.kinds, ["config", "profiles"]);
    assert_eq!(got.source, SettingsChangeSource::Undo);
    assert_eq!(got.device_id, id);
    assert_eq!(store.recent_changes(3).unwrap().len(), 3);
}

#[test]
fn change_can_be_read_inside_the_write() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let id = device();
    let change = store
        .write(id, |w| {
            w.record_change(
                SettingsChangeSource::AgentApply,
                &["prompt_rules"],
                r#"{"prompt_rules":"old"}"#,
            )
        })
        .unwrap();
    store
        .write(id, |w| {
            let found = w.get_change(&change.id)?.unwrap();
            assert_eq!(found.before.expose(), r#"{"prompt_rules":"old"}"#);
            assert_eq!(w.recent_changes(10)?.len(), 1);
            Ok::<_, Error>(())
        })
        .unwrap();
}

// --- 다른 연결 ---

#[test]
fn data_version_changes_only_for_the_other_connection() {
    let (_dir, path) = temp();
    let mut app = SettingsStore::open(&path).unwrap();
    let cli_reader = SettingsStore::open_read_only(&path).unwrap();
    let mut cli = SettingsStore::open_existing(&path).unwrap();

    let app_before = app.data_version().unwrap();
    let reader_before = cli_reader.data_version().unwrap();
    put_term(&mut app, device(), "own", "V");
    assert_eq!(
        app.data_version().unwrap(),
        app_before,
        "own commit does not change data_version"
    );
    let reader_after = cli_reader.data_version().unwrap();
    assert_ne!(
        reader_after, reader_before,
        "other connection sees a change"
    );

    let cli_before = cli.data_version().unwrap();
    put_term(&mut cli, device(), "from-cli", "W");
    assert_ne!(
        app.data_version().unwrap(),
        app_before,
        "app notices CLI write"
    );
    assert_eq!(cli.data_version().unwrap(), cli_before);
}

#[test]
fn concurrent_writers_wait_and_build_on_each_other() {
    let (_dir, path) = temp();
    let mut setup = SettingsStore::open(&path).unwrap();
    setup
        .write(device(), |w| w.put_document("config", "[]"))
        .unwrap();
    drop(setup);

    // 둘 다 「지금 문서를 읽고 → 한 칸 더해 → 쓴다」. 잠금 없이 읽으면 한쪽이 다른 쪽을 덮어 하나가 사라진다.
    fn append(store: &mut SettingsStore, item: &str, hold: Option<(&Barrier, Duration)>) {
        store
            .write(device(), |w| {
                let snap = w.read_all()?;
                let mut list: Vec<String> =
                    serde_json::from_str(snap.documents[0].body.expose()).unwrap();
                if let Some((barrier, hold)) = hold {
                    // 잠금을 잡은 채로 다른 쪽이 쓰기를 시작하게 한다.
                    barrier.wait();
                    std::thread::sleep(hold);
                }
                list.push(item.to_owned());
                w.put_document("config", &serde_json::to_string(&list).unwrap())
            })
            .unwrap();
    }

    let barrier = Arc::new(Barrier::new(2));
    let hold = Duration::from_millis(300);
    let first = {
        let path = path.clone();
        let barrier = barrier.clone();
        std::thread::spawn(move || {
            let mut app = SettingsStore::open(&path).unwrap();
            append(&mut app, "app", Some((&barrier, hold)));
        })
    };
    let mut cli = SettingsStore::open_existing(&path).unwrap();
    barrier.wait();
    let started = Instant::now();
    append(&mut cli, "cli", None);
    let waited = started.elapsed();
    first.join().unwrap();

    assert!(
        waited >= hold / 2,
        "second writer waited for the lock ({waited:?})"
    );
    let snap = cli.read_all().unwrap();
    let list: Vec<String> = serde_json::from_str(snap.documents[0].body.expose()).unwrap();
    assert_eq!(list, ["app", "cli"], "neither write was lost");
}

#[test]
fn positions_sort_the_same_in_sqlite() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let mut intended: Vec<(String, String)> = Vec::new();
    // 끝·앞·가운데에 번갈아 넣는다.
    for i in 0..300_usize {
        let index = match i % 3 {
            0 => intended.len(),
            1 => 0,
            _ => intended.len() / 2,
        };
        let before = index.checked_sub(1).map(|j| intended[j].1.as_str());
        let after = intended.get(index).map(|e| e.1.as_str());
        let position = position_between(before, after).unwrap();
        intended.insert(index, (format!("term{i}"), position));
    }
    store
        .write(device(), |w| {
            for (term, position) in &intended {
                w.put_vocabulary_term(term, position)?;
            }
            Ok::<_, Error>(())
        })
        .unwrap();
    let got: Vec<String> = store
        .read_all()
        .unwrap()
        .vocabulary_terms
        .into_iter()
        .map(|t| t.term)
        .collect();
    let want: Vec<String> = intended.into_iter().map(|e| e.0).collect();
    assert_eq!(got, want);
}

// --- 수정 회차 1 ---

#[test]
fn newer_schema_with_a_leftover_wal_is_left_alone() {
    let (dir, path) = temp();
    let v2 = next_version("ALTER TABLE vocabulary_term ADD COLUMN note TEXT;");
    let mut store = open_app(&path, &v2, NEXT).unwrap();
    put_term(&mut store, device(), "Kubernetes", "V");
    // 더 새 판 앱이 비정상 종료해 커밋(판 올리기 포함)이 아직 WAL 에만 있다.
    store
        .conn
        .set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
        .unwrap();
    drop(store);
    let wal = dir.path().join("settings.db-wal");
    let main_before = file_bytes(&path);
    let wal_before = file_bytes(&wal);
    assert!(!wal_before.is_empty());

    for result in [
        SettingsStore::open(&path),
        SettingsStore::open_read_only(&path).map(|ro| ro.0),
        SettingsStore::open_existing(&path),
    ] {
        assert!(
            matches!(
                result,
                Err(SettingsOpenError::TooNew {
                    found: NEXT,
                    supported: SETTINGS_SCHEMA_VERSION
                })
            ),
            "{:?}",
            result.err()
        );
    }
    assert_eq!(file_bytes(&path), main_before, "main file not checkpointed");
    assert_eq!(file_bytes(&wal), wal_before, "WAL kept as it was");
}

#[test]
fn settings_change_order_follows_insertion_even_if_the_clock_went_back() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let id = device();
    for i in 0..SETTINGS_CHANGE_KEEP {
        store
            .write(id, |w| {
                w.record_change(
                    SettingsChangeSource::Import,
                    &["dictionary"],
                    &format!(r#"{{"n":{i}}}"#),
                )
            })
            .unwrap();
    }
    // 앞의 50개를 시계가 훨씬 앞서 있던 때 쓴 것으로 만든다(다른 프로세스의 ULID 도 그 시각으로).
    let future = UnixMillis::now().0 + 1_000_000_000;
    let ids: Vec<(i64, String)> = {
        let mut stmt = store
            .conn
            .prepare("SELECT seq, id FROM settings_change ORDER BY seq")
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    for (n, (seq, old)) in ids.iter().enumerate() {
        let new_id = ulid::Ulid::from_parts((future + n as i64) as u64, 0).to_string();
        store
            .conn
            .execute(
                "UPDATE settings_change SET created_at = ?1, updated_at = ?1, id = ?2 WHERE id = ?3",
                rusqlite::params![future + n as i64, new_id, old],
            )
            .unwrap();
        assert_eq!(*seq, n as i64 + 1);
    }
    let oldest: String = store
        .conn
        .query_row("SELECT id FROM settings_change WHERE seq = 1", [], |r| {
            r.get(0)
        })
        .unwrap();
    let second: String = store
        .conn
        .query_row("SELECT id FROM settings_change WHERE seq = 2", [], |r| {
            r.get(0)
        })
        .unwrap();

    let newest = store
        .write(id, |w| {
            w.record_change(SettingsChangeSource::Undo, &["dictionary"], "{}")
        })
        .unwrap();
    assert!(
        store.get_change(&newest.id).unwrap().is_some(),
        "just-recorded change survives"
    );
    let all = store.recent_changes(100).unwrap();
    assert_eq!(all.len(), 50);
    assert_eq!(all[0].id, newest.id, "newest by insertion comes first");
    assert_eq!(all[49].id.to_string(), second);
    assert!(
        store
            .get_change(&oldest.parse().unwrap())
            .unwrap()
            .is_none(),
        "first inserted is the one removed"
    );
}

#[test]
fn read_all_is_one_snapshot_even_if_another_connection_commits_midway() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    // 첫 SELECT(문서)가 VM 단계를 넉넉히 밟도록 행을 많이 둔다.
    store
        .write(device(), |w| {
            for i in 0..200 {
                w.put_document(&format!("doc{i:03}"), "{}")?;
            }
            Ok::<_, Error>(())
        })
        .unwrap();

    // 읽는 연결의 VM 단계마다 불린다. BEGIN 은 몇 단계뿐이라 20번째 부름은 문서 SELECT 도중이다 — 그때
    // 다른 연결이 다른 테이블(용어)에 커밋한다.
    let mut other = Some(SettingsStore::open_existing(&path).unwrap());
    let writer = device();
    let mut calls = 0;
    store
        .conn
        .progress_handler(
            1,
            Some(move || {
                calls += 1;
                if calls == 20
                    && let Some(mut other) = other.take()
                {
                    other
                        .write(writer, |w| w.put_vocabulary_term("midway", "V"))
                        .unwrap();
                }
                false
            }),
        )
        .unwrap();
    let snap = store.read_all().unwrap();
    store
        .conn
        .progress_handler(1, None::<fn() -> bool>)
        .unwrap();

    assert_eq!(snap.documents.len(), 200);
    assert!(
        snap.vocabulary_terms.is_empty(),
        "a commit during the read does not leak into the snapshot"
    );
    assert_eq!(
        store.read_all().unwrap().vocabulary_terms.len(),
        1,
        "the commit did happen during the first read"
    );
}

#[test]
fn put_rejects_positions_position_between_would_not_make() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    for bad in ["", "V0", "a-b", "가"] {
        let results: [Result<bool>; 3] = [
            store.write(device(), |w| w.put_profile("dev", bad, "{}")),
            store.write(device(), |w| w.put_vocabulary_term("t", bad)),
            store.write(device(), |w| w.put_replacement("m", bad, "{}")),
        ];
        for result in results {
            assert!(
                matches!(result, Err(Error::InvalidPosition)),
                "{bad:?}: {result:?}"
            );
        }
    }
    assert_eq!(store.read_all().unwrap(), SettingsSnapshot::default());
}

type Put = fn(&SettingsWrite<'_>, &str, &str) -> Result<bool>;
type Stamp = fn(&SettingsSnapshot) -> UnixMillis;

#[test]
fn unchanged_put_does_not_touch_any_kind_of_row() {
    // (이름, 넣기, 행의 updated_at, position 이 행에 있나, body 가 행에 있나)
    let cases: [(&str, Put, Stamp, bool, bool); 4] = [
        (
            "document",
            |w, _, body| w.put_document("config", body),
            |s| s.documents[0].updated_at,
            false,
            true,
        ),
        (
            "profile",
            |w, pos, body| w.put_profile("dev", pos, body),
            |s| s.profiles[0].updated_at,
            true,
            true,
        ),
        (
            "vocabulary_term",
            |w, pos, _| w.put_vocabulary_term("t", pos),
            |s| s.vocabulary_terms[0].updated_at,
            true,
            false,
        ),
        (
            "replacement",
            |w, pos, body| w.put_replacement("m", pos, body),
            |s| s.replacements[0].updated_at,
            true,
            true,
        ),
    ];
    for (name, put, stamp, has_position, has_body) in cases {
        let (_dir, path) = temp();
        let mut store = SettingsStore::open(&path).unwrap();
        let id = device();
        assert!(store.write(id, |w| put(w, "V", r#"{"a":1}"#)).unwrap());
        let first = stamp(&store.read_all().unwrap());

        std::thread::sleep(Duration::from_millis(5));
        assert!(
            !store.write(id, |w| put(w, "V", r#"{"a":1}"#)).unwrap(),
            "{name}: same values report no change"
        );
        assert_eq!(
            stamp(&store.read_all().unwrap()),
            first,
            "{name}: updated_at untouched"
        );

        if has_body {
            assert!(store.write(id, |w| put(w, "V", r#"{"a":2}"#)).unwrap());
            assert!(stamp(&store.read_all().unwrap()) > first, "{name}: body");
        }
        if has_position {
            std::thread::sleep(Duration::from_millis(5));
            let before = stamp(&store.read_all().unwrap());
            assert!(store.write(id, |w| put(w, "W", r#"{"a":2}"#)).unwrap());
            assert!(
                stamp(&store.read_all().unwrap()) > before,
                "{name}: position"
            );
        }
    }
}

#[test]
fn is_empty_counts_tombstones_and_change_records() {
    let (_dir, path) = temp();
    let mut store = SettingsStore::open(&path).unwrap();
    let id = device();
    assert!(store.is_empty().unwrap());
    assert!(store.write(id, |w| w.is_empty()).unwrap());

    // 항목을 넣었다 지워도 톰스톤이 남아 비어 있지 않다.
    put_term(&mut store, id, "React", "V");
    store
        .write(id, |w| w.delete_vocabulary_term("React"))
        .unwrap();
    assert!(store.read_all().unwrap().vocabulary_terms.is_empty());
    assert!(!store.is_empty().unwrap());

    for (table, write) in [
        ("settings_document", 0),
        ("profile", 1),
        ("replacement", 2),
        ("settings_change", 3),
    ] {
        let (_dir, path) = temp();
        let mut store = SettingsStore::open(&path).unwrap();
        store
            .write(id, |w| -> Result<()> {
                match write {
                    0 => drop(w.put_document("config", "{}")?),
                    1 => drop(w.put_profile("p", "V", "{}")?),
                    2 => drop(w.put_replacement("m", "V", "{}")?),
                    _ => drop(w.record_change(SettingsChangeSource::Import, &[], "{}")?),
                }
                Ok(())
            })
            .unwrap();
        assert!(!store.is_empty().unwrap(), "{table}");
        assert!(!store.write(id, |w| w.is_empty()).unwrap(), "{table}");
    }
}
