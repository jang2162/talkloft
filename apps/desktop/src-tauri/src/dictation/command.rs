//! 선택 텍스트 명령 방식의 판정(selection-context.md 「명령 방식」, D-20·D-66). `edit_selection` 으로 시작한 녹음은 말을
//! 지시로 보고 선택 텍스트를 다시 써서, 미리보기에서 확인한 뒤 선택 영역을 대체한다.
//!
//! 흐름은 [`super::Dictation`] 이 하고, 여기에는 OS·Tauri 를 모르는 판정만 둔다: 읽을지(제외 앱), 읽은 것으로 시작할지
//! (선택 없음·비밀번호 칸·길이), 넣기 직전에 선택이 그대로인지, 체인이 모두 실패했을 때 무엇을 할지.
//!
//! 선택 텍스트·지시는 `Sensitive` 로만 들고 로그에는 글자 수·판정만 남긴다(규칙 3).

use talkloft_config::profiles::ProfileContext;
use talkloft_config::{Platform, Profile};
use talkloft_core::LlmOutput;
use talkloft_core::selection::{self, SelectionContext};
use talkloft_platform::{FocusedApp, SelectionRead};
use talkloft_runtime::Assembly;
use talkloft_store::{SelectionSource, UtteranceStatus};

use crate::events::{CommandReason, Notice};

/// 명령 방식으로 이 앱의 선택 텍스트를 읽을지와 그 한도. 맥락 방식([`super::selection::read_policy`])과 달리
/// `context.selected_text: false` 는 보지 않는다 — 그 설정은 「맥락 방식에서 선택 텍스트 사용」이고(설정 주석), 명령
/// 방식은 선택 텍스트를 고치라고 따로 누른 단축키다. 제외 앱(비밀번호 관리자 등)은 같이 지킨다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CommandPolicy {
    pub max_chars: usize,
    pub fallback_copy: bool,
}

pub(super) fn policy(
    assembly: &Assembly,
    profile: Option<&Profile>,
    focus: &FocusedApp,
    platform: Platform,
) -> Result<CommandPolicy, CommandReason> {
    let defaults = ProfileContext::default();
    let context = profile.map_or(&defaults, |p| &p.context);
    let global = &assembly.config().config.context.exclude_apps;
    if selection::excluded(
        focus.app_id.as_deref(),
        platform,
        global,
        &context.exclude_apps,
    ) {
        return Err(CommandReason::Excluded);
    }
    Ok(CommandPolicy {
        max_chars: usize::try_from(context.max_chars).unwrap_or(usize::MAX),
        fallback_copy: context.selection_fallback_copy,
    })
}

/// 프로필의 LLM 설정으로 명령 방식을 시작해도 되는가(D-66, 사용자 결정). 프로필이 `llm.enabled: false` 면 아니다 —
/// 사용자가 그 프로필에서 글을 LLM 에 보내지 않으려고 껐을 수 있고, 명령 방식은 선택 텍스트까지 보낸다. 프로필 없음은
/// 정리가 켜진 기본값이다.
pub(super) fn llm_allowed(profile: Option<&Profile>) -> bool {
    profile.is_none_or(|p| p.llm.enabled)
}

/// 접근성으로 읽은 결과로 명령을 시작할지. `Ok(None)` 이면 복사 키로 읽어야 한다(접근성으로 판단할 수 없고 프로필이
/// 켰음). 공백뿐인 선택은 선택이 없는 것이다.
pub(super) fn judge_read(
    read: SelectionRead,
    policy: CommandPolicy,
) -> Result<Option<SelectionContext>, CommandReason> {
    match read {
        SelectionRead::Read { text, editable } => judge(
            &text,
            SelectionSource::Accessibility,
            editable,
            policy.max_chars,
        )
        .map(Some),
        SelectionRead::Unsupported if policy.fallback_copy => Ok(None),
        SelectionRead::Unsupported | SelectionRead::Nothing => Err(CommandReason::NoSelection),
        SelectionRead::Refused(_) => Err(CommandReason::Refused),
    }
}

/// 읽은 선택 텍스트로 명령을 시작할지(「선택 텍스트 읽기」: 명령 방식은 `max_chars` 를 넘으면 시작하지 않고 알린다).
/// 맥락 방식처럼 가운데를 줄이지 않는다 — 다시 쓴 글이 선택 영역 전체를 대체한다.
pub(super) fn judge(
    text: &str,
    source: SelectionSource,
    editable: Option<bool>,
    max_chars: usize,
) -> Result<SelectionContext, CommandReason> {
    if selection::exceeds(text, max_chars) {
        return Err(CommandReason::TooLong {
            chars: u32::try_from(text.chars().count()).unwrap_or(u32::MAX),
            max: u32::try_from(max_chars).unwrap_or(u32::MAX),
        });
    }
    SelectionContext::new(text, source, editable, max_chars).ok_or(CommandReason::NoSelection)
}

/// 이 선택을 다시 쓴 글로 바꿀 수 있는가(D-66). 접근성이 편집할 수 없는 곳(웹 본문·메신저 대화 기록 등)이라고 읽었으면
/// 아니다 — 결과는 클립보드에만 남긴다. 복사 키로 읽어 편집 가능 여부를 모르면(`None`) 바꿀 수 있다고 보고, 넣기 직전에
/// 선택이 그대로인지 다시 본다(VS Code 같은 Electron 편집기가 이 길이라 막으면 명령 방식을 못 쓴다).
pub(super) fn replaceable(context: &SelectionContext) -> bool {
    context.editable != Some(false)
}

/// 넣기 직전에 다시 읽은 선택이 녹음을 시작할 때 읽은 것과 같은가(「명령 방식」: 같은 앱, 선택 텍스트가 변하지 않음).
/// `now` 는 지금 앞 앱, `reread` 는 같은 경로(접근성·복사 키)로 다시 읽은 선택 텍스트다. 글자는 그대로 비교한다 —
/// 공백 하나라도 달라졌으면 사용자가 선택을 바꾼 것이다.
pub(super) fn still_selected(
    original: &SelectionContext,
    started_in: &FocusedApp,
    now: Option<&FocusedApp>,
    reread: Option<&str>,
) -> bool {
    now.is_some_and(|now| started_in.is_same_target(now))
        && reread.is_some_and(|text| text == original.text.expose())
}

/// 다시 쓴 글이 없을 때(체인이 모두 실패: 출력 검사 탈락·시간 초과·키 없음)의 기록 상태와 알림(D-66). `output` 은
/// 입력할 것이 있는 명령 발화의 LLM 결과(`trace.llm` 의 `output`)다. `raw` 는 받아쓴 지시라 미리보기에 띄워 선택을
/// 그것으로 바꾸면 안 된다. LLM 기록이 아예 없는 것(`None`)도 다시 쓴 글이 없는 것이다 — 지금은 닿는 길이 없지만, 정리를
/// 건너뛰는 길이 생기면 지시가 「새 텍스트」로 뜨게 된다. 제공자가 결과를 냈거나 취소됐으면 `None`.
pub(super) fn on_chain_failure(
    output: Option<&LlmOutput>,
) -> Option<(UtteranceStatus, Option<Notice>)> {
    match output {
        Some(LlmOutput::Raw { .. }) | None => Some((
            UtteranceStatus::Failed,
            Some(Notice::Command {
                reason: CommandReason::RewriteFailed,
            }),
        )),
        Some(LlmOutput::Provider { .. } | LlmOutput::Cancelled) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(max_chars: usize, fallback_copy: bool) -> CommandPolicy {
        CommandPolicy {
            max_chars,
            fallback_copy,
        }
    }

    #[test]
    fn only_a_selection_read_as_not_editable_is_not_replaceable() {
        let read = |source, editable| judge("글", source, editable, 10).unwrap();
        assert!(!replaceable(&read(
            SelectionSource::Accessibility,
            Some(false)
        )));
        assert!(replaceable(&read(
            SelectionSource::Accessibility,
            Some(true)
        )));
        assert!(replaceable(&read(SelectionSource::Accessibility, None)));
        assert!(replaceable(&read(SelectionSource::CopyFallback, None)));
    }

    #[test]
    fn no_rewrite_is_a_failure_even_without_an_llm_record() {
        let failed = Some((
            UtteranceStatus::Failed,
            Some(Notice::Command {
                reason: CommandReason::RewriteFailed,
            }),
        ));
        assert_eq!(on_chain_failure(None), failed);
        assert_eq!(on_chain_failure(Some(&LlmOutput::Cancelled)), None);
    }

    #[test]
    fn a_selection_over_max_chars_does_not_start() {
        assert_eq!(
            judge("가나다라마", SelectionSource::Accessibility, Some(true), 4).unwrap_err(),
            CommandReason::TooLong { chars: 5, max: 4 }
        );
        let ok = judge("가나다라", SelectionSource::Accessibility, Some(true), 4).unwrap();
        assert_eq!(ok.text.expose(), "가나다라");
        assert!(!ok.truncated);
        assert_eq!(
            judge(" \n ", SelectionSource::CopyFallback, None, 4).unwrap_err(),
            CommandReason::NoSelection
        );
    }

    #[test]
    fn reads_that_cannot_start_a_command() {
        assert_eq!(
            judge_read(SelectionRead::Nothing, policy(10, true)).unwrap_err(),
            CommandReason::NoSelection
        );
        assert_eq!(
            judge_read(SelectionRead::Unsupported, policy(10, false)).unwrap_err(),
            CommandReason::NoSelection
        );
        assert_eq!(
            judge_read(
                SelectionRead::Refused(talkloft_platform::RefusedReason::SecureField),
                policy(10, true)
            )
            .unwrap_err(),
            CommandReason::Refused
        );
        assert!(matches!(
            judge_read(SelectionRead::Unsupported, policy(10, true)),
            Ok(None)
        ));
    }

    fn app(pid: u32) -> FocusedApp {
        FocusedApp {
            app_id: Some("com.example".into()),
            pid: Some(pid),
            ..FocusedApp::default()
        }
    }

    #[test]
    fn the_selection_is_the_same_only_in_the_same_app_with_the_same_text() {
        let original = judge("보내 줘", SelectionSource::Accessibility, Some(true), 100).unwrap();
        let start = app(7);
        assert!(still_selected(
            &original,
            &start,
            Some(&app(7)),
            Some("보내 줘")
        ));
        assert!(!still_selected(
            &original,
            &start,
            Some(&app(8)),
            Some("보내 줘")
        ));
        assert!(!still_selected(&original, &start, None, Some("보내 줘")));
        assert!(!still_selected(
            &original,
            &start,
            Some(&app(7)),
            Some("보내 줘 ")
        ));
        assert!(!still_selected(&original, &start, Some(&app(7)), None));
    }
}
