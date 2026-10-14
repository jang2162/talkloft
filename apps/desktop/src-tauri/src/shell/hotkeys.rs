//! 단축키 서비스(platform `HotkeyService`)를 켜고, 등록 결과를 준비 상태로 낸다.
//!
//! macOS 는 접근성 권한이 없으면 감시를 시작하지 못한다. 권한을 켜면 앱을 다시 시작하지 않고 [`Hotkeys::ensure_started`]
//! 를 다시 불러 등록한다(onboarding.md 「권한 (macOS)」: 1초마다 확인).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use talkloft_config::{HotkeyAction, Platform, RegisteredHotkey};
use talkloft_platform::{HotkeyCommand, HotkeyService, RegistrationReport};

use crate::dictation::HotkeyControl;
use crate::readiness::{HotkeyFailure, HotkeyState};

type OnCommand = Arc<dyn Fn(HotkeyCommand) + Send + Sync>;

pub struct Hotkeys {
    platform: Platform,
    on_command: OnCommand,
    inner: Mutex<Inner>,
}

struct Inner {
    service: Option<HotkeyService>,
    reports: Vec<RegistrationReport>,
    start_error: Option<String>,
}

impl Hotkeys {
    pub fn new(
        platform: Platform,
        on_command: impl Fn(HotkeyCommand) + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            platform,
            on_command: Arc::new(on_command),
            inner: Mutex::new(Inner {
                service: None,
                reports: Vec::new(),
                start_error: Some("아직 시작하지 않았다".into()),
            }),
        })
    }

    pub fn is_running(&self) -> bool {
        self.lock().service.is_some()
    }

    /// 감시가 꺼져 있으면 켜고 `bindings` 를 등록한다. 이미 돌고 있으면 아무것도 하지 않는다.
    pub fn ensure_started(&self, bindings: Vec<RegisteredHotkey>) {
        let mut inner = self.lock();
        if inner.service.is_some() {
            return;
        }
        let on_command = Arc::clone(&self.on_command);
        match HotkeyService::start(self.platform, move |command| on_command(command)) {
            Ok(service) => {
                inner.start_error = None;
                inner.reports = service.set_bindings(bindings).unwrap_or_default();
                inner.service = Some(service);
            }
            Err(error) => {
                tracing::warn!(%error, "hotkeys not started");
                inner.start_error = Some(error.to_string());
            }
        }
    }

    /// 설정을 다시 읽은 뒤. 감시가 꺼져 있으면 다음 `ensure_started` 때 등록한다.
    pub fn set_bindings(&self, bindings: Vec<RegisteredHotkey>) {
        let mut inner = self.lock();
        let Some(service) = &inner.service else {
            return;
        };
        match service.set_bindings(bindings) {
            Ok(reports) => inner.reports = reports,
            Err(error) => {
                tracing::warn!(%error, "hotkey service stopped");
                inner.service = None;
                inner.start_error = Some(error.to_string());
            }
        }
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

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl HotkeyControl for Hotkeys {
    fn set_busy(&self, busy: bool) {
        if let Some(service) = &self.lock().service
            && let Ok(reports) = service.set_busy(busy)
        {
            // `cancel` 등록 실패는 로그에 이미 남았다(platform `log_reports`). 준비 상태에는 넣지 않는다 — 녹음마다 바뀐다.
            drop(reports);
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
