//! 받아쓴 텍스트를 입력한다: 같은 앱이 아직 앞에 있으면 붙여넣고, 아니면 클립보드에만 남긴다
//! (구현 안내 규칙 7, text-insertion.md 「붙여넣을 수 없는 경우」).
//!
//! 판단은 OS 없이 시험할 수 있게 [`InsertBackend`]와 [`FocusProbe`] 뒤로 뺐다. 실제 구현은
//! [`Paster`]와 [`SystemFocus`](crate::focus::SystemFocus)다.
//!
//! 포커스는 두 번 본다. 붙여넣을지 정할 때 한 번, 앞 붙여넣기 거래가 끝나기를 기다리고 이전 클립보드를
//! 저장한 뒤 키를 보내기 직전에 한 번 더([`PasteGuard::before_chord`]). 그 사이에 앱이 바뀌었으면 키를
//! 보내지 않고 클립보드에만 남긴다(규칙 7). 취소도 기다린 뒤 클립보드를 건드리기 전에 다시 본다.

use std::sync::Arc;

use talkloft_config::profiles::FocusChange;

use crate::focus::{FocusError, FocusProbe, FocusedApp};
use crate::paste::{KeepSelection, PasteError, PasteGuard, PasteInFlight, PasteOptions, Paster};

/// 발화가 취소됐는지. 앱이 녹음 세션의 취소 신호를 넘긴다(platform 은 core 를 모른다).
pub type CancelCheck = Arc<dyn Fn() -> bool + Send + Sync>;

/// 붙여넣기와 클립보드 쓰기를 하는 쪽.
pub trait InsertBackend {
    /// macOS 접근성 권한(키 입력에 필요). 다른 OS는 늘 `true`.
    fn can_send_keys(&self) -> bool;
    /// 앞 거래가 끝나기를 기다린 뒤 붙여넣는다. `guard`를 클립보드를 건드리기 전과 키를 보내기 직전에 묻는다.
    fn paste(
        &self,
        text: &str,
        options: &PasteOptions,
        guard: Arc<dyn PasteGuard>,
    ) -> Result<PasteInFlight, PasteError>;
    /// 앞 거래가 끝나기를 기다린 뒤 클립보드에 남긴다. 그 사이 취소됐으면 [`PasteError::Cancelled`].
    fn copy_to_clipboard(&self, text: &str, guard: &dyn PasteGuard) -> Result<(), PasteError>;
}

impl InsertBackend for Paster {
    fn can_send_keys(&self) -> bool {
        crate::permissions::accessibility_trusted_by_ax()
    }

    fn paste(
        &self,
        text: &str,
        options: &PasteOptions,
        guard: Arc<dyn PasteGuard>,
    ) -> Result<PasteInFlight, PasteError> {
        Paster::paste(self, text, options, guard)
    }

    fn copy_to_clipboard(&self, text: &str, guard: &dyn PasteGuard) -> Result<(), PasteError> {
        Paster::copy_to_clipboard(self, text, guard)
    }
}

/// 입력 방식. 프로필 `output`에서 만든다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InsertOptions {
    pub paste: PasteOptions,
    /// 녹음을 시작한 앱이 더는 앞에 없을 때. 기본은 클립보드에만 남긴다.
    pub on_focus_change: FocusChange,
    /// 키를 보내면 안 된다고 앱이 알았다(D-63: 미리보기 패널이 상한 안에 화면에서 내려가지 않음). 키를 보내지 않고
    /// 클립보드에만 남긴다.
    pub hold_keys: bool,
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
    /// 앱이 키를 붙잡았다([`InsertOptions::hold_keys`]). 키가 대상 앱이 아닌 곳으로 갈 수 있었다.
    KeysHeld,
}

#[derive(Debug)]
pub enum InsertOutcome {
    /// 붙여넣기 키를 보냈다. 영수증·복원 결과는 [`PasteInFlight::wait`]로 받는다.
    Pasted(PasteInFlight),
    /// 텍스트를 클립보드에 남겼다.
    ClipboardOnly(ClipboardOnlyReason),
    /// 클립보드를 건드리기 전에 취소됐다. 아무것도 입력하지 않았고 클립보드도 그대로다.
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InsertError {
    /// 붙여넣지도, 클립보드에 남기지도 못했다. 텍스트는 기록(DB)에만 있다.
    #[error("텍스트를 클립보드에 남기지 못했습니다: {error} (붙여넣지 않은 이유: {reason:?})")]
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

/// [`plan_insert`] 에 앱이 붙잡은 키([`InsertOptions::hold_keys`])를 더한 판단. 붙잡았으면 다른 무엇보다 먼저
/// 클립보드에만 남긴다.
pub fn plan_with_options(
    options: &InsertOptions,
    started_in: &FocusedApp,
    now: Result<&FocusedApp, &FocusError>,
    can_send_keys: bool,
) -> InsertPlan {
    if options.hold_keys {
        return InsertPlan::ClipboardOnly(ClipboardOnlyReason::KeysHeld);
    }
    plan_insert(started_in, now, options.on_focus_change, can_send_keys)
}

pub struct TextInserter<F, B> {
    focus: Arc<F>,
    backend: B,
}

/// 거래 안에서 다시 보는 것: 취소, 그리고 키를 보내기 직전의 포커스 앱.
struct InsertGuard<F> {
    focus: Arc<F>,
    started_in: FocusedApp,
    on_focus_change: FocusChange,
    cancelled: CancelCheck,
}

impl<F: FocusProbe + Send + Sync> PasteGuard for InsertGuard<F> {
    fn cancelled(&self) -> bool {
        (self.cancelled)()
    }

    fn before_chord(&self) -> Result<(), ClipboardOnlyReason> {
        // 권한은 처음 판단에서 봤다. 여기서는 그 사이에 바뀔 수 있는 대상만 다시 본다. 메인 스레드에서 돌므로
        // 비교에 쓰지 않는 창 제목은 읽지 않는다.
        let now = self.focus.focused_target();
        match plan_insert(&self.started_in, now.as_ref(), self.on_focus_change, true) {
            InsertPlan::Paste => Ok(()),
            InsertPlan::ClipboardOnly(reason) => Err(reason),
        }
    }
}

impl<F: FocusProbe + Send + Sync + 'static, B: InsertBackend> TextInserter<F, B> {
    pub fn new(focus: F, backend: B) -> Self {
        Self {
            focus: Arc::new(focus),
            backend,
        }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    /// `text`를 입력한다. 취소되지 않았으면 텍스트는 대상 앱이나 클립보드 중 한 곳에 남는다
    /// (구현 안내 규칙 10). 둘 다 실패하면 `Err`.
    ///
    /// 앞 붙여넣기 거래가 끝날 때까지 기다린다(최대 수 초). `cancelled`는 그 뒤 클립보드를 건드리기 전에
    /// 다시 본다. `text`는 로그에 남기지 않는다. 메인 스레드에서 부르지 않는다([`Paster`] 참고).
    pub fn insert(
        &self,
        text: &str,
        started_in: &FocusedApp,
        options: &InsertOptions,
        cancelled: CancelCheck,
    ) -> Result<InsertOutcome, InsertError> {
        if cancelled() {
            return Ok(InsertOutcome::Cancelled);
        }
        let now = self.focus.focused_app();
        let plan = plan_with_options(
            options,
            started_in,
            now.as_ref(),
            self.backend.can_send_keys(),
        );
        let guard = Arc::new(InsertGuard {
            focus: Arc::clone(&self.focus),
            started_in: started_in.clone(),
            on_focus_change: options.on_focus_change,
            cancelled,
        });
        // talkloft: 선택을 접는 것(D-20 맥락 방식)은 녹음을 시작한 앱에 붙일 때뿐이다. `on_focus_change: paste` 로
        // 지금 앞에 있는 다른 앱에 붙이면 그 앱의 선택은 맥락이 아니다. 선택 뒤 띄어쓰기(D-62)도 접을 때만 붙인다.
        let mut paste = options.paste;
        if paste.keep_selection.is_on()
            && !matches!(&now, Ok(now) if started_in.is_same_target(now))
        {
            paste.keep_selection = KeepSelection::Off;
        }
        let spaced;
        let pasted_text = if paste.keep_selection.is_on() && paste.space_before {
            spaced = format!(" {text}");
            spaced.as_str()
        } else {
            text
        };
        paste.space_before = false;
        let reason = match plan {
            InsertPlan::Paste => match self.backend.paste(pasted_text, &paste, guard.clone()) {
                Ok(in_flight) => return Ok(InsertOutcome::Pasted(in_flight)),
                Err(PasteError::Cancelled) => return Ok(InsertOutcome::Cancelled),
                Err(PasteError::Withdrawn(reason)) => {
                    // 텍스트는 이미 클립보드에 있다. 다시 쓰면 그 사이 사용자 복사를 덮을 수 있다.
                    tracing::info!(reason = ?reason, chars = text.chars().count(), "붙여넣기 직전 대상이 바뀌어 클립보드에만 남김");
                    return Ok(InsertOutcome::ClipboardOnly(*reason));
                }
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
        match self.backend.copy_to_clipboard(text, &*guard) {
            Ok(()) => Ok(InsertOutcome::ClipboardOnly(reason)),
            Err(PasteError::Cancelled) => Ok(InsertOutcome::Cancelled),
            Err(error) => Err(InsertError::ClipboardFailed { reason, error }),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Mutex};

    use super::*;
    use crate::focus::WindowTitle;

    /// 차례로 돌려준다. 마지막 값은 계속 쓴다.
    struct FakeFocus(Mutex<VecDeque<Result<FocusedApp, FocusError>>>);

    impl FakeFocus {
        fn seq(values: Vec<Result<FocusedApp, FocusError>>) -> Self {
            Self(Mutex::new(values.into()))
        }
    }

    impl FocusProbe for FakeFocus {
        fn focused_app(&self) -> Result<FocusedApp, FocusError> {
            let mut values = self.0.lock().unwrap();
            if values.len() > 1 {
                values.pop_front().unwrap()
            } else {
                values.front().cloned().unwrap()
            }
        }
    }

    fn never() -> CancelCheck {
        Arc::new(|| false)
    }

    #[derive(Default)]
    struct FakeBackend {
        denied: bool,
        paste_fails: bool,
        chord_fails: bool,
        copy_fails: bool,
        pasted: RefCell<Vec<String>>,
        copied: RefCell<Vec<String>>,
        /// 붙여넣기마다 받은 `keep_selection`.
        kept: RefCell<Vec<KeepSelection>>,
    }

    impl InsertBackend for FakeBackend {
        fn can_send_keys(&self) -> bool {
            !self.denied
        }

        /// 실제 거래 순서를 흉내 낸다: 잠금 → 취소 확인 → 게시 → 포커스 재확인 → 키.
        fn paste(
            &self,
            text: &str,
            options: &PasteOptions,
            guard: Arc<dyn PasteGuard>,
        ) -> Result<PasteInFlight, PasteError> {
            self.kept.borrow_mut().push(options.keep_selection);
            if guard.cancelled() {
                return Err(PasteError::Cancelled);
            }
            if self.paste_fails {
                return Err(PasteError::Clipboard("busy".into()));
            }
            if let Err(reason) = guard.before_chord() {
                self.copied.borrow_mut().push(text.to_owned());
                return Err(PasteError::Withdrawn(Box::new(reason)));
            }
            if self.chord_fails {
                // 실제 Paster는 이때 텍스트를 이미 클립보드에 남겼다.
                self.copied.borrow_mut().push(text.to_owned());
                return Err(PasteError::ChordFailed("blocked by UIPI".into()));
            }
            self.pasted.borrow_mut().push(text.to_owned());
            Ok(PasteInFlight::new(mpsc::channel().1))
        }

        fn copy_to_clipboard(&self, text: &str, guard: &dyn PasteGuard) -> Result<(), PasteError> {
            if guard.cancelled() {
                return Err(PasteError::Cancelled);
            }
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
        TextInserter::new(FakeFocus::seq(vec![now]), backend)
    }

    const TEXT: &str = "배포 스크립트 다시 돌려 줘";

    #[test]
    fn same_app_pastes() {
        let ins = inserter(Ok(app(1)), FakeBackend::default());
        let out = ins
            .insert(TEXT, &app(1), &InsertOptions::default(), never())
            .unwrap();
        assert!(matches!(out, InsertOutcome::Pasted(_)));
        assert_eq!(*ins.backend().pasted.borrow(), [TEXT]);
        assert!(ins.backend().copied.borrow().is_empty());
    }

    #[test]
    fn focus_change_leaves_text_on_clipboard_only() {
        let ins = inserter(Ok(app(2)), FakeBackend::default());
        let out = ins
            .insert(TEXT, &app(1), &InsertOptions::default(), never())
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
        let out = ins.insert(TEXT, &app(1), &options, never()).unwrap();
        assert!(matches!(out, InsertOutcome::Pasted(_)));
    }

    /// D-20: 맥락으로 쓴 선택은 녹음을 시작한 앱에 붙일 때만 접는다. `on_focus_change: paste` 로 다른 앱에 붙이면 그
    /// 앱의 선택은 접지 않는다(맥락이 아니다).
    #[test]
    fn the_selection_is_kept_only_in_the_starting_app() {
        for how in [KeepSelection::Collapse, KeepSelection::ArrowKey] {
            let keep = InsertOptions {
                paste: PasteOptions {
                    keep_selection: how,
                    ..PasteOptions::default()
                },
                on_focus_change: FocusChange::Paste,
                hold_keys: false,
            };
            let same = inserter(Ok(app(1)), FakeBackend::default());
            same.insert(TEXT, &app(1), &keep, never()).unwrap();
            assert_eq!(*same.backend().kept.borrow(), [how]);

            let other = inserter(Ok(app(2)), FakeBackend::default());
            let out = other.insert(TEXT, &app(1), &keep, never()).unwrap();
            assert!(matches!(out, InsertOutcome::Pasted(_)));
            assert_eq!(*other.backend().kept.borrow(), [KeepSelection::Off]);

            let unknown = inserter(Err(FocusError::NoForegroundApp), FakeBackend::default());
            unknown.insert(TEXT, &app(1), &keep, never()).unwrap();
            assert_eq!(*unknown.backend().kept.borrow(), [KeepSelection::Off]);
        }
    }

    /// D-62: 선택 뒤 띄어쓰기는 선택을 접어 그 뒤에 붙일 때만 붙인다. 다른 앱에 붙이거나 선택을 접지 않으면 붙이지
    /// 않는다.
    #[test]
    fn the_space_before_goes_only_after_a_kept_selection() {
        let spaced = InsertOptions {
            paste: PasteOptions {
                keep_selection: KeepSelection::Collapse,
                space_before: true,
                ..PasteOptions::default()
            },
            on_focus_change: FocusChange::Paste,
            hold_keys: false,
        };
        let same = inserter(Ok(app(1)), FakeBackend::default());
        same.insert(TEXT, &app(1), &spaced, never()).unwrap();
        assert_eq!(*same.backend().pasted.borrow(), [format!(" {TEXT}")]);

        let other = inserter(Ok(app(2)), FakeBackend::default());
        other.insert(TEXT, &app(1), &spaced, never()).unwrap();
        assert_eq!(*other.backend().pasted.borrow(), [TEXT]);

        let not_kept = InsertOptions {
            paste: PasteOptions {
                space_before: true,
                ..PasteOptions::default()
            },
            on_focus_change: FocusChange::Paste,
            hold_keys: false,
        };
        let plain = inserter(Ok(app(1)), FakeBackend::default());
        plain.insert(TEXT, &app(1), &not_kept, never()).unwrap();
        assert_eq!(*plain.backend().pasted.borrow(), [TEXT]);
    }

    #[test]
    fn unreadable_focus_is_treated_as_changed() {
        let ins = inserter(Err(FocusError::NoForegroundApp), FakeBackend::default());
        let out = ins
            .insert(TEXT, &app(1), &InsertOptions::default(), never())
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
            .insert(TEXT, &app(1), &InsertOptions::default(), never())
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
        let out = ins.insert(TEXT, &app(1), &options, never()).unwrap();
        assert!(matches!(
            out,
            InsertOutcome::ClipboardOnly(ClipboardOnlyReason::InputBlocked)
        ));
    }

    /// D-63: 앱이 키를 붙잡으라고 하면(미리보기 패널이 아직 화면에 있음) 같은 앱이 앞에 있어도 키를 보내지 않고
    /// 클립보드에만 남긴다.
    #[test]
    fn held_keys_leave_the_text_on_the_clipboard() {
        let ins = inserter(Ok(app(1)), FakeBackend::default());
        let options = InsertOptions {
            hold_keys: true,
            ..InsertOptions::default()
        };
        let out = ins.insert(TEXT, &app(1), &options, never()).unwrap();
        assert!(matches!(
            out,
            InsertOutcome::ClipboardOnly(ClipboardOnlyReason::KeysHeld)
        ));
        assert!(ins.backend().pasted.borrow().is_empty());
        assert_eq!(*ins.backend().copied.borrow(), [TEXT]);
        assert_eq!(
            plan_with_options(&options, &app(1), Ok(&app(1)), true),
            InsertPlan::ClipboardOnly(ClipboardOnlyReason::KeysHeld)
        );
    }

    #[test]
    fn paste_failure_falls_back_to_clipboard() {
        let backend = FakeBackend {
            paste_fails: true,
            ..FakeBackend::default()
        };
        let ins = inserter(Ok(app(1)), backend);
        let out = ins
            .insert(TEXT, &app(1), &InsertOptions::default(), never())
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
            .insert(TEXT, &app(1), &InsertOptions::default(), never())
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
            .insert(TEXT, &app(1), &InsertOptions::default(), never())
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

    #[test]
    fn focus_change_right_before_the_chord_leaves_the_text_on_the_clipboard() {
        // 처음 판단 때는 같은 앱, 앞 거래를 기다리고 클립보드를 저장한 뒤에는 다른 앱이다.
        let ins = TextInserter::new(
            FakeFocus::seq(vec![Ok(app(1)), Ok(app(2))]),
            FakeBackend::default(),
        );
        let out = ins
            .insert(TEXT, &app(1), &InsertOptions::default(), never())
            .unwrap();
        assert!(
            matches!(
                out,
                InsertOutcome::ClipboardOnly(ClipboardOnlyReason::FocusChanged)
            ),
            "{out:?}"
        );
        assert!(
            ins.backend().pasted.borrow().is_empty(),
            "다른 앱에 키를 보내지 않는다"
        );
        assert_eq!(*ins.backend().copied.borrow(), [TEXT], "한 번만 남긴다");
    }

    /// 어느 읽기를 불렀는지 센다.
    #[derive(Default)]
    struct CountingFocus {
        full: std::sync::atomic::AtomicUsize,
        target: std::sync::atomic::AtomicUsize,
    }

    impl FocusProbe for CountingFocus {
        fn focused_app(&self) -> Result<FocusedApp, FocusError> {
            self.full.fetch_add(1, Ordering::SeqCst);
            Ok(app(1))
        }

        fn focused_target(&self) -> Result<FocusedApp, FocusError> {
            self.target.fetch_add(1, Ordering::SeqCst);
            Ok(app(1))
        }
    }

    #[test]
    fn the_check_before_the_chord_reads_only_the_target() {
        // 키 직전 확인은 메인 스레드에서 돈다. 창 제목(macOS 접근성 API, 응답 없는 앱에 0.25초씩)은 비교에 쓰지 않는다.
        let ins = TextInserter::new(CountingFocus::default(), FakeBackend::default());
        let out = ins
            .insert(TEXT, &app(1), &InsertOptions::default(), never())
            .unwrap();
        assert!(matches!(out, InsertOutcome::Pasted(_)), "{out:?}");
        let focus = &ins.focus;
        assert_eq!(
            focus.full.load(Ordering::SeqCst),
            1,
            "처음 판단만 전부 읽는다"
        );
        assert_eq!(
            focus.target.load(Ordering::SeqCst),
            1,
            "키 직전은 대상만 읽는다"
        );
    }

    #[test]
    fn cancelled_before_inserting_touches_nothing() {
        let ins = inserter(Ok(app(1)), FakeBackend::default());
        let out = ins
            .insert(TEXT, &app(1), &InsertOptions::default(), Arc::new(|| true))
            .unwrap();
        assert!(matches!(out, InsertOutcome::Cancelled), "{out:?}");
        assert!(ins.backend().pasted.borrow().is_empty());
        assert!(ins.backend().copied.borrow().is_empty());
    }

    #[test]
    fn cancel_while_waiting_for_the_previous_paste_is_honoured() {
        // 처음 확인 때는 취소되지 않았고, 앞 거래를 기다리는 동안 취소됐다.
        let cancelled = Arc::new(AtomicBool::new(false));
        let asked = Arc::new(AtomicBool::new(false));
        let check: CancelCheck = {
            let cancelled = Arc::clone(&cancelled);
            let asked = Arc::clone(&asked);
            Arc::new(move || {
                let now = cancelled.load(Ordering::SeqCst);
                if !asked.swap(true, Ordering::SeqCst) {
                    cancelled.store(true, Ordering::SeqCst);
                }
                now
            })
        };
        for focus in [app(1), app(2)] {
            cancelled.store(false, Ordering::SeqCst);
            asked.store(false, Ordering::SeqCst);
            let ins = inserter(Ok(focus), FakeBackend::default());
            let out = ins
                .insert(TEXT, &app(1), &InsertOptions::default(), Arc::clone(&check))
                .unwrap();
            assert!(matches!(out, InsertOutcome::Cancelled), "{out:?}");
            assert!(ins.backend().pasted.borrow().is_empty());
            assert!(ins.backend().copied.borrow().is_empty());
        }
    }
}
