//! 등록할 단축키 목록을 받아 등록하고, 눌림·뗌을 talkloft 명령으로 바꾼다.
//!
//! 실제 등록은 [`KeyRegistrar`] 뒤에 있다. 시험은 가짜 등록기로 OS 없이 돈다.

use std::collections::HashMap;
use std::fmt::Debug;
use std::hash::Hash;
use std::time::{Duration, Instant};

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
    /// 다른 녹음 단축키가 시작한 녹음 중에 이 녹음 단축키로 시작하려 했다. 받아쓰기면 무시하고, 미리보기 패널의 음성 수정이면
    /// 그 녹음을 끝낸다. 누른 쪽의 상태는 남지 않는다.
    StartBlocked,
    /// 녹음 종료.
    Stop,
    /// 녹음을 시작한, 수정 키만 쓴 단축키를 다른 키 없이 뗐다. 녹음은 이어진다. `at` 은 시작한 명령의 것이다.
    Settled,
    /// 수정 키만 쓴 녹음 단축키가 다른 키와 함께 눌린 조합이었다([`HotkeyRouter::chord`]). `at` 은 그 누름이 낸 명령의
    /// 것이라 어느 명령을 되돌릴지 안다.
    Chord,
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
    /// 녹음 종료([`CommandKind::Stop`])에서는 누른 채 녹음하다 키를 떼서 끝났으면 `true`(`push_to_talk`,
    /// `hybrid` 길게), 다시 눌러 끝냈거나 두 번 탭으로 끝냈으면 `false`. 녹음 시작에서는 수정 키만 쓴
    /// 단축키를 누른 채면 `true` — 이어 오는 키에 따라 녹음이 아니라 조합일 수 있다. 한 번에 끝나는 동작에서는 늘 `false`.
    pub held: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RegisterError {
    #[error(transparent)]
    Keys(#[from] KeysError),
    /// handy-keys가 거절했다(같은 키 중복 등). 설정 창·진단 정보의 「단축키 등록 결과」에 보인다.
    #[error("단축키를 등록하지 못했습니다: {0}")]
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

/// 눌린 채로 내려야 하는 키([`HotkeyRouter::set_busy`])의 등록을 붙잡아 두는 가장 긴 시간. 뗌 알림이 오지 않아도(이벤트
/// 탭이 잠시 꺼짐, Secure Input) 다른 앱의 그 키가 계속 막히지 않게 한다.
pub const HELD_KEY_LIMIT: Duration = Duration::from_secs(2);

/// 뗀 뒤 이 안에 온 [`HotkeyRouter::chord`] 는 그 누름의 것이다. 다른 키의 알림은 화면을 거쳐 와 뗌보다 늦을 수 있다.
pub const CHORD_GRACE: Duration = Duration::from_millis(500);

/// 바쁠 때만 등록하는 단축키(`cancel`, `preview_once`, `finish_recording`, 선택 텍스트 빼기 `Backspace`,
/// [`HotkeyAction::only_while_busy`])를 지금 어디까지 등록할지(D-59, D-20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HotkeyBusy {
    /// 녹음·처리 중이 아니다. 모두 내린다.
    #[default]
    Idle,
    /// 녹음 없이 처리 중이거나, 미리보기 패널이 열린 채 키를 잃었다. `cancel` 만 등록한다. `Tab`·`Enter` 는 처리 중에
    /// 할 일이 없고 다른 앱과 패널이 쓰므로 막지 않는다.
    CancelOnly,
    /// 녹음 중이다. `cancel`, 미리보기(`Tab`), 녹음 끝내기(`Enter`)를 등록한다.
    Recording,
    /// 선택 텍스트를 맥락으로 넣은 녹음 중이다(D-20). [`HotkeyBusy::Recording`] 에 `Backspace`(선택 텍스트 빼기)를
    /// 더한다.
    Selection,
}

impl HotkeyBusy {
    /// 이 단계에서 `action`(바쁠 때만 등록하는 단축키)을 등록하는가.
    pub fn allows(self, action: &HotkeyAction) -> bool {
        match self {
            Self::Idle => false,
            Self::CancelOnly => *action == HotkeyAction::Cancel,
            Self::Recording => matches!(
                action,
                HotkeyAction::Cancel | HotkeyAction::Preview | HotkeyAction::Finish
            ),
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
    /// 붙잡아 둔 등록을 이어받았고 그 누름의 뗌이 아직 오지 않았다. 이 단축키의 누름이 아니었으므로 그 뗌은 버린다 —
    /// `double_tap` 은 뗌만 세어 한 번의 탭으로 친다.
    inherited_press: bool,
}

/// 다른 키가 눌릴 때 함께 눌려 있던 녹음 단축키 하나([`HotkeyRouter::chord`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldHotkey {
    /// 설정 표기.
    pub keys: String,
    /// 그 누름이 화면에 오지 않았다. 등록한 단축키의 누름은 등록기가 가로채므로, 왔으면 단축키로 듣지 않은 누름이다
    /// (Shift 를 먼저 누른 `⇧⌘` 의 `⌘`). 화면이 알 수 없으면(`fn`) `false`.
    pub intercepted: bool,
}

/// 지금 단계에서 등록해 둔, 바쁠 때만 쓰는 단축키.
struct BusyEntry<Id> {
    id: Id,
    hotkey: Hotkey,
    action: HotkeyAction,
    /// 눌림을 받았고 뗌은 아직이다.
    pressed: bool,
}

/// 더는 쓰지 않지만 눌려 있어 붙잡아 둔 등록.
struct Lingering<Id> {
    id: Id,
    hotkey: Hotkey,
    until: Instant,
}

/// 수정 키만 쓴 녹음 단축키의 마지막 누름. 다른 키가 이어 오면 녹음이 아니라 조합이었던 것이 된다.
struct Press<Id> {
    id: Id,
    released_at: Option<Instant>,
    /// 이 누름이 낸 첫 명령의 시각과, 그것이 녹음 시작인지.
    command: Option<(Instant, bool)>,
    /// 떼면서 그 녹음을 끝냈다. 다시 누르면 떨림으로 무시했어도 새 누름이다.
    ended: bool,
    chorded: bool,
}

pub struct HotkeyRouter<R: KeyRegistrar> {
    registrar: R,
    platform: Platform,
    entries: HashMap<R::Id, Entry>,
    /// 바쁠 때만 등록할 단축키([`HotkeyAction::only_while_busy`]). 단계가 허용하는 동안만 `busy_entries`로 올라가
    /// 있다.
    busy_bindings: Vec<(RegisteredHotkey, Hotkey)>,
    busy_entries: Vec<BusyEntry<R::Id>>,
    /// 바쁠 때만 쓰는 키를 누른 채 내리면 키 반복이 그 순간부터 대상 앱에 들어간다(등록기는 누름마다 지금 등록을 본다).
    /// 그래서 뗌이나 [`HELD_KEY_LIMIT`] 가운데 먼저 오는 때까지 등록을 여기 둔다. 명령은 내지 않는다.
    lingering: Vec<Lingering<R::Id>>,
    busy: HotkeyBusy,
    /// 지금 녹음을 시작한 녹음 단축키.
    owner: Option<R::Id>,
    /// `owner` 의 녹음 중에 누른 다른 녹음 단축키와 그 누름의 상태([`CommandKind::StartBlocked`]). 그 단축키의 제 상태에
    /// 섞으면 녹음이 끝난 뒤의 첫 누름이 떨림이나 두 번째 탭으로 읽힌다.
    blocked: Option<(R::Id, RecordTrigger)>,
    press: Option<Press<R::Id>>,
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
            busy_bindings: Vec::new(),
            busy_entries: Vec::new(),
            lingering: Vec::new(),
            busy: HotkeyBusy::Idle,
            owner: None,
            blocked: None,
            press: None,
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
    /// 바쁠 때만 쓰는 단축키는 지금 단계가 허용하지 않으면(hotkeys-profiles.md 「전역 단축키 목록」) 표기만 확인하고,
    /// [`set_busy`](Self::set_busy)가 그 단계로 바꿀 때 등록한다. 눌린 채로 빠지는 것은 `set_busy` 와 같이 붙잡아 둔다.
    pub fn set_bindings(
        &mut self,
        bindings: Vec<RegisteredHotkey>,
        at: Instant,
    ) -> Vec<RegistrationReport> {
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
        for entry in std::mem::take(&mut self.busy_entries) {
            self.drop_busy(entry, at);
        }
        self.busy_bindings.clear();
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
                self.busy_bindings.push((binding.clone(), hotkey));
                let result = if self.busy.allows(&binding.action) {
                    self.register_busy(hotkey, &binding.action)
                } else {
                    Ok(())
                };
                reports.push(RegistrationReport {
                    hotkey: binding,
                    result,
                });
                continue;
            }
            let result = match self.acquire(hotkey) {
                Ok((id, inherited_press)) => {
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
                            inherited_press,
                        },
                    );
                    Ok(())
                }
                Err(e) => Err(e),
            };
            reports.push(RegistrationReport {
                hotkey: binding,
                result,
            });
        }
        self.last = Some((bindings, reports.clone()));
        reports
    }

    fn register_busy(
        &mut self,
        hotkey: Hotkey,
        action: &HotkeyAction,
    ) -> Result<(), RegisterError> {
        let (id, pressed) = self.acquire(hotkey)?;
        self.busy_entries.push(BusyEntry {
            id,
            hotkey,
            action: action.clone(),
            pressed,
        });
        Ok(())
    }

    /// `hotkey` 를 등록한다. 같은 키를 붙잡아 두었으면 그 등록을 이어받고, 그 키가 아직 눌려 있다고 본다(`true`).
    ///
    /// 이어받지 않으면 등록기가 중복으로 거절한다. 내렸다 다시 등록해도 안 된다 — 등록기가 새 등록의 첫 키 반복을 새
    /// 누름으로 알려, 누르고 있던 키가 새 단축키를 실행한다.
    fn acquire(&mut self, hotkey: Hotkey) -> Result<(R::Id, bool), RegisterError> {
        if let Some(i) = self.lingering.iter().position(|l| l.hotkey == hotkey) {
            return Ok((self.lingering.swap_remove(i).id, true));
        }
        self.registrar
            .register(hotkey)
            .map(|id| (id, false))
            .map_err(RegisterError::Backend)
    }

    /// 바쁠 때만 쓰는 단축키를 내린다. 눌려 있으면 [`lingering`](Self::lingering)에 둔다.
    fn drop_busy(&mut self, entry: BusyEntry<R::Id>, at: Instant) {
        if entry.pressed {
            self.lingering.push(Lingering {
                id: entry.id,
                hotkey: entry.hotkey,
                until: at + HELD_KEY_LIMIT,
            });
        } else {
            self.registrar.unregister(entry.id);
        }
    }

    /// 뗌이 오지 않은 채 [`HELD_KEY_LIMIT`] 이 지난 등록을 내린다. 이벤트가 없어도 자주 불러야 한다.
    pub fn sweep(&mut self, now: Instant) {
        let (expired, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.lingering)
            .into_iter()
            .partition(|l| now >= l.until);
        self.lingering = kept;
        for entry in expired {
            self.registrar.unregister(entry.id);
        }
    }

    /// 녹음·처리 중인지(어느 단계인지) 알린다. 그 단계가 허용하는 것을 등록하고 나머지는 내린다([`HotkeyBusy`]). 두 단계
    /// 모두에서 등록되는 것(`cancel`)은 내리지 않고 그대로 둔다. 눌려 있는 것은 뗄 때까지, 길어도 [`HELD_KEY_LIMIT`]
    /// 동안 등록만 남긴다.
    ///
    /// 돌려주는 것은 이번에 등록을 시도한 그 단축키들의 결과다. 상태가 그대로면 비어 있다.
    pub fn set_busy(&mut self, busy: HotkeyBusy, at: Instant) -> Vec<RegistrationReport> {
        if self.busy == busy {
            return Vec::new();
        }
        self.busy = busy;
        let (kept, dropped): (Vec<_>, Vec<_>) = std::mem::take(&mut self.busy_entries)
            .into_iter()
            .partition(|entry| busy.allows(&entry.action));
        self.busy_entries = kept;
        for entry in dropped {
            self.drop_busy(entry, at);
        }
        let missing: Vec<_> = self
            .busy_bindings
            .iter()
            .filter(|(binding, _)| {
                busy.allows(&binding.action)
                    && !self.busy_entries.iter().any(|e| e.action == binding.action)
            })
            .cloned()
            .collect();
        missing
            .into_iter()
            .map(|(binding, hotkey)| RegistrationReport {
                result: self.register_busy(hotkey, &binding.action),
                hotkey: binding,
            })
            .collect()
    }

    /// 녹음이 바깥에서 끝났다(취소, 처리 실패 등). 모든 녹음 단축키를 처음 상태로 되돌린다.
    pub fn recording_ended(&mut self) {
        self.owner = None;
        self.blocked = None;
        for entry in self.entries.values_mut() {
            if let Behavior::Record(trigger) = &mut entry.behavior {
                trigger.recording_ended();
            }
        }
    }

    /// 등록기가 알린 눌림·뗌 하나를 명령으로 바꾼다.
    ///
    /// 녹음은 한 번에 하나다. 한 녹음 단축키가 시작한 녹음이 끝나기 전에는 다른 녹음 단축키가 녹음을 시작하지 못하고
    /// [`CommandKind::StartBlocked`] 만 낸다.
    pub fn on_key(&mut self, id: R::Id, edge: KeyEdge, at: Instant) -> Option<HotkeyCommand> {
        let modifiers_only = self.entries.get(&id).filter(|entry| {
            entry.hotkey.key.is_none() && matches!(entry.behavior, Behavior::Record(_))
        });
        let Some((action, mode)) = modifiers_only.map(|e| (e.action.clone(), e.mode)) else {
            return self.command_for(id, edge, at);
        };
        if edge == KeyEdge::Released && mode == HotkeyMode::DoubleTap {
            let chorded = self.press.as_mut().filter(|p| p.id == id && p.chorded);
            if let Some(press) = chorded {
                // 조합의 뗌은 탭이 아니다.
                press.released_at = Some(at);
                return None;
            }
        }
        let mut command = self.command_for(id, edge, at);
        let issued = command
            .as_ref()
            .map(|c| (c.at, c.kind == CommandKind::Start));
        let own = self.press.as_mut().filter(|press| press.id == id);
        match (edge, own) {
            (KeyEdge::Pressed, own) => {
                if let Some(command) = &mut command {
                    command.held = command.kind == CommandKind::Start;
                }
                match own {
                    // 떨림으로 무시한 누름은 앞 누름이 이어지는 것이다.
                    Some(press)
                        if issued.is_none() && mode != HotkeyMode::DoubleTap && !press.ended =>
                    {
                        press.released_at = None;
                    }
                    _ => {
                        self.press = Some(Press {
                            id,
                            released_at: None,
                            command: issued,
                            ended: false,
                            chorded: false,
                        });
                    }
                }
                command
            }
            (KeyEdge::Released, Some(press)) => {
                press.released_at = Some(at);
                press.ended = command.as_ref().is_some_and(|c| c.held);
                if press.command.is_none() {
                    press.command = issued;
                    return command;
                }
                let started = press.command.filter(|(_, started)| *started);
                let settled = started.filter(|_| self.owner == Some(id));
                command.or_else(|| {
                    settled.map(|(at, _)| HotkeyCommand {
                        action,
                        kind: CommandKind::Settled,
                        at,
                        held: false,
                    })
                })
            }
            (KeyEdge::Released, None) => command,
        }
    }

    /// 다른 키가 눌렸다고 화면이 알렸다. 수정 키만 쓴 녹음 단축키를 누른 채였으면 그 누름은 조합이다: 떨림과 탭으로 세지
    /// 않고, 그 누름이 낸 명령이 있으면 [`CommandKind::Chord`] 를 돌려준다. 녹음을 버릴지는 앱이 정하고
    /// [`recording_ended`](Self::recording_ended)로 알린다.
    ///
    /// `held` 는 그 키가 눌릴 때 화면이 보기에 누르고 있던 녹음 단축키들이다. 마지막 누름이 그 가운데 하나여야 한다 — 다른
    /// 단축키로 말하고 막 뗀 말을 버리면 안 된다. 이미 뗐으면 [`HeldHotkey::intercepted`] 이고 [`CHORD_GRACE`] 안일 때만 그
    /// 누름의 것으로 본다. 한 누름에 한 번만 낸다.
    pub fn chord(&mut self, held: &[HeldHotkey], at: Instant) -> Option<HotkeyCommand> {
        let press = self.press.as_mut().filter(|press| !press.chorded)?;
        let entry = self.entries.get_mut(&press.id)?;
        let named = held
            .iter()
            .find(|h| parse_keys(&h.keys, self.platform).is_ok_and(|keys| keys == entry.hotkey))?;
        if press.released_at.is_some_and(|released| {
            !named.intercepted || at.saturating_duration_since(released) > CHORD_GRACE
        }) {
            return None;
        }
        press.chorded = true;
        let (id, command) = (press.id, press.command);
        self.blocked = self.blocked.take().filter(|(blocked, _)| *blocked != id);
        if let Behavior::Record(trigger) = &mut entry.behavior {
            trigger.forget_press();
        }
        command.map(|(at, _)| HotkeyCommand {
            action: entry.action.clone(),
            kind: CommandKind::Chord,
            at,
            held: false,
        })
    }

    fn command_for(&mut self, id: R::Id, edge: KeyEdge, at: Instant) -> Option<HotkeyCommand> {
        if let Some(i) = self.lingering.iter().position(|l| l.id == id) {
            if edge == KeyEdge::Released {
                self.lingering.swap_remove(i);
                self.registrar.unregister(id);
            }
            return None;
        }
        if let Some(entry) = self.busy_entries.iter_mut().find(|e| e.id == id) {
            entry.pressed = edge == KeyEdge::Pressed;
            return entry.pressed.then(|| HotkeyCommand {
                action: entry.action.clone(),
                kind: CommandKind::Trigger,
                at,
                held: false,
            });
        }
        if self.owner.is_some_and(|owner| owner != id) {
            if let Some(Entry {
                action,
                mode,
                behavior: Behavior::Record(_),
                ..
            }) = self.entries.get(&id)
            {
                let (_, trigger) = match &mut self.blocked {
                    Some(blocked) if blocked.0 == id => blocked,
                    blocked => blocked.insert((id, RecordTrigger::new(*mode))),
                };
                trigger.on_edge(edge, at)?;
                trigger.recording_ended();
                return Some(HotkeyCommand {
                    action: action.clone(),
                    kind: CommandKind::StartBlocked,
                    at,
                    held: false,
                });
            }
        }
        let entry = self.entries.get_mut(&id)?;
        if std::mem::take(&mut entry.inherited_press) && edge == KeyEdge::Released {
            return None;
        }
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
                    self.blocked = None;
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
    /// 등록기와 대체 경로 양쪽에서 들어와도 녹음 상태는 하나다. 바쁠 때만 쓰는 동작은 지금 단계가 허용할 때만 낸다.
    pub fn on_action(
        &mut self,
        action: &HotkeyAction,
        edge: KeyEdge,
        at: Instant,
    ) -> Option<HotkeyCommand> {
        if action.only_while_busy() {
            let bound = self.busy_bindings.iter().any(|(b, _)| b.action == *action);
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
        let reports = r.set_bindings(defaults(), Instant::now());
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
        r.set_bindings(defaults(), Instant::now());
        let escape = hk(Modifiers::empty(), Key::Escape);

        let reports = r.set_busy(HotkeyBusy::Recording, Instant::now());
        assert!(reports.iter().all(|rep| rep.result.is_ok()));
        let id = r.registrar().id_of(escape);
        let now = Instant::now();
        assert_eq!(
            r.on_key(id, Pressed, now).strip(),
            cmd(HotkeyAction::Cancel, CommandKind::Trigger)
        );
        assert_eq!(r.on_key(id, Released, now).strip(), None);

        r.set_busy(HotkeyBusy::Idle, Instant::now());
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
        let reports = r.set_bindings(bindings, Instant::now());
        assert!(reports.iter().all(|rep| rep.result.is_ok()), "{reports:?}");
        let tab = hk(Modifiers::empty(), Key::Tab);
        assert!(!r.registrar().live.values().any(|h| *h == tab));

        r.set_busy(HotkeyBusy::Recording, Instant::now());
        let id = r.registrar().id_of(tab);
        let now = Instant::now();
        assert_eq!(
            r.on_key(id, Pressed, now).strip(),
            cmd(HotkeyAction::Preview, CommandKind::Trigger)
        );
        r.on_key(id, Released, now);
        assert_eq!(
            r.on_action(&HotkeyAction::Preview, Pressed, now).strip(),
            cmd(HotkeyAction::Preview, CommandKind::Trigger)
        );
        r.set_busy(HotkeyBusy::Idle, Instant::now());
        assert!(!r.registrar().live.values().any(|h| *h == tab));
        assert_eq!(
            r.on_action(&HotkeyAction::Preview, Pressed, now).strip(),
            None
        );
    }

    /// 미리보기 패널만 열린 동안(D-59)은 `cancel` 만 등록하고 `Tab` 은 등록하지 않는다. 녹음 중(`Recording`)에서 넘어오면
    /// `cancel` 은 내리지 않고 그대로 두고(같은 등록), `Tab` 만 내린다.
    #[test]
    fn only_cancel_is_registered_while_only_the_panel_is_open() {
        let mut r = router();
        let mut bindings = defaults();
        bindings.push(binding(HotkeyAction::Preview, "tab", HotkeyMode::Hybrid));
        r.set_bindings(bindings, Instant::now());
        let (escape, tab) = (
            hk(Modifiers::empty(), Key::Escape),
            hk(Modifiers::empty(), Key::Tab),
        );
        let now = Instant::now();

        let reports = r.set_busy(HotkeyBusy::CancelOnly, Instant::now());
        assert_eq!(reports.len(), 1, "{reports:?}");
        assert!(live(&r, escape));
        assert!(!live(&r, tab));
        let id = r.registrar().id_of(escape);
        assert_eq!(
            r.on_key(id, Pressed, now).strip(),
            cmd(HotkeyAction::Cancel, CommandKind::Trigger)
        );
        r.on_key(id, Released, now);
        assert_eq!(
            r.on_action(&HotkeyAction::Preview, Pressed, now).strip(),
            None
        );
        assert_eq!(
            r.on_action(&HotkeyAction::Cancel, Pressed, now).strip(),
            cmd(HotkeyAction::Cancel, CommandKind::Trigger)
        );

        r.set_busy(HotkeyBusy::Recording, Instant::now());
        assert!(live(&r, tab));
        assert_eq!(
            r.registrar().id_of(escape),
            id,
            "cancel 은 다시 등록하지 않는다"
        );
        r.set_busy(HotkeyBusy::CancelOnly, Instant::now());
        assert!(!live(&r, tab));
        assert_eq!(r.registrar().id_of(escape), id);
        r.set_busy(HotkeyBusy::Idle, Instant::now());
        assert!(!live(&r, escape));
    }

    /// D-20: 선택 텍스트 빼기 `Backspace` 는 선택을 맥락으로 넣은 녹음 중(`Selection`)에만 등록한다. 선택이 없는 녹음(`Recording`)·
    /// 처리 중(`CancelOnly`)에는 내린다 — 패널이 키를 가진 동안 패널의 `Backspace`(조각 지우기)를 삼키지 않게.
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
        let reports = r.set_bindings(bindings, Instant::now());
        assert!(reports.iter().all(|rep| rep.result.is_ok()), "{reports:?}");
        let backspace = parse_keys(talkloft_config::DROP_SELECTION_KEYS, Platform::MacOs).unwrap();
        let (escape, tab) = (
            hk(Modifiers::empty(), Key::Escape),
            hk(Modifiers::empty(), Key::Tab),
        );
        let now = Instant::now();

        for level in [
            HotkeyBusy::Idle,
            HotkeyBusy::CancelOnly,
            HotkeyBusy::Recording,
        ] {
            r.set_busy(level, Instant::now());
            assert!(!live(&r, backspace), "{level:?}");
            assert_eq!(
                r.on_action(&HotkeyAction::DropSelection, Pressed, now)
                    .strip(),
                None,
                "{level:?}"
            );
        }

        r.set_busy(HotkeyBusy::Selection, Instant::now());
        assert!(live(&r, backspace) && live(&r, escape) && live(&r, tab));
        let id = r.registrar().id_of(backspace);
        assert_eq!(
            r.on_key(id, Pressed, now).strip(),
            cmd(HotkeyAction::DropSelection, CommandKind::Trigger)
        );
        r.on_key(id, Released, now);
        let escape_id = r.registrar().id_of(escape);
        // 빼고 나면(`Recording`) `Backspace` 만 내리고 `cancel` 은 그대로 둔다.
        r.set_busy(HotkeyBusy::Recording, Instant::now());
        assert!(!live(&r, backspace));
        assert_eq!(r.registrar().id_of(escape), escape_id);
        assert!(live(&r, tab));
    }

    #[test]
    fn set_busy_twice_does_not_double_register() {
        let mut r = router();
        r.set_bindings(defaults(), Instant::now());
        r.set_busy(HotkeyBusy::Recording, Instant::now());
        let reports = r.set_busy(HotkeyBusy::Recording, Instant::now());
        assert!(reports.is_empty(), "{reports:?}");
        assert_eq!(r.registrar().live.len(), 4);
    }

    #[test]
    fn bad_keys_are_reported_and_the_rest_still_register() {
        let mut r = router();
        let reports = r.set_bindings(
            vec![
                binding(HotkeyAction::Record, "right_option", HotkeyMode::Hybrid),
                binding(HotkeyAction::FixLast, "hyper+f", HotkeyMode::Hybrid),
            ],
            Instant::now(),
        );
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
        let reports = r.set_bindings(
            vec![
                binding(HotkeyAction::PasteLast, "cmd+e", HotkeyMode::Hybrid),
                binding(HotkeyAction::FixLast, "win+e", HotkeyMode::Hybrid),
            ],
            Instant::now(),
        );
        assert!(reports[0].result.is_ok());
        assert!(matches!(reports[1].result, Err(RegisterError::Backend(_))));
    }

    #[test]
    fn record_hotkey_follows_its_mode() {
        let mut r = router();
        r.set_bindings(defaults(), Instant::now());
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
        r.set_bindings(defaults(), Instant::now());
        let id = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);

        let start = r.on_key(id, Pressed, at(0)).unwrap();
        assert!(start.held, "아직 누르고 있다");
        let held = r.on_key(id, Released, at(2000)).unwrap();
        assert_eq!((held.kind, held.held), (CommandKind::Stop, true));

        assert_eq!(
            r.on_key(id, Pressed, at(3000)).unwrap().kind,
            CommandKind::Start
        );
        let settled = r.on_key(id, Released, at(3100)).unwrap();
        assert_eq!(
            (settled.kind, settled.at),
            (CommandKind::Settled, at(3000)),
            "짧은 탭은 핸즈프리"
        );
        let tapped = r.on_key(id, Pressed, at(6000)).unwrap();
        assert_eq!((tapped.kind, tapped.held), (CommandKind::Stop, false));
    }

    #[test]
    fn instant_actions_fire_on_press_only() {
        let mut r = router();
        r.set_bindings(defaults(), Instant::now());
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
        r.set_bindings(defaults(), Instant::now());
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
        assert_eq!(
            r.on_key(profile, Released, ms(50)).strip(),
            cmd(ai.clone(), CommandKind::Settled)
        );
        assert_eq!(
            r.on_key(record, Pressed, ms(1000)).strip(),
            cmd(HotkeyAction::Record, CommandKind::StartBlocked)
        );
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

    /// 다른 녹음 단축키가 시작한 녹음 중의 누름은 [`CommandKind::StartBlocked`] 하나만 내고, 그 단축키의 상태는 건드리지
    /// 않는다. 녹음이 끝난 뒤에는 누른 적이 없는 것과 같다.
    #[test]
    fn a_blocked_start_leaves_no_state_behind() {
        for mode in [
            HotkeyMode::Hybrid,
            HotkeyMode::PushToTalk,
            HotkeyMode::Toggle,
        ] {
            let mut r = router();
            let t0 = Instant::now();
            let ms = |n| t0 + Duration::from_millis(n);
            r.set_bindings(
                vec![
                    binding(HotkeyAction::Record, "right_option", mode),
                    binding(HotkeyAction::EditSelection, "right_cmd", HotkeyMode::Toggle),
                ],
                t0,
            );
            let record = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
            let edit = r.registrar().id_of(hk(Modifiers::CMD_RIGHT, None));
            r.on_key(edit, Pressed, ms(0));
            r.on_key(edit, Released, ms(50));
            assert_eq!(
                r.on_key(record, Pressed, ms(1000)).strip(),
                cmd(HotkeyAction::Record, CommandKind::StartBlocked),
                "{mode:?}"
            );
            assert_eq!(r.on_key(record, Pressed, ms(1100)), None, "{mode:?}: 떨림");
            assert_eq!(r.on_key(record, Released, ms(1200)), None, "{mode:?}");
            // 시작한 단축키는 그대로 끝낸다.
            assert_eq!(
                r.on_key(edit, Pressed, ms(1300)).strip(),
                cmd(HotkeyAction::EditSelection, CommandKind::Stop),
                "{mode:?}"
            );
            assert_eq!(
                r.on_key(record, Pressed, ms(1400)).strip(),
                cmd(HotkeyAction::Record, CommandKind::Start),
                "{mode:?}"
            );
        }
    }

    fn held(keys: &str) -> HeldHotkey {
        HeldHotkey {
            keys: keys.into(),
            intercepted: true,
        }
    }

    fn seen(keys: &str) -> HeldHotkey {
        HeldHotkey {
            intercepted: false,
            ..held(keys)
        }
    }

    /// 수정 키만 쓴 단축키 둘과 조합 하나를 같은 방식으로 등록한 라우터.
    fn chordable(mode: HotkeyMode, t0: Instant) -> (HotkeyRouter<FakeRegistrar>, u32, u32, u32) {
        let mut r = router();
        r.set_bindings(
            vec![
                binding(HotkeyAction::Record, "right_option", mode),
                binding(HotkeyAction::Profile("ai".into()), "right_cmd", mode),
                binding(HotkeyAction::EditSelection, "ctrl+alt+e", mode),
            ],
            t0,
        );
        let record = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        let profile = r.registrar().id_of(hk(Modifiers::CMD_RIGHT, None));
        let edit = r
            .registrar()
            .id_of(hk(Modifiers::CTRL | Modifiers::OPT, Key::E));
        (r, record, profile, edit)
    }

    /// 누른 채 다른 키가 오면 그 누름의 시작을 가리키는 [`CommandKind::Chord`] 를 한 번 낸다. 앱이 버린 뒤에는 떼도 아무
    /// 일이 없고, 바로 다시 눌러도 새 녹음이다.
    #[test]
    fn a_key_after_a_modifier_only_press_makes_it_a_chord() {
        for mode in [
            HotkeyMode::Hybrid,
            HotkeyMode::PushToTalk,
            HotkeyMode::Toggle,
        ] {
            let t0 = Instant::now();
            let ms = |n| t0 + Duration::from_millis(n);
            let (mut r, _, profile, _) = chordable(mode, t0);
            let ai = HotkeyAction::Profile("ai".into());
            let start = r.on_key(profile, Pressed, ms(0)).unwrap();
            assert_eq!((start.kind, start.held), (CommandKind::Start, true));
            let chord = r
                .chord(&[held("right_option"), held("right_cmd")], ms(60))
                .unwrap();
            assert_eq!((&chord.action, chord.kind), (&ai, CommandKind::Chord));
            assert_eq!(chord.at, start.at, "{mode:?}");
            assert_eq!(
                r.chord(&[held("right_option"), held("right_cmd")], ms(70)),
                None,
                "{mode:?}: 한 번만"
            );
            r.recording_ended();
            assert_eq!(r.on_key(profile, Released, ms(900)), None, "{mode:?}");
            // 떨림으로 보지 않는다.
            assert_eq!(
                r.on_key(profile, Pressed, ms(950)).strip(),
                cmd(ai, CommandKind::Start)
            );
        }
    }

    /// 알림은 화면을 거쳐 와 뗌보다 늦을 수 있다. 수정 키가 실린 키면 잠깐은 그 누름의 것이다. 오래 지났거나 수정 키가
    /// 없던 키면 이미 끝난 누름이다.
    #[test]
    fn a_late_chord_belongs_to_the_press_just_released() {
        for (mode, after) in [
            (HotkeyMode::Hybrid, CommandKind::Settled),
            (HotkeyMode::Toggle, CommandKind::Settled),
            (HotkeyMode::PushToTalk, CommandKind::Stop),
        ] {
            let t0 = Instant::now();
            let ms = |n| t0 + Duration::from_millis(n);
            for (key, late, found) in [
                (held("right_option"), 500, true),
                (held("right_option"), 501, false),
                (seen("right_option"), 1, false),
            ] {
                let what = format!("{mode:?} {key:?} {late}");
                let (mut r, record, _, _) = chordable(mode, t0);
                let start = r.on_key(record, Pressed, ms(0)).unwrap();
                assert_eq!(
                    r.on_key(record, Released, ms(80)).strip(),
                    cmd(HotkeyAction::Record, after)
                );
                let chord = r.chord(&[key], ms(80 + late));
                assert_eq!(chord.map(|c| c.at), found.then_some(start.at), "{what}");
            }
        }
    }

    /// 화면이 알아본 단축키의 누름만 조합이 된다. 다른 단축키로 말하고 막 뗀 것은 그대로다. 둘을 함께 누르고 있으면 그 가운데
    /// 누름을 낸 것이다.
    #[test]
    fn a_chord_belongs_only_to_a_hotkey_the_panel_named() {
        for mode in [
            HotkeyMode::Hybrid,
            HotkeyMode::PushToTalk,
            HotkeyMode::Toggle,
        ] {
            let t0 = Instant::now();
            let ms = |n| t0 + Duration::from_millis(n);
            for released in [false, true] {
                let what = format!("{mode:?} released={released}");
                let (mut r, record, _, _) = chordable(mode, t0);
                let start = r.on_key(record, Pressed, ms(0)).unwrap();
                if released {
                    r.on_key(record, Released, ms(900));
                }
                for other in [vec![], vec![held("right_cmd")], vec![seen("right_cmd")]] {
                    assert_eq!(r.chord(&other, ms(960)), None, "{what} {other:?}");
                }
                for (first, second) in [(0, 1), (1, 0)] {
                    let both = [held("right_alt"), seen("right_cmd")];
                    let both = [both[first].clone(), both[second].clone()];
                    let mut r = chordable(mode, t0).0;
                    r.on_key(record, Pressed, ms(0)).unwrap();
                    let chord = r.chord(&both, ms(100)).unwrap();
                    assert_eq!((chord.at, chord.action), (start.at, HotkeyAction::Record));
                }
            }
        }
    }

    /// 누른 채 말하고 뗀 말은 끝났다. 떨림 안에 다시 누른 것이 조합이어도 그 말을 가리키지 않는다.
    #[test]
    fn a_chord_does_not_reach_the_words_before_its_press() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let (mut r, record, _, _) = chordable(HotkeyMode::PushToTalk, t0);
        r.on_key(record, Pressed, ms(0)).unwrap();
        let stop = r.on_key(record, Released, ms(300)).unwrap();
        assert_eq!((stop.kind, stop.held), (CommandKind::Stop, true));
        assert_eq!(r.on_key(record, Pressed, ms(400)), None, "떨림");
        assert_eq!(r.chord(&[held("right_option")], ms(440)), None);
        assert_eq!(r.on_key(record, Released, ms(480)), None);
        assert_eq!(
            r.on_key(record, Pressed, ms(600)).strip(),
            cmd(HotkeyAction::Record, CommandKind::Start)
        );
    }

    /// 화면은 설정의 정규 표기를 보낸다. 등록한 표기와 이름이 달라도 같은 단축키다.
    #[test]
    fn a_chord_is_named_in_the_canonical_notation() {
        for keys in [
            "right_option",
            "option",
            "cmd",
            "left_ctrl",
            "shift+ctrl",
            "fn",
            "fn+right_shift",
        ] {
            let t0 = Instant::now();
            let mut r = router();
            r.set_bindings(
                vec![binding(HotkeyAction::Record, keys, HotkeyMode::Hybrid)],
                t0,
            );
            let hotkey = parse_keys(keys, Platform::MacOs).unwrap();
            let id = r.registrar().id_of(hotkey);
            r.on_key(id, Pressed, t0).unwrap();
            let canonical = talkloft_config::hotkey::modifiers_only(keys).unwrap();
            assert!(r.chord(&[seen(&canonical)], t0).is_some(), "{canonical}");
        }
    }

    /// `double_tap` 은 조합의 뗌을 탭으로 세지 않는다. `⌥←` 를 거듭 눌러도 시작하지 않고, 조합 앞의 탭과도 짝이 되지 않는다.
    #[test]
    fn a_chord_is_not_a_tap() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        // 알림이 뗌보다 먼저 온다.
        let (mut r, record, _, _) = chordable(HotkeyMode::DoubleTap, t0);
        r.on_key(record, Pressed, ms(0));
        r.on_key(record, Released, ms(50));
        for n in 0..4 {
            assert_eq!(r.on_key(record, Pressed, ms(100 + n * 100)), None);
            assert_eq!(
                r.chord(
                    &[held("right_option"), held("right_cmd")],
                    ms(120 + n * 100)
                ),
                None,
                "한 일이 없다"
            );
            assert_eq!(r.on_key(record, Released, ms(150 + n * 100)), None);
        }
        // 뒤에 오면 그 탭을 지운다.
        r.on_key(record, Pressed, ms(600));
        r.on_key(record, Released, ms(640));
        assert_eq!(
            r.chord(&[held("right_option"), held("right_cmd")], ms(650)),
            None
        );
        r.on_key(record, Pressed, ms(700));
        assert_eq!(r.on_key(record, Released, ms(740)), None);
        // 이어진 탭은 짝이 된다. 그 탭이 조합이었다고 늦게 알려 오면 시작한 명령을 가리킨다.
        r.on_key(record, Pressed, ms(800));
        let start = r.on_key(record, Released, ms(840)).unwrap();
        assert_eq!((start.kind, start.held), (CommandKind::Start, false));
        let chord = r
            .chord(&[held("right_option"), held("right_cmd")], ms(850))
            .unwrap();
        assert_eq!((chord.kind, chord.at), (CommandKind::Chord, start.at));
    }

    /// 두 번 탭으로 녹음하는 중의 조합은 녹음을 건드리지 않고, 그 뒤의 두 번 탭이 끝낸다.
    #[test]
    fn a_chord_during_a_double_tap_recording_keeps_it() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let (mut r, record, _, _) = chordable(HotkeyMode::DoubleTap, t0);
        let tap = |r: &mut HotkeyRouter<FakeRegistrar>, n| {
            r.on_key(record, Pressed, ms(n));
            r.on_key(record, Released, ms(n + 40)).strip()
        };
        tap(&mut r, 0);
        assert_eq!(
            tap(&mut r, 100),
            cmd(HotkeyAction::Record, CommandKind::Start)
        );
        r.on_key(record, Pressed, ms(1000));
        assert_eq!(
            r.chord(&[held("right_option"), held("right_cmd")], ms(1020)),
            None
        );
        r.on_key(record, Released, ms(1040));
        assert_eq!(tap(&mut r, 1100), None);
        assert_eq!(
            tap(&mut r, 1200),
            cmd(HotkeyAction::Record, CommandKind::Stop)
        );
    }

    /// 녹음을 끝낸 누름과 다른 단축키의 녹음에 막힌 누름도 그 명령을 가리킨다. 무엇을 되돌릴지는 앱이 안다.
    #[test]
    fn a_chord_names_the_command_of_its_own_press() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let (mut r, record, profile, _) = chordable(HotkeyMode::Hybrid, t0);
        r.on_key(record, Pressed, ms(0));
        r.on_key(record, Released, ms(50));
        let blocked = r.on_key(profile, Pressed, ms(1000)).unwrap();
        assert_eq!(
            (blocked.kind, blocked.held),
            (CommandKind::StartBlocked, false)
        );
        assert_eq!(
            r.chord(&[held("right_option"), held("right_cmd")], ms(1050))
                .unwrap()
                .at,
            blocked.at
        );
        assert_eq!(r.on_key(profile, Released, ms(1100)), None);
        let stop = r.on_key(record, Pressed, ms(2000)).unwrap();
        assert_eq!(stop.kind, CommandKind::Stop);
        assert_eq!(
            r.chord(&[held("right_option"), held("right_cmd")], ms(2050))
                .unwrap()
                .at,
            stop.at
        );
        assert_eq!(r.on_key(record, Released, ms(2100)), None);
    }

    /// 떨림으로 다시 눌린 것은 앞 누름이 이어지는 것이다.
    #[test]
    fn a_bounce_does_not_hide_the_press_from_a_chord() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let (mut r, record, _, _) = chordable(HotkeyMode::Hybrid, t0);
        let start = r.on_key(record, Pressed, ms(0)).unwrap();
        r.on_key(record, Released, ms(10));
        assert_eq!(r.on_key(record, Pressed, ms(20)), None);
        assert_eq!(
            r.chord(&[seen("right_option")], ms(1000)).map(|c| c.at),
            Some(start.at)
        );
    }

    /// 다른 키가 든 단축키의 누름은 조합이 되지 않는다.
    #[test]
    fn a_hotkey_with_a_key_is_never_a_chord() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let (mut r, _, _, edit) = chordable(HotkeyMode::Hybrid, t0);
        let start = r.on_key(edit, Pressed, ms(0)).unwrap();
        assert!(!start.held);
        assert_eq!(
            r.chord(&[held("right_option"), held("right_cmd")], ms(50)),
            None
        );
        assert_eq!(r.on_key(edit, Released, ms(100)), None, "Settled 도 없다");
        assert_eq!(
            r.chord(&[held("right_option"), held("right_cmd")], ms(110)),
            None
        );
    }

    /// `double_tap` 은 두 번 탭해야 시작하려 한 것이다. 앞 녹음 중의 탭은 다음 녹음의 탭과 짝이 되지 않는다.
    #[test]
    fn a_double_tap_key_is_blocked_on_the_second_tap() {
        let mut r = router();
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        r.set_bindings(
            vec![
                binding(HotkeyAction::Record, "right_option", HotkeyMode::DoubleTap),
                binding(HotkeyAction::EditSelection, "right_cmd", HotkeyMode::Toggle),
            ],
            t0,
        );
        let record = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        let edit = r.registrar().id_of(hk(Modifiers::CMD_RIGHT, None));
        let tap = |r: &mut HotkeyRouter<FakeRegistrar>, at| {
            r.on_key(record, Pressed, ms(at));
            r.on_key(record, Released, ms(at + 50)).strip()
        };
        r.on_key(edit, Pressed, ms(0));
        assert_eq!(tap(&mut r, 1000), None);
        assert_eq!(
            tap(&mut r, 1200),
            cmd(HotkeyAction::Record, CommandKind::StartBlocked)
        );
        assert_eq!(tap(&mut r, 1400), None);
        // 앞 녹음이 끝나고 바로 시작한 다음 녹음에서도 짝이 되지 않는다.
        r.on_key(edit, Pressed, ms(1500));
        r.on_key(edit, Pressed, ms(2000));
        assert_eq!(tap(&mut r, 2050), None);
        r.on_key(edit, Pressed, ms(2500));
        assert_eq!(tap(&mut r, 2600), None);
        assert_eq!(
            tap(&mut r, 2800),
            cmd(HotkeyAction::Record, CommandKind::Start)
        );
    }

    #[test]
    fn recording_ended_releases_the_owner() {
        let mut r = router();
        r.set_bindings(defaults(), Instant::now());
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

    /// 녹음 단축키를 누른 채 다른 길(`Enter`, 알약의 「완료」)로 끝냈으면 그 키를 떼도 명령이 없고, 다음 누름이 새
    /// 녹음을 시작한다.
    #[test]
    fn releasing_the_record_key_after_the_recording_ended_does_nothing() {
        for mode in [
            HotkeyMode::Hybrid,
            HotkeyMode::PushToTalk,
            HotkeyMode::Toggle,
        ] {
            let mut r = router();
            let t0 = Instant::now();
            let ms = |n| t0 + Duration::from_millis(n);
            r.set_bindings(
                vec![binding(HotkeyAction::Record, "right_option", mode)],
                t0,
            );
            let id = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
            assert_eq!(
                r.on_key(id, Pressed, ms(0)).strip(),
                cmd(HotkeyAction::Record, CommandKind::Start),
                "{mode:?}"
            );
            r.recording_ended();
            assert_eq!(r.on_key(id, Released, ms(2000)), None, "{mode:?}");
            assert_eq!(
                r.on_key(id, Pressed, ms(3000)).strip(),
                cmd(HotkeyAction::Record, CommandKind::Start),
                "{mode:?}"
            );
        }
    }

    #[test]
    fn set_bindings_replaces_previous_registrations() {
        let mut r = router();
        r.set_bindings(defaults(), Instant::now());
        let old = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        r.set_bindings(
            vec![binding(
                HotkeyAction::Record,
                "ctrl+alt+space",
                HotkeyMode::PushToTalk,
            )],
            Instant::now(),
        );
        assert_eq!(r.registrar().live.len(), 1);
        assert_eq!(r.on_key(old, Pressed, Instant::now()).strip(), None);
    }

    #[test]
    fn set_bindings_while_busy_keeps_cancel_registered() {
        let mut r = router();
        r.set_busy(HotkeyBusy::Recording, Instant::now());
        r.set_bindings(defaults(), Instant::now());
        assert!(r
            .registrar()
            .live
            .values()
            .any(|h| *h == hk(Modifiers::empty(), Key::Escape)));
    }

    #[test]
    fn commands_carry_the_time_the_edge_was_received() {
        let mut r = router();
        r.set_bindings(defaults(), Instant::now());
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
        r.set_busy(HotkeyBusy::Recording, Instant::now());
        let first = r.set_bindings(defaults(), Instant::now());
        let calls = r.registrar().calls;
        let again = r.set_bindings(defaults(), Instant::now());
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
        r.set_bindings(defaults(), Instant::now());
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
        let reports = r.set_bindings(changed, Instant::now());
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
        r.set_bindings(defaults(), Instant::now());
        let old = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        let mut changed = defaults();
        changed[0] = binding(HotkeyAction::Record, "right_option", HotkeyMode::Toggle);
        r.set_bindings(changed, Instant::now());
        let new = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        assert_ne!(old, new);
        assert_eq!(r.on_key(old, Pressed, Instant::now()).strip(), None);
        assert_eq!(r.registrar().live.len(), 3);
    }

    #[test]
    fn moving_a_key_to_another_action_unregisters_it_first() {
        let mut r = router();
        r.set_bindings(defaults(), Instant::now());
        let mut changed = defaults();
        // paste_last 의 키를 fix_last 로 옮긴다. 옛 등록을 먼저 내리지 않으면 중복으로 거절된다.
        changed[2] = binding(HotkeyAction::FixLast, "ctrl+alt+v", HotkeyMode::Hybrid);
        let reports = r.set_bindings(changed, Instant::now());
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
        r.set_bindings(defaults(), Instant::now());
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
        r.set_bindings(defaults(), Instant::now());
        let now = Instant::now();
        assert_eq!(
            r.on_action(&HotkeyAction::Cancel, Pressed, now).strip(),
            None
        );
        r.set_busy(HotkeyBusy::Recording, Instant::now());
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
        let reports = r.set_bindings(defaults(), Instant::now());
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
        let reports = r.set_bindings(defaults(), Instant::now());
        assert!(reports.iter().all(|rep| rep.result.is_ok()), "{reports:?}");
        let record = r.registrar().id_of(hk(Modifiers::OPT_RIGHT, None));
        assert_eq!(
            r.on_key(record, Pressed, ms(1000)).strip(),
            cmd(HotkeyAction::Record, CommandKind::StartBlocked),
            "다른 녹음 단축키가 녹음을 새로 시작하지 않는다"
        );
        // 성공해 있던 단축키는 내리지 않아 녹음 상태가 이어진다.
        assert_eq!(r.registrar().id_of(hk(Modifiers::CMD_RIGHT, None)), profile);
        assert_eq!(
            r.on_key(profile, Pressed, ms(4000)).strip(),
            cmd(ai, CommandKind::Stop)
        );
        // 모두 성공한 뒤에는 다시 같은 목록이 와도 등록을 건드리지 않는다.
        let calls = r.registrar().calls;
        r.set_bindings(defaults(), Instant::now());
        assert_eq!(r.registrar().calls, calls);
    }

    #[test]
    fn a_bad_key_notation_is_not_retried() {
        let mut r = router();
        // `cancel`이 올라가 있어, 목록을 다시 처리하면 등록기 호출이 생긴다.
        r.set_busy(HotkeyBusy::Recording, Instant::now());
        let mut list = defaults();
        list.push(binding(
            HotkeyAction::FixLast,
            "hyper+f",
            HotkeyMode::Hybrid,
        ));
        r.set_bindings(list.clone(), Instant::now());
        let calls = r.registrar().calls;
        // 표기 오류는 다시 해도 같다. 같은 목록이면 등록을 건드리지 않는다.
        let reports = r.set_bindings(list, Instant::now());
        assert_eq!(r.registrar().calls, calls);
        assert!(matches!(reports[4].result, Err(RegisterError::Keys(_))));
    }

    /// 바쁠 때만 등록하는 키를 모두 담은 목록.
    fn with_busy_keys() -> Vec<RegisteredHotkey> {
        let mut bindings = defaults();
        bindings.push(binding(HotkeyAction::Preview, "tab", HotkeyMode::Hybrid));
        bindings.push(binding(HotkeyAction::Finish, "enter", HotkeyMode::Hybrid));
        bindings.push(binding(
            HotkeyAction::DropSelection,
            talkloft_config::DROP_SELECTION_KEYS,
            HotkeyMode::Hybrid,
        ));
        bindings
    }

    fn live(r: &HotkeyRouter<FakeRegistrar>, hotkey: Hotkey) -> bool {
        r.registrar().live.values().any(|h| *h == hotkey)
    }

    fn tab() -> Hotkey {
        hk(Modifiers::empty(), Key::Tab)
    }

    /// `Recording` 에서 `Tab` 을 누른 채인 라우터와 그 등록.
    fn holding_tab(t0: Instant) -> (HotkeyRouter<FakeRegistrar>, u32) {
        let mut r = router();
        r.set_bindings(with_busy_keys(), t0);
        r.set_busy(HotkeyBusy::Recording, t0);
        let id = r.registrar().id_of(tab());
        assert_eq!(
            r.on_key(id, Pressed, t0).strip(),
            cmd(HotkeyAction::Preview, CommandKind::Trigger)
        );
        (r, id)
    }

    #[test]
    fn processing_intercepts_only_cancel() {
        let mut r = router();
        let t0 = Instant::now();
        let escape = hk(Modifiers::empty(), Key::Escape);
        r.set_bindings(with_busy_keys(), t0);
        r.set_busy(HotkeyBusy::Recording, t0);
        let id = r.registrar().id_of(escape);
        assert!(live(&r, tab()));

        r.set_busy(HotkeyBusy::CancelOnly, t0);
        assert!(!live(&r, tab()));
        assert_eq!(r.registrar().id_of(escape), id);
        assert_eq!(
            r.on_action(&HotkeyAction::Preview, Pressed, t0).strip(),
            None
        );
    }

    #[test]
    fn finish_is_registered_only_while_recording() {
        let mut r = router();
        let t0 = Instant::now();
        let enter = hk(Modifiers::empty(), Key::Return);
        r.set_bindings(with_busy_keys(), t0);
        for (busy, registered) in [
            (HotkeyBusy::Recording, true),
            (HotkeyBusy::CancelOnly, false),
            (HotkeyBusy::Selection, true),
            (HotkeyBusy::Idle, false),
        ] {
            r.set_busy(busy, t0);
            assert_eq!(live(&r, enter), registered, "{busy:?}");
            let expected = registered.then_some((HotkeyAction::Finish, CommandKind::Trigger));
            assert_eq!(
                r.on_action(&HotkeyAction::Finish, Pressed, t0).strip(),
                expected,
                "{busy:?}"
            );
        }
        r.set_busy(HotkeyBusy::Recording, t0);
        let id = r.registrar().id_of(enter);
        assert_eq!(
            r.on_key(id, Pressed, t0).strip(),
            cmd(HotkeyAction::Finish, CommandKind::Trigger)
        );
    }

    #[test]
    fn a_held_busy_key_stays_registered_until_release() {
        let t0 = Instant::now();
        let (mut r, id) = holding_tab(t0);
        r.set_busy(HotkeyBusy::Idle, t0);
        assert_eq!(r.registrar().id_of(tab()), id);
        // 누르지 않은 `cancel` 은 바로 내린다.
        assert!(!live(&r, hk(Modifiers::empty(), Key::Escape)));

        assert_eq!(r.on_key(id, Pressed, t0), None);
        assert!(live(&r, tab()));
        assert_eq!(r.on_key(id, Released, t0), None);
        assert!(!live(&r, tab()));
    }

    /// 눌렀다 뗀 키는 붙잡지 않는다.
    #[test]
    fn a_tapped_busy_key_is_unregistered_at_once() {
        let t0 = Instant::now();
        let (mut r, id) = holding_tab(t0);
        r.on_key(id, Released, t0);
        r.set_busy(HotkeyBusy::Idle, t0);
        assert!(!live(&r, tab()));
    }

    /// `Backspace` 로 선택을 빼면 앱이 곧바로 단계를 내린다. 그때 키는 아직 눌려 있다.
    #[test]
    fn a_held_backspace_outlives_the_selection_it_dropped() {
        let t0 = Instant::now();
        let mut r = router();
        r.set_bindings(with_busy_keys(), t0);
        r.set_busy(HotkeyBusy::Selection, t0);
        let backspace = parse_keys(talkloft_config::DROP_SELECTION_KEYS, Platform::MacOs).unwrap();
        let id = r.registrar().id_of(backspace);
        r.on_key(id, Pressed, t0);
        r.set_busy(HotkeyBusy::Recording, t0);
        assert_eq!(r.registrar().id_of(backspace), id);
        r.on_key(id, Released, t0);
        assert!(!live(&r, backspace));
    }

    #[test]
    fn a_held_busy_key_is_released_after_two_seconds() {
        let t0 = Instant::now();
        let (mut r, id) = holding_tab(t0);
        let at = t0 + Duration::from_secs(5);
        r.set_busy(HotkeyBusy::Idle, at);
        r.sweep(at + Duration::from_millis(1900));
        assert_eq!(r.registrar().id_of(tab()), id);
        r.sweep(at + Duration::from_secs(2));
        assert!(!live(&r, tab()));
        // 늦게 온 뗌은 아무 일도 하지 않는다.
        assert_eq!(r.on_key(id, Released, at + Duration::from_secs(3)), None);
    }

    /// 붙잡아 둔 동안 단계나 목록이 바뀌어도 2초는 처음 내리려던 때부터 센다.
    #[test]
    fn later_changes_do_not_extend_the_two_seconds() {
        let t0 = Instant::now();
        let (mut r, _) = holding_tab(t0);
        r.set_busy(HotkeyBusy::CancelOnly, t0);
        r.set_busy(HotkeyBusy::Idle, t0 + Duration::from_millis(1500));
        r.set_bindings(defaults(), t0 + Duration::from_millis(1900));
        assert!(live(&r, tab()));
        r.sweep(t0 + Duration::from_secs(2));
        assert!(!live(&r, tab()));
    }

    #[test]
    fn a_lingering_key_is_reused_by_the_next_recording() {
        let t0 = Instant::now();
        let (mut r, id) = holding_tab(t0);
        r.set_busy(HotkeyBusy::Idle, t0);
        let reports = r.set_busy(HotkeyBusy::Recording, t0 + Duration::from_secs(1));
        assert!(reports.iter().all(|rep| rep.result.is_ok()), "{reports:?}");
        assert_eq!(r.registrar().id_of(tab()), id);

        // 다시 쓰는 등록이므로 2초가 지나도 남고, 뗀 뒤의 새 누름은 명령을 낸다.
        let later = t0 + Duration::from_secs(4);
        r.sweep(later);
        assert_eq!(r.registrar().id_of(tab()), id);
        assert_eq!(r.on_key(id, Released, later), None);
        assert_eq!(
            r.on_key(id, Pressed, later).strip(),
            cmd(HotkeyAction::Preview, CommandKind::Trigger)
        );
    }

    /// 다시 쓴 뒤에도 같은 누름이 이어지면 다음에 내릴 때 또 붙잡는다.
    #[test]
    fn a_reused_key_that_is_still_held_lingers_again() {
        let t0 = Instant::now();
        let (mut r, id) = holding_tab(t0);
        r.set_busy(HotkeyBusy::Idle, t0);
        r.set_busy(HotkeyBusy::Recording, t0);
        r.set_busy(HotkeyBusy::Idle, t0);
        assert_eq!(r.registrar().id_of(tab()), id);
        r.sweep(t0 + Duration::from_secs(2));
        assert!(!live(&r, tab()));
    }

    #[test]
    fn set_bindings_keeps_a_held_busy_key() {
        // 새 목록에도 있으면 같은 등록을 이어 쓴다.
        let t0 = Instant::now();
        let (mut r, id) = holding_tab(t0);
        let mut changed = with_busy_keys();
        changed[2] = binding(HotkeyAction::PasteLast, "ctrl+alt+b", HotkeyMode::Hybrid);
        let reports = r.set_bindings(changed, t0);
        assert!(reports.iter().all(|rep| rep.result.is_ok()), "{reports:?}");
        assert_eq!(r.registrar().id_of(tab()), id);
        r.sweep(t0 + Duration::from_secs(3));
        assert_eq!(r.registrar().id_of(tab()), id);

        // 새 목록에 없으면 뗄 때까지 붙잡는다.
        r.set_bindings(defaults(), t0 + Duration::from_secs(3));
        assert_eq!(r.registrar().id_of(tab()), id);
        assert_eq!(r.on_key(id, Released, t0 + Duration::from_secs(4)), None);
        assert!(!live(&r, tab()));
    }

    /// 붙잡아 둔 키를 새 단축키가 쓰게 돼도 거절되지 않는다. 이어지던 누름은 새 단축키의 누름도 뗌도 아니다 —
    /// `double_tap` 은 뗌만 세므로 그 뗌을 한 번의 탭으로 치면 안 된다.
    #[test]
    fn another_hotkey_takes_over_a_lingering_key() {
        for (action, mode, presses) in [
            (HotkeyAction::FixLast, HotkeyMode::Hybrid, 1),
            (HotkeyAction::Record, HotkeyMode::DoubleTap, 2),
        ] {
            let t0 = Instant::now();
            let ms = |n| t0 + Duration::from_millis(n);
            let (mut r, id) = holding_tab(t0);
            r.set_busy(HotkeyBusy::Idle, t0);
            let reports = r.set_bindings(vec![binding(action.clone(), "tab", mode)], ms(100));
            assert!(reports[0].result.is_ok(), "{reports:?}");
            assert_eq!(r.registrar().id_of(tab()), id);
            assert_eq!(r.on_key(id, Released, ms(200)), None);
            r.sweep(ms(2500));
            assert!(live(&r, tab()), "새 단축키의 등록이라 내리지 않는다");

            let mut fired = Vec::new();
            for n in 0..presses {
                fired.extend(r.on_key(id, Pressed, ms(300 + n * 100)).strip());
                fired.extend(r.on_key(id, Released, ms(350 + n * 100)).strip());
                if n + 1 < presses {
                    assert!(fired.is_empty(), "{action:?}: {fired:?}");
                }
            }
            assert_eq!(fired.len(), 1, "{action:?}: {fired:?}");
            assert_eq!(fired[0].0, action);
        }
    }
}
