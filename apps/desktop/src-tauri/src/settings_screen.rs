//! 1단계 설정 화면(config.md 「1단계 설정 화면」): 기본 항목(단축키·입력 장치·STT 모델·언어), 사전, API 키,
//! 가져오기·내보내기와 되돌리기, 그리고 「문제 해결」의 내용 디버그 켜기·끄기(logging.md 「내용 디버그 모드」).
//!
//! 칸 하나를 바꾸면 그 값 하나를 바꿀 것([`Change`])으로 만들어 쓰기 경로(`Edit::Screen`)로 저장한다. 검증에 실패하면
//! 아무것도 쓰지 않고 진단 줄(몫·키 경로)을 돌려준다 — 화면이 그 칸 옆에 보인다. 「기본값으로」는 키를 지우고,
//! 「자동 감지」·「없음」은 `null` 을 쓴다(config.md 「기본 설정」). 앱이 사용자가 바꾸지 않은 키를 함께 바꾸지 않는다.
//!
//! 여기는 Tauri 밖 부분이다(시험이 임시 폴더의 `Runtime` 으로 부른다). 대화 상자와 `Services` 는 `commands` 가 잇는다.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use specta::Type;
use talkloft_config::config_file::{Config, MediaDuringRecording};
use talkloft_config::hotkey::{HotkeyOrigin, PanelAction, panel_key_refusal};
use talkloft_config::settings::{
    Change, Changes, Entry, ExportFile, ExportOptions, ImportMode, ImportOptions, Imported, Part,
    PartPreview, Preview, Settings, SttModel, export, import, read_import_files,
};
use talkloft_config::{
    ConfigSet, Diagnostic, DiagnosticKind, HotkeyAction, HotkeyBinding, KeyPath, Platform,
    SecretRef, YieldedTo,
};
use talkloft_engine::catalog::{Catalog, Recommended};
use talkloft_runtime::secrets::SecretError;
use talkloft_runtime::settings::{Edit, LoadedSettings, WriteError, undo_preview};
use talkloft_runtime::{Secrets, SettingsWriteError, SettingsWritten};
use talkloft_store::{SettingsChange, SettingsChangeId};

use crate::commands::CommandError;
pub use field_error::FieldErrorCode;

// --- 화면에 보일 값 --------------------------------------------------------------------------

/// 값이 어디서 왔는가. 설정 DB에 그 키가 없으면 앱 기본값이다. `null`(「없음」·「자동 감지」)도 저장된 값이다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Default,
    Stored,
}

/// 화면의 단축키 칸: 전역 단축키 여덟(hotkeys-profiles.md 「전역 단축키 목록」 중 기본 설정 「입력」 탭에 두는 것, D-68)과
/// 미리보기 패널 안에서만 듣는 셋(D-92).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyName {
    Record,
    Cancel,
    /// 「이번만 미리보기」. 녹음 중에만 등록한다.
    PreviewOnce,
    /// 「녹음 끝내고 제출」. 녹음 중에만 등록한다.
    FinishRecording,
    PasteLast,
    RetryLast,
    FixLast,
    /// 「선택 텍스트 고치기」(D-20). 기본값은 없다.
    EditSelection,
    PanelEditAll,
    PanelEditSelection,
    PanelRespeak,
}

/// 겹침을 볼 때의 단축키 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyOwner {
    Global(HotkeyAction),
    Panel(PanelAction),
}

impl HotkeyName {
    pub const ALL: [Self; 11] = [
        Self::Record,
        Self::Cancel,
        Self::PreviewOnce,
        Self::FinishRecording,
        Self::PasteLast,
        Self::RetryLast,
        Self::FixLast,
        Self::EditSelection,
        Self::PanelEditAll,
        Self::PanelEditSelection,
        Self::PanelRespeak,
    ];

    /// 녹음을 시작하는 단축키라 방식(`mode`)을 함께 가진다. 이 칸의 「없음」·되돌리기는 키 자리만 바꾸고 방식은 둔다.
    pub const fn records(self) -> bool {
        matches!(self, Self::Record | Self::EditSelection)
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Record => "record",
            Self::Cancel => "cancel",
            Self::PreviewOnce => "preview_once",
            Self::FinishRecording => "finish_recording",
            Self::PasteLast => "paste_last",
            Self::RetryLast => "retry_last",
            Self::FixLast => "fix_last",
            Self::EditSelection => "edit_selection",
            Self::PanelEditAll => PanelAction::EditAll.key(),
            Self::PanelEditSelection => PanelAction::EditSelection.key(),
            Self::PanelRespeak => PanelAction::Respeak.key(),
        }
    }

    fn owner(self) -> HotkeyOwner {
        use HotkeyOwner::{Global, Panel};
        match self {
            Self::Record => Global(HotkeyAction::Record),
            Self::Cancel => Global(HotkeyAction::Cancel),
            Self::PreviewOnce => Global(HotkeyAction::Preview),
            Self::FinishRecording => Global(HotkeyAction::Finish),
            Self::PasteLast => Global(HotkeyAction::PasteLast),
            Self::RetryLast => Global(HotkeyAction::RetryLast),
            Self::FixLast => Global(HotkeyAction::FixLast),
            Self::EditSelection => Global(HotkeyAction::EditSelection),
            Self::PanelEditAll => Panel(PanelAction::EditAll),
            Self::PanelEditSelection => Panel(PanelAction::EditSelection),
            Self::PanelRespeak => Panel(PanelAction::Respeak),
        }
    }

    fn binding(self, config: &mut Config) -> &mut Option<HotkeyBinding> {
        let hotkeys = &mut config.hotkeys;
        match self {
            Self::Record => &mut hotkeys.record,
            Self::Cancel => &mut hotkeys.cancel,
            Self::PreviewOnce => &mut hotkeys.preview_once,
            Self::FinishRecording => &mut hotkeys.finish_recording,
            Self::PasteLast => &mut hotkeys.paste_last,
            Self::RetryLast => &mut hotkeys.retry_last,
            Self::FixLast => &mut hotkeys.fix_last,
            Self::EditSelection => &mut hotkeys.edit_selection,
            Self::PanelEditAll => &mut hotkeys.panel_edit_all,
            Self::PanelEditSelection => &mut hotkeys.panel_edit_selection,
            Self::PanelRespeak => &mut hotkeys.panel_respeak,
        }
    }
}

/// 단축키가 겹친 상대. 화면이 이름으로 바꿔 보인다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum YieldView {
    Hotkey {
        name: HotkeyName,
    },
    /// 그 프로필의 전용 단축키.
    Profile {
        id: String,
    },
    /// 선택 텍스트 빼기의 고정 키(`backspace`).
    DropSelection,
}

impl YieldView {
    fn of(owner: &HotkeyOwner) -> Option<Self> {
        match owner {
            HotkeyOwner::Global(HotkeyAction::Profile(id)) => {
                Some(Self::Profile { id: id.clone() })
            }
            HotkeyOwner::Global(HotkeyAction::DropSelection) => Some(Self::DropSelection),
            owner => HotkeyName::ALL
                .into_iter()
                .find(|name| name.owner() == *owner)
                .map(|name| Self::Hotkey { name }),
        }
    }
}

/// `set` 에서 다른 단축키와 겹쳐 쓰지 않는 단축키(`preview_once`·`finish_recording`·패널의 셋)와 그 상대.
fn yields(set: &ConfigSet) -> Vec<(HotkeyOwner, YieldView)> {
    let registered = set.hotkeys();
    let by_origin = |origin: &HotkeyOrigin| {
        let panel = PanelAction::ALL
            .into_iter()
            .find(|action| action.origin() == *origin)
            .map(HotkeyOwner::Panel);
        let owner = panel.or_else(|| {
            let hotkey = registered.iter().find(|h| h.origin == *origin)?;
            Some(HotkeyOwner::Global(hotkey.action.clone()))
        })?;
        YieldView::of(&owner)
    };
    let recording = set.yielded_hotkeys().into_iter().filter_map(|yielded| {
        let to = match &yielded.to {
            YieldedTo::DropSelection => YieldView::DropSelection,
            YieldedTo::Hotkey(origin) => by_origin(origin)?,
        };
        Some((HotkeyOwner::Global(yielded.action), to))
    });
    let panel = set
        .panel_hotkeys()
        .yielded
        .into_iter()
        .filter_map(|yielded| Some((HotkeyOwner::Panel(yielded.action), by_origin(&yielded.to)?)));
    recording.chain(panel).collect()
}

/// 이 기기에서 `owner` 에 걸린 키(정규형). 겹쳐서 진 것도 센다.
fn bound_keys(set: &ConfigSet, owner: &HotkeyOwner) -> Option<String> {
    let keys = match owner {
        HotkeyOwner::Global(action) => {
            let registered = set.hotkeys().into_iter().map(|h| (h.action, h.keys));
            let yielded = set
                .yielded_hotkeys()
                .into_iter()
                .map(|h| (h.action, h.keys));
            registered
                .chain(yielded)
                .find_map(|(bound, keys)| (bound == *action).then_some(keys))
        }
        HotkeyOwner::Panel(action) => {
            let panel = set.panel_hotkeys();
            let active = panel.active.into_iter().map(|h| (h.action, h.keys));
            let yielded = panel.yielded.into_iter().map(|h| (h.action, h.keys));
            active
                .chain(yielded)
                .find_map(|(bound, keys)| (bound == *action).then_some(keys))
        }
    };
    talkloft_config::hotkey::canonical_keys(&keys?).ok()
}

/// `owner` 의 키를 `edit` 로 바꿔 저장하면 `preview_once`·`finish_recording`·패널 단축키와 **새로** 겹치는가. 겹치면 그
/// 상대를 실은 거절이다. 단축키를 저장하는 세 길(설정 화면, 프로필의 전용 단축키, 첫 실행 안내)이 같이 쓴다.
///
/// 설정 검증은 이 겹침을 경고로만 낸다 — 오류로 하면 이미 저장된 설정(`cancel: tab`)이 새 기본 키 때문에 읽히지 않는다.
/// 그래서 사람이 새로 저장할 때만 여기서 막는다. 이미 있던 겹침과 이 저장에서 바뀌지 않은 키는 막지 않는다.
pub fn hotkey_taken(
    current: &ConfigSet,
    owner: &HotkeyOwner,
    edit: impl FnOnce(&mut ConfigSet),
) -> Option<FieldErrorCode> {
    let mut next = current.clone();
    edit(&mut next);
    if bound_keys(current, owner) == bound_keys(&next, owner) {
        return None;
    }
    let after = yields(&next);
    if let Some((_, to)) = after.iter().find(|(yielded, _)| yielded == owner) {
        return Some(FieldErrorCode::HotkeyTaken { by: to.clone() });
    }
    let edited = YieldView::of(owner)?;
    let before = yields(current);
    after
        .iter()
        .find(|(yielded, to)| *to == edited && !before.iter().any(|(was, _)| was == yielded))
        .and_then(|(yielded, _)| YieldView::of(yielded))
        .map(|by| FieldErrorCode::HotkeyTaken { by })
}

/// 설정 화면의 단축키 칸 `name` 에 `keys` 를 저장할 때의 [`hotkey_taken`].
pub fn screen_hotkey_taken(
    current: &ConfigSet,
    name: HotkeyName,
    keys: &str,
) -> Option<FieldErrorCode> {
    hotkey_taken(current, &name.owner(), |set| {
        *name.binding(&mut set.config) = Some(HotkeyBinding::new(keys, Default::default()));
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct HotkeyField {
    pub action: HotkeyName,
    /// 지금 쓰는 키(설정 표기, `right_option` 등). `None` 이면 단축키 없음.
    pub keys: Option<String>,
    pub origin: Origin,
    /// 다른 단축키와 같은 키라 지금 쓰지 않으면 그 상대. `preview_once`·`finish_recording` 과 패널의 셋에만 있다.
    pub yields_to: Option<YieldView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct TextSetting {
    pub value: String,
    pub origin: Origin,
}

/// 「녹음 중 미디어」(`audio.media_during_recording`, D-89).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MediaMode {
    Keep,
    Pause,
    LowerVolume,
}

impl From<MediaDuringRecording> for MediaMode {
    fn from(mode: MediaDuringRecording) -> Self {
        match mode {
            MediaDuringRecording::Keep => Self::Keep,
            MediaDuringRecording::Pause => Self::Pause,
            MediaDuringRecording::LowerVolume => Self::LowerVolume,
        }
    }
}

impl From<MediaMode> for MediaDuringRecording {
    fn from(mode: MediaMode) -> Self {
        match mode {
            MediaMode::Keep => Self::Keep,
            MediaMode::Pause => Self::Pause,
            MediaMode::LowerVolume => Self::LowerVolume,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct MediaSetting {
    pub value: MediaMode,
    pub origin: Origin,
}

/// 숫자 칸(`stats.typing_cpm`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct NumberSetting {
    pub value: u32,
    pub origin: Origin,
}

/// `stt.language`. `None` 이면 자동 감지.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct LanguageSetting {
    pub value: Option<String>,
    pub origin: Origin,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct CatalogChoice {
    pub id: String,
    pub name: String,
    /// 지금 양자화(없으면 그 모델의 기본 양자화) 파일의 크기. 화면 바인딩이 64비트 정수를 받지 않아 `f64` 다.
    pub size_bytes: Option<f64>,
    /// 한국어와 영어를 모두 받는다.
    pub korean_and_english: bool,
    /// 지금 기본 STT 제공자가 쓰는 모델이다(대소문자는 가리지 않는다).
    pub current: bool,
    /// 카탈로그 `recommended`(models.md 「카탈로그」). 화면의 한 줄 설명을 여기서 고른다(D-68).
    pub recommended: Option<CatalogRecommendation>,
    /// 지금 양자화의 그 파일(크기와 같은 파일)을 받아 검증까지 했는가. 화면 값은 모델 저장소를 읽지 않아 `None` 이고,
    /// 명령이 [`mark_catalog_downloaded`] 로 채운다.
    pub downloaded: Option<bool>,
}

/// 카탈로그 `recommended`(기본 / 저사양 / 실험).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CatalogRecommendation {
    Default,
    LowSpec,
    Experimental,
}

/// `stt.providers.<stt.default>` 의 모델. `model`(카탈로그 ID)과 `model_path` 중 하나만 있다.
#[derive(Clone, PartialEq, Serialize, Type)]
pub struct SttView {
    pub provider: String,
    pub model: Option<String>,
    /// 사용자가 고른 GGUF 파일. 사용자 앞에 보이는 화면이라 그대로 싣는다(로그에는 싣지 않는다).
    pub model_path: Option<String>,
    pub quant: Option<String>,
    pub catalog: Vec<CatalogChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ReplacementView {
    #[serde(rename = "match")]
    pub pattern: String,
    pub to: String,
    pub regex: bool,
    pub particles: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum KeySource {
    /// OS 보안 저장소(`keychain:<이름>`). 화면에서 넣고 지운다.
    Keychain,
    /// 환경 변수(`env:<변수>`). 화면에서 넣지 않는다.
    Env,
}

/// API 키가 있는가. 키 값이나 그 일부는 싣지 않는다(구현 안내 규칙 3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeyState {
    Present,
    /// 항목이 없거나 비었다(환경 변수면 없거나 비었다).
    Missing,
    /// 저장소가 잠겼거나 접근을 거부하는 등 읽지 못했다. 이유는 참조 이름과 OS 가 준 사유뿐이다(`SecretError`). 「없음」
    /// 으로 보이면 사용자가 이미 넣은 키를 다시 넣으려 하므로 따로 둔다.
    Unreadable {
        reason: String,
    },
    /// 릴레이 토큰인데 쓰는 주소가 토큰을 받은 서버가 아니다(D-93). 키를 넣으라고 하지 않고 다시 연결하라고 알린다.
    OtherServer,
    /// 앱이 제 비밀을 두는 이름이라 키로 쓰지 않는다(D-94).
    Reserved,
    /// 릴레이 토큰(이나 그 기록)을 읽지 못했다. 다시 연결한다.
    TokenUnreadable,
}

/// LLM 제공자와 원격 STT 제공자(`stt.remote`, D-55)가 참조하는 API 키 하나. 값은 싣지 않는다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ApiKeyView {
    pub name: String,
    pub source: KeySource,
    /// 이 키를 쓰는 제공자 ID(LLM 제공자와 `stt.remote`).
    pub providers: Vec<String>,
    /// `state` 가 `other_server` 일 때 다른 서버를 가리키는 제공자(D-93).
    pub other_server: Vec<String>,
    pub state: KeyState,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct ScreenView {
    pub hotkeys: Vec<HotkeyField>,
    /// `hotkeys.record.mode`(`hybrid`·`push_to_talk`·`toggle`·`double_tap`).
    pub record_mode: TextSetting,
    /// `audio.input_device`(장치 이름 또는 `default`).
    pub input_device: TextSetting,
    /// `audio.media_during_recording`. 동작하지 않는 OS 에서는 `None` 이고 화면이 그 칸을 보이지 않는다(D-89).
    pub media_during_recording: Option<MediaSetting>,
    pub stt: SttView,
    /// STT 요청의 실제 언어(생략이면 주 언어 팩의 것, D-76).
    pub language: LanguageSetting,
    /// 「입력」 탭의 받아쓰기 언어 묶음(D-76 작업 C): 주 언어 팩·섞어 쓰는 언어·자동 감지.
    pub dictation: language::DictationLanguageView,
    /// 사전 화면의 「팩에서」 묶음. 사전 몫이 고른 팩의 항목이다.
    pub pack_dictionary: Option<language::PackDictionaryView>,
    pub vocabulary: Vec<String>,
    pub replacements: Vec<ReplacementView>,
    /// 「정리 방식(LLM)」(config.md 「설정 화면: 정리 방식(LLM)」).
    pub llm: llm::LlmView,
    /// 「프로필」(config.md 「설정 화면: 프로필」, D-49).
    pub profiles: profiles::ProfilesView,
    /// 「음성 인식(STT) 방식」(config.md 「설정 화면: 음성 인식(STT) 방식」, D-55).
    pub speech: stt::SpeechView,
    /// `stats.typing_cpm`(분당 글자 수). 「통계」 탭이 보이고 고친다(stats-dashboard.md 「지표」).
    pub typing_cpm: NumberSetting,
    /// `ui.language`(`system`·`ko`·`en`). 홈 「화면 언어」 칸이 보이고 고친다(D-70).
    pub ui_language: TextSetting,
    /// 저장된 설정의 경고(몫·키 경로).
    pub warnings: Vec<String>,
}

/// 저장된 값과 그것을 채워 검증한 설정으로 화면 값을 만든다. 보안 저장소는 읽지 않는다 — 칸을 저장할 때마다 키체인을
/// 열지 않게 API 키 상태는 [`api_key_status`] 가 따로 읽는다.
pub fn screen_view(loaded: &LoadedSettings) -> ScreenView {
    let stored = &loaded.settings.config;
    let config = &loaded.set.config;
    let has = |dotted: &str| stored_at(stored, dotted).is_some();

    let yields = yields(&loaded.set);
    let hotkeys = HotkeyName::ALL
        .into_iter()
        .map(|action| {
            let binding = match action {
                HotkeyName::Record => &config.hotkeys.record,
                HotkeyName::Cancel => &config.hotkeys.cancel,
                HotkeyName::PreviewOnce => &config.hotkeys.preview_once,
                HotkeyName::FinishRecording => &config.hotkeys.finish_recording,
                HotkeyName::PasteLast => &config.hotkeys.paste_last,
                HotkeyName::RetryLast => &config.hotkeys.retry_last,
                HotkeyName::FixLast => &config.hotkeys.fix_last,
                HotkeyName::EditSelection => &config.hotkeys.edit_selection,
                HotkeyName::PanelEditAll => &config.hotkeys.panel_edit_all,
                HotkeyName::PanelEditSelection => &config.hotkeys.panel_edit_selection,
                HotkeyName::PanelRespeak => &config.hotkeys.panel_respeak,
            };
            let dotted = format!("hotkeys.{}", action.key());
            let stored = if action.records() {
                // 녹음하는 단축키는 맵(`{ keys, mode }`)이면 `keys` 가 있어야 키를 정한 것이다.
                match stored_at(stored, &dotted) {
                    Some(Value::Object(map)) => map.contains_key("keys"),
                    Some(_) => true,
                    None => false,
                }
            } else {
                has(&dotted)
            };
            HotkeyField {
                action,
                keys: binding.as_ref().and_then(|b| b.keys.clone()),
                origin: origin(stored),
                yields_to: yields
                    .iter()
                    .find(|(yielded, _)| *yielded == action.owner())
                    .map(|(_, to)| to.clone()),
            }
        })
        .collect();

    let mode = config
        .hotkeys
        .record
        .as_ref()
        .map(|b| b.mode)
        .unwrap_or_default();
    let record_mode = TextSetting {
        value: serde_json::to_value(mode)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default(),
        origin: origin(has("hotkeys.record.mode")),
    };

    let provider = config.stt.default.clone();
    let definition = config.stt.providers.get(&provider);
    let quant = definition.and_then(|p| p.quant.clone());
    let model = definition.and_then(|p| p.model.clone());
    let catalog = Catalog::builtin()
        .models
        .iter()
        .map(|m| {
            let file = quant
                .as_deref()
                .and_then(|q| m.files.iter().find(|f| f.quant.eq_ignore_ascii_case(q)))
                .or_else(|| m.file(None));
            let speaks = |code: &str| m.languages.iter().any(|l| l == code);
            CatalogChoice {
                id: m.id.clone(),
                name: m.name.clone(),
                size_bytes: file.map(|f| f.size_bytes as f64),
                korean_and_english: speaks("ko") && speaks("en"),
                current: model
                    .as_deref()
                    .is_some_and(|id| id.eq_ignore_ascii_case(&m.id)),
                recommended: m.recommended.map(|r| match r {
                    Recommended::Default => CatalogRecommendation::Default,
                    Recommended::LowSpec => CatalogRecommendation::LowSpec,
                    Recommended::Experimental => CatalogRecommendation::Experimental,
                }),
                downloaded: None,
            }
        })
        .collect();

    ScreenView {
        hotkeys,
        record_mode,
        input_device: TextSetting {
            value: config.audio.input_device.clone(),
            origin: origin(has("audio.input_device")),
        },
        media_during_recording: talkloft_platform::media::SUPPORTED.then(|| MediaSetting {
            value: config.audio.media_during_recording.into(),
            origin: origin(has(MEDIA_KEY)),
        }),
        stt: SttView {
            provider,
            model,
            model_path: definition.and_then(|p| p.model_path.clone()),
            quant,
            catalog,
        },
        language: LanguageSetting {
            // 실제 요청 언어: 생략이면 주 언어 팩의 것(D-76).
            value: loaded
                .set
                .stt_language(None, &loaded.set.resolve_language(None).layer),
            origin: origin(has("stt.language")),
        },
        dictation: language::dictation_view(loaded),
        pack_dictionary: language::pack_dictionary_view(&loaded.set),
        vocabulary: loaded.set.dictionary.vocabulary.clone(),
        replacements: loaded
            .set
            .dictionary
            .replacements
            .iter()
            .map(|r| ReplacementView {
                pattern: r.pattern.clone(),
                to: r.to.clone(),
                regex: r.regex,
                particles: r.particles,
            })
            .collect(),
        llm: llm::llm_view(&loaded.set),
        profiles: profiles::profiles_view(loaded),
        speech: stt::speech_view(loaded),
        typing_cpm: NumberSetting {
            value: config.stats.typing_cpm,
            origin: origin(has("stats.typing_cpm")),
        },
        // `loaded.set` 에서는 떼어 냈다(받아쓰기 흐름에 가지 않는다). 화면 값은 `loaded.ui` 에서 읽는다.
        ui_language: TextSetting {
            value: loaded.ui.language.as_str().to_owned(),
            origin: origin(has(UI_LANGUAGE_KEY)),
        },
        warnings: lines(&loaded.warnings),
    }
}

/// 카탈로그 카드마다 그 파일을 받아 두었는지 채운다. `ready` 는 모델 저장소를 읽는다(명령이 넘긴다).
pub fn mark_catalog_downloaded(
    view: &mut SttView,
    set: &ConfigSet,
    ready: impl Fn(
        &talkloft_engine::catalog::CatalogModel,
        &talkloft_engine::catalog::ModelFile,
    ) -> bool,
) {
    let stt = &set.config.stt;
    let quant = stt
        .providers
        .get(&stt.default)
        .and_then(|p| p.quant.as_deref());
    for choice in &mut view.catalog {
        // 카드의 크기와 같은 파일(지금 양자화, 없으면 기본 양자화). 그 모델에 없는 양자화면 받을 파일이 없다.
        choice.downloaded = crate::model_setup::catalog_target(Some(&choice.id), quant)
            .ok()
            .map(|(model, file)| ready(model, file));
    }
}

fn origin(stored: bool) -> Origin {
    if stored {
        Origin::Stored
    } else {
        Origin::Default
    }
}

/// 저장된 기기 설정에서 `a.b.c` 자리의 값. 키가 없으면 `None`(값이 `null` 이면 `Some(Null)`).
fn stored_at<'a>(document: &'a Map<String, Value>, dotted: &str) -> Option<&'a Value> {
    let mut parts = dotted.split('.');
    let mut value = document.get(parts.next()?)?;
    for part in parts {
        value = value.as_object()?.get(part)?;
    }
    Some(value)
}

/// LLM 제공자와 원격 STT 제공자(D-55·D-73)가 참조하는 키를 이름별로 모아 있는지 읽어 본다. 고르는 규칙은 host 의
/// `secrets::api_key_status` 이고(Android 화면과 같은 규칙, D-72·D-73) 여기서는 화면 꼴로 옮기기만 한다. 「읽지 못함」은
/// 사유 문장(`SecretError`)을 함께 싣는다.
pub fn api_key_status(set: &ConfigSet, secrets: &Secrets) -> Vec<ApiKeyView> {
    talkloft_runtime::secrets::api_key_status(set, secrets)
        .into_iter()
        .map(|status| {
            let (name, source) = match status.reference {
                SecretRef::Keychain(name) => (name, KeySource::Keychain),
                SecretRef::Env(name) => (name, KeySource::Env),
            };
            ApiKeyView {
                name,
                source,
                providers: status.providers,
                other_server: status.other_server,
                state: key_state(status.state),
            }
        })
        .collect()
}

fn key_state(resolved: Result<(), SecretError>) -> KeyState {
    match resolved {
        Ok(()) => KeyState::Present,
        Err(error) if error.is_missing() => KeyState::Missing,
        Err(SecretError::OtherServer { .. }) => KeyState::OtherServer,
        Err(SecretError::Reserved { .. }) => KeyState::Reserved,
        Err(error) if error.is_token_unreadable() => KeyState::TokenUnreadable,
        Err(error) => KeyState::Unreadable {
            reason: error.to_string(),
        },
    }
}

// --- 칸 하나 바꾸기 ---------------------------------------------------------------------------

/// 「기본값으로」를 누를 수 있는 칸.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ScreenField {
    Hotkey(HotkeyName),
    RecordMode,
    InputDevice,
    MediaDuringRecording,
    Language,
    /// 「정리 방식」의 API 모델(`llm.providers.anthropic-fast.model`).
    ApiModel,
    /// 「통계」의 타이핑 속도(`stats.typing_cpm`).
    TypingCpm,
    /// 받아쓰기 언어와 섞어 쓰는 언어(언어 문서의 `primary`·`mixed`, D-76). 기본값은 한국어 + 영어.
    DictationLanguage,
}

/// 화면의 칸 하나에서 바꾼 것.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScreenEdit {
    /// 누른 키를 기록한 단축키.
    SetHotkey {
        action: HotkeyName,
        keys: String,
    },
    /// 「없음」: `null` 을 쓴다.
    NoHotkey {
        action: HotkeyName,
    },
    SetRecordMode {
        mode: String,
    },
    /// 목록에서 고른 장치 이름. `default` 는 시스템 기본 장치다.
    SetInputDevice {
        name: String,
    },
    /// 「녹음 중 미디어」.
    SetMediaDuringRecording {
        mode: MediaMode,
    },
    /// 카탈로그 모델. `model_path` 는 지운다.
    SetCatalogModel {
        id: String,
    },
    /// `ko`·`en`. `None` 이면 「자동 감지」(`null`).
    SetLanguage {
        language: Option<String>,
    },
    /// 「기본값으로」: 그 키를 지운다.
    Reset {
        field: ScreenField,
    },
    AddTerm {
        term: String,
    },
    RemoveTerm {
        term: String,
    },
    /// 같은 `match` 가 있으면 그 자리에서 바꾸고 없으면 끝에 더한다.
    PutReplacement {
        replacement: ReplacementView,
    },
    /// 사전 화면의 행 안 고치기: `from` 규칙을 그 자리에서 바꾼다. 찾을 말(`match`)을 바꿔도 순서는 그대로다(D-68).
    EditReplacement {
        from: String,
        replacement: ReplacementView,
    },
    RemoveReplacement {
        pattern: String,
    },
    /// 「정리 방식」: 방식 넷 중 하나를 `llm.chain` 으로 쓴다.
    SetLlmMethod {
        method: llm::LlmMethod,
    },
    /// `llm.providers.anthropic-fast.model`. 비우면 저장하지 않는다.
    SetApiModel {
        model: String,
    },
    /// `llm.providers.local.base_url`. 「찾기」에서 고른 서버도 이것으로 저장한다.
    SetLocalBaseUrl {
        base_url: String,
    },
    /// `llm.providers.local.model`.
    SetLocalModel {
        model: String,
    },
    /// LLM 화면 「내 서버」의 「릴레이 주소 쓰기」: `llm.providers.local` 을 쓰는 릴레이의 게이트웨이로(D-74).
    UseRelayForLlm,
    /// 「릴레이」 화면 「통합 처리로 받아쓰기」(`pipeline.mode`). 켜기는 쓰는 릴레이가 있어야 한다.
    SetIntegrated {
        on: bool,
    },
    /// `stats.typing_cpm`(분당 글자 수, 1 이상).
    SetTypingCpm {
        cpm: u32,
    },
    /// 「화면 언어」(`ui.language`, D-70). `system` 은 키를 지운다 — 시스템 언어 따르기는 저장된 값이 없는 상태다.
    SetUiLanguage {
        language: String,
    },
    /// 「업데이트 자동 확인」(`updates.auto_check`, distribution.md 「자동 업데이트」). 설정 창 「정보」와 첫 실행 안내가
    /// 쓴다. 끄기는 키를 지운다 — 내장 기본값이 꺼짐이다.
    SetAutoUpdateCheck {
        on: bool,
    },
    /// 「업데이트 채널」(`updates.channel`). 정식은 키를 지운다 — 내장 기본값이 정식이다.
    SetUpdateChannel {
        channel: crate::updater::UpdateChannel,
    },
    /// 「받아쓰기 언어」: 주 언어 팩(D-76). 새 팩에 없는 섞어 쓰는 언어는 같은 쓰기에서 뺀다.
    SetPrimaryPack {
        id: String,
    },
    /// 「섞어 쓰는 언어」: 고른 것 전부, 고른 순서(0~2개).
    SetMixedLanguages {
        codes: Vec<String>,
    },
    /// 「언어 자동 감지」: 켜면 `stt.language: null`, 끄면 주 언어 팩을 따른다.
    SetAutoDetect {
        on: bool,
    },
    /// 「팩에서」 묶음의 팩 사전 전체 켜기·끄기(`pack_dictionary`).
    SetPackDictionary {
        on: bool,
    },
    /// 「끄기」: 팩 항목 하나를 `hide` 에 더한다.
    HidePackItem {
        item: language::PackItemKindView,
        key: String,
    },
    /// 「켜기」·「팩에 없음」 줄 지우기: `hide` 에서 뺀다.
    UnhidePackItem {
        item: language::PackItemKindView,
        key: String,
    },
    /// 「내 사전으로 복사」: 팩 값으로 같은 키의 사용자 항목을 더한다.
    CopyPackItem {
        item: language::PackItemKindView,
        key: String,
    },
    /// 「가져온 팩 지우기」. 변경 기록을 남긴다(되돌릴 수 있다).
    RemoveLanguagePack {
        id: String,
    },
}

/// 칸 옆에 보일 검증 오류 하나. 설정 화면([`Saved::Rejected`])과 첫 실행 안내(`onboarding::picks::PickOutcome`)가
/// 같이 쓴다. 이유에는 키 이름 같은 구조 정보만 있다(진단과 같다, crates/config/src/diagnostic.rs 머리).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct FieldError {
    /// 몫 이름(`config`·`profiles`·`dictionary`·`prompt_rules` …).
    pub part: String,
    /// 그 몫 안의 키 경로(`hotkeys.cancel`, `replacements[0]`). 몫 전체의 오류면 빈 문자열.
    pub path: String,
    /// 코드를 모르는 화면·로그가 보는 문장(「~다」체). 코드가 있으면 [`FieldErrorCode::message`] 와 같다.
    pub message: String,
    /// 화면에서 고칠 수 있는 칸의 거절이면 그 까닭(D-70). 화면은 코드로 그 언어의 문장을 고르고, 없으면 `message` 를
    /// 그대로 보인다(설정 검증 진단·`EditError`).
    pub code: Option<FieldErrorCode>,
}

impl FieldError {
    pub fn new(part: &str, path: &str, message: impl Into<String>) -> Self {
        Self {
            part: part.to_owned(),
            path: path.to_owned(),
            message: message.into(),
            code: None,
        }
    }

    /// 코드를 단 칸 거절. 문장은 코드의 문장이다.
    pub fn coded(part: &str, path: &str, code: FieldErrorCode) -> Self {
        Self {
            message: code.message(),
            code: Some(code),
            ..Self::new(part, path, String::new())
        }
    }

    /// 기기 설정(`config`)의 키 하나.
    pub fn config(path: &str, code: FieldErrorCode) -> Self {
        Self::coded("config", path, code)
    }

    /// 쓰기 경로가 거부한 까닭. 설정 DB의 진단은 파일 자리에 몫 이름이 있다. 경고는 저장하지 않은 까닭이 아니라 뺀다.
    pub fn from_diagnostics(diagnostics: &talkloft_config::Diagnostics) -> Vec<Self> {
        use talkloft_config::Segment;
        diagnostics
            .errors()
            .map(|d| {
                let path = d.path.to_string();
                // 새 꼴 밖 릴레이 ID 의 거절은 화면 언어로 보이도록 코드를 단다(키와 할 일을 말한다).
                // ID 에 점이 있으면 표시 경로는 `pipeline.relays["My.Relay"]` 라 칸에서 읽는다.
                let code = match d.path.segments() {
                    [
                        Segment::Key(pipeline),
                        Segment::Key(relays),
                        Segment::Key(id),
                    ] if pipeline == "pipeline"
                        && relays == "relays"
                        && d.message
                            .starts_with(talkloft_runtime::settings::NEW_RELAY_ID_REFUSAL) =>
                    {
                        Some(FieldErrorCode::NewRelayId { id: id.clone() })
                    }
                    _ => None,
                };
                Self {
                    part: d.file.display().to_string(),
                    path,
                    message: d.message.clone(),
                    code,
                }
            })
            .collect()
    }

    /// 쓰기 경로가 바꿀 것을 얹지 못했다. 이유가 기기 설정의 키 경로를 이미 말한다(`EditError`).
    pub fn from_edit(error: &talkloft_config::settings::EditError) -> Self {
        Self::new("config", "", error.to_string())
    }
}

/// 화면의 치환 규칙을 사전 몫의 항목으로. 빈 `match` 는 거른다. 기본값(regex: false, particles: true)은 적지 않는다 —
/// 사용자가 정한 것만 저장한다.
fn replacement_entry(replacement: &ReplacementView) -> Result<Entry, Vec<FieldError>> {
    if replacement.pattern.trim().is_empty() {
        return Err(vec![FieldError::coded(
            "dictionary",
            "replacements",
            FieldErrorCode::MatchEmpty,
        )]);
    }
    let mut body = Map::new();
    body.insert("to".into(), json!(replacement.to));
    if replacement.regex {
        body.insert("regex".into(), json!(true));
    }
    if !replacement.particles {
        body.insert("particles".into(), json!(false));
    }
    Ok(Entry {
        key: replacement.pattern.clone(),
        body,
    })
}

/// 칸에서 바꾼 것을 쓰기 경로의 바꿀 것으로. 화면에서 바로 알 수 있는 오류(읽지 못하는 단축키 표기, 그 모델에 없는
/// 양자화, 빈 값)는 여기서 거른다. 겹침·참조 같은 설정 전체 검증은 쓰기 경로가 한다.
pub fn change_for(
    edit: &ScreenEdit,
    loaded: &LoadedSettings,
    platform: Platform,
) -> Result<Change, Vec<FieldError>> {
    let stored = &loaded.settings.config;
    let set = |dotted: &str, value: Value| Change::SetKey {
        path: KeyPath::parse(dotted),
        value,
    };
    let remove = |dotted: &str| Change::RemoveKey {
        path: KeyPath::parse(dotted),
    };
    let refuse = |dotted: &str, code: FieldErrorCode| Err(vec![FieldError::config(dotted, code)]);
    // 단축키 자리의 키·방식은 첫 실행 안내와 같은 공유 편집(`Change::SetHotkeyBinding`)으로 쓴다. 줄임 꼴(문자열)·`null`·없음이면
    // 쓰기 경로가 잠금 안에서 다시 읽은 값을 보고 `{ keys, mode }` 맵으로 바꿔 쓰므로, 키를 바꿔도 방식이, 방식을 바꿔도
    // 「없음」이던 키가 기본값으로 돌아가지 않는다.
    let binding =
        |dotted: &str, keys: Option<Value>, mode: Option<Value>| Change::SetHotkeyBinding {
            path: KeyPath::parse(dotted),
            keys,
            mode,
        };

    Ok(match edit {
        ScreenEdit::SetHotkey { action, keys } => {
            let dotted = hotkey_path(*action);
            let keys = keys.trim();
            let hotkey = match talkloft_platform::hotkey::parse_keys(keys, platform) {
                Ok(hotkey) => hotkey,
                Err(error) => return refuse(&dotted, FieldErrorCode::of_keys(&error)),
            };
            // 늘 등록되는 단축키는 입력 키를 받지 않는다(D-36). 녹음·처리 중에만 등록하는 셋(`cancel`·`preview_once`·
            // `finish_recording`)은 예외다. 쓰기 경로의 설정 검증도 같은 판정으로 거부하지만, 여기서 거르면 사용자가 고른
            // 키 경로로 바로 보인다.
            // 패널의 셋은 등록하지 않고 패널이 듣는다. 에디터가 쓰는 키와 글자를 받지 않는다.
            match action.owner() {
                HotkeyOwner::Global(global) if !global.only_while_busy() => {
                    if let Some(reason) = talkloft_platform::hotkey::record_key_refusal(&hotkey) {
                        return Err(vec![hotkey_refusal("config", &dotted, reason)]);
                    }
                }
                HotkeyOwner::Global(_) => {}
                HotkeyOwner::Panel(_) => {
                    if let Some(reason) = panel_key_refusal(keys, platform) {
                        return Err(vec![panel_hotkey_refusal(&dotted, reason)]);
                    }
                }
            }
            if let Some(taken) = screen_hotkey_taken(&loaded.set, *action, keys) {
                return refuse(&dotted, taken);
            }
            binding(
                &format!("hotkeys.{}", action.key()),
                Some(Value::String(keys.to_owned())),
                None,
            )
        }
        ScreenEdit::NoHotkey { action } => {
            if action.records() {
                binding(
                    &format!("hotkeys.{}", action.key()),
                    Some(Value::Null),
                    None,
                )
            } else {
                set(&hotkey_path(*action), Value::Null)
            }
        }
        ScreenEdit::SetRecordMode { mode } => {
            if serde_json::from_value::<talkloft_config::HotkeyMode>(json!(mode)).is_err() {
                return refuse(
                    "hotkeys.record.mode",
                    FieldErrorCode::UnknownHotkeyMode {
                        value: mode.clone(),
                    },
                );
            }
            binding("hotkeys.record", None, Some(json!(mode)))
        }
        ScreenEdit::SetInputDevice { name } => {
            if name.trim().is_empty() {
                return refuse("audio.input_device", FieldErrorCode::InputDeviceEmpty);
            }
            set("audio.input_device", json!(name))
        }
        ScreenEdit::SetMediaDuringRecording { mode } => {
            set(MEDIA_KEY, json!(MediaDuringRecording::from(*mode)))
        }
        ScreenEdit::SetCatalogModel { id } => {
            let stt = &loaded.set.config.stt;
            let provider = format!("stt.providers.{}", stt.default);
            let quant = stt
                .providers
                .get(&stt.default)
                .and_then(|p| p.quant.as_deref());
            match crate::model_setup::catalog_target(Some(id), quant) {
                Ok((model, _)) => Change::SetSttModel(SttModel::Catalog(model.id.clone())),
                Err(error) => {
                    let key = if crate::model_setup::catalog_target(Some(id), None).is_ok() {
                        "quant"
                    } else {
                        "model"
                    };
                    return Err(vec![model_refusal(
                        "config",
                        &format!("{provider}.{key}"),
                        &error,
                    )]);
                }
            }
        }
        ScreenEdit::SetLanguage { language } => match language.as_deref() {
            None => set("stt.language", Value::Null),
            Some(code @ ("ko" | "en")) => set("stt.language", json!(code)),
            Some(other) => {
                return refuse(
                    "stt.language",
                    FieldErrorCode::LanguageNotPickable {
                        value: other.to_owned(),
                    },
                );
            }
        },
        ScreenEdit::Reset { field } => match field {
            ScreenField::Hotkey(action) if action.records() => {
                let dotted = format!("hotkeys.{}", action.key());
                match stored_at(stored, &dotted) {
                    Some(Value::Object(_)) => remove(&format!("{dotted}.keys")),
                    _ => remove(&dotted),
                }
            }
            ScreenField::Hotkey(other) => remove(&hotkey_path(*other)),
            ScreenField::RecordMode => remove("hotkeys.record.mode"),
            ScreenField::InputDevice => remove("audio.input_device"),
            ScreenField::MediaDuringRecording => remove(MEDIA_KEY),
            ScreenField::Language => remove("stt.language"),
            ScreenField::ApiModel => set(llm::API_MODEL_KEY, json!(llm::DEFAULT_API_MODEL)),
            ScreenField::TypingCpm => remove(TYPING_CPM_KEY),
            ScreenField::DictationLanguage => Change::Batch(vec![
                Change::RemoveLanguageKey {
                    path: KeyPath::root().key("primary"),
                },
                Change::RemoveLanguageKey {
                    path: KeyPath::root().key("mixed"),
                },
            ]),
        },
        ScreenEdit::AddTerm { term } => {
            let term = term.trim();
            if term.is_empty() {
                return Err(vec![FieldError::coded(
                    "dictionary",
                    "vocabulary",
                    FieldErrorCode::TermEmpty,
                )]);
            }
            Change::AddTerm(term.to_owned())
        }
        ScreenEdit::RemoveTerm { term } => Change::RemoveTerm(term.clone()),
        ScreenEdit::PutReplacement { replacement } => {
            Change::PutReplacement(replacement_entry(replacement)?)
        }
        ScreenEdit::EditReplacement { from, replacement } => Change::EditReplacement {
            from: from.clone(),
            entry: replacement_entry(replacement)?,
        },
        ScreenEdit::RemoveReplacement { pattern } => Change::RemoveReplacement(pattern.clone()),
        ScreenEdit::SetLlmMethod { method } => set("llm.chain", json!(method.chain())),
        ScreenEdit::SetApiModel { model } => match llm::model_name(model) {
            Ok(model) => set(llm::API_MODEL_KEY, json!(model)),
            Err(code) => return refuse(llm::API_MODEL_KEY, code),
        },
        ScreenEdit::SetLocalBaseUrl { base_url } => match llm::base_url(base_url) {
            Ok(url) => set(llm::LOCAL_BASE_URL_KEY, json!(url)),
            Err(code) => return refuse(llm::LOCAL_BASE_URL_KEY, code),
        },
        ScreenEdit::SetLocalModel { model } => match llm::model_name(model) {
            Ok(model) => set(llm::LOCAL_MODEL_KEY, json!(model)),
            Err(code) => return refuse(llm::LOCAL_MODEL_KEY, code),
        },
        ScreenEdit::UseRelayForLlm => crate::relay::gateway_llm_change(&loaded.set)?,
        ScreenEdit::SetIntegrated { on } => crate::relay::integrated_change(*on, &loaded.set)?,
        ScreenEdit::SetTypingCpm { cpm } => {
            if *cpm == 0 {
                return refuse(TYPING_CPM_KEY, FieldErrorCode::TypingCpmZero);
            }
            // 내장 기본값과 같은 값은 사용자 값으로 굳히지 않고 키를 지운다(config.md 「기본 설정」).
            if *cpm == talkloft_config::config_file::StatsConfig::default().typing_cpm {
                remove(TYPING_CPM_KEY)
            } else {
                set(TYPING_CPM_KEY, json!(cpm))
            }
        }
        ScreenEdit::SetUiLanguage { language } => {
            use talkloft_config::config_file::UiLanguage;
            match UiLanguage::ALL.into_iter().find(|l| l.as_str() == language) {
                Some(UiLanguage::System) => remove(UI_LANGUAGE_KEY),
                Some(chosen) => set(UI_LANGUAGE_KEY, json!(chosen.as_str())),
                None => {
                    return refuse(
                        UI_LANGUAGE_KEY,
                        FieldErrorCode::UnknownUiLanguage {
                            value: language.clone(),
                        },
                    );
                }
            }
        }
        ScreenEdit::SetAutoUpdateCheck { on } => {
            if *on {
                set(AUTO_UPDATE_CHECK_KEY, json!(true))
            } else {
                remove(AUTO_UPDATE_CHECK_KEY)
            }
        }
        ScreenEdit::SetUpdateChannel { channel } => match channel {
            crate::updater::UpdateChannel::Stable => remove(UPDATE_CHANNEL_KEY),
            crate::updater::UpdateChannel::Preview => set(UPDATE_CHANNEL_KEY, json!("preview")),
        },
        ScreenEdit::SetPrimaryPack { id } => language::set_primary(&loaded.set, id)?,
        ScreenEdit::SetMixedLanguages { codes } => language::set_mixed(&loaded.set, codes)?,
        ScreenEdit::SetAutoDetect { on } => language::set_auto_detect(*on),
        ScreenEdit::SetPackDictionary { on } => language::set_pack_dictionary(*on),
        ScreenEdit::HidePackItem { item, key } => Change::HidePackItem {
            kind: (*item).into(),
            key: key.clone(),
        },
        ScreenEdit::UnhidePackItem { item, key } => Change::UnhidePackItem {
            kind: (*item).into(),
            key: key.clone(),
        },
        ScreenEdit::CopyPackItem { item, key } => {
            language::copy_item(&loaded.set, (*item).into(), key)?
        }
        ScreenEdit::RemoveLanguagePack { id } => Change::RemoveLanguagePack(id.clone()),
    })
}

/// 늘 등록되는 단축키로 받지 않는 거절(`record_key_refusal`). 설정 화면·프로필·설정 도우미가 같이 쓴다.
pub fn hotkey_refusal(part: &str, path: &str, reason: &str) -> FieldError {
    match FieldErrorCode::of_record_key_refusal(reason) {
        Some(code) => FieldError::coded(part, path, code),
        None => FieldError::new(part, path, reason),
    }
}

/// 패널 단축키로 받지 않는 거절(`panel_key_refusal`).
fn panel_hotkey_refusal(path: &str, reason: &str) -> FieldError {
    match FieldErrorCode::of_panel_key_refusal(reason) {
        Some(code) => FieldError::config(path, code),
        None => FieldError::new("config", path, reason),
    }
}

/// 카탈로그 모델·양자화를 고르지 못한 거절(`catalog_target`).
pub fn model_refusal(
    part: &str,
    path: &str,
    problem: &crate::model_setup::ModelProblem,
) -> FieldError {
    match FieldErrorCode::of_model_problem(problem) {
        Some(code) => FieldError::coded(part, path, code),
        None => FieldError::new(part, path, problem.to_string()),
    }
}

/// 「입력」 탭의 녹음 중 미디어 칸.
const MEDIA_KEY: &str = "audio.media_during_recording";

/// 「통계」 탭의 타이핑 속도 칸.
const TYPING_CPM_KEY: &str = "stats.typing_cpm";

/// 홈의 「화면 언어」 칸.
const UI_LANGUAGE_KEY: &str = "ui.language";
const AUTO_UPDATE_CHECK_KEY: &str = "updates.auto_check";
const UPDATE_CHANNEL_KEY: &str = "updates.channel";

fn hotkey_path(action: HotkeyName) -> String {
    match action {
        HotkeyName::Record => "hotkeys.record.keys".to_owned(),
        other => format!("hotkeys.{}", other.key()),
    }
}

/// 모델 카드 「받기」가 받기를 마친 뒤 쓸 것(D-86). [`plan_download_pick`] 이 만들고 셸이 받기가 끝날 때까지 들고
/// 있다가 [`finish_download_pick`] 에 넘긴다. 앱을 끄면 함께 사라져 아무것도 쓰지 않는다.
#[derive(Debug, Clone, PartialEq)]
pub struct DownloadPick {
    id: String,
    /// 받을 카탈로그 모델과 파일(지금 양자화의 것, `Services::start_download` 와 같다).
    pub model: &'static talkloft_engine::catalog::CatalogModel,
    pub file: &'static talkloft_engine::catalog::ModelFile,
    /// 누른 때의 모델 자리. 끝날 때 이것과 다르면 그 사이 사용자가 다른 값을 고른 것이라 덮지 않는다.
    clicked: SttSlot,
}

/// 쓰는 이 기기 모델을 정하는 값: `stt.default` 와 그 제공자의 `model`·`model_path`·`quant`.
#[derive(Debug, Clone, PartialEq)]
struct SttSlot {
    default: String,
    model: Option<String>,
    model_path: Option<String>,
    quant: Option<String>,
}

fn stt_slot(set: &ConfigSet) -> SttSlot {
    let stt = &set.config.stt;
    let provider = stt.providers.get(&stt.default);
    SttSlot {
        default: stt.default.clone(),
        model: provider.and_then(|p| p.model.clone()),
        model_path: provider.and_then(|p| p.model_path.clone()),
        quant: provider.and_then(|p| p.quant.clone()),
    }
}

/// 모델 카드 「받기」의 앞 절반(D-86, D-68 「기본 설정」을 보완): 아무것도 쓰지 않고, 받기를 시작해도 되는지만 본다.
/// `running` 은 아직 끝나지 않은 받기의 파일이다. 다른 파일을 받는 중이면 받기가 거절되므로
/// [`CommandError::ModelDownloadBusy`] 다. 그 모델로 바꿀 수 없으면(모르는 모델, 그 모델에 없는 양자화, 설정 검증 실패)
/// 안쪽 `Err` 로 까닭을 돌려준다 — 쓰기 경로와 같은 검증을 사본에 미리 돌린다.
pub fn plan_download_pick(
    id: &str,
    loaded: &LoadedSettings,
    platform: Platform,
    running: Option<&talkloft_engine::catalog::ModelFile>,
) -> Result<Result<DownloadPick, Vec<FieldError>>, CommandError> {
    let edit = ScreenEdit::SetCatalogModel { id: id.to_owned() };
    let change = match change_for(&edit, loaded, platform) {
        Ok(change) => change,
        Err(errors) => return Ok(Err(errors)),
    };
    // 받을 파일은 지금 양자화의 것이다. 모르는 모델·없는 양자화는 위 `change_for` 가 이미 거부했다.
    let stt = &loaded.set.config.stt;
    let quant = stt
        .providers
        .get(&stt.default)
        .and_then(|p| p.quant.as_deref());
    let (model, file) = crate::model_setup::catalog_target(Some(id), quant)
        .map_err(|problem| CommandError::Model { problem })?;
    if let Some(Err(busy)) = crate::model_setup::when_downloading(running, file, true) {
        return Err(busy);
    }
    let mut next = loaded.settings.clone();
    if let Err(error) = next.apply(&change) {
        return Ok(Err(vec![FieldError::from_edit(&error)]));
    }
    if let Err(diagnostics) = LoadedSettings::check(next, platform) {
        return Ok(Err(FieldError::from_diagnostics(&diagnostics)));
    }
    Ok(Ok(DownloadPick {
        id: id.to_owned(),
        model,
        file,
        clicked: stt_slot(&loaded.set),
    }))
}

/// [`finish_download_pick`] 의 결과.
#[derive(Debug, Clone, PartialEq)]
pub enum PickFinish {
    /// 그 모델로 썼다.
    Wrote,
    /// 받기가 실패했거나 멈췄다. 쓰던 모델이 그대로다.
    NotFinished,
    /// 받는 동안 모델 자리가 바뀌었다(사용자가 다른 모델을 골랐다). 덮지 않는다.
    ChangedMeanwhile,
    /// 끝날 때의 설정으로는 바꿀 수 없다. 쓰지 않는다.
    Refused(Vec<FieldError>),
}

/// 모델 카드 「받기」의 뒤 절반(D-86): 받기가 끝났을 때 부른다. `Finished`(받아 검증함)이고 모델 자리가 누른 때와
/// 같을 때만 그 모델을 `stt.default` 제공자의 모델로 쓴다(화면 출처라 변경 기록에 남는다). 사용자가 누른 받기의
/// 결과로 쓰고 그 사이 고른 값은 덮지 않으므로 「앱이 사용자 모르게 값을 바꾸지 않는다」(D-27)를 지킨다.
pub fn finish_download_pick(
    pick: &DownloadPick,
    event: &crate::model_setup::ModelDownload,
    loaded: &LoadedSettings,
    platform: Platform,
    write: impl FnOnce(Edit) -> Result<SettingsWritten, SettingsWriteError>,
) -> Result<PickFinish, SettingsWriteError> {
    if !matches!(event, crate::model_setup::ModelDownload::Finished) {
        return Ok(PickFinish::NotFinished);
    }
    if stt_slot(&loaded.set) != pick.clicked {
        return Ok(PickFinish::ChangedMeanwhile);
    }
    let edit = ScreenEdit::SetCatalogModel {
        id: pick.id.clone(),
    };
    let change = match change_for(&edit, loaded, platform) {
        Ok(change) => change,
        Err(errors) => return Ok(PickFinish::Refused(errors)),
    };
    match write(Edit::Screen(change)) {
        Ok(_) => Ok(PickFinish::Wrote),
        Err(SettingsWriteError::Write(WriteError::Invalid(diagnostics))) => Ok(
            PickFinish::Refused(FieldError::from_diagnostics(&diagnostics)),
        ),
        Err(SettingsWriteError::Write(WriteError::Edit(error))) => {
            Ok(PickFinish::Refused(vec![FieldError::from_edit(&error)]))
        }
        Err(error) => Err(error),
    }
}

/// 「받기」를 누른 결과(D-86). 받기를 시작했으면 쓰는 모델은 받기가 끝난 뒤에 바뀐다. `Rejected` 는 그 모델로 바꿀 수
/// 없어 받지도 않은 것이다(까닭은 칸 옆에 보인다).
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DownloadPickStart {
    Started,
    Rejected { errors: Vec<FieldError> },
}

/// GGUF 파일 고르기. 대화 상자가 준 경로는 절대 경로다. 아니면 거부한다(config.md 「config.yaml」 `model_path`).
pub fn model_file_change(path: &Path) -> Result<Change, Vec<FieldError>> {
    if !path.is_absolute() {
        return Err(vec![FieldError::config(
            "stt.providers.*.model_path",
            FieldErrorCode::PathNotAbsolute,
        )]);
    }
    Ok(Change::SetSttModel(SttModel::File(
        path.to_string_lossy().into_owned(),
    )))
}

/// 쓰기 결과. `Rejected` 는 검증에 실패해 아무것도 쓰지 않은 것이다(칸 옆에 보인다).
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Saved {
    Saved {
        view: Box<ScreenView>,
        /// 저장한 뒤의 경고(사전 중복, 정규식 컴파일 실패 등)와, 저장은 했지만 실행 중 설정에 반영하지 못한 이유.
        warnings: Vec<String>,
    },
    Rejected {
        errors: Vec<FieldError>,
    },
}

/// 저장한 뒤 칸 옆에 보일 경고: 반영 진단(사전 중복, 정규식 컴파일 실패 등)과, 저장은 했지만 실행 중 설정에 반영하지
/// 못한 이유. 설정 화면과 첫 실행 안내(`onboarding::picks`)가 같이 쓴다(onboarding.md 「단계」의 화면 목록(반영 경고)).
///
/// 다른 단축키에 져서 쓰지 않는 단축키의 경고는 싣지 않는다. 진단은 바꾼 칸이 아니라 설정 전체의 것이라, 실으면 무관한
/// 칸을 저장할 때마다 나온다. 까닭은 그 단축키 줄이 보인다([`HotkeyField::yields_to`]).
pub fn written_warnings(written: &SettingsWritten) -> Vec<String> {
    let mut warnings: Vec<String> = written
        .outcome
        .diagnostics
        .0
        .iter()
        .filter(|d| d.kind != DiagnosticKind::YieldedHotkey)
        .map(ToString::to_string)
        .collect();
    if let Some(error) = &written.outcome.assembly_error {
        warnings.push(format!(
            "저장했지만 실행 중 설정에 반영하지 못해 이전 설정을 계속 사용합니다: {error}"
        ));
    }
    warnings
}

/// 쓰기 경로로 쓴다. 검증 실패·바꿀 것 오류는 [`Saved::Rejected`], DB 오류 등은 `Err`. 쓴 뒤의 화면 값은 `view` 가
/// 다시 읽는다.
pub fn save(
    write: impl FnOnce(Edit) -> Result<SettingsWritten, SettingsWriteError>,
    edit: Edit,
    view: impl FnOnce() -> Result<ScreenView, CommandError>,
) -> Result<Saved, CommandError> {
    match write(edit) {
        Ok(written) => Ok(Saved::Saved {
            view: Box::new(view()?),
            warnings: written_warnings(&written),
        }),
        Err(SettingsWriteError::Write(WriteError::Invalid(diagnostics))) => Ok(Saved::Rejected {
            errors: FieldError::from_diagnostics(&diagnostics),
        }),
        Err(SettingsWriteError::Write(WriteError::Edit(error))) => Ok(Saved::Rejected {
            errors: vec![FieldError::from_edit(&error)],
        }),
        Err(error) => Err(CommandError::of_settings_write(error)),
    }
}

// --- 내용 디버그 (logging.md 「내용 디버그 모드」) ----------------------------------------------

/// 켤 수 있는 시간(1시간, 24시간).
pub const CONTENT_DEBUG_HOURS: [i64; 2] = [1, 24];

/// 켜기는 지금 시각에 고른 시간을 더한 끝 시각, 끄기(`None`)는 지금 시각을 `logging.content_debug_until` 에 쓴다.
/// 끝 시각은 사용자 시간대의 오프셋을 붙인 RFC 3339 다(`2026-10-14T15:00:00+09:00`).
pub fn content_debug_change(
    hours: Option<i64>,
    now: Timestamp,
    tz: &TimeZone,
) -> Result<Change, String> {
    let until = match hours {
        None => now,
        Some(hours) if CONTENT_DEBUG_HOURS.contains(&hours) => now
            .checked_add(SignedDuration::from_hours(hours))
            .map_err(|e| e.to_string())?,
        Some(hours) => {
            return Err(format!(
                "내용 디버그는 1시간이나 24시간만 켤 수 있습니다({hours}시간)"
            ));
        }
    };
    let text = until
        .to_zoned(tz.clone())
        .strftime("%Y-%m-%dT%H:%M:%S%:z")
        .to_string();
    Ok(Change::SetKey {
        path: KeyPath::parse(crate::content_debug::UNTIL_KEY),
        value: Value::String(text),
    })
}

// --- 미리보기 (가져오기·되돌리기) ----------------------------------------------------------------

/// 몫 하나의 바뀐 것(문자열로). 키 경로는 `a.b` 꼴, 본문 전체(`prompts/rules.md`)는 빈 문자열이다.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type)]
pub struct ChangesView {
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    pub reordered: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PartView {
    /// 몫 이름(`config`·`profiles`·`dictionary`·`prompt_rules`·`prompt_styles`·`prompt_examples`).
    pub part: String,
    pub file: String,
    pub keys: ChangesView,
    pub profiles: ChangesView,
    pub vocabulary: ChangesView,
    pub replacements: ChangesView,
}

pub fn preview_view(preview: &Preview) -> Vec<PartView> {
    preview.parts.iter().map(part_view).collect()
}

fn part_view(part: &PartPreview) -> PartView {
    let strings = |changes: &Changes<String>| ChangesView {
        added: changes.added.clone(),
        changed: changes.changed.clone(),
        removed: changes.removed.clone(),
        reordered: changes.reordered,
    };
    let paths = |paths: &[KeyPath]| paths.iter().map(ToString::to_string).collect();
    PartView {
        part: part.part.name().to_owned(),
        file: part.part.file_name().to_owned(),
        keys: ChangesView {
            added: paths(&part.keys.added),
            changed: paths(&part.keys.changed),
            removed: paths(&part.keys.removed),
            reordered: part.keys.reordered,
        },
        profiles: strings(&part.profiles),
        vocabulary: strings(&part.vocabulary),
        replacements: strings(&part.replacements),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ImportPreview {
    /// 확인할 때 돌려줄 표. 미리보기를 다시 만들면 앞 표는 쓸 수 없다.
    pub token: u32,
    pub merge: bool,
    pub parts: Vec<PartView>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ImportPrepared {
    Ready(ImportPreview),
    /// 읽기·검증에 실패했다. `messages` 는 오류 위치(파일·줄·키 경로)가 붙은 진단 줄, `errors` 는 화면이 지금 언어로
    /// 보일 코드가 있는 거절(새 꼴 밖 릴레이 ID, `pipeline.relays.<id>`)이다. 둘 다 있으면 둘 다 보인다.
    Rejected {
        messages: Vec<String>,
        errors: Vec<FieldError>,
    },
}

/// 가져오기 미리보기의 거절([`ImportPrepared::Rejected`] 의 몸).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRejected {
    pub messages: Vec<String>,
    pub errors: Vec<FieldError>,
}

impl ImportRejected {
    fn messages(messages: Vec<String>) -> Self {
        Self {
            messages,
            errors: Vec::new(),
        }
    }
}

/// 고른 파일·폴더를 읽어 지금 저장된 값에 얹어 검증하고 미리보기를 만든다(쓰지 않는다).
pub fn prepare_import(
    picked: &[PathBuf],
    merge: bool,
    stored: &Settings,
    platform: Platform,
) -> Result<Imported, ImportRejected> {
    let files = read_import_files(picked).map_err(|d| ImportRejected::messages(lines(&d.0)))?;
    let mode = if merge {
        ImportMode::Merge
    } else {
        ImportMode::Replace
    };
    let imported = import(&files, stored, &ImportOptions::new(mode, platform))
        .map_err(|d| ImportRejected::messages(lines(&d.0)))?;
    // 검증은 꼴 밖 릴레이 ID 를 경고로만 낸다. 쓰기 경로는 새로 들어오는 것을 거절하므로(host
    // `new_relay_id_problems`) 미리보기에서 먼저 그 키와 할 일을 알린다 — 확인을 누른 뒤에야 실패하지 않게.
    let mut after = stored.clone();
    if after.apply(&imported.change).is_ok() {
        let problems = talkloft_runtime::settings::new_relay_id_problems(stored, &after);
        if !problems.is_empty() {
            return Err(ImportRejected {
                messages: Vec::new(),
                errors: FieldError::from_diagnostics(&talkloft_config::Diagnostics(problems)),
            });
        }
    }
    Ok(imported)
}

/// 변경 기록 한 줄(config.md 「되돌리기」: 시각, 종류, 바뀐 몫).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ChangeView {
    pub id: String,
    /// 사용자 시간대(`2026-10-14 15:00:00`).
    pub at_local: String,
    /// `import`·`agent_apply`·`playground`·`undo`.
    pub source: String,
    pub kinds: Vec<String>,
}

pub fn change_view(change: &SettingsChange, tz: &TimeZone) -> ChangeView {
    ChangeView {
        id: change.id.to_string(),
        at_local: Timestamp::from_millisecond(change.created_at.0)
            .map(|t| {
                t.to_zoned(tz.clone())
                    .strftime("%Y-%m-%d %H:%M:%S")
                    .to_string()
            })
            .unwrap_or_default(),
        source: change.source.to_string(),
        kinds: change.kinds.clone(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct UndoPreview {
    /// 확인할 때 돌려줄 표(가져오기와 같다). 명령이 채운다.
    pub token: u32,
    pub change: ChangeView,
    pub parts: Vec<PartView>,
    /// 되돌리면 설정 검증에 실패한다(그 뒤 다른 몫이 바뀌었다). 있으면 되돌리지 않는다.
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

pub fn undo_preview_view(
    stored: &Settings,
    record: SettingsChange,
    platform: Platform,
    tz: &TimeZone,
) -> Result<UndoPreview, CommandError> {
    let change = change_view(&record, tz);
    let preview = undo_preview(stored, record, platform).map_err(CommandError::of_write)?;
    let (errors, warnings) = match &preview.check {
        Ok(loaded) => (Vec::new(), lines(&loaded.warnings)),
        Err(diagnostics) => (lines(&diagnostics.0), Vec::new()),
    };
    Ok(UndoPreview {
        token: 0,
        change,
        parts: preview_view(&preview.preview),
        errors,
        warnings,
    })
}

// --- 내보내기 -------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ExportTarget {
    /// 고른 폴더 기준 경로(`config.yaml`, `prompts/rules.md`).
    pub file: String,
    pub exists: bool,
}

#[derive(Clone, PartialEq, Eq, Serialize, Type)]
pub struct ExportPlan {
    pub token: u32,
    /// 고른 폴더. 사용자 앞에 보이는 화면이라 그대로 싣는다.
    pub folder: String,
    pub files: Vec<ExportTarget>,
}

/// 저장된 값만 내보낸다(config.md 「내보내기」). 고른 몫에 저장된 값이 없으면 그 파일은 없다.
pub fn export_files(settings: &Settings, parts: &[Part], platform: Platform) -> Vec<ExportFile> {
    export(
        settings,
        parts,
        &ExportOptions {
            platform,
            redact: false,
        },
    )
}

pub fn export_targets(folder: &Path, files: &[ExportFile]) -> Vec<ExportTarget> {
    files
        .iter()
        .map(|file| ExportTarget {
            file: file.part.file_name().to_owned(),
            exists: folder.join(file.part.file_name()).exists(),
        })
        .collect()
}

/// 몫 파일을 쓴다. 같은 이름 파일은 사용자가 화면에서 그 목록을 보고 승인한 것(`approved`, 폴더 기준 경로)만 같은
/// 폴더의 임시 파일에 다 쓴 뒤 바꿔치기로 덮어쓴다(config.md 「내보내기」). 승인하지 않은 같은 이름 파일이 하나라도
/// 있으면 아무것도 쓰지 않는다 — 미리보기 뒤에 생긴 파일도 그렇다. 쓴 파일(폴더 기준).
pub fn write_export(
    folder: &Path,
    files: &[ExportFile],
    approved: &[String],
) -> Result<Vec<String>, CommandError> {
    let targets: Vec<(PathBuf, &ExportFile)> = files
        .iter()
        .map(|file| (folder.join(file.part.file_name()), file))
        .collect();
    let existing: Vec<String> = targets
        .iter()
        .filter(|(target, file)| {
            target.exists() && !approved.iter().any(|name| name == file.part.file_name())
        })
        .map(|(_, file)| file.part.file_name().to_owned())
        .collect();
    if !existing.is_empty() {
        return Err(CommandError::ExportExists { files: existing });
    }
    let mut written = Vec::new();
    for (target, file) in &targets {
        let name = file.part.file_name();
        replace_file(target, file.text.as_bytes()).map_err(|e| CommandError::FileWrite {
            detail: format!("{name}: {e}"),
        })?;
        written.push(name.to_owned());
    }
    Ok(written)
}

/// 같은 폴더의 임시 파일에 다 쓴 뒤 바꿔치기한다. 도중에 멈춰도 원래 파일은 그대로다.
fn replace_file(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let parent = target.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp = parent.join(format!(".{file_name}.talkloft-tmp"));
    let result = std::fs::File::create(&temp)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&temp, target));
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

/// 이름으로 몫. 비었으면 전부.
pub fn parts_named(names: &[String]) -> Result<Vec<Part>, String> {
    if names.is_empty() {
        return Ok(Part::ALL.to_vec());
    }
    names
        .iter()
        .map(|name| {
            Part::ALL
                .into_iter()
                .find(|part| part.name() == name)
                .ok_or_else(|| format!("알 수 없는 항목 `{name}`"))
        })
        .collect()
}

// --- 미리보기와 확인 사이에 쥐는 것 ---------------------------------------------------------------

/// 미리보기와 확인 사이에 쥐는 것. 확인은 미리보기의 표를 돌려줘야 쓴다 — 그사이 다른 미리보기를 만들었으면 앞 표는
/// 쓸 수 없다. 쓰기 경로는 확인할 때 지금 행을 다시 읽어 얹으므로, 그사이 CLI 가 쓴 값을 덮어 잃지 않는다.
#[derive(Default)]
pub struct Pending {
    next: Mutex<u32>,
    import: Mutex<Option<(u32, Change)>>,
    undo: Mutex<Option<(u32, SettingsChangeId)>>,
    export: Mutex<Option<(u32, PathBuf, Vec<Part>)>>,
}

impl Pending {
    fn token(&self) -> u32 {
        let mut next = crate::shell::lock(&self.next);
        *next = next.wrapping_add(1);
        *next
    }

    pub fn hold_import(&self, change: Change) -> u32 {
        let token = self.token();
        *crate::shell::lock(&self.import) = Some((token, change));
        token
    }

    /// 표가 맞으면 쥔 바꿀 것을 꺼낸다(한 번만).
    pub fn take_import(&self, token: u32) -> Option<Change> {
        let mut held = crate::shell::lock(&self.import);
        match held.take() {
            Some((held_token, change)) if held_token == token => Some(change),
            other => {
                *held = other;
                None
            }
        }
    }

    /// 되돌리기 미리보기를 보인 기록. 확인은 이 표로만 한다 — 그사이 다른 기록의 미리보기를 열었으면 앞 표는 쓸 수 없다.
    pub fn hold_undo(&self, id: SettingsChangeId) -> u32 {
        let token = self.token();
        *crate::shell::lock(&self.undo) = Some((token, id));
        token
    }

    pub fn take_undo(&self, token: u32) -> Option<SettingsChangeId> {
        let mut held = crate::shell::lock(&self.undo);
        match held.take() {
            Some((held_token, id)) if held_token == token => Some(id),
            other => {
                *held = other;
                None
            }
        }
    }

    pub fn hold_export(&self, folder: PathBuf, parts: Vec<Part>) -> u32 {
        let token = self.token();
        *crate::shell::lock(&self.export) = Some((token, folder, parts));
        token
    }

    pub fn take_export(&self, token: u32) -> Option<(PathBuf, Vec<Part>)> {
        let mut held = crate::shell::lock(&self.export);
        match held.take() {
            Some((held_token, folder, parts)) if held_token == token => Some((folder, parts)),
            other => {
                *held = other;
                None
            }
        }
    }
}

// 사용자 이름이 들 수 있는 경로(`model_path`, 고른 폴더)는 화면에는 그대로 보이지만 로그(`Debug`)에는 싣지 않는다 —
// crates/config/src/redact.rs 머리의 경로 규칙. 찍는 꼴(`<redacted len=N>`)도 거기와 같다.
struct HiddenPath<'a>(&'a str);

impl fmt::Debug for HiddenPath<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<redacted len={}>", self.0.chars().count())
    }
}

impl fmt::Debug for SttView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SttView")
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("model_path", &self.model_path.as_deref().map(HiddenPath))
            .field("quant", &self.quant)
            .field("catalog", &self.catalog)
            .finish()
    }
}

impl fmt::Debug for ExportPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExportPlan")
            .field("token", &self.token)
            .field("folder", &HiddenPath(&self.folder))
            .field("files", &self.files)
            .finish()
    }
}

impl fmt::Debug for Pending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let import = crate::shell::lock(&self.import);
        let export = crate::shell::lock(&self.export);
        let folder = export
            .as_ref()
            .map(|(_, folder, _)| folder.to_string_lossy().into_owned());
        f.debug_struct("Pending")
            .field("import_token", &import.as_ref().map(|(token, _)| token))
            .field(
                "undo_token",
                &crate::shell::lock(&self.undo)
                    .as_ref()
                    .map(|(token, _)| *token),
            )
            .field("export_token", &export.as_ref().map(|(token, _, _)| token))
            .field("export_folder", &folder.as_deref().map(HiddenPath))
            .field("export_parts", &export.as_ref().map(|(_, _, parts)| parts))
            .finish()
    }
}

fn lines(diagnostics: &[Diagnostic]) -> Vec<String> {
    diagnostics.iter().map(ToString::to_string).collect()
}

pub mod commands;
mod field_error;
pub mod language;
pub mod llm;
pub mod profiles;
pub mod stt;
#[cfg(test)]
mod tests;
