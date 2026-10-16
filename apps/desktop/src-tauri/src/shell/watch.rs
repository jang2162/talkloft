//! 설정 DB 감시(config.md 「다른 프로세스가 쓴 변경」): 2초마다 `on_tick` 을 부른다. 앱은 거기서
//! `Runtime::poll_settings` 로 설정을 쓰는 그 연결의 `PRAGMA data_version` 을 보고, 다른 연결(CLI 등)이 커밋했을 때만
//! 다시 읽는다. 앱 자신의 쓰기는 다시 읽지 않는다 — `data_version` 은 같은 연결의 커밋으로는 바뀌지 않는다.

use std::time::Duration;

/// D-27 「CLI가 쓴 변경을 2초 안에 알아챈다」의 간격.
pub const POLL: Duration = Duration::from_secs(2);

/// `on_tick` 을 [`POLL`] 마다 부르는 스레드를 띄운다. 앱이 끝날 때까지 돈다.
pub fn spawn(on_tick: impl Fn() + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("talkloft-settings-watch".into())
        .spawn(move || {
            loop {
                std::thread::sleep(POLL);
                on_tick();
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "settings watcher not started");
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::sync::Arc;
    use std::sync::mpsc;

    use serde_json::json;
    use talkloft_config::settings::Change;
    use talkloft_config::{KeyPath, Platform};
    use talkloft_engine::supervisor::SupervisorOptions;
    use talkloft_runtime::secrets::MemorySecretStore;
    use talkloft_runtime::settings::{self, Edit};
    use talkloft_runtime::{Paths, Runtime, RuntimeOptions, Secrets, SettingsSource};
    use talkloft_store::SettingsStore;

    use super::*;

    /// 앱처럼 감시 스레드를 띄우고, CLI 처럼 다른 연결로 쓴 값이 2초 안에 실행 중 설정에 들어오는지 본다.
    #[test]
    fn another_connections_commit_reaches_the_running_config_within_two_seconds() {
        let dir = tempfile::tempdir().unwrap();
        let options = RuntimeOptions {
            paths: Paths::new(dir.path().join("data")),
            platform: Platform::MacOs,
            secrets: Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>),
            resource_dir: None,
            engine: SupervisorOptions::default(),
            settings: SettingsSource::Database,
        };
        let runtime = Arc::new(Runtime::start(options).unwrap().0);
        let (applied_tx, applied_rx) = mpsc::channel();
        let watched = Arc::clone(&runtime);
        spawn(move || {
            if let Some(outcome) = watched.poll_settings() {
                let _ = applied_tx.send(outcome.applied);
            }
        });

        // 앱 자신의 쓰기는 감시가 다시 읽지 않는다.
        runtime
            .write_settings(Edit::Screen(Change::SetKey {
                path: KeyPath::parse("vad.pause_ms"),
                value: json!(450),
            }))
            .unwrap();
        assert!(
            applied_rx.recv_timeout(POLL * 2).is_err(),
            "자기 커밋으로 다시 읽었다"
        );

        // `talkloft settings import --yes` 와 같은 다른 연결의 쓰기.
        let mut cli = SettingsStore::open_existing(dir.path().join("data/settings.db")).unwrap();
        settings::write(
            &mut cli,
            runtime.device_id(),
            Platform::MacOs,
            Edit::Import(Change::SetKey {
                path: KeyPath::parse("vad.pause_ms"),
                value: json!(300),
            }),
        )
        .unwrap();
        let committed = std::time::Instant::now();
        let applied = applied_rx
            .recv_timeout(POLL + Duration::from_millis(500))
            .expect("2초 안에 다시 읽어야 한다");
        assert!(applied);
        assert!(committed.elapsed() <= POLL + Duration::from_millis(500));
        assert_eq!(runtime.assembly().config().config.vad.pause_ms, 300);
    }
}
