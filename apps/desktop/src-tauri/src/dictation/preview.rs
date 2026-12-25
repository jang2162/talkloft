//! 미리보기 패널의 흐름 쪽(floating-ui.md 「미리보기 패널」·「포커스 처리」·「기록과 학습」, D-52·D-92).
//!
//! 처리 작업은 패널을 띄운 뒤 사용자의 결정(입력·취소)을 기다린다. 글의 주인은 화면의 에디터이고, 여기에는 에디터가 바뀔
//! 때마다 보낸 사본([`Draft`])을 둔다. 전역 취소와 앱 종료는 그 사본을 기록한다. 받아쓴 텍스트는 이벤트에 싣지 않는다
//! (규칙 3).

use std::fmt;

use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::Arc;

use talkloft_config::HotkeyAction;
use talkloft_config::hotkey::{PanelAction, canonical_keys, modifiers_only};
use talkloft_core::preview::CleanedInput;
use talkloft_core::{
    CancelToken, EditTarget, ErrorKind, FallbackReason, LlmOutput, LlmTrace, ProfileChoice,
    Sensitive, Trace, Utf16Range,
};
use talkloft_platform::{FocusedApp, HeldHotkey};
use talkloft_runtime::Assembly;
use talkloft_store::UtteranceId;
use tokio::sync::oneshot;

use crate::events::{Notice, PillProfile};

/// 열려 있는 미리보기 하나. [`super::State::preview`] 에 둔다.
pub(super) struct OpenPreview {
    pub id: UtteranceId,
    pub draft: Draft,
    /// 패널에 채운 정리 결과. 번호(차례)를 에디터의 되돌리기 기록이 쥐므로 빼거나 다시 매기지 않는다. 0번이 처음 결과다.
    pub results: Vec<PanelResult>,
    /// 처음 LLM 에 넘긴 글. 다시 정리는 늘 이것으로 한다(D-61).
    pub input: Sensitive<String>,
    /// 녹음을 시작한 앱(붙여넣을 대상).
    pub focus: FocusedApp,
    /// 프로필이 `on_focus_change: paste` 다 — 다른 앱으로 갔어도 묻지 않고 지금 앱에 넣는다.
    pub follow_focus: bool,
    pub decision: Option<oneshot::Sender<Decision>>,
    /// 패널 창이 키 윈도다(D-59). 띄운 직후는 `false` 이고 패널 창이 키를 얻었다고 알리면 `true` 가 된다.
    pub has_key: bool,
    /// 원래 발화의 구성·프로필. 음성 수정이 이것으로 받아쓰고 정리한다(D-61).
    pub origin: Origin,
    /// 패널 안에서 도는 다시 정리·음성 수정. 도는 동안 다른 조작을 받지 않는다.
    pub task: Option<PanelTask>,
    /// 마지막으로 끝난 작업이 글에 한 일. `draft` 에는 이미 들어 있다.
    pub outcome: Option<PreviewOutcome>,
    /// 패널에 한 번 보일 알림. 다음 작업이나 다음 직접 입력에서 지운다.
    pub note: Option<PreviewNote>,
    /// 마지막 음성 수정이 실패했으면 그것. 같은 말로 다시 실행하려고 다음 작업이나 다음 직접 입력까지만 쥔다.
    pub failed: Option<FailedVoice>,
    /// 마지막으로 녹음 단축키를 누르기 전의 알림. 그 누름이 조합이었으면 되돌린다.
    pub before_press: Option<BeforePress>,
    /// 패널이 열린 동안 끝난 다른 발화의 알림. 알약은 패널을 덮으므로 여기에 보인다.
    pub behind: Vec<Notice>,
    /// 패널 작업마다 하나씩 늘린다. 끝난 작업이 그 사이 시작된 다른 작업의 자리를 덮지 않게 한다.
    pub generation: u64,
    /// 선택 텍스트 명령 방식(D-20)의 패널이면 다시 쓸 원래 선택 텍스트. 패널이 새 텍스트와 나란히 보인다. 다시 정리는
    /// 받지 않는다 — LLM 입력이 지시다.
    pub command: Option<Sensitive<String>>,
    /// 명령 방식 패널의 선택을 바꿀 수 있다(`PreviewCommand::replaceable`). 정리 패널은 쓰지 않는다.
    pub replaceable: bool,
}

/// 에디터 글의 사본. 위치는 UTF-16 이고 줄바꿈은 에디터처럼 `\n` 하나다 — 다르면 글자 위치가 어긋난다.
pub(super) struct Draft {
    pub text: Sensitive<String>,
    pub selection: Utf16Range,
    pub head: u32,
    /// 지금 글이 나온 정리 결과의 번호([`OpenPreview::results`]).
    pub result: usize,
    pub ops: Vec<EditOpKind>,
    /// 마지막으로 받은 [`PreviewSync::revision`].
    pub revision: u32,
    /// 에디터가 잠긴 뒤에 보낸 글이다. 음성 수정은 이 글로 바꿀 자리를 정한다.
    pub locked: bool,
}

impl Draft {
    pub fn new(text: &str) -> Self {
        let text = newlines(text);
        let end = utf16_len(&text);
        Self {
            text: Sensitive::new(text),
            selection: Utf16Range { from: end, to: end },
            head: end,
            result: 0,
            ops: Vec::new(),
            revision: 0,
            locked: false,
        }
    }

    /// 선택과 커서를 담은 수정 대상. 위치가 글 밖이나 글자 중간이면 `None`.
    pub fn target(&self) -> Option<EditTarget> {
        EditTarget::new(self.text.clone(), self.selection, self.head)
    }

    /// 화면의 에디터와 똑같이 바꾼다(preview/editor/state.ts `applyResult`). 위치가 맞지 않으면 바꾸지 않고 `false`.
    fn apply(&mut self, outcome: &PreviewOutcome) -> bool {
        let range = Utf16Range {
            from: outcome.from,
            to: outcome.to,
        };
        let Some(bytes) = range.to_bytes(self.text.expose()) else {
            return false;
        };
        let mut text = self.text.expose().clone();
        text.replace_range(bytes, &outcome.insert);
        self.text = Sensitive::new(text);
        self.head = outcome.from + utf16_len(&outcome.insert);
        self.selection = Utf16Range {
            from: self.head,
            to: self.head,
        };
        match outcome.kind.op() {
            Some(op) => self.ops.push(op),
            None => {
                self.ops.clear();
                self.result = usize::try_from(outcome.result).unwrap_or(usize::MAX);
            }
        }
        true
    }
}

/// 에디터가 쓰는 줄바꿈(`\n`)으로.
pub(super) fn newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

pub(super) fn utf16_len(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX)
}

/// 녹음 단축키를 누르기 전의 알림([`OpenPreview::note`]·[`OpenPreview::failed`]).
pub(super) struct BeforePress {
    /// 그 누름의 명령의 시각([`PanelTask::press`]).
    press: std::time::Instant,
    note: Option<PreviewNote>,
    failed: Option<FailedVoice>,
    /// 그때까지 본 결과([`PreviewOutcome::seq`]). 그 뒤에 글이 바뀌었으면 되돌리지 않는다.
    seq: u32,
}

/// 글을 바꾸지 못하고 끝난 음성 수정.
#[derive(Clone)]
pub(super) struct FailedVoice {
    /// 그 작업의 [`PanelTask::generation`].
    pub turn: u64,
    pub purpose: EditPurpose,
    /// 알아들은 말(사전 치환까지). 받아쓰지 못했으면 비어 있다.
    pub heard: Sensitive<String>,
    pub reason: VoiceFailure,
}

/// 패널에 채운 정리 결과 하나.
pub(super) struct PanelResult {
    /// 이 결과를 만든 구성.
    pub assembly: Arc<Assembly>,
    pub text: Sensitive<String>,
    pub header: PreviewHeader,
    pub summary: TraceSummary,
    pub profile_id: Option<String>,
    /// 다시 정리한 결과면 그 LLM 기록. 이 결과로 패널을 닫으면 발화의 기록이 이것이 된다(D-61 「기록」). 처음 결과는
    /// 발화의 트레이스에 이미 있어 `None` 이다.
    pub cleaned: Option<CleanedInput>,
}

/// 패널을 닫을 때의 글.
pub(super) struct EditedText {
    pub text: Sensitive<String>,
    ops: Vec<EditOpKind>,
    /// 정리 결과에서 달라졌다.
    changed: bool,
}

impl EditedText {
    pub fn is_blank(&self) -> bool {
        self.text.expose().trim().is_empty()
    }

    /// 수정 로그에 남길 것이 있다.
    pub fn is_correction(&self) -> bool {
        self.changed && !self.is_blank()
    }

    /// `utterance.preview_edit_count`: 남은 조작 수. 직접 고친 것은 몇 번이든 하나다. 글이 정리 결과 그대로면 0이다.
    pub fn edit_count(&self) -> u32 {
        if !self.changed {
            return 0;
        }
        edit_count(&self.ops)
    }

    /// `correction.edit_ops_json`: 일어난 순서의 조작 `[{"op":"edit"},{"op":"respeak"}]`. 내용은 없다.
    pub fn ops_json(&self) -> String {
        let ops: Vec<_> = self
            .ops
            .iter()
            .map(|op| serde_json::json!({ "op": op }))
            .collect();
        serde_json::Value::Array(ops).to_string()
    }
}

fn edit_count(ops: &[EditOpKind]) -> u32 {
    let typed = ops.contains(&EditOpKind::Edit);
    let spoken = ops.iter().filter(|op| **op != EditOpKind::Edit).count();
    u32::try_from(spoken + usize::from(typed)).unwrap_or(u32::MAX)
}

/// 원래 발화의 구성과 프로필(녹음을 시작할 때 받은 것).
#[derive(Clone)]
pub(super) struct Origin {
    pub assembly: Arc<Assembly>,
    pub choice: Option<ProfileChoice>,
    pub pill: Option<crate::events::PillProfile>,
    /// 원래 발화가 맥락으로 쓴 선택 텍스트(D-20). 다시 정리·음성 수정이 같은 맥락으로 정리한다.
    pub selection: Option<Sensitive<String>>,
}

/// 패널 안에서 도는 작업 하나.
pub(super) struct PanelTask {
    pub kind: PanelTaskKind,
    pub cancel: CancelToken,
    pub generation: u64,
    /// 녹음 단축키가 시작했으면 그 명령의 시각(`HotkeyCommand::at`).
    pub press: Option<std::time::Instant>,
    /// 바꿀 글과 자리가 정해졌다. 이 뒤로 이 작업이 끝날 때까지 온 글은 받지 않는다.
    pub frozen: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum PanelTaskKind {
    /// 다른 프로필로 다시 정리 중. `loading_model` 이면 준비 운전을 기다린다(D-60).
    Reclean {
        profile_id: String,
        profile: String,
        name_is_default: bool,
        loading_model: bool,
    },
    Voice {
        purpose: EditPurpose,
        /// 녹음 단축키로 시작했다. 목적은 잠긴 글에 선택이 있는지로 다시 정한다 — 단축키를 누른 순간 받아 둔 선택은 한 걸음
        /// 늦을 수 있다.
        by_key: bool,
        stage: VoiceStage,
    },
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
            PanelTaskKind::Voice { purpose, stage, .. } => PreviewBusy::Voice {
                purpose: *purpose,
                stage: stage.clone(),
            },
        }
    }
}

/// 말로 고치는 목적. 이름은 조작([`EditOpKind`])과 같다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum EditPurpose {
    /// 전체 내용 수정. 말은 지시다.
    #[serde(rename = "edit_all")]
    All,
    /// 선택영역 수정. 말은 지시다.
    #[serde(rename = "edit_selection")]
    Selection,
    /// 다시 녹음. 말은 선택한 부분을 대신할 내용이다.
    #[serde(rename = "respeak")]
    Respeak,
    /// 커서에 추가. 말은 커서 자리에 끼울 내용이다.
    #[serde(rename = "append")]
    Append,
}

impl EditPurpose {
    pub(super) fn core(self) -> talkloft_core::EditPurpose {
        match self {
            Self::All => talkloft_core::EditPurpose::All,
            Self::Selection => talkloft_core::EditPurpose::Selection,
            Self::Respeak => talkloft_core::EditPurpose::Respeak,
            Self::Append => talkloft_core::EditPurpose::Append,
        }
    }

    pub(super) fn kind(self) -> EditKind {
        match self {
            Self::All => EditKind::EditAll,
            Self::Selection => EditKind::EditSelection,
            Self::Respeak => EditKind::Respeak,
            Self::Append => EditKind::Append,
        }
    }
}

/// 음성 수정이 글을 바꾸지 못한 까닭.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum VoiceFailure {
    /// 말을 받아쓰지 못했다.
    NotTranscribed,
    /// 글이 잠긴 때 바꿀 자리가 없었다(선택이 풀렸다).
    NoPlace,
    /// 말하는 사이 프로필이 LLM 을 껐다. 아무것도 보내지 않았다.
    LlmOff,
    /// 체인에 제공자가 없다.
    NoProvider,
    /// API 키가 없거나 거절됐다.
    NoKey,
    Timeout,
    /// 빈 답, 설명문, 잘린 답.
    BadAnswer,
    Unavailable,
}

impl VoiceFailure {
    pub(super) fn of_chain(reason: &FallbackReason) -> Self {
        match reason {
            FallbackReason::NoProviders => Self::NoProvider,
            FallbackReason::BudgetExhausted | FallbackReason::Failed(ErrorKind::Timeout) => {
                Self::Timeout
            }
            FallbackReason::Failed(ErrorKind::Auth) => Self::NoKey,
            FallbackReason::Failed(ErrorKind::InvalidOutput) => Self::BadAnswer,
            FallbackReason::Failed(ErrorKind::Unavailable | ErrorKind::Cancelled) => {
                Self::Unavailable
            }
        }
    }
}

/// 글에 한 조작. `edit` 는 사람이 직접 고친 것이다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EditOpKind {
    Edit,
    EditAll,
    EditSelection,
    Respeak,
    Append,
}

/// 끝난 작업의 종류([`PreviewOutcome::kind`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EditKind {
    EditAll,
    EditSelection,
    Respeak,
    Append,
    Reclean,
}

impl EditKind {
    /// 조작 목록에 남길 것. 다시 정리는 앞 조작을 버리므로 남기지 않는다.
    fn op(self) -> Option<EditOpKind> {
        match self {
            Self::EditAll => Some(EditOpKind::EditAll),
            Self::EditSelection => Some(EditOpKind::EditSelection),
            Self::Respeak => Some(EditOpKind::Respeak),
            Self::Append => Some(EditOpKind::Append),
            Self::Reclean => None,
        }
    }
}

/// 에디터가 바뀔 때마다 보내는 글의 사본. 받아쓴 내용이라 명령으로만 오고 로그에 쓰지 않는다.
#[derive(Clone, PartialEq, Eq, Deserialize, Type)]
pub struct PreviewSync {
    pub utterance_id: String,
    /// 패널마다 1부터 는다. 작거나 같은 번호는 버린다.
    pub revision: u32,
    pub text: String,
    /// 선택과 커서(UTF-16).
    pub from: u32,
    pub to: u32,
    pub head: u32,
    /// 지금 글이 나온 정리 결과의 번호([`PreviewView::result`]).
    pub result: u32,
    pub ops: Vec<EditOpKind>,
    /// 에디터가 잠긴 뒤의 글이다. 잠그라고 해도 한글 조합이 끝나야 잠기므로 화면이 알려 준다.
    pub locked: bool,
    /// 에디터가 마지막으로 본 [`PreviewOutcome::seq`]. 지금 것보다 작으면 그 결과가 들어가기 전의 글이라 버린다.
    pub seq: u32,
}

impl fmt::Debug for PreviewSync {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreviewSync")
            .field("utterance_id", &self.utterance_id)
            .field("revision", &self.revision)
            .field("ops", &self.ops)
            .finish_non_exhaustive()
    }
}

/// 끝난 작업이 글에 할 일. 에디터가 한 번 적용한다.
#[derive(Clone, PartialEq, Eq, Serialize, Type)]
pub struct PreviewOutcome {
    /// 패널마다 1부터 는다. 에디터는 이미 본 번호를 다시 적용하지 않는다.
    pub seq: u32,
    /// 자리를 잰 글의 [`PreviewSync::revision`]. 그 뒤에 글이 바뀌었으면 에디터는 적용하지 않는다.
    pub revision: u32,
    pub kind: EditKind,
    pub from: u32,
    pub to: u32,
    pub insert: String,
    /// 다시 정리면 새 결과의 번호, 아니면 지금 글의 번호.
    pub result: u32,
    /// 정리만 실패해 사전 치환까지 한 말이다.
    pub raw: bool,
}

impl fmt::Debug for PreviewOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreviewOutcome")
            .field("seq", &self.seq)
            .field("kind", &self.kind)
            .field("raw", &self.raw)
            .finish_non_exhaustive()
    }
}

/// 패널이 지금 하고 있는 일. 화면은 이것이 있는 동안 에디터를 잠그고 다른 조작을 보내지 않는다.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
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
    Voice {
        purpose: EditPurpose,
        stage: VoiceStage,
    },
}

/// 음성 수정의 단계. 패널이 열린 동안 알약을 띄우지 않으므로 알약이 보이던 것을 여기 싣는다.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VoiceStage {
    Recording {
        /// 녹음을 시작한 UTC 밀리초. 경과 시간은 화면이 센다.
        started_at_ms: f64,
        /// 「완료」 옆에 보일 단축키(`hotkeys.finish_recording`, 설정 표기). 없앴거나 겹쳐서 진 키면 `None`.
        finish_key: Option<String>,
        /// 수정 키만 쓴 녹음 단축키를 아직 누르고 있다. 다른 키가 이어 오면 녹음이 아니라 조합이다(`preview_chord`).
        held: bool,
    },
    Transcribing,
    Cleaning {
        /// 준비 운전을 기다린다(D-60).
        loading_model: bool,
    },
}

/// 패널에 한 번 보일 알림(D-61).
#[derive(Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreviewNote {
    /// 다시 정리하며 고친 것 `count` 개를 버렸다.
    DiscardedEdits { count: u32 },
    /// 다시 정리의 체인이 모두 실패했다. 앞 결과를 그대로 둔다.
    RecleanFailed,
    /// 음성 수정에서 받아쓴 것이 없다. 글은 그대로다.
    NothingHeard,
    /// 선택이 있어야 하는 목적인데 선택이 없다. 녹음하지 않았다.
    NeedsSelection,
    /// 글이 비어 지시로 고칠 것이 없다. 녹음하지 않았다.
    NothingToEdit,
    /// 프로필이 LLM 을 껐다(`llm.enabled: false`). 지시로 고칠 수 없고 아무것도 보내지 않았다.
    LlmOff,
    /// 음성 수정이 실패했다. 글은 그대로다.
    VoiceFailed {
        /// 실패마다 다르다. 화면이 이미 닫은 알림을 다시 띄우지 않게 한다.
        turn: u32,
        purpose: EditPurpose,
        reason: VoiceFailure,
        /// 알아들은 말. 받아쓰지 못했으면 비어 있다. 내용이라 로그에 쓰지 않는다.
        heard: String,
        /// 같은 말로 지금 실행할 수 있는 목적(`preview_voice_retry`). 들은 말이 없으면 비어 있다.
        purposes: Vec<EditPurpose>,
    },
    /// 패널이 열린 동안 알약에 보일 알림을 대신한다(녹음을 시작하지 못함, 패널 중이라 거절한 단축키).
    Notice { notice: Notice },
}

impl fmt::Debug for PreviewNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DiscardedEdits { count } => write!(f, "DiscardedEdits({count})"),
            Self::RecleanFailed => f.write_str("RecleanFailed"),
            Self::NothingHeard => f.write_str("NothingHeard"),
            Self::NeedsSelection => f.write_str("NeedsSelection"),
            Self::NothingToEdit => f.write_str("NothingToEdit"),
            Self::LlmOff => f.write_str("LlmOff"),
            Self::VoiceFailed {
                purpose,
                reason,
                purposes,
                ..
            } => f
                .debug_struct("VoiceFailed")
                .field("purpose", purpose)
                .field("reason", reason)
                .field("purposes", purposes)
                .finish_non_exhaustive(),
            Self::Notice { notice } => f.debug_tuple("Notice").field(notice).finish(),
        }
    }
}

/// 패널 안에서만 듣는 단축키(정규 표기). 없앴거나 다른 단축키에 진 것은 `None` 이다.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type)]
pub struct PreviewKeys {
    pub edit_all: Option<String>,
    pub edit_selection: Option<String>,
    pub respeak: Option<String>,
    /// 수정 키만 쓴 녹음 단축키들. 패널은 이것을 누른 채 온 키를 조합으로 본다.
    pub record: Vec<String>,
}

/// 다른 키가 눌릴 때 화면이 보기에 누르고 있던 녹음 단축키 하나(platform [`HeldHotkey`]).
#[derive(Clone, Debug, Deserialize, Type)]
pub struct HeldRecordKey {
    /// [`PreviewKeys::record`] 의 표기.
    pub keys: String,
    /// 그 수정 키의 누름이 화면에 오지 않았다. 앱이 단축키로 가로챘다는 뜻이다. 알 수 없으면 `false`.
    pub intercepted: bool,
}

impl From<HeldRecordKey> for HeldHotkey {
    fn from(held: HeldRecordKey) -> Self {
        Self {
            keys: held.keys,
            intercepted: held.intercepted,
        }
    }
}

/// 녹음 단축키의 누름이 조합이었다고 알린 답.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PreviewChord {
    /// 되돌릴 것이 없다.
    None,
    /// 그 누름이 시작한 녹음이나 그 처리를 버렸다.
    Discarded,
    /// 그 누름의 것이 아닌 작업이 돌고 있었다. 그 작업은 그대로다. 그사이 끝났어도 이렇게 답한다.
    Busy,
    /// 그 누름은 도는 녹음을 끝냈다. 끝난 것은 그대로다.
    Ended,
}

impl PreviewKeys {
    pub(super) fn of(assembly: &Assembly) -> Self {
        let mut keys = Self {
            record: assembly
                .config()
                .hotkeys()
                .into_iter()
                .filter(|hotkey| {
                    matches!(
                        hotkey.action,
                        HotkeyAction::Record
                            | HotkeyAction::Profile(_)
                            | HotkeyAction::EditSelection
                    )
                })
                .filter_map(|hotkey| modifiers_only(&hotkey.keys))
                .collect(),
            ..Self::default()
        };
        for hotkey in assembly.config().panel_hotkeys().active {
            let slot = match hotkey.action {
                PanelAction::EditAll => &mut keys.edit_all,
                PanelAction::EditSelection => &mut keys.edit_selection,
                PanelAction::Respeak => &mut keys.respeak,
            };
            *slot = canonical_keys(&hotkey.keys).ok();
        }
        keys
    }
}

/// `⌘1`~`⌘9` 의 번호 하나(D-61): 지금 설정의 켜진 프로필 앞 9개.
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

/// `⌘1`~`⌘9` 에 놓을 프로필: 지금 설정(`profiles.yaml` 순서)의 켜진 프로필 앞 9개. 정리가 꺼진 프로필도 든다.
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
        /// `⌘⇧Enter`: 프로필 `press_enter` 와 상관없이 이번만 붙여넣은 뒤 Enter.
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
    /// 지금 글이 나온 정리 결과(`result`)의 것이다. 다시 정리를 되돌리면 함께 돌아간다.
    pub header: PreviewHeader,
    pub summary: TraceSummary,
    /// 에디터를 새로 그릴 때의 글. 처음에는 정리 결과이고, 그 뒤에는 에디터가 마지막으로 보낸 글이다 — 화면을 다시 읽어도
    /// 고친 글이 남는다.
    pub text: String,
    /// `text` 가 나온 정리 결과의 번호와 그 뒤의 조작. 에디터가 이어서 센다.
    pub result: u32,
    pub ops: Vec<EditOpKind>,
    /// 마지막으로 받은 [`PreviewSync::revision`].
    pub revision: u32,
    pub outcome: Option<PreviewOutcome>,
    /// 이 패널 뒤에 기다리는 받아쓰기 수(패널이 뜨기 전에 녹음해 정리 중이거나 입력 차례를 기다리는 발화). 패널이 닫힐
    /// 때까지 입력하지 않으므로 보인다. 패널이 상태를 읽을 때 센다.
    pub waiting: u32,
    /// `⌘1`~`⌘9` 의 프로필(D-61).
    pub profiles: Vec<PreviewProfile>,
    pub busy: Option<PreviewBusy>,
    pub note: Option<PreviewNote>,
    /// 지금 글의 프로필이 LLM 을 껐다. 지시로 고치는 둘을 쓸 수 없다.
    pub llm_off: bool,
    pub keys: PreviewKeys,
    /// 패널이 열린 동안 끝난 다른 발화의 알림.
    pub behind: Vec<Notice>,
    /// 선택 텍스트 명령 방식(D-20)의 패널이면 그 원래 선택. 화면은 새 텍스트와 나란히 보이고 다시 정리를 막는다.
    pub command: Option<PreviewCommand>,
}

/// 명령 방식 패널의 원래 선택 텍스트. 내용이라 명령 응답으로만 보낸다.
#[derive(Clone, PartialEq, Eq, Serialize, Type)]
pub struct PreviewCommand {
    pub selected_text: String,
    /// 선택 영역을 바꿀 수 있다. 접근성이 편집할 수 없는 곳이라고 읽었으면 `false` — 입력은 결과를 클립보드에만
    /// 남긴다(D-66). 화면은 이것을 미리 보인다.
    pub replaceable: bool,
}

impl fmt::Debug for PreviewView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreviewView")
            .field("utterance_id", &self.utterance_id)
            .field("revision", &self.revision)
            .field("outcome", &self.outcome)
            .finish_non_exhaustive()
    }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PreviewError {
    #[error("미리보기가 열려 있지 않습니다")]
    NotOpen,
    #[error("패널이 다시 정리·음성 수정 중입니다")]
    Busy,
    #[error("그 번호의 프로필이 없습니다")]
    NoProfile,
    #[error("그 번호의 정리 결과가 없습니다")]
    NoResult,
    #[error("다시 실행할 말이 없습니다")]
    NoWords,
    /// 명령 방식의 패널이라 다시 정리를 받지 않는다.
    #[error("명령 방식의 미리보기는 그 조작을 받지 않습니다")]
    NotInCommand,
}

/// 받은 글을 어떻게 했나([`OpenPreview::sync`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Synced {
    /// 낡았거나 작업 중이라 버렸다.
    Dropped,
    /// `view_changed` 면 글 말고 보일 것(위쪽 줄·목적)도 바뀌었다.
    Taken { view_changed: bool },
}

impl OpenPreview {
    /// 에디터가 보낸 글을 사본으로 받는다. 작업이 글을 정한 뒤([`PanelTask::frozen`])에는 버린다.
    pub(super) fn sync(&mut self, sync: PreviewSync) -> Result<Synced, PreviewError> {
        if sync.utterance_id != self.id.to_string() {
            return Err(PreviewError::NotOpen);
        }
        let result = usize::try_from(sync.result).unwrap_or(usize::MAX);
        if result >= self.results.len() {
            return Err(PreviewError::NoResult);
        }
        if sync.revision <= self.draft.revision
            || self.unseen(&sync)
            || self.task.as_ref().is_some_and(|task| task.frozen)
        {
            return Ok(Synced::Dropped);
        }
        let mut view_changed = result != self.draft.result;
        if sync.text != *self.draft.text.expose() {
            view_changed |= self.note.take().is_some() | self.failed.take().is_some();
            self.before_press = None;
        }
        let selected = sync.from < sync.to;
        if selected != self.has_selection() {
            // 실패한 말로 할 수 있는 목적이 선택에 따라 다르다.
            view_changed |= self.failed.is_some();
            if selected {
                if let Some(before) = &mut self.before_press {
                    before
                        .note
                        .take_if(|note| *note == PreviewNote::NeedsSelection);
                }
                view_changed |= self
                    .note
                    .take_if(|note| *note == PreviewNote::NeedsSelection)
                    .is_some();
            }
        }
        self.draft = Draft {
            text: Sensitive::new(sync.text),
            selection: Utf16Range {
                from: sync.from,
                to: sync.to,
            },
            head: sync.head,
            result,
            ops: sync.ops,
            revision: sync.revision,
            locked: sync.locked,
        };
        if sync.locked {
            view_changed |= self.freeze();
        }
        Ok(Synced::Taken { view_changed })
    }

    /// 마지막 작업의 결과를 에디터가 아직 보지 못한 채 보낸 글이다.
    pub(super) fn unseen(&self, sync: &PreviewSync) -> bool {
        sync.seq < self.outcome.as_ref().map_or(0, |outcome| outcome.seq)
    }

    /// 작업이 쓸 글을 지금 사본으로 정한다. 녹음 단축키로 시작했으면 목적도 이 글의 선택으로 다시 정하고, 바뀌었으면 `true`.
    pub(super) fn freeze(&mut self) -> bool {
        let purpose_now = self.purpose_by_key();
        let Some(task) = self.task.as_mut().filter(|task| !task.frozen) else {
            return false;
        };
        task.frozen = true;
        match &mut task.kind {
            PanelTaskKind::Voice {
                purpose,
                by_key: true,
                ..
            } if *purpose != purpose_now => {
                *purpose = purpose_now;
                true
            }
            _ => false,
        }
    }

    /// 녹음 단축키의 목적: 선택이 있으면 다시 녹음, 없으면 커서에 추가.
    pub(super) fn purpose_by_key(&self) -> EditPurpose {
        if self.has_selection() {
            EditPurpose::Respeak
        } else {
            EditPurpose::Append
        }
    }

    fn has_selection(&self) -> bool {
        self.draft.selection.from < self.draft.selection.to
    }

    /// 지시로 고칠 때 쓰는 구성과 그 안의 프로필 자리: 지금 글이 나온 정리 결과의 프로필이다(D-92). 음성 수정은 새
    /// 요청이라 다시 정리처럼 지금 구성(`now`)의 값을 쓰고, 그 프로필이 지워졌으면 결과를 만든 구성의 것을 쓴다.
    pub(super) fn edit_profile(&self, now: &Arc<Assembly>) -> (Arc<Assembly>, Option<usize>) {
        let result = &self.results[self.draft.result];
        let Some(id) = result.profile_id.as_deref() else {
            return (Arc::clone(now), None);
        };
        [now, &result.assembly]
            .into_iter()
            .find_map(|assembly| {
                let profiles = &assembly.config().profiles.profiles;
                let index = profiles.iter().position(|p| p.id == id)?;
                Some((Arc::clone(assembly), Some(index)))
            })
            .unwrap_or_else(|| (Arc::clone(now), None))
    }

    /// 지금 글의 프로필이 LLM 을 껐다.
    pub(super) fn llm_off(&self, now: &Arc<Assembly>) -> bool {
        let (assembly, index) = self.edit_profile(now);
        !super::command::llm_allowed(index.map(|i| &assembly.config().profiles.profiles[i]))
    }

    /// `purpose` 로 지금 고칠 수 없으면 패널에 보일 까닭.
    pub(super) fn refusal(&self, purpose: EditPurpose, now: &Arc<Assembly>) -> Option<PreviewNote> {
        if purpose.core().is_instruction() && self.llm_off(now) {
            return Some(PreviewNote::LlmOff);
        }
        match purpose {
            EditPurpose::Selection | EditPurpose::Respeak if !self.has_selection() => {
                Some(PreviewNote::NeedsSelection)
            }
            EditPurpose::All if self.draft.text.expose().trim().is_empty() => {
                Some(PreviewNote::NothingToEdit)
            }
            _ => None,
        }
    }

    /// 보일 알림. 실패한 음성 수정은 다른 알림이 없을 때 보인다.
    fn shown_note(&self, now: &Arc<Assembly>) -> Option<PreviewNote> {
        let failed = || {
            let failed = self.failed.as_ref()?;
            let heard = failed.heard.expose().clone();
            let purposes = if heard.is_empty() {
                Vec::new()
            } else {
                let mut purposes = vec![EditPurpose::All, EditPurpose::Selection];
                purposes.push(self.purpose_by_key());
                purposes.retain(|purpose| self.refusal(*purpose, now).is_none());
                purposes
            };
            Some(PreviewNote::VoiceFailed {
                turn: u32::try_from(failed.turn).unwrap_or(u32::MAX),
                purpose: failed.purpose,
                reason: failed.reason,
                heard,
                purposes,
            })
        };
        self.note.clone().or_else(failed)
    }

    /// 작업을 시작한다. 에디터가 이미 잠긴 글을 보냈으면(다시 정리는 잠근 뒤에 부른다) 그 글로 정한다.
    pub(super) fn begin(&mut self, kind: PanelTaskKind, cancel: CancelToken) -> u64 {
        self.generation += 1;
        self.note = None;
        self.failed = None;
        self.task = Some(PanelTask {
            kind,
            cancel,
            generation: self.generation,
            press: None,
            frozen: false,
        });
        if self.draft.locked {
            self.freeze();
        }
        self.generation
    }

    /// 작업 `generation` 이 아직 돈다.
    pub(super) fn runs(&self, generation: u64) -> bool {
        self.task
            .as_ref()
            .is_some_and(|t| t.generation == generation)
    }

    /// 작업을 끝낸다. 다음 작업은 에디터가 새로 보내는 잠긴 글을 기다린다.
    pub(super) fn end_task(&mut self) -> Option<PanelTask> {
        self.draft.locked = false;
        let task = self.task.take()?;
        // 누름이 시작하지 않은 작업이 끝나며 남기는 알림은 그 누름을 되돌려도 남는다.
        self.before_press
            .take_if(|before| task.press != Some(before.press));
        Some(task)
    }

    pub(super) fn remember_before_press(&mut self, press: std::time::Instant) {
        self.before_press = Some(BeforePress {
            press,
            note: self.note.clone(),
            failed: self.failed.clone(),
            seq: self.outcome.as_ref().map_or(0, |o| o.seq),
        });
    }

    /// 알림을 녹음 단축키를 누르기 전으로 되돌린다. 다른 작업이 돌고 있으면 그 작업의 것을 둔다.
    pub(super) fn forget_press(&mut self) {
        if self.task.is_some() {
            return;
        }
        let seq = self.outcome.as_ref().map_or(0, |o| o.seq);
        if let Some(before) = self.before_press.take_if(|before| before.seq == seq) {
            self.note = before.note;
            self.failed = before.failed;
        }
    }

    /// 지금 음성 수정을 실패로 끝낸다. 글은 그대로다.
    pub(super) fn fail_voice(&mut self, reason: VoiceFailure, heard: Sensitive<String>) {
        let Some(task) = self.end_task() else { return };
        if let PanelTaskKind::Voice { purpose, .. } = task.kind {
            self.failed = Some(FailedVoice {
                turn: task.generation,
                purpose,
                heard,
                reason,
            });
        }
    }

    /// 끝난 작업의 결과를 사본에 적용하고 에디터에 내놓는다. 사본에도 적용하는 것은 에디터가 적용하기 전에 앱이 끝나거나
    /// 전역 취소가 와도 결과를 잃지 않으려는 것이다. 자리가 글과 맞지 않으면 `false`.
    pub(super) fn publish(
        &mut self,
        kind: EditKind,
        range: Utf16Range,
        insert: String,
        result: usize,
        raw: bool,
    ) -> bool {
        let outcome = PreviewOutcome {
            seq: self.outcome.as_ref().map_or(0, |o| o.seq) + 1,
            revision: self.draft.revision,
            kind,
            from: range.from,
            to: range.to,
            insert,
            result: u32::try_from(result).unwrap_or(u32::MAX),
            raw,
        };
        if !self.draft.apply(&outcome) {
            return false;
        }
        self.outcome = Some(outcome);
        true
    }

    /// 다시 정리한 결과를 쌓고 글 전체를 그것으로 바꾼다(D-61). 앞의 편집은 버리고, 고친 것이 있었으면 알림을 남긴다.
    pub(super) fn reclean(
        &mut self,
        cleaned: CleanedInput,
        text: &str,
        assembly: &Arc<Assembly>,
        profile: &talkloft_config::Profile,
        skipped: Option<String>,
    ) {
        let discarded = self.edited().edit_count();
        let text = newlines(text);
        let all = Utf16Range {
            from: 0,
            to: utf16_len(self.draft.text.expose()),
        };
        let first = &self.results[0];
        let (llm_provider, llm_note) = llm_header(cleaned.llm.as_ref(), skipped);
        let prompt = cleaned.llm.as_ref().map(|l| &l.prompt);
        let result = PanelResult {
            assembly: Arc::clone(assembly),
            text: Sensitive::new(text.clone()),
            header: PreviewHeader {
                profile: Some(super::pill_profile(
                    profile,
                    talkloft_core::ProfileSource::Hotkey,
                )),
                app_id: first.header.app_id.clone(),
                llm_provider,
                llm_note,
            },
            summary: TraceSummary {
                prompt_version: prompt.map(|p| p.version_id().to_string()),
                base_prompt_version: prompt.map(|p| p.base_version().to_owned()),
                ..first.summary.clone()
            },
            profile_id: Some(profile.id.clone()),
            cleaned: Some(cleaned),
        };
        self.results.push(result);
        self.publish(EditKind::Reclean, all, text, self.results.len() - 1, false);
        self.note = (discarded > 0).then_some(PreviewNote::DiscardedEdits { count: discarded });
    }

    /// 지금 글. 입력·취소·종료가 이것을 넣거나 기록한다.
    pub(super) fn edited(&self) -> EditedText {
        EditedText {
            text: self.draft.text.clone(),
            ops: self.draft.ops.clone(),
            changed: self.draft.text != self.results[self.draft.result].text,
        }
    }

    /// 지금 글이 나온 정리 결과의 LLM 기록. 처음 결과면 `None`.
    pub(super) fn take_cleaned(&mut self) -> Option<CleanedInput> {
        self.results[self.draft.result].cleaned.take()
    }

    /// `now` 는 지금 구성이다.
    pub(super) fn view(
        &self,
        waiting: u32,
        profiles: Vec<PreviewProfile>,
        now: &Arc<Assembly>,
    ) -> PreviewView {
        let result = &self.results[self.draft.result];
        PreviewView {
            utterance_id: self.id.to_string(),
            header: result.header.clone(),
            summary: result.summary.clone(),
            text: self.draft.text.expose().clone(),
            result: u32::try_from(self.draft.result).unwrap_or(u32::MAX),
            ops: self.draft.ops.clone(),
            revision: self.draft.revision,
            outcome: self.outcome.clone(),
            waiting,
            profiles,
            busy: self.task.as_ref().map(PanelTask::view),
            note: self.shown_note(now),
            llm_off: self.llm_off(now),
            keys: PreviewKeys::of(now),
            behind: self.behind.clone(),
            command: self.command.as_ref().map(|t| PreviewCommand {
                selected_text: t.expose().clone(),
                replaceable: self.replaceable,
            }),
        }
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
