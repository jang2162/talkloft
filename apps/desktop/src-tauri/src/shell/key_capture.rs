//! 단축키 칸의 「누른 키 기록」(platform `capture_keys`, onboarding.md 「단축키 연습」). 기록만 하고 저장하지 않는다 —
//! 저장은 부른 화면이 자기 쓰기 경로 길로 한다(첫 실행 안내는 `save_onboarding_pick`).
//!
//! 기록하는 동안 전역 단축키를 모두 풀어 둔다. 지금 녹음 키를 누르면 받아쓰기가 시작되고, 등록된 단축키는 다른 앱으로
//! 가지 않게 가로채져(handy-keys 차단 모드) 기록기에 오지 않을 수 있어서다. 끝나면(기록·취소·시간 초과·오류 모두)
//! 그때의 설정으로 다시 등록한다.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use specta::Type;
use talkloft_config::RegisteredHotkey;
use talkloft_platform::{Captured, HotkeyError, capture_keys};

use super::hotkeys::Hotkeys;
use super::{Services, lock};

/// 이 시간 안에 누르지 않으면 기록을 그만둔다.
pub const CAPTURE_TIMEOUT: Duration = Duration::from_secs(10);

/// 기록 결과.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecordedHotkey {
    /// 설정 표기(`right_option`, `ctrl+alt+space`).
    Keys {
        keys: String,
    },
    /// Escape 를 눌렀거나 화면이 취소했다.
    Cancelled,
    TimedOut,
}

impl From<Captured> for RecordedHotkey {
    fn from(captured: Captured) -> Self {
        match captured {
            Captured::Keys(keys) => Self::Keys { keys },
            Captured::Cancelled => Self::Cancelled,
            Captured::TimedOut => Self::TimedOut,
        }
    }
}

/// 한 번에 하나만 기록한다. 화면의 「취소」가 멈출 수 있게 기록 중인 것의 멈춤 깃발을 쥔다.
#[derive(Debug, Default)]
pub struct KeyCapture {
    stop: Mutex<Option<Arc<AtomicBool>>>,
}

impl KeyCapture {
    /// `capture` 를 돌린다. 이미 기록 중이면 오류다. 끝나면 다음 기록을 받는다.
    pub fn run<T>(&self, capture: impl FnOnce(&AtomicBool) -> T) -> Result<T, String> {
        let stop = {
            let mut slot = lock(&self.stop);
            if slot.is_some() {
                return Err("이미 단축키를 기록하는 중이다".into());
            }
            Arc::clone(slot.insert(Arc::new(AtomicBool::new(false))))
        };
        let result = capture(&stop);
        lock(&self.stop).take();
        Ok(result)
    }

    /// 기록 중이면 멈춘다(결과는 `Cancelled`).
    pub fn cancel(&self) {
        if let Some(stop) = lock(&self.stop).as_ref() {
            stop.store(true, Ordering::Release);
        }
    }
}

/// 기록하는 동안 풀고 끝나면 다시 등록할 전역 단축키. 앱은 [`Hotkeys`].
pub trait Registrations {
    /// 녹음·처리 중이다. 이때는 목록을 바꿔도 끝난 뒤로 미뤄져 풀리지 않는다.
    fn is_busy(&self) -> bool;
    fn set_bindings(&self, bindings: Vec<RegisteredHotkey>);
}

impl Registrations for Hotkeys {
    fn is_busy(&self) -> bool {
        Hotkeys::is_busy(self)
    }

    fn set_bindings(&self, bindings: Vec<RegisteredHotkey>) {
        Hotkeys::set_bindings(self, bindings);
    }
}

/// 전역 단축키를 모두 풀고 `capture` 를 돌린 뒤, 결과와 상관없이(기록·취소·시간 초과·오류) `configured` 로 다시
/// 등록한다. 녹음·처리 중이면 풀리지 않으므로(지금 녹음 키가 받아쓰기를 시작하고 기록기에 안 올 수 있다) 하지 않는다.
pub fn record_released(
    hotkeys: &impl Registrations,
    configured: impl FnOnce() -> Vec<RegisteredHotkey>,
    capture: impl FnOnce() -> Result<Captured, HotkeyError>,
) -> Result<RecordedHotkey, String> {
    if hotkeys.is_busy() {
        return Err("받아쓰기가 끝난 뒤 다시 누른다".into());
    }
    hotkeys.set_bindings(Vec::new());
    let captured = capture();
    hotkeys.set_bindings(configured());
    captured
        .map(RecordedHotkey::from)
        .map_err(|e| e.to_string())
}

impl Services {
    /// 누른 키를 하나 기록한다(최대 [`CAPTURE_TIMEOUT`]). 받아쓰기 녹음·처리 중에는 하지 않는다.
    pub fn record_hotkey(&self) -> Result<RecordedHotkey, String> {
        if self.dictation.is_recording() {
            return Err("받아쓰기가 끝난 뒤 다시 누른다".into());
        }
        self.key_capture.run(|stop| {
            record_released(
                self.hotkeys.as_ref(),
                || self.runtime.assembly().config().hotkeys(),
                || capture_keys(self.platform, stop, CAPTURE_TIMEOUT),
            )
        })?
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;

    use super::*;

    #[test]
    fn one_capture_at_a_time_and_cancel_stops_the_running_one() {
        let capture = Arc::new(KeyCapture::default());
        let (started_tx, started_rx) = mpsc::channel();
        let running = Arc::clone(&capture);
        let worker = thread::spawn(move || {
            running.run(|stop| {
                started_tx.send(()).unwrap();
                while !stop.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(5));
                }
                "stopped"
            })
        });
        started_rx.recv().unwrap();
        // 기록 중에는 두 번째를 받지 않는다.
        assert!(capture.run(|_| ()).is_err());
        capture.cancel();
        assert_eq!(worker.join().unwrap(), Ok("stopped"));
        // 끝났으면 다음 기록을 받고, 앞의 취소가 남아 있지 않다.
        assert_eq!(capture.run(|stop| stop.load(Ordering::Acquire)), Ok(false));
        // 기록 중이 아닐 때의 취소는 다음 기록에 남지 않는다.
        capture.cancel();
        assert_eq!(capture.run(|stop| stop.load(Ordering::Acquire)), Ok(false));
    }

    /// 가짜 등록기: 받은 목록을 차례로 남긴다.
    #[derive(Default)]
    struct FakeRegistrations {
        busy: bool,
        calls: Mutex<Vec<Vec<RegisteredHotkey>>>,
    }

    impl Registrations for FakeRegistrations {
        fn is_busy(&self) -> bool {
            self.busy
        }

        fn set_bindings(&self, bindings: Vec<RegisteredHotkey>) {
            self.calls.lock().unwrap().push(bindings);
        }
    }

    fn configured() -> Vec<RegisteredHotkey> {
        talkloft_config::settings::initial_settings(talkloft_config::Platform::MacOs)
            .to_config_set(talkloft_config::Platform::MacOs)
            .unwrap()
            .value
            .hotkeys()
    }

    /// 기록하는 동안은 빈 목록, 끝나면(오류여도) 설정의 목록을 다시 넘긴다.
    #[test]
    fn hotkeys_are_released_while_recording_and_registered_again_afterwards() {
        let list = configured();
        assert!(!list.is_empty());
        for captured in [
            Ok(Captured::Keys("f13".into())),
            Ok(Captured::TimedOut),
            Err(HotkeyError::AccessibilityNotGranted),
        ] {
            let fake = FakeRegistrations::default();
            let failed = captured.is_err();
            let result = record_released(&fake, configured, || {
                // 기록하는 동안에는 이미 풀려 있다.
                assert_eq!(*fake.calls.lock().unwrap(), vec![Vec::new()]);
                captured
            });
            assert_eq!(result.is_err(), failed);
            assert_eq!(*fake.calls.lock().unwrap(), vec![Vec::new(), list.clone()]);
        }
    }

    #[test]
    fn recording_is_refused_while_dictation_is_busy() {
        let fake = FakeRegistrations {
            busy: true,
            ..Default::default()
        };
        let result = record_released(&fake, configured, || panic!("기록하지 않는다"));
        assert!(result.is_err());
        assert!(fake.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn captured_maps_to_what_the_screen_receives() {
        assert_eq!(
            RecordedHotkey::from(Captured::Keys("right_option".into())),
            RecordedHotkey::Keys {
                keys: "right_option".into()
            }
        );
        assert_eq!(
            serde_json::to_value(RecordedHotkey::TimedOut).unwrap(),
            serde_json::json!({ "kind": "timed_out" })
        );
    }
}
