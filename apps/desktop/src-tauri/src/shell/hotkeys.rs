//! 단축키 서비스(platform `HotkeyService`)를 켜고, 등록 결과를 준비 상태로 낸다.
//!
//! macOS 는 접근성 권한이 없으면 감시를 시작하지 못한다. 권한을 켜면 앱을 다시 시작하지 않고 [`Hotkeys::ensure_started`]
//! 를 다시 불러 등록한다(onboarding.md 「권한 (macOS)」: 1초마다 확인).
//!
//! 설정을 다시 읽어 단축키 목록이 바뀌어도 녹음·처리 중에는 등록을 바꾸지 않고 끝난 뒤로 미룬다([`BindingSync`]).
//! 누른 채 말하던 녹음 단축키가 다시 등록되면 키를 떼도 녹음이 끝나지 않는다.
//!
//! macOS Secure Input 대체 등록([`SecureInput`])에는 handy-keys 에 넘긴 것과 같은 목록을 같은 때에 넘긴다.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use talkloft_config::{HotkeyAction, Platform, RegisteredHotkey};
use talkloft_platform::{HotkeyCommand, HotkeyService, KeyEdge, RegistrationReport};

use super::secure_input::SecureInput;
use crate::dictation::HotkeyControl;
use crate::readiness::{HotkeyFailure, HotkeyState};

pub struct Hotkeys {
    platform: Platform,
    /// 감시를 다시 시작해도 명령은 같은 채널로 온다.
    commands: Sender<HotkeyCommand>,
    inner: Mutex<Inner>,
}

struct Inner {
    service: Option<HotkeyService>,
    reports: Vec<RegistrationReport>,
    start_error: Option<String>,
    sync: BindingSync,
    secure_input: Arc<SecureInput>,
}

/// 단축키 목록을 언제 등록기에 넘길지. 같은 목록은 다시 넘기지 않고(지난 등록에 실패가 있으면 다시 시도하려고
/// 넘긴다), 녹음·처리 중에 바뀐 목록은 끝난 뒤로 미룬다.
#[derive(Debug, Default)]
pub struct BindingSync {
    busy: bool,
    /// 등록기에 마지막으로 넘긴 목록.
    applied: Option<Vec<RegisteredHotkey>>,
    /// 바쁜 동안 들어와 미룬 목록. 마지막 것만 남긴다.
    pending: Option<Vec<RegisteredHotkey>>,
}

impl BindingSync {
    /// 설정을 다시 읽었다. 지금 등록기에 넘길 목록이면 돌려준다. `retry_failed` 는 지난 등록에 실패한 단축키가
    /// 있다는 뜻이다 — 같은 목록이어도 넘겨 실패한 것을 다시 시도한다(성공한 것은 라우터가 그대로 둔다).
    pub fn offer(
        &mut self,
        bindings: Vec<RegisteredHotkey>,
        retry_failed: bool,
    ) -> Option<Vec<RegisteredHotkey>> {
        if !retry_failed && self.applied.as_ref() == Some(&bindings) {
            // 바쁜 동안 바뀌었다가 되돌아왔으면 미룬 것도 버린다.
            self.pending = None;
            return None;
        }
        if self.busy {
            self.pending = Some(bindings);
            return None;
        }
        Some(bindings)
    }

    /// 등록기에 넘겼다.
    pub fn applied(&mut self, bindings: Vec<RegisteredHotkey>) {
        self.applied = Some(bindings);
    }

    /// 녹음·처리 중인지 바뀌었다. 끝났으면 미뤄 둔 목록을 돌려준다.
    pub fn set_busy(&mut self, busy: bool) -> Option<Vec<RegisteredHotkey>> {
        self.busy = busy;
        if busy { None } else { self.pending.take() }
    }
}

impl Hotkeys {
    pub fn new(
        platform: Platform,
        commands: Sender<HotkeyCommand>,
        secure_input: Arc<SecureInput>,
    ) -> Arc<Self> {
        Arc::new(Self {
            platform,
            commands,
            inner: Mutex::new(Inner {
                service: None,
                reports: Vec::new(),
                start_error: Some("아직 시작하지 않았다".into()),
                sync: BindingSync::default(),
                secure_input,
            }),
        })
    }

    pub fn is_running(&self) -> bool {
        self.lock().service.is_some()
    }

    /// 녹음·처리 중이다. 이때 넘긴 목록은 끝난 뒤로 미뤄진다([`BindingSync`]).
    pub fn is_busy(&self) -> bool {
        self.lock().sync.busy
    }

    /// 감시가 꺼져 있으면 켜고 `bindings` 를 등록한다. 이미 돌고 있으면 등록에 실패한 단축키만 다시 시도한다
    /// (화면의 「다시 시도」).
    pub fn ensure_started(&self, bindings: Vec<RegisteredHotkey>) {
        let mut inner = self.lock();
        if inner.service.is_some() {
            inner.offer(bindings);
            return;
        }
        match HotkeyService::start(self.platform, self.commands.clone()) {
            Ok(service) => {
                inner.start_error = None;
                inner.reports = service.set_bindings(bindings.clone()).unwrap_or_default();
                inner.service = Some(service);
                inner.secure_input.set_bindings(bindings.clone());
                inner.sync.applied(bindings);
            }
            Err(error) => {
                tracing::warn!(%error, "hotkeys not started");
                inner.start_error = Some(error.to_string());
            }
        }
    }

    /// 설정을 다시 읽은 뒤. 목록이 같으면 아무것도 하지 않고, 녹음·처리 중이면 끝난 뒤로 미룬다. 감시가 꺼져
    /// 있으면 다음 `ensure_started` 때 그때의 설정으로 등록한다.
    pub fn set_bindings(&self, bindings: Vec<RegisteredHotkey>) {
        let mut inner = self.lock();
        if inner.service.is_none() {
            return;
        }
        inner.offer(bindings);
    }

    pub fn state(&self) -> HotkeyState {
        let inner = self.lock();
        match (&inner.service, &inner.start_error) {
            (Some(_), _) => HotkeyState::Running {
                failures: failures(&inner.reports),
            },
            (None, error) => HotkeyState::NotStarted {
                detail: error.clone().unwrap_or_default(),
            },
        }
    }

    /// handy-keys 밖(Secure Input 대체 등록)에서 받은 눌림·뗌을 단축키 상태 기계에 넣는다. `at` 은 받은 순간이다.
    pub fn inject(&self, action: HotkeyAction, edge: KeyEdge, at: Instant) {
        if let Some(service) = &self.lock().service
            && let Err(error) = service.inject(action, edge, at)
        {
            tracing::warn!(%error, "hotkey not injected");
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Inner {
    fn offer(&mut self, bindings: Vec<RegisteredHotkey>) {
        let failed = self.reports.iter().any(RegistrationReport::refused);
        match self.sync.offer(bindings, failed) {
            Some(bindings) => self.apply(bindings),
            None => tracing::debug!("hotkey bindings unchanged or deferred"),
        }
    }

    fn apply(&mut self, bindings: Vec<RegisteredHotkey>) {
        let Some(service) = &self.service else {
            return;
        };
        match service.set_bindings(bindings.clone()) {
            Ok(reports) => {
                self.reports = reports;
                self.secure_input.set_bindings(bindings.clone());
                self.sync.applied(bindings);
            }
            Err(error) => {
                tracing::warn!(%error, "hotkey service stopped");
                self.service = None;
                self.start_error = Some(error.to_string());
            }
        }
    }
}

impl HotkeyControl for Hotkeys {
    fn set_busy(&self, busy: bool) {
        let mut inner = self.lock();
        if let Some(service) = &inner.service
            && let Ok(reports) = service.set_busy(busy)
        {
            // `cancel` 등록 실패는 로그에 이미 남았다(platform `log_reports`). 준비 상태에는 넣지 않는다 — 녹음마다 바뀐다.
            drop(reports);
        }
        inner.secure_input.set_busy(busy);
        if let Some(pending) = inner.sync.set_busy(busy) {
            tracing::info!("applying hotkey bindings deferred while recording");
            inner.apply(pending);
        }
    }

    fn recording_ended(&self) {
        if let Some(service) = &self.lock().service {
            let _ = service.recording_ended();
        }
    }
}

pub fn action_name(action: &HotkeyAction) -> String {
    match action {
        HotkeyAction::Record => "record".into(),
        HotkeyAction::Cancel => "cancel".into(),
        HotkeyAction::PasteLast => "paste_last".into(),
        HotkeyAction::RetryLast => "retry_last".into(),
        HotkeyAction::FixLast => "fix_last".into(),
        HotkeyAction::EditSelection => "edit_selection".into(),
        HotkeyAction::Profile(id) => format!("profile:{id}"),
    }
}

fn failures(reports: &[RegistrationReport]) -> Vec<HotkeyFailure> {
    reports
        .iter()
        .filter_map(|r| {
            r.result.as_ref().err().map(|e| HotkeyFailure {
                action: action_name(&r.hotkey.action),
                keys: r.hotkey.keys.clone(),
                error: e.to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use talkloft_config::{FileKind, HotkeyMode, HotkeyOrigin, KeyPath};

    use super::*;

    fn list(keys: &str) -> Vec<RegisteredHotkey> {
        vec![RegisteredHotkey {
            action: HotkeyAction::Record,
            keys: keys.into(),
            mode: HotkeyMode::Hybrid,
            origin: HotkeyOrigin {
                file: FileKind::Config,
                path: KeyPath::root().key("hotkeys").key("record"),
            },
        }]
    }

    fn started(keys: &str) -> BindingSync {
        let mut sync = BindingSync::default();
        sync.applied(list(keys));
        sync
    }

    #[test]
    fn the_same_list_is_not_registered_again() {
        let mut sync = started("right_option");
        assert_eq!(sync.offer(list("right_option"), false), None);
        sync.set_busy(true);
        assert_eq!(sync.offer(list("right_option"), false), None);
        assert_eq!(sync.set_busy(false), None);
    }

    #[test]
    fn a_changed_list_is_applied_at_once_when_idle() {
        let mut sync = started("right_option");
        assert_eq!(
            sync.offer(list("right_cmd"), false),
            Some(list("right_cmd"))
        );
    }

    #[test]
    fn a_changed_list_waits_until_recording_and_processing_end() {
        let mut sync = started("right_option");
        sync.set_busy(true);
        assert_eq!(
            sync.offer(list("right_cmd"), false),
            None,
            "녹음 중에는 다시 등록하지 않는다"
        );
        assert_eq!(sync.offer(list("right_ctrl"), false), None);
        // 끝나면 마지막으로 읽은 목록 하나만 넘긴다.
        assert_eq!(sync.set_busy(false), Some(list("right_ctrl")));
        assert_eq!(sync.set_busy(false), None);
    }

    #[test]
    fn a_change_reverted_while_busy_is_dropped() {
        let mut sync = started("right_option");
        sync.set_busy(true);
        assert_eq!(sync.offer(list("right_cmd"), false), None);
        assert_eq!(sync.offer(list("right_option"), false), None);
        assert_eq!(sync.set_busy(false), None);
    }

    #[test]
    fn the_same_list_is_offered_again_while_a_registration_failed() {
        let mut sync = started("right_option");
        // 지난 등록에 실패가 있다(다른 앱이 키를 쥐고 있었다). 설정이 바뀌거나 「다시 시도」를 누르면 같은 목록도
        // 넘겨 다시 시도한다(hotkeys-profiles.md 「녹음 단축키 동작 방식」).
        assert_eq!(
            sync.offer(list("right_option"), true),
            Some(list("right_option"))
        );
        // 녹음 중이면 끝난 뒤에 다시 시도한다.
        sync.set_busy(true);
        assert_eq!(sync.offer(list("right_option"), true), None);
        assert_eq!(sync.set_busy(false), Some(list("right_option")));
    }
}
