//! 설정 다시 읽기의 Tauri 밖 부분(config.md 「불러오기, 검증, 변경 반영」). 설정 감시와 화면 「다시 읽기」 두 길
//! 모두 `Services::reload` 를 거쳐 여기에 온다. 단축키·STT 다시 걸기는 `Services::reload` 가 한다.

use talkloft_config::config_file::LoggingConfig;
use talkloft_runtime::Runtime;

/// 다시 읽은 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reloaded {
    /// 새 설정으로 바꿨다. 아니면 이전 구성을 그대로 쓴다.
    pub applied: bool,
    /// 설정 오류·경고(파일·줄·키 경로)와 로그 설정 경고. 값은 싣지 않는다.
    pub messages: Vec<String>,
}

/// runtime 이 설정을 다시 읽고, 바꿨으면 새 `logging` 을 `apply_logging` 에 넘긴다(앱에서는
/// `Logging::apply_config` — 내용 디버그 모드의 끝 시각을 새 값으로 바꾼다, logging.md 「내용 디버그 모드」).
/// 바꾸지 않았으면 부르지 않는다: 이전 구성을 계속 쓰므로 끝 시각도 이전 값이다.
pub fn reload_config(
    runtime: &Runtime,
    apply_logging: impl FnOnce(&LoggingConfig) -> Vec<String>,
) -> Reloaded {
    let outcome = runtime.reload();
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
        let assembly = runtime.assembly();
        messages.extend(apply_logging(&assembly.config().config.logging));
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
    use talkloft_config::{FileKind, Platform};
    use talkloft_engine::supervisor::SupervisorOptions;
    use talkloft_runtime::logging::{self, LogKind, LogOptions, SystemClock};
    use talkloft_runtime::secrets::MemorySecretStore;
    use talkloft_runtime::{Paths, RuntimeOptions, Secrets};

    use super::*;

    fn start(root: &Path) -> Runtime {
        let options = RuntimeOptions {
            paths: Paths::new(root.join("config"), root.join("data")),
            platform: Platform::MacOs,
            secrets: Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>),
            resource_dir: None,
            engine: SupervisorOptions::default(),
        };
        Runtime::start(options).unwrap().0
    }

    /// 기본 `config.yaml` 의 `content_debug_until: null` 을 바꾼다.
    fn set_until(root: &Path, value: &str) {
        let path = root.join("config").join(FileKind::Config.file_name());
        let text = std::fs::read_to_string(&path).unwrap();
        let line = text
            .lines()
            .find(|l| l.trim_start().starts_with("content_debug_until:"))
            .expect("기본 config.yaml 에 content_debug_until 이 있다")
            .to_owned();
        let indent = &line[..line.len() - line.trim_start().len()];
        let text = text.replacen(&line, &format!("{indent}content_debug_until: {value}"), 1);
        std::fs::write(&path, text).unwrap();
    }

    #[test]
    fn reload_moves_the_content_debug_end_time() {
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

        // 켜기: 사람이 끝 시각을 쓰고 다시 읽는다.
        set_until(dir.path(), "\"2999-01-01T00:00:00Z\"");
        let reloaded = reload_config(&runtime, |c| logging.apply_config(c));
        assert!(reloaded.applied, "{reloaded:?}");
        let until: Timestamp = "2999-01-01T00:00:00Z".parse().unwrap();
        assert_eq!(logging.content().until(), Some(until));
        assert!(logging.content().is_active());

        // 읽을 수 없는 값: 끄고 경고를 화면 메시지로 돌려준다(값은 싣지 않는다).
        set_until(dir.path(), "\"내일-아침-7f3c\"");
        let reloaded = reload_config(&runtime, |c| logging.apply_config(c));
        assert!(reloaded.applied);
        assert_eq!(logging.content().until(), None);
        assert!(
            reloaded
                .messages
                .iter()
                .any(|m| m.contains("content_debug_until")),
            "{reloaded:?}"
        );
        assert!(reloaded.messages.iter().all(|m| !m.contains("7f3c")));

        // 끄기: 값을 지운다.
        set_until(dir.path(), "\"2999-01-01T00:00:00Z\"");
        reload_config(&runtime, |c| logging.apply_config(c));
        set_until(dir.path(), "null");
        reload_config(&runtime, |c| logging.apply_config(c));
        assert_eq!(logging.content().until(), None);
    }

    #[test]
    fn rejected_config_keeps_the_previous_end_time() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        let options = LogOptions::new(
            LogKind::App,
            dir.path().join("data/logs"),
            &runtime.assembly().config().config.logging,
        );
        let (_dispatch, logging) = logging::build(options, Arc::new(SystemClock)).unwrap();
        set_until(dir.path(), "\"2999-01-01T00:00:00Z\"");
        reload_config(&runtime, |c| logging.apply_config(c));

        // 틀린 설정: runtime 이 이전 구성을 쓰므로 끝 시각도 그대로다.
        let path = dir.path().join("config").join(FileKind::Config.file_name());
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("{text}\nlogging: [틀린\n")).unwrap();
        let mut called = false;
        let reloaded = reload_config(&runtime, |_| {
            called = true;
            Vec::new()
        });

        assert!(!reloaded.applied);
        assert!(!called);
        assert!(!reloaded.messages.is_empty());
        assert!(logging.content().is_active());
    }
}
