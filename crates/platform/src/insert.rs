//! 받아쓴 텍스트를 입력한다: 같은 앱이 아직 앞에 있으면 붙여넣고, 아니면 클립보드에만 남긴다
//! (구현 안내 규칙 7, text-insertion.md 「붙여넣을 수 없는 경우」).
//!
//! 판단은 OS 없이 시험할 수 있게 [`InsertBackend`]와 [`FocusProbe`] 뒤로 뺐다. 실제 구현은
//! [`Paster`]와 [`SystemFocus`](crate::focus::SystemFocus)다.

use talkloft_config::profiles::FocusChange;

use crate::focus::{FocusError, FocusProbe, FocusedApp};
use crate::paste::{PasteError, PasteInFlight, PasteOptions, Paster};

/// 붙여넣기와 클립보드 쓰기를 하는 쪽.
pub trait InsertBackend {
    /// macOS 접근성 권한(키 입력에 필요). 다른 OS는 늘 `true`.
    fn can_send_keys(&self) -> bool;
    fn paste(&self, text: &str, options: &PasteOptions) -> Result<PasteInFlight, PasteError>;
    fn copy_to_clipboard(&self, text: &str) -> Result<(), PasteError>;
}

impl InsertBackend for Paster {
    fn can_send_keys(&self) -> bool {
        crate::permissions::accessibility_granted()
    }

    fn paste(&self, text: &str, options: &PasteOptions) -> Result<PasteInFlight, PasteError> {
        Paster::paste(self, text, options)
    }

    fn copy_to_clipboard(&self, text: &str) -> Result<(), PasteError> {
        Paster::copy_to_clipboard(self, text)
    }
}

/// 입력 방식. 프로필 `output`에서 만든다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InsertOptions {
    pub paste: PasteOptions,
    /// 녹음을 시작한 앱이 더는 앞에 없을 때. 기본은 클립보드에만 남긴다.
    pub on_focus_change: FocusChange,
}

/// 붙여넣지 않고 클립보드에만 남긴 이유. 데스크톱 앱이 알림 문구를 고른다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardOnlyReason {
    /// 녹음을 시작한 앱이 더는 앞에 없다.
    FocusChanged,
    /// 지금 앞에 있는 앱을 읽지 못했다.
    FocusUnknown(FocusError),
    /// macOS 접근성 권한이 없어 붙여넣기 키를 보낼 수 없다. 권한 안내를 띄운다.
    AccessibilityDenied,
    /// Windows에서 대상이 관리자 권한 프로세스라 OS가 입력을 막는다(UIPI).
    InputBlocked,
    /// 붙여넣지 못했다. 클립보드에 올리지 못했거나(그 뒤 다시 남김), 붙여넣기 키를 보내지
    /// 못했다(`PasteError::ChordFailed` — 그때는 `Paster`가 이미 텍스트를 남겼다).
    PasteFailed(PasteError),
}

#[derive(Debug)]
pub enum InsertOutcome {
    /// 붙여넣기 키를 보냈다. 영수증·복원 결과는 [`PasteInFlight::wait`]로 받는다.
    Pasted(PasteInFlight),
    /// 텍스트를 클립보드에 남겼다.
    ClipboardOnly(ClipboardOnlyReason),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InsertError {
    /// 붙여넣지도, 클립보드에 남기지도 못했다. 텍스트는 기록(DB)에만 있다.
    #[error("텍스트를 클립보드에 남기지 못했다: {error} (붙여넣지 않은 이유: {reason:?})")]
    ClipboardFailed {
        reason: ClipboardOnlyReason,
        error: PasteError,
    },
}

/// 판단 결과. OS를 건드리기 전에 정한다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertPlan {
    Paste,
    ClipboardOnly(ClipboardOnlyReason),
}

/// 붙여넣을지 클립보드에만 남길지 정한다.
///
/// `now`는 붙여넣기 직전에 다시 읽은 포커스 앱이다.
pub fn plan_insert(
    started_in: &FocusedApp,
    now: Result<&FocusedApp, &FocusError>,
    on_focus_change: FocusChange,
    can_send_keys: bool,
) -> InsertPlan {
    if !can_send_keys {
        return InsertPlan::ClipboardOnly(ClipboardOnlyReason::AccessibilityDenied);
    }
    let follow_focus = on_focus_change == FocusChange::Paste;
    match now {
        Ok(now) if now.input_blocked => {
            InsertPlan::ClipboardOnly(ClipboardOnlyReason::InputBlocked)
        }
        Ok(now) if !follow_focus && !started_in.is_same_target(now) => {
            InsertPlan::ClipboardOnly(ClipboardOnlyReason::FocusChanged)
        }
        Ok(_) => InsertPlan::Paste,
        // `paste`면 지금 앞에 있는 앱에 붙여넣으라는 설정이라 확인하지 못해도 붙여넣는다.
        Err(_) if follow_focus => InsertPlan::Paste,
        Err(e) => InsertPlan::ClipboardOnly(ClipboardOnlyReason::FocusUnknown(e.clone())),
    }
}

pub struct TextInserter<F, B> {
    focus: F,
    backend: B,
}

impl<F: FocusProbe, B: InsertBackend> TextInserter<F, B> {
    pub fn new(focus: F, backend: B) -> Self {
        Self { focus, backend }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    /// `text`를 입력한다. 어떤 경우에도 텍스트는 대상 앱이나 클립보드 중 한 곳에 남는다
    /// (구현 안내 규칙 10). 둘 다 실패하면 `Err`.
    ///
    /// `text`는 로그에 남기지 않는다. 메인 스레드에서 부르지 않는다([`Paster`] 참고).
    pub fn insert(
        &self,
        text: &str,
        started_in: &FocusedApp,
        options: &InsertOptions,
    ) -> Result<InsertOutcome, InsertError> {
        let now = self.focus.focused_app();
        let plan = plan_insert(
            started_in,
            now.as_ref(),
            options.on_focus_change,
            self.backend.can_send_keys(),
        );
        let reason = match plan {
            InsertPlan::Paste => match self.backend.paste(text, &options.paste) {
                Ok(in_flight) => return Ok(InsertOutcome::Pasted(in_flight)),
                Err(e) => {
                    tracing::warn!(error = %e, "붙여넣기를 시작하지 못해 클립보드에 남긴다");
                    ClipboardOnlyReason::PasteFailed(e)
                }
            },
            InsertPlan::ClipboardOnly(reason) => reason,
        };
        tracing::info!(reason = ?reason, chars = text.chars().count(), "클립보드에만 남김");
        if matches!(&reason, ClipboardOnlyReason::PasteFailed(e) if e.text_left_on_clipboard()) {
            return Ok(InsertOutcome::ClipboardOnly(reason));
        }
        match self.backend.copy_to_clipboard(text) {
            Ok(()) => Ok(InsertOutcome::ClipboardOnly(reason)),
            Err(error) => Err(InsertError::ClipboardFailed { reason, error }),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::mpsc;

    use super::*;
    use crate::focus::WindowTitle;

    struct FakeFocus(Result<FocusedApp, FocusError>);

    impl FocusProbe for FakeFocus {
        fn focused_app(&self) -> Result<FocusedApp, FocusError> {
            self.0.clone()
        }
    }

    #[derive(Default)]
    struct FakeBackend {
        denied: bool,
        paste_fails: bool,
        chord_fails: bool,
        copy_fails: bool,
        pasted: RefCell<Vec<String>>,
        copied: RefCell<Vec<String>>,
    }

    impl InsertBackend for FakeBackend {
        fn can_send_keys(&self) -> bool {
            !self.denied
        }

        fn paste(&self, text: &str, _: &PasteOptions) -> Result<PasteInFlight, PasteError> {
            if self.paste_fails {
                return Err(PasteError::Clipboard("busy".into()));
            }
            if self.chord_fails {
                // 실제 Paster는 이때 텍스트를 이미 클립보드에 남겼다.
                self.copied.borrow_mut().push(text.to_owned());
                return Err(PasteError::ChordFailed("blocked by UIPI".into()));
            }
            self.pasted.borrow_mut().push(text.to_owned());
            Ok(PasteInFlight::new(mpsc::channel().1))
        }

        fn copy_to_clipboard(&self, text: &str) -> Result<(), PasteError> {
            if self.copy_fails {
                return Err(PasteError::Clipboard("locked".into()));
            }
            self.copied.borrow_mut().push(text.to_owned());
            Ok(())
        }
    }

    fn app(pid: u32) -> FocusedApp {
        FocusedApp {
            app_id: Some("com.tinyspeck.slackmacgap".into()),
            window_title: Some(WindowTitle::new("general")),
            pid: Some(pid),
            window: None,
            input_blocked: false,
        }
    }

    fn inserter(
        now: Result<FocusedApp, FocusError>,
        backend: FakeBackend,
    ) -> TextInserter<FakeFocus, FakeBackend> {
        TextInserter::new(FakeFocus(now), backend)
    }

    const TEXT: &str = "배포 스크립트 다시 돌려 줘";

    #[test]
    fn same_app_pastes() {
        let ins = inserter(Ok(app(1)), FakeBackend::default());
        let out = ins
            .insert(TEXT, &app(1), &InsertOptions::default())
            .unwrap();
        assert!(matches!(out, InsertOutcome::Pasted(_)));
        assert_eq!(*ins.backend().pasted.borrow(), [TEXT]);
        assert!(ins.backend().copied.borrow().is_empty());
    }

    #[test]
    fn focus_change_leaves_text_on_clipboard_only() {
        let ins = inserter(Ok(app(2)), FakeBackend::default());
        let out = ins
            .insert(TEXT, &app(1), &InsertOptions::default())
            .unwrap();
        assert!(matches!(
            out,
            InsertOutcome::ClipboardOnly(ClipboardOnlyReason::FocusChanged)
        ));
        assert!(
            ins.backend().pasted.borrow().is_empty(),
            "다른 앱에 붙여넣지 않는다"
        );
        assert_eq!(*ins.backend().copied.borrow(), [TEXT]);
    }

    #[test]
    fn on_focus_change_paste_pastes_into_the_current_app() {
        let ins = inserter(Ok(app(2)), FakeBackend::default());
        let options = InsertOptions {
            on_focus_change: FocusChange::Paste,
            ..InsertOptions::default()
        };
        let out = ins.insert(TEXT, &app(1), &options).unwrap();
        assert!(matches!(out, InsertOutcome::Pasted(_)));
    }

    #[test]
    fn unreadable_focus_is_treated_as_changed() {
        let ins = inserter(Err(FocusError::NoForegroundApp), FakeBackend::default());
        let out = ins
            .insert(TEXT, &app(1), &InsertOptions::default())
            .unwrap();
        assert!(matches!(
            out,
            InsertOutcome::ClipboardOnly(ClipboardOnlyReason::FocusUnknown(_))
        ));
        assert!(ins.backend().pasted.borrow().is_empty());
    }

    #[test]
    fn missing_accessibility_permission_uses_clipboard() {
        let backend = FakeBackend {
            denied: true,
            ..FakeBackend::default()
        };
        let ins = inserter(Ok(app(1)), backend);
        let out = ins
            .insert(TEXT, &app(1), &InsertOptions::default())
            .unwrap();
        assert!(matches!(
            out,
            InsertOutcome::ClipboardOnly(ClipboardOnlyReason::AccessibilityDenied)
        ));
        assert!(ins.backend().pasted.borrow().is_empty());
    }

    #[test]
    fn elevated_target_uses_clipboard_even_when_focus_change_says_paste() {
        let mut admin = app(1);
        admin.input_blocked = true;
        let ins = inserter(Ok(admin), FakeBackend::default());
        let options = InsertOptions {
            on_focus_change: FocusChange::Paste,
            ..InsertOptions::default()
        };
        let out = ins.insert(TEXT, &app(1), &options).unwrap();
        assert!(matches!(
            out,
            InsertOutcome::ClipboardOnly(ClipboardOnlyReason::InputBlocked)
        ));
    }

    #[test]
    fn paste_failure_falls_back_to_clipboard() {
        let backend = FakeBackend {
            paste_fails: true,
            ..FakeBackend::default()
        };
        let ins = inserter(Ok(app(1)), backend);
        let out = ins
            .insert(TEXT, &app(1), &InsertOptions::default())
            .unwrap();
        assert!(matches!(
            out,
            InsertOutcome::ClipboardOnly(ClipboardOnlyReason::PasteFailed(_))
        ));
        assert_eq!(*ins.backend().copied.borrow(), [TEXT]);
    }

    #[test]
    fn failed_chord_ends_clipboard_only_without_copying_twice() {
        let backend = FakeBackend {
            chord_fails: true,
            ..FakeBackend::default()
        };
        let ins = inserter(Ok(app(1)), backend);
        let out = ins
            .insert(TEXT, &app(1), &InsertOptions::default())
            .unwrap();
        assert!(
            matches!(
                out,
                InsertOutcome::ClipboardOnly(ClipboardOnlyReason::PasteFailed(
                    PasteError::ChordFailed(_)
                ))
            ),
            "{out:?}"
        );
        // 클립보드에 한 번만(Paster가 남긴 것) 있다. 다시 쓰면 그 사이 사용자 복사를 덮을 수 있다.
        assert_eq!(*ins.backend().copied.borrow(), [TEXT]);
    }

    #[test]
    fn clipboard_failure_is_an_error() {
        let backend = FakeBackend {
            copy_fails: true,
            ..FakeBackend::default()
        };
        let ins = inserter(Ok(app(2)), backend);
        let err = ins
            .insert(TEXT, &app(1), &InsertOptions::default())
            .unwrap_err();
        let InsertError::ClipboardFailed { reason, .. } = err;
        assert_eq!(reason, ClipboardOnlyReason::FocusChanged);
    }

    #[test]
    fn plan_order_permission_then_block_then_focus() {
        let start = app(1);
        let mut blocked_elsewhere = app(2);
        blocked_elsewhere.input_blocked = true;
        assert_eq!(
            plan_insert(
                &start,
                Ok(&blocked_elsewhere),
                FocusChange::Clipboard,
                false
            ),
            InsertPlan::ClipboardOnly(ClipboardOnlyReason::AccessibilityDenied)
        );
        assert_eq!(
            plan_insert(&start, Ok(&blocked_elsewhere), FocusChange::Clipboard, true),
            InsertPlan::ClipboardOnly(ClipboardOnlyReason::InputBlocked)
        );
        assert_eq!(
            plan_insert(&start, Ok(&app(2)), FocusChange::Clipboard, true),
            InsertPlan::ClipboardOnly(ClipboardOnlyReason::FocusChanged)
        );
        assert_eq!(
            plan_insert(&start, Ok(&app(1)), FocusChange::Clipboard, true),
            InsertPlan::Paste
        );
    }
}
