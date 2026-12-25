//! 준비 상태(onboarding.md 「준비 상태와 다시 실행」): 트레이 메뉴 맨 위의 「준비됨」 또는 「할 일 N개」와,
//! 눌렀을 때 갈 첫 실행 안내 단계.

use serde::{Deserialize, Serialize};
use specta::Type;
use talkloft_platform::PermissionState;

use crate::model_setup::ModelProblem;

/// 첫 실행 안내 단계(onboarding.md 「단계」 1~9).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
#[serde(rename_all = "snake_case")]
pub enum OnboardingStep {
    /// 1. 무엇이 어디로 가는지.
    Intro,
    /// 2. 권한(macOS 마이크 → 접근성, Windows 마이크 개인정보 설정).
    Permissions,
    /// 3. 입력 장치와 음량.
    Microphone,
    /// 4. STT 모델 받기.
    Model,
    /// 5. 단축키 연습.
    Practice,
    /// 6. 정리 방식(LLM). 준비 상태의 할 일은 없다(건너뛰면 지금 체인 그대로).
    Llm,
    /// 7. 프로필: 목록과 맞는 설치 앱 보기, 켜고 끄기(D-49). 준비 상태의 할 일은 없다(건너뛰면 지금 프로필 그대로).
    Profiles,
    /// 8. 다른 앱에서 해 보기.
    TryElsewhere,
    /// 9. 업데이트 자동 확인(D-25, distribution.md 「자동 업데이트」).
    ///
    /// 켜면 하루 한 번 GitHub 에서 새 판 정보를 받는다. 준비 상태의 할 일은 없고(건너뛰면 꺼짐 그대로), 빠진 항목만 묻는
    /// 안내(`missing_only`)에는 나오지 않는다.
    Updates,
}

impl OnboardingStep {
    pub const ALL: [OnboardingStep; 9] = [
        Self::Intro,
        Self::Permissions,
        Self::Microphone,
        Self::Model,
        Self::Practice,
        Self::Llm,
        Self::Profiles,
        Self::TryElsewhere,
        Self::Updates,
    ];
}

/// STT 모델의 지금 상태.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelState {
    Ready,
    /// 기본 방식이 원격을 써서(D-55) 이 기기 모델을 올려 두지 않는다. 원격이 실패해 이 기기 칸에 처음 오거나 이 기기
    /// 방식 프로필로 녹음할 때 올린다. 할 일이 아니다.
    OnDemand,
    /// 엔진 워커에 올리는 중(준비 운전 포함, 수 초).
    Loading,
    Missing {
        model: String,
    },
    Downloading {
        percent: u8,
    },
    /// 받았지만 올리지 못했거나 설정이 가리키는 모델을 쓸 수 없다. `detail` 은 로그에 남길 오류 문장이다(내용은
    /// 없다: 경로·오류 종류).
    Failed {
        problem: ModelProblem,
        detail: String,
    },
}

/// 단축키 서비스의 지금 상태.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyState {
    /// 감시가 돌고 있다. 등록하지 못한 단축키 목록.
    Running { failures: Vec<HotkeyFailure> },
    /// 감시를 시작하지 못했다. 접근성 권한이 없으면 권한 쪽 할 일로 이미 센다. `detail` 은 로그·진단 정보에 남길 오류
    /// 문장이다.
    NotStarted {
        reason: HotkeyStartFailure,
        detail: String,
    },
}

/// 단축키 감시를 시작하지 못한 까닭. 화면이 「~어요」체 문구를 고른다(`format.ts` 의 `todoText`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyStartFailure {
    /// 앱이 아직 감시를 켜지 않았다.
    NotYet,
    /// 접근성 권한이 없어 키보드 이벤트를 받을 수 없다.
    Accessibility,
    /// 감시 스레드를 띄우지 못했거나 등록기가 시작하지 못했다.
    Failed,
    /// 감시 스레드가 멈췄다.
    Stopped,
    /// 설정 DB를 읽지 못해 단축키를 등록하지 않았다(받아쓰기 없이 뜬 앱).
    SettingsUnreadable,
}

impl HotkeyStartFailure {
    pub fn of(error: &talkloft_platform::HotkeyError) -> Self {
        use talkloft_platform::HotkeyError as E;
        match error {
            E::AccessibilityNotGranted => Self::Accessibility,
            E::Start(_) => Self::Failed,
            E::Stopped => Self::Stopped,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct HotkeyFailure {
    /// `record`, `cancel`, `profile:ai_coding` 처럼.
    pub action: String,
    pub keys: String,
    pub reason: HotkeyFailureReason,
    /// 등록기의 오류 문장. 진단 정보(`system.txt`)와 로그에만 쓰고 화면으로 보내지 않는다.
    #[serde(skip)]
    pub error: String,
}

/// 단축키 하나를 등록하지 못한 까닭.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyFailureReason {
    /// 키 표기를 읽지 못했다. 다시 시도해도 같다.
    InvalidKeys,
    /// 등록기가 거절했다(같은 키 중복, 다른 앱이 쥠 등). 다시 시도하면 될 수 있다.
    Refused,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessInput {
    pub accessibility: PermissionState,
    pub microphone: PermissionState,
    pub model: ModelState,
    pub hotkeys: HotkeyState,
    /// 설정이 `vad.backend: silero` 인데 Silero 모델 파일을 찾지 못했다(runtime `audio::find_silero_model`).
    /// 이때 녹음을 시작하면 마이크를 열지 못한다.
    pub vad_model_missing: bool,
    /// 동기화 오류가 이어진다(`SyncProblem::kind`, D-71: 기기 토큰 거절이나 하루 넘게 서버에 닿지 못함). 받아쓰기는 그대로다.
    pub sync_trouble: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Readiness {
    pub ready: bool,
    pub todos: Vec<Todo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Todo {
    pub item: TodoItem,
    /// 누르면 갈 안내 단계.
    pub step: OnboardingStep,
    /// 안내 단계 대신 갈 설정 창 경로(동기화 할 일은 「동기화」 화면). 없으면 `step` 의 안내 단계다.
    pub route: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TodoItem {
    /// 시작할 때 설정 DB를 읽지 못해 받아쓰기를 시작하지 않았다(config.md 「시작할 때 설정 DB를 읽지 못하면」). 이때는
    /// 이 할 일 하나만 센다 — 받아쓰기 흐름이 없어 권한·모델을 볼 자리가 없다. 누르면 설정 창의 그 화면이다.
    SettingsUnreadable {
        /// 사유의 종류(「깨짐」·「더 새 판」·「판 올리기 실패」·「내용 오류」).
        label: String,
    },
    AccessibilityMissing,
    MicrophoneDenied,
    /// 아직 묻지 않았다(macOS). 녹음을 처음 열 때 시스템 창이 뜬다.
    MicrophoneNotAsked,
    ModelMissing {
        model: String,
    },
    ModelDownloading {
        percent: u8,
    },
    ModelLoading,
    /// 문구는 화면이 `problem` 으로 고른다.
    ModelFailed {
        problem: ModelProblem,
    },
    /// Silero VAD 모델 파일이 없다. `TALKLOFT_SILERO_MODEL` 로 파일을 주거나 `vad.backend: earshot` 으로 바꾼다.
    VadModelMissing,
    /// 접근성 권한은 있는데 단축키 감시를 시작하지 못했다. 앱 다시 시작을 권한다(onboarding.md 「권한 (macOS)」).
    HotkeysNotStarted {
        reason: HotkeyStartFailure,
        restart_suggested: bool,
    },
    HotkeyFailed(HotkeyFailure),
    /// 동기화 오류가 이어진다. 누르면 「동기화」 화면이다. 받아쓰기 준비와 상관없지만 사람이 고쳐야 풀린다(해제된 기기,
    /// 판이 다름, 보안 저장소의 키가 없음, 하루 넘게 서버에 닿지 못함).
    SyncTrouble {
        problem: String,
    },
}

pub fn compute(input: &ReadinessInput) -> Readiness {
    let mut todos = Vec::new();
    let mut push = |item, step| {
        todos.push(Todo {
            item,
            step,
            route: None,
        })
    };
    let accessibility_missing = matches!(input.accessibility, PermissionState::Denied);
    if accessibility_missing {
        push(TodoItem::AccessibilityMissing, OnboardingStep::Permissions);
    }
    match input.microphone {
        PermissionState::Denied | PermissionState::Restricted => {
            push(TodoItem::MicrophoneDenied, OnboardingStep::Permissions)
        }
        PermissionState::NotDetermined => {
            push(TodoItem::MicrophoneNotAsked, OnboardingStep::Permissions)
        }
        PermissionState::Granted | PermissionState::NotRequired | PermissionState::Unknown => {}
    }
    if input.vad_model_missing {
        push(TodoItem::VadModelMissing, OnboardingStep::Microphone);
    }
    match &input.model {
        ModelState::Ready | ModelState::OnDemand => {}
        ModelState::Loading => push(TodoItem::ModelLoading, OnboardingStep::Model),
        ModelState::Missing { model } => push(
            TodoItem::ModelMissing {
                model: model.clone(),
            },
            OnboardingStep::Model,
        ),
        ModelState::Downloading { percent } => push(
            TodoItem::ModelDownloading { percent: *percent },
            OnboardingStep::Model,
        ),
        ModelState::Failed { problem, .. } => push(
            TodoItem::ModelFailed {
                problem: problem.clone(),
            },
            OnboardingStep::Model,
        ),
    }
    match &input.hotkeys {
        HotkeyState::Running { failures } => {
            for failure in failures {
                push(
                    TodoItem::HotkeyFailed(failure.clone()),
                    OnboardingStep::Practice,
                );
            }
        }
        // 권한이 없어서라면 권한 할 일 하나로 충분하다.
        HotkeyState::NotStarted { .. } if accessibility_missing => {}
        HotkeyState::NotStarted { reason, .. } => push(
            TodoItem::HotkeysNotStarted {
                reason: *reason,
                restart_suggested: true,
            },
            OnboardingStep::Permissions,
        ),
    }
    if let Some(problem) = &input.sync_trouble {
        todos.push(Todo {
            item: TodoItem::SyncTrouble {
                problem: problem.clone(),
            },
            step: OnboardingStep::Intro,
            route: Some(crate::events::route::SYNC.to_owned()),
        });
    }
    Readiness {
        ready: todos.is_empty(),
        todos,
    }
}

/// 설정 DB를 읽지 못한 채 떠 있는 앱의 준비 상태.
pub fn settings_unreadable(label: &str) -> Readiness {
    Readiness {
        ready: false,
        todos: vec![Todo {
            item: TodoItem::SettingsUnreadable {
                label: label.to_owned(),
            },
            step: OnboardingStep::Intro,
            route: None,
        }],
    }
}

/// 트레이 메뉴 맨 위 줄.
pub fn tray_label(readiness: &Readiness, lang: crate::ui_language::Lang) -> String {
    use crate::ui_language::{Text, tray_todos};
    if readiness.ready {
        Text::TrayReady.get(lang).to_owned()
    } else {
        tray_todos(readiness.todos.len(), lang)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_good() -> ReadinessInput {
        ReadinessInput {
            accessibility: PermissionState::Granted,
            microphone: PermissionState::Granted,
            model: ModelState::Ready,
            hotkeys: HotkeyState::Running {
                failures: Vec::new(),
            },
            vad_model_missing: false,
            sync_trouble: None,
        }
    }

    fn items(input: &ReadinessInput) -> Vec<(TodoItem, OnboardingStep)> {
        compute(input)
            .todos
            .into_iter()
            .map(|t| (t.item, t.step))
            .collect()
    }

    /// D-55: 기본 방식이 원격을 써서 이 기기 모델을 올려 두지 않은 것은 할 일이 아니다. 원격 먼저에서 기본 모델을
    /// 받지 않았으면 셸이 `Missing` 을 넘겨 할 일로 센다.
    #[test]
    fn a_model_loaded_on_demand_is_not_a_todo() {
        let input = ReadinessInput {
            model: ModelState::OnDemand,
            ..all_good()
        };
        assert!(compute(&input).ready);
        let missing = ReadinessInput {
            model: ModelState::Missing {
                model: "qwen3-asr-1.7b".into(),
            },
            ..all_good()
        };
        assert_eq!(
            items(&missing),
            [(
                TodoItem::ModelMissing {
                    model: "qwen3-asr-1.7b".into()
                },
                OnboardingStep::Model
            )]
        );
    }

    #[test]
    fn everything_in_place_is_ready() {
        let readiness = compute(&all_good());
        assert!(readiness.ready);
        assert_eq!(
            tray_label(&readiness, crate::ui_language::Lang::Ko),
            "준비됨"
        );
    }

    #[test]
    fn design_example_counts_two_todos() {
        // onboarding.md 「준비 상태와 다시 실행」 예: 접근성 권한 없음, 모델 받는 중.
        let input = ReadinessInput {
            accessibility: PermissionState::Denied,
            model: ModelState::Downloading { percent: 40 },
            hotkeys: HotkeyState::NotStarted {
                reason: HotkeyStartFailure::Accessibility,
                detail: "접근성 권한이 없어 단축키를 등록할 수 없습니다".into(),
            },
            ..all_good()
        };
        let readiness = compute(&input);
        assert_eq!(
            tray_label(&readiness, crate::ui_language::Lang::Ko),
            "할 일 2개"
        );
        assert_eq!(
            items(&input),
            vec![
                (TodoItem::AccessibilityMissing, OnboardingStep::Permissions),
                (
                    TodoItem::ModelDownloading { percent: 40 },
                    OnboardingStep::Model
                ),
            ]
        );
    }

    #[test]
    fn hotkeys_failing_with_permission_suggests_restart() {
        let input = ReadinessInput {
            hotkeys: HotkeyState::NotStarted {
                reason: HotkeyStartFailure::Failed,
                detail: "event tap".into(),
            },
            ..all_good()
        };
        assert_eq!(
            items(&input),
            vec![(
                TodoItem::HotkeysNotStarted {
                    reason: HotkeyStartFailure::Failed,
                    restart_suggested: true
                },
                OnboardingStep::Permissions
            )]
        );
    }

    #[test]
    fn each_failed_hotkey_is_a_todo_on_the_practice_step() {
        let failure = HotkeyFailure {
            action: "profile:ai_coding".into(),
            keys: "right_cmd".into(),
            reason: HotkeyFailureReason::Refused,
            error: "taken".into(),
        };
        let input = ReadinessInput {
            hotkeys: HotkeyState::Running {
                failures: vec![failure.clone(), failure.clone()],
            },
            ..all_good()
        };
        assert_eq!(compute(&input).todos.len(), 2);
        assert_eq!(compute(&input).todos[0].step, OnboardingStep::Practice);
        // 등록기의 오류 문장은 화면으로 보내지 않는다(진단 정보에만).
        let sent = serde_json::to_value(&compute(&input).todos[0].item).unwrap();
        assert_eq!(
            sent,
            serde_json::json!({
                "kind": "hotkey_failed",
                "action": "profile:ai_coding",
                "keys": "right_cmd",
                "reason": "refused"
            })
        );
    }

    #[test]
    fn microphone_states() {
        for (state, item) in [
            (PermissionState::Denied, Some(TodoItem::MicrophoneDenied)),
            (
                PermissionState::Restricted,
                Some(TodoItem::MicrophoneDenied),
            ),
            (
                PermissionState::NotDetermined,
                Some(TodoItem::MicrophoneNotAsked),
            ),
            (PermissionState::Unknown, None),
            (PermissionState::NotRequired, None),
        ] {
            let input = ReadinessInput {
                microphone: state,
                ..all_good()
            };
            assert_eq!(
                compute(&input).todos.first().map(|t| t.item.clone()),
                item,
                "{state:?}"
            );
        }
    }

    #[test]
    fn missing_vad_model_is_a_microphone_todo() {
        let input = ReadinessInput {
            vad_model_missing: true,
            ..all_good()
        };
        assert_eq!(
            items(&input),
            vec![(TodoItem::VadModelMissing, OnboardingStep::Microphone)]
        );
    }

    #[test]
    fn model_states_point_to_the_model_step() {
        for model in [
            ModelState::Loading,
            ModelState::Missing { model: "m".into() },
            ModelState::Failed {
                problem: ModelProblem::LoadFailed,
                detail: "x".into(),
            },
        ] {
            let input = ReadinessInput {
                model,
                ..all_good()
            };
            let readiness = compute(&input);
            assert!(!readiness.ready);
            assert_eq!(readiness.todos[0].step, OnboardingStep::Model);
        }
    }

    /// D-71: 동기화 오류가 이어질 때만 할 일이고, 누르면 안내 단계가 아니라 「동기화」 화면이다. 정상 동기화는 알리지 않는다.
    #[test]
    fn a_lasting_sync_error_is_a_todo_that_opens_the_sync_screen() {
        assert!(compute(&all_good()).ready);
        let input = ReadinessInput {
            sync_trouble: Some("unauthorized".into()),
            ..all_good()
        };
        let readiness = compute(&input);
        assert!(!readiness.ready);
        assert_eq!(readiness.todos.len(), 1);
        assert_eq!(
            readiness.todos[0].item,
            TodoItem::SyncTrouble {
                problem: "unauthorized".into()
            }
        );
        assert_eq!(readiness.todos[0].route.as_deref(), Some("/sync"));
    }
}
