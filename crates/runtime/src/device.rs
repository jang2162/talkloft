//! 이 기기 ID. 데이터 폴더의 `device_id` 파일(ULID 한 줄)이 원본이고, DB 의 `device` 행은 그 ID 로
//! 만든다(storage.md 「`device`」).
//!
//! 파일에 두는 이유: 동기화하지 않는 이 기기만의 값이라 DB 에서 「어느 행이 나인가」를 고를 수 없다
//! (2단계에는 다른 기기의 행도 DB 에 들어온다). DB 를 지워도 파일이 남아 있으면 같은 ID 로 행을 다시
//! 만든다.

use std::fs::{self, OpenOptions};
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
    let device = store.register_device(name)?;
    match write_new(&path, device.id) {
        Ok(()) => Ok(device.id),
        // 앱과 CLI 가 동시에 처음 떴다. 먼저 쓴 쪽의 ID 를 따른다. 방금 만든 행은 아무도 가리키지 않는
        // 행으로 남는다 — 지우는 API 가 없고, 남아도 기록이 갈라지지는 않는다.
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            let id = read_id(&path)?.ok_or(DeviceError::InvalidFile { path: path.clone() })?;
            store.restore_device(id, name)?;
            Ok(id)
        }
        Err(source) => Err(DeviceError::Io { path, source }),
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

/// 있으면 덮어쓰지 않는다(`create_new`).
fn write_new(path: &Path, id: DeviceId) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    writeln!(file, "{id}")?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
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
