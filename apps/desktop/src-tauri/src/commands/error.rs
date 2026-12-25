//! 명령의 오류 결과. 화면이 `kind` 로 「~어요」체 문구를 고른다(`format.ts` 의 `commandErrorText`) — Rust 오류
//! 문장(「~다」체·영어)은 「~어요」체 화면 문구에 섞이므로 보내지 않고 로그에만 남긴다([`CommandError::logged`]).
//! `detail`·`path`·`files`·`messages` 는 사용자가 고칠 때 필요한 원문(경로, 파일 이름, OS 오류 문장, 설정 진단 줄)만
//! 싣는다. 받아쓴 내용·API 키는 싣지 않는다.

use std::fmt::Display;

use serde::Serialize;
use specta::Type;
use talkloft_runtime::settings::WriteError;
use talkloft_runtime::{SettingsReadError, SettingsWriteError};

use crate::events::NotReadyReason;
use crate::history::HistoryError;
use crate::model_setup::ModelProblem;
use crate::readiness::HotkeyStartFailure;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommandError {
    /// 앱이 아직 시작 중이다.
    Starting,
    /// 앱이 시작하지 못했다. 사유는 `startup_error` 가 보인다.
    StartFailed,
    /// 설정 DB를 읽지 못한 채 뜬 앱에서만 하는 일(초기화·가져오기)인데 그 상태가 아니다.
    NotRecovering,
    /// 받아쓰기 녹음·처리 중이라 하지 않았다(음량 확인, 단축키 기록).
    DictationBusy,
    /// 이미 단축키를 기록하는 중이다.
    CaptureBusy,
    /// 단축키를 기록하지 못했다.
    CaptureFailed { reason: HotkeyStartFailure },
    /// 기록 DB를 읽거나 쓰지 못했다.
    HistoryStore,
    /// 그 발화가 기록에 없다.
    HistoryNotFound,
    /// 클립보드에 올리지 못했다(기록 화면의 복사). 사유에 내용은 없다.
    Clipboard,
    /// 고친 텍스트가 비었다.
    EmptyText,
    /// 첫 실행 안내의 진행 파일을 쓰지 못했다.
    OnboardingFile,
    /// 저장된 설정을 읽지 못했다. 검증에 실패한 값이면 그 진단 줄(설정 진단과 같은 꼴, 값 없음).
    SettingsUnreadable { messages: Vec<String> },
    /// 설정 DB에 쓰지 못했다.
    SettingsWrite,
    /// 설정 DB를 처음 값으로 다시 만들지 못했다(옮기기·만들기·이 기기 ID 읽기). `detail` 은 그 오류 문장이다. 데이터
    /// 폴더 경로가 들 수 있어 로그에는 남기지 않는다([`CommandError::of_settings_reset`]).
    SettingsReset { detail: String },
    /// 그 변경 기록이 없다(최근 50개만 남는다).
    ChangeNotFound,
    /// 그 변경 기록의 이전 값을 읽지 못했다.
    ChangeUnreadable,
    /// 미리보기·계획을 쥐고 있는 사이 바뀌었다. 처음부터 다시 고른다.
    Expired,
    /// 보안 저장소(키체인)를 읽거나 쓰지 못했다.
    Keychain,
    /// 그 이름은 앱이 제 비밀을 두는 자리라 API 키로 넣거나 지우지 않는다(D-94).
    SecretNameReserved,
    /// 마이크를 열지 못했다(받아쓰기 알림과 같은 까닭).
    Microphone { reason: NotReadyReason },
    /// 입력 장치 목록을 읽지 못했다.
    InputDevices,
    /// 시스템 설정 창을 열지 못했다.
    OpenSystemSettings,
    /// 기본 브라우저로 안내 주소를 열지 못했다.
    OpenLink,
    /// 설정이 가리키는 STT 모델을 받을 수 없다.
    Model { problem: ModelProblem },
    /// `model_path` 로 지정한 모델은 받지 않는다.
    ExternalModel,
    /// 다른 모델을 받는 중이다(받기는 한 번에 하나다).
    ModelDownloadBusy,
    /// 대화 상자가 고른 것을 파일 경로로 쓸 수 없다.
    PickedPath,
    /// 내보낼 폴더에 같은 이름 파일이 있어 아무것도 쓰지 않았다.
    ExportExists { files: Vec<String> },
    /// 진단 zip 을 저장할 자리에 같은 이름 파일이 있다(바꾸기를 승인하지 않았다).
    DiagnosticsExists,
    /// 진단 정보에 넣을 것을 모으지 못했다.
    DiagnosticsUnreadable { detail: String },
    /// 파일을 쓰지 못했다(내보내기·진단 zip). `detail` 은 파일과 OS 오류 문장이다.
    FileWrite { detail: String },
    /// 미리보기 패널이 열려 있지 않다(이미 입력·취소했다).
    PreviewClosed,
    /// 미리보기에 그 번호의 정리 결과가 없다.
    PreviewResult,
    /// 미리보기에 다시 실행할 말이 없다(그 사이 글을 고쳤거나 다른 작업을 했다).
    PreviewNoWords,
    /// 미리보기 패널이 다시 정리·음성 수정 중이다(D-61).
    PreviewBusy,
    /// 그 번호(`⌘1`~`⌘9`)의 프로필이 없다(D-61).
    PreviewProfile,
    /// 명령 방식(D-20)의 미리보기라 다시 정리를 받지 않는다.
    PreviewCommand,
    /// 통계 기간을 직접 지정한 날짜가 올바르지 않다(끝일이 시작일보다 앞 등).
    StatsPeriod,
    /// 플레이그라운드(D-69): 예상 호출 수가 한 번에 허용하는 수를 넘는데 확인을 받지 않았다.
    PlaygroundTooManyCalls { estimated: u32, limit: u32 },
    /// 플레이그라운드: 실험 값이 지금 설정과 맞지 않는다(없는 프로필·제공자·스타일 등).
    PlaygroundValues,
    /// 플레이그라운드: 정리 체인이나 STT 를 만들지 못했다(키·모델 없음 등). 아무것도 부르지 않았다.
    PlaygroundEngine,
    /// 플레이그라운드: 결과 파일(`playground/runs/`)을 쓰지 못했다.
    PlaygroundSave,
    /// 플레이그라운드: 그 녹음이 없다(받아쓰기가 시작돼 버렸거나, 화면을 떠나 버렸거나, 새로 녹음했다).
    PlaygroundRecordingGone,
    /// 동기화(D-71): `problem` 은 `SyncProblem::kind`(`unreachable`, `unauthorized`, `insecure_http` 등)다. 화면이 문구를
    /// 고른다.
    Sync { problem: String },
    /// 「정보」: 번들에 그 라이선스 고지 파일이 없거나 읽지 못했다(distribution.md 「라이선스 고지」).
    NoticeMissing,
    /// 「지금 재시작」: 받아 둔 업데이트가 없다(distribution.md 「자동 업데이트」).
    UpdateNotReady,
    /// 앱 안의 오류(작업 스레드가 멈춤, 화면이 모르는 값을 보냄 등).
    Internal,
}

pub type CommandResult<T> = std::result::Result<T, CommandError>;

impl CommandError {
    /// `error` 문장을 로그에 남기고 이 까닭을 돌려준다. 경로처럼 로그에 남기지 않는 것이 든 오류에는 쓰지 않는다.
    pub fn logged(self, error: impl Display) -> Self {
        tracing::warn!(kind = ?self, %error, "command failed");
        self
    }

    /// 「기본값으로 초기화」가 실패한 까닭. 오류 문장에는 사용자 이름이 든 데이터 폴더 경로(이 기기 ID 파일 등)가 들 수
    /// 있다. 사용자가 어느 파일을 고칠지 알도록 화면에는 붙이고, 로그에는 원문 없이 남긴다(logging.md 「구현 규칙」의
    /// 파일 경로).
    pub fn of_settings_reset(detail: String) -> Self {
        tracing::warn!(kind = "SettingsReset", "command failed");
        Self::SettingsReset { detail }
    }

    pub fn of_history(error: HistoryError) -> Self {
        match error {
            HistoryError::Store(error) => Self::HistoryStore.logged(error),
            HistoryError::BadId | HistoryError::NotFound => Self::HistoryNotFound,
            HistoryError::EmptyText => Self::EmptyText,
        }
    }

    pub fn of_preview(error: crate::dictation::PreviewError) -> Self {
        match error {
            crate::dictation::PreviewError::NotOpen => Self::PreviewClosed,
            crate::dictation::PreviewError::NoResult => Self::PreviewResult,
            crate::dictation::PreviewError::NoWords => Self::PreviewNoWords,
            crate::dictation::PreviewError::Busy => Self::PreviewBusy,
            crate::dictation::PreviewError::NoProfile => Self::PreviewProfile,
            crate::dictation::PreviewError::NotInCommand => Self::PreviewCommand,
        }
    }

    pub fn of_stats(error: crate::stats::StatsError) -> Self {
        match error {
            crate::stats::StatsError::BadPeriod(reason) => Self::StatsPeriod.logged(reason),
            crate::stats::StatsError::Store(error) => Self::HistoryStore.logged(error),
        }
    }

    pub fn of_settings_read(error: SettingsReadError) -> Self {
        match error {
            SettingsReadError::Stored(diagnostics) => Self::SettingsUnreadable {
                messages: diagnostics.0.iter().map(ToString::to_string).collect(),
            },
            SettingsReadError::Store(error) => Self::SettingsUnreadable {
                messages: Vec::new(),
            }
            .logged(error),
            error @ SettingsReadError::NoDatabase => Self::Internal.logged(error),
        }
    }

    /// 쓰기 경로의 오류. 검증 실패(`Invalid`)·바꿀 것 오류(`Edit`)는 부르는 쪽이 먼저 「거부」로 나눈다.
    pub fn of_settings_write(error: SettingsWriteError) -> Self {
        match error {
            SettingsWriteError::Write(error) => Self::of_write(error),
            error @ SettingsWriteError::NoDatabase => Self::Internal.logged(error),
        }
    }

    pub fn of_write(error: WriteError) -> Self {
        match error {
            WriteError::Stored(diagnostics) => Self::SettingsUnreadable {
                messages: diagnostics.0.iter().map(ToString::to_string).collect(),
            },
            WriteError::UnknownChange(_) => Self::ChangeNotFound,
            WriteError::BadChange(_) => Self::ChangeUnreadable,
            WriteError::Store(error) => Self::SettingsWrite.logged(error),
            // 앱은 에이전트 제안을 적용하지 않는다(`Rejected` 는 CLI 의 `prompt apply` 만 낸다).
            error @ (WriteError::Edit(_) | WriteError::Invalid(_) | WriteError::Rejected(_)) => {
                Self::Internal.logged(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use talkloft_config::diagnostic::Diagnostics;
    use talkloft_store::SettingsChangeId;

    use super::*;

    /// 화면은 `kind` 로 문구를 고른다. 오류 문장(「~다」체)은 싣지 않는다.
    #[test]
    fn errors_are_sent_as_codes() {
        assert_eq!(
            serde_json::to_value(CommandError::Microphone {
                reason: NotReadyReason::MicrophoneDenied
            })
            .unwrap(),
            json!({"kind": "microphone", "reason": {"kind": "microphone_denied"}})
        );
        assert_eq!(
            serde_json::to_value(CommandError::ExportExists {
                files: vec!["config.yaml".into()]
            })
            .unwrap(),
            json!({"kind": "export_exists", "files": ["config.yaml"]})
        );
        assert_eq!(
            serde_json::to_value(CommandError::Starting).unwrap(),
            json!({"kind": "starting"})
        );
    }

    #[test]
    fn history_errors_become_codes() {
        assert_eq!(
            CommandError::of_history(HistoryError::NotFound),
            CommandError::HistoryNotFound
        );
        assert_eq!(
            CommandError::of_history(HistoryError::BadId),
            CommandError::HistoryNotFound
        );
        assert_eq!(
            CommandError::of_history(HistoryError::EmptyText),
            CommandError::EmptyText
        );
    }

    #[test]
    fn settings_errors_become_codes() {
        let id: SettingsChangeId = "01J9ZJ4W0000000000000000AB".parse().unwrap();
        assert_eq!(
            CommandError::of_write(WriteError::UnknownChange(id)),
            CommandError::ChangeNotFound
        );
        assert_eq!(
            CommandError::of_write(WriteError::BadChange(id)),
            CommandError::ChangeUnreadable
        );
        assert_eq!(
            CommandError::of_settings_write(SettingsWriteError::NoDatabase),
            CommandError::Internal
        );
        assert_eq!(
            CommandError::of_settings_read(SettingsReadError::Stored(Diagnostics::default())),
            CommandError::SettingsUnreadable {
                messages: Vec::new()
            }
        );
        assert_eq!(
            CommandError::of_settings_read(SettingsReadError::NoDatabase),
            CommandError::Internal
        );
    }
}
