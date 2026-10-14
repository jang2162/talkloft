//! 등록할 단축키 목록을 받아 등록하고, 눌림·뗌을 talkloft 명령으로 바꾼다.
//!
//! 실제 등록은 [`KeyRegistrar`] 뒤에 있다. 시험은 가짜 등록기로 OS 없이 돈다.

use std::collections::HashMap;
use std::fmt::Debug;
use std::hash::Hash;
use std::time::Instant;

use handy_keys::Hotkey;
use talkloft_config::{HotkeyAction, Platform, RegisteredHotkey};

use super::keys::{parse_keys, KeysError};
use super::trigger::{KeyEdge, RecordTrigger, TriggerCommand};

/// 단축키를 OS에 등록하는 쪽. 실제 구현은 handy-keys `HotkeyManager`다.
pub trait KeyRegistrar {
    type Id: Copy + Eq + Hash + Debug;

    fn register(&mut self, hotkey: Hotkey) -> Result<Self::Id, String>;
    fn unregister(&mut self, id: Self::Id);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKind {
    /// 녹음 시작(`record`, 프로필 전용, `edit_selection`).
    Start,
    /// 녹음 종료.
    Stop,
    /// 한 번에 끝나는 동작(`cancel`, `paste_last`, `retry_last`, `fix_last`). 누를 때 낸다.
    Trigger,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyCommand {
    pub action: HotkeyAction,
    pub kind: CommandKind,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RegisterError {
    #[error(transparent)]
    Keys(#[from] KeysError),
    /// handy-keys가 거절했다(같은 키 중복 등). 설정 창·진단 정보의 「단축키 등록 결과」에 보인다.
    #[error("단축키를 등록하지 못했다: {0}")]
    Backend(String),
}

/// 단축키 하나의 등록 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistrationReport {
    pub hotkey: RegisteredHotkey,
    pub result: Result<(), RegisterError>,
}

enum Behavior {
    Record(RecordTrigger),
    Instant,
}

struct Entry {
    action: HotkeyAction,
    behavior: Behavior,
}

pub struct HotkeyRouter<R: KeyRegistrar> {
    registrar: R,
    platform: Platform,
    entries: HashMap<R::Id, Entry>,
    /// 등록할 `cancel` 단축키. 바쁠 때만 `cancel_ids`로 올라가 있다.
    cancel: Vec<(RegisteredHotkey, Hotkey)>,
    cancel_ids: Vec<R::Id>,
    busy: bool,
    /// 지금 녹음을 시작한 녹음 단축키.
    owner: Option<R::Id>,
}

fn is_recording_action(action: &HotkeyAction) -> bool {
    matches!(
        action,
        HotkeyAction::Record | HotkeyAction::Profile(_) | HotkeyAction::EditSelection
    )
}

impl<R: KeyRegistrar> HotkeyRouter<R> {
    pub fn new(registrar: R, platform: Platform) -> Self {
        Self {
            registrar,
            platform,
            entries: HashMap::new(),
            cancel: Vec::new(),
            cancel_ids: Vec::new(),
            busy: false,
            owner: None,
        }
    }

    pub fn registrar(&self) -> &R {
        &self.registrar
    }

    /// 등록된 단축키를 모두 내리고 `bindings`로 바꾼다.
    ///
    /// `cancel`은 녹음·처리 중에만 가로채므로(hotkeys-profiles.md 「전역 단축키 목록」) 여기서는
    /// 표기만 확인하고, [`set_busy`](Self::set_busy)가 켜질 때 등록한다.
    pub fn set_bindings(&mut self, bindings: Vec<RegisteredHotkey>) -> Vec<RegistrationReport> {
        for (id, _) in self.entries.drain() {
            self.registrar.unregister(id);
        }
        for id in self.cancel_ids.drain(..) {
            self.registrar.unregister(id);
        }
        self.cancel.clear();
        self.owner = None;

        let mut reports = Vec::with_capacity(bindings.len());
        for binding in bindings {
            let hotkey = match parse_keys(&binding.keys, self.platform) {
                Ok(hotkey) => hotkey,
                Err(e) => {
                    reports.push(RegistrationReport {
                        hotkey: binding,
                        result: Err(e.into()),
                    });
                    continue;
                }
            };
            if binding.action == HotkeyAction::Cancel {
                self.cancel.push((binding.clone(), hotkey));
                let result = if self.busy {
                    self.register_cancel(hotkey)
                } else {
                    Ok(())
                };
                reports.push(RegistrationReport {
                    hotkey: binding,
                    result,
                });
                continue;
            }
            let result = match self.registrar.register(hotkey) {
                Ok(id) => {
                    let behavior = if is_recording_action(&binding.action) {
                        Behavior::Record(RecordTrigger::new(binding.mode))
                    } else {
                        Behavior::Instant
                    };
                    self.entries.insert(
                        id,
                        Entry {
                            action: binding.action.clone(),
                            behavior,
                        },
                    );
                    Ok(())
                }
                Err(e) => Err(RegisterError::Backend(e)),
            };
            reports.push(RegistrationReport {
                hotkey: binding,
                result,
            });
        }
        reports
    }

    fn register_cancel(&mut self, hotkey: Hotkey) -> Result<(), RegisterError> {
        let id = self
            .registrar
            .register(hotkey)
            .map_err(RegisterError::Backend)?;
        self.cancel_ids.push(id);
        Ok(())
    }

    /// 녹음·처리 중인지 알린다. 켜면 `cancel`을 등록하고 끄면 내린다.
    ///
    /// 돌려주는 것은 이번에 등록을 시도한 `cancel`의 결과다. 상태가 그대로면 비어 있다.
    pub fn set_busy(&mut self, busy: bool) -> Vec<RegistrationReport> {
        if self.busy == busy {
            return Vec::new();
        }
        self.busy = busy;
        if !busy {
            for id in self.cancel_ids.drain(..) {
                self.registrar.unregister(id);
            }
            return Vec::new();
        }
        let cancel = self.cancel.clone();
        cancel
            .into_iter()
            .map(|(binding, hotkey)| RegistrationReport {
                result: self.register_cancel(hotkey),
                hotkey: binding,
            })
            .collect()
    }

    /// 녹음이 바깥에서 끝났다(취소, 처리 실패 등). 모든 녹음 단축키를 처음 상태로 되돌린다.
    pub fn recording_ended(&mut self) {
        self.owner = None;
        for entry in self.entries.values_mut() {
            if let Behavior::Record(trigger) = &mut entry.behavior {
                trigger.recording_ended();
            }
        }
    }

    /// 등록기가 알린 눌림·뗌 하나를 명령으로 바꾼다.
    ///
    /// 녹음은 한 번에 하나다. 한 녹음 단축키가 시작한 녹음이 끝나기 전에는 다른 녹음 단축키의
    /// 눌림을 무시한다.
    pub fn on_key(&mut self, id: R::Id, edge: KeyEdge, at: Instant) -> Option<HotkeyCommand> {
        if self.cancel_ids.contains(&id) {
            return (edge == KeyEdge::Pressed).then_some(HotkeyCommand {
                action: HotkeyAction::Cancel,
                kind: CommandKind::Trigger,
            });
        }
        if self.owner.is_some_and(|owner| owner != id) {
            if let Some(Entry {
                behavior: Behavior::Record(_),
                ..
            }) = self.entries.get(&id)
            {
                return None;
            }
        }
        let entry = self.entries.get_mut(&id)?;
        let kind = match &mut entry.behavior {
            Behavior::Instant => {
                return (edge == KeyEdge::Pressed).then(|| HotkeyCommand {
                    action: entry.action.clone(),
                    kind: CommandKind::Trigger,
                });
            }
            Behavior::Record(trigger) => match trigger.on_edge(edge, at)? {
                TriggerCommand::Start => {
                    self.owner = Some(id);
                    CommandKind::Start
                }
                TriggerCommand::Stop => {
                    self.owner = None;
                    CommandKind::Stop
                }
            },
        };
        Some(HotkeyCommand {
            action: entry.action.clone(),
            kind,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use handy_keys::{Key, Modifiers};
    use talkloft_config::{FileKind, HotkeyMode, HotkeyOrigin, KeyPath};

    use super::*;
    use KeyEdge::{Pressed, Released};

    #[derive(Default)]
    struct FakeRegistrar {
        next: u32,
        live: HashMap<u32, Hotkey>,
        refuse: Vec<Hotkey>,
    }

    impl FakeRegistrar {
        fn id_of(&self, hotkey: Hotkey) -> u32 {
            *self
                .live
                .iter()
                .find(|(_, h)| **h == hotkey)
                .unwrap_or_else(|| panic!("{hotkey} 미등록"))
                .0
        }
    }

    impl KeyRegistrar for FakeRegistrar {
        type Id = u32;

        fn register(&mut self, hotkey: Hotkey) -> Result<u32, String> {
            if self.refuse.contains(&hotkey) || self.live.values().any(|h| *h == hotkey) {
                return Err(format!("already registered: {hotkey}"));
            }
            self.next += 1;
            self.live.insert(self.next, hotkey);
            Ok(self.next)
        }

        fn unregister(&mut self, id: u32) {
            self.live.remove(&id);
        }
    }

    fn binding(action: HotkeyAction, keys: &str, mode: HotkeyMode) -> RegisteredHotkey {
        RegisteredHotkey {
            action,
            keys: keys.to_owned(),
            mode,
            origin: HotkeyOrigin {
                file: FileKind::Config,
                path: KeyPath::root().key("hotkeys"),
            },
        }
    }

    fn hk(modifiers: Modifiers, key: impl Into<Option<Key>>) -> Hotkey {
        Hotkey::new(modifiers, key).unwrap()
    }

    fn router() -> HotkeyRouter<FakeRegistrar> {
        HotkeyRouter::new(FakeRegistrar::default(), Platform::MacOs)
    }

    fn defaults() -> Vec<RegisteredHotkey> {
        vec![
            binding(HotkeyAction::Record, "right_option", HotkeyMode::Hybrid),
            binding(HotkeyAction::Cancel, "escape", HotkeyMode::Hybrid),
            binding(HotkeyAction::PasteLast, "ctrl+alt+v", HotkeyMode::Hybrid),
            binding(
                HotkeyAction::Profile("ai_coding".into()),
                "right_cmd",
                HotkeyMode::Toggle,
            ),
        ]
    }

    fn cmd(action: HotkeyAction, kind: CommandKind) -> Option<HotkeyCommand> {
        Some(HotkeyCommand { action, kind })
    }

    #[test]
    fn registers_everything_but_cancel_until_busy() {
        let mut r = router();
        let reports = r.set_bindings(defaults());
        assert_eq!(reports.len(), 4);
        assert!(reports.iter().all(|rep| rep.result.is_ok()), "{reports:?}");

        let live: Vec<Hotkey> = r.registrar().live.values().copied().collect();
        assert!(live.contains(&hk(Modifiers::OPT_RIGHT, None)));
        assert!(live.contains(&hk(Modifiers::CMD_RIGHT, None)));
        assert!(live.contains(&hk(Modifiers::CTRL | Modifiers::OPT, Key::V)));
        // escape를 늘 가로채면 모든 앱에서 Esc가 안 먹는다.
        assert!(!live.contains(&hk(Modifiers::empty(), Key::Escape)));
    }

    #[test]
    fn cancel_is_registered_only_while_busy() {
        let mut r = router();
        r.set_bindings(defaults());
        let escape = hk(Modifiers::empty(), Key::Escape);

        let reports = r.set_busy(true);
        assert!(reports.iter().all(|rep| rep.result.is_ok()));
        let id = r.registrar().id_of(escape);
        let now = Instant::now();
        assert_eq!(
            r.on_key(id, Pressed, now),
            cmd(HotkeyAction::Cancel, CommandKind::Trigger)
        );
        assert_eq!(r.on_key(id, Released, now), None);

        r.set_busy(false);
        assert!(!r.registrar().live.values().any(|h| *h == escape));
        // 내린 뒤 늦게 도착한 이벤트는 버린다.
        assert_eq!(r.on_key(id, Pressed, now), None);
    }

    #[test]
    fn set_busy_twice_does_not_double_register() {
        let mut r = router();
        r.set_bindings(defaults());
        r.set_busy(true);
        let reports = r.set_busy(true);
        assert!(reports.is_empty(), "{reports:?}");
        assert_eq!(r.registrar().live.len(), 4);
    }

    #[test]
    fn bad_keys_are_reported_and_the_rest_still_register() {
        let mut r = router();
        let reports = r.set_bindings(vec![
            binding(HotkeyAction::Record, "right_option", HotkeyMode::Hybrid),
            binding(HotkeyAction::FixLast, "hyper+f", HotkeyMode::Hybrid),
        ]);
        assert!(reports[0].result.is_ok());
        assert!(matches!(
            reports[1].result,
            Err(RegisterError::Keys(KeysError::Unknown(_)))
        ));
        assert_eq!(r.registrar().live.len(), 1);
    }

    #[test]
    fn backend_refusal_is_reported() {
        let mut r = router();
        // config가 다른 표기로 보는 두 표기가 handy-keys에서는 같은 키다(win = cmd).
        let reports = r.set_bindings(vec![
            binding(HotkeyAction::PasteLast, "cmd+e", HotkeyMode::Hybrid),
            binding(HotkeyAction::FixLast, "win+e", HotkeyMode::Hybrid),
        ]);
        assert!(reports[0].result.is_ok());
        assert!(matches!(reports[1].result, Err(RegisterError::Backend(_))));
    }

    #[test]
    fn record_hotkey_follows_its_mode() {
        let mut r = router();
        r.set_bindings(defaults());
        let id = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        let t0 = Instant::now();
        assert_eq!(
            r.on_key(id, Pressed, t0),
            cmd(HotkeyAction::Record, CommandKind::Start)
        );
        assert_eq!(
            r.on_key(id, Released, t0 + Duration::from_secs(2)),
            cmd(HotkeyAction::Record, CommandKind::Stop)
        );
    }

    #[test]
    fn instant_actions_fire_on_press_only() {
        let mut r = router();
        r.set_bindings(defaults());
        let id = r
            .registrar()
            .id_of(hk(Modifiers::CTRL | Modifiers::OPT, Key::V));
        let t0 = Instant::now();
        assert_eq!(
            r.on_key(id, Pressed, t0),
            cmd(HotkeyAction::PasteLast, CommandKind::Trigger)
        );
        assert_eq!(r.on_key(id, Released, t0), None);
    }

    #[test]
    fn one_recording_at_a_time() {
        let mut r = router();
        r.set_bindings(defaults());
        let record = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        let profile = r.registrar().id_of(hk(Modifiers::CMD_RIGHT, None));
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let ai = HotkeyAction::Profile("ai_coding".into());

        // 프로필 단축키(toggle)로 시작한 녹음 중에는 record 단축키를 무시한다.
        assert_eq!(
            r.on_key(profile, Pressed, ms(0)),
            cmd(ai.clone(), CommandKind::Start)
        );
        assert_eq!(r.on_key(profile, Released, ms(50)), None);
        assert_eq!(r.on_key(record, Pressed, ms(1000)), None);
        assert_eq!(r.on_key(record, Released, ms(3000)), None);
        // 시작한 단축키로만 끝낸다. 끝난 뒤에는 record가 다시 먹는다.
        assert_eq!(
            r.on_key(profile, Pressed, ms(4000)),
            cmd(ai, CommandKind::Stop)
        );
        assert_eq!(
            r.on_key(record, Pressed, ms(5000)),
            cmd(HotkeyAction::Record, CommandKind::Start)
        );
    }

    #[test]
    fn recording_ended_releases_the_owner() {
        let mut r = router();
        r.set_bindings(defaults());
        let record = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        let profile = r.registrar().id_of(hk(Modifiers::CMD_RIGHT, None));
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);

        r.on_key(profile, Pressed, ms(0));
        r.recording_ended();
        assert_eq!(
            r.on_key(record, Pressed, ms(1000)),
            cmd(HotkeyAction::Record, CommandKind::Start)
        );
        r.recording_ended();
        // 취소된 toggle 프로필 단축키는 다음 누름에서 새로 시작한다.
        assert_eq!(
            r.on_key(profile, Pressed, ms(2000)),
            cmd(
                HotkeyAction::Profile("ai_coding".into()),
                CommandKind::Start
            )
        );
    }

    #[test]
    fn set_bindings_replaces_previous_registrations() {
        let mut r = router();
        r.set_bindings(defaults());
        let old = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        r.set_bindings(vec![binding(
            HotkeyAction::Record,
            "ctrl+alt+space",
            HotkeyMode::PushToTalk,
        )]);
        assert_eq!(r.registrar().live.len(), 1);
        assert_eq!(r.on_key(old, Pressed, Instant::now()), None);
    }

    #[test]
    fn set_bindings_while_busy_keeps_cancel_registered() {
        let mut r = router();
        r.set_busy(true);
        r.set_bindings(defaults());
        assert!(r
            .registrar()
            .live
            .values()
            .any(|h| *h == hk(Modifiers::empty(), Key::Escape)));
    }
}
