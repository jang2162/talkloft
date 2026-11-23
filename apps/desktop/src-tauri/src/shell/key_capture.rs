//! 단축키 칸의 「누른 키 기록」(platform `capture_keys`, onboarding.md 「단축키 연습」). 기록만 하고 저장하지 않는다 —
//! 저장은 부른 화면이 자기 쓰기 경로 길로 한다(첫 실행 안내는 `save_onboarding_pick`).
//!
//! 기록하는 동안 전역 단축키를 모두 풀어 둔다. 지금 녹음 키를 누르면 받아쓰기가 시작되고, 등록된 단축키는 다른 앱으로
//! 가지 않게 가로채져(handy-keys 차단 모드) 기록기에 오지 않을 수 있어서다. 기록하는 동안 설정이 바뀌어도(다른 칸 저장,
//! 감시가 읽은 CLI 쓰기) 다시 등록하지 않고, 끝나면(기록·취소·시간 초과·오류 모두) 그때의 설정으로 한 번 등록한다
//! (`hotkeys::BindingSync`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use specta::Type;
use talkloft_config::RegisteredHotkey;
use talkloft_platform::{Captured, HotkeyError, capture_keys};

use super::hotkeys::Hotkeys;
use super::{Services, lock};
use crate::commands::CommandError;
use crate::readiness::HotkeyStartFailure;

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
    /// 「없음」: 기록 중에 수정 키 없이 Delete 를 눌렀다(D-68). 「없음」을 받는 칸에서만 온다.
    None,
    /// Escape 를 눌렀거나 화면이 취소했다.
    Cancelled,
    TimedOut,
}

impl From<Captured> for RecordedHotkey {
    fn from(captured: Captured) -> Self {
        match captured {
            Captured::Keys(keys) => Self::Keys { keys },
            Captured::None => Self::None,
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
    /// `capture` 를 돌린다. 이미 기록 중이면 오류다. 끝나면(패닉해도) 다음 기록을 받는다.
    pub fn run<T>(&self, capture: impl FnOnce(&AtomicBool) -> T) -> Result<T, CommandError> {
        let stop = {
            let mut slot = lock(&self.stop);
            if slot.is_some() {
                return Err(CommandError::CaptureBusy);
            }
            Arc::clone(slot.insert(Arc::new(AtomicBool::new(false))))
        };
        let _free = FreeSlot(&self.stop);
        Ok(capture(&stop))
    }

    /// 기록 중이면 멈춘다(결과는 `Cancelled`).
    pub fn cancel(&self) {
        if let Some(stop) = lock(&self.stop).as_ref() {
            stop.store(true, Ordering::Release);
        }
    }
}

/// 버려질 때 기록 슬롯을 비운다. 기록기가 패닉해도(앱은 `blocking` 의 `JoinError` 로 살아남는다) 그 뒤 기록이 모두
/// 「이미 기록하는 중」으로 거부되지 않는다.
struct FreeSlot<'a>(&'a Mutex<Option<Arc<AtomicBool>>>);

impl Drop for FreeSlot<'_> {
    fn drop(&mut self) {
        lock(self.0).take();
    }
}

/// 기록하는 동안 풀고 끝나면 다시 등록할 전역 단축키. 앱은 [`Hotkeys`].
pub trait Registrations {
    /// 모두 풀고, 끝날 때까지 들어오는 목록은 미룬다. 녹음·처리 중이면 `false`(풀지 않는다).
    fn begin_capture(&self) -> bool;
    /// `configured` 를 등록한다(녹음·처리 중이면 끝난 뒤).
    fn end_capture(&self, configured: Vec<RegisteredHotkey>);
}

impl Registrations for Hotkeys {
    fn begin_capture(&self) -> bool {
        Hotkeys::begin_capture(self)
    }

    fn end_capture(&self, configured: Vec<RegisteredHotkey>) {
        Hotkeys::end_capture(self, configured);
    }
}

/// 전역 단축키를 모두 풀고 `capture` 를 돌린 뒤, 결과와 상관없이(기록·취소·시간 초과·오류, 패닉도) `configured` 로 다시
/// 등록한다. 녹음·처리 중이면 풀리지 않으므로(지금 녹음 키가 받아쓰기를 시작하고 기록기에 안 올 수 있다) 하지 않는다.
pub fn record_released<R: Registrations, F: FnOnce() -> Vec<RegisteredHotkey>>(
    hotkeys: &R,
    configured: F,
    capture: impl FnOnce() -> Result<Captured, HotkeyError>,
) -> Result<RecordedHotkey, CommandError> {
    if !hotkeys.begin_capture() {
        return Err(CommandError::DictationBusy);
    }
    let _registered_again = EndCapture {
        hotkeys,
        configured: Some(configured),
    };
    capture().map(RecordedHotkey::from).map_err(|e| {
        CommandError::CaptureFailed {
            reason: HotkeyStartFailure::of(&e),
        }
        .logged(e)
    })
}

/// 버려질 때 기록을 끝낸다. 기록기가 패닉해도 단축키가 풀린 채 남지 않는다.
struct EndCapture<'a, R: Registrations, F: FnOnce() -> Vec<RegisteredHotkey>> {
    hotkeys: &'a R,
    configured: Option<F>,
}

impl<R: Registrations, F: FnOnce() -> Vec<RegisteredHotkey>> Drop for EndCapture<'_, R, F> {
    fn drop(&mut self) {
        if let Some(configured) = self.configured.take() {
            self.hotkeys.end_capture(configured());
        }
    }
}

impl Services {
    /// 누른 키를 하나 기록한다(최대 [`CAPTURE_TIMEOUT`]). 받아쓰기 녹음·처리 중에는 하지 않는다. `none` 이면 수정 키
    /// 없는 Delete 가 「없음」이고, 아니면(녹음 단축키 칸) Delete 는 아무것도 하지 않는다.
    pub fn record_hotkey(&self, none: bool) -> Result<RecordedHotkey, CommandError> {
        if self.dictation.is_recording() {
            return Err(CommandError::DictationBusy);
        }
        self.key_capture.run(|stop| {
            record_released(
                self.hotkeys.as_ref(),
                || self.runtime.assembly().config().hotkeys(),
                || capture_keys(self.platform, none, stop, CAPTURE_TIMEOUT),
            )
        })?
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;

    use super::super::hotkeys::BindingSync;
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
        assert_eq!(capture.run(|_| ()), Err(CommandError::CaptureBusy));
        capture.cancel();
        assert_eq!(worker.join().unwrap(), Ok("stopped"));
        // 끝났으면 다음 기록을 받고, 앞의 취소가 남아 있지 않다.
        assert_eq!(capture.run(|stop| stop.load(Ordering::Acquire)), Ok(false));
        // 기록 중이 아닐 때의 취소는 다음 기록에 남지 않는다.
        capture.cancel();
        assert_eq!(capture.run(|stop| stop.load(Ordering::Acquire)), Ok(false));
    }

    /// 가짜 등록기: 앱의 [`Hotkeys`] 처럼 [`BindingSync`] 로 언제 넘길지 정하고, 등록기에 넘긴 목록을 차례로 남긴다.
    #[derive(Default)]
    struct FakeRegistrations {
        sync: Mutex<BindingSync>,
        calls: Mutex<Vec<Vec<RegisteredHotkey>>>,
    }

    impl FakeRegistrations {
        fn apply(&self, sync: &mut BindingSync, bindings: Option<Vec<RegisteredHotkey>>) {
            if let Some(bindings) = bindings {
                sync.applied(bindings.clone());
                self.calls.lock().unwrap().push(bindings);
            }
        }

        /// 설정을 다시 읽었다(다른 칸 저장, 감시가 읽은 CLI 쓰기).
        fn offer(&self, bindings: Vec<RegisteredHotkey>) {
            let mut sync = self.sync.lock().unwrap();
            let offered = sync.offer(bindings, false);
            self.apply(&mut sync, offered);
        }

        /// 받아쓰기 녹음·처리가 시작되거나 끝났다.
        fn set_busy(&self, busy: bool) {
            let mut sync = self.sync.lock().unwrap();
            let pending = sync.set_busy(busy);
            self.apply(&mut sync, pending);
        }
    }

    impl Registrations for FakeRegistrations {
        fn begin_capture(&self) -> bool {
            let mut sync = self.sync.lock().unwrap();
            let release = sync.begin_capture();
            let started = release.is_some();
            self.apply(&mut sync, release);
            started
        }

        fn end_capture(&self, configured: Vec<RegisteredHotkey>) {
            let mut sync = self.sync.lock().unwrap();
            let bindings = sync.end_capture(configured);
            self.apply(&mut sync, bindings);
        }
    }

    fn calls(fake: &FakeRegistrations) -> Vec<Vec<RegisteredHotkey>> {
        fake.calls.lock().unwrap().clone()
    }

    /// 앱처럼 지금 설정의 목록을 등록해 둔 등록기.
    fn running() -> FakeRegistrations {
        let fake = FakeRegistrations::default();
        fake.sync.lock().unwrap().applied(configured());
        fake
    }

    /// 기록하는 동안 다른 칸에서 저장한 설정의 목록.
    fn changed() -> Vec<RegisteredHotkey> {
        let mut list = configured();
        list[0].keys = "f13".into();
        list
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
            Ok(Captured::Cancelled),
            Ok(Captured::TimedOut),
            Err(HotkeyError::AccessibilityNotGranted),
        ] {
            let fake = running();
            let failed = captured.is_err();
            let result = record_released(&fake, configured, || {
                // 기록하는 동안에는 이미 풀려 있다.
                assert_eq!(calls(&fake), vec![Vec::new()]);
                captured
            });
            if failed {
                assert_eq!(
                    result,
                    Err(CommandError::CaptureFailed {
                        reason: HotkeyStartFailure::Accessibility
                    })
                );
            } else {
                assert!(result.is_ok());
            }
            assert_eq!(calls(&fake), vec![Vec::new(), list.clone()]);
        }
    }

    #[test]
    fn recording_is_refused_while_dictation_is_busy() {
        let fake = running();
        fake.set_busy(true);
        let result = record_released(&fake, configured, || panic!("기록하지 않는다"));
        assert_eq!(result, Err(CommandError::DictationBusy));
        assert!(calls(&fake).is_empty());
    }

    /// 기록하는 동안 다른 칸을 저장했거나 감시가 CLI 쓰기를 읽었다. 풀어 둔 단축키를 그때 다시 등록하지 않고, 기록이
    /// 끝난 뒤(기록·취소·시간 초과·오류 모두) 마지막 목록 하나만 등록한다.
    #[test]
    fn settings_changed_while_recording_are_registered_once_after_it_ends() {
        for captured in [
            Ok(Captured::Keys("f14".into())),
            Ok(Captured::Cancelled),
            Ok(Captured::TimedOut),
            Err(HotkeyError::AccessibilityNotGranted),
        ] {
            let fake = running();
            let current = Mutex::new(configured());
            let _ = record_released(
                &fake,
                || current.lock().unwrap().clone(),
                || {
                    *current.lock().unwrap() = changed();
                    fake.offer(configured());
                    fake.offer(changed());
                    assert_eq!(calls(&fake), vec![Vec::new()], "기록 중에 다시 등록했다");
                    captured
                },
            );
            assert_eq!(calls(&fake), vec![Vec::new(), changed()]);
        }
    }

    /// 기록 중 미루기와 녹음·처리 중 미루기가 겹친다: 기록 중에 받아쓰기가 끝나도 등록하지 않고, 받아쓰기 중에 기록이
    /// 끝나면 받아쓰기가 끝난 뒤 한 번 등록한다.
    #[test]
    fn deferral_while_recording_and_while_dictating_overlap() {
        let fake = running();
        let current = Mutex::new(configured());
        let result = record_released(
            &fake,
            || current.lock().unwrap().clone(),
            || {
                fake.set_busy(true);
                *current.lock().unwrap() = changed();
                fake.offer(changed());
                fake.set_busy(false);
                assert_eq!(calls(&fake), vec![Vec::new()], "아직 기록 중이다");
                // 기록이 끝날 때 다시 받아쓰는 중이다.
                fake.set_busy(true);
                Ok(Captured::TimedOut)
            },
        );
        assert_eq!(result, Ok(RecordedHotkey::TimedOut));
        assert_eq!(
            calls(&fake),
            vec![Vec::new()],
            "받아쓰는 중에 다시 등록했다"
        );
        fake.set_busy(false);
        assert_eq!(calls(&fake), vec![Vec::new(), changed()]);
        fake.set_busy(false);
        assert_eq!(calls(&fake).len(), 2);
    }

    /// 기록이 도중에 패닉해도 단축키를 풀린 채로 두지 않는다.
    #[test]
    fn hotkeys_are_registered_again_even_if_the_capture_panics() {
        let fake = running();
        let capture = KeyCapture::default();
        // 앱(`Services::record_hotkey`)과 같이 `KeyCapture::run` 안에서 기록한다.
        let record = |captured: fn() -> Result<Captured, HotkeyError>| {
            capture.run(|_| record_released(&fake, configured, captured))
        };
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            record(|| panic!("기록기 고장"))
        }));
        assert!(panicked.is_err());
        assert_eq!(calls(&fake), vec![Vec::new(), configured()]);
        // 다음 기록도 받는다: 「이미 기록하는 중」으로 거부되지 않고 다시 풀었다가 등록한다.
        assert_eq!(
            record(|| Ok(Captured::Cancelled)),
            Ok(Ok(RecordedHotkey::Cancelled))
        );
        assert_eq!(
            calls(&fake),
            vec![Vec::new(), configured(), Vec::new(), configured()]
        );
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
        // 「없음」(기록 중 Delete, D-68). 화면이 `no_hotkey` 로 저장한다.
        assert_eq!(
            serde_json::to_value(RecordedHotkey::from(Captured::None)).unwrap(),
            serde_json::json!({ "kind": "none" })
        );
    }
}
