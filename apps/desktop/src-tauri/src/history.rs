//! 기록 화면과 `fix_last`·`paste_last` 가 쓰는 저장소 읽기·쓰기(storage.md 「수정을 어떻게 수집하나」).
//!
//! 받아쓴 텍스트를 화면으로 넘기는 것은 기능이다. 이 모듈의 값은 로그에 넣지 않는다 — 텍스트 필드가 든
//! 타입은 `Debug` 를 길이만 보이게 직접 쓴다.

use std::fmt;
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use specta::Type;
use talkloft_store::{
    CorrectionSource, DeviceId, HistoryQuery, HistoryShow, KeyFilter, NewCorrection, SensitiveText,
    Store, UnixMillis, Utterance, UtteranceId,
};

use crate::events::EditSource;

/// `paste_last`·`fix_last` 가 고를 후보를 찾을 때 볼 최근 발화 수. 그보다 앞의 발화는 「마지막 발화」로 보지 않는다.
const LAST_LOOKBACK: u32 = 50;

#[derive(Debug, thiserror::Error)]
pub enum HistoryError {
    #[error("기록 DB 오류: {0}")]
    Store(#[from] talkloft_store::Error),
    #[error("받아쓰기 ID가 올바르지 않습니다")]
    BadId,
    #[error("그 받아쓰기가 기록에 없습니다")]
    NotFound,
    #[error("수정한 텍스트가 비었습니다")]
    EmptyText,
}

/// 기록 화면 목록의 한 줄.
#[derive(Clone, Serialize, Type)]
pub struct HistoryItem {
    pub id: String,
    /// UTC 밀리초.
    pub created_at_ms: f64,
    pub app_id: Option<String>,
    pub profile_id: Option<String>,
    pub status: String,
    /// 보일 결과: 가장 최근 수정, 없으면 입력한 텍스트(`final_text`), 없으면 치환 후 텍스트.
    pub text: Option<String>,
    /// 수정 로그가 있다.
    pub corrected: bool,
}

/// 편집 창이 보일 한 건.
#[derive(Clone, Serialize, Type)]
pub struct HistoryDetail {
    pub item: HistoryItem,
    pub raw_text: Option<String>,
    pub replaced_text: Option<String>,
    pub final_text: Option<String>,
    pub corrected_text: Option<String>,
    pub stt_model: Option<String>,
    pub audio_ms: Option<f64>,
    pub latency_ms: Option<f64>,
}

impl fmt::Debug for HistoryItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HistoryItem")
            .field("id", &self.id)
            .field("status", &self.status)
            .field("text_len", &self.text.as_ref().map(|t| t.chars().count()))
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for HistoryDetail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HistoryDetail")
            .field("item", &self.item)
            .finish_non_exhaustive()
    }
}

/// 마지막 결과: 입력했거나 클립보드에 남긴 발화(`final_text` 가 있는 것) 중 가장 최근 것과 그 결과 텍스트
/// (가장 최근 수정, 없으면 `final_text`). 취소·실패한 발화는 건너뛴다 — 미리보기에서 `Esc` 로 취소한 발화는
/// `final_text` 에 패널의 결과가 있어 고른다(D-52).
pub fn last_result(store: &Store) -> Result<Option<(UtteranceId, SensitiveText)>, HistoryError> {
    for utterance in store.recent_utterances(LAST_LOOKBACK)? {
        let Some(final_text) = utterance.fields.final_text.clone() else {
            continue;
        };
        let text = match store.latest_correction(&utterance.id)? {
            Some(correction) => correction.corrected_text,
            None => final_text,
        };
        return Ok(Some((utterance.id, text)));
    }
    Ok(None)
}

pub fn recent(store: &Store, limit: u32) -> Result<Vec<HistoryItem>, HistoryError> {
    store
        .recent_utterances(limit)?
        .iter()
        .map(|u| item(store, u).map(|(item, _)| item))
        .collect()
}

/// 한 번에 읽을 최대 줄 수(`recent_history` 와 같다).
pub const MAX_LIMIT: u32 = 500;

/// 기록 화면 머리의 검색·필터 칩·드롭다운(storage.md 「수정을 어떻게 수집하나」). 검색어는 받아쓴 내용과 같이 다룬다 —
/// 받자마자 [`SensitiveText`] 로 옮기고, `Debug` 는 길이만 보인다.
#[derive(Clone, Deserialize, Type)]
pub struct HistoryFilter {
    /// 빈 글이면 찾지 않는다.
    pub search: String,
    pub show: HistoryShowChoice,
    pub app: KeyChoice,
    pub profile: KeyChoice,
}

#[derive(Clone, Copy, Debug, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum HistoryShowChoice {
    All,
    Attention,
    Corrected,
}

/// 드롭다운 하나: 모두, 빈 칸, 그 값.
#[derive(Clone, Debug, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeyChoice {
    Any,
    Missing,
    Is { value: String },
}

impl fmt::Debug for HistoryFilter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HistoryFilter")
            .field("search_len", &self.search.chars().count())
            .field("show", &self.show)
            .field("app", &self.app)
            .field("profile", &self.profile)
            .finish()
    }
}

/// 드롭다운 목록. `None` 은 그 열이 빈 발화가 있다는 뜻이다.
#[derive(Clone, Debug, Serialize, Type)]
pub struct HistoryKeysView {
    pub apps: Vec<Option<String>>,
    pub profiles: Vec<Option<String>>,
}

/// 화면 필터 → 저장소 질의. 줄 수는 [`MAX_LIMIT`] 까지.
pub fn query_of(filter: HistoryFilter, limit: u32) -> HistoryQuery {
    let key = |choice: KeyChoice| match choice {
        KeyChoice::Any => KeyFilter::Any,
        KeyChoice::Missing => KeyFilter::Missing,
        KeyChoice::Is { value } => KeyFilter::Is(value),
    };
    HistoryQuery {
        search: (!filter.search.is_empty()).then(|| SensitiveText::new(filter.search)),
        show: match filter.show {
            HistoryShowChoice::All => HistoryShow::All,
            HistoryShowChoice::Attention => HistoryShow::Attention,
            HistoryShowChoice::Corrected => HistoryShow::Corrected,
        },
        app: key(filter.app),
        profile: key(filter.profile),
        limit: limit.min(MAX_LIMIT),
    }
}

/// 검색·거르기한 목록(새것부터).
pub fn search(
    store: &Store,
    filter: HistoryFilter,
    limit: u32,
    now: UnixMillis,
) -> Result<Vec<HistoryItem>, HistoryError> {
    store
        .history_utterances(&query_of(filter, limit), now)?
        .iter()
        .map(|u| item(store, u).map(|(item, _)| item))
        .collect()
}

pub fn keys(store: &Store) -> Result<HistoryKeysView, HistoryError> {
    let keys = store.history_keys()?;
    Ok(HistoryKeysView {
        apps: keys.apps,
        profiles: keys.profiles,
    })
}

pub fn detail(store: &Store, id: &str) -> Result<Option<HistoryDetail>, HistoryError> {
    let id: UtteranceId = id.parse().map_err(|_| HistoryError::BadId)?;
    let Some(utterance) = store.get_utterance(&id)? else {
        return Ok(None);
    };
    let (item, corrected_text) = item(store, &utterance)?;
    let f = &utterance.fields;
    Ok(Some(HistoryDetail {
        item,
        raw_text: text(&f.raw_text),
        replaced_text: text(&f.replaced_text),
        final_text: text(&f.final_text),
        corrected_text,
        stt_model: f.stt_model.clone(),
        audio_ms: f.audio_ms.map(|v| v as f64),
        latency_ms: f.latency_ms.map(|v| v as f64),
    }))
}

/// 고친 결과를 수정 로그에 더한다(추가 전용, 가장 최근 행이 유효). 돌려주는 것은 새 수정 행 ID.
/// 지금 보이는 결과(목록의 `text`)와 같으면 더하지 않고 `None` 이다 — 고치지 않고 저장한 것이 수정 로그에
/// 「고침」으로 쌓이지 않게. 미리보기 조작(`edit_ops_json`)은 5단계라 비운다.
pub fn save_correction(
    store: &Store,
    device_id: DeviceId,
    id: &str,
    text: &str,
    source: EditSource,
) -> Result<Option<String>, HistoryError> {
    let utterance_id: UtteranceId = id.parse().map_err(|_| HistoryError::BadId)?;
    if text.trim().is_empty() {
        return Err(HistoryError::EmptyText);
    }
    let Some(utterance) = store.get_utterance(&utterance_id)? else {
        return Err(HistoryError::NotFound);
    };
    let (shown, _) = item(store, &utterance)?;
    if shown.text.as_deref() == Some(text) {
        tracing::info!(utterance = %utterance_id, "correction unchanged; not saved");
        return Ok(None);
    }
    let correction = store.add_correction(&NewCorrection {
        utterance_id,
        device_id,
        corrected_text: SensitiveText::new(text),
        source: match source {
            EditSource::HistoryEdit => CorrectionSource::HistoryEdit,
            EditSource::FixLast => CorrectionSource::FixLast,
        },
        edit_ops_json: None,
        use_as_example: false,
    })?;
    tracing::info!(utterance = %utterance_id, correction = %correction.id, source = correction.source.as_str(), chars = text.chars().count(), "correction saved");
    Ok(Some(correction.id.to_string()))
}

/// 미리보기에서 고친 결과(storage.md `correction`, `source = preview_edit`). `edit_ops_json` 은 일어난 순서의
/// 조작 목록이다. Android 의 미리보기는 조각별 조작(`talkloft_core::preview::PreviewDraft::ops_json`)을 적는다. 발화 행이 먼저 있어야 한다(외래 키).
pub fn save_preview_correction(
    store: &Store,
    device_id: DeviceId,
    utterance_id: UtteranceId,
    text: &talkloft_core::Sensitive<String>,
    ops_json: &str,
) -> Result<(), HistoryError> {
    if text.expose().trim().is_empty() {
        return Err(HistoryError::EmptyText);
    }
    let correction = store.add_correction(&NewCorrection {
        utterance_id,
        device_id,
        corrected_text: SensitiveText::new(text.expose()),
        source: CorrectionSource::PreviewEdit,
        edit_ops_json: Some(SensitiveText::new(ops_json)),
        use_as_example: false,
    })?;
    tracing::info!(utterance = %utterance_id, correction = %correction.id, source = correction.source.as_str(), chars = text.expose().chars().count(), "correction saved");
    Ok(())
}

/// 목록이 보이는 결과: 가장 최근 수정, 없으면 `final_text`, 없으면 `replaced_text`. 목록(`item`)과 복사(`shown_text`)가
/// 같은 순서를 쓴다 — store `history` 의 검색 대상(`SHOWN_TEXT`)도 이 순서다.
fn shown(corrected: Option<SensitiveText>, u: &Utterance) -> Option<SensitiveText> {
    corrected
        .or_else(|| u.fields.final_text.clone())
        .or_else(|| u.fields.replaced_text.clone())
}

/// 기록 화면 「복사」가 올릴 결과(`copy_history_result`). 톰스톤이거나 없는 발화, 보일 결과가 없는 발화는
/// [`HistoryError::NotFound`] 다(화면은 결과가 없는 줄에 복사 단추를 두지 않는다).
pub fn shown_text(store: &Store, id: &str) -> Result<SensitiveText, HistoryError> {
    let id: UtteranceId = id.parse().map_err(|_| HistoryError::BadId)?;
    let utterance = store.get_utterance(&id)?.ok_or(HistoryError::NotFound)?;
    let corrected = store.latest_correction(&id)?.map(|c| c.corrected_text);
    shown(corrected, &utterance).ok_or(HistoryError::NotFound)
}

fn item(store: &Store, u: &Utterance) -> Result<(HistoryItem, Option<String>), HistoryError> {
    let correction = store.latest_correction(&u.id)?.map(|c| c.corrected_text);
    let corrected_text = text(&correction);
    let shown = text(&shown(correction, u));
    let f = &u.fields;
    Ok((
        HistoryItem {
            id: u.id.to_string(),
            created_at_ms: u.created_at.0 as f64,
            app_id: f.app_id.clone(),
            profile_id: f.profile_id.clone(),
            status: f.status.as_str().to_owned(),
            text: shown,
            corrected: corrected_text.is_some(),
        },
        corrected_text,
    ))
}

fn text(value: &Option<SensitiveText>) -> Option<String> {
    value.as_ref().map(|t| t.expose().to_owned())
}

/// `Store` 는 `Sync` 가 아니라 `Mutex` 로 감싸 둔다(core `TraceRecorder` 와 같은 잠금).
pub fn with_store<T>(store: &Mutex<Store>, f: impl FnOnce(&Store) -> T) -> T {
    f(&store.lock().unwrap_or_else(PoisonError::into_inner))
}

#[cfg(test)]
mod tests;
