//! 도는 원본과 마지막 이름 바꾸기처럼 밖에서 끼어들 수 없는 자리의 시험.

use super::*;

fn source(dir: &Path) -> (PathBuf, Connection) {
    let path = dir.join("sync.db");
    let conn = Connection::open(&path).unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    conn.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    conn.execute_batch("CREATE TABLE t (v BLOB)").unwrap();
    write(&conn, 300);
    (path, conn)
}

fn write(conn: &Connection, rows: u32) {
    for _ in 0..rows {
        conn.execute("INSERT INTO t VALUES (randomblob(200))", [])
            .unwrap();
    }
}

fn still_running(result: anyhow::Result<()>) {
    let error = result.expect_err("a changed source must fail").to_string();
    assert!(
        error.contains("still running") && error.contains("sync.db"),
        "{error}"
    );
}

#[test]
fn an_unchanged_source_with_a_wal_is_copied() {
    let dir = tempfile::tempdir().unwrap();
    let (path, _conn) = source(dir.path());
    copy_database(&path, &dir.path().join("copy.db")).unwrap();
}

/// 복사한 뒤 원본이 체크포인트하고 새로 쓴다.
#[test]
fn a_checkpoint_after_the_copy_fails_it() {
    let dir = tempfile::tempdir().unwrap();
    let (path, conn) = source(dir.path());
    still_running(copy_database_with(
        &path,
        &dir.path().join("copy.db"),
        || {
            conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                .unwrap();
            write(&conn, 1);
        },
    ));
}

/// 복사 사이에 원본이 정상 종료해 `-wal` 이 사라진다.
#[test]
fn a_wal_that_disappears_fails_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let (path, conn) = source(dir.path());
    still_running(copy_database_with(
        &path,
        &dir.path().join("copy.db"),
        || {
            drop(conn);
            assert!(!dir.path().join("sync.db-wal").exists());
        },
    ));
}

#[test]
fn a_wal_that_appears_fails_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let (path, conn) = source(dir.path());
    drop(conn);
    still_running(copy_database_with(
        &path,
        &dir.path().join("copy.db"),
        || {
            std::fs::write(dir.path().join("sync.db-wal"), b"new").unwrap();
        },
    ));
}

#[cfg(unix)]
#[test]
fn the_temporary_folder_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let work = work_dir(dir.path()).unwrap();
    let mode = std::fs::metadata(work.path()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

/// 시작할 때 비어 있던 대상에 그사이 생긴 파일은 덮지 않는다.
#[test]
fn a_target_used_meanwhile_is_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let work = work_dir(dir.path()).unwrap();
    std::fs::write(work.path().join(DB_FILE), b"new").unwrap();
    std::fs::write(dir.path().join(DB_FILE), b"other").unwrap();
    assert!(place(work.path(), dir.path(), false).is_err());
    assert_eq!(std::fs::read(dir.path().join(DB_FILE)).unwrap(), b"other");
}

/// 어느 이름 바꾸기가 실패해도 방금 만든 `relay/` 까지 되돌린다.
#[test]
fn a_failed_rename_takes_everything_back() {
    for missing in [CONFIG_FILE, DB_FILE] {
        let dir = tempfile::tempdir().unwrap();
        let work = work_dir(dir.path()).unwrap();
        for name in [CONFIG_FILE, DB_FILE] {
            if name != missing {
                std::fs::write(work.path().join(name), b"new").unwrap();
            }
        }
        assert!(place(work.path(), dir.path(), true).is_err(), "{missing}");
        assert!(!dir.path().join(RELAY_DIR).exists(), "{missing}");
        assert!(!dir.path().join(DB_FILE).exists(), "{missing}");
    }
}
