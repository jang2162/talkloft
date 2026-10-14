//! handy-keys `HotkeyManager`를 스레드 하나에 두고 [`HotkeyRouter`]로 명령을 낸다.
//!
//! `HotkeyManager`는 이벤트를 기다리는 동안 등록 요청을 받을 수 없어서, Handy
//! `shortcut/handy_keys.rs`처럼 한 스레드가 이벤트와 요청을 번갈아 짧게 확인한다.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use handy_keys::{Hotkey, HotkeyId, HotkeyManager, HotkeyState};
use talkloft_config::{Platform, RegisteredHotkey};

use super::router::{HotkeyCommand, HotkeyRouter, KeyRegistrar, RegistrationReport};
use super::trigger::KeyEdge;

/// 이벤트·요청을 확인하는 간격. 단축키 반응 지연의 상한이다.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

#[derive(Debug, thiserror::Error)]
pub enum HotkeyError {
    /// macOS 접근성 권한이 없어 키보드 이벤트를 받을 수 없다. 권한을 켠 뒤 다시 시작한다.
    #[error("접근성 권한이 없어 단축키를 등록할 수 없다")]
    AccessibilityNotGranted,
    #[error("단축키 감시를 시작하지 못했다: {0}")]
    Start(String),
    #[error("단축키 감시 스레드가 멈췄다")]
    Stopped,
}

struct HandyKeysRegistrar(HotkeyManager);

impl KeyRegistrar for HandyKeysRegistrar {
    type Id = HotkeyId;

    fn register(&mut self, hotkey: Hotkey) -> Result<HotkeyId, String> {
        self.0.register(hotkey).map_err(|e| e.to_string())
    }

    fn unregister(&mut self, id: HotkeyId) {
        if let Err(e) = self.0.unregister(id) {
            tracing::warn!(error = %e, "단축키 해제 실패");
        }
    }
}

enum Request {
    SetBindings(Vec<RegisteredHotkey>, Sender<Vec<RegistrationReport>>),
    SetBusy(bool, Sender<Vec<RegistrationReport>>),
    RecordingEnded,
    Shutdown,
}

/// 전역 단축키 감시. 버리면 등록한 단축키가 모두 풀린다.
pub struct HotkeyService {
    requests: Sender<Request>,
    thread: Option<JoinHandle<()>>,
}

impl HotkeyService {
    /// 감시 스레드를 띄운다. 명령은 `on_command`가 감시 스레드에서 받는다(오래 붙잡지 않는다).
    ///
    /// 등록한 단축키는 다른 앱으로 전달되지 않게 가로챈다(handy-keys 차단 모드, hotkeys-profiles.md).
    pub fn start(
        platform: Platform,
        on_command: impl FnMut(HotkeyCommand) + Send + 'static,
    ) -> Result<Self, HotkeyError> {
        let (requests, request_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("talkloft-hotkeys".into())
            .spawn(move || run(platform, request_rx, ready_tx, on_command))
            .map_err(|e| HotkeyError::Start(e.to_string()))?;
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                requests,
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => Err(HotkeyError::Stopped),
        }
    }

    /// 등록된 단축키를 모두 `bindings`로 바꾼다. `ConfigSet::hotkeys()`를 그대로 넘긴다.
    pub fn set_bindings(
        &self,
        bindings: Vec<RegisteredHotkey>,
    ) -> Result<Vec<RegistrationReport>, HotkeyError> {
        let (tx, rx) = mpsc::channel();
        self.send(Request::SetBindings(bindings, tx))?;
        rx.recv().map_err(|_| HotkeyError::Stopped)
    }

    /// 녹음·처리 중인지 알린다. 바쁜 동안만 `cancel`을 가로챈다.
    pub fn set_busy(&self, busy: bool) -> Result<Vec<RegistrationReport>, HotkeyError> {
        let (tx, rx) = mpsc::channel();
        self.send(Request::SetBusy(busy, tx))?;
        rx.recv().map_err(|_| HotkeyError::Stopped)
    }

    /// 녹음이 단축키 밖(취소, 처리 실패 등)에서 끝났음을 알린다.
    pub fn recording_ended(&self) -> Result<(), HotkeyError> {
        self.send(Request::RecordingEnded)
    }

    fn send(&self, request: Request) -> Result<(), HotkeyError> {
        self.requests
            .send(request)
            .map_err(|_| HotkeyError::Stopped)
    }
}

impl Drop for HotkeyService {
    fn drop(&mut self) {
        let _ = self.requests.send(Request::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(
    platform: Platform,
    requests: Receiver<Request>,
    ready: Sender<Result<(), HotkeyError>>,
    mut on_command: impl FnMut(HotkeyCommand),
) {
    let manager = match HotkeyManager::new_with_blocking() {
        Ok(manager) => manager,
        Err(handy_keys::Error::AccessibilityNotGranted) => {
            let _ = ready.send(Err(HotkeyError::AccessibilityNotGranted));
            return;
        }
        Err(e) => {
            let _ = ready.send(Err(HotkeyError::Start(e.to_string())));
            return;
        }
    };
    let mut router = HotkeyRouter::new(HandyKeysRegistrar(manager), platform);
    let _ = ready.send(Ok(()));
    tracing::info!("단축키 감시 시작");

    loop {
        while let Some(event) = router.registrar().0.try_recv() {
            let edge = match event.state {
                HotkeyState::Pressed => KeyEdge::Pressed,
                HotkeyState::Released => KeyEdge::Released,
            };
            if let Some(command) = router.on_key(event.id, edge, Instant::now()) {
                tracing::debug!(action = ?command.action, kind = ?command.kind, "단축키 명령");
                on_command(command);
            }
        }
        match requests.recv_timeout(POLL_INTERVAL) {
            Ok(Request::SetBindings(bindings, reply)) => {
                let reports = router.set_bindings(bindings);
                log_reports(&reports);
                let _ = reply.send(reports);
            }
            Ok(Request::SetBusy(busy, reply)) => {
                let reports = router.set_busy(busy);
                log_reports(&reports);
                let _ = reply.send(reports);
            }
            Ok(Request::RecordingEnded) => router.recording_ended(),
            Ok(Request::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
    tracing::info!("단축키 감시 끝");
}

fn log_reports(reports: &[RegistrationReport]) {
    for report in reports {
        if let Err(e) = &report.result {
            tracing::warn!(
                action = ?report.hotkey.action,
                keys = %report.hotkey.keys,
                error = %e,
                "단축키 등록 실패"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 실제 전역 단축키를 등록한다. 사람의 키보드 입력을 가로채므로 손으로만 돌린다.
    ///
    /// `cargo test -p talkloft-platform -- --ignored --nocapture registers_real_hotkeys`
    /// 실행 뒤 10초 안에 오른쪽 Option(Windows는 오른쪽 Alt)을 길게, 짧게 눌러 본다.
    #[test]
    #[ignore = "사람의 키보드를 가로챈다. 수동 확인용"]
    fn registers_real_hotkeys() {
        let platform = Platform::current();
        let service = HotkeyService::start(platform, |command| println!("{command:?}")).unwrap();
        let reports = service
            .set_bindings(vec![RegisteredHotkey {
                action: talkloft_config::HotkeyAction::Record,
                keys: platform.default_record_keys().into(),
                mode: talkloft_config::HotkeyMode::Hybrid,
                origin: talkloft_config::HotkeyOrigin {
                    file: talkloft_config::FileKind::Config,
                    path: talkloft_config::KeyPath::root()
                        .key("hotkeys")
                        .key("record"),
                },
            }])
            .unwrap();
        println!("{reports:?}");
        thread::sleep(Duration::from_secs(10));
    }
}
