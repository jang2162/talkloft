//! 이 기기 ID. 데이터 폴더의 `device_id` 파일(ULID 한 줄)이 원본이고, DB 의 `device` 행은 그 ID 로
//! 만든다(storage.md 「`device`」).
//!
//! 파일에 두는 이유: 동기화하지 않는 이 기기만의 값이라 DB 에서 「어느 행이 나인가」를 고를 수 없다
//! (2단계에는 다른 기기의 행도 DB 에 들어온다). DB 를 지워도 파일이 남아 있으면 같은 ID 로 행을 다시
//! 만든다.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use talkloft_store::{DeviceId, Store};

/// 데이터 폴더 안의 파일 이름.
pub const DEVICE_ID_FILE: &str = "device_id";

#[derive(Debug, thiserror::Error)]
pub enum DeviceError {
    #[error("{}: 읽거나 쓰지 못했다: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
    /// 파일을 새 ID 로 덮어쓰지 않는다. 덮어쓰면 지금까지의 기록이 다른 기기의 것이 된다.
    #[error("{}: ULID 한 줄이 아니다. 고치거나 지우면 다시 만든다", path.display())]
    InvalidFile { path: PathBuf },
    #[error("기기 행을 만들지 못했다: {0}")]
    Store(#[from] talkloft_store::Error),
}

/// 이 기기 ID 를 돌려준다. 파일이 없으면 행을 새로 만들고 파일에 쓴다. 파일이 있는데 행이 없으면
/// 같은 ID 로 행을 다시 만든다. `name` 은 행의 `name`(호스트 이름)이다.
pub fn ensure_device(store: &Store, data_dir: &Path, name: &str) -> Result<DeviceId, DeviceError> {
    let path = data_dir.join(DEVICE_ID_FILE);
    if let Some(id) = read_id(&path)? {
        store.restore_device(id, name)?;
        return Ok(id);
    }
    register_and_publish(store, &path, name)
}

/// 이 기기 ID 를 읽기만 한다. 없으면 `None`. 기록 DB를 열지 않는다 — `talkloft settings import`·`undo` 가 설정 DB에
/// 쓸 때 쓴다(설정 DB가 있으면 앱이 이미 이 파일을 만들었다).
pub fn read_device_id(data_dir: &Path) -> Result<Option<DeviceId>, DeviceError> {
    read_id(&data_dir.join(DEVICE_ID_FILE))
}

/// 「파일 없음」을 본 뒤에 부른다. 행을 만들고 그 ID 를 파일로 올린다. 그 사이 다른 프로세스(앱과 CLI 가
/// 동시에 처음 뜬 경우)가 먼저 올렸으면 그 ID 를 따른다.
fn register_and_publish(store: &Store, path: &Path, name: &str) -> Result<DeviceId, DeviceError> {
    let device = store.register_device(name)?;
    match write_new(path, device.id) {
        Ok(()) => Ok(device.id),
        // 방금 만든 행은 아무도 가리키지 않는 행으로 남는다 — 지우는 API 가 없고, 남아도 기록이 갈라지지는
        // 않는다.
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            let id = read_id(path)?.ok_or(DeviceError::InvalidFile {
                path: path.to_path_buf(),
            })?;
            store.restore_device(id, name)?;
            Ok(id)
        }
        Err(source) => Err(DeviceError::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// 행의 `name`. 호스트 이름을 못 읽으면 빈 문자열 대신 `unknown` 이다.
pub fn host_name() -> String {
    let name = gethostname::gethostname()
        .to_string_lossy()
        .trim()
        .to_owned();
    if name.is_empty() {
        "unknown".to_owned()
    } else {
        name
    }
}

fn read_id(path: &Path) -> Result<Option<DeviceId>, DeviceError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(DeviceError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    text.trim()
        .parse()
        .map(Some)
        .map_err(|_| DeviceError::InvalidFile {
            path: path.to_path_buf(),
        })
}

/// 같은 폴더의 임시 파일에 다 쓰고 디스크에 내린 뒤, 덮어쓰지 않는 원자적 이름 바꾸기로 올린다. 그래서
/// `device_id` 는 「없음」 아니면 「완전한 한 줄」뿐이다 — `create_new` 로 만들고 나서 쓰면 그 사이에 빈
/// 파일이 보여, 동시에 뜬 쪽이 그것을 읽고 `InvalidFile` 로 시작에 실패하고, 그 사이 죽으면 빈 파일이
/// 영구히 남는다. 이미 있으면 `AlreadyExists` 다. 죽어서 남은 임시 파일은 아무도 읽지 않는다.
fn write_new(path: &Path, id: DeviceId) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::Builder::new()
        .prefix(".device_id.")
        .suffix(".tmp")
        .tempfile_in(dir)?;
    writeln!(temp, "{id}")?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Barrier};
    use std::thread;

    use super::*;

    fn open(dir: &Path) -> Store {
        Store::open(dir.join("talkloft.db")).unwrap()
    }

    #[test]
    fn first_run_registers_a_row_and_writes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let store = open(&data);

        let id = ensure_device(&store, &data, "host").unwrap();

        let text = fs::read_to_string(data.join(DEVICE_ID_FILE)).unwrap();
        assert_eq!(text, format!("{id}\n"));
        let row = store.get_device(&id).unwrap().unwrap();
        assert_eq!(row.name, "host");
    }

    #[test]
    fn later_runs_reuse_the_file_id_without_new_rows() {
        let dir = tempfile::tempdir().unwrap();
        let first = ensure_device(&open(dir.path()), dir.path(), "host").unwrap();

        let second = ensure_device(&open(dir.path()), dir.path(), "host").unwrap();

        assert_eq!(second, first);
        assert_eq!(count_devices(dir.path()), 1);
    }

    #[test]
    fn missing_row_is_restored_with_the_file_id() {
        let dir = tempfile::tempdir().unwrap();
        let id = ensure_device(&open(dir.path()), dir.path(), "host").unwrap();
        // DB 를 지운 경우.
        for suffix in ["", "-wal", "-shm"] {
            let _ = fs::remove_file(dir.path().join(format!("talkloft.db{suffix}")));
        }
        let store = open(dir.path());
        assert!(store.get_device(&id).unwrap().is_none());

        let again = ensure_device(&store, dir.path(), "host").unwrap();

        assert_eq!(again, id);
        assert!(store.get_device(&id).unwrap().is_some());
    }

    #[test]
    fn a_broken_file_is_an_error_and_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(DEVICE_ID_FILE);
        fs::write(&path, "not-a-ulid\n").unwrap();

        let error = ensure_device(&open(dir.path()), dir.path(), "host").unwrap_err();

        assert!(matches!(error, DeviceError::InvalidFile { .. }), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "not-a-ulid\n");
        assert_eq!(count_devices(dir.path()), 0);
    }

    /// 「파일 없음」을 본 뒤 다른 프로세스(앱·CLI)가 먼저 파일을 올린 경우. 이긴 쪽의 ID 를 따라야 앱과
    /// CLI 가 같은 기기 ID 로 기록한다. 이긴 쪽의 행이 아직 이 DB 에 없어도(다른 연결이 쓰는 중) 만든다.
    #[test]
    fn losing_a_first_run_race_follows_the_winners_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(dir.path());
        let winner: DeviceId = "01ARZ3NDEKTSV4RRFFQ69G5FAV".parse().unwrap();
        let path = dir.path().join(DEVICE_ID_FILE);
        fs::write(&path, format!("{winner}\n")).unwrap();

        let id = register_and_publish(&store, &path, "host").unwrap();

        assert_eq!(id, winner);
        assert_eq!(fs::read_to_string(&path).unwrap(), format!("{winner}\n"));
        assert!(store.get_device(&winner).unwrap().is_some());
        // 진 쪽이 만든 행은 아무도 가리키지 않는 행으로 남는다.
        assert_eq!(count_devices(dir.path()), 2);
    }

    /// 앱과 CLI 가 동시에 처음 뜬다. 모두 같은 ID 를 받고, 누구도 쓰는 중인 빈 파일을 읽지 않는다
    /// (`InvalidFile` 이 나지 않는다).
    #[test]
    fn concurrent_first_runs_agree_on_one_id() {
        const PROCESSES: usize = 8;
        for _ in 0..30 {
            let dir = tempfile::tempdir().unwrap();
            let data = Arc::new(dir.path().to_path_buf());
            drop(open(&data));
            let barrier = Arc::new(Barrier::new(PROCESSES));
            let handles: Vec<_> = (0..PROCESSES)
                .map(|_| {
                    let (data, barrier) = (Arc::clone(&data), Arc::clone(&barrier));
                    let store = open(&data);
                    thread::spawn(move || {
                        barrier.wait();
                        ensure_device(&store, &data, "host")
                    })
                })
                .collect();
            // 쓰는 동안 파일을 계속 읽는 쪽. 파일은 「없음」 아니면 완전한 한 줄이어야 한다.
            let watcher = {
                let path = data.join(DEVICE_ID_FILE);
                thread::spawn(move || {
                    loop {
                        match read_id(&path) {
                            Ok(None) => std::hint::spin_loop(),
                            Ok(Some(_)) => return Ok(()),
                            Err(error) => return Err(error),
                        }
                    }
                })
            };
            let ids: Vec<_> = handles
                .into_iter()
                .map(|h| h.join().unwrap().unwrap())
                .collect();
            watcher.join().unwrap().unwrap();
            assert!(ids.iter().all(|id| *id == ids[0]), "{ids:?}");
            let file = fs::read_to_string(data.join(DEVICE_ID_FILE)).unwrap();
            assert_eq!(file.trim(), ids[0].to_string());
        }
    }

    /// 쓰기용 임시 파일은 성공하면 남지 않는다. 데이터 폴더에는 `device_id` 와 DB 파일만 있다.
    #[test]
    fn publishing_leaves_no_temporary_files() {
        let dir = tempfile::tempdir().unwrap();
        ensure_device(&open(dir.path()), dir.path(), "host").unwrap();

        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name != DEVICE_ID_FILE && !name.starts_with("talkloft.db"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn host_name_is_never_empty() {
        assert!(!host_name().is_empty());
    }

    /// 행 수를 세는 공개 API 가 store 에 없어 SQLite 를 직접 연다.
    fn count_devices(dir: &Path) -> i64 {
        rusqlite::Connection::open(dir.join("talkloft.db"))
            .unwrap()
            .query_row("SELECT COUNT(*) FROM device", [], |row| row.get(0))
            .unwrap()
    }
}
