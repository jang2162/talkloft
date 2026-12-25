//! 설정 DB(`settings.db`, D-27): 시작할 때 열기, 쓰기 경로, 다른 프로세스가 쓴 변경 다시 읽기, 읽지 못했을 때의
//! 선택지, CLI 의 읽기 전용 읽기.
//!
//! 원본은 docs/guides/design/config.md 「불러오기, 검증, 변경 반영」·「YAML 가져오기·내보내기」·「CLI가 설정을
//! 읽는 자리」. 행 읽기·쓰기와 트랜잭션은 talkloft-store, 값의 모양·검증·가져오기는 talkloft-config 가 하고, 여기는
//! 둘을 잇는다(행 ↔ 값은 [`rows`]).

pub mod pack_notice;
pub mod rows;

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Map, Value};
use talkloft_config::config_file::LoggingConfig;
use talkloft_config::config_file::UiConfig;
use talkloft_config::settings::{
    Change, EditError, ImportFile, ImportMode, ImportOptions, Imported, Part, PartValue, Preview,
    Settings, import, initial_settings, preview,
};
use talkloft_config::{ConfigSet, Diagnostic, Diagnostics, Platform};
use talkloft_core::playground::USER_LAYER_PARTS;
use talkloft_store::{
    DeviceId, SettingsChange, SettingsChangeId, SettingsChangeSource, SettingsOpenError,
    SettingsStore, UnixMillis,
};

use rows::{settings_from_rows, write_rows};

/// 「읽지 못함」의 종류(config.md 「시작할 때 설정 DB를 읽지 못하면」). 사유의 종류만 보이고 오류 내용은 진단 정보에
/// 싣지 않는다(logging.md 「충돌 기록과 진단 정보 내보내기」).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnreadableKind {
    /// 파일을 열 수 없거나 SQLite DB가 아니다. 열린 뒤 행을 읽다 난 SQLite 오류도 여기다.
    Corrupt,
    /// 더 새 판 앱이 만든 DB다.
    TooNew,
    /// 판을 올리다(또는 올리기 전 백업하다) 실패했다.
    UpgradeFailed,
    /// 행의 값을 읽을 수 없거나 검증에 실패했다. 진단에 몫과 키 경로가 있다.
    Invalid,
    /// CLI 만: 아직 이 판까지 올리지 않은 DB다. CLI 는 판을 올리지 않는다(config.md 「CLI가 설정을 읽는 자리」).
    TooOld,
}

impl UnreadableKind {
    /// 화면·`system.txt` 에 보이는 이름.
    pub fn label(self) -> &'static str {
        match self {
            Self::Corrupt => "손상됨",
            Self::TooNew => "새 버전의 설정",
            Self::UpgradeFailed => "업데이트 실패",
            Self::Invalid => "내용 오류",
            Self::TooOld => "이전 버전",
        }
    }

    /// 기계용 이름(`--json`, 화면 바인딩).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Corrupt => "corrupt",
            Self::TooNew => "too_new",
            Self::UpgradeFailed => "upgrade_failed",
            Self::Invalid => "invalid",
            Self::TooOld => "too_old",
        }
    }
}

/// 설정 DB를 읽지 못했다. 값은 싣지 않는다: 진단 메시지는 config 가 값을 가리고, store 오류는 SQLite 문구뿐이다.
#[derive(Debug)]
pub struct Unreadable {
    pub kind: UnreadableKind,
    /// 내용 오류의 진단(몫과 키 경로). 다른 종류는 비어 있다.
    pub diagnostics: Diagnostics,
    detail: String,
}

impl Unreadable {
    fn new(kind: UnreadableKind, detail: impl fmt::Display) -> Self {
        Self {
            kind,
            diagnostics: Diagnostics::default(),
            detail: detail.to_string(),
        }
    }

    fn invalid(diagnostics: Diagnostics) -> Self {
        Self::from_diagnostics(UnreadableKind::Invalid, diagnostics)
    }

    pub(crate) fn from_diagnostics(kind: UnreadableKind, diagnostics: Diagnostics) -> Self {
        Self {
            kind,
            detail: diagnostics.to_string(),
            diagnostics,
        }
    }

    fn from_open(error: SettingsOpenError) -> Self {
        let kind = match &error {
            SettingsOpenError::Unreadable(_) | SettingsOpenError::Missing => {
                UnreadableKind::Corrupt
            }
            SettingsOpenError::TooNew { .. } => UnreadableKind::TooNew,
            SettingsOpenError::UpgradeFailed(_) => UnreadableKind::UpgradeFailed,
            SettingsOpenError::TooOld { .. } => UnreadableKind::TooOld,
        };
        Self::new(kind, error)
    }
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "설정 DB를 읽지 못했습니다({}): {}",
            self.kind.label(),
            self.detail
        )
    }
}

impl std::error::Error for Unreadable {}

/// 저장된 값과, 그것에 앱 기본값을 채워 검증한 설정.
#[derive(Debug, Clone)]
pub struct LoadedSettings {
    pub settings: Settings,
    /// 받아쓰기 흐름(`Assembly`)이 받는 설정. 화면 언어(`ui`)는 떼어 내 늘 기본값이다 — [`LoadedSettings::ui`].
    pub set: Arc<ConfigSet>,
    /// 화면 언어(`ui.language`, D-70). 셸과 UI 만 읽는다.
    pub ui: UiConfig,
    /// 경고(사전 중복, `stats.prices` 등). 쓰고 알린다.
    pub warnings: Vec<Diagnostic>,
}

impl LoadedSettings {
    /// 저장된 값을 읽어 검증한다. 읽지 못한 행이 있거나 검증에 실패하면 그 진단.
    ///
    /// 화면 언어는 검증까지만 함께 하고 `set` 에서 떼어 낸다(D-70 「화면 언어와 받아쓰기 결과 언어를 가른다」): 받아쓰기
    /// 흐름에 넘기는 설정 구조체는 `ui.language` 를 바꿔도 같다.
    pub fn check(settings: Settings, platform: Platform) -> Result<Self, Diagnostics> {
        let mut loaded = settings.to_config_set(platform)?;
        let ui = std::mem::take(&mut loaded.value.config.ui);
        Ok(Self {
            settings,
            set: Arc::new(loaded.value),
            ui,
            warnings: loaded.warnings,
        })
    }
}

/// 설정을 바꾸는 여섯 길(config.md 「쓰기 경로」). 모두 [`write`] 하나를 지난다.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    /// 설정 화면의 한 칸.
    Screen(Change),
    /// 첫 실행 안내(입력 장치, 저사양 기기의 모델, 단축키).
    Onboarding(Change),
    /// 내용 디버그 켜기·끄기(`logging.content_debug_until`).
    ContentDebug(Change),
    /// YAML 가져오기(`talkloft_config::settings::import` 의 [`Imported::change`]). 언어 팩 파일 가져오기·지우기
    /// (`talkloft packs import·remove`, 설정 화면 「가져온 팩 지우기」, D-76)도 이 길이다 — 기록의 몫은 `language_packs`.
    Import(Change),
    /// 에이전트 제안 적용(D-17 `propose → 확인 → apply`).
    AgentApply(Change),
    /// 변경 기록 하나의 이전 값으로 그 몫들을 되돌린다.
    Undo(SettingsChangeId),
}

impl Edit {
    /// 변경 기록을 남기는 길. 화면·첫 실행 안내·내용 디버그 버튼은 한 칸씩 바꾸고 그 자리에서 다시 고칠 수 있어
    /// 남기지 않는다(config.md 「쓰기 경로」).
    fn recorded(&self) -> Option<SettingsChangeSource> {
        match self {
            Self::Screen(_) | Self::Onboarding(_) | Self::ContentDebug(_) => None,
            Self::Import(_) => Some(SettingsChangeSource::Import),
            Self::AgentApply(_) => Some(SettingsChangeSource::AgentApply),
            Self::Undo(_) => Some(SettingsChangeSource::Undo),
        }
    }
}

/// 쓰기 결과.
#[derive(Debug, Clone)]
pub struct Written {
    /// 쓰기 잠금 안에서 다시 읽은, 바꾸기 전 저장된 값. 커밋과 같은 트랜잭션이라 그사이 다른 쓰기가 끼지 않는다
    /// (프롬프트 버전 비교의 「전」).
    pub before: Settings,
    /// 커밋한 설정. 실행 중 설정을 이것으로 바꾼다.
    pub loaded: LoadedSettings,
    /// 남긴 변경 기록(가져오기·에이전트 적용·플레이그라운드 저장·되돌리기).
    pub change: Option<SettingsChange>,
}

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    /// 저장된 행을 읽지 못했다. 바꿀 것을 얹을 바탕이 없어 쓰지 않았다.
    #[error("저장된 설정을 읽지 못해 아무것도 저장하지 않았습니다:\n{0}")]
    Stored(Diagnostics),
    #[error(transparent)]
    Edit(#[from] EditError),
    /// 바꾼 뒤의 설정 전체가 검증에 실패했다. 아무것도 쓰지 않았다.
    #[error("설정 검증에 실패해 아무것도 저장하지 않았습니다:\n{0}")]
    Invalid(Diagnostics),
    #[error("변경 기록 `{0}`이 없습니다(최근 50개만 남습니다)")]
    UnknownChange(SettingsChangeId),
    #[error("변경 기록 `{0}`의 이전 값을 읽지 못했습니다")]
    BadChange(SettingsChangeId),
    /// 잠금 안에서 다시 읽은 값에 바꿀 것을 만들 수 없었다(에이전트 제안의 바탕이 그사이 바뀌었다 등). 아무것도 쓰지
    /// 않았다.
    #[error("{0}")]
    Rejected(String),
    #[error("설정 DB: {0}")]
    Store(#[from] talkloft_store::Error),
}

/// 쓰기 경로(config.md 「쓰기 경로」). 쓰기 잠금(`BEGIN IMMEDIATE`)을 잡고 지금 행을 다시 읽어 바꿀 것을 얹고, 설정
/// 전체를 가져오기와 같은 함수로 검증한 뒤, 통과하면 행과 변경 기록을 쓰고 커밋한다. 오류면 아무것도 쓰지 않는다.
///
/// 잠금을 잡은 뒤 다시 읽어 얹으므로 앱과 CLI 가 같은 때 써도 한쪽 변경을 덮어 잃지 않는다. 실행 중 설정을 바꾸는
/// 것은 부르는 쪽(앱의 `Runtime::write_settings`)이 커밋한 뒤에 한다.
pub fn write(
    store: &mut SettingsStore,
    device_id: DeviceId,
    platform: Platform,
    edit: Edit,
) -> Result<Written, WriteError> {
    let recorded = edit.recorded();
    // 되돌리기는 이 기기가 전에 가졌던 값으로 돌아간다 — 규칙 전에 들어온 꼴 밖 릴레이 ID 도 되살릴 수 있다.
    let guard_new_relay_ids = !matches!(edit, Edit::Undo(_));
    write_inner(
        store,
        device_id,
        platform,
        recorded,
        guard_new_relay_ids,
        |w, _before| match edit {
            Edit::Screen(change)
            | Edit::Onboarding(change)
            | Edit::ContentDebug(change)
            | Edit::Import(change)
            | Edit::AgentApply(change) => {
                let parts = parts_of(&change);
                Ok((change, parts))
            }
            Edit::Undo(id) => {
                let record = w
                    .get_change(&id)?
                    .ok_or_else(|| WriteError::UnknownChange(id))?;
                undo_change(&record)
            }
        },
    )
}

/// 에이전트 제안 적용(D-17 `propose → 확인 → apply`, config.md 「에이전트 제안」). [`write`] 와 같은 쓰기 경로이고
/// 변경 기록 출처는 `agent_apply` 다. 다른 점 하나: 바꿀 것을 쓰기 잠금을 잡고 다시 읽은 저장된 값으로 `make` 가
/// 만든다 — 제안의 바탕(바꾸는 몫의 값)이 그사이 바뀌었는지 그 자리에서 보고, 바뀌었으면 `make` 가 거부한다
/// ([`WriteError::Rejected`], 아무것도 쓰지 않음). 돌려준 몫들이 변경 기록의 `kinds`·`before` 다.
///
/// 에이전트 제안은 사용자 층만 바꾼다(규칙 9). 변경안 문법이 이미 막지만, 이 함수도 돌려준 몫과 바꿀 것이 건드리는
/// 몫이 모두 사용자 층([`USER_LAYER_PARTS`])인지 보고 아니면 거부한다(겹 방어).
pub fn write_agent_apply(
    store: &mut SettingsStore,
    device_id: DeviceId,
    platform: Platform,
    make: impl FnOnce(&Settings) -> Result<(Change, Vec<Part>), String>,
) -> Result<Written, WriteError> {
    write_inner(
        store,
        device_id,
        platform,
        Some(SettingsChangeSource::AgentApply),
        true,
        |_, before| {
            let (change, parts) = make(before).map_err(WriteError::Rejected)?;
            let outside: Vec<&str> = parts
                .iter()
                .chain(parts_of(&change).iter())
                .filter(|part| !USER_LAYER_PARTS.contains(part))
                .map(|part| part.name())
                .collect();
            if !outside.is_empty() {
                return Err(WriteError::Rejected(format!(
                    "에이전트 제안은 사용자 층만 변경합니다. 사용자 층 밖 항목({})은 저장하지 않습니다",
                    outside.join(", ")
                )));
            }
            Ok((change, parts))
        },
    )
}

/// 플레이그라운드가 쓰는 몫(D-69 「프로필로 저장」): 프로필과 공통 칸(공통 지침·사전). 기기 설정은 쓰지 않는다 — 기기
/// 칸(약한 조각 문턱)은 실험에서만 쓴다.
pub const PLAYGROUND_PARTS: [Part; 3] = [Part::Profiles, Part::Dictionary, Part::PromptRules];

/// 설정 창 플레이그라운드의 「프로필로 저장」(D-69, playground.md 「프로필로 저장」). [`write`] 와 같은 쓰기 경로이고
/// 변경 기록 출처는 `playground` 다(저장 단추 한 번이 기록 한 줄, 되돌리기는 [`Edit::Undo`]). 바꿀 것은 쓰기 잠금을
/// 잡고 다시 읽은 저장된 값으로 `make` 가 만든다 — 덮어쓰기가 묶은 해시와 새 프로필 `id` 의 겹침을 그 자리에서 보고,
/// 어긋나면 `make` 가 거부한다([`WriteError::Rejected`], 아무것도 쓰지 않음). 기록의 몫은 바꿀 것이 건드리는 몫이고,
/// [`PLAYGROUND_PARTS`] 밖이면 거부한다.
pub fn write_playground(
    store: &mut SettingsStore,
    device_id: DeviceId,
    platform: Platform,
    make: impl FnOnce(&Settings) -> Result<Change, String>,
) -> Result<Written, WriteError> {
    write_inner(
        store,
        device_id,
        platform,
        Some(SettingsChangeSource::Playground),
        true,
        |_, before| {
            let change = make(before).map_err(WriteError::Rejected)?;
            let parts = parts_of(&change);
            let outside: Vec<&str> = parts
                .iter()
                .filter(|part| !PLAYGROUND_PARTS.contains(part))
                .map(|part| part.name())
                .collect();
            if !outside.is_empty() {
                return Err(WriteError::Rejected(format!(
                    "플레이그라운드 저장은 프로필·공통 지침·사전만 변경합니다. 그 밖의 항목({})은 저장하지 않습니다",
                    outside.join(", ")
                )));
            }
            Ok((change, parts))
        },
    )
}

fn write_inner(
    store: &mut SettingsStore,
    device_id: DeviceId,
    platform: Platform,
    recorded: Option<SettingsChangeSource>,
    guard_new_relay_ids: bool,
    make: impl FnOnce(
        &mut talkloft_store::SettingsWrite<'_>,
        &Settings,
    ) -> Result<(Change, Vec<Part>), WriteError>,
) -> Result<Written, WriteError> {
    store.write(device_id, |w| {
        let rows = w.read_all()?;
        let (before, problems) = settings_from_rows(&rows);
        if !problems.is_empty() {
            return Err(WriteError::Stored(Diagnostics(problems)));
        }
        let (change, parts) = make(w, &before)?;
        let mut after = before.clone();
        after.apply(&change)?;
        let loaded = LoadedSettings::check(after, platform).map_err(WriteError::Invalid)?;
        if guard_new_relay_ids {
            let problems = new_relay_id_problems(&before, &loaded.settings);
            if !problems.is_empty() {
                return Err(WriteError::Invalid(Diagnostics(problems)));
            }
        }
        let change = match recorded {
            Some(source) => {
                let names: Vec<&str> = parts.iter().map(|part| part.name()).collect();
                Some(w.record_change(source, &names, &before_json(&before, &parts))?)
            }
            None => None,
        };
        write_rows(w, &rows, &loaded.settings)?;
        Ok(Written {
            before,
            loaded,
            change,
        })
    })
}

/// 이 쓰기로 **새로** 생기는 꼴 밖 릴레이 ID(config `relay_id_problem`)를 오류로 낸다(2026-12-03 이월 정리).
///
/// 설정 검증은 꼴 밖 ID 를 경고로만 낸다 — 이 규칙 전에 YAML 가져오기로 저장된 `Home`·`my.relay` 같은 ID 가 있는 설정
/// DB 를 시작할 때 읽지 못하게 만들지 않으려는 것이다(relay-ffi-f 판단 기록). 그래서 막는 것은 바꾸기 전에 없던 ID 뿐이다:
/// 이미 있던 꼴 밖 ID 는 그대로 읽고 쓰고(다른 칸을 바꿔도 걸리지 않는다), 가져오기·`talkloft settings set` 등으로 새로
/// 들이는 것만 거절한다. 연결 화면(host `relay::connect`)은 같은 함수로 이미 거절한다. `pipeline` 은 기기 설정 몫(`config`
/// 문서)이라 동기화로는 오지 않는다.
pub fn new_relay_id_problems(before: &Settings, after: &Settings) -> Vec<Diagnostic> {
    new_out_of_shape_relay_ids(before, after)
        .into_iter()
        .map(|id| Diagnostic {
            severity: talkloft_config::Severity::Error,
            kind: talkloft_config::DiagnosticKind::General,
            file: PathBuf::from(Part::Config.file_name()),
            location: None,
            path: talkloft_config::KeyPath::root()
                .key("pipeline")
                .key("relays")
                .key(id.clone()),
            message: new_relay_id_message(&id),
        })
        .collect()
}

/// [`new_relay_id_problems`] 의 문장 앞부분. 화면이 이 문장으로 시작하는 진단을 코드(`new_relay_id`)로 바꿔 지금 화면
/// 언어로 보인다.
pub const NEW_RELAY_ID_REFUSAL: &str = "가져온 설정이 없습니다. 파일에서 릴레이 ID";

/// 거절 문장: 어느 키인지와 사람이 할 일(ID 를 꼴 안으로 바꿔 다시 가져오기).
pub fn new_relay_id_message(id: &str) -> String {
    format!(
        "{NEW_RELAY_ID_REFUSAL} `pipeline.relays.{id}`를 영문 소문자, 숫자, `-`, `_` 1~32자(예: `home`)로 변경한 뒤 다시 가져오세요"
    )
}

/// 바꾸기 전에 없던 꼴 밖 릴레이 ID(`pipeline.relays` 의 키, 바꾼 뒤 순서).
pub fn new_out_of_shape_relay_ids(before: &Settings, after: &Settings) -> Vec<String> {
    let relays = |settings: &Settings| -> Vec<String> {
        settings
            .config
            .get("pipeline")
            .and_then(|p| p.get("relays"))
            .and_then(Value::as_object)
            .map(|relays| relays.keys().cloned().collect())
            .unwrap_or_default()
    };
    let known = relays(before);
    relays(after)
        .into_iter()
        .filter(|id| !known.contains(id))
        .filter(|id| talkloft_config::pipeline::relay_id_problem(id).is_some())
        .collect()
}

/// 바꿀 것이 건드리는 몫. 변경 기록의 `kinds` 와 `before` 가 이 몫들이다.
pub fn parts_of(change: &Change) -> Vec<Part> {
    match change {
        Change::SetKey { .. }
        | Change::RemoveKey { .. }
        | Change::SetHotkeyBinding { .. }
        | Change::SetSttModel(_) => vec![Part::Config],
        Change::SetProfileKey { .. }
        | Change::RemoveProfileKey { .. }
        | Change::SetProfileHotkey { .. }
        | Change::AddProfileListItem { .. }
        | Change::RemoveProfileListItem { .. }
        | Change::AddProfile(_)
        | Change::RemoveProfile(_)
        | Change::MoveProfile { .. }
        | Change::SetDefaultProfile(_) => vec![Part::Profiles],
        // 프로필이 가리킬 제공자를 기기 설정에 만들 수 있다(D-49). 두 몫을 한 트랜잭션에 쓴다.
        Change::SetProfileSttModel { .. } => vec![Part::Config, Part::Profiles],
        Change::Batch(changes) => {
            let mut parts: Vec<Part> = changes.iter().flat_map(parts_of).collect();
            parts.sort();
            parts.dedup();
            parts
        }
        Change::AddTerm(_)
        | Change::RemoveTerm(_)
        | Change::PutReplacement(_)
        | Change::EditReplacement { .. }
        | Change::RemoveReplacement(_)
        | Change::SetLanguageKey { .. }
        | Change::RemoveLanguageKey { .. }
        | Change::HidePackItem { .. }
        | Change::UnhidePackItem { .. } => vec![Part::Dictionary],
        // 가져온 언어 팩(D-76 작업 C). 변경 기록의 몫 이름 `language_packs` 로 되돌릴 수 있다.
        Change::PutLanguagePack(_) | Change::RemoveLanguagePack(_) => vec![Part::LanguagePacks],
        Change::ReplaceParts(values) => {
            let mut parts: Vec<Part> = values.iter().map(PartValue::part).collect();
            parts.sort();
            parts.dedup();
            parts
        }
        Change::MergeItems {
            profiles,
            dictionary,
        } => [
            profiles.as_ref().map(|_| Part::Profiles),
            dictionary.as_ref().map(|_| Part::Dictionary),
        ]
        .into_iter()
        .flatten()
        .collect(),
    }
}

/// 변경 기록의 `before`: 몫 이름 → 그 몫의 저장된 값(storage.md 「설정 DB」 `settings_change`).
pub(crate) fn before_json(settings: &Settings, parts: &[Part]) -> String {
    let mut map = Map::new();
    for &part in parts {
        let tagged = serde_json::to_value(settings.part(part)).expect("값은 JSON 으로 쓸 수 있다");
        let value = match tagged {
            Value::Object(mut object) => object.remove("value").unwrap_or(Value::Null),
            other => other,
        };
        map.insert(part.name().to_owned(), value);
    }
    Value::Object(map).to_string()
}

/// 변경 기록 하나를 되돌리는 바꿀 것: 그 기록의 이전 값으로 그 몫들을 통째로 바꾼다.
pub fn undo_change(record: &SettingsChange) -> Result<(Change, Vec<Part>), WriteError> {
    let bad = || WriteError::BadChange(record.id);
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(record.before.expose()) else {
        return Err(bad());
    };
    let mut values = Vec::new();
    for (name, value) in map {
        let tagged = serde_json::json!({ "part": name, "value": value });
        values.push(serde_json::from_value::<PartValue>(tagged).map_err(|_| bad())?);
    }
    let mut parts: Vec<Part> = values.iter().map(PartValue::part).collect();
    parts.sort();
    Ok((Change::ReplaceParts(values), parts))
}

/// 되돌리기 미리보기(config.md 「되돌리기」): 지금 값과 되돌린 값의 차이, 그리고 되돌린 값의 검증 결과.
#[derive(Debug, Clone)]
pub struct UndoPreview {
    pub record: SettingsChange,
    pub preview: Preview,
    /// 되돌린 설정 전체의 검증. 오류면 `--yes` 로도 되돌리지 않는다.
    pub check: Result<LoadedSettings, Diagnostics>,
}

pub fn undo_preview(
    current: &Settings,
    record: SettingsChange,
    platform: Platform,
) -> Result<UndoPreview, WriteError> {
    let (change, parts) = undo_change(&record)?;
    let mut after = current.clone();
    after.apply(&change)?;
    Ok(UndoPreview {
        preview: preview(current, &after, &parts),
        check: LoadedSettings::check(after, platform),
        record,
    })
}

/// 앱의 설정 DB 연결. 쓰기 경로와 `data_version` 감시를 **같은 연결**에서 한다 — `data_version` 은 같은 연결의
/// 커밋으로는 바뀌지 않으므로, 앱 자신의 쓰기로 다시 읽는 일이 없다(config.md 「다른 프로세스가 쓴 변경」).
pub struct SettingsDb {
    store: SettingsStore,
    platform: Platform,
    device_id: DeviceId,
    data_version: i64,
    /// 깨져 다시 읽지 못했다고 이미 `warn` 한 커밋(`data_version`). 같은 커밋은 2초마다 다시 읽으므로 그 뒤로는
    /// `debug` 로 남긴다. 다시 읽기에 성공한 뒤 다시 깨지는 것은 새 커밋이라 다시 `warn` 이다.
    warned_corrupt: Option<i64>,
}

impl fmt::Debug for SettingsDb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SettingsDb")
            .field("data_version", &self.data_version)
            .finish_non_exhaustive()
    }
}

/// 시작할 때 연 결과.
#[derive(Debug)]
pub struct Opened {
    pub db: SettingsDb,
    pub loaded: LoadedSettings,
    /// 이번 실행에서 처음 값을 넣었다(설정 DB를 새로 만들었다). 첫 실행 안내의 안내 모드가 쓴다(onboarding.md
    /// 「준비 상태와 다시 실행」).
    pub created: bool,
}

/// 판 올림 뒤 할 일(store `settings_upgrade`)을 끝낸다. 할 일마다 한 쓰기 트랜잭션이라, 사이에 죽으면 다음 실행이 다시 한다.
///
/// `phase1_dictionary`(설정 DB 3판, D-76 「기존 사용자」): 1단계 처음 사전 항목 중 사용자 행에 없는 것(지웠거나 `match` 를
/// 바꾼 것)을 언어 문서의 `hide` 로 적는다. 그래야 한국어 팩의 같은 항목이 되살아나지 않고 정리 결과가 1단계와 같다
/// (storage.md 「설정 DB」). 이미 `language` 행이 있으면(톰스톤 포함) 누가 쓴 값이든 그대로 둔다.
///
/// 행의 시각은 이 DB 의 가장 이른 `created_at`(처음 값을 넣은 때)이다. 다른 기기에서 사람이 고른 언어 값이 동기화로
/// 만나면 그쪽이 늘 나중이라 이긴다 — 지금 시각으로 쓰면 늦게 올린 기기의 이 값이 사람의 값을 덮는다(sync.md 「충돌 규칙」).
/// 변경 기록은 남기지 않는다(되돌리면 1단계와 다른 결과가 된다). 같은 까닭으로 판 올림 전의 변경 기록 `before` 사전에도
/// 그 스냅숏의 `hide` 를 넣는다([`phase1_hide_in_records`]).
fn finish_upgrades(store: &mut SettingsStore, device_id: DeviceId) -> talkloft_store::Result<()> {
    use talkloft_store::{SettingsTable, UPGRADE_PHASE1_DICTIONARY};

    if !store
        .pending_upgrades()?
        .iter()
        .any(|step| step == UPGRADE_PHASE1_DICTIONARY)
    {
        return Ok(());
    }
    // 시각을 정하려면 잠금 안에서 행을 봐야 하지만 `write_at` 은 시각을 먼저 받는다. 바깥에서 한 번 재고 안에서 다시 본다.
    let at = store
        .write(device_id, |w| w.earliest_created_at())?
        .unwrap_or_else(UnixMillis::now);
    store.write_at(device_id, at, |w| -> talkloft_store::Result<()> {
        if !w
            .pending_upgrades()?
            .iter()
            .any(|step| step == UPGRADE_PHASE1_DICTIONARY)
        {
            return Ok(());
        }
        if w.row(SettingsTable::Document, "language")?.is_none() {
            let rows = w.read_all()?;
            let terms: Vec<&str> = rows
                .vocabulary_terms
                .iter()
                .map(|r| r.term.as_str())
                .collect();
            let rules: Vec<&str> = rows
                .replacements
                .iter()
                .map(|r| r.match_text.as_str())
                .collect();
            if let Some(language) = talkloft_config::settings::phase1_language(&terms, &rules) {
                w.put_document("language", &serde_json::Value::Object(language).to_string())?;
            }
        }
        phase1_hide_in_records(w)?;
        w.finish_upgrade(UPGRADE_PHASE1_DICTIONARY)?;
        Ok(())
    })
}

/// 판 올림 전에 남은 변경 기록의 `before` 사전(2판 꼴이라 `language` 가 없다)에도 그 스냅숏의 1단계 `hide` 를 넣는다. 안
/// 넣으면 그 기록을 되돌릴 때 사전 몫이 통째로 바뀌며 `language` 행이 지워져, 사람이 되돌린 것과 상관없이 지운 1단계 항목이
/// 팩에서 되살아난다. 넣으면 되돌린 값도 그때의 1단계 결과와 같다. 이미 `language` 가 있거나 1단계 네 줄이 다 있는
/// 스냅숏은 그대로다. 읽지 못하는 기록은 건드리지 않는다(되돌리기가 그 자리에서 알린다).
fn phase1_hide_in_records(w: &talkloft_store::SettingsWrite<'_>) -> talkloft_store::Result<()> {
    for change in w.recent_changes(talkloft_store::SETTINGS_CHANGE_KEEP)? {
        let Ok(Value::Object(mut before)) = serde_json::from_str::<Value>(change.before.expose())
        else {
            continue;
        };
        let Some(Value::Object(dictionary)) = before.get_mut(Part::Dictionary.name()) else {
            continue;
        };
        if dictionary.contains_key("language") {
            continue;
        }
        let strings = |list: Option<&Value>, key: Option<&str>| -> Vec<String> {
            list.and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|item| match key {
                    Some(key) => item.get(key).and_then(Value::as_str),
                    None => item.as_str(),
                })
                .map(str::to_owned)
                .collect()
        };
        let terms = strings(dictionary.get("vocabulary"), None);
        let rules = strings(dictionary.get("replacements"), Some("key"));
        let terms: Vec<&str> = terms.iter().map(String::as_str).collect();
        let rules: Vec<&str> = rules.iter().map(String::as_str).collect();
        if let Some(language) = talkloft_config::settings::phase1_language(&terms, &rules) {
            dictionary.insert("language".into(), Value::Object(language));
            w.set_change_before(&change.id, &Value::Object(before).to_string())?;
        }
    }
    Ok(())
}

/// 처음 값과 함께 남길 변경 기록(읽지 못함에서 「YAML 가져오기」로 새로 만들 때).
struct InitialRecord {
    parts: Vec<Part>,
    before: String,
}

impl SettingsDb {
    /// 앱이 시작할 때 연다(config.md 「시작할 때」). 없으면 만들고 그 OS 의 처음 값([`initial_settings`])을 넣는다.
    ///
    /// 처음 값은 「행이 톰스톤까지 하나도 없고 변경 기록도 없는 DB」에 넣는다([`SettingsStore::is_empty`]). 만들기
    /// (마이그레이션 커밋)와 처음 값 넣기 사이에 죽어도 다음 실행이 빈 DB를 보고 다시 넣으므로, 처음 값이 반쯤 든 DB나
    /// 값 없이 「이미 만든」 DB가 남지 않는다. 처음 값 넣기는 쓰기 경로와 같은 검증을 지나 한 트랜잭션으로 커밋한다.
    pub fn open(
        path: &Path,
        platform: Platform,
        device_id: DeviceId,
    ) -> Result<Opened, Unreadable> {
        Self::open_with(path, platform, device_id, &initial_settings(platform), None)
    }

    fn open_with(
        path: &Path,
        platform: Platform,
        device_id: DeviceId,
        initial: &Settings,
        record: Option<InitialRecord>,
    ) -> Result<Opened, Unreadable> {
        let mut store = SettingsStore::open(path).map_err(Unreadable::from_open)?;
        let corrupt =
            |error: talkloft_store::Error| Unreadable::new(UnreadableKind::Corrupt, error);
        let created = if store.is_empty().map_err(corrupt)? {
            store
                .write(device_id, |w| -> Result<bool, InitError> {
                    // 잠금을 잡은 뒤 다시 본다: 앱 둘이 같은 때 떠도 처음 값을 두 번 넣지 않는다.
                    if !w.is_empty()? {
                        return Ok(false);
                    }
                    let checked = LoadedSettings::check(initial.clone(), platform)
                        .map_err(InitError::Invalid)?;
                    if let Some(record) = &record {
                        let names: Vec<&str> = record.parts.iter().map(|p| p.name()).collect();
                        w.record_change(SettingsChangeSource::Import, &names, &record.before)?;
                    }
                    write_rows(w, &w.read_all()?, &checked.settings)?;
                    Ok(true)
                })
                .map_err(|error| match error {
                    InitError::Invalid(diagnostics) => Unreadable::invalid(diagnostics),
                    InitError::Store(error) => corrupt(error),
                })?
        } else {
            false
        };
        finish_upgrades(&mut store, device_id).map_err(corrupt)?;
        // `data_version` 을 행보다 먼저 잰다. 사이에 다른 연결이 커밋하면 다음 `poll` 이 한 번 더 읽을 뿐이다. 거꾸로
        // 재면 그 커밋이 기억한 판에는 들고 읽은 값에는 없어, 다음 변경 전까지 다시 읽지 않는다.
        let data_version = store.data_version().map_err(corrupt)?;
        #[cfg(test)]
        tests::between_version_and_read();
        let loaded = read_checked(&store, platform)?;
        Ok(Opened {
            db: Self {
                store,
                platform,
                device_id,
                data_version,
                warned_corrupt: None,
            },
            loaded,
            created,
        })
    }

    /// 쓰기 경로([`write`]).
    pub fn write(&mut self, edit: Edit) -> Result<Written, WriteError> {
        write(&mut self.store, self.device_id, self.platform, edit)
    }

    /// 플레이그라운드 「프로필로 저장」([`write_playground`]).
    pub fn write_playground(
        &mut self,
        make: impl FnOnce(&Settings) -> Result<Change, String>,
    ) -> Result<Written, WriteError> {
        write_playground(&mut self.store, self.device_id, self.platform, make)
    }

    /// 다른 연결이 커밋했으면(`PRAGMA data_version` 이 바뀌었으면) 다시 읽는다. 바뀌지 않았으면 `None`. 앱은 2초마다
    /// 부른다. 다시 읽은 설정이 검증에 실패하면 그 진단이고, 부르는 쪽은 마지막으로 정상이던 설정을 계속 쓴다.
    ///
    /// 내용 오류는 그 커밋을 읽은 것으로 쳐 한 번만 알린다. 행을 읽다 난 SQLite 오류(잠깐 난 I/O·busy)는 읽은 것으로
    /// 치지 않고 `None` 이다 — 다음 틱에 같은 커밋을 다시 읽는다. 그 로그는 커밋마다 처음 한 번만 `warn` 이다.
    pub fn poll(&mut self) -> Option<Result<LoadedSettings, Diagnostics>> {
        self.poll_with(read_checked)
    }

    fn poll_with(
        &mut self,
        read: impl FnOnce(&SettingsStore, Platform) -> Result<LoadedSettings, Unreadable>,
    ) -> Option<Result<LoadedSettings, Diagnostics>> {
        let version = match self.store.data_version() {
            Ok(version) => version,
            Err(error) => {
                tracing::warn!(%error, "settings data_version not read");
                return None;
            }
        };
        if version == self.data_version {
            return None;
        }
        match read(&self.store, self.platform) {
            Err(unreadable) if unreadable.kind == UnreadableKind::Corrupt => {
                if self.warned_corrupt == Some(version) {
                    tracing::debug!(
                        kind = unreadable.kind.as_str(),
                        "settings not reread; retrying on the next poll"
                    );
                } else {
                    tracing::warn!(
                        kind = unreadable.kind.as_str(),
                        "settings not reread; retrying on the next poll"
                    );
                    self.warned_corrupt = Some(version);
                }
                None
            }
            read => {
                self.data_version = version;
                Some(read.map_err(Unreadable::diagnostics_or_detail))
            }
        }
    }

    /// 바뀌었는지와 상관없이 다시 읽는다.
    pub fn read(&self) -> Result<LoadedSettings, Diagnostics> {
        read_checked(&self.store, self.platform)
            .map_err(|unreadable| unreadable.diagnostics_or_detail())
    }

    pub fn store(&self) -> &SettingsStore {
        &self.store
    }
}

impl Unreadable {
    /// 진단 목록으로. 내용 오류가 아니면 사유 한 줄을 진단으로 만든다.
    fn diagnostics_or_detail(self) -> Diagnostics {
        if !self.diagnostics.0.is_empty() {
            return self.diagnostics;
        }
        Diagnostics(vec![Diagnostic {
            severity: talkloft_config::Severity::Error,
            kind: talkloft_config::DiagnosticKind::General,
            file: PathBuf::from(talkloft_store::SETTINGS_DB_FILE),
            location: None,
            path: talkloft_config::KeyPath::root(),
            message: self.to_string(),
        }])
    }
}

#[derive(Debug)]
enum InitError {
    Invalid(Diagnostics),
    Store(talkloft_store::Error),
}

impl From<talkloft_store::Error> for InitError {
    fn from(error: talkloft_store::Error) -> Self {
        Self::Store(error)
    }
}

/// 모든 행을 한 읽기 트랜잭션에서 읽어 값으로 바꾸고 검증한다.
pub fn read_checked(
    store: &SettingsStore,
    platform: Platform,
) -> Result<LoadedSettings, Unreadable> {
    let (settings, problems) = read_stored(store)?;
    if !problems.is_empty() {
        return Err(Unreadable::invalid(Diagnostics(problems)));
    }
    LoadedSettings::check(settings, platform).map_err(Unreadable::invalid)
}

/// 저장된 값만 읽는다(검증하지 않음). 읽지 못한 행은 빼고 그 진단을 함께 돌려준다.
pub fn read_stored(store: &SettingsStore) -> Result<(Settings, Vec<Diagnostic>), Unreadable> {
    let rows = store
        .read_all()
        .map_err(|error| Unreadable::new(UnreadableKind::Corrupt, error))?;
    Ok(settings_from_rows(&rows))
}

/// CLI 가 설정 DB를 연 결과(config.md 「CLI가 설정을 읽는 자리」). CLI 는 설정 DB를 만들지 않고 판을 올리지 않는다.
#[derive(Debug)]
// CLI 한 번에 하나 만드는 값이라 크기가 문제 되지 않는다. `Settings` 에 가져온 팩 칸(D-76 작업 C)이 생겨 넘었다 — 상자에
// 넣으면 부르는 쪽마다 풀어 써야 해서 그대로 둔다.
#[allow(clippy::large_enum_variant)]
pub enum CliSettings {
    /// 설정 DB가 없다(앱을 아직 띄우지 않았다).
    Missing,
    Unreadable(Unreadable),
    Loaded(LoadedSettings),
}

/// 읽기 전용으로 열어 읽고 검증한다.
pub fn read_for_cli(path: &Path, platform: Platform) -> CliSettings {
    let store = match SettingsStore::open_read_only(path) {
        Ok(store) => store,
        Err(SettingsOpenError::Missing) => return CliSettings::Missing,
        Err(error) => return CliSettings::Unreadable(Unreadable::from_open(error)),
    };
    match read_checked(&store, platform) {
        Ok(loaded) => CliSettings::Loaded(loaded),
        Err(unreadable) => CliSettings::Unreadable(unreadable),
    }
}

/// 로그를 걸 때 쓸 `logging`(config.md 「CLI가 설정을 읽는 자리」 첫 줄). 앱과 CLI 모두 로그를 건 뒤에 설정 DB를
/// 열므로 여기서는 읽기 전용으로만 본다. 없거나 읽지 못하면 기본값 — 그 사유는 설정을 쓰는 쪽이 알린다.
pub fn logging_config(data_dir: &Path, platform: Platform) -> LoggingConfig {
    match read_for_cli(&SettingsStore::path_in(data_dir), platform) {
        CliSettings::Loaded(loaded) => loaded.set.config.logging.clone(),
        CliSettings::Missing | CliSettings::Unreadable(_) => LoggingConfig::default(),
    }
}

/// 「기본값으로 초기화」·「YAML 가져오기」의 결과.
#[derive(Debug)]
pub struct Recovered {
    /// 옆으로 옮긴 원래 파일(`settings.db.unreadable-…`). 원래 파일이 없었으면 `None`.
    pub moved_to: Option<PathBuf>,
    pub opened: Opened,
}

#[derive(Debug, thiserror::Error)]
pub enum RecoverError {
    /// 가져올 파일이 검증에 실패했다. 아무것도 옮기지 않았다.
    #[error("가져올 설정이 검증에 실패해 아무것도 변경하지 않았습니다:\n{0}")]
    Import(Diagnostics),
    #[error("읽지 못한 설정 DB 파일의 이름을 바꾸지 못했습니다: {0}")]
    Move(talkloft_store::Error),
    #[error(transparent)]
    Open(Unreadable),
}

/// 읽지 못함의 「기본값으로 초기화」(config.md 「시작할 때 설정 DB를 읽지 못하면」): `settings.db` 를
/// `settings.db.unreadable-YYYYMMDD-HHMMSS` 로 옮기고(지우지 않는다) 새 설정 DB를 처음 값으로 만든다. 그 파일을 연
/// 연결이 없어야 한다.
pub fn reset(
    path: &Path,
    platform: Platform,
    device_id: DeviceId,
) -> Result<Recovered, RecoverError> {
    let moved_to = move_aside(path)?;
    let opened = SettingsDb::open(path, platform, device_id).map_err(RecoverError::Open)?;
    Ok(Recovered { moved_to, opened })
}

/// 읽지 못함의 「YAML 가져오기」: 고른 파일을 먼저 검증한다(고르지 않은 몫은 그 OS 처음 값). 통과하면 [`reset`] 과
/// 같이 옮긴 뒤 새 설정 DB를 만들어 그 값을 넣고 가져오기 변경 기록을 남긴다. 검증에 실패하면 아무것도 옮기지 않는다.
pub fn recover_with_import(
    path: &Path,
    platform: Platform,
    device_id: DeviceId,
    files: &[ImportFile],
) -> Result<(Recovered, Imported), RecoverError> {
    let base = initial_settings(platform);
    let imported = import(
        files,
        &base,
        &ImportOptions::new(ImportMode::Replace, platform),
    )
    .map_err(RecoverError::Import)?;
    let parts = parts_of(&imported.change);
    let record = InitialRecord {
        before: before_json(&base, &parts),
        parts,
    };
    let moved_to = move_aside(path)?;
    let opened = SettingsDb::open_with(path, platform, device_id, &imported.settings, Some(record))
        .map_err(RecoverError::Open)?;
    Ok((Recovered { moved_to, opened }, imported))
}

fn move_aside(path: &Path) -> Result<Option<PathBuf>, RecoverError> {
    if !path.exists() {
        return Ok(None);
    }
    SettingsStore::move_aside(path)
        .map(Some)
        .map_err(RecoverError::Move)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod pack_tests;
