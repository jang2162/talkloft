//! 시작할 때 설정 DB를 읽지 못했을 때(config.md 「시작할 때 설정 DB를 읽지 못하면」): 받아쓰기를 시작하지 않고, 사유의
//! 종류와 선택지 셋(기본값으로 초기화, YAML 가져오기, 진단 정보 내보내기)을 화면에 보인다. 앱이 스스로 초기화하거나
//! 기본값으로 받아쓰지 않는다.
//!
//! 여기는 Tauri 밖 부분이다(시험이 임시 폴더로 부른다). 대화 상자·다시 시작은 `commands` 가 한다.

use std::path::PathBuf;

use jiff::civil::Date;
use serde::Serialize;
use specta::Type;
use talkloft_config::Platform;
use talkloft_config::settings::read_import_files;
use talkloft_runtime::logging::{DiagnosticsInput, SettingsCopy, SystemInfo};
use talkloft_runtime::settings::{self, RecoverError, Unreadable};
use talkloft_runtime::{Paths, device};

/// 화면에 보일 읽지 못한 사유.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingsUnreadable {
    /// `corrupt`·`too_new`·`upgrade_failed`·`invalid`.
    pub kind: String,
    /// 사유의 종류(「깨짐」·「더 새 판」·「판 올리기 실패」·「내용 오류」).
    pub label: String,
    /// 내용 오류면 몫과 키 경로가 든 진단 줄. 값은 싣지 않는다(config.md 「검증과 오류 위치」).
    pub messages: Vec<String>,
}

impl SettingsUnreadable {
    pub fn new(unreadable: &Unreadable) -> Self {
        Self {
            kind: unreadable.kind.as_str().to_owned(),
            label: unreadable.kind.label().to_owned(),
            messages: unreadable
                .diagnostics
                .0
                .iter()
                .map(ToString::to_string)
                .collect(),
        }
    }
}

/// 받아쓰기를 시작하지 않은 앱이 쥐는 것. 기록 DB·`device_id` 는 runtime 이 설정 DB를 열기 전에 이미 만들었다.
#[derive(Clone, Debug)]
pub struct Recovery {
    pub paths: Paths,
    pub platform: Platform,
    pub unreadable: SettingsUnreadable,
    kind: settings::UnreadableKind,
}

impl Recovery {
    pub fn new(paths: Paths, platform: Platform, unreadable: &Unreadable) -> Self {
        Self {
            paths,
            platform,
            unreadable: SettingsUnreadable::new(unreadable),
            kind: unreadable.kind,
        }
    }

    fn device_id(&self) -> Result<talkloft_store::DeviceId, String> {
        device::read_device_id(&self.paths.data_dir)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "이 기기 ID 파일이 없다. 앱을 다시 시작한다".to_owned())
    }

    /// 「기본값으로 초기화」: 원래 DB를 `settings.db.unreadable-…` 로 옮겨 남기고 새 설정 DB를 처음 값으로 만든다.
    /// 성공하면 옮긴 파일 이름(사용자에게 보일 것). 앱은 이어서 다시 시작한다.
    pub fn reset(&self) -> Result<Option<String>, String> {
        let recovered = settings::reset(
            &self.paths.settings_db_path(),
            self.platform,
            self.device_id()?,
        )
        .map_err(|e| e.to_string())?;
        tracing::info!(kind = self.kind.as_str(), "settings database reset");
        Ok(moved_name(recovered.moved_to))
    }

    /// 「YAML 가져오기」: 고른 파일·폴더를 먼저 검증하고, 통과해야 옮긴 뒤 새 설정 DB에 넣는다. 검증에 실패하면 아무것도
    /// 옮기지 않고 오류 위치(파일·줄·키 경로)를 돌려준다.
    pub fn import(&self, picked: &[PathBuf]) -> Result<Option<String>, ImportFailed> {
        let files = read_import_files(picked).map_err(|d| ImportFailed::messages(&d))?;
        let device_id = self.device_id().map_err(ImportFailed::one)?;
        match settings::recover_with_import(
            &self.paths.settings_db_path(),
            self.platform,
            device_id,
            &files,
        ) {
            Ok((recovered, _)) => {
                tracing::info!(
                    kind = self.kind.as_str(),
                    files = files.len(),
                    "settings database replaced by an import"
                );
                Ok(moved_name(recovered.moved_to))
            }
            Err(RecoverError::Import(diagnostics)) => Err(ImportFailed::messages(&diagnostics)),
            Err(error) => Err(ImportFailed::one(error.to_string())),
        }
    }

    /// 진단 정보의 입력. 설정 사본 대신 읽지 못한 사유의 종류만 싣고, `system.txt` 는 STT 줄 대신 `settings:` 한 줄이다
    /// (logging.md 「충돌 기록과 진단 정보 내보내기」). 앱이 아는 줄(RAM·권한 등)은 `extra` 로 받는다.
    pub fn diagnostics_input(
        &self,
        extra: Vec<(String, String)>,
        include_content_logs: bool,
        today: Date,
    ) -> DiagnosticsInput {
        let mut system = SystemInfo {
            executable: "talkloft-app",
            version: env!("CARGO_PKG_VERSION"),
            data_dir: &self.paths.data_dir,
            config: None,
            engine: None,
        }
        .collect();
        system.push((
            "settings".to_owned(),
            format!("읽을 수 없음({})", self.kind.label()),
        ));
        system.extend(extra);
        DiagnosticsInput {
            logs_dir: self.paths.data_dir.join("logs"),
            settings: SettingsCopy::Unreadable(self.kind),
            system,
            include_content_logs,
            today,
        }
    }
}

fn moved_name(moved: Option<PathBuf>) -> Option<String> {
    moved.and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
}

/// 가져오기가 검증에 실패했다. 화면은 이 줄들을 오류 위치로 보인다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ImportFailed {
    pub messages: Vec<String>,
}

impl ImportFailed {
    fn messages(diagnostics: &talkloft_config::Diagnostics) -> Self {
        Self {
            messages: diagnostics.0.iter().map(ToString::to_string).collect(),
        }
    }

    fn one(message: String) -> Self {
        Self {
            messages: vec![message],
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::sync::Arc;

    use talkloft_engine::supervisor::SupervisorOptions;
    use talkloft_runtime::logging::plan_diagnostics;
    use talkloft_runtime::secrets::MemorySecretStore;
    use talkloft_runtime::settings::UnreadableKind;
    use talkloft_runtime::{Runtime, RuntimeError, RuntimeOptions, Secrets, SettingsSource};
    use talkloft_store::SettingsStore;

    use super::*;

    fn options(paths: &Paths) -> RuntimeOptions {
        RuntimeOptions {
            paths: paths.clone(),
            platform: Platform::MacOs,
            secrets: Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>),
            resource_dir: None,
            engine: SupervisorOptions::default(),
            settings: SettingsSource::Database,
        }
    }

    /// 읽지 못하는 설정 DB로 앱을 띄운 상태. `prepare` 가 데이터 폴더의 `settings.db` 를 망가뜨린다.
    fn unreadable(prepare: impl FnOnce(&std::path::Path)) -> (tempfile::TempDir, Recovery) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("data"));
        drop(Runtime::start(options(&paths)).unwrap());
        prepare(&paths.settings_db_path());
        let Err(RuntimeError::Settings(error)) = Runtime::start(options(&paths)) else {
            panic!("읽지 못해야 한다");
        };
        let recovery = Recovery::new(paths, Platform::MacOs, &error);
        (dir, recovery)
    }

    fn corrupt(path: &std::path::Path) {
        std::fs::remove_file(path.with_file_name("settings.db-wal")).ok();
        std::fs::remove_file(path.with_file_name("settings.db-shm")).ok();
        std::fs::write(path, b"not a database").unwrap();
    }

    fn newer(path: &std::path::Path) {
        rusqlite::Connection::open(path)
            .unwrap()
            .pragma_update(None, "user_version", 99)
            .unwrap();
    }

    fn failed_upgrade(path: &std::path::Path) {
        corrupt(path);
        std::fs::remove_file(path).unwrap();
        rusqlite::Connection::open(path)
            .unwrap()
            .execute_batch("CREATE TABLE profile (x INTEGER);")
            .unwrap();
    }

    fn invalid(path: &std::path::Path) {
        let mut store = SettingsStore::open_existing(path).unwrap();
        let device = std::fs::read_to_string(path.with_file_name("device_id")).unwrap();
        store
            .write(device.trim().parse().unwrap(), |w| {
                w.put_document("config", r#"{"stt":{"default":"ghost"}}"#)
            })
            .unwrap();
    }

    type Prepare = fn(&std::path::Path);

    const KINDS: [(Prepare, UnreadableKind); 4] = [
        (corrupt, UnreadableKind::Corrupt),
        (newer, UnreadableKind::TooNew),
        (failed_upgrade, UnreadableKind::UpgradeFailed),
        (invalid, UnreadableKind::Invalid),
    ];

    fn moved(dir: &std::path::Path) -> Vec<String> {
        std::fs::read_dir(dir.join("data"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".unreadable-"))
            .collect()
    }

    #[test]
    fn each_unreadable_kind_offers_reset_which_keeps_a_backup() {
        for (prepare, kind) in KINDS {
            let (dir, recovery) = unreadable(prepare);
            assert_eq!(recovery.unreadable.kind, kind.as_str());
            if kind == UnreadableKind::Invalid {
                assert!(
                    recovery
                        .unreadable
                        .messages
                        .iter()
                        .any(|m| m.contains("stt.default")),
                    "{:?}",
                    recovery.unreadable
                );
            }
            let name = recovery.reset().unwrap().expect("옮긴 파일");
            assert!(name.starts_with("settings.db.unreadable-"), "{name}");
            assert!(
                moved(dir.path()).contains(&name),
                "{kind:?}: 백업 파일이 남는다"
            );
            // 다시 띄우면 처음 값으로 받아쓸 수 있다. 처음 값은 초기화가 넣었으므로 다시 띄운 실행에서는 새로 만든 것이
            // 아니다.
            let (runtime, report) = Runtime::start(options(&recovery.paths)).unwrap();
            assert!(!report.settings_created, "{kind:?}");
            assert_eq!(runtime.assembly().config().config.stt.default, "local");
        }
    }

    #[test]
    fn each_unreadable_kind_imports_only_after_validation() {
        for (prepare, kind) in KINDS {
            let (dir, recovery) = unreadable(prepare);
            let yaml = tempfile::tempdir().unwrap();
            std::fs::write(
                yaml.path().join("profiles.yaml"),
                "version: 1\ndefault: ghost\nprofiles: []\n",
            )
            .unwrap();
            let before = std::fs::read(recovery.paths.settings_db_path()).unwrap();
            let failed = recovery.import(&[yaml.path().to_path_buf()]).unwrap_err();
            assert!(
                failed.messages.iter().any(|m| m.contains("profiles.yaml")),
                "{failed:?}"
            );
            assert!(
                moved(dir.path()).is_empty(),
                "{kind:?}: 검증 실패면 아무것도 옮기지 않는다"
            );
            assert_eq!(
                std::fs::read(recovery.paths.settings_db_path()).unwrap(),
                before
            );

            std::fs::write(
                yaml.path().join("profiles.yaml"),
                "version: 1\nprofiles: []\n",
            )
            .unwrap();
            let name = recovery
                .import(&[yaml.path().join("profiles.yaml")])
                .unwrap()
                .expect("옮긴 파일");
            assert!(moved(dir.path()).contains(&name));
            let (runtime, _) = Runtime::start(options(&recovery.paths)).unwrap();
            assert!(runtime.assembly().config().profiles.profiles.is_empty());
        }
    }

    #[test]
    fn diagnostics_carry_only_the_reason_kind() {
        let (_dir, recovery) = unreadable(newer);
        let input = recovery.diagnostics_input(Vec::new(), false, jiff::civil::date(2026, 10, 17));
        assert!(
            input
                .system
                .iter()
                .any(|(k, v)| k == "settings" && v == "읽을 수 없음(더 새 판)")
        );
        assert!(input.system.iter().all(|(k, _)| !k.starts_with("stt.")));
        let plan = plan_diagnostics(&input).unwrap();
        let config: Vec<_> = plan
            .entries
            .iter()
            .filter(|e| e.archive_path.starts_with("config/"))
            .map(|e| e.archive_path.as_str())
            .collect();
        assert_eq!(config, ["config/settings.withheld.txt"]);
    }

    /// 사건의 칸을 `이름=값` 줄로 모아 두는 구독자.
    #[derive(Clone, Default)]
    struct Lines(Arc<std::sync::Mutex<Vec<String>>>);

    struct Line(String);

    impl tracing::field::Visit for Line {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            self.0.push_str(&format!(" {}={value:?}", field.name()));
        }
    }

    impl tracing::Subscriber for Lines {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            let mut line = Line(String::new());
            event.record(&mut line);
            self.0.lock().unwrap().push(line.0);
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    /// 초기화하지 못한 까닭(이 기기 ID 파일이 ULID 한 줄이 아님)은 그 파일 경로째 화면으로 가고, 로그에는 경로가 없다
    /// (logging.md 「구현 규칙」의 파일 경로). 범위 구독자로 보지만, 이 `warn!` 자리를 지나는 시험은 이것 하나라 다른
    /// 시험이 그 자리를 「받는 구독자 없음」으로 먼저 굳히지 않는다.
    #[test]
    fn a_failed_reset_shows_the_path_but_does_not_log_it() {
        let (_dir, recovery) = unreadable(corrupt);
        let device_id = recovery.paths.data_dir.join(device::DEVICE_ID_FILE);
        std::fs::write(&device_id, "not a ulid\n").unwrap();
        let error = recovery.reset().unwrap_err();

        let lines = Lines::default();
        let sent = tracing::subscriber::with_default(lines.clone(), || {
            crate::commands::CommandError::of_settings_reset(error)
        });

        let path = device_id.display().to_string();
        let crate::commands::CommandError::SettingsReset { detail } = sent else {
            panic!("{sent:?}");
        };
        assert!(detail.contains(&path), "{detail}");
        let lines = lines.0.lock().unwrap();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines.iter().all(|l| !l.contains(&path)), "{lines:?}");
    }
}
