//! handy-keys `HotkeyManager`를 스레드 하나에 두고 [`HotkeyRouter`]로 명령을 낸다.
//!
//! `HotkeyManager`는 이벤트를 기다리는 동안 등록 요청을 받을 수 없어서, Handy
//! `shortcut/handy_keys.rs`처럼 한 스레드가 이벤트와 요청을 번갈아 짧게 확인한다.
//!
//! 명령은 채널로 내보낸다. 받는 쪽이 늦어도 감시 스레드는 막히지 않으므로, 눌림·뗌을 꺼낸 순간에 찍는
//! 시각([`HotkeyCommand::at`])이 밀리지 않는다(`hybrid` 0.5초 판정). handy-keys 이벤트에는 시각이 없어
//! 그 순간이 우리가 아는 가장 이른 시각이다 — 늦어도 [`POLL_INTERVAL`]이다.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use handy_keys::{Hotkey, HotkeyId, HotkeyManager, HotkeyState};
use talkloft_config::{Platform, RegisteredHotkey};

use talkloft_config::HotkeyAction;

use super::router::{
    HeldHotkey, HotkeyBusy, HotkeyCommand, HotkeyRouter, KeyRegistrar, RegistrationReport,
};
use super::trigger::KeyEdge;

/// 이벤트·요청을 확인하는 간격. 단축키 반응 지연의 상한이다.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

#[derive(Debug, thiserror::Error)]
pub enum HotkeyError {
    /// macOS 접근성 권한이 없어 키보드 이벤트를 받을 수 없다. 권한을 켠 뒤 다시 시작한다.
    #[error("접근성 권한이 없어 단축키를 등록할 수 없습니다")]
    AccessibilityNotGranted,
    #[error("단축키 감시를 시작하지 못했습니다: {0}")]
    Start(String),
    #[error("단축키 감시 스레드가 중지되었습니다")]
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
    SetBusy(HotkeyBusy, Sender<Vec<RegistrationReport>>),
    RecordingEnded,
    Chord(Vec<HeldHotkey>, Sender<Option<Instant>>),
    Inject(HotkeyAction, KeyEdge, Instant),
    Shutdown,
}

/// 전역 단축키 감시. 버리면 등록한 단축키가 모두 풀린다.
pub struct HotkeyService {
    requests: Sender<Request>,
    thread: Option<JoinHandle<()>>,
}

impl HotkeyService {
    /// 감시 스레드를 띄운다. 명령은 받은 순서대로 `commands`로 보낸다. 받는 쪽이 사라져도 감시는 계속한다.
    ///
    /// 감시를 다시 시작해도(권한을 켠 뒤 등) 같은 `Sender`의 복제를 넘기면 받는 쪽은 하나로 둘 수 있다.
    /// 등록한 단축키는 다른 앱으로 전달되지 않게 가로챈다(handy-keys 차단 모드, hotkeys-profiles.md).
    pub fn start(platform: Platform, commands: Sender<HotkeyCommand>) -> Result<Self, HotkeyError> {
        let (requests, request_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("talkloft-hotkeys".into())
            .spawn(move || run(platform, request_rx, ready_tx, commands))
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

    /// 녹음·처리 중인지(어느 단계인지) 알린다. 그 단계에서 쓰는 키만 가로챈다([`HotkeyBusy`]).
    pub fn set_busy(&self, busy: HotkeyBusy) -> Result<Vec<RegistrationReport>, HotkeyError> {
        let (tx, rx) = mpsc::channel();
        self.send(Request::SetBusy(busy, tx))?;
        rx.recv().map_err(|_| HotkeyError::Stopped)
    }

    /// 녹음이 단축키 밖(취소, 처리 실패 등)에서 끝났음을 알린다.
    pub fn recording_ended(&self) -> Result<(), HotkeyError> {
        self.send(Request::RecordingEnded)
    }

    /// 화면이 다른 키를 받았다([`HotkeyRouter::chord`]). 조합이면 [`CommandKind::Chord`](super::router::CommandKind::Chord) 를
    /// 명령 채널로 보내고 그 `at` 을 돌려준다. 앞서 보낸 명령과 차례가 지켜지도록 결과를 직접 돌려주지 않는다.
    pub fn chord(&self, held: Vec<HeldHotkey>) -> Result<Option<Instant>, HotkeyError> {
        let (tx, rx) = mpsc::channel();
        self.send(Request::Chord(held, tx))?;
        rx.recv().map_err(|_| HotkeyError::Stopped)
    }

    /// handy-keys 밖에서 받은 `action` 단축키의 눌림·뗌(Secure Input 대체 등록, `secure_input`)을 같은
    /// 상태 기계에 넣는다. `at`은 그 경로가 이벤트를 받은 순간이다. 명령은 [`start`](Self::start)의 채널로 나간다.
    pub fn inject(
        &self,
        action: HotkeyAction,
        edge: KeyEdge,
        at: Instant,
    ) -> Result<(), HotkeyError> {
        self.send(Request::Inject(action, edge, at))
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
    commands: Sender<HotkeyCommand>,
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
    let router = HotkeyRouter::new(HandyKeysRegistrar(manager), platform);
    let _ = ready.send(Ok(()));
    tracing::info!("단축키 감시 시작");

    serve(router, requests, commands, |registrar| {
        registrar.0.try_recv().map(|event| {
            let edge = match event.state {
                HotkeyState::Pressed => KeyEdge::Pressed,
                HotkeyState::Released => KeyEdge::Released,
            };
            (event.id, edge)
        })
    });
    tracing::info!("단축키 감시 끝");
}

/// 감시 스레드의 한 바퀴: 요청을 길어도 [`POLL_INTERVAL`] 기다리고, 쌓인 눌림·뗌(`next_edge`)을 모두 처리한 뒤 요청을
/// 처리한다.
///
/// 요청보다 눌림·뗌이 먼저여야 한다. 기다리는 사이에 누른 키를 모른 채 단계를 내리면 눌린 키를 붙잡지 못해
/// ([`HotkeyRouter::set_busy`]) 키 반복이 대상 앱에 들어간다. `sweep` 은 요청이 없어도 한 바퀴마다 부른다.
fn serve<R: KeyRegistrar>(
    mut router: HotkeyRouter<R>,
    requests: Receiver<Request>,
    commands: Sender<HotkeyCommand>,
    next_edge: impl Fn(&R) -> Option<(R::Id, KeyEdge)>,
) {
    let emit = |command: Option<HotkeyCommand>| {
        if let Some(command) = command {
            tracing::debug!(action = ?command.action, kind = ?command.kind, "단축키 명령");
            // 받는 쪽이 끝났으면(앱 종료 중) 버린다. 보내기는 막히지 않는다.
            let _ = commands.send(command);
        }
    };
    loop {
        let request = requests.recv_timeout(POLL_INTERVAL);
        while let Some((id, edge)) = next_edge(router.registrar()) {
            emit(router.on_key(id, edge, Instant::now()));
        }
        router.sweep(Instant::now());
        match request {
            Ok(Request::SetBindings(bindings, reply)) => {
                let reports = router.set_bindings(bindings, Instant::now());
                log_reports(&reports);
                let _ = reply.send(reports);
            }
            Ok(Request::SetBusy(busy, reply)) => {
                let reports = router.set_busy(busy, Instant::now());
                log_reports(&reports);
                let _ = reply.send(reports);
            }
            Ok(Request::RecordingEnded) => router.recording_ended(),
            Ok(Request::Chord(held, reply)) => {
                let command = router.chord(&held, Instant::now());
                let at = command.as_ref().map(|c| c.at);
                emit(command);
                let _ = reply.send(at);
            }
            Ok(Request::Inject(action, edge, at)) => emit(router.on_action(&action, edge, at)),
            Ok(Request::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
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
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use talkloft_config::{FileKind, HotkeyMode, HotkeyOrigin, KeyPath};

    use super::super::router::{CommandKind, HELD_KEY_LIMIT};
    use super::*;

    /// 시험이 밖에서 들여다보고 누르는 등록기. ID 는 등록한 차례다.
    #[derive(Clone, Default)]
    struct SharedRegistrar(Arc<Mutex<SharedKeys>>);

    #[derive(Default)]
    struct SharedKeys {
        next: usize,
        live: Vec<(usize, Hotkey)>,
        edges: VecDeque<(usize, KeyEdge)>,
    }

    impl KeyRegistrar for SharedRegistrar {
        type Id = usize;

        fn register(&mut self, hotkey: Hotkey) -> Result<usize, String> {
            let mut keys = self.0.lock().unwrap();
            keys.next += 1;
            let id = keys.next;
            keys.live.push((id, hotkey));
            Ok(id)
        }

        fn unregister(&mut self, id: usize) {
            self.0.lock().unwrap().live.retain(|(live, _)| *live != id);
        }
    }

    impl SharedRegistrar {
        fn is_live(&self) -> bool {
            !self.0.lock().unwrap().live.is_empty()
        }

        fn edge(&self, edge: KeyEdge) {
            let mut keys = self.0.lock().unwrap();
            let id = keys.live[0].0;
            keys.edges.push_back((id, edge));
        }
    }

    /// `Tab` 만 등록한 감시 루프를 가짜 등록기로 돌린다. 지금 단계는 `Recording` 이다.
    fn serve_tab() -> (HotkeyService, SharedRegistrar, Receiver<HotkeyCommand>) {
        let registrar = SharedRegistrar::default();
        let (requests, request_rx) = mpsc::channel();
        let (commands, received) = mpsc::channel();
        let router = HotkeyRouter::new(registrar.clone(), Platform::MacOs);
        let thread = thread::spawn(move || {
            serve(router, request_rx, commands, |r| {
                r.0.lock().unwrap().edges.pop_front()
            })
        });
        let service = HotkeyService {
            requests,
            thread: Some(thread),
        };
        service
            .set_bindings(vec![RegisteredHotkey {
                action: HotkeyAction::Preview,
                keys: "tab".into(),
                mode: HotkeyMode::Hybrid,
                origin: HotkeyOrigin {
                    file: FileKind::Config,
                    path: KeyPath::root().key("hotkeys"),
                },
            }])
            .unwrap();
        service.set_busy(HotkeyBusy::Recording).unwrap();
        assert!(registrar.is_live());
        (service, registrar, received)
    }

    /// 단계를 내리기 직전에 누른 키도 놓치지 않는다. 뗌이 오지 않고 다른 요청이 없어도 2초 뒤에는 내린다.
    #[test]
    fn a_key_pressed_just_before_the_level_drops_is_held_for_at_most_two_seconds() {
        let (service, registrar, received) = serve_tab();
        registrar.edge(KeyEdge::Pressed);
        let before = Instant::now();
        service.set_busy(HotkeyBusy::Idle).unwrap();
        assert!(registrar.is_live());
        let command = received.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(
            (command.action, command.kind),
            (HotkeyAction::Preview, CommandKind::Trigger)
        );

        let deadline = before + HELD_KEY_LIMIT + Duration::from_secs(3);
        while registrar.is_live() {
            assert!(Instant::now() < deadline, "붙잡아 둔 키가 남았다");
            thread::sleep(POLL_INTERVAL);
        }
        assert!(before.elapsed() >= HELD_KEY_LIMIT);
    }

    /// 조합은 앞서 보낸 명령과 같은 채널로, 그 뒤에 간다.
    #[test]
    fn a_chord_follows_the_commands_before_it() {
        let (service, registrar, received) = serve_tab();
        service
            .set_bindings(vec![RegisteredHotkey {
                action: HotkeyAction::Record,
                keys: "right_cmd".into(),
                mode: HotkeyMode::Hybrid,
                origin: HotkeyOrigin {
                    file: FileKind::Config,
                    path: KeyPath::root().key("hotkeys"),
                },
            }])
            .unwrap();
        let chord = || {
            service.chord(vec![HeldHotkey {
                keys: "right_cmd".into(),
                intercepted: true,
            }])
        };
        assert_eq!(chord().unwrap(), None);
        registrar.edge(KeyEdge::Pressed);
        let at = chord().unwrap().expect("a chord");
        let next = || received.recv_timeout(Duration::from_secs(1)).unwrap();
        for kind in [CommandKind::Start, CommandKind::Chord] {
            let command = next();
            assert_eq!((command.kind, command.at), (kind, at));
        }
        assert_eq!(chord().unwrap(), None);
    }

    /// 실제 전역 단축키를 등록한다. 사람의 키보드 입력을 가로채므로 손으로만 돌린다.
    ///
    /// `cargo test -p talkloft-platform -- --ignored --nocapture registers_real_hotkeys`
    /// 실행 뒤 10초 안에 오른쪽 Option(Windows는 오른쪽 Alt)을 길게, 짧게 눌러 본다.
    #[test]
    #[ignore = "사람의 키보드를 가로챈다. 수동 확인용"]
    fn registers_real_hotkeys() {
        let platform = Platform::current();
        let (commands, received) = mpsc::channel();
        thread::spawn(move || {
            for command in received {
                println!("{command:?}");
            }
        });
        let service = HotkeyService::start(platform, commands).unwrap();
        let reports = service
            .set_bindings(vec![RegisteredHotkey {
                action: HotkeyAction::Record,
                keys: platform.default_record_keys().into(),
                mode: HotkeyMode::Hybrid,
                origin: HotkeyOrigin {
                    file: FileKind::Config,
                    path: KeyPath::root().key("hotkeys").key("record"),
                },
            }])
            .unwrap();
        println!("{reports:?}");
        thread::sleep(Duration::from_secs(10));
    }
}
