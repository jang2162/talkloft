//! 녹음 하나의 선택 텍스트(selection-context.md 「맥락 방식」, D-20). 녹음 단축키를 누른 순간 접근성 API 로 읽고, 못
//! 읽으면 녹음과 함께 복사 키로 읽는다. 녹음 중 `Backspace` 로 뺄 수 있다. 처리는 [`SelectionSlot::settled`] 로 복사 키
//! 결과를 기다린 뒤 [`SelectionSlot::context`] 를 쓴다.
//!
//! 선택 텍스트는 `Sensitive` 로만 들고 로그에는 글자 수만 남긴다(규칙 3).

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use talkloft_config::profiles::ProfileContext;
use talkloft_config::{Platform, Profile};
use talkloft_core::ContextTerms;
use talkloft_core::selection::{self, SelectionContext};
use talkloft_platform::FocusedApp;
use talkloft_runtime::Assembly;

use crate::events::CommandReason;

/// 처리가 복사 키 결과를 기다리는 최대 시간. 복사 키 대체는 보통 50~150ms 이고 platform 이 300ms 까지 본다 — 녹음이
/// 그보다 짧게 끝났을 때만 기다린다.
pub(super) const SELECTION_WAIT: Duration = Duration::from_secs(1);

/// 이 녹음에서 선택 텍스트를 읽을지와 그 한도.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ReadPolicy {
    pub max_chars: usize,
    pub fallback_copy: bool,
}

/// 프로필(없으면 기본값)의 `context` 와 제외 앱 목록으로 읽을지 정한다. `context.selected_text: false` 거나 제외 앱이면
/// `None` — 읽지 않는다. 비밀번호 칸·Secure Input 은 platform 이 읽을 때 본다.
pub(super) fn read_policy(
    assembly: &Assembly,
    profile: Option<&Profile>,
    focus: &FocusedApp,
    platform: Platform,
) -> Option<ReadPolicy> {
    let defaults = ProfileContext::default();
    let context = profile.map_or(&defaults, |p| &p.context);
    if !context.selected_text {
        return None;
    }
    let global = &assembly.config().config.context.exclude_apps;
    if selection::excluded(
        focus.app_id.as_deref(),
        platform,
        global,
        &context.exclude_apps,
    ) {
        return None;
    }
    Some(ReadPolicy {
        max_chars: usize::try_from(context.max_chars).unwrap_or(usize::MAX),
        fallback_copy: context.selection_fallback_copy,
    })
}

/// 녹음 하나의 선택 텍스트 자리. 녹음 시작·복사 키 작업·`Backspace`·처리가 함께 본다.
#[derive(Default)]
pub(super) struct SelectionSlot {
    inner: Mutex<Inner>,
    ready: tokio::sync::Notify,
    /// 이 녹음의 STT 설정과 같은 목록(`SttSettings::context_terms`). 맥락이 들어오면 채우고 빼면 비운다.
    terms: ContextTerms,
}

#[derive(Default)]
struct Inner {
    /// 복사 키 대체가 돌고 있다.
    pending: bool,
    context: Option<SelectionContext>,
    /// 처음으로 기기 밖 제공자에게 보낸다 — 그 제공자(알약이 한 번 알린다).
    shared_with: Option<String>,
    /// `Backspace` 로 뺐다. 늦게 온 복사 결과도 버린다.
    dropped: bool,
    /// 명령 방식(D-20): 복사 키로 읽은 것으로는 명령을 시작하지 않는다 — 그 까닭. 처리가 알린다.
    refused: Option<CommandReason>,
}

impl SelectionSlot {
    pub fn new(terms: ContextTerms) -> Self {
        Self {
            terms,
            ..Self::default()
        }
    }

    /// 복사 키 대체를 시작했다.
    pub fn start_pending(&self) {
        self.lock().pending = true;
    }

    /// 읽은 결과를 넣는다. 빼지 않았고 맥락이 있으면 STT 용어도 채우고 `true`. 기다리던 처리를 깨운다.
    pub fn set(&self, context: Option<SelectionContext>, shared_with: Option<String>) -> bool {
        let applied = {
            let mut inner = self.lock();
            inner.pending = false;
            match context {
                Some(context) if !inner.dropped => {
                    self.terms
                        .set(selection::context_terms(context.text.expose()));
                    inner.context = Some(context);
                    inner.shared_with = shared_with;
                    true
                }
                _ => false,
            }
        };
        self.ready.notify_waiters();
        applied
    }

    /// 명령 방식: 복사 키로 읽은 것으로는 시작하지 않는다(선택 없음·길이 초과). 기다리던 처리를 깨운다.
    pub fn refuse(&self, reason: CommandReason) {
        {
            let mut inner = self.lock();
            inner.pending = false;
            inner.context = None;
            inner.refused = Some(reason);
        }
        self.ready.notify_waiters();
    }

    /// [`SelectionSlot::refuse`] 로 남긴 까닭.
    pub fn refusal(&self) -> Option<CommandReason> {
        self.lock().refused.clone()
    }

    /// `Backspace`: 이번 발화에서 선택 텍스트를 뺀다(STT 용어도). 뺄 것이 있었거나 복사 키를 기다리던 중이면 `true`.
    pub fn drop_selection(&self) -> bool {
        let had = {
            let mut inner = self.lock();
            let had = inner.context.is_some() || inner.pending;
            inner.dropped = true;
            inner.pending = false;
            inner.context = None;
            inner.shared_with = None;
            had
        };
        self.terms.clear();
        self.ready.notify_waiters();
        had
    }

    /// 맥락으로 쓸 선택 텍스트가 들어 있다(알약 표시, `Backspace` 등록).
    pub fn included(&self) -> bool {
        self.lock().context.is_some()
    }

    pub fn context(&self) -> Option<SelectionContext> {
        self.lock().context.clone()
    }

    pub fn shared_with(&self) -> Option<String> {
        self.lock().shared_with.clone()
    }

    /// 복사 키 대체가 끝나기를 `limit` 까지 기다린다. 돌고 있지 않으면 바로 돌아온다.
    pub async fn settled(&self, limit: Duration) {
        let notified = self.ready.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if !self.lock().pending {
            return;
        }
        if tokio::time::timeout(limit, notified).await.is_err() {
            tracing::info!("selection copy did not finish in time; dictating without it");
            let mut inner = self.lock();
            inner.pending = false;
            // 늦게 온 결과가 처리 뒤에 맥락을 바꾸지 않게 한다.
            inner.dropped = true;
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
