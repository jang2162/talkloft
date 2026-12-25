//! macOS Secure Input 대체 등록(text-insertion.md 「권한과 Secure Input」).
//!
//! 비밀번호 칸 등이 Secure Event Input 을 켜면 handy-keys 이벤트 탭에 일반 키 조합이 오지 않는다. 3초 넘게 켜져
//! 있으면 platform [`SecureInputFallback`] 이 고른 단축키를 Tauri global-shortcut(Carbon) 으로 한 번 더 등록하고,
//! 그 경로로 들어온 눌림·뗌은 [`Hotkeys::inject`](super::hotkeys::Hotkeys::inject) 로 같은 상태 기계에 넣는다.
//! 수정 키 단독·마우스 단축키는 영향이 없어 등록하지 않는다. 대체 등록하지 못했거나 좌우 구분이 사라진 단축키가
//! 있으면 그동안 트레이에 한 줄로 보인다([`SecureInputStatus::tray_warning`]). 준비 상태의 「할 일」로는 세지 않는다 —
//! 비밀번호 칸에 들어갈 때마다 「준비됨」이 깨진다.
//!
//! 대체 등록 상태는 메인 스레드에서만 고친다. 플러그인은 등록을 메인 스레드에서 하고, 다른 스레드에서 부르면 그것을
//! 기다린다. 그 사이 메인 스레드(트레이 클릭 등)가 같은 잠금을 기다리면 둘 다 멈춘다.
//!
//! Windows 에는 Secure Input 이 없다. 플러그인도 감시도 macOS 에서만 켜고, 다른 OS 에서는 아무것도 하지 않는다.

use std::sync::{Arc, Mutex};
#[cfg(target_os = "macos")]
use std::time::Instant;

use talkloft_config::{HotkeyAction, RegisteredHotkey};
use talkloft_platform::secure_input::{FallbackReport, SecureInputChange, SecureInputEvent};
use tauri::AppHandle;

use super::hotkeys::action_name;
use super::lock;

/// 트레이에 보일 Secure Input 상태. 감시 이벤트와 대체 등록 결과로 고친다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SecureInputStatus {
    /// 3초 넘게 켜져 있다(platform `SUSTAIN_THRESHOLD`). 그 전에는 잠깐 켜진 것으로 본다.
    sustained: bool,
    /// Secure Input 을 쥔 프로세스 이름(추정). 트레이에만 보이고 로그에는 남기지 않는다.
    holder: Option<String>,
    report: FallbackReport,
}

impl SecureInputStatus {
    pub fn on_event(&mut self, event: &SecureInputEvent) {
        match event.change {
            SecureInputChange::Enabled | SecureInputChange::HolderChanged => {
                self.holder = event.culprit.as_ref().map(|c| c.name.clone());
            }
            SecureInputChange::Disabled => self.holder = None,
            SecureInputChange::BecameSustained => self.sustained = true,
            SecureInputChange::SustainEnded => self.sustained = false,
        }
    }

    pub fn set_report(&mut self, report: FallbackReport) {
        self.report = report;
    }

    /// Secure Input 이 이어지는 동안 사용자에게 영향이 있을 때만 한 줄을 낸다.
    pub fn tray_warning(&self, lang: crate::ui_language::Lang) -> Option<String> {
        use crate::ui_language::{secure_input_degraded, secure_input_on, secure_input_uncovered};
        if !self.sustained || !self.report.warning_active() {
            return None;
        }
        let names = |actions: &[HotkeyAction]| {
            actions
                .iter()
                .map(action_name)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut parts = Vec::new();
        if !self.report.uncovered.is_empty() {
            parts.push(secure_input_uncovered(&names(&self.report.uncovered), lang));
        }
        if !self.report.degraded.is_empty() {
            parts.push(secure_input_degraded(&names(&self.report.degraded), lang));
        }
        let holder = self
            .holder
            .as_ref()
            .map(|name| format!(" ({name})"))
            .unwrap_or_default();
        Some(secure_input_on(&holder, &parts.join(" · "), lang))
    }
}

/// 앱이 쓰는 입구. macOS 가 아니면 아무것도 하지 않는다.
pub struct SecureInput {
    status: Arc<Mutex<SecureInputStatus>>,
    #[cfg(target_os = "macos")]
    driver: mac::Driver,
}

impl SecureInput {
    pub fn new(app: &AppHandle) -> Arc<Self> {
        let status = Arc::new(Mutex::new(SecureInputStatus::default()));
        #[cfg(not(target_os = "macos"))]
        let _ = app;
        Arc::new(Self {
            #[cfg(target_os = "macos")]
            driver: mac::Driver::new(app, Arc::clone(&status)),
            status,
        })
    }

    /// 감시를 시작한다. 한 번만 부른다.
    pub fn start_monitor(&self) {
        #[cfg(target_os = "macos")]
        self.driver.start_monitor();
    }

    /// handy-keys 에 넘긴 것과 같은 목록. 녹음 중 미룬 목록이면 미룬 뒤에 넘긴다(`BindingSync`).
    pub fn set_bindings(&self, bindings: Vec<RegisteredHotkey>) {
        #[cfg(target_os = "macos")]
        self.driver
            .update(move |fallback, _| fallback.set_bindings(bindings, Instant::now()));
        #[cfg(not(target_os = "macos"))]
        let _ = bindings;
    }

    /// 바쁠 때만 쓰는 키를 대체 등록한다(handy-keys 쪽과 같은 때, 같은 단계 — D-59).
    pub fn set_busy(&self, busy: talkloft_platform::HotkeyBusy) {
        #[cfg(target_os = "macos")]
        self.driver
            .update(move |fallback, _| fallback.set_busy(busy, Instant::now()));
        #[cfg(not(target_os = "macos"))]
        let _ = busy;
    }

    pub fn tray_warning(&self, lang: crate::ui_language::Lang) -> Option<String> {
        lock(&self.status).tray_warning(lang)
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::sync::{Arc, Mutex, Weak};
    use std::time::Instant;

    use handy_keys::{Hotkey, Key, Modifiers as HandyModifiers};
    use talkloft_config::Platform;
    use talkloft_platform::KeyEdge;
    use talkloft_platform::secure_input::{
        FallbackRegistrar, SecureInputChange, SecureInputFallback, SecureInputMonitor,
        ShadowBinding,
    };
    use tauri::{AppHandle, Manager};
    use tauri_plugin_global_shortcut::{
        Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState,
    };

    use super::SecureInputStatus;
    use crate::shell::{Shell, lock};

    type Fallback = SecureInputFallback<TauriShortcuts>;

    pub(super) struct Driver {
        app: AppHandle,
        fallback: Arc<Mutex<Fallback>>,
        status: Arc<Mutex<SecureInputStatus>>,
        monitor: Mutex<Option<SecureInputMonitor>>,
    }

    impl Driver {
        pub(super) fn new(app: &AppHandle, status: Arc<Mutex<SecureInputStatus>>) -> Self {
            let status_for_registrar = Arc::clone(&status);
            let fallback = Arc::new_cyclic(|me| {
                Mutex::new(SecureInputFallback::new(
                    TauriShortcuts {
                        app: app.clone(),
                        fallback: me.clone(),
                        status: Arc::clone(&status_for_registrar),
                    },
                    Platform::MacOs,
                ))
            });
            Self {
                app: app.clone(),
                fallback,
                status,
                monitor: Mutex::new(None),
            }
        }

        pub(super) fn start_monitor(&self) {
            let mut monitor = lock(&self.monitor);
            if monitor.is_some() {
                return;
            }
            let (app, fallback, status) = (
                self.app.clone(),
                Arc::clone(&self.fallback),
                Arc::clone(&self.status),
            );
            match SecureInputMonitor::start(move |event| {
                update(&app, &fallback, &status, move |fallback, status| {
                    status.on_event(&event);
                    match event.change {
                        SecureInputChange::BecameSustained => {
                            fallback.set_sustained(true, Instant::now());
                        }
                        SecureInputChange::SustainEnded => {
                            fallback.set_sustained(false, Instant::now());
                        }
                        SecureInputChange::Enabled
                        | SecureInputChange::Disabled
                        | SecureInputChange::HolderChanged => {}
                    }
                });
            }) {
                Ok(started) => *monitor = Some(started),
                // 일반 조합 단축키는 Secure Input 이 켜지면 대체 경로 없이 멈춘다. 수정 키 단독 단축키는 그대로다.
                Err(error) => tracing::warn!(%error, "secure input monitor not started"),
            }
        }

        pub(super) fn update(
            &self,
            change: impl FnOnce(&mut Fallback, &mut SecureInputStatus) + Send + 'static,
        ) {
            update(&self.app, &self.fallback, &self.status, change);
        }
    }

    /// 메인 스레드에서 대체 등록을 고치고, 바뀐 결과를 트레이에 알린다. 기다리지 않는다 — 보낸 순서대로 돈다.
    fn update(
        app: &AppHandle,
        fallback: &Arc<Mutex<Fallback>>,
        status: &Arc<Mutex<SecureInputStatus>>,
        change: impl FnOnce(&mut Fallback, &mut SecureInputStatus) + Send + 'static,
    ) {
        let app = app.clone();
        let on_main: OnMain = Arc::new(move |change| {
            let task_app = app.clone();
            let task = move || {
                change();
                // 준비 상태 계산은 메인 스레드 밖에서 한다.
                tauri::async_runtime::spawn_blocking(move || crate::shell::refresh(&task_app));
            };
            if let Err(error) = app.run_on_main_thread(task) {
                tracing::warn!(%error, "secure input fallback not updated");
            }
        });
        change_fallback(&on_main, fallback, status, Box::new(change));
    }

    /// 일 하나를 메인 스레드에 맡긴다.
    type OnMain = Arc<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync>;

    type Change<R> = Box<dyn FnOnce(&mut SecureInputFallback<R>, &mut SecureInputStatus) + Send>;

    /// 대체 등록을 고치고, 뗌을 기다리며 남긴 등록이 있으면 그 한도에 내리도록 시계를 건다. 감시 스레드의 주기에 기대지
    /// 않는다 — 그쪽은 상태가 바뀔 때만 알리므로 Secure Input 이 풀린 뒤에는 더 부르지 않는다.
    fn change_fallback<R: FallbackRegistrar + Send + 'static>(
        on_main: &OnMain,
        fallback: &Arc<Mutex<SecureInputFallback<R>>>,
        status: &Arc<Mutex<SecureInputStatus>>,
        change: Change<R>,
    ) {
        let (again, fallback, status) = (
            Arc::clone(on_main),
            Arc::clone(fallback),
            Arc::clone(status),
        );
        on_main(Box::new(move || {
            let due = {
                let mut fallback = lock(&fallback);
                let mut status = lock(&status);
                change(&mut fallback, &mut status);
                status.set_report(fallback.report().clone());
                fallback.sweep_due()
            };
            if let Some(due) = due {
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep_until(due.into()).await;
                    let sweep: Change<R> = Box::new(|fallback, _| fallback.sweep(Instant::now()));
                    change_fallback(&again, &fallback, &status, sweep);
                });
            }
        }));
    }

    /// 지금 도는 메인 스레드 콜백이 끝난 뒤에 돈다. 메인 스레드에서 `run_on_main_thread` 는 그 자리에서 돌기 때문이다.
    fn after_callback(app: &AppHandle, task: impl FnOnce() + Send + 'static) {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if let Err(error) = app.run_on_main_thread(task) {
                tracing::warn!(%error, "secure input task not scheduled");
            }
        });
    }

    pub(super) struct TauriShortcuts {
        app: AppHandle,
        /// 등록기는 대체 등록 상태 안에 있다. 핸들러가 상태를 고칠 때 쓴다.
        fallback: Weak<Mutex<Fallback>>,
        status: Arc<Mutex<SecureInputStatus>>,
    }

    impl FallbackRegistrar for TauriShortcuts {
        fn register(&mut self, shadow: &ShadowBinding) -> Result<(), String> {
            let shortcut = shortcut_of(&shadow.hotkey)?;
            let (shadow, fallback, status) = (
                shadow.clone(),
                self.fallback.clone(),
                Arc::clone(&self.status),
            );
            self.app
                .global_shortcut()
                .on_shortcut(shortcut, move |app, _, event| {
                    on_shadow_event(app, &fallback, &status, &shadow, event.state);
                })
                .map_err(|e| e.to_string())
        }

        fn unregister(&mut self, shadow: &ShadowBinding) -> Result<(), String> {
            self.app
                .global_shortcut()
                .unregister(shortcut_of(&shadow.hotkey)?)
                .map_err(|e| e.to_string())
        }
    }

    /// Carbon 이 알린 눌림·뗌. 메인 스레드에서 돈다.
    fn on_shadow_event(
        app: &AppHandle,
        fallback: &Weak<Mutex<Fallback>>,
        status: &Arc<Mutex<SecureInputStatus>>,
        shadow: &ShadowBinding,
        state: ShortcutState,
    ) {
        let at = Instant::now();
        let edge = match state {
            ShortcutState::Pressed => KeyEdge::Pressed,
            ShortcutState::Released => KeyEdge::Released,
        };
        if let Ok(services) = app.state::<Shell>().services() {
            services.hotkeys.inject(shadow.action.clone(), edge, at);
        }
        let Some(fallback) = fallback.upgrade() else {
            return;
        };
        // 누름은 바로 적는다. 뒤로 미루면 그 사이 Secure Input 이 꺼져 등록을 내리고, 뗌이 어디에도 오지 않는다.
        if edge == KeyEdge::Pressed
            && let Ok(mut fallback) = fallback.try_lock()
        {
            fallback.note_edge(shadow, edge, at);
            return;
        }
        // 뗌은 등록을 내릴 수 있어 이 콜백이 끝난 뒤에 적는다 — 알리는 중인 단축키를 그 안에서 내리지 않는다.
        let (task_app, status, shadow) = (app.clone(), Arc::clone(status), shadow.clone());
        after_callback(app, move || {
            update(&task_app, &fallback, &status, move |fallback, _| {
                fallback.note_edge(&shadow, edge, at);
            });
        });
    }

    /// Carbon 으로 등록할 단축키. platform 이 좌우 수정 키를 이미 넓혔다(`ShadowBinding::hotkey`).
    pub(super) fn shortcut_of(hotkey: &Hotkey) -> Result<Shortcut, String> {
        let Some(key) = hotkey.key else {
            return Err("수정 키 단독 단축키는 대체 등록하지 않습니다".into());
        };
        let code =
            code_of(key).ok_or_else(|| format!("{key}는 Carbon 단축키로 등록할 수 없습니다"))?;
        let mut modifiers = Modifiers::empty();
        for (group, modifier) in [
            (HandyModifiers::CTRL, Modifiers::CONTROL),
            (HandyModifiers::OPT, Modifiers::ALT),
            (HandyModifiers::SHIFT, Modifiers::SHIFT),
            (HandyModifiers::CMD, Modifiers::SUPER),
        ] {
            if hotkey.modifiers.intersects(group) {
                modifiers |= modifier;
            }
        }
        Ok(Shortcut::new(
            (!modifiers.is_empty()).then_some(modifiers),
            code,
        ))
    }

    /// global-hotkey 가 macOS 에서 Carbon 으로 등록하는 키만 옮긴다(`key_to_scancode`). 미디어 키는 Carbon 이 아니라
    /// 이벤트 탭으로 받아 Secure Input 에 같이 막히므로 옮기지 않는다.
    fn code_of(key: Key) -> Option<Code> {
        Some(match key {
            Key::A => Code::KeyA,
            Key::B => Code::KeyB,
            Key::C => Code::KeyC,
            Key::D => Code::KeyD,
            Key::E => Code::KeyE,
            Key::F => Code::KeyF,
            Key::G => Code::KeyG,
            Key::H => Code::KeyH,
            Key::I => Code::KeyI,
            Key::J => Code::KeyJ,
            Key::K => Code::KeyK,
            Key::L => Code::KeyL,
            Key::M => Code::KeyM,
            Key::N => Code::KeyN,
            Key::O => Code::KeyO,
            Key::P => Code::KeyP,
            Key::Q => Code::KeyQ,
            Key::R => Code::KeyR,
            Key::S => Code::KeyS,
            Key::T => Code::KeyT,
            Key::U => Code::KeyU,
            Key::V => Code::KeyV,
            Key::W => Code::KeyW,
            Key::X => Code::KeyX,
            Key::Y => Code::KeyY,
            Key::Z => Code::KeyZ,
            Key::Num0 => Code::Digit0,
            Key::Num1 => Code::Digit1,
            Key::Num2 => Code::Digit2,
            Key::Num3 => Code::Digit3,
            Key::Num4 => Code::Digit4,
            Key::Num5 => Code::Digit5,
            Key::Num6 => Code::Digit6,
            Key::Num7 => Code::Digit7,
            Key::Num8 => Code::Digit8,
            Key::Num9 => Code::Digit9,
            Key::F1 => Code::F1,
            Key::F2 => Code::F2,
            Key::F3 => Code::F3,
            Key::F4 => Code::F4,
            Key::F5 => Code::F5,
            Key::F6 => Code::F6,
            Key::F7 => Code::F7,
            Key::F8 => Code::F8,
            Key::F9 => Code::F9,
            Key::F10 => Code::F10,
            Key::F11 => Code::F11,
            Key::F12 => Code::F12,
            Key::F13 => Code::F13,
            Key::F14 => Code::F14,
            Key::F15 => Code::F15,
            Key::F16 => Code::F16,
            Key::F17 => Code::F17,
            Key::F18 => Code::F18,
            Key::F19 => Code::F19,
            Key::F20 => Code::F20,
            Key::Space => Code::Space,
            Key::Return => Code::Enter,
            Key::Tab => Code::Tab,
            Key::Escape => Code::Escape,
            // macOS 의 Delete 는 PC 의 Backspace 자리, ForwardDelete 가 Delete 다(handy-keys `keycode.rs`).
            Key::Delete => Code::Backspace,
            Key::ForwardDelete => Code::Delete,
            // macOS 에는 Insert 가 없고 Help 키 코드(0x72)로 온다. global-hotkey 의 Insert 도 0x72 다.
            Key::Insert => Code::Insert,
            Key::Home => Code::Home,
            Key::End => Code::End,
            Key::PageUp => Code::PageUp,
            Key::PageDown => Code::PageDown,
            Key::LeftArrow => Code::ArrowLeft,
            Key::RightArrow => Code::ArrowRight,
            Key::UpArrow => Code::ArrowUp,
            Key::DownArrow => Code::ArrowDown,
            Key::Minus => Code::Minus,
            Key::Equal => Code::Equal,
            Key::LeftBracket => Code::BracketLeft,
            Key::RightBracket => Code::BracketRight,
            Key::Backslash => Code::Backslash,
            Key::Semicolon => Code::Semicolon,
            Key::Quote => Code::Quote,
            Key::Comma => Code::Comma,
            Key::Period => Code::Period,
            Key::Slash => Code::Slash,
            Key::Grave => Code::Backquote,
            Key::Keypad0 => Code::Numpad0,
            Key::Keypad1 => Code::Numpad1,
            Key::Keypad2 => Code::Numpad2,
            Key::Keypad3 => Code::Numpad3,
            Key::Keypad4 => Code::Numpad4,
            Key::Keypad5 => Code::Numpad5,
            Key::Keypad6 => Code::Numpad6,
            Key::Keypad7 => Code::Numpad7,
            Key::Keypad8 => Code::Numpad8,
            Key::Keypad9 => Code::Numpad9,
            Key::KeypadDecimal => Code::NumpadDecimal,
            Key::KeypadMultiply => Code::NumpadMultiply,
            Key::KeypadPlus => Code::NumpadAdd,
            Key::KeypadDivide => Code::NumpadDivide,
            Key::KeypadEnter => Code::NumpadEnter,
            Key::KeypadMinus => Code::NumpadSubtract,
            Key::KeypadEquals => Code::NumpadEqual,
            Key::CapsLock => Code::CapsLock,
            Key::PrintScreen => Code::PrintScreen,
            _ => return None,
        })
    }

    #[cfg(test)]
    mod tests {
        use std::time::Duration;

        use talkloft_config::{
            FileKind, HotkeyAction, HotkeyMode, HotkeyOrigin, KeyPath, RegisteredHotkey,
        };
        use talkloft_platform::HotkeyBusy;
        use talkloft_platform::hotkey::HELD_KEY_LIMIT;

        use super::*;

        fn hotkey(modifiers: HandyModifiers, key: Key) -> Hotkey {
            Hotkey::new(modifiers, key).unwrap()
        }

        #[derive(Default)]
        struct FakeCarbon {
            live: Vec<ShadowBinding>,
        }

        impl FallbackRegistrar for FakeCarbon {
            fn register(&mut self, shadow: &ShadowBinding) -> Result<(), String> {
                self.live.push(shadow.clone());
                Ok(())
            }

            fn unregister(&mut self, shadow: &ShadowBinding) -> Result<(), String> {
                self.live.retain(|s| s != shadow);
                Ok(())
            }
        }

        /// 누른 `Enter` 의 뗌을 잃고 Secure Input 도 이미 풀려 더 올 이벤트가 없어도, 앱이 건 시계가 2초 뒤에 내린다.
        #[tokio::test]
        async fn a_held_key_is_dropped_without_any_further_event() {
            let on_main: OnMain = Arc::new(|task| task());
            let fallback = Arc::new(Mutex::new(SecureInputFallback::new(
                FakeCarbon::default(),
                Platform::MacOs,
            )));
            let status = Arc::new(Mutex::new(SecureInputStatus::default()));
            let live = || lock(&fallback).registrar().live.clone();
            change_fallback(
                &on_main,
                &fallback,
                &status,
                Box::new(|fallback, _| {
                    let now = Instant::now();
                    let enter = RegisteredHotkey {
                        action: HotkeyAction::Finish,
                        keys: "enter".into(),
                        mode: HotkeyMode::Hybrid,
                        origin: HotkeyOrigin {
                            file: FileKind::Config,
                            path: KeyPath::root().key("hotkeys").key("finish_recording"),
                        },
                    };
                    fallback.set_bindings(vec![enter], now);
                    fallback.set_sustained(true, now);
                    fallback.set_busy(HotkeyBusy::Recording, now);
                }),
            );
            let shadow = live()[0].clone();
            lock(&fallback).note_edge(&shadow, KeyEdge::Pressed, Instant::now());

            let ended = Instant::now();
            change_fallback(
                &on_main,
                &fallback,
                &status,
                Box::new(|fallback, _| {
                    fallback.set_busy(HotkeyBusy::CancelOnly, Instant::now());
                    fallback.set_sustained(false, Instant::now());
                }),
            );
            assert_eq!(live(), [shadow], "눌린 동안은 남긴다");
            while !live().is_empty() {
                assert!(
                    ended.elapsed() < HELD_KEY_LIMIT + Duration::from_secs(3),
                    "Enter 가 막힌 채 남았다"
                );
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            assert!(ended.elapsed() >= HELD_KEY_LIMIT);
        }

        #[test]
        fn widened_modifiers_and_keys_map_to_a_carbon_shortcut() {
            assert_eq!(
                shortcut_of(&hotkey(
                    HandyModifiers::CTRL | HandyModifiers::OPT,
                    Key::Space
                )),
                Ok(Shortcut::new(
                    Some(Modifiers::CONTROL | Modifiers::ALT),
                    Code::Space
                ))
            );
            assert_eq!(
                shortcut_of(&hotkey(
                    HandyModifiers::CMD | HandyModifiers::SHIFT,
                    Key::Delete
                )),
                Ok(Shortcut::new(
                    Some(Modifiers::SUPER | Modifiers::SHIFT),
                    Code::Backspace
                ))
            );
            assert_eq!(
                shortcut_of(&hotkey(HandyModifiers::empty(), Key::Escape)),
                Ok(Shortcut::new(None, Code::Escape))
            );
        }

        #[test]
        fn keys_carbon_cannot_take_are_refused() {
            // 미디어 키는 이벤트 탭으로 받는다. 대체 등록했다고 보고하면 Secure Input 중에 「덮였다」고 거짓말한다.
            assert!(shortcut_of(&hotkey(HandyModifiers::empty(), Key::PlayPause)).is_err());
            assert!(shortcut_of(&hotkey(HandyModifiers::CMD, Key::Section)).is_err());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use talkloft_platform::secure_input::{Culprit, SustainTracker};

    use super::*;

    fn report(
        covered: &[HotkeyAction],
        degraded: &[HotkeyAction],
        uncovered: &[HotkeyAction],
    ) -> FallbackReport {
        FallbackReport {
            covered: covered.to_vec(),
            degraded: degraded.to_vec(),
            uncovered: uncovered.to_vec(),
        }
    }

    /// 감시 스레드처럼 1초마다 `enabled` 를 보고, 생긴 이벤트를 상태에 넣는다.
    fn observe(
        tracker: &mut SustainTracker,
        status: &mut SecureInputStatus,
        enabled: bool,
        at: Instant,
    ) {
        for change in tracker.observe(enabled, at) {
            let culprit = (change == SecureInputChange::Enabled).then(|| Culprit {
                pid: 42,
                name: "Terminal".into(),
            });
            status.on_event(&SecureInputEvent { change, culprit });
        }
    }

    #[test]
    fn the_tray_warns_only_after_three_seconds_of_secure_input() {
        let t0 = Instant::now();
        let s = |n| t0 + Duration::from_secs(n);
        let mut tracker = SustainTracker::default();
        let mut status = SecureInputStatus::default();
        // 대체 등록 결과는 이미 영향이 있다고 해 두고, 시간 조건만 본다.
        status.set_report(report(&[], &[], &[HotkeyAction::FixLast]));

        observe(&mut tracker, &mut status, true, s(0));
        assert_eq!(
            status.tray_warning(crate::ui_language::Lang::Ko),
            None,
            "켜진 순간"
        );
        observe(&mut tracker, &mut status, true, s(2));
        assert_eq!(
            status.tray_warning(crate::ui_language::Lang::Ko),
            None,
            "2초"
        );
        observe(&mut tracker, &mut status, true, s(3));
        assert_eq!(
            status.tray_warning(crate::ui_language::Lang::Ko).as_deref(),
            Some("Secure Input 켜짐 (Terminal): fix_last 동작 안 함")
        );
        // 켜진 채 다른 앱이 쥐면 이름이 따라 바뀐다.
        status.on_event(&SecureInputEvent {
            change: SecureInputChange::HolderChanged,
            culprit: Some(Culprit {
                pid: 7,
                name: "1Password".into(),
            }),
        });
        assert_eq!(
            status.tray_warning(crate::ui_language::Lang::Ko).as_deref(),
            Some("Secure Input 켜짐 (1Password): fix_last 동작 안 함")
        );
        observe(&mut tracker, &mut status, false, s(4));
        assert_eq!(
            status.tray_warning(crate::ui_language::Lang::Ko),
            None,
            "꺼지면 바로 내린다"
        );
    }

    #[test]
    fn the_tray_warns_only_when_a_binding_is_affected() {
        let mut status = SecureInputStatus::default();
        status.on_event(&SecureInputEvent {
            change: SecureInputChange::BecameSustained,
            culprit: None,
        });
        // 수정 키 단독(기본 녹음 키)만 있거나 모두 그대로 덮였으면 알릴 것이 없다.
        status.set_report(FallbackReport::default());
        assert_eq!(status.tray_warning(crate::ui_language::Lang::Ko), None);
        status.set_report(report(&[HotkeyAction::PasteLast], &[], &[]));
        assert_eq!(status.tray_warning(crate::ui_language::Lang::Ko), None);

        status.set_report(report(
            &[HotkeyAction::PasteLast],
            &[HotkeyAction::Profile("en".into())],
            &[HotkeyAction::FixLast, HotkeyAction::Cancel],
        ));
        assert_eq!(
            status.tray_warning(crate::ui_language::Lang::Ko).as_deref(),
            Some("Secure Input 켜짐: fix_last, cancel 동작 안 함 · profile:en 좌우 구분 없음")
        );
        // 화면 언어가 영어면 같은 줄을 영어로(D-70). 동작 이름은 설정 키 그대로다.
        assert_eq!(
            status.tray_warning(crate::ui_language::Lang::En).as_deref(),
            Some(
                "Secure Input on: fix_last, cancel not working · profile:en can't tell left from right"
            )
        );
    }
}
