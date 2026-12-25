//! 저장 순서의 단계마다 실패를 끼워 넣어 아무것도 바뀌지 않는지 본다. 권한으로는 만들 수 없는 단계가 있다.

use std::sync::Arc;

use serde_json::json;
use talkloft_relay::{AuthError, Caller, HealthTiming, SessionSettings, TokenAuth};

use super::*;

struct NoAuth;

impl TokenAuth for NoAuth {
    fn authenticate(&self, _: &str, _: i64) -> Result<Option<Caller>, AuthError> {
        Ok(None)
    }
}

fn entry(id: &str, key: &str) -> DraftEntry {
    let settings =
        json!({ "type": "openai_compatible", "base_url": "http://127.0.0.1:9/v1", "model": "m" });
    DraftEntry {
        id: id.to_owned(),
        previous_id: None,
        settings: settings.as_object().unwrap().clone(),
        allow_cloud: false,
        key: KeyChange::Set(SecretString::from(key)),
    }
}

fn save(store: &RelayStore, suffix: &str) -> Result<(), SaveError> {
    store.save(Draft {
        revision: store.revision(),
        stt: Vec::new(),
        llm: vec![
            entry(&format!("a{suffix}"), "k1"),
            entry(&format!("b{suffix}"), "k2"),
        ],
    })
}

/// 릴레이 폴더의 모든 파일(임시 파일 포함)과 도는 업스트림.
fn snapshot(dir: &Path, store: &RelayStore) -> (Vec<(PathBuf, Vec<u8>)>, Vec<String>) {
    let mut files = Vec::new();
    for folder in [dir.to_owned(), dir.join(KEY_DIR)] {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() {
                files.push((path.clone(), std::fs::read(path).unwrap()));
            }
        }
    }
    files.sort();
    let running = store.app().upstreams().info();
    (files, running.into_iter().map(|u| u.id).collect())
}

const STEPS: [Step; 7] = [
    Step::KeyFile(0),
    Step::KeyFile(1),
    Step::StageCurrent,
    Step::StagePrevious,
    Step::MovePrevious,
    Step::PlacePrevious,
    Step::PlaceCurrent,
];

fn open(dir: &Path) -> RelayStore {
    RelayStore::open(
        dir,
        Arc::new(NoAuth),
        SessionSettings::default(),
        HealthTiming::default(),
        Arc::new(talkloft_relay::NoUsage),
    )
    .unwrap()
}

#[tokio::test]
async fn a_failure_at_any_step_changes_nothing() {
    // 직전 판이 없을 때(한 번 저장)와 있을 때(두 번 저장).
    for saves in [1, 2] {
        for step in STEPS {
            let dir = tempfile::tempdir().unwrap();
            let store = open(dir.path());
            for i in 0..saves {
                save(&store, &i.to_string()).unwrap();
            }
            let before = snapshot(dir.path(), &store);
            *store.fail_at.lock().unwrap() = Some(step);
            let result = save(&store, "new");
            assert!(
                matches!(&result, Err(SaveError::Io(e)) if e.to_string().contains("injected")),
                "{saves} {step:?} {result:?}"
            );
            assert_eq!(snapshot(dir.path(), &store), before, "{saves} {step:?}");
        }
    }
}

#[tokio::test]
async fn a_failed_restore_changes_nothing() {
    for step in &STEPS[2..] {
        let dir = tempfile::tempdir().unwrap();
        let store = open(dir.path());
        save(&store, "0").unwrap();
        save(&store, "1").unwrap();
        let before = snapshot(dir.path(), &store);
        *store.fail_at.lock().unwrap() = Some(*step);
        let result = store.restore(&store.revision());
        assert!(
            matches!(result, Err(SaveError::Io(_))),
            "{step:?} {result:?}"
        );
        assert_eq!(snapshot(dir.path(), &store), before, "{step:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn saving_restoring_and_reloading_wait_for_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open(dir.path()));
    save(&store, "0").unwrap();
    save(&store, "1").unwrap();
    let changes: [fn(&RelayStore); 3] = [
        |s| drop(save(s, "2")),
        |s| drop(s.restore(&s.revision())),
        |s| drop(s.reload()),
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let held = store.lock();
        let other = store.clone();
        let task = tokio::task::spawn_blocking(move || change(&other));
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!task.is_finished(), "change {i} did not wait");
        drop(held);
        task.await.unwrap();
    }
}

/// `/System` 은 봉인된 읽기 전용 볼륨이라 root 로 돌려도 `chmod` 가 거절되고 아무것도 바뀌지 않는다.
#[cfg(target_os = "macos")]
#[test]
fn a_folder_that_cannot_be_made_private_is_refused() {
    assert!(require_private(Path::new("/System")).is_err());
}

/// 배포 대상인 리눅스에서 0700 으로 만들 수 없는 폴더. 커널이 `/proc/<pid>` 의 `chmod` 를 root 에게도 거절한다.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_folder_that_cannot_be_made_private_is_refused() {
    use crate::relay_store::CONFIG_FILE;

    assert!(require_private(Path::new("/proc/self")).is_err());
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    std::os::unix::fs::symlink("/proc/self", dir.path().join(KEY_DIR)).unwrap();
    let result = save(&store, "0");
    assert!(matches!(result, Err(SaveError::Io(_))), "{result:?}");
    assert!(!dir.path().join(CONFIG_FILE).exists());
}
