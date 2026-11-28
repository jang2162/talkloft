//! Android 미리보기 띠(D-75 사용자 결정 3, 「입력」): 정리된 글을 문장 조각으로 보이고, 조각을 누르면 정리본과 원문
//! (사전 치환까지)을 오간다. 단추는 「넣기」·「버리기」 둘이다. 데스크톱 미리보기 패널(floating-ui.md)의 조각 나누기·
//! 원문 맞추기·수정 로그는 core [`talkloft_core::preview`] 를 그대로 쓴다 — 글자 고치기·지우기·다시 정리·다시 말하기는
//! 띠에 없다.
//!
//! 띠를 열지는 Rust 가 정한다(`output.mode` 와 `preview_on_change` 판정, [`talkloft_core::preview::output_mode`]).
//! 기록은 처리가 끝난 때 이미 `insert_unconfirmed` 로 남았고, 띠를 닫으면 [`report`] 가 상태와 미리보기 열을 고친다.

use std::sync::{Arc, Mutex, PoisonError};

use talkloft_core::UtteranceId;
use talkloft_core::preview::PreviewDraft as Draft;
use talkloft_host::Host;
use talkloft_store::{CorrectionSource, NewCorrection, UtteranceStatus};

use crate::error::TalkloftError;
use crate::sensitive::SensitiveText;

/// 띠에 보이는 조각 하나. 글은 `SensitiveText` 로만 건넌다.
#[derive(Debug, uniffi::Record)]
pub struct PreviewSegment {
    /// 지금 보이는 글(정리본, 또는 되돌렸으면 원문).
    pub text: Arc<SensitiveText>,
    /// 이 조각에 맞춘 LLM 입력(사전 치환 후 원문) 부분. LLM 이 새로 쓴 조각이면 빌 수 있다.
    pub original: Arc<SensitiveText>,
    /// 원문으로 되돌린 상태다.
    pub reverted: bool,
    /// 되돌릴 수 있다: 원문이 있고 정리본과 다르다. 아니면 눌러도 바뀌지 않는다(지우기는 띠에 없다).
    pub revertible: bool,
    /// LLM 이 크게 바꾼 조각(말투·종결 어미·단어 차이, core `SegmentMarks`).
    pub marked: bool,
}

/// 띠를 닫은 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PreviewResult {
    /// 「넣기」로 `commitText` 가 됐다 → `inserted`.
    Inserted,
    /// 넣지 못했다: 「넣기」의 `commitText` 가 거짓이었거나, 띠가 열린 채 키보드가 내려갔거나 칸·연결이 바뀌었다
    /// (D-75 작업 B 와 같은 규칙, 자동으로 넣지 않는다) → `insert_failed`(D-78). 「입력하지 못한 받아쓰기 · 넣기」로
    /// 나중에 넣으면 `report_insert(Inserted)` 다.
    Failed,
    /// 「버리기」 → `cancelled`. 데스크톱 미리보기의 `Esc` 처럼 결과(`final_text`)는 기록에 남는다(D-52).
    Discarded,
}

/// 띠에서 다루는 결과 하나(core `PreviewDraft`). 조작은 조각 오가기뿐이다.
#[derive(uniffi::Object)]
pub struct PreviewDraft {
    inner: Mutex<Draft>,
    /// 처음 정리본. 되돌린 조각을 다시 정리본으로 돌릴 때 쓴다.
    initial: Vec<talkloft_core::Sensitive<String>>,
}

impl std::fmt::Debug for PreviewDraft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewDraft")
            .field("segments", &self.initial.len())
            .finish_non_exhaustive()
    }
}

#[uniffi::export]
impl PreviewDraft {
    /// `output`(정리된 글)을 조각으로 나누고 `input`(LLM 입력, 사전 치환 후 원문)에 맞춘다. 받아쓰기 결과의 띠는
    /// 세션이 만들어 준다(`DictationOutcome.preview`). 이 생성자는 세션 밖(시험의 계약 표 등)에서 쓴다.
    #[uniffi::constructor]
    pub fn new(output: Arc<SensitiveText>, input: Arc<SensitiveText>) -> Arc<Self> {
        Arc::new(Self::build(output.expose_ref(), input.expose_ref()))
    }

    pub fn segments(&self) -> Vec<PreviewSegment> {
        self.lock()
            .segments()
            .into_iter()
            .zip(&self.initial)
            .map(|(view, initial)| {
                let original = view.original.expose();
                PreviewSegment {
                    reverted: view.op.is_some(),
                    revertible: is_revertible(original, initial.expose()),
                    marked: view.marks.any(),
                    text: SensitiveText::wrap(view.text),
                    original: SensitiveText::wrap(view.original),
                }
            })
            .collect()
    }

    /// 조각 `index` 를 정리본 ↔ 원문으로 바꾼다. 바뀌었으면 `true` — 없는 조각이거나 되돌릴 수 없는 조각이면 `false`.
    pub fn toggle(&self, index: u32) -> bool {
        let Ok(index) = usize::try_from(index) else {
            return false;
        };
        let mut draft = self.lock();
        let Some(view) = draft.segments().into_iter().nth(index) else {
            return false;
        };
        let initial = &self.initial[index];
        if !is_revertible(view.original.expose(), initial.expose()) {
            return false;
        }
        if view.op.is_some() {
            // 고치지 않은 글로 「고치면」 조작 표시가 지워진다(core `PreviewDraft::set`).
            draft.edit(index, initial.expose())
        } else {
            draft.revert(index)
        }
    }

    /// 넣을 글: 조각을 처음 사이 공백으로 잇는다.
    pub fn text(&self) -> Arc<SensitiveText> {
        SensitiveText::wrap(self.lock().text())
    }

    /// 되돌린 조각 수(`utterance.preview_edit_count`).
    pub fn edit_count(&self) -> u32 {
        self.lock().edit_count()
    }
}

impl PreviewDraft {
    pub(crate) fn build(output: &str, input: &str) -> Self {
        let draft = Draft::new(output, input);
        let initial = draft.segments().into_iter().map(|s| s.text).collect();
        Self {
            inner: Mutex::new(draft),
            initial,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Draft> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// 원문이 있고 정리본과 다르면 오갈 수 있다. 원문이 빈 조각을 되돌리면 core 는 지우기로 다루는데, 띠에는 지우기가 없다.
fn is_revertible(original: &str, initial: &str) -> bool {
    !original.is_empty() && original != initial
}

/// [`crate::TalkloftCore::report_preview`] 의 몸통. 처리 끝의 `insert_unconfirmed` 만 바꾼다. 바꿨고 조각을 되돌렸으면
/// 데스크톱 미리보기와 같은 수정 로그(`source = preview_edit`, 조각별 조작)를 남긴다 — 버린 때도 남긴다(데스크톱과 같다).
pub(crate) fn report(
    host: &Host,
    id: &UtteranceId,
    draft: &PreviewDraft,
    result: PreviewResult,
    preview_ms: u64,
) -> Result<bool, TalkloftError> {
    let to = match result {
        PreviewResult::Inserted => UtteranceStatus::Inserted,
        PreviewResult::Failed => UtteranceStatus::InsertFailed,
        PreviewResult::Discarded => UtteranceStatus::Cancelled,
    };
    let (text, ops, edits, changed_text) = {
        let draft = draft.lock();
        (
            draft.text(),
            draft.ops_json(),
            draft.edit_count(),
            draft.changed(),
        )
    };
    let store = host.store().lock().unwrap_or_else(PoisonError::into_inner);
    let storage = |error: talkloft_store::Error| {
        tracing::warn!(utterance = %id, %error, "preview result not recorded");
        TalkloftError::Storage {
            code: "history_db".to_owned(),
        }
    };
    let changed = store
        .update_utterance_preview(
            id,
            UtteranceStatus::InsertUnconfirmed,
            to,
            i64::try_from(preview_ms).unwrap_or(i64::MAX),
            i64::from(edits),
        )
        .map_err(storage)?;
    // 바꾼 행이 없으면(기록하지 않은 발화 — 시크릿 칸, 이미 알린 발화) 수정 로그도 남기지 않는다(D-75 「개인정보」).
    let corrected = changed && changed_text && !text.expose().trim().is_empty();
    if corrected {
        store
            .add_correction(&NewCorrection {
                utterance_id: *id,
                device_id: host.device_id(),
                corrected_text: talkloft_store::SensitiveText::new(text.expose()),
                source: CorrectionSource::PreviewEdit,
                edit_ops_json: Some(talkloft_store::SensitiveText::new(ops)),
                use_as_example: false,
            })
            .map_err(storage)?;
    }
    tracing::info!(utterance = %id, result = ?result, changed, edits, corrected, "preview reported");
    Ok(changed)
}
