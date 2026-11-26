//! 누른 키를 그대로 기록해 설정 표기(`right_option`, `ctrl+alt+space`)로 돌려준다(onboarding.md 「단축키 연습」,
//! config.md 「1단계 설정 화면」의 녹음 단축키 칸). handy-keys `KeyboardListener`(차단하지 않는 감시)를 쓴다.
//!
//! 수정 키가 아닌 키를 누르는 순간 그때 누른 수정 키와 함께 끝난다. 수정 키만 누르면 모두 뗀 순간 그동안 함께 누른 것으로
//! 끝난다. 수정 키 하나만 눌렀으면 좌우를 살린다(`right_option` — 왼쪽 Option 은 글자 입력에 그대로 쓰도록). 둘 이상이면
//! 좌우를 가리지 않는다. 수정 키 없는 Escape 는 취소이고, 수정 키 없는 Delete(그 OS 의 Delete 키,
//! [`ComboBuilder::is_delete`])는 「없음」이다(「없음」이 없는 칸이면 무시한다, D-68). 마우스 왼쪽·오른쪽 단추는
//! 무시한다 — 화면의 「그만두기」를 누르는 클릭이나 메뉴를 여는 클릭이 단축키로 기록되면 안 된다. 가운데·옆 단추는 기록한다(hotkeys-profiles.md
//! 「단축키 종류」의 마우스 버튼).
//!
//! 기록기는 어떤 키든 기록한다(`cancel` 의 `escape` 처럼 수정 키 없는 키를 쓰는 동작도 있다). 늘 등록되는 단축키로
//! 받는지는 [`record_key_refusal`] 이 정하고, 저장하는 쪽이 부른다.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use handy_keys::{Hotkey, Key, KeyEvent, KeyboardListener, Modifiers};
use talkloft_config::Platform;

use super::keys::parse_keys;
use super::service::HotkeyError;

/// 기록 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Captured {
    /// 설정 표기.
    Keys(String),
    /// 「없음」(기록 중 수정 키 없는 `Delete`, D-68). 「없음」을 받는 기록에서만 온다.
    None,
    /// Escape 를 눌렀거나 부른 쪽이 멈췄다.
    Cancelled,
    TimedOut,
}

/// 받은 키 이벤트로 조합을 만든다. 운영체제 없이 시험한다.
#[derive(Debug)]
pub(crate) struct ComboBuilder {
    /// 지금 누른 것 중 하나라도 있는 동안 함께 누른 수정 키(좌우 구분).
    peak: Modifiers,
    /// 수정 키 없는 `Delete` 를 「없음」으로 받는가. 아니면(녹음 단축키) 무시하고 기록을 이어 간다.
    none: bool,
    /// 어느 키가 그 OS 의 `Delete` 인가([`ComboBuilder::is_delete`]).
    platform: Platform,
}

/// [`ComboBuilder::on_event`] 의 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ComboStep {
    Pending,
    Done(Hotkey),
    /// 「없음」.
    None,
    Cancelled,
}

const GROUPS: [Modifiers; 4] = [
    Modifiers::CTRL,
    Modifiers::OPT,
    Modifiers::SHIFT,
    Modifiers::CMD,
];

impl Default for ComboBuilder {
    fn default() -> Self {
        Self::new(false, Platform::MacOs)
    }
}

impl ComboBuilder {
    pub(crate) fn new(none: bool, platform: Platform) -> Self {
        Self {
            peak: Modifiers::empty(),
            none,
            platform,
        }
    }

    /// 그 OS 에서 Delete 라고 적힌 키(D-68 「없음」). handy-keys 는 macOS delete 키(백스페이스 자리)와 Windows
    /// Backspace 를 `Key::Delete`, macOS 앞으로 지우기와 Windows Delete 를 `Key::ForwardDelete` 로 준다. macOS 는 두
    /// 키 모두 「delete」라고 적혀 있고, Windows Backspace 는 Delete 가 아니다.
    fn is_delete(&self, key: Key) -> bool {
        match self.platform {
            Platform::MacOs => matches!(key, Key::Delete | Key::ForwardDelete),
            Platform::Windows => matches!(key, Key::ForwardDelete),
            // Android 에는 전역 단축키가 없어 기록할 일이 없다(D-72). 이 크레이트는 Android 로 빌드하지 않는다.
            Platform::Android => false,
        }
    }

    pub(crate) fn on_event(&mut self, event: &KeyEvent) -> ComboStep {
        match event.key {
            Some(key) if is_mouse(key) => ComboStep::Pending,
            Some(_) if !event.is_key_down => ComboStep::Pending,
            Some(Key::Escape) if event.modifiers.is_empty() => ComboStep::Cancelled,
            // `Delete` 단독은 단축키로 기록하지 않는다(D-68). 「없음」이 없는 칸이면 기록을 이어 간다.
            Some(key) if event.modifiers.is_empty() && self.is_delete(key) => {
                if self.none {
                    ComboStep::None
                } else {
                    ComboStep::Pending
                }
            }
            Some(key) => match Hotkey::new(either_side(event.modifiers), key) {
                Ok(hotkey) => ComboStep::Done(hotkey),
                Err(_) => ComboStep::Pending,
            },
            None => {
                if event.is_key_down {
                    self.peak |= event.modifiers;
                    return ComboStep::Pending;
                }
                if !event.modifiers.is_empty() || self.peak.is_empty() {
                    return ComboStep::Pending;
                }
                let peak = std::mem::replace(&mut self.peak, Modifiers::empty());
                let modifiers = if peak.bits().count_ones() == 1 {
                    peak
                } else {
                    either_side(peak)
                };
                Hotkey::new(modifiers, None).map_or(ComboStep::Pending, ComboStep::Done)
            }
        }
    }
}

/// 기록하지 않는 단추. 화면을 누르고 메뉴를 여는 데 쓴다.
fn is_mouse(key: Key) -> bool {
    matches!(key, Key::MouseLeft | Key::MouseRight)
}

/// `cancel` 을 뺀 늘 등록되는 단축키로 받지 않으면 그 이유(D-36). 판정은 설정 검증과 같은
/// `talkloft_config::hotkey::typing_key_refusal` 한 곳에 있고, 여기서는 누른 키를 설정 표기로 옮겨 그것을 부른다.
/// 판정에 OS 는 상관없어 표기는 macOS 이름으로 만든다(`fn` 이 살아 있는 쪽).
pub fn record_key_refusal(hotkey: &Hotkey) -> Option<&'static str> {
    talkloft_config::hotkey::typing_key_refusal(&to_config_notation(hotkey, Platform::MacOs))
}

/// 좌우 중 하나만 눌렀어도 그 수정 키(좌우 모두)로 본다. `FN` 은 그대로.
fn either_side(modifiers: Modifiers) -> Modifiers {
    GROUPS
        .iter()
        .filter(|group| modifiers.intersects(**group))
        .fold(modifiers & Modifiers::FN, |acc, group| acc | *group)
}

/// handy-keys `Hotkey` 를 설정 표기로 옮긴다([`super::keys::to_handy_notation`] 의 반대). 수정 키 이름은 그 OS 의
/// 이름(macOS `option`·`cmd`, Windows `alt`·`win`)이고, 좌우는 앞에 쓴다(`right_option`).
pub fn to_config_notation(hotkey: &Hotkey, platform: Platform) -> String {
    let mac = platform == Platform::MacOs;
    let names = [
        (
            Modifiers::CTRL,
            Modifiers::CTRL_LEFT,
            Modifiers::CTRL_RIGHT,
            "ctrl",
        ),
        (
            Modifiers::OPT,
            Modifiers::OPT_LEFT,
            Modifiers::OPT_RIGHT,
            if mac { "option" } else { "alt" },
        ),
        (
            Modifiers::SHIFT,
            Modifiers::SHIFT_LEFT,
            Modifiers::SHIFT_RIGHT,
            "shift",
        ),
        (
            Modifiers::CMD,
            Modifiers::CMD_LEFT,
            Modifiers::CMD_RIGHT,
            if mac { "cmd" } else { "win" },
        ),
    ];
    let m = hotkey.modifiers;
    let mut parts: Vec<String> = Vec::new();
    for (both, left, right, name) in names {
        if m.contains(both) {
            parts.push(name.to_owned());
        } else if m.contains(left) {
            parts.push(format!("left_{name}"));
        } else if m.contains(right) {
            parts.push(format!("right_{name}"));
        }
    }
    if m.contains(Modifiers::FN) {
        parts.push("fn".to_owned());
    }
    if let Some(key) = hotkey.key {
        parts.push(key.to_string().to_lowercase());
    }
    parts.join("+")
}

/// 키를 하나 기록한다. `none` 이면 수정 키 없는 `Delete` 가 [`Captured::None`] 이고, 아니면 무시한다. `stop` 이
/// 켜지거나 `timeout` 이 지나면 멈춘다. 기록한 조합은 설정 표기로 바꾼 뒤 다시 읽어 같은 조합인지 확인한다 —
/// 설정에 쓴 표기를 단축키 등록이 다르게 읽으면 「저장은 됐는데 안 눌리는」 단축키가 된다.
///
/// macOS 는 접근성 권한이 있어야 한다. 차단하지 않는 감시라 누른 키는 앞에 있는 앱에도 그대로 간다.
pub fn capture_keys(
    platform: Platform,
    none: bool,
    stop: &AtomicBool,
    timeout: Duration,
) -> Result<Captured, HotkeyError> {
    let listener = KeyboardListener::new().map_err(|e| match e {
        handy_keys::Error::AccessibilityNotGranted => HotkeyError::AccessibilityNotGranted,
        e => HotkeyError::Start(e.to_string()),
    })?;
    let deadline = Instant::now() + timeout;
    let mut combo = ComboBuilder::new(none, platform);
    loop {
        if stop.load(Ordering::Acquire) {
            return Ok(Captured::Cancelled);
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(Captured::TimedOut);
        }
        let wait = (deadline - now).min(Duration::from_millis(100));
        let event = match listener.recv_timeout(wait) {
            Ok(event) => event,
            Err(handy_keys::Error::Timeout) => continue,
            Err(_) => return Err(HotkeyError::Stopped),
        };
        match combo.on_event(&event) {
            ComboStep::Pending => {}
            ComboStep::None => return Ok(Captured::None),
            ComboStep::Cancelled => return Ok(Captured::Cancelled),
            ComboStep::Done(hotkey) => {
                let keys = to_config_notation(&hotkey, platform);
                return match parse_keys(&keys, platform) {
                    Ok(read) if read == hotkey => Ok(Captured::Keys(keys)),
                    _ => Err(HotkeyError::Start(format!(
                        "`{keys}` 는 단축키로 쓸 수 없는 키다"
                    ))),
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modifier(modifiers: Modifiers, changed: Modifiers, down: bool) -> KeyEvent {
        KeyEvent {
            modifiers,
            key: None,
            is_key_down: down,
            changed_modifier: Some(changed),
        }
    }

    fn key(modifiers: Modifiers, key: Key, down: bool) -> KeyEvent {
        KeyEvent {
            modifiers,
            key: Some(key),
            is_key_down: down,
            changed_modifier: None,
        }
    }

    fn run(events: &[KeyEvent]) -> ComboStep {
        let mut combo = ComboBuilder::default();
        for (i, event) in events.iter().enumerate() {
            let step = combo.on_event(event);
            if step != ComboStep::Pending {
                assert_eq!(i, events.len() - 1, "{i}번째에서 끝났다: {step:?}");
                return step;
            }
        }
        ComboStep::Pending
    }

    fn done(step: ComboStep, platform: Platform) -> String {
        match step {
            ComboStep::Done(hotkey) => to_config_notation(&hotkey, platform),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_single_modifier_keeps_its_side() {
        let r = Modifiers::OPT_RIGHT;
        let step = run(&[modifier(r, r, true), modifier(Modifiers::empty(), r, false)]);
        assert_eq!(done(step, Platform::MacOs), "right_option");
    }

    #[test]
    fn several_modifiers_end_when_all_are_released_and_ignore_sides() {
        let (c, s) = (Modifiers::CTRL_LEFT, Modifiers::SHIFT_RIGHT);
        let step = run(&[
            modifier(c, c, true),
            modifier(c | s, s, true),
            // 하나를 먼저 떼도 아직 끝나지 않는다.
            modifier(s, c, false),
            modifier(Modifiers::empty(), s, false),
        ]);
        assert_eq!(done(step, Platform::MacOs), "ctrl+shift");
    }

    #[test]
    fn a_key_ends_with_the_modifiers_held_at_that_moment() {
        let (c, a) = (Modifiers::CTRL_LEFT, Modifiers::OPT_LEFT);
        let step = run(&[
            modifier(c, c, true),
            modifier(c | a, a, true),
            key(c | a, Key::Space, true),
        ]);
        assert_eq!(done(step, Platform::Windows), "ctrl+alt+space");
        assert_eq!(
            done(
                run(&[key(Modifiers::empty(), Key::F5, true)]),
                Platform::MacOs
            ),
            "f5"
        );
    }

    #[test]
    fn escape_alone_cancels_but_a_modified_escape_is_a_combination() {
        assert_eq!(
            run(&[key(Modifiers::empty(), Key::Escape, true)]),
            ComboStep::Cancelled
        );
        let cmd = Modifiers::CMD_LEFT;
        let step = run(&[modifier(cmd, cmd, true), key(cmd, Key::Escape, true)]);
        assert_eq!(done(step, Platform::MacOs), "cmd+escape");
    }

    /// D-68: 기록 중 수정 키 없는 `Delete` 는 「없음」이다. 「Delete」는 그 OS 에서 Delete 라고 적힌 키다(handy-keys
    /// 0.3.4 매핑). macOS 는 delete 키(백스페이스 자리, `Key::Delete`)와 확장 자판의 앞으로 지우기(`Key::ForwardDelete`)
    /// 둘 다 「delete」라고 적혀 있다. Windows 는 Delete 키가 `Key::ForwardDelete` 이고 Backspace 가 `Key::Delete` 라,
    /// Backspace 는 「없음」이 아니라 지금처럼 키로 기록된다(늘 등록되는 칸은 입력 키로 거부한다).
    #[test]
    fn delete_alone_means_none_where_none_is_allowed() {
        for delete in [Key::Delete, Key::ForwardDelete] {
            let mut combo = ComboBuilder::new(true, Platform::MacOs);
            assert_eq!(
                combo.on_event(&key(Modifiers::empty(), delete, true)),
                ComboStep::None,
                "macOS {delete:?}"
            );
        }
        let mut combo = ComboBuilder::new(true, Platform::Windows);
        assert_eq!(
            combo.on_event(&key(Modifiers::empty(), Key::ForwardDelete, true)),
            ComboStep::None
        );
        let mut combo = ComboBuilder::new(true, Platform::Windows);
        let backspace = combo.on_event(&key(Modifiers::empty(), Key::Delete, true));
        assert_eq!(done(backspace, Platform::Windows), "delete");
        let cmd = Modifiers::CMD_LEFT;
        let mut combo = ComboBuilder::new(true, Platform::MacOs);
        combo.on_event(&modifier(cmd, cmd, true));
        let step = combo.on_event(&key(cmd, Key::Delete, true));
        assert_eq!(done(step, Platform::MacOs), "cmd+delete");
    }

    /// 「없음」이 없는 칸(녹음 단축키)에서는 그 OS 의 `Delete` 가 아무것도 하지 않고 기록을 이어 간다.
    #[test]
    fn delete_alone_is_ignored_where_none_is_not_allowed() {
        let mut combo = ComboBuilder::new(false, Platform::MacOs);
        for delete in [Key::Delete, Key::ForwardDelete] {
            assert_eq!(
                combo.on_event(&key(Modifiers::empty(), delete, true)),
                ComboStep::Pending,
                "macOS {delete:?}"
            );
        }
        let step = combo.on_event(&key(Modifiers::empty(), Key::F13, true));
        assert_eq!(done(step, Platform::MacOs), "f13");
        let mut combo = ComboBuilder::new(false, Platform::Windows);
        assert_eq!(
            combo.on_event(&key(Modifiers::empty(), Key::ForwardDelete, true)),
            ComboStep::Pending
        );
    }

    #[test]
    fn mouse_buttons_and_key_releases_are_ignored() {
        let mut combo = ComboBuilder::default();
        assert_eq!(
            combo.on_event(&key(Modifiers::empty(), Key::MouseLeft, true)),
            ComboStep::Pending
        );
        assert_eq!(
            combo.on_event(&key(Modifiers::empty(), Key::MouseRight, true)),
            ComboStep::Pending
        );
        assert_eq!(
            combo.on_event(&key(Modifiers::empty(), Key::A, false)),
            ComboStep::Pending
        );
        // 처음 받은 것이 수정 키를 뗀 것이면(기록을 시작할 때 누르고 있던 키) 끝내지 않는다.
        assert_eq!(
            combo.on_event(&modifier(Modifiers::empty(), Modifiers::CMD_LEFT, false)),
            ComboStep::Pending
        );
    }

    #[test]
    fn middle_and_side_mouse_buttons_are_recorded() {
        for (button, name) in [
            (Key::MouseMiddle, "mousemiddle"),
            (Key::MouseX1, "mousex1"),
            (Key::MouseX2, "mousex2"),
        ] {
            let step = run(&[key(Modifiers::empty(), button, true)]);
            let keys = done(step, Platform::MacOs);
            assert_eq!(keys, name);
            assert_eq!(
                parse_keys(&keys, Platform::MacOs).unwrap(),
                Hotkey::new(Modifiers::empty(), button).unwrap()
            );
        }
    }

    /// hotkeys-profiles.md 「단축키 종류」: 일반 조합, 수정 키 단독, 마우스 버튼. 수정 키 없는 키는 F 키만.
    #[test]
    fn record_keys_need_a_modifier_unless_they_are_function_keys_or_mouse_buttons() {
        let refused = |keys: &str| record_key_refusal(&parse_keys(keys, Platform::MacOs).unwrap());
        for ok in [
            "right_option",
            "ctrl+alt+space",
            "cmd+a",
            "fn",
            "f13",
            "f5",
            "mousemiddle",
            "mousex1",
            "left_shift",
            "shift+f13",
            "ctrl+shift+a",
            "shift+mousemiddle",
        ] {
            assert_eq!(refused(ok), None, "{ok}");
        }
        for no in [
            "a",
            "1",
            "space",
            "enter",
            "tab",
            "backspace",
            "escape",
            "mouseleft",
            "mouseright",
            // Shift 만 붙인 입력 키도 그 글자·키(대문자 `A`, `!`, 채팅 앱의 줄바꿈)를 어디서도 칠 수 없게 된다.
            "shift+a",
            "shift+1",
            "shift+space",
            "shift+enter",
            "right_shift+a",
        ] {
            assert!(refused(no).is_some(), "{no}");
        }
    }

    /// config 의 판정은 표기 문자열을, 이 함수는 handy-keys 가 읽은 `Hotkey` 를 본다. handy-keys 가 읽는 별칭
    /// (`Modifiers::parse_single`, `Key::from_str`, handy-keys 0.3.4)을 config 가 다르게 나누면 가져오기와 화면의 판정이
    /// 갈리므로, 별칭마다 원래 표기로 본 판정과 handy-keys 를 거친 판정이 같은지 본다.
    #[test]
    fn record_key_refusal_agrees_with_handy_keys_aliases() {
        let modifiers = [
            "",
            "shift",
            "shiftleft",
            "shift_left",
            "lshift",
            "shiftright",
            "shift_right",
            "rshift",
            "left_shift",
            "right_shift",
            "cmd",
            "command",
            "meta",
            "super",
            "win",
            "windows",
            "ctrl",
            "control",
            "opt",
            "option",
            "alt",
            "fn",
            "function",
            "cmdleft",
            "cmd_left",
            "lcmd",
            "commandleft",
            "command_left",
            "lcommand",
            "superleft",
            "super_left",
            "winleft",
            "win_left",
            "windowsleft",
            "windows_left",
            "metaleft",
            "meta_left",
            "ctrlleft",
            "ctrl_left",
            "lctrl",
            "controlleft",
            "control_left",
            "lcontrol",
            "optleft",
            "opt_left",
            "lopt",
            "optionleft",
            "option_left",
            "loption",
            "altleft",
            "alt_left",
            "lalt",
            "cmdright",
            "cmd_right",
            "rcmd",
            "commandright",
            "command_right",
            "rcommand",
            "superright",
            "super_right",
            "winright",
            "win_right",
            "windowsright",
            "windows_right",
            "metaright",
            "meta_right",
            "ctrlright",
            "ctrl_right",
            "rctrl",
            "controlright",
            "control_right",
            "rcontrol",
            "optright",
            "opt_right",
            "ropt",
            "optionright",
            "option_right",
            "roption",
            "altright",
            "alt_right",
            "ralt",
            "altgr",
            "left_option",
            "right_option",
            "left_cmd",
            "right_cmd",
            "left_ctrl",
            "right_alt",
            "right_win",
        ];
        let keys = [
            "",
            "a",
            "z",
            "0",
            "num9",
            "playpause",
            "stop",
            "f",
            "f1",
            "f12",
            "f24",
            "space",
            "return",
            "enter",
            "tab",
            "escape",
            "esc",
            "delete",
            "backspace",
            "forwarddelete",
            "del",
            "insert",
            "home",
            "end",
            "pageup",
            "left",
            "rightarrow",
            "up",
            "down",
            "-",
            "minus",
            "=",
            "[",
            "]",
            "\\",
            ";",
            "'",
            ",",
            ".",
            "/",
            "`",
            "grave",
            "§",
            "yen",
            "eisu",
            "kana",
            "keypad0",
            "keypadenter",
            "keypadplus",
            "capslock",
            "caps",
            "numlock",
            "printscreen",
            "menu",
            "mouseleft",
            "leftclick",
            "lmb",
            "mouse1",
            "mouseright",
            "rightclick",
            "rmb",
            "mouse2",
            "mousemiddle",
            "middleclick",
            "mmb",
            "mouse3",
            "mousex1",
            "mouse4",
            "back",
            "xbutton1",
            "mousex2",
            "mouse5",
            "forward",
            "xbutton2",
            "dictation",
            "globe",
        ];
        let mut checked = 0;
        for modifier in modifiers {
            for key in keys {
                let keys = [modifier, key]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join("+");
                let Ok(hotkey) = parse_keys(&keys, Platform::MacOs) else {
                    continue;
                };
                assert_eq!(
                    record_key_refusal(&hotkey),
                    talkloft_config::hotkey::typing_key_refusal(&keys),
                    "{keys}"
                );
                checked += 1;
            }
        }
        assert!(checked > 5000, "{checked}");
    }

    /// 설정 표기를 단축키 등록(`parse_keys`)이 같은 조합으로 읽는다.
    #[test]
    fn config_notation_reads_back_as_the_same_hotkey() {
        let cases = [
            (Modifiers::OPT_RIGHT, None, Platform::MacOs, "right_option"),
            (Modifiers::CMD_LEFT, None, Platform::MacOs, "left_cmd"),
            (Modifiers::CTRL_RIGHT, None, Platform::Windows, "right_ctrl"),
            (
                Modifiers::CTRL | Modifiers::OPT,
                Some(Key::Space),
                Platform::Windows,
                "ctrl+alt+space",
            ),
            (
                Modifiers::CMD | Modifiers::SHIFT,
                Some(Key::K),
                Platform::MacOs,
                "shift+cmd+k",
            ),
            (Modifiers::FN, None, Platform::MacOs, "fn"),
            (Modifiers::empty(), Some(Key::F13), Platform::MacOs, "f13"),
        ];
        for (modifiers, key, platform, expected) in cases {
            let hotkey = Hotkey::new(modifiers, key).unwrap();
            let keys = to_config_notation(&hotkey, platform);
            assert_eq!(keys, expected);
            assert_eq!(parse_keys(&keys, platform).unwrap(), hotkey, "{keys}");
        }
    }

    /// 사람이 직접 누르는 확인(접근성 권한 필요). 10초 안에 단축키를 눌러 본다.
    /// `cargo test -p talkloft-platform -- --ignored --nocapture records_real_keys`
    #[test]
    #[ignore = "실제 키보드 입력이 필요하다"]
    fn records_real_keys() {
        let stop = AtomicBool::new(false);
        let result = capture_keys(
            if cfg!(target_os = "macos") {
                Platform::MacOs
            } else {
                Platform::Windows
            },
            true,
            &stop,
            Duration::from_secs(10),
        );
        println!("{result:?}");
    }
}
