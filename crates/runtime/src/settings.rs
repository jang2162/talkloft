//! 설정 DB(D-27). 열기·쓰기 경로·다시 읽기·읽지 못함의 선택지는 `talkloft-host` 의
//! [`settings`](talkloft_host::settings)에 있고 여기서 다시 내보낸다(D-72). 진단 정보 내보내기의 설정 몫만 파일 로그와
//! 함께 여기 남는다.

use std::path::Path;
use std::sync::Arc;

use talkloft_config::settings::Part;
use talkloft_config::{ConfigSet, Platform};

pub use talkloft_host::settings::*;

/// 진단 정보의 설정 몫(logging.md 「충돌 기록과 진단 정보 내보내기」): zip 의 설정 사본과 `system.txt` 의 설정 줄.
#[derive(Debug, Clone)]
pub struct SettingsDiagnostics {
    pub copy: crate::logging::SettingsCopy,
    /// `system.txt` 의 STT 줄을 쓸 설정. 없거나 읽지 못했으면 `None`.
    pub set: Option<Arc<ConfigSet>>,
    /// 없거나 읽지 못했을 때 STT 줄 대신 쓰는 `settings: …` 줄. 사유의 종류만 싣는다.
    pub line: Option<(String, String)>,
}

/// 설정 DB를 읽기 전용으로 읽어 진단 정보의 설정 몫을 만든다. 앱이 설정을 읽지 못한 채 떠 있을 때도 같다.
pub fn diagnostics_settings(path: &Path, platform: Platform) -> SettingsDiagnostics {
    use crate::logging::SettingsCopy;
    use talkloft_config::settings::{ExportOptions, export};

    let line = |value: String| Some(("settings".to_owned(), value));
    match read_for_cli(path, platform) {
        CliSettings::Loaded(loaded) => SettingsDiagnostics {
            copy: SettingsCopy::Exported(export(
                &loaded.settings,
                &Part::ALL,
                &ExportOptions {
                    platform,
                    redact: true,
                },
            )),
            set: Some(loaded.set),
            line: None,
        },
        CliSettings::Missing => SettingsDiagnostics {
            copy: SettingsCopy::Missing,
            set: None,
            line: line("없음".to_owned()),
        },
        CliSettings::Unreadable(unreadable) => SettingsDiagnostics {
            copy: SettingsCopy::Unreadable(unreadable.kind),
            set: None,
            line: line(format!("읽을 수 없음({})", unreadable.kind.label())),
        },
    }
}
