//! 등록할 단축키 목록을 받아 등록하고, 눌림·뗌을 talkloft 명령으로 바꾼다.
//!
//! 실제 등록은 [`KeyRegistrar`] 뒤에 있다. 시험은 가짜 등록기로 OS 없이 돈다.

use std::collections::HashMap;
use std::fmt::Debug;
use std::hash::Hash;
use std::time::Instant;

use handy_keys::Hotkey;
use talkloft_config::{HotkeyAction, HotkeyMode, Platform, RegisteredHotkey};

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
    /// 눌림·뗌을 받은 순간. 녹음 종료면 키를 뗀 시각이라 LLM 발화 예산의 기준이 된다. 명령을 처리하는 쪽이
    /// 늦게 꺼내도 이 시각은 밀리지 않는다.
    pub at: Instant,
    /// 녹음 종료([`CommandKind::Stop`])에만 뜻이 있다: 누른 채 녹음하다 키를 떼서 끝났으면 `true`(`push_to_talk`,
    /// `hybrid` 길게), 다시 눌러 끝냈거나 두 번 탭으로 끝냈으면 `false`. 시작·한 번에 끝나는 동작에서는 늘 `false`.
    pub held: bool,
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

impl RegistrationReport {
    /// 등록기가 거절했다(다른 앱이 쥐고 있는 등). 다시 시도하면 될 수 있다. 표기 오류는 다시 해도 같다.
    pub fn refused(&self) -> bool {
        matches!(self.result, Err(RegisterError::Backend(_)))
    }
}

enum Behavior {
    Record(RecordTrigger),
    Instant,
}

/// 녹음·처리 중에만 등록하는 단축키(`cancel`, 미리보기 `Tab`, 선택 텍스트 빼기 `Backspace`,
/// [`HotkeyAction::only_while_busy`])를 지금 어디까지 등록할지(D-59, D-20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HotkeyBusy {
    /// 녹음·처리 중이 아니다. 모두 내린다.
    #[default]
    Idle,
    /// 앱이 그렇게 정할 때다(talkloft 는 미리보기 패널만 열려 있고 키를 잃었을 때). `cancel` 만 등록한다 — 패널이
    /// 키를 잃어도 패널을 닫을 수 있게. `Tab` 은 패널과 다른 앱이 쓰므로 등록하지 않는다.
    CancelOnly,
    /// 녹음·처리 중이다. `cancel` 과 미리보기 `Tab` 을 등록한다. `Backspace` 는 내린다.
    All,
    /// 선택 텍스트를 맥락으로 넣은 녹음 중이다(D-20). [`HotkeyBusy::All`] 에 `Backspace`(선택 텍스트 빼기)를 더한다 —
    /// 녹음이 끝나면(처리 중) 다시 [`HotkeyBusy::All`] 이라 다른 앱의 `Backspace` 를 오래 막지 않는다.
    Selection,
}

impl HotkeyBusy {
    /// 이 단계에서 `action`(바쁠 때만 등록하는 단축키)을 등록하는가.
    pub fn allows(self, action: &HotkeyAction) -> bool {
        match self {
            Self::Idle => false,
            Self::CancelOnly => *action == HotkeyAction::Cancel,
            Self::All => matches!(action, HotkeyAction::Cancel | HotkeyAction::Preview),
            Self::Selection => action.only_while_busy(),
        }
    }
}

struct Entry {
    action: HotkeyAction,
    /// 다시 등록할 때 같은 단축키인지 보는 값. 같으면 등록과 상태를 그대로 둔다.
    hotkey: Hotkey,
    mode: HotkeyMode,
    behavior: Behavior,
}

pub struct HotkeyRouter<R: KeyRegistrar> {
    registrar: R,
    platform: Platform,
    entries: HashMap<R::Id, Entry>,
    /// 녹음·처리 중에만 등록할 단축키(`cancel`, 미리보기 `Tab`, [`HotkeyAction::only_while_busy`]). 바쁠 때만
    /// `busy_ids`로 올라가 있다.
    cancel: Vec<(RegisteredHotkey, Hotkey)>,
    busy_ids: Vec<(R::Id, HotkeyAction)>,
    busy: HotkeyBusy,
    /// 지금 녹음을 시작한 녹음 단축키.
    owner: Option<R::Id>,
    /// 마지막으로 받은 목록과 그 결과. 같은 목록이 다시 오면 아무것도 바꾸지 않는다.
    last: Option<(Vec<RegisteredHotkey>, Vec<RegistrationReport>)>,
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
            busy_ids: Vec::new(),
            busy: HotkeyBusy::Idle,
            owner: None,
            last: None,
        }
    }

    pub fn registrar(&self) -> &R {
        &self.registrar
    }

    /// 등록된 단축키를 `bindings`로 바꾼다.
    ///
    /// 녹음 중에 불려도 녹음이 끊기지 않게, 동작·키·방식이 같은 단축키는 내리지 않고 상태(누르고 있음, 핸즈프리
    /// 녹음 중 등)째 그대로 둔다. 목록 전체가 같고 지난 등록이 모두 성공했으면 아무것도 하지 않고 지난 결과를
    /// 돌려준다. 실패가 있었으면 같은 목록이어도 실패한 것만 다시 등록한다(다른 앱이 키를 놓은 뒤 「다시 읽기」로
    /// 회복하는 길). 바뀌거나 빠진 단축키만 내리고 새로 등록한다 — 그 단축키로 시작한 녹음은 이 단축키로 끝낼 수 없게 되므로, 앱은 녹음 중
    /// 바뀐 목록을 녹음이 끝난 뒤로 미룬다.
    ///
    /// `cancel`(과 미리보기 `Tab`)은 녹음·처리 중에만 가로채므로(hotkeys-profiles.md 「전역 단축키 목록」) 여기서는
    /// 표기만 확인하고, [`set_busy`](Self::set_busy)가 켜질 때 등록한다.
    pub fn set_bindings(&mut self, bindings: Vec<RegisteredHotkey>) -> Vec<RegistrationReport> {
        if let Some((last, reports)) = &self.last {
            if *last == bindings && !reports.iter().any(RegistrationReport::refused) {
                return reports.clone();
            }
        }
        let parsed: Vec<Result<Hotkey, KeysError>> = bindings
            .iter()
            .map(|b| parse_keys(&b.keys, self.platform))
            .collect();

        // 그대로 둘 단축키를 먼저 옮기고, 남은 것을 내린 뒤에 새로 등록한다. 같은 키를 다른 동작으로 옮긴 경우
        // 옛 등록이 남아 있으면 등록기가 중복으로 거절한다.
        let mut previous = std::mem::take(&mut self.entries);
        let mut kept = vec![false; bindings.len()];
        for (i, (binding, hotkey)) in bindings.iter().zip(&parsed).enumerate() {
            let Ok(hotkey) = hotkey else { continue };
            if binding.action.only_while_busy() {
                continue;
            }
            let same = previous.iter().find_map(|(id, e)| {
                (e.action == binding.action && e.hotkey == *hotkey && e.mode == binding.mode)
                    .then_some(*id)
            });
            if let Some(id) = same {
                let entry = previous.remove(&id).expect("found above");
                self.entries.insert(id, entry);
                kept[i] = true;
            }
        }
        for (id, _) in previous.drain() {
            self.registrar.unregister(id);
        }
        for (id, _) in self.busy_ids.drain(..) {
            self.registrar.unregister(id);
        }
        self.cancel.clear();
        if self
            .owner
            .is_some_and(|owner| !self.entries.contains_key(&owner))
        {
            self.owner = None;
        }

        let mut reports = Vec::with_capacity(bindings.len());
        for ((binding, hotkey), kept) in bindings.iter().cloned().zip(parsed).zip(kept) {
            let hotkey = match hotkey {
                Ok(hotkey) => hotkey,
                Err(e) => {
                    reports.push(RegistrationReport {
                        hotkey: binding,
                        result: Err(e.into()),
                    });
                    continue;
                }
            };
            if kept {
                reports.push(RegistrationReport {
                    hotkey: binding,
                    result: Ok(()),
                });
                continue;
            }
            if binding.action.only_while_busy() {
                self.cancel.push((binding.clone(), hotkey));
                let result = if self.busy.allows(&binding.action) {
                    self.register_cancel(hotkey, &binding.action)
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
                            hotkey,
                            mode: binding.mode,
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
        self.last = Some((bindings, reports.clone()));
        reports
    }

    fn register_cancel(
        &mut self,
        hotkey: Hotkey,
        action: &HotkeyAction,
    ) -> Result<(), RegisterError> {
        let id = self
            .registrar
            .register(hotkey)
            .map_err(RegisterError::Backend)?;
        self.busy_ids.push((id, action.clone()));
        Ok(())
    }

    /// 녹음·처리 중인지(어느 단계인지) 알린다. 그 단계가 허용하는 것(`cancel`, 미리보기 `Tab`)을 등록하고 나머지는
    /// 내린다([`HotkeyBusy`]). 두 단계 모두에서 등록되는 것(`cancel`)은 내리지 않고 그대로 둔다.
    ///
    /// 돌려주는 것은 이번에 등록을 시도한 그 단축키들의 결과다. 상태가 그대로면 비어 있다.
    pub fn set_busy(&mut self, busy: HotkeyBusy) -> Vec<RegistrationReport> {
        if self.busy == busy {
            return Vec::new();
        }
        self.busy = busy;
        let (kept, dropped): (Vec<_>, Vec<_>) = std::mem::take(&mut self.busy_ids)
            .into_iter()
            .partition(|(_, action)| busy.allows(action));
        for (id, _) in dropped {
            self.registrar.unregister(id);
        }
        self.busy_ids = kept;
        let missing: Vec<_> = self
            .cancel
            .iter()
            .filter(|(binding, _)| {
                busy.allows(&binding.action)
                    && !self.busy_ids.iter().any(|(_, a)| *a == binding.action)
            })
            .cloned()
            .collect();
        missing
            .into_iter()
            .map(|(binding, hotkey)| RegistrationReport {
                result: self.register_cancel(hotkey, &binding.action),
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
        if let Some((_, action)) = self.busy_ids.iter().find(|(busy, _)| *busy == id) {
            return (edge == KeyEdge::Pressed).then(|| HotkeyCommand {
                action: action.clone(),
                kind: CommandKind::Trigger,
                at,
                held: false,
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
        let (kind, held) = match &mut entry.behavior {
            Behavior::Instant => {
                return (edge == KeyEdge::Pressed).then(|| HotkeyCommand {
                    action: entry.action.clone(),
                    kind: CommandKind::Trigger,
                    at,
                    held: false,
                });
            }
            Behavior::Record(trigger) => match trigger.on_edge(edge, at)? {
                TriggerCommand::Start => {
                    self.owner = Some(id);
                    (CommandKind::Start, false)
                }
                TriggerCommand::Stop { held } => {
                    self.owner = None;
                    (CommandKind::Stop, held)
                }
            },
        };
        Some(HotkeyCommand {
            action: entry.action.clone(),
            kind,
            at,
            held,
        })
    }

    /// 등록기 밖에서 받은 눌림·뗌(Secure Input 대체 등록 등)을 같은 상태 기계에 넣는다.
    ///
    /// `action`의 단축키가 등록돼 있는 것처럼 [`on_key`](Self::on_key)와 똑같이 처리한다. 그래서 같은 단축키가
    /// 등록기와 대체 경로 양쪽에서 들어와도 녹음 상태는 하나다. `cancel`·미리보기 `Tab`은 녹음·처리 중에만 낸다.
    pub fn on_action(
        &mut self,
        action: &HotkeyAction,
        edge: KeyEdge,
        at: Instant,
    ) -> Option<HotkeyCommand> {
        if action.only_while_busy() {
            let bound = self.cancel.iter().any(|(b, _)| b.action == *action);
            return (self.busy.allows(action) && bound && edge == KeyEdge::Pressed).then(|| {
                HotkeyCommand {
                    action: action.clone(),
                    kind: CommandKind::Trigger,
                    at,
                    held: false,
                }
            });
        }
        let id = self
            .entries
            .iter()
            .find_map(|(id, e)| (e.action == *action).then_some(*id))?;
        self.on_key(id, edge, at)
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
        /// 등록·해제 호출 수.
        calls: usize,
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
            self.calls += 1;
            if self.refuse.contains(&hotkey) || self.live.values().any(|h| *h == hotkey) {
                return Err(format!("already registered: {hotkey}"));
            }
            self.next += 1;
            self.live.insert(self.next, hotkey);
            Ok(self.next)
        }

        fn unregister(&mut self, id: u32) {
            self.calls += 1;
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

    /// 명령의 동작과 종류만 본다(시각은 따로 본다).
    fn cmd(action: HotkeyAction, kind: CommandKind) -> Option<(HotkeyAction, CommandKind)> {
        Some((action, kind))
    }

    trait Strip {
        fn strip(self) -> Option<(HotkeyAction, CommandKind)>;
    }

    impl Strip for Option<HotkeyCommand> {
        fn strip(self) -> Option<(HotkeyAction, CommandKind)> {
            self.map(|c| (c.action, c.kind))
        }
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

        let reports = r.set_busy(HotkeyBusy::All);
        assert!(reports.iter().all(|rep| rep.result.is_ok()));
        let id = r.registrar().id_of(escape);
        let now = Instant::now();
        assert_eq!(
            r.on_key(id, Pressed, now).strip(),
            cmd(HotkeyAction::Cancel, CommandKind::Trigger)
        );
        assert_eq!(r.on_key(id, Released, now).strip(), None);

        r.set_busy(HotkeyBusy::Idle);
        assert!(!r.registrar().live.values().any(|h| *h == escape));
        // 내린 뒤 늦게 도착한 이벤트는 버린다.
        assert_eq!(r.on_key(id, Pressed, now).strip(), None);
    }

    /// 녹음 중 `Tab`(이번 발화만 미리보기, D-51)도 `cancel`처럼 바쁠 때만 등록하고 그 동작을 낸다.
    #[test]
    fn preview_tab_is_registered_only_while_busy() {
        let mut r = router();
        let mut bindings = defaults();
        bindings.push(binding(HotkeyAction::Preview, "tab", HotkeyMode::Hybrid));
        let reports = r.set_bindings(bindings);
        assert!(reports.iter().all(|rep| rep.result.is_ok()), "{reports:?}");
        let tab = hk(Modifiers::empty(), Key::Tab);
        assert!(!r.registrar().live.values().any(|h| *h == tab));

        r.set_busy(HotkeyBusy::All);
        let id = r.registrar().id_of(tab);
        let now = Instant::now();
        assert_eq!(
            r.on_key(id, Pressed, now).strip(),
            cmd(HotkeyAction::Preview, CommandKind::Trigger)
        );
        assert_eq!(
            r.on_action(&HotkeyAction::Preview, Pressed, now).strip(),
            cmd(HotkeyAction::Preview, CommandKind::Trigger)
        );
        r.set_busy(HotkeyBusy::Idle);
        assert!(!r.registrar().live.values().any(|h| *h == tab));
        assert_eq!(
            r.on_action(&HotkeyAction::Preview, Pressed, now).strip(),
            None
        );
    }

    /// 미리보기 패널만 열린 동안(D-59)은 `cancel` 만 등록하고 `Tab` 은 등록하지 않는다. 처리 중(`All`)에서 넘어오면
    /// `cancel` 은 내리지 않고 그대로 두고(같은 등록), `Tab` 만 내린다.
    #[test]
    fn only_cancel_is_registered_while_only_the_panel_is_open() {
        let mut r = router();
        let mut bindings = defaults();
        bindings.push(binding(HotkeyAction::Preview, "tab", HotkeyMode::Hybrid));
        r.set_bindings(bindings);
        let (escape, tab) = (
            hk(Modifiers::empty(), Key::Escape),
            hk(Modifiers::empty(), Key::Tab),
        );
        let live =
            |r: &HotkeyRouter<FakeRegistrar>, h| r.registrar().live.values().any(|v| *v == h);
        let now = Instant::now();

        let reports = r.set_busy(HotkeyBusy::CancelOnly);
        assert_eq!(reports.len(), 1, "{reports:?}");
        assert!(live(&r, escape));
        assert!(!live(&r, tab));
        let id = r.registrar().id_of(escape);
        assert_eq!(
            r.on_key(id, Pressed, now).strip(),
            cmd(HotkeyAction::Cancel, CommandKind::Trigger)
        );
        assert_eq!(
            r.on_action(&HotkeyAction::Preview, Pressed, now).strip(),
            None
        );
        assert_eq!(
            r.on_action(&HotkeyAction::Cancel, Pressed, now).strip(),
            cmd(HotkeyAction::Cancel, CommandKind::Trigger)
        );

        r.set_busy(HotkeyBusy::All);
        assert!(live(&r, tab));
        assert_eq!(
            r.registrar().id_of(escape),
            id,
            "cancel 은 다시 등록하지 않는다"
        );
        r.set_busy(HotkeyBusy::CancelOnly);
        assert!(!live(&r, tab));
        assert_eq!(r.registrar().id_of(escape), id);
        r.set_busy(HotkeyBusy::Idle);
        assert!(!live(&r, escape));
    }

    /// D-20: 선택 텍스트 빼기 `Backspace` 는 선택을 맥락으로 넣은 녹음 중(`Selection`)에만 등록한다. 처리 중(`All`)·
    /// 패널만 열림(`CancelOnly`)에는 내린다 — 패널이 키를 가진 동안 패널의 `Backspace`(조각 지우기)를 삼키지 않게.
    #[test]
    fn drop_selection_is_registered_only_while_recording_with_a_selection() {
        let mut r = router();
        let mut bindings = defaults();
        bindings.push(binding(HotkeyAction::Preview, "tab", HotkeyMode::Hybrid));
        bindings.push(binding(
            HotkeyAction::DropSelection,
            talkloft_config::DROP_SELECTION_KEYS,
            HotkeyMode::Hybrid,
        ));
        let reports = r.set_bindings(bindings);
        assert!(reports.iter().all(|rep| rep.result.is_ok()), "{reports:?}");
        let backspace = parse_keys(talkloft_config::DROP_SELECTION_KEYS, Platform::MacOs).unwrap();
        let (escape, tab) = (
            hk(Modifiers::empty(), Key::Escape),
            hk(Modifiers::empty(), Key::Tab),
        );
        let live =
            |r: &HotkeyRouter<FakeRegistrar>, h| r.registrar().live.values().any(|v| *v == h);
        let now = Instant::now();

        for level in [HotkeyBusy::Idle, HotkeyBusy::CancelOnly, HotkeyBusy::All] {
            r.set_busy(level);
            assert!(!live(&r, backspace), "{level:?}");
            assert_eq!(
                r.on_action(&HotkeyAction::DropSelection, Pressed, now)
                    .strip(),
                None,
                "{level:?}"
            );
        }

        r.set_busy(HotkeyBusy::Selection);
        assert!(live(&r, backspace) && live(&r, escape) && live(&r, tab));
        let id = r.registrar().id_of(backspace);
        assert_eq!(
            r.on_key(id, Pressed, now).strip(),
            cmd(HotkeyAction::DropSelection, CommandKind::Trigger)
        );
        let escape_id = r.registrar().id_of(escape);
        // 빼고 나면(`All`) `Backspace` 만 내리고 `cancel` 은 그대로 둔다.
        r.set_busy(HotkeyBusy::All);
        assert!(!live(&r, backspace));
        assert_eq!(r.registrar().id_of(escape), escape_id);
        assert!(live(&r, tab));
    }

    #[test]
    fn set_busy_twice_does_not_double_register() {
        let mut r = router();
        r.set_bindings(defaults());
        r.set_busy(HotkeyBusy::All);
        let reports = r.set_busy(HotkeyBusy::All);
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
            r.on_key(id, Pressed, t0).strip(),
            cmd(HotkeyAction::Record, CommandKind::Start)
        );
        assert_eq!(
            r.on_key(id, Released, t0 + Duration::from_secs(2)).strip(),
            cmd(HotkeyAction::Record, CommandKind::Stop)
        );
    }

    /// 단축키 연습이 과제를 가리는 값: 길게 눌러 뗀 종료는 `held`, 짧게 눌러 켜고 다시 눌러 끈 종료는 아니다.
    #[test]
    fn stop_says_whether_the_recording_was_held() {
        let mut r = router();
        r.set_bindings(defaults());
        let id = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);

        let start = r.on_key(id, Pressed, at(0)).unwrap();
        assert!(!start.held);
        let held = r.on_key(id, Released, at(2000)).unwrap();
        assert_eq!((held.kind, held.held), (CommandKind::Stop, true));

        assert_eq!(
            r.on_key(id, Pressed, at(3000)).unwrap().kind,
            CommandKind::Start
        );
        assert_eq!(r.on_key(id, Released, at(3100)), None, "짧은 탭은 핸즈프리");
        let tapped = r.on_key(id, Pressed, at(6000)).unwrap();
        assert_eq!((tapped.kind, tapped.held), (CommandKind::Stop, false));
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
            r.on_key(id, Pressed, t0).strip(),
            cmd(HotkeyAction::PasteLast, CommandKind::Trigger)
        );
        assert_eq!(r.on_key(id, Released, t0).strip(), None);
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
            r.on_key(profile, Pressed, ms(0)).strip(),
            cmd(ai.clone(), CommandKind::Start)
        );
        assert_eq!(r.on_key(profile, Released, ms(50)).strip(), None);
        assert_eq!(r.on_key(record, Pressed, ms(1000)).strip(), None);
        assert_eq!(r.on_key(record, Released, ms(3000)).strip(), None);
        // 시작한 단축키로만 끝낸다. 끝난 뒤에는 record가 다시 먹는다.
        assert_eq!(
            r.on_key(profile, Pressed, ms(4000)).strip(),
            cmd(ai, CommandKind::Stop)
        );
        assert_eq!(
            r.on_key(record, Pressed, ms(5000)).strip(),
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

        r.on_key(profile, Pressed, ms(0)).strip();
        r.recording_ended();
        assert_eq!(
            r.on_key(record, Pressed, ms(1000)).strip(),
            cmd(HotkeyAction::Record, CommandKind::Start)
        );
        r.recording_ended();
        // 취소된 toggle 프로필 단축키는 다음 누름에서 새로 시작한다.
        assert_eq!(
            r.on_key(profile, Pressed, ms(2000)).strip(),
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
        assert_eq!(r.on_key(old, Pressed, Instant::now()).strip(), None);
    }

    #[test]
    fn set_bindings_while_busy_keeps_cancel_registered() {
        let mut r = router();
        r.set_busy(HotkeyBusy::All);
        r.set_bindings(defaults());
        assert!(r
            .registrar()
            .live
            .values()
            .any(|h| *h == hk(Modifiers::empty(), Key::Escape)));
    }

    #[test]
    fn commands_carry_the_time_the_edge_was_received() {
        let mut r = router();
        r.set_bindings(defaults());
        let id = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        let t0 = Instant::now();
        let released = t0 + Duration::from_millis(1200);
        assert_eq!(r.on_key(id, Pressed, t0).map(|c| c.at), Some(t0));
        assert_eq!(
            r.on_key(id, Released, released).map(|c| c.at),
            Some(released)
        );
    }

    #[test]
    fn same_bindings_are_not_registered_again() {
        let mut r = router();
        // 녹음 중이라 `cancel`도 올라가 있다. 같은 목록이면 그것도 내렸다 올리지 않는다.
        r.set_busy(HotkeyBusy::All);
        let first = r.set_bindings(defaults());
        let calls = r.registrar().calls;
        let again = r.set_bindings(defaults());
        assert_eq!(
            r.registrar().calls,
            calls,
            "같은 목록이면 OS 등록을 건드리지 않는다"
        );
        assert_eq!(again, first);
    }

    #[test]
    fn rebinding_while_recording_keeps_the_unchanged_record_hotkey_state() {
        let mut r = router();
        r.set_bindings(defaults());
        let record = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        assert_eq!(
            r.on_key(record, Pressed, ms(0)).strip(),
            cmd(HotkeyAction::Record, CommandKind::Start)
        );

        // 누른 채 말하는 중에 다른 단축키만 바뀐 설정이 다시 읽혔다.
        let mut changed = defaults();
        changed[2] = binding(HotkeyAction::PasteLast, "ctrl+alt+b", HotkeyMode::Hybrid);
        let reports = r.set_bindings(changed);
        assert!(reports.iter().all(|rep| rep.result.is_ok()), "{reports:?}");
        assert_eq!(r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None)), record);
        assert!(!r
            .registrar()
            .live
            .values()
            .any(|h| *h == hk(Modifiers::CTRL | Modifiers::OPT, Key::V)));

        // 0.5초 넘게 누르고 떼면 녹음이 끝난다(상태가 처음으로 돌아갔다면 뗌을 무시한다).
        assert_eq!(
            r.on_key(record, Released, ms(2000)).strip(),
            cmd(HotkeyAction::Record, CommandKind::Stop)
        );
    }

    #[test]
    fn changed_mode_is_registered_anew() {
        let mut r = router();
        r.set_bindings(defaults());
        let old = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        let mut changed = defaults();
        changed[0] = binding(HotkeyAction::Record, "right_option", HotkeyMode::Toggle);
        r.set_bindings(changed);
        let new = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        assert_ne!(old, new);
        assert_eq!(r.on_key(old, Pressed, Instant::now()).strip(), None);
        assert_eq!(r.registrar().live.len(), 3);
    }

    #[test]
    fn moving_a_key_to_another_action_unregisters_it_first() {
        let mut r = router();
        r.set_bindings(defaults());
        let mut changed = defaults();
        // paste_last 의 키를 fix_last 로 옮긴다. 옛 등록을 먼저 내리지 않으면 중복으로 거절된다.
        changed[2] = binding(HotkeyAction::FixLast, "ctrl+alt+v", HotkeyMode::Hybrid);
        let reports = r.set_bindings(changed);
        assert!(reports.iter().all(|rep| rep.result.is_ok()), "{reports:?}");
        let id = r
            .registrar()
            .id_of(hk(Modifiers::CTRL | Modifiers::OPT, Key::V));
        assert_eq!(
            r.on_key(id, Pressed, Instant::now()).strip(),
            cmd(HotkeyAction::FixLast, CommandKind::Trigger)
        );
    }

    #[test]
    fn injected_edges_share_the_state_machine() {
        let mut r = router();
        r.set_bindings(defaults());
        let record = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        // 대체 경로로 누르고 등록기 경로로 뗀다: 같은 단축키 하나로 본다.
        let started = r.on_action(&HotkeyAction::Record, Pressed, ms(0));
        assert_eq!(started.as_ref().map(|c| c.at), Some(ms(0)));
        assert_eq!(
            started.strip(),
            cmd(HotkeyAction::Record, CommandKind::Start)
        );
        assert_eq!(
            r.on_key(record, Released, ms(2000)).strip(),
            cmd(HotkeyAction::Record, CommandKind::Stop)
        );
        assert_eq!(
            r.on_action(&HotkeyAction::PasteLast, Pressed, ms(3000))
                .strip(),
            cmd(HotkeyAction::PasteLast, CommandKind::Trigger)
        );
        // 등록되지 않은 동작은 무시한다.
        assert_eq!(
            r.on_action(&HotkeyAction::FixLast, Pressed, ms(3000))
                .strip(),
            None
        );
    }

    #[test]
    fn injected_cancel_fires_only_while_busy() {
        let mut r = router();
        r.set_bindings(defaults());
        let now = Instant::now();
        assert_eq!(
            r.on_action(&HotkeyAction::Cancel, Pressed, now).strip(),
            None
        );
        r.set_busy(HotkeyBusy::All);
        assert_eq!(
            r.on_action(&HotkeyAction::Cancel, Pressed, now).strip(),
            cmd(HotkeyAction::Cancel, CommandKind::Trigger)
        );
        assert_eq!(
            r.on_action(&HotkeyAction::Cancel, Released, now).strip(),
            None
        );
    }

    #[test]
    fn the_same_list_retries_only_the_hotkeys_that_failed() {
        let mut r = router();
        // 다른 앱이 `right_option`을 쥐고 있어 등록이 거절됐다.
        r.registrar.refuse.push(hk(Modifiers::OPT_RIGHT, None));
        let reports = r.set_bindings(defaults());
        assert!(matches!(reports[0].result, Err(RegisterError::Backend(_))));

        // 그동안 프로필 단축키(toggle)로 핸즈프리 녹음 중이다.
        let profile = r.registrar().id_of(hk(Modifiers::CMD_RIGHT, None));
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let ai = HotkeyAction::Profile("ai_coding".into());
        assert_eq!(
            r.on_key(profile, Pressed, ms(0)).strip(),
            cmd(ai.clone(), CommandKind::Start)
        );

        // 그 앱이 키를 놓은 뒤 「다시 읽기」: 목록은 같다.
        r.registrar.refuse.clear();
        let reports = r.set_bindings(defaults());
        assert!(reports.iter().all(|rep| rep.result.is_ok()), "{reports:?}");
        let record = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        assert_eq!(
            r.on_key(record, Pressed, ms(1000)).strip(),
            None,
            "녹음 중에는 다른 녹음 단축키를 무시한다"
        );
        // 성공해 있던 단축키는 내리지 않아 녹음 상태가 이어진다.
        assert_eq!(r.registrar().id_of(hk(Modifiers::CMD_RIGHT, None)), profile);
        assert_eq!(
            r.on_key(profile, Pressed, ms(4000)).strip(),
            cmd(ai, CommandKind::Stop)
        );
        // 모두 성공한 뒤에는 다시 같은 목록이 와도 등록을 건드리지 않는다.
        let calls = r.registrar().calls;
        r.set_bindings(defaults());
        assert_eq!(r.registrar().calls, calls);
    }

    #[test]
    fn a_bad_key_notation_is_not_retried() {
        let mut r = router();
        // `cancel`이 올라가 있어, 목록을 다시 처리하면 등록기 호출이 생긴다.
        r.set_busy(HotkeyBusy::All);
        let mut list = defaults();
        list.push(binding(
            HotkeyAction::FixLast,
            "hyper+f",
            HotkeyMode::Hybrid,
        ));
        r.set_bindings(list.clone());
        let calls = r.registrar().calls;
        // 표기 오류는 다시 해도 같다. 같은 목록이면 등록을 건드리지 않는다.
        let reports = r.set_bindings(list);
        assert_eq!(r.registrar().calls, calls);
        assert!(matches!(reports[4].result, Err(RegisterError::Keys(_))));
    }
}
