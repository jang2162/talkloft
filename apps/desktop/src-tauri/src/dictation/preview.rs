//! 미리보기 패널의 흐름 쪽(floating-ui.md 「미리보기 패널」·「포커스 처리」·「기록과 학습」, D-51·D-52).
//!
//! 처리 작업은 패널을 띄운 뒤 사용자의 결정(입력·취소)을 기다린다. 패널은 조각과 조작을 명령으로 주고받는다 —
//! 받아쓴 텍스트는 이벤트에 싣지 않는다(규칙 3, 알약의 조각 텍스트와 같다). 조각 나누기·정렬·조작은 core 의
//! [`PreviewDraft`] 가 한다.

use std::fmt;

use serde::Serialize;
use specta::Type;
use talkloft_core::preview::{EditOp, PreviewDraft};
use talkloft_core::{LlmOutput, Trace};
use talkloft_platform::FocusedApp;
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
    /// 처음과 달라졌으면 마지막 조작: `edit`, `revert`, `delete`.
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
    Edit { index: u32, text: String },
    Revert { index: u32 },
    Delete { index: u32 },
    EditAll { text: String },
}

impl fmt::Debug for PreviewOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Edit { index, .. } => write!(f, "Edit({index})"),
            Self::Revert { index } => write!(f, "Revert({index})"),
            Self::Delete { index } => write!(f, "Delete({index})"),
            Self::EditAll { .. } => f.write_str("EditAll"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PreviewError {
    #[error("미리보기가 열려 있지 않다")]
    NotOpen,
    #[error("그 조각이 없다")]
    NoSegment,
}

impl PreviewOp {
    pub(super) fn apply(&self, draft: &mut PreviewDraft) -> Result<(), PreviewError> {
        let index = |i: &u32| usize::try_from(*i).unwrap_or(usize::MAX);
        let applied = match self {
            Self::Edit { index: i, text } => draft.edit(index(i), text),
            Self::Revert { index: i } => draft.revert(index(i)),
            Self::Delete { index: i } => draft.delete(index(i)),
            Self::EditAll { text } => {
                draft.edit_all(text);
                true
            }
        };
        applied.then_some(()).ok_or(PreviewError::NoSegment)
    }
}

impl OpenPreview {
    pub(super) fn view(&self, waiting: u32) -> PreviewView {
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
        }
    }
}

/// 위쪽 줄과 `ⓘ` 요약을 트레이스에서 만든다.
pub(super) fn header_and_summary(
    trace: &Trace,
    profile: Option<PillProfile>,
    app_id: Option<String>,
) -> (PreviewHeader, TraceSummary) {
    let (llm_provider, llm_note) = match trace.llm.as_ref().map(|l| &l.output) {
        Some(LlmOutput::Provider { provider, .. }) => (Some(provider.clone()), None),
        Some(LlmOutput::Raw { reason, .. }) => (None, Some(reason.as_skipped_reason().to_owned())),
        Some(LlmOutput::Cancelled) => (None, None),
        None => (None, trace.llm_skipped_reason.clone()),
    };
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
            base_prompt_version: prompt.map(|_| talkloft_core::BASE_PROMPT_VERSION.to_owned()),
        },
    )
}
