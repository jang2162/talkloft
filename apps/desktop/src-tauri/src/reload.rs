//! 실행 중 설정이 바뀐 뒤의 Tauri 밖 부분(config.md 「불러오기, 검증, 변경 반영」). 설정 감시(다른 프로세스가 쓴 변경)와
//! 쓰기 경로 두 길 모두 `Services::after_settings_change` 를 거쳐 여기에 온다. 단축키·STT 다시 걸기는 그쪽이 한다.

use talkloft_config::KeyPath;
use talkloft_config::config_file::LoggingConfig;
use talkloft_runtime::{ReloadOutcome, Runtime};

use crate::content_debug::UNTIL_KEY;

/// 바뀐 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reloaded {
    /// 새 설정으로 바꿨다. 아니면 이전 구성을 그대로 쓴다.
    pub applied: bool,
    /// 설정 오류·경고(몫·키 경로)와 로그 설정 경고. 값은 싣지 않는다.
    pub messages: Vec<String>,
}

/// runtime 이 바꿔 넣은 결과(`outcome`)를 화면 문구로 모으고, 바꿨으면 새 `logging` 을 `apply_logging` 에 넘긴다(앱에서는
/// `Logging::apply_config` — 내용 디버그 모드의 끝 시각을 새 값으로 바꾼다, logging.md 「내용 디버그 모드」).
/// 바꾸지 않았으면 부르지 않는다: 이전 구성을 계속 쓰므로 끝 시각도 이전 값이다.
///
/// 끝 시각을 읽지 못하면 설정 검증과 `apply_logging` 이 같은 뜻의 경고를 하나씩 낸다. 검증 진단에 그 키 경고가 있으면
/// `apply_logging` 쪽 그 키 경고는 싣지 않는다(로그에는 `apply_logging` 이 이미 남겼다).
pub fn apply_outcome(
    runtime: &Runtime,
    outcome: &ReloadOutcome,
    apply_logging: impl FnOnce(&LoggingConfig) -> Vec<String>,
) -> Reloaded {
    let mut messages: Vec<String> = outcome
        .diagnostics
        .0
        .iter()
        .map(ToString::to_string)
        .collect();
    if let Some(error) = &outcome.assembly_error {
        messages.push(error.to_string());
    }
    if outcome.applied {
        let until_key = KeyPath::parse(UNTIL_KEY);
        let until_diagnosed = outcome.diagnostics.0.iter().any(|d| d.path == until_key);
        let assembly = runtime.assembly();
        messages.extend(
            apply_logging(&assembly.config().config.logging)
                .into_iter()
                .filter(|warning| !(until_diagnosed && warning.contains(UNTIL_KEY))),
        );
    }
    Reloaded {
        applied: outcome.applied,
        messages,
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::Path;
    use std::sync::Arc;

    use jiff::Timestamp;
    use serde_json::{Value, json};
    use talkloft_config::Platform;
    use talkloft_config::settings::Change;
    use talkloft_engine::supervisor::SupervisorOptions;
    use talkloft_runtime::logging::{self, LogKind, LogOptions, SystemClock};
    use talkloft_runtime::secrets::MemorySecretStore;
    use talkloft_runtime::settings::Edit;
    use talkloft_runtime::{Paths, RuntimeOptions, Secrets, SettingsSource};
    use talkloft_store::SettingsStore;

    use super::*;

    fn start(root: &Path) -> Runtime {
        let options = RuntimeOptions {
            paths: Paths::new(root.join("data")),
            platform: Platform::MacOs,
            secrets: Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>),
            resource_dir: None,
            engine: SupervisorOptions::default(),
            settings: SettingsSource::Database,
        };
        Runtime::start(options).unwrap().0
    }

    /// 내용 디버그 버튼과 같이 `logging.content_debug_until` 을 쓰기 경로로 쓴다.
    fn set_until(runtime: &Runtime, value: Value) -> ReloadOutcome {
        runtime
            .write_settings(Edit::ContentDebug(Change::SetKey {
                path: KeyPath::parse("logging.content_debug_until"),
                value,
            }))
            .unwrap()
            .outcome
    }

    #[test]
    fn written_end_times_move_the_content_debug_mode() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        // 시작할 때는 꺼져 있다(기본값 null).
        let options = LogOptions::new(
            LogKind::App,
            dir.path().join("data/logs"),
            &runtime.assembly().config().config.logging,
        );
        let (_dispatch, logging) = logging::build(options, Arc::new(SystemClock)).unwrap();
        assert_eq!(logging.content().until(), None);

        // 켜기.
        let outcome = set_until(&runtime, json!("2999-01-01T00:00:00Z"));
        let reloaded = apply_outcome(&runtime, &outcome, |c| logging.apply_config(c));
        assert!(reloaded.applied, "{reloaded:?}");
        let until: Timestamp = "2999-01-01T00:00:00Z".parse().unwrap();
        assert_eq!(logging.content().until(), Some(until));
        assert!(logging.content().is_active());

        // 읽을 수 없는 값: 끄고 경고를 화면 메시지로 돌려준다(값은 싣지 않는다).
        let outcome = set_until(&runtime, json!("내일-아침-7f3c"));
        let reloaded = apply_outcome(&runtime, &outcome, |c| logging.apply_config(c));
        assert!(reloaded.applied);
        assert_eq!(logging.content().until(), None);
        // 검증 경고와 runtime 경고가 같은 뜻이라 한 줄만 싣는다.
        assert_eq!(
            reloaded
                .messages
                .iter()
                .filter(|m| m.contains("content_debug_until"))
                .count(),
            1,
            "{reloaded:?}"
        );
        assert!(reloaded.messages.iter().all(|m| !m.contains("7f3c")));

        // 끄기: null 을 쓴다.
        let outcome = set_until(&runtime, json!("2999-01-01T00:00:00Z"));
        apply_outcome(&runtime, &outcome, |c| logging.apply_config(c));
        let outcome = set_until(&runtime, Value::Null);
        apply_outcome(&runtime, &outcome, |c| logging.apply_config(c));
        assert_eq!(logging.content().until(), None);
    }

    #[test]
    fn a_logging_warning_without_its_diagnostic_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        // 검증은 통과한 값인데 `apply_logging` 이 그 키 경고를 냈다: 검증 진단이 없으니 싣는다.
        let outcome = set_until(&runtime, json!("2999-01-01T00:00:00Z"));
        let warning = "logging.content_debug_until 경고".to_owned();
        let reloaded = apply_outcome(&runtime, &outcome, |_| vec![warning.clone()]);

        assert_eq!(reloaded.messages, vec![warning]);
    }

    #[test]
    fn a_rejected_reload_keeps_the_previous_end_time() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        let options = LogOptions::new(
            LogKind::App,
            dir.path().join("data/logs"),
            &runtime.assembly().config().config.logging,
        );
        let (_dispatch, logging) = logging::build(options, Arc::new(SystemClock)).unwrap();
        let outcome = set_until(&runtime, json!("2999-01-01T00:00:00Z"));
        apply_outcome(&runtime, &outcome, |c| logging.apply_config(c));

        // 다른 판 실행 파일이 검증 없이 쓴 틀린 값: runtime 이 이전 구성을 쓰므로 끝 시각도 그대로다.
        let path = dir.path().join("data/settings.db");
        let mut store = SettingsStore::open_existing(&path).unwrap();
        store
            .write(runtime.device_id(), |w| {
                w.put_document("config", r#"{"logging":["틀린"]}"#)
            })
            .unwrap();
        let outcome = runtime.poll_settings().expect("다른 연결이 커밋했다");
        let mut called = false;
        let reloaded = apply_outcome(&runtime, &outcome, |_| {
            called = true;
            Vec::new()
        });

        assert!(!reloaded.applied);
        assert!(!called);
        assert!(!reloaded.messages.is_empty());
        assert!(logging.content().is_active());
    }
}
