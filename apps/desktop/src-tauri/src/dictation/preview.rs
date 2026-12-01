//! 미리보기 패널의 흐름 쪽(floating-ui.md 「미리보기 패널」·「포커스 처리」·「기록과 학습」, D-51·D-52).
//!
//! 처리 작업은 패널을 띄운 뒤 사용자의 결정(입력·취소)을 기다린다. 패널은 조각과 조작을 명령으로 주고받는다 —
//! 받아쓴 텍스트는 이벤트에 싣지 않는다(규칙 3, 알약의 조각 텍스트와 같다). 조각 나누기·정렬·조작은 core 의
//! [`PreviewDraft`] 가 한다.

use std::fmt;

use serde::Serialize;
use specta::Type;
use std::sync::Arc;

use talkloft_core::preview::{CleanedInput, EditOp, PreviewDraft};
use talkloft_core::{CancelToken, LlmOutput, LlmTrace, ProfileChoice, Trace};
use talkloft_platform::FocusedApp;
use talkloft_runtime::Assembly;
use talkloft_store::UtteranceId;
use tokio::sync::oneshot;

use crate::events::PillProfile;

/// 열려 있는 미리보기 하나. [`super::State::preview`] 에 둔다.
pub(super) struct OpenPreview {
    pub id: UtteranceId,
    pub draft: PreviewDraft,
    pub header: PreviewHeader,
    pub summary: TraceSummary,
    /// 녹음을 시작한 앱(붙여넣을 대상).
    pub focus: FocusedApp,
    /// 프로필이 `on_focus_change: paste` 다 — 다른 앱으로 갔어도 묻지 않고 지금 앱에 넣는다.
    pub follow_focus: bool,
    pub decision: Option<oneshot::Sender<Decision>>,
    /// 패널 창이 키 윈도다(D-59). 띄운 직후는 `false` 이고 패널 창이 키를 얻었다고 알리면 `true` 가 된다.
    pub has_key: bool,
    /// 화면이 고른 조각(`PreviewOp::Select`). 녹음 단축키의 다시 말하기가 이 조각을 바꾼다(D-61).
    pub selected: usize,
    /// 원래 발화의 구성·프로필. 다시 말하기가 이것으로 받아쓰고 정리한다(D-61).
    pub origin: Origin,
    /// 지금 결과를 낸 프로필(위쪽 줄 `[번호 이름]` 의 표시). 처음은 녹음한 프로필, 다시 정리하면 고른 프로필.
    pub current_profile: Option<String>,
    /// 패널 안에서 도는 다시 정리·다시 말하기. 도는 동안 다른 조작을 받지 않는다.
    pub task: Option<PanelTask>,
    /// 패널에 한 번 보일 알림. 다음 조작에서 지운다.
    pub note: Option<PreviewNote>,
    /// 다시 정리한 결과. 있으면 패널을 닫을 때 발화의 LLM 기록을 이것으로 바꾼다(D-61 「기록」).
    pub recleaned: Option<CleanedInput>,
    /// 패널 작업마다 하나씩 늘린다. 끝난 작업이 그 사이 시작된 다른 작업의 자리를 덮지 않게 한다.
    pub generation: u64,
    /// 선택 텍스트 명령 방식(D-20)의 패널이면 다시 쓸 원래 선택 텍스트. 패널이 새 텍스트와 나란히 보인다. 명령 패널은
    /// `R`·다시 정리·다시 말하기를 받지 않는다.
    pub command: Option<talkloft_core::Sensitive<String>>,
    /// 명령 방식 패널의 선택을 바꿀 수 있다(`PreviewCommand::replaceable`). 정리 패널은 쓰지 않는다.
    pub replaceable: bool,
}

/// 원래 발화의 구성과 프로필(녹음을 시작할 때 받은 것).
#[derive(Clone)]
pub(super) struct Origin {
    pub assembly: Arc<Assembly>,
    pub choice: Option<ProfileChoice>,
    pub pill: Option<crate::events::PillProfile>,
    /// 원래 발화가 맥락으로 쓴 선택 텍스트(D-20). 다시 정리·다시 말하기가 같은 맥락으로 정리한다.
    pub selection: Option<talkloft_core::Sensitive<String>>,
}

/// 패널 안에서 도는 작업 하나.
pub(super) struct PanelTask {
    pub kind: PanelTaskKind,
    pub cancel: CancelToken,
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PanelTaskKind {
    /// 다른 프로필로 다시 정리 중. `loading_model` 이면 준비 운전을 기다린다(D-60).
    Reclean {
        profile_id: String,
        profile: String,
        name_is_default: bool,
        loading_model: bool,
    },
    /// 조각 `index` 를 다시 말하는 중. `recording` 이 아니면 받아쓰기·정리 중이다.
    Respeak { index: usize, recording: bool },
}

impl PanelTask {
    fn view(&self) -> PreviewBusy {
        match &self.kind {
            PanelTaskKind::Reclean {
                profile_id,
                profile,
                name_is_default,
                loading_model,
            } => PreviewBusy::Recleaning {
                profile_id: profile_id.clone(),
                profile: profile.clone(),
                name_is_default: *name_is_default,
                loading_model: *loading_model,
            },
            PanelTaskKind::Respeak { index, recording } => PreviewBusy::Respeaking {
                index: u32::try_from(*index).unwrap_or(u32::MAX),
                recording: *recording,
            },
        }
    }
}

/// 패널이 지금 하고 있는 일(D-61). 화면은 이것이 있는 동안 다른 조작을 보내지 않는다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreviewBusy {
    /// 다른 프로필로 다시 정리 중(`profile` 은 보일 이름, `profile_id` 와 `name_is_default` 는 화면이 기본 프로필 이름을
    /// 화면 언어로 고를 때 쓴다 — D-70 「기본 프로필 이름」).
    Recleaning {
        profile_id: String,
        profile: String,
        name_is_default: bool,
        loading_model: bool,
    },
    /// 조각 `index` 를 다시 말하는 중. `recording` 이 아니면 받아쓰기·정리 중.
    Respeaking { index: u32, recording: bool },
}

/// 패널에 한 번 보일 알림(D-61).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreviewNote {
    /// 다시 정리하며 고친 것 `count` 개를 버렸다.
    DiscardedEdits { count: u32 },
    /// 다시 정리의 체인이 모두 실패했다. 앞 결과를 그대로 둔다.
    RecleanFailed,
    /// 다시 말한 것에서 받아쓴 것이 없다. 조각은 그대로다.
    NothingHeard,
    /// 다시 말한 것을 받아쓰지 못했다(STT 실패). 조각은 그대로다.
    RespeakFailed,
    /// 다시 말한 것으로 바꿀 조각이 없다(고른 조각이 패널에 없음). 패널은 그대로다.
    SegmentGone,
}

/// `1`~`9` 의 번호 하나(D-61): 지금 설정의 켜진 프로필 앞 9개.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PreviewProfile {
    /// 1부터.
    pub number: u32,
    pub id: String,
    pub name: String,
    /// 저장된 이름이 기본 YAML 의 이름 그대로다(D-70 「기본 프로필 이름」).
    pub name_is_default: bool,
    pub color: Option<String>,
    /// 지금 결과를 낸 프로필이다.
    pub current: bool,
}

/// `1`~`9` 에 놓을 프로필: 지금 설정(`profiles.yaml` 순서)의 켜진 프로필 앞 9개. 정리가 꺼진 프로필도 든다.
pub(super) fn reclean_profiles(assembly: &Assembly) -> Vec<(usize, &talkloft_config::Profile)> {
    assembly
        .config()
        .profiles
        .profiles
        .iter()
        .enumerate()
        .filter(|(_, p)| p.enabled)
        .take(9)
        .collect()
}

/// 사용자가 패널에서 고른 것.
#[derive(Debug)]
pub(super) enum Decision {
    Insert {
        /// `⌘Enter`: 프로필 `press_enter` 와 상관없이 이번만 붙여넣은 뒤 Enter.
        enter: bool,
        target: Target,
    },
    /// `Esc`. 결과는 기록에 남는다(D-52).
    Cancel,
}

#[derive(Debug)]
pub(super) enum Target {
    /// 녹음을 시작한 앱. 다른 앱으로 갔었으면 그 앱을 앞으로 가져온 뒤 넣는다.
    Original { reactivate: bool },
    /// 지금 앞에 있는 앱.
    Current(FocusedApp),
}

/// 패널 위쪽 줄(floating-ui.md 「미리보기 패널」): 프로필, 붙여넣을 앱, LLM 제공자.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PreviewHeader {
    pub profile: Option<PillProfile>,
    /// 붙여넣을 앱(번들 ID).
    pub app_id: Option<String>,
    /// 결과를 낸 LLM 제공자. 정리하지 않았거나 원문으로 끝났으면 `None` 이고 까닭은 `llm_note`.
    pub llm_provider: Option<String>,
    /// `utterance.llm_skipped_reason` 값(`fallback_auth`, `short_utterance` 등).
    pub llm_note: Option<String>,
}

/// `ⓘ` 트레이스 요약(STT 모델, 사전 치환, 프롬프트 버전).
#[derive(Clone, PartialEq, Eq, Serialize, Type)]
pub struct TraceSummary {
    pub stt_provider: Option<String>,
    pub stt_model: Option<String>,
    /// 적용된 사전 치환(받아쓴 원문 → 바꾼 말). 받아쓴 내용이라 명령으로만 보낸다.
    pub replacements: Vec<ReplacementHit>,
    /// `prompt_version.id`(조립된 system 프롬프트의 해시). LLM 을 부르지 않았으면 `None`.
    pub prompt_version: Option<String>,
    pub base_prompt_version: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Type)]
pub struct ReplacementHit {
    pub from: String,
    pub to: String,
}

impl fmt::Debug for TraceSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TraceSummary")
            .field("stt_model", &self.stt_model)
            .field("replacements", &self.replacements.len())
            .field("prompt_version", &self.prompt_version)
            .finish_non_exhaustive()
    }
}

/// 패널이 읽는 지금 상태. 받아쓴 텍스트가 들어 있어 명령 응답으로만 보내고 로그에 쓰지 않는다(`Debug` 는 수만).
#[derive(Clone, PartialEq, Serialize, Type)]
pub struct PreviewView {
    pub utterance_id: String,
    pub header: PreviewHeader,
    pub segments: Vec<PreviewSegment>,
    /// 지금 입력하면 들어갈 텍스트.
    pub text: String,
    /// 전체 편집(`⌘E`)을 했다. 조각 대신 고친 전체 하나를 보인다.
    pub whole: bool,
    pub edit_count: u32,
    pub summary: TraceSummary,
    /// 이 패널 뒤에 기다리는 받아쓰기 수(패널이 뜨기 전에 녹음해 정리 중이거나 입력 차례를 기다리는 발화). 패널이 닫힐
    /// 때까지 입력하지 않으므로 보인다. 패널이 상태를 읽을 때 센다.
    pub waiting: u32,
    /// `1`~`9` 의 프로필(D-61).
    pub profiles: Vec<PreviewProfile>,
    /// 패널 안에서 도는 작업. 있으면 화면은 다른 조작을 보내지 않는다.
    pub busy: Option<PreviewBusy>,
    pub note: Option<PreviewNote>,
    /// 선택 텍스트 명령 방식(D-20)의 패널이면 그 원래 선택. 화면은 새 텍스트와 나란히 보이고 `R`·`Space`·`1`~`9` 를 막는다.
    pub command: Option<PreviewCommand>,
}

/// 명령 방식 패널의 원래 선택 텍스트. 내용이라 명령 응답으로만 보낸다.
#[derive(Clone, PartialEq, Eq, Serialize, Type)]
pub struct PreviewCommand {
    pub selected_text: String,
    /// 선택 영역을 바꿀 수 있다. 접근성이 편집할 수 없는 곳이라고 읽었으면 `false` — `Enter` 는 결과를 클립보드에만
    /// 남긴다(D-66). 화면은 이것을 미리 보인다.
    pub replaceable: bool,
}

impl fmt::Debug for PreviewView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreviewView")
            .field("utterance_id", &self.utterance_id)
            .field("segments", &self.segments.len())
            .field("edit_count", &self.edit_count)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Type)]
pub struct PreviewSegment {
    pub text: String,
    /// 이 조각에 맞춘 LLM 입력(사전 치환 후) 부분.
    pub original: String,
    pub tone_changed: bool,
    pub ending_changed: bool,
    pub words_changed: bool,
    /// 처음과 달라졌으면 마지막 조작: `edit`, `revert`, `delete`, `respeak`.
    pub op: Option<String>,
}

/// 입력을 눌렀을 때. 다른 앱으로 갔으면 어디에 넣을지 묻는다(floating-ui.md 「포커스 처리」 끝 문단).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreviewSubmit {
    /// 패널을 닫고 넣는다.
    Inserting,
    /// 녹음을 시작한 앱이 더 이상 앞에 있지 않다. `preview_submit` 를 `target` 과 함께 다시 부른다.
    AskTarget {
        original_app: Option<String>,
        current_app: Option<String>,
    },
}

/// `AskTarget` 뒤에 고른 곳.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PreviewTarget {
    Original,
    Current,
}

/// 패널 조작 하나.
#[derive(Clone, PartialEq, Eq, serde::Deserialize, Type)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PreviewOp {
    Edit {
        index: u32,
        text: String,
    },
    Revert {
        index: u32,
    },
    Delete {
        index: u32,
    },
    EditAll {
        text: String,
    },
    /// 화면이 조각을 골랐다(`↑` `↓`·클릭). 녹음 단축키의 다시 말하기가 이 조각을 바꾼다(D-61). 결과는 바꾸지 않는다.
    Select {
        index: u32,
    },
}

impl fmt::Debug for PreviewOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Edit { index, .. } => write!(f, "Edit({index})"),
            Self::Revert { index } => write!(f, "Revert({index})"),
            Self::Delete { index } => write!(f, "Delete({index})"),
            Self::EditAll { .. } => f.write_str("EditAll"),
            Self::Select { index } => write!(f, "Select({index})"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PreviewError {
    #[error("미리보기가 열려 있지 않다")]
    NotOpen,
    #[error("그 조각이 없다")]
    NoSegment,
    #[error("패널이 다시 정리·다시 말하기 중이다")]
    Busy,
    #[error("그 번호의 프로필이 없다")]
    NoProfile,
    /// 명령 방식의 패널이라 `R`(원문으로)·다시 정리·다시 말하기를 받지 않는다.
    #[error("명령 방식의 미리보기는 그 조작을 받지 않는다")]
    NotInCommand,
}

impl PreviewOp {
    pub(super) fn apply(&self, open: &mut OpenPreview) -> Result<(), PreviewError> {
        let index = |i: &u32| usize::try_from(*i).unwrap_or(usize::MAX);
        if let Self::Select { index: i } = self {
            let i = index(i);
            if i >= open.draft.segments().len() {
                return Err(PreviewError::NoSegment);
            }
            open.selected = i;
            return Ok(());
        }
        if open.task.is_some() {
            return Err(PreviewError::Busy);
        }
        // 명령 방식의 조각은 다시 쓴 글이다. 되돌릴 「원문」(LLM 입력)은 지시라 의미가 없다.
        if open.command.is_some() && matches!(self, Self::Revert { .. }) {
            return Err(PreviewError::NotInCommand);
        }
        open.note = None;
        let draft = &mut open.draft;
        let applied = match self {
            Self::Edit { index: i, text } => draft.edit(index(i), text),
            Self::Revert { index: i } => draft.revert(index(i)),
            Self::Delete { index: i } => draft.delete(index(i)),
            Self::EditAll { text } => {
                draft.edit_all(text);
                true
            }
            Self::Select { .. } => unreachable!("handled above"),
        };
        // 전체 편집은 조각을 하나로 만든다. 화면은 선택을 줄여 그리지만 `Select` 를 보내지 않으므로 여기서 줄인다 —
        // 안 그러면 녹음 단축키의 다시 말하기가 없는 조각을 고른다(D-61 「전체 편집 뒤라 조각이 하나면 그 전체」).
        open.clamp_selected();
        applied.then_some(()).ok_or(PreviewError::NoSegment)
    }
}

impl OpenPreview {
    /// 고른 조각을 조각 수 안으로 줄인다.
    pub(super) fn clamp_selected(&mut self) {
        self.selected = self
            .selected
            .min(self.draft.segments().len().saturating_sub(1));
    }

    pub(super) fn view(&self, waiting: u32, profiles: Vec<PreviewProfile>) -> PreviewView {
        let segments = self
            .draft
            .segments()
            .into_iter()
            .map(|s| PreviewSegment {
                text: s.text.expose().clone(),
                original: s.original.expose().clone(),
                tone_changed: s.marks.tone,
                ending_changed: s.marks.ending,
                words_changed: s.marks.words,
                op: s.op.map(|op: EditOp| op.as_str().to_owned()),
            })
            .collect();
        PreviewView {
            utterance_id: self.id.to_string(),
            header: self.header.clone(),
            segments,
            text: self.draft.text().expose().clone(),
            whole: self.draft.is_whole(),
            edit_count: self.draft.edit_count(),
            summary: self.summary.clone(),
            waiting,
            profiles,
            busy: self.task.as_ref().map(PanelTask::view),
            note: self.note,
            command: self.command.as_ref().map(|t| PreviewCommand {
                selected_text: t.expose().clone(),
                replaceable: self.replaceable,
            }),
        }
    }

    /// 다시 정리한 결과로 패널을 다시 채운다(D-61). 앞의 편집은 버리고, 고친 것이 있었으면 알림을 남긴다.
    pub(super) fn reclean(
        &mut self,
        cleaned: CleanedInput,
        text: &str,
        profile: &talkloft_config::Profile,
        skipped: Option<String>,
    ) {
        let discarded = self.draft.edit_count();
        self.draft = PreviewDraft::new(text, self.draft.input().expose());
        self.clamp_selected();
        let (llm_provider, llm_note) = llm_header(cleaned.llm.as_ref(), skipped);
        self.header.profile = Some(crate::dictation::pill_profile(
            profile,
            talkloft_core::ProfileSource::Hotkey,
        ));
        self.header.llm_provider = llm_provider;
        self.header.llm_note = llm_note;
        let prompt = cleaned.llm.as_ref().map(|l| &l.prompt);
        self.summary.prompt_version = prompt.map(|p| p.version_id().to_string());
        self.summary.base_prompt_version = prompt.map(|p| p.base_version().to_owned());
        self.current_profile = Some(profile.id.clone());
        self.note = (discarded > 0).then_some(PreviewNote::DiscardedEdits { count: discarded });
        self.recleaned = Some(cleaned);
    }
}

/// 위쪽 줄의 LLM 칸: 결과를 낸 제공자, 아니면 까닭(`utterance.llm_skipped_reason` 값).
fn llm_header(llm: Option<&LlmTrace>, skipped: Option<String>) -> (Option<String>, Option<String>) {
    match llm.map(|l| &l.output) {
        Some(LlmOutput::Provider { provider, .. }) => (Some(provider.clone()), None),
        Some(LlmOutput::Raw { reason, .. }) => (None, Some(reason.as_skipped_reason().to_owned())),
        Some(LlmOutput::Cancelled) => (None, None),
        None => (None, skipped),
    }
}

/// 위쪽 줄과 `ⓘ` 요약을 트레이스에서 만든다.
pub(super) fn header_and_summary(
    trace: &Trace,
    profile: Option<PillProfile>,
    app_id: Option<String>,
) -> (PreviewHeader, TraceSummary) {
    let (llm_provider, llm_note) = llm_header(trace.llm.as_ref(), trace.llm_skipped_reason.clone());
    let transcript = &trace.session.transcript;
    let replacements = trace
        .replaced
        .as_ref()
        .map(|r| {
            r.hits
                .iter()
                .map(|h| ReplacementHit {
                    from: h.matched.expose().clone(),
                    to: h.to.clone(),
                })
                .collect()
        })
        .unwrap_or_default();
    let prompt = trace.llm.as_ref().map(|l| &l.prompt);
    (
        PreviewHeader {
            profile,
            app_id,
            llm_provider,
            llm_note,
        },
        TraceSummary {
            stt_provider: transcript.provider.clone(),
            stt_model: transcript.model.clone(),
            replacements,
            prompt_version: prompt.map(|p| p.version_id().to_string()),
            base_prompt_version: prompt.map(|p| p.base_version().to_owned()),
        },
    )
}
