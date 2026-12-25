//! 단축키 값과 동작 방식(D-16). 동작은 docs/guides/design/hotkeys-profiles.md.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::diagnostic::KeyPath;
use crate::platform::Platform;
use crate::version::FileKind;

/// 녹음 단축키 동작 방식.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyMode {
    #[default]
    Hybrid,
    PushToTalk,
    Toggle,
    DoubleTap,
}

/// 단축키 하나. YAML에서는 `escape`처럼 키 표기만 쓰거나 `{ keys: right_cmd, mode: hybrid }`로 쓴다.
///
/// `keys`가 없으면 자리는 있지만 아직 지정하지 않은 단축키다(`edit_selection: { keys: null }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HotkeyBinding {
    /// 설정 파일 표기(좌우는 앞: `right_option`). handy-keys 표기(`option_right`)로는 talkloft-platform 이 옮긴다.
    pub keys: Option<String>,
    pub mode: HotkeyMode,
}

impl HotkeyBinding {
    pub fn new(keys: impl Into<String>, mode: HotkeyMode) -> Self {
        Self {
            keys: Some(keys.into()),
            mode,
        }
    }

    /// 겹침 비교용 정규형. 키가 없으면 `None`.
    pub fn canonical_keys(&self) -> Option<Result<String, KeysError>> {
        self.keys.as_deref().map(canonical_keys)
    }
}

/// 단축키가 하는 일.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyAction {
    Record,
    Cancel,
    PasteLast,
    RetryLast,
    FixLast,
    EditSelection,
    /// 그 프로필을 강제로 써서 녹음한다. 값은 프로필 `id`.
    Profile(String),
    /// 이번 발화의 미리보기를 켜고 끈다(`hotkeys.preview_once`, floating-ui.md 「입력 방식」). 녹음 중에만 등록한다.
    Preview,
    /// 녹음을 끝내고 제출한다(`hotkeys.finish_recording`). 녹음 중에만 등록한다.
    Finish,
    /// 녹음 중인 발화에서 선택 텍스트를 뺀다(selection-context.md 「표시와 제어」의 녹음 중 `Backspace`). 설정 칸이 없고
    /// 앱이 고정 키 [`DROP_SELECTION_KEYS`] 로, 선택 텍스트를 맥락으로 넣은 녹음 중에만 등록한다(D-20).
    DropSelection,
}

/// [`HotkeyAction::DropSelection`] 의 고정 키.
pub const DROP_SELECTION_KEYS: &str = "backspace";

impl HotkeyAction {
    /// 녹음이나 처리 중에만 등록하는 동작(`cancel`, `preview_once`, `finish_recording`, 선택 텍스트 빼기 `Backspace`).
    /// 늘 등록하면 모든 앱에서 그 키가 막힌다. 어느 것을 언제 등록할지는 platform `HotkeyBusy` 가 정한다.
    pub fn only_while_busy(&self) -> bool {
        matches!(
            self,
            Self::Cancel | Self::Preview | Self::Finish | Self::DropSelection
        )
    }

    /// 다른 단축키와 겹치면 오류를 내지 않고 지는 동작이면 그 차례(작은 것이 이긴다).
    fn yield_rank(&self) -> Option<u8> {
        match self {
            Self::Preview => Some(0),
            Self::Finish => Some(1),
            _ => None,
        }
    }
}

/// 단축키가 적힌 자리. 설정 창·알림에서 「config.yaml의 hotkeys.record」처럼 보일 때 쓴다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyOrigin {
    pub file: FileKind,
    pub path: KeyPath,
}

/// 실제로 등록할 단축키 하나. `keys`는 파일에 적힌 표기 그대로다(talkloft-platform 이 handy-keys 표기로 옮겨 넘긴다).
///
/// 「단축키 없음」(`null`, `{ keys: null }`), 꺼진 프로필, 기기별 덮어쓰기는 이미 풀려 있다.
/// 목록은 `HotkeysConfig::registered`와 `ConfigSet::hotkeys`가 만든다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredHotkey {
    pub action: HotkeyAction,
    pub keys: String,
    pub mode: HotkeyMode,
    pub origin: HotkeyOrigin,
}

impl RegisteredHotkey {
    /// `binding`에 키가 있을 때만 만든다.
    pub(crate) fn from_binding(
        action: HotkeyAction,
        binding: Option<&HotkeyBinding>,
        origin: HotkeyOrigin,
    ) -> Option<Self> {
        let binding = binding?;
        Some(Self {
            action,
            keys: binding.keys.clone()?,
            mode: binding.mode,
            origin,
        })
    }
}

/// 진 단축키가 무엇과 겹쳤는가.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum YieldedTo {
    Hotkey(HotkeyOrigin),
    /// 선택 텍스트 빼기의 고정 키([`DROP_SELECTION_KEYS`]).
    DropSelection,
}

/// 다른 단축키와 한 번의 누름에 함께 맞아 등록하지 않는 `preview_once`·`finish_recording`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YieldedHotkey {
    pub action: HotkeyAction,
    pub keys: String,
    pub to: YieldedTo,
}

/// `hotkeys` 에서 진 것을 떼어 낸다. 순서는 그대로다.
///
/// 두 키에는 기본값이 있어, 이미 그 키를 다른 단축키로 쓰던 사용자(`cancel: tab`)의 설정이 업데이트 뒤 겹칠 수 있다.
/// 오류로 하면 설정을 읽지 못하므로 사용자의 키가 이기고 두 키가 진다. 진 키는 다른 키를 이기지 않는다.
pub(crate) fn split_yielded(
    mut hotkeys: Vec<RegisteredHotkey>,
) -> (Vec<RegisteredHotkey>, Vec<YieldedHotkey>) {
    let chord = |h: &RegisteredHotkey| Chord::parse(&h.keys).ok();
    let mut winners: Vec<(Chord, YieldedTo)> = hotkeys
        .iter()
        .filter(|h| h.action.yield_rank().is_none())
        .filter_map(|h| Some((chord(h)?, YieldedTo::Hotkey(h.origin.clone()))))
        .collect();
    let drop_selection = Chord::parse(DROP_SELECTION_KEYS).expect("a fixed key parses");
    winners.push((drop_selection, YieldedTo::DropSelection));

    let mut candidates: Vec<RegisteredHotkey> = hotkeys
        .iter()
        .filter(|h| h.action.yield_rank().is_some())
        .cloned()
        .collect();
    candidates.sort_by_key(|h| h.action.yield_rank());
    let mut yielded = Vec::new();
    for hotkey in candidates {
        // 표기가 틀린 것은 검증이 오류로 알린다.
        let Some(chord) = chord(&hotkey) else {
            continue;
        };
        let to = winners
            .iter()
            .find(|(winner, _)| chord.overlap(winner) == Some(Overlap::Same))
            .map(|(_, to)| to.clone());
        match to {
            Some(to) => yielded.push(YieldedHotkey {
                action: hotkey.action,
                keys: hotkey.keys,
                to,
            }),
            None => winners.push((chord, YieldedTo::Hotkey(hotkey.origin))),
        }
    }
    hotkeys.retain(|h| !yielded.iter().any(|y| y.action == h.action));
    (hotkeys, yielded)
}

/// 미리보기 패널 안에서만 듣는 단축키의 동작(D-92). [`HotkeyAction`] 과 다른 타입이라 전역으로 등록할 수 없다 — 등록하면
/// 다른 앱의 `⌘R` 이 막힌다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelAction {
    /// 전체 내용 수정.
    EditAll,
    /// 선택영역 수정.
    EditSelection,
    /// 다시 녹음.
    Respeak,
}

impl PanelAction {
    /// 서로 겹치면 앞의 것이 이긴다.
    pub const ALL: [Self; 3] = [Self::EditAll, Self::EditSelection, Self::Respeak];

    /// `hotkeys` 아래의 키.
    pub const fn key(self) -> &'static str {
        match self {
            Self::EditAll => "panel_edit_all",
            Self::EditSelection => "panel_edit_selection",
            Self::Respeak => "panel_respeak",
        }
    }

    pub fn origin(self) -> HotkeyOrigin {
        HotkeyOrigin {
            file: FileKind::Config,
            path: KeyPath::root().key("hotkeys").key(self.key()),
        }
    }
}

/// 패널 단축키 하나. `keys` 는 설정 표기 그대로다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelHotkey {
    pub action: PanelAction,
    pub keys: String,
}

/// 다른 단축키와 한 번의 누름에 함께 맞아 쓰지 않는 패널 단축키. `to` 는 이긴 쪽이다(전역·프로필 단축키나 다른 패널
/// 단축키).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YieldedPanelHotkey {
    pub action: PanelAction,
    pub keys: String,
    pub to: HotkeyOrigin,
}

/// `ConfigSet::panel_hotkeys` 의 결과.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PanelHotkeys {
    /// 패널이 쓸 단축키.
    pub active: Vec<PanelHotkey>,
    pub yielded: Vec<YieldedPanelHotkey>,
}

/// 패널 단축키 `panel` 에서 등록된 단축키 `registered` 나 앞의 패널 단축키와 겹친 것을 떼어 낸다.
///
/// [`split_yielded`] 와 같은 까닭으로 오류가 아니다: 이미 `cmd+k` 를 전역 단축키로 쓰던 설정이 새 기본값과 겹쳐도
/// 읽혀야 한다. 등록된 키는 패널에 닿기 전에 가로채지므로 패널 쪽이 진다.
pub(crate) fn split_panel(
    panel: Vec<PanelHotkey>,
    registered: &[RegisteredHotkey],
) -> PanelHotkeys {
    let mut winners: Vec<(Chord, HotkeyOrigin)> = registered
        .iter()
        .filter_map(|h| Some((Chord::parse(&h.keys).ok()?, h.origin.clone())))
        .collect();
    let mut result = PanelHotkeys::default();
    for hotkey in panel {
        // 표기가 틀린 것은 검증이 오류로 알린다.
        let Ok(chord) = Chord::parse(&hotkey.keys) else {
            continue;
        };
        let to = winners
            .iter()
            .find(|(winner, _)| chord.overlap(winner) == Some(Overlap::Same))
            .map(|(_, origin)| origin.clone());
        match to {
            Some(to) => result.yielded.push(YieldedPanelHotkey {
                action: hotkey.action,
                keys: hotkey.keys,
                to,
            }),
            None => {
                winners.push((chord, hotkey.action.origin()));
                result.active.push(hotkey);
            }
        }
    }
    result
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeysError {
    #[error("단축키 표기가 비었습니다")]
    Empty,
    #[error("`+`로 나눈 단축키 표기에 빈 칸이 있습니다")]
    EmptyPart,
    #[error("같은 키가 단축키 표기에 두 번 나옵니다")]
    Repeated,
    #[error("수정 키가 아닌 키가 둘 이상입니다. 단축키에는 수정 키 밖의 키를 하나만 사용하세요")]
    TwoKeys,
    #[error("`fn`은 좌우를 구분하지 않습니다. `fn`으로 입력하세요")]
    SidedFn,
    #[error(
        "`plus`라는 키 이름은 없습니다(`+`는 칸을 나누는 기호입니다). 숫자 자판의 +는 `keypadplus`, 본 자판의 +는 `shift+equal`로 입력하세요"
    )]
    Plus,
}

/// 수정 키 묶음. 좌우가 있는 키는 같은 묶음이다(handy-keys `Modifiers`의 묶음과 같다).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ModifierGroup {
    Cmd,
    Ctrl,
    Alt,
    Shift,
    Fn,
}

impl ModifierGroup {
    fn name(self) -> &'static str {
        match self {
            Self::Cmd => "cmd",
            Self::Ctrl => "ctrl",
            Self::Alt => "alt",
            Self::Shift => "shift",
            Self::Fn => "fn",
        }
    }
}

/// 수정 키의 좌우. `Either`는 좌우를 가르지 않은 표기(`alt`)라 어느 쪽 키에도 맞는다(handy-keys
/// `Modifiers::matches`). 한 표기에 왼쪽과 오른쪽이 둘 다 있으면 handy-keys도 좌우 없는 것으로 읽는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Either,
    Left,
    Right,
}

impl Side {
    /// 두 표기가 한 번의 누름에 함께 맞을 수 있는가. 왼쪽과 오른쪽을 동시에 누르는 것은 치지 않는다.
    fn meets(self, other: Self) -> bool {
        self == Self::Either || other == Self::Either || self == other
    }
}

/// 단축키 표기 하나를 읽은 것. 겹침 검사가 쓴다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Chord {
    /// 묶음 순서로 정렬돼 있고 묶음마다 하나다.
    modifiers: Vec<(ModifierGroup, Side)>,
    key: Option<String>,
}

/// 두 단축키가 어떻게 겹치는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Overlap {
    /// 한 번의 누름에 둘이 함께 맞는다(같은 표기이거나, 좌우 없는 수정 키가 좌우 지정 키에도 맞는다).
    Same,
    /// 수정 키만 쓴 단축키가 다른 단축키를 누르는 도중에 먼저 맞는다(`right_option`과 `right_option+e`).
    Prefix,
}

impl Chord {
    pub(crate) fn parse(keys: &str) -> Result<Self, KeysError> {
        let keys = keys.trim();
        if keys.is_empty() {
            return Err(KeysError::Empty);
        }
        let mut modifiers: Vec<(ModifierGroup, Side)> = Vec::new();
        let mut key = None;
        for part in keys.split('+') {
            let part = part.trim().to_lowercase();
            if part.is_empty() {
                return Err(KeysError::EmptyPart);
            }
            match modifier(&part) {
                Some((ModifierGroup::Fn, side)) if side != Side::Either => {
                    return Err(KeysError::SidedFn);
                }
                Some((group, side)) => match modifiers.iter_mut().find(|(g, _)| *g == group) {
                    Some((_, seen)) if *seen == side => return Err(KeysError::Repeated),
                    // 왼쪽과 오른쪽, 또는 좌우 없는 것과 한쪽: handy-keys는 비트를 합쳐 좌우 없는 것으로 읽는다.
                    Some((_, seen)) => *seen = Side::Either,
                    None => modifiers.push((group, side)),
                },
                None if part == "plus" => return Err(KeysError::Plus),
                None => {
                    let name = canonical_key(&part).to_owned();
                    match &key {
                        Some(seen) if *seen == name => return Err(KeysError::Repeated),
                        Some(_) => return Err(KeysError::TwoKeys),
                        None => key = Some(name),
                    }
                }
            }
        }
        modifiers.sort_by_key(|(group, _)| *group);
        Ok(Self { modifiers, key })
    }

    /// `self`와 `other`가 함께 눌릴 수 있으면 그 꼴. 왼쪽과 오른쪽을 동시에 누르는 것은 치지 않는다.
    pub(crate) fn overlap(&self, other: &Self) -> Option<Overlap> {
        if self.key.is_some() && other.key.is_some() {
            return (self.key == other.key && self.same_modifiers(other)).then_some(Overlap::Same);
        }
        if self.key.is_none() && other.key.is_none() && self.same_modifiers(other) {
            return Some(Overlap::Same);
        }
        // 수정 키만 쓴 쪽은 수정 키를 누르는 순간 맞는다(handy-keys는 수정 키 이벤트로 그 단축키를 누른다). 다른
        // 단축키의 수정 키를 그 쪽 수정 키부터 누르면 먼저 맞고, 키를 마저 눌러도 떼어지지 않는다. 짧은 쪽이 좌우를
        // 정했고 긴 쪽이 좌우를 쓰지 않았으면(`right_option`과 `ctrl+alt+e`) 긴 쪽을 반대쪽 키로 누르면 되므로 치지
        // 않는다 — macOS 기본 녹음 단축키가 `right_option`이라 이것까지 알리면 흔한 조합이 모두 걸린다.
        let self_first = match (&self.key, &other.key) {
            (None, None) => self.modifiers.len() <= other.modifiers.len(),
            (key, _) => key.is_none(),
        };
        let (short, long) = if self_first {
            (self, other)
        } else {
            (other, self)
        };
        let covered = short.modifiers.iter().all(|(group, side)| {
            long.modifiers
                .iter()
                .any(|(g, s)| g == group && (*side == Side::Either || side == s))
        });
        (short.key.is_none() && covered).then_some(Overlap::Prefix)
    }

    /// 수정 키가 아닌 키의 정규 이름.
    pub(crate) fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    pub(crate) fn has_fn(&self) -> bool {
        self.modifiers
            .iter()
            .any(|(group, _)| *group == ModifierGroup::Fn)
    }

    fn same_modifiers(&self, other: &Self) -> bool {
        self.modifiers.len() == other.modifiers.len() && self.within(other)
    }

    /// `self`의 수정 키가 모두 `other`에도 있고 좌우가 맞는다.
    fn within(&self, other: &Self) -> bool {
        self.modifiers.iter().all(|(group, side)| {
            other
                .modifiers
                .iter()
                .any(|(g, s)| g == group && side.meets(*s))
        })
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        let mut sep = |f: &mut fmt::Formatter<'_>| {
            let result = if first { Ok(()) } else { f.write_str("+") };
            first = false;
            result
        };
        for (group, side) in &self.modifiers {
            sep(f)?;
            match side {
                Side::Either => write!(f, "{}", group.name())?,
                Side::Left => write!(f, "left_{}", group.name())?,
                Side::Right => write!(f, "right_{}", group.name())?,
            }
        }
        if let Some(key) = &self.key {
            sep(f)?;
            f.write_str(key)?;
        }
        Ok(())
    }
}

/// 같은 키를 다르게 쓴 표기를 하나로 모은다: 소문자, 별칭 통일, `+` 조합은 순서 무시.
///
/// 별칭은 handy-keys 0.3.4가 같은 키로 읽는 이름(`Modifiers::parse_single`, `Key::from_str`)을 따른다. 설정 표기의
/// 좌우 접두(`right_option`)와 handy-keys 표기의 좌우 접미(`option_right`, `ropt`)를 모두 읽는다. macOS의 option과
/// Windows의 alt, macOS의 cmd와 Windows 키는 같은 물리 키라 같은 이름으로 모은다. platform의
/// `config_aliases_agree_with_handy_keys` 시험이 여기서 같다고 보는 짝이 handy-keys에서도 같은지 본다.
/// handy-keys가 읽지 못하는 것이 확실한 표기(키가 둘, 좌우를 붙인 `fn`, `plus`)는 오류다. 그 밖의 모르는 이름은
/// 등록(platform)이 알린다.
pub fn canonical_keys(keys: &str) -> Result<String, KeysError> {
    Chord::parse(keys).map(|chord| chord.to_string())
}

/// 수정 키만 쓴 단축키면 정규 표기. 다른 키의 조합에 먼저 눌린다.
pub fn modifiers_only(keys: &str) -> Option<String> {
    let chord = Chord::parse(keys).ok()?;
    chord.key.is_none().then(|| chord.to_string())
}

/// 수정 키 이름이면 그 묶음과 좌우. handy-keys가 읽는 이름과 설정 표기의 좌우 접두(`right_option`)를 받는다.
fn modifier(part: &str) -> Option<(ModifierGroup, Side)> {
    if part == "altgr" {
        return Some((ModifierGroup::Alt, Side::Right));
    }
    let group = |name: &str| match name {
        "cmd" | "command" | "meta" | "super" | "win" | "windows" => Some(ModifierGroup::Cmd),
        "ctrl" | "control" => Some(ModifierGroup::Ctrl),
        "opt" | "option" | "alt" => Some(ModifierGroup::Alt),
        "shift" => Some(ModifierGroup::Shift),
        "fn" | "function" => Some(ModifierGroup::Fn),
        _ => None,
    };
    if let Some(group) = group(part) {
        return Some((group, Side::Either));
    }
    // 설정 표기 `right_option`, handy-keys 표기 `option_right`·`optionright`.
    for (side, prefix, suffix) in [
        (Side::Left, "left_", "left"),
        (Side::Right, "right_", "right"),
    ] {
        let name = part.strip_prefix(prefix).or_else(|| {
            part.strip_suffix(suffix)
                .map(|name| name.strip_suffix('_').unwrap_or(name))
        });
        if let Some(group) = name.and_then(group) {
            return Some((group, side));
        }
    }
    // handy-keys 표기 `lcmd`·`ropt`. `lsuper`·`rwin`은 handy-keys가 읽지 않는다.
    let short = |name: &str| match name {
        "cmd" | "command" => Some(ModifierGroup::Cmd),
        "ctrl" | "control" => Some(ModifierGroup::Ctrl),
        "opt" | "option" | "alt" => Some(ModifierGroup::Alt),
        "shift" => Some(ModifierGroup::Shift),
        _ => None,
    };
    if let Some(group) = part.strip_prefix('l').and_then(short) {
        return Some((group, Side::Left));
    }
    part.strip_prefix('r')
        .and_then(short)
        .map(|group| (group, Side::Right))
}

/// 수정 키가 아닌 키의 별칭을 handy-keys `Key::from_str`의 한 이름으로 모은다. 모르는 이름은 그대로 둔다.
fn canonical_key(name: &str) -> &str {
    match name {
        "num0" => "0",
        "num1" => "1",
        "num2" => "2",
        "num3" => "3",
        "num4" => "4",
        "num5" => "5",
        "num6" => "6",
        "num7" => "7",
        "num8" => "8",
        "num9" => "9",
        "return" => "enter",
        "esc" => "escape",
        // handy-keys의 `delete`는 지우기(backspace) 키다. 앞으로 지우기는 `forwarddelete`·`del`이다.
        "backspace" => "delete",
        "del" => "forwarddelete",
        "ins" => "insert",
        "break" => "pause",
        "leftarrow" => "left",
        "rightarrow" => "right",
        "uparrow" => "up",
        "downarrow" => "down",
        "-" => "minus",
        "=" | "equals" => "equal",
        "[" => "leftbracket",
        "]" => "rightbracket",
        "\\" => "backslash",
        ";" => "semicolon",
        "'" => "quote",
        "," => "comma",
        "." => "period",
        "/" => "slash",
        "`" | "backtick" => "grave",
        "§" => "section",
        "¥" | "jisyen" => "yen",
        "jiseisu" | "英数" => "eisu",
        "jiskana" | "かな" => "kana",
        "keypad." => "keypaddecimal",
        "keypad*" => "keypadmultiply",
        "keypad/" => "keypaddivide",
        "keypad-" => "keypadminus",
        "keypad=" => "keypadequals",
        "keypad," => "keypadcomma",
        "caps" => "capslock",
        "scroll" => "scrolllock",
        "prtsc" | "sysrq" => "printscreen",
        "menu" | "apps" | "application" => "contextmenu",
        "leftclick" | "lmb" | "mouse1" => "mouseleft",
        "rightclick" | "rmb" | "mouse2" => "mouseright",
        "middleclick" | "mmb" | "mouse3" => "mousemiddle",
        "mouse4" | "back" | "xbutton1" => "mousex1",
        "mouse5" | "forward" | "xbutton2" => "mousex2",
        "voice" | "globe" => "dictation",
        other => other,
    }
}

/// 마우스 왼쪽·오른쪽 단추를 수정 키 없이 쓸 때의 거부 이유.
pub const MOUSE_BUTTON_REFUSAL: &str = "마우스 왼쪽과 오른쪽 버튼은 수정 키(ctrl, option, cmd 등. shift만으로는 안 됩니다) 없이 단축키로 쓸 수 없습니다";

/// 수정 키 없는 입력 키를 쓸 때의 거부 이유.
pub const TYPING_KEY_REFUSAL: &str = "수정 키(ctrl, option, cmd 등. shift만으로는 안 됩니다) 없이는 F 키만 단축키로 쓸 수 있습니다. 다른 키는 앱에서 입력할 수 없게 되므로 수정 키와 함께 쓰세요";

/// 늘 등록되는 단축키([`HotkeyAction::only_while_busy`]가 아닌 것: 녹음, `paste_last`·`retry_last`·`fix_last`·`edit_selection`, 프로필 단축키)로
/// 받지 않으면 그 이유(D-36, hotkeys-profiles.md 「녹음 단축키 동작 방식」).
///
/// 판정은 여기 한 곳에 둔다. 설정 검증(가져오기·쓰기 경로)이 이것을 부르고, 설정 화면·첫 실행 안내가 쓰는
/// `talkloft_platform::hotkey::record_key_refusal`도 누른 키를 설정 표기로 옮겨 이것을 부른다.
///
/// 단축키 서비스는 등록한 키를 차단 모드로 가로채므로 `a`·`space` 같은 키를 홀로 쓰면 어느 앱에서도 그 키를 칠 수 없다.
/// Shift 만 붙인 키도 같다(`shift+a`면 대문자 `A`, `shift+enter`면 채팅 앱의 줄바꿈). 그래서 Shift는 수정 키로 치지
/// 않는다. 받는 것은 Shift 밖의 수정 키가 있는 조합, 수정 키 단독, F 키, 마우스 가운데·옆 단추다.
///
/// 이름은 handy-keys 0.3.4가 읽는 별칭(`Modifiers::parse_single`, `Key::from_str`)을 따르고, 모르는 이름은 입력 키로
/// 본다. platform의 `record_key_refusal_agrees_with_handy_keys_aliases` 시험이 별칭 목록이 handy-keys와 같은지 본다.
/// 표기가 틀렸으면(빈 칸, 키가 둘) `None`이다 — 그 오류는 표기 검사와 등록이 알린다.
pub fn typing_key_refusal(keys: &str) -> Option<&'static str> {
    let mut key = None;
    for part in keys.split('+') {
        let part = part.trim().to_lowercase();
        if part.is_empty() {
            return None;
        }
        match modifier_kind(&part) {
            Some(ModifierKind::Shift) => {}
            Some(ModifierKind::Other) => return None,
            None if key.is_some() => return None,
            None => key = Some(part),
        }
    }
    match key?.as_str() {
        "mouseleft" | "leftclick" | "lmb" | "mouse1" | "mouseright" | "rightclick" | "rmb"
        | "mouse2" => Some(MOUSE_BUTTON_REFUSAL),
        "mousemiddle" | "middleclick" | "mmb" | "mouse3" | "mousex1" | "mouse4" | "back"
        | "xbutton1" | "mousex2" | "mouse5" | "forward" | "xbutton2" => None,
        key if is_function_key(key) => None,
        _ => Some(TYPING_KEY_REFUSAL),
    }
}

/// 패널이 알아볼 수 없는 키를 쓸 때의 거부 이유.
pub const PANEL_UNREADABLE_KEY_REFUSAL: &str = "수정 키만 쓴 단축키, `fn`, 마우스 버튼은 패널 단축키로 쓸 수 없습니다. 패널이 인식하지 못하거나 다른 키를 누르는 동안 작동합니다";

/// 수정 키 없는 입력 키를 패널 단축키로 쓸 때의 거부 이유.
pub const PANEL_TYPING_KEY_REFUSAL: &str = "수정 키(ctrl, option, cmd 등. shift만으로는 안 됩니다) 없이는 F 키만 패널 단축키로 쓸 수 있습니다. 다른 키는 패널에서 글자로 입력됩니다";

/// 에디터의 고정 키를 패널 단축키로 쓸 때의 거부 이유.
pub const PANEL_EDITOR_KEY_REFUSAL: &str = "미리보기 편집기에서 사용하는 키(복사, 붙여넣기, 실행 취소, 입력, 프로필 번호 등)는 패널 단축키로 쓸 수 없습니다";

/// 미리보기 에디터의 고정 키(floating-ui.md, D-92). `⌘`(Windows 는 `Ctrl`)과 함께 누르는 것과 `Esc` 다.
fn is_editor_key(chord: &Chord, platform: Platform) -> bool {
    const WITH_PRIMARY: [&str; 18] = [
        "c",
        "v",
        "x",
        "a",
        "z",
        "1",
        "2",
        "3",
        "4",
        "5",
        "6",
        "7",
        "8",
        "9",
        "enter",
        "shift+z",
        "shift+enter",
        "y",
    ];
    // 다시 하기의 `Ctrl+Y` 는 Windows 에만 있다.
    let count = WITH_PRIMARY.len() - usize::from(platform != Platform::Windows);
    let primary = platform.primary_modifier();
    WITH_PRIMARY[..count]
        .iter()
        .map(|key| format!("{primary}+{key}"))
        .chain(["escape".to_owned()])
        .any(|keys| {
            let fixed = Chord::parse(&keys).expect("a fixed key parses");
            chord.overlap(&fixed) == Some(Overlap::Same)
        })
}

/// 미리보기 패널의 단축키([`PanelAction`])로 받지 않으면 그 이유. 다른 단축키와의 겹침은 보지 않는다
/// (`ConfigSet::panel_hotkeys`). 표기가 틀렸으면 `None` 이다 — 그 오류는 표기 검사가 알린다.
pub fn panel_key_refusal(keys: &str, platform: Platform) -> Option<&'static str> {
    let chord = Chord::parse(keys).ok()?;
    if is_editor_key(&chord, platform) {
        return Some(PANEL_EDITOR_KEY_REFUSAL);
    }
    if chord.has_fn() || chord.key().is_none_or(|key| key.starts_with("mouse")) {
        return Some(PANEL_UNREADABLE_KEY_REFUSAL);
    }
    typing_key_refusal(keys).map(|_| PANEL_TYPING_KEY_REFUSAL)
}

enum ModifierKind {
    Shift,
    Other,
}

/// 수정 키 이름이면 그 종류. 설정 표기는 좌우를 앞에 쓰고(`right_option`), handy-keys 표기는 뒤에 쓴다(`option_right`).
fn modifier_kind(part: &str) -> Option<ModifierKind> {
    modifier(part).map(|(group, _)| match group {
        ModifierGroup::Shift => ModifierKind::Shift,
        _ => ModifierKind::Other,
    })
}

/// `f1`…`f24`. handy-keys가 읽지 않는 번호(`f25`)는 등록이 알린다.
fn is_function_key(key: &str) -> bool {
    key.strip_prefix('f')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

impl<'de> Deserialize<'de> for HotkeyBinding {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Full {
            #[serde(default)]
            keys: Option<String>,
            #[serde(default)]
            mode: HotkeyMode,
        }

        struct BindingVisitor;

        impl<'de> Visitor<'de> for BindingVisitor {
            type Value = HotkeyBinding;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("단축키 표기 문자열 또는 { keys, mode } 맵")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<HotkeyBinding, E> {
                Ok(HotkeyBinding {
                    keys: Some(value.to_owned()),
                    mode: HotkeyMode::default(),
                })
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<HotkeyBinding, A::Error> {
                let full = Full::deserialize(de::value::MapAccessDeserializer::new(map))?;
                Ok(HotkeyBinding {
                    keys: full.keys,
                    mode: full.mode,
                })
            }
        }

        deserializer.deserialize_any(BindingVisitor)
    }
}

impl JsonSchema for HotkeyBinding {
    fn schema_name() -> Cow<'static, str> {
        "HotkeyBinding".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let mode = generator.subschema_for::<HotkeyMode>();
        json_schema!({
            "description": "단축키. 설정 파일 표기 문자열(좌우는 앞: right_option, ctrl+alt+space) 또는 { keys, mode }. handy-keys 표기(option_right)로는 talkloft-platform 이 옮긴다.",
            "oneOf": [
                { "type": "string" },
                {
                    "type": "object",
                    "properties": {
                        "keys": { "type": ["string", "null"] },
                        "mode": mode
                    }
                }
            ]
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_string_and_map_forms() {
        let short: HotkeyBinding = serde_json::from_value(json!("escape")).unwrap();
        assert_eq!(short, HotkeyBinding::new("escape", HotkeyMode::Hybrid));

        let full: HotkeyBinding =
            serde_json::from_value(json!({"keys": "ctrl+alt+e", "mode": "toggle"})).unwrap();
        assert_eq!(full, HotkeyBinding::new("ctrl+alt+e", HotkeyMode::Toggle));

        let unset: HotkeyBinding =
            serde_json::from_value(json!({"keys": null, "mode": "hybrid"})).unwrap();
        assert_eq!(unset.keys, None);
    }

    #[test]
    fn rejects_unknown_mode() {
        assert!(serde_json::from_value::<HotkeyBinding>(json!({"mode": "hold"})).is_err());
    }

    #[test]
    fn canonical_keys_ignores_order_case_and_aliases() {
        assert_eq!(
            canonical_keys("Ctrl+Alt+E"),
            canonical_keys("alt + control + e")
        );
        assert_eq!(canonical_keys("right_option"), canonical_keys("right_alt"));
        assert_eq!(canonical_keys("cmd+space"), canonical_keys("command+space"));
        assert_ne!(canonical_keys("left_alt"), canonical_keys("right_alt"));
    }

    /// D-36 「결정」의 받는 것과 받지 않는 것. 별칭은 handy-keys가 읽는 이름이다.
    #[test]
    fn typing_key_refusal_follows_d36() {
        for ok in [
            "right_option",
            "option_right",
            "ropt",
            "altgr",
            "ctrl+alt+space",
            "cmd+a",
            "lcmd+a",
            "super+a",
            "fn",
            "fn+a",
            "f5",
            "F13",
            "shift+f13",
            "left_shift",
            "rshift",
            "ctrl+shift+a",
            "mousemiddle",
            "mouse4",
            "back",
            "xbutton2",
            "shift+mousemiddle",
            "ctrl+mouseleft",
        ] {
            assert_eq!(typing_key_refusal(ok), None, "{ok}");
        }
        for (no, reason) in [
            ("a", TYPING_KEY_REFUSAL),
            ("1", TYPING_KEY_REFUSAL),
            ("space", TYPING_KEY_REFUSAL),
            ("Enter", TYPING_KEY_REFUSAL),
            ("tab", TYPING_KEY_REFUSAL),
            ("backspace", TYPING_KEY_REFUSAL),
            ("escape", TYPING_KEY_REFUSAL),
            ("right", TYPING_KEY_REFUSAL),
            ("shift+a", TYPING_KEY_REFUSAL),
            ("right_shift + a", TYPING_KEY_REFUSAL),
            ("lshift+enter", TYPING_KEY_REFUSAL),
            ("mouseleft", MOUSE_BUTTON_REFUSAL),
            ("shift+rmb", MOUSE_BUTTON_REFUSAL),
        ] {
            assert_eq!(typing_key_refusal(no), Some(reason), "{no}");
        }
        // 표기 오류는 다른 검사의 몫이다.
        for malformed in ["", "a+b", "shift++a"] {
            assert_eq!(typing_key_refusal(malformed), None, "{malformed}");
        }
    }

    #[test]
    fn canonical_keys_rejects_malformed() {
        assert_eq!(canonical_keys("  "), Err(KeysError::Empty));
        assert_eq!(canonical_keys("ctrl++e"), Err(KeysError::EmptyPart));
        assert_eq!(canonical_keys("ctrl+control+e"), Err(KeysError::Repeated));
        assert_eq!(canonical_keys("e+E"), Err(KeysError::Repeated));
    }

    /// handy-keys 0.3.4가 같은 키로 읽는 표기는 같은 정규형이다(첫 기록 config 이월 항목).
    #[test]
    fn canonical_keys_follows_handy_keys_aliases() {
        for (a, b) in [
            ("win+a", "cmd+a"),
            ("super+a", "meta+a"),
            ("windows+a", "command+a"),
            ("right_win", "right_cmd"),
            ("right_cmd", "cmd_right"),
            ("rcmd", "right_command"),
            ("right_option", "option_right"),
            ("ropt", "right_alt"),
            ("altgr", "right_alt"),
            ("lshift+f13", "left_shift+f13"),
            ("shiftleft+f13", "left_shift+f13"),
            ("ctrl+return", "ctrl+enter"),
            ("ctrl+backspace", "ctrl+delete"),
            ("ctrl+=", "ctrl+equal"),
            ("ctrl+equals", "ctrl+equal"),
            ("ctrl+num1", "ctrl+1"),
            ("ctrl+del", "ctrl+forwarddelete"),
            ("ctrl+mouse4", "ctrl+back"),
            ("ctrl+globe", "ctrl+dictation"),
            ("function+a", "fn+a"),
            // 한 표기의 왼쪽과 오른쪽은 handy-keys에서 좌우 없는 것이다.
            ("left_alt+right_alt+e", "alt+e"),
        ] {
            assert_eq!(canonical_keys(a), canonical_keys(b), "{a} / {b}");
            assert!(canonical_keys(a).is_ok(), "{a}");
        }
        for (a, b) in [
            ("left_alt", "right_alt"),
            ("alt", "right_alt"),
            ("ctrl+delete", "ctrl+del"),
            ("cmd+a", "ctrl+a"),
        ] {
            assert_ne!(canonical_keys(a), canonical_keys(b), "{a} / {b}");
        }
    }

    /// 등록(handy-keys)이 읽지 못하는 것이 확실한 표기는 검증에서 거부한다(첫 기록 config 이월 항목).
    #[test]
    fn canonical_keys_rejects_what_registration_cannot_read() {
        assert_eq!(canonical_keys("ctrl+plus"), Err(KeysError::Plus));
        for sided in [
            "right_fn",
            "left_fn",
            "fn_right",
            "fnleft",
            "right_function",
        ] {
            assert_eq!(canonical_keys(sided), Err(KeysError::SidedFn), "{sided}");
        }
        assert_eq!(canonical_keys("ctrl+a+b"), Err(KeysError::TwoKeys));
    }

    #[test]
    fn chord_overlap_follows_handy_keys_matching() {
        let overlap = |a: &str, b: &str| {
            let (a, b) = (Chord::parse(a).unwrap(), Chord::parse(b).unwrap());
            let forward = a.overlap(&b);
            assert_eq!(forward, b.overlap(&a), "symmetric");
            forward
        };
        let same = Some(Overlap::Same);
        let prefix = Some(Overlap::Prefix);
        for (a, b, expected) in [
            ("ctrl+alt+e", "alt+control+E", same),
            // 좌우 없는 수정 키는 오른쪽 키에도 맞는다.
            ("alt+space", "right_alt+space", same),
            ("cmd+e", "right_cmd+e", same),
            ("alt", "right_option", same),
            ("right_alt", "altgr", same),
            ("left_alt+space", "right_alt+space", None),
            ("ctrl+e", "ctrl+shift+e", None),
            ("ctrl+e", "ctrl+f", None),
            // 수정 키만 쓴 단축키가 다른 단축키를 누르는 도중에 먼저 맞는다.
            ("right_option", "right_option+e", prefix),
            ("alt", "right_alt+e", prefix),
            ("ctrl+alt", "ctrl+alt+space", prefix),
            ("ctrl", "ctrl+shift", prefix),
            ("fn", "fn+e", prefix),
            // 짧은 쪽이 좌우를 정했고 긴 쪽이 좌우를 쓰지 않았으면 반대쪽 키로 누르면 된다.
            ("right_option", "ctrl+alt+e", None),
            ("right_option", "left_option+e", None),
            ("ctrl", "cmd+e", None),
            ("fn", "e", None),
            ("ctrl+fn", "ctrl+e", None),
        ] {
            assert_eq!(overlap(a, b), expected, "{a} / {b}");
        }
    }
}
