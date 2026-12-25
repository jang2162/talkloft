//! 단축키 서비스(platform `HotkeyService`)를 켜고, 등록 결과를 준비 상태로 낸다.
//!
//! macOS 는 접근성 권한이 없으면 감시를 시작하지 못한다. 권한을 켜면 앱을 다시 시작하지 않고 [`Hotkeys::ensure_started`]
//! 를 다시 불러 등록한다(onboarding.md 「권한 (macOS)」: 1초마다 확인).
//!
//! 설정을 다시 읽어 단축키 목록이 바뀌어도 녹음·처리 중에는 등록을 바꾸지 않고 끝난 뒤로 미룬다([`BindingSync`]).
//! 누른 채 말하던 녹음 단축키가 다시 등록되면 키를 떼도 녹음이 끝나지 않는다. 단축키 칸을 기록하는 동안도 같다 — 기록하려고
//! 풀어 둔 단축키가 다시 등록되면 누른 키가 기록기에 오지 않는다(`key_capture`).
//!
//! macOS Secure Input 대체 등록([`SecureInput`])에는 handy-keys 에 넘긴 것과 같은 목록을 같은 때에 넘긴다.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use talkloft_config::{HotkeyAction, Platform, RegisteredHotkey};
use talkloft_platform::{
    HeldHotkey, HotkeyBusy, HotkeyCommand, HotkeyService, KeyEdge, RegisterError,
    RegistrationReport,
};

use super::secure_input::SecureInput;
use crate::dictation::HotkeyControl;
use crate::readiness::{HotkeyFailure, HotkeyFailureReason, HotkeyStartFailure, HotkeyState};

pub struct Hotkeys {
    platform: Platform,
    /// 감시를 다시 시작해도 명령은 같은 채널로 온다.
    commands: Sender<HotkeyCommand>,
    inner: Mutex<Inner>,
}

struct Inner {
    service: Option<HotkeyService>,
    reports: Vec<RegistrationReport>,
    start_error: Option<(HotkeyStartFailure, String)>,
    sync: BindingSync,
    secure_input: Arc<SecureInput>,
}

/// 단축키 목록을 언제 등록기에 넘길지. 같은 목록은 다시 넘기지 않고(지난 등록에 실패가 있으면 다시 시도하려고
/// 넘긴다), 녹음·처리 중이나 단축키 칸 기록 중에 바뀐 목록은 둘 다 끝난 뒤로 미룬다.
#[derive(Debug, Default)]
pub struct BindingSync {
    busy: bool,
    /// 단축키 칸을 기록하는 중이다(전역 단축키를 모두 풀어 두었다).
    capturing: bool,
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
        if self.deferring() {
            self.pending = Some(bindings);
            return None;
        }
        Some(bindings)
    }

    fn deferring(&self) -> bool {
        self.busy || self.capturing
    }

    /// 등록기에 넘겼다.
    pub fn applied(&mut self, bindings: Vec<RegisteredHotkey>) {
        self.applied = Some(bindings);
    }

    /// 녹음·처리 중인지 바뀌었다. 끝났으면 미뤄 둔 목록을 돌려준다.
    pub fn set_busy(&mut self, busy: bool) -> Option<Vec<RegisteredHotkey>> {
        self.busy = busy;
        if self.deferring() {
            None
        } else {
            self.pending.take()
        }
    }

    /// 단축키 칸 기록을 시작한다. 등록기에 넘길 빈 목록(모두 푼다)을 돌려준다. 녹음·처리 중이면 시작하지 않는다(`None`)
    /// — 그때는 목록을 넘겨도 미뤄져 풀리지 않는다. 기록은 한 번에 하나다(`key_capture::KeyCapture` 가 보장한다).
    /// `capturing` 이 하나뿐이라 겹친 기록이 있으면 먼저 끝난 쪽이 다른 기록 중에 다시 등록한다.
    pub fn begin_capture(&mut self) -> Option<Vec<RegisteredHotkey>> {
        if self.busy {
            return None;
        }
        self.capturing = true;
        Some(Vec::new())
    }

    /// 기록이 끝났다(기록·취소·시간 초과·오류 모두). `configured` 는 끝난 때 읽은 설정의 목록이라 기록 중에 미룬 것보다
    /// 새것이므로 그것을 대신한다. 녹음·처리 중이면 이것도 끝난 뒤로 미룬다.
    pub fn end_capture(
        &mut self,
        configured: Vec<RegisteredHotkey>,
    ) -> Option<Vec<RegisteredHotkey>> {
        self.capturing = false;
        self.pending = None;
        self.offer(configured, false)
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
                start_error: Some((
                    HotkeyStartFailure::NotYet,
                    "아직 시작하지 않았습니다".into(),
                )),
                sync: BindingSync::default(),
                secure_input,
            }),
        })
    }

    pub fn is_running(&self) -> bool {
        self.lock().service.is_some()
    }

    /// 감시가 꺼져 있으면 켜고 `bindings` 를 등록한다. 이미 돌고 있으면 등록에 실패한 단축키만 다시 시도한다
    /// (화면의 「다시 시도」).
    pub fn ensure_started(&self, bindings: Vec<RegisteredHotkey>) {
        let bindings = with_drop_selection(bindings);
        let mut inner = self.lock();
        if inner.service.is_some() {
            inner.offer(bindings);
            return;
        }
        // 기록 중에 권한을 켜 감시가 처음 켜졌으면 기록이 끝날 때까지 아무것도 등록하지 않는다(`end_capture` 가 등록한다).
        let bindings = if inner.sync.capturing {
            Vec::new()
        } else {
            bindings
        };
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
                inner.start_error = Some((HotkeyStartFailure::of(&error), error.to_string()));
            }
        }
    }

    /// 설정을 다시 읽은 뒤. 목록이 같으면 아무것도 하지 않고, 녹음·처리 중이면 끝난 뒤로 미룬다. 감시가 꺼져
    /// 있으면 다음 `ensure_started` 때 그때의 설정으로 등록한다.
    pub fn set_bindings(&self, bindings: Vec<RegisteredHotkey>) {
        let bindings = with_drop_selection(bindings);
        let mut inner = self.lock();
        if inner.service.is_none() {
            return;
        }
        inner.offer(bindings);
    }

    /// 단축키 칸 기록을 시작한다: 전역 단축키를 모두 풀고, 끝날 때까지 들어오는 목록은 미룬다. 녹음·처리 중이면
    /// `false` 이고 아무것도 바꾸지 않는다.
    pub fn begin_capture(&self) -> bool {
        let mut inner = self.lock();
        let Some(release) = inner.sync.begin_capture() else {
            return false;
        };
        inner.apply(release);
        true
    }

    /// 기록이 끝났다. `configured`(지금 설정의 목록)를 등록한다. 녹음·처리 중이면 끝난 뒤에 한다.
    pub fn end_capture(&self, configured: Vec<RegisteredHotkey>) {
        let configured = with_drop_selection(configured);
        let mut inner = self.lock();
        if let Some(bindings) = inner.sync.end_capture(configured) {
            inner.apply(bindings);
        }
    }

    pub fn state(&self) -> HotkeyState {
        let inner = self.lock();
        match (&inner.service, &inner.start_error) {
            (Some(_), _) => HotkeyState::Running {
                failures: failures(&inner.reports),
            },
            (None, error) => {
                let (reason, detail) = error
                    .clone()
                    .unwrap_or((HotkeyStartFailure::Failed, String::new()));
                HotkeyState::NotStarted { reason, detail }
            }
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
                self.start_error = Some((HotkeyStartFailure::of(&error), error.to_string()));
            }
        }
    }
}

impl HotkeyControl for Hotkeys {
    fn set_busy(&self, busy: HotkeyBusy) {
        let mut inner = self.lock();
        if let Some(service) = &inner.service
            && let Ok(reports) = service.set_busy(busy)
        {
            // `cancel` 등록 실패는 로그에 이미 남았다(platform `log_reports`). 준비 상태에는 넣지 않는다 — 녹음마다 바뀐다.
            drop(reports);
        }
        inner.secure_input.set_busy(busy);
        // 미리보기 패널이 키를 잃은 동안(`CancelOnly`)도 바쁨으로 본다 — 단축키 목록 바꾸기·단축키 칸 기록은 패널이 닫히거나 키를 다시 얻을 때까지 미룬다.
        if let Some(pending) = inner.sync.set_busy(busy != HotkeyBusy::Idle) {
            tracing::info!("applying hotkey bindings deferred while recording");
            inner.apply(pending);
        }
    }

    fn recording_ended(&self) {
        if let Some(service) = &self.lock().service {
            let _ = service.recording_ended();
        }
    }

    fn chord(&self, held: Vec<HeldHotkey>) -> Option<std::time::Instant> {
        self.lock().service.as_ref()?.chord(held).ok()?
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
        HotkeyAction::Preview => "preview".into(),
        HotkeyAction::Finish => "finish_recording".into(),
        HotkeyAction::DropSelection => "drop_selection".into(),
    }
}

/// 설정의 단축키 목록에 선택 텍스트 빼기(D-20)를 더한다. 설정 칸이 없는 고정 키이고, 선택 텍스트를 맥락으로 넣은 녹음
/// 중에만 등록된다(platform `HotkeyBusy::Selection`). `cancel` 을 `backspace` 로 두었으면 뒤에 더한 이것의 등록이 거절되고
/// `Backspace` 는 취소다.
pub fn with_drop_selection(mut bindings: Vec<RegisteredHotkey>) -> Vec<RegisteredHotkey> {
    bindings.push(RegisteredHotkey {
        action: HotkeyAction::DropSelection,
        keys: talkloft_config::DROP_SELECTION_KEYS.to_owned(),
        mode: talkloft_config::HotkeyMode::Hybrid,
        origin: talkloft_config::HotkeyOrigin {
            file: talkloft_config::FileKind::Config,
            path: talkloft_config::KeyPath::root()
                .key("hotkeys")
                .key("drop_selection"),
        },
    });
    bindings
}

fn failures(reports: &[RegistrationReport]) -> Vec<HotkeyFailure> {
    reports
        .iter()
        .filter_map(|r| {
            r.result.as_ref().err().map(|e| HotkeyFailure {
                action: action_name(&r.hotkey.action),
                keys: r.hotkey.keys.clone(),
                reason: match e {
                    RegisterError::Keys(_) => HotkeyFailureReason::InvalidKeys,
                    RegisterError::Backend(_) => HotkeyFailureReason::Refused,
                },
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

    /// 앱이 더하는 것은 설정 칸이 없는 선택 텍스트 빼기뿐이다. 나머지는 설정의 목록 그대로다.
    #[test]
    fn only_the_drop_selection_key_is_added_to_the_configured_list() {
        let configured =
            talkloft_config::settings::initial_settings(talkloft_config::Platform::MacOs)
                .to_config_set(talkloft_config::Platform::MacOs)
                .unwrap()
                .value
                .hotkeys();
        let all = with_drop_selection(configured.clone());
        assert_eq!(all[..configured.len()], configured);
        let added: Vec<_> = all[configured.len()..]
            .iter()
            .map(|h| (h.action.clone(), h.keys.as_str()))
            .collect();
        assert_eq!(added, [(HotkeyAction::DropSelection, "backspace")]);
        let names: Vec<_> = all.iter().map(|h| action_name(&h.action)).collect();
        assert_eq!(
            names,
            [
                "record",
                "cancel",
                "preview",
                "finish_recording",
                "profile:ai_coding",
                "drop_selection"
            ]
        );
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

    /// 단축키 칸을 기록하는 동안 다른 칸을 저장하거나 감시가 CLI 쓰기를 읽어도 풀어 둔 단축키를 다시 등록하지 않는다.
    /// 기록이 끝나면 그때의 목록 하나만 넘긴다.
    #[test]
    fn lists_offered_while_capturing_wait_until_the_capture_ends() {
        let mut sync = started("right_option");
        assert_eq!(
            sync.begin_capture(),
            Some(Vec::new()),
            "기록 동안 모두 푼다"
        );
        sync.applied(Vec::new());
        assert_eq!(sync.offer(list("right_cmd"), false), None);
        assert_eq!(sync.offer(list("right_ctrl"), true), None);
        assert_eq!(
            sync.end_capture(list("right_ctrl")),
            Some(list("right_ctrl"))
        );
        sync.applied(list("right_ctrl"));
        assert_eq!(sync.set_busy(false), None, "미룬 것은 끝날 때 이미 넘겼다");
    }

    #[test]
    fn a_capture_does_not_start_while_recording_or_processing() {
        let mut sync = started("right_option");
        sync.set_busy(true);
        assert_eq!(sync.begin_capture(), None);
        assert_eq!(sync.offer(list("right_cmd"), false), None);
        assert_eq!(sync.set_busy(false), Some(list("right_cmd")));
    }

    /// 기록 중에 받아쓰기가 시작돼 끝나도(트레이 등) 기록이 끝나기 전에는 다시 등록하지 않는다.
    #[test]
    fn dictation_ending_during_a_capture_does_not_register_again() {
        let mut sync = started("right_option");
        sync.begin_capture();
        sync.applied(Vec::new());
        sync.set_busy(true);
        assert_eq!(sync.offer(list("right_cmd"), false), None);
        assert_eq!(sync.set_busy(false), None, "아직 기록 중이다");
        assert_eq!(sync.end_capture(list("right_cmd")), Some(list("right_cmd")));
    }

    /// 녹음·처리 중에 기록이 끝나면 받아쓰기가 끝난 뒤 한 번 등록한다.
    #[test]
    fn a_capture_ending_while_busy_registers_after_dictation_ends() {
        let mut sync = started("right_option");
        sync.begin_capture();
        sync.applied(Vec::new());
        assert_eq!(sync.offer(list("right_cmd"), false), None);
        sync.set_busy(true);
        assert_eq!(sync.end_capture(list("right_cmd")), None);
        assert_eq!(sync.set_busy(false), Some(list("right_cmd")));
        assert_eq!(sync.set_busy(false), None);
    }
}
