//! 설정 화면 「프로필」(config.md 「설정 화면: 프로필」, D-49)과 첫 실행 안내 7단계(onboarding.md 「프로필」)가 같이
//! 쓰는 것: 프로필 화면 값, 칸 하나 → 바꿀 것([`Change`]).
//!
//! 칸마다 쓰기 경로(`Edit::Screen`)로 `profiles` 몫을 저장한다. STT 모델 고르기만 `config` 몫의 제공자를 함께 만들 수
//! 있고, 그것은 한 바꿀 것(`Change::SetProfileSttModel`)이라 한 트랜잭션이다. 「기본 따름」은 키를 지우고 「자동 감지」는
//! `null` 을 쓴다(config.md 「기본 설정」). 화면에 없는 필드(`context`, `llm.command_chain`, `match.windows_exe`, `match.android_package`)는
//! 건드리지 않는다.
//!
//! 추가 지시문과 창 제목 정규식은 사용자 앞에 보이는 화면이라 값을 싣지만 로그(`Debug`)에는 싣지 않는다(규칙 3).

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use specta::Type;
use talkloft_config::settings::{Change, Entry};
use talkloft_config::{ConfigSet, KeyPath, Platform};
use talkloft_engine::catalog::{CatalogModel, ModelFile};
use talkloft_runtime::settings::LoadedSettings;

use super::llm::LlmMethod;
use super::stt::{SpeechMode, SttDisclosureView};
use super::{FieldError, FieldErrorCode};

const PART: &str = "profiles";

/// 원격 서버 없이 프로필에 원격 방식을 고르면 칸 옆에 보이는 말(화면 단계 오류, D-55).
pub const NO_REMOTE_SERVER: &str = "설정 화면의 음성 인식(STT) 방식에서 원격 서버를 먼저 저장한다";

// --- 화면 값 ------------------------------------------------------------------------------------

/// 프로필의 정리 방식(D-49). D-48 의 넷 중 「LLM 없이」 대신 「기본 설정 따름」과 「정리 안 함」이 있다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ProfileLlmMethod {
    /// `llm.chain` 없음, `llm.enabled` 켬: 설정 화면 「정리 방식」을 따른다.
    Follow,
    ApiThenLocal,
    LocalOnly,
    ApiOnly,
    /// `llm.enabled: false`. 체인은 남긴다.
    Off,
}

impl ProfileLlmMethod {
    /// 저장된 값의 방식. 체인이 넷과 다르면 `None`(「사용자 지정」).
    pub fn of(enabled: bool, chain: Option<&[String]>) -> Option<Self> {
        if !enabled {
            return Some(Self::Off);
        }
        match chain.map(LlmMethod::of_chain) {
            None => Some(Self::Follow),
            Some(Some(LlmMethod::ApiThenLocal)) => Some(Self::ApiThenLocal),
            Some(Some(LlmMethod::LocalOnly)) => Some(Self::LocalOnly),
            Some(Some(LlmMethod::ApiOnly)) => Some(Self::ApiOnly),
            // `[]`(사전 치환까지)과 그 밖의 체인은 이 칸의 방식이 아니다.
            Some(Some(LlmMethod::NoLlm) | None) => None,
        }
    }

    fn chain(self) -> Option<LlmMethod> {
        match self {
            Self::ApiThenLocal => Some(LlmMethod::ApiThenLocal),
            Self::LocalOnly => Some(LlmMethod::LocalOnly),
            Self::ApiOnly => Some(LlmMethod::ApiOnly),
            Self::Follow | Self::Off => None,
        }
    }
}

/// 이 기기의 전용 단축키 덮어쓰기(`hotkeys.profiles.<id>`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct HotkeyOverrideView {
    /// 덮어쓴 키. `None` 이면 이 기기에서 그 프로필 전용 단축키를 끈다(`null`).
    pub keys: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ProfileSttView {
    /// `stt.provider`. 없으면 「기본 모델 따름」.
    pub provider: Option<String>,
    /// 그 제공자가 쓰는 카탈로그 모델 ID(카탈로그 표기). 파일(`model_path`)이거나 카탈로그에 없는 모델이면 `None`.
    pub model: Option<String>,
    /// 제공자가 카탈로그 모델이 아니다(파일, 카탈로그 밖 ID, 없는 제공자). 고르기 전까지 그대로 둔다.
    pub custom: bool,
    /// 이 프로필의 방식이 이 기기만이고, 녹음을 시작할 때 모델을 올린다(첫 조각이 늦어진다): 고른 모델이 `stt.default`
    /// 와 다르거나 기본 방식이 원격이라 앱이 그 모델을 올려 두지 않는다(D-55).
    pub loads_another_model: bool,
    /// 저장된 STT 방식(`stt.mode`, D-55). `None` 이면 「기본 방식 따름」.
    pub mode: Option<SpeechMode>,
    /// 이 프로필이 실제로 쓰는 방식(자기 방식, 없으면 기본 방식). 원격 먼저면 모델 칸은 폴백 모델, 원격만이면 흐리다.
    pub effective_mode: SpeechMode,
    /// 그 모델 파일을 받아 검증까지 했는가. 카탈로그 모델이 아니거나 읽지 않았으면 `None`.
    pub model_ready: Option<bool>,
    /// 저장된 원격 서버(`stt.remote`, D-73). `None` 이면 「기본 따름」(기기 `stt.remote`).
    pub remote: Option<String>,
    /// 이 프로필의 STT 전송 표시(host `SttDisclosure`: 이 프로필의 방식·원격·선택 텍스트 맥락). 원격을 쓰지 않으면 `None`.
    pub disclosure: Option<SttDisclosureView>,
}

/// 받아쓸 언어. `follows` 면 키가 없다(「기본 따름」). 아니면 `value`(`None` 은 자동 감지).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ProfileLanguageView {
    pub follows: bool,
    pub value: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Type)]
pub struct ProfileView {
    pub id: String,
    /// 저장된 `name`. 없으면 녹음 알약에 `id` 를 보인다.
    pub name: Option<String>,
    /// 저장된 이름이 그 `id` 의 기본 YAML 이름 그대로다. 설정 창은 그때 화면 언어의 이름을 보인다(D-70 「기본 프로필 이름」).
    pub name_is_default: bool,
    pub enabled: bool,
    pub is_default: bool,
    /// 전용 단축키(설정 표기). 없으면 `None`.
    pub hotkey: Option<String>,
    /// 전용 단축키의 동작 방식(`hybrid`·`push_to_talk`·`toggle`·`double_tap`).
    pub hotkey_mode: String,
    pub hotkey_override: Option<HotkeyOverrideView>,
    pub macos_bundle: Vec<String>,
    /// 화면에서는 보이기만 한다(D-40).
    pub windows_exe: Vec<String>,
    /// Android 패키지 이름(D-75). `windows_exe` 처럼 보이기만 한다.
    pub android_package: Vec<String>,
    pub window_title: Vec<String>,
    pub stt: ProfileSttView,
    pub language: ProfileLanguageView,
    /// 「처리 방식」(`pipeline.mode`, D-74). `None` 이면 「기본 따름」.
    pub pipeline: Option<crate::relay::PipelineChoice>,
    /// 이 프로필이 통합 처리를 골랐는데 이 기기에 쓰는 릴레이가 없어 단계별로 처리한다.
    pub pipeline_steps_here: bool,
    /// `None` 이면 「사용자 지정」(가져오기로 넣은 체인).
    pub llm_method: Option<ProfileLlmMethod>,
    pub llm_chain: Option<Vec<String>>,
    /// 저장된 스타일. 없으면 `minimal`(앱 기본값).
    pub style: Option<String>,
    pub instructions: Option<String>,
    pub skip_llm_max_words: u32,
    pub skip_llm_max_words_stored: bool,
    /// 입력 방식 `output.mode`: `auto`·`preview`(floating-ui.md 「입력 방식」, D-51).
    pub output_mode: String,
    pub press_enter: bool,
    /// `clipboard`·`paste`.
    pub on_focus_change: String,
    /// `None` 이면 Cmd+V / Ctrl+V.
    pub paste_keys: Option<String>,
    /// `receipt`·`fixed_delay`.
    pub restore: String,
    pub color: Option<String>,
    pub icon: Option<String>,
}

impl fmt::Debug for ProfileView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProfileView")
            .field("id", &self.id)
            .field("enabled", &self.enabled)
            .field("is_default", &self.is_default)
            .field("hotkey", &self.hotkey)
            .field("stt", &self.stt)
            .field("llm_method", &self.llm_method)
            .field(
                "window_title",
                &format_args!("<redacted items={}>", self.window_title.len()),
            )
            .field(
                "instructions",
                &self
                    .instructions
                    .as_ref()
                    .map(|t| format!("<redacted len={}>", t.chars().count())),
            )
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ProfilesView {
    /// 목록 순서 그대로(앱 매칭은 위에서부터 처음 맞는 것).
    pub profiles: Vec<ProfileView>,
    /// 저장된 `default`.
    pub default: Option<String>,
    /// 고를 수 있는 스타일: 내장 셋과 `prompts/styles.yaml` 의 이름.
    pub styles: Vec<String>,
    /// 목록에 없는 프로필의 이 기기 덮어쓰기(`hotkeys.profiles.<id>`). 설정 검증이 경고하고 쓰지 않는다.
    pub orphan_overrides: Vec<String>,
}

/// 저장된 값과 그것을 채워 검증한 설정으로 화면 값을 만든다. 모델 파일 상태는 [`mark_model_ready`] 가 따로 채운다.
pub fn profiles_view(loaded: &LoadedSettings) -> ProfilesView {
    let set = &*loaded.set;
    let config = &set.config;
    let default_provider = config.stt.providers.get(&config.stt.default);
    let profiles = set
        .profiles
        .profiles
        .iter()
        .map(|p| {
            let hotkey = p.hotkey.as_ref();
            let provider = p
                .stt
                .provider
                .as_ref()
                .map(|id| (id, config.stt.providers.get(id)));
            let catalog_model = |definition: &talkloft_config::config_file::SttProviderConfig| {
                if definition.model_path.is_some() {
                    return None;
                }
                crate::model_setup::catalog_target(
                    definition.model.as_deref(),
                    definition.quant.as_deref(),
                )
                .ok()
                .map(|(model, _)| model.id.clone())
            };
            let model = provider.and_then(|(_, d)| d.and_then(catalog_model));
            let effective_mode = p.stt.mode.unwrap_or(config.stt.mode);
            let another_model = match provider {
                None => false,
                Some((id, _)) if *id == config.stt.default => false,
                Some((_, definition)) => {
                    definition.is_some_and(|d| !same_model(d, default_provider))
                }
            };
            // 기본 방식이 원격이면 앱이 이 기기 모델을 올려 두지 않는다 — 이 기기 방식 프로필은 녹음할 때 올린다(D-55).
            let loads_another_model = effective_mode
                == talkloft_config::config_file::SttMode::Local
                && (another_model || config.stt.mode.uses_remote());
            ProfileView {
                id: p.id.clone(),
                name: p.name.clone(),
                name_is_default: crate::default_profile_name::is_default_name(
                    &p.id,
                    p.name.as_deref(),
                ),
                enabled: p.enabled,
                is_default: set.profiles.default.as_deref() == Some(p.id.as_str()),
                hotkey: hotkey.and_then(|h| h.keys.clone()),
                hotkey_mode: mode_text(hotkey.map(|h| h.mode).unwrap_or_default()),
                hotkey_override: config.hotkeys.profiles.get(&p.id).map(|binding| {
                    HotkeyOverrideView {
                        keys: binding.as_ref().and_then(|b| b.keys.clone()),
                    }
                }),
                macos_bundle: p.app_match.macos_bundle.clone(),
                windows_exe: p.app_match.windows_exe.clone(),
                android_package: p.app_match.android_package.clone(),
                window_title: p.app_match.window_title.clone(),
                stt: ProfileSttView {
                    provider: p.stt.provider.clone(),
                    custom: provider.is_some() && model.is_none(),
                    model,
                    loads_another_model,
                    model_ready: None,
                    mode: p.stt.mode.map(SpeechMode::from),
                    effective_mode: effective_mode.into(),
                    remote: p.stt.remote.clone(),
                    disclosure: super::stt::disclosure(set, Some(p)),
                },
                language: ProfileLanguageView {
                    follows: p.stt.language.is_none(),
                    value: p.stt.language.clone().flatten(),
                },
                pipeline: p.pipeline.mode.map(Into::into),
                pipeline_steps_here: crate::relay::steps_without_relay(set, p),
                llm_method: ProfileLlmMethod::of(p.llm.enabled, p.llm.chain.as_deref()),
                llm_chain: p.llm.chain.clone(),
                style: p.llm.style.clone(),
                instructions: p.llm.instructions.clone(),
                skip_llm_max_words: p.skip_llm_max_words,
                skip_llm_max_words_stored: body(loaded, &p.id)
                    .is_some_and(|body| body.contains_key("skip_llm_max_words")),
                output_mode: enum_text(&p.output.mode),
                press_enter: p.output.press_enter,
                on_focus_change: enum_text(&p.output.on_focus_change),
                paste_keys: p.output.paste_keys.clone(),
                restore: enum_text(&p.output.restore),
                color: p.display.color.clone(),
                icon: p.display.icon.clone(),
            }
        })
        .collect();
    let mut styles: Vec<String> = talkloft_config::prompts::BUILTIN_STYLES
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    for name in set.prompts.styles.styles.keys() {
        if !styles.contains(name) {
            styles.push(name.clone());
        }
    }
    ProfilesView {
        profiles,
        default: set.profiles.default.clone(),
        styles,
        orphan_overrides: config
            .hotkeys
            .profiles
            .keys()
            .filter(|id| set.profiles.get(id).is_none())
            .cloned()
            .collect(),
    }
}

/// 프로필의 카탈로그 모델 파일을 받아 두었는지 채운다. `ready` 는 모델 저장소를 읽는다(명령이 넘긴다).
pub fn mark_model_ready(
    view: &mut ProfilesView,
    set: &ConfigSet,
    ready: impl Fn(&CatalogModel, &ModelFile) -> bool,
) {
    for profile in &mut view.profiles {
        profile.stt.model_ready = profile_model(set, &profile.id).map(|(m, f)| ready(m, f));
    }
}

/// 프로필이 쓰는 카탈로그 모델 파일. 「기본 모델 따름」·파일·카탈로그 밖이면 `None`.
pub fn profile_model(
    set: &ConfigSet,
    id: &str,
) -> Option<(&'static CatalogModel, &'static ModelFile)> {
    let provider = set.profiles.get(id)?.stt.provider.as_ref()?;
    let definition = set.config.stt.providers.get(provider)?;
    if definition.model_path.is_some() {
        return None;
    }
    crate::model_setup::catalog_target(definition.model.as_deref(), definition.quant.as_deref())
        .ok()
}

fn same_model(
    a: &talkloft_config::config_file::SttProviderConfig,
    b: Option<&talkloft_config::config_file::SttProviderConfig>,
) -> bool {
    let Some(b) = b else {
        return false;
    };
    let eq = |x: &Option<String>, y: &Option<String>| match (x, y) {
        (Some(x), Some(y)) => x.eq_ignore_ascii_case(y),
        (None, None) => true,
        _ => false,
    };
    eq(&a.model, &b.model) && eq(&a.quant, &b.quant) && a.model_path == b.model_path
}

fn mode_text(mode: talkloft_config::HotkeyMode) -> String {
    enum_text(&mode)
}

fn enum_text(value: &impl Serialize) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

// --- 이름에서 `id` 만들기 ------------------------------------------------------------------------

/// 이름에서 만든 `id` 의 최대 길이(번호를 붙이기 전). 원본에 값이 없어 작성자 판단이다 — 기록·내보낸 파일에서 읽을 만한
/// 길이다.
pub const MAX_MADE_ID_LEN: usize = 32;

/// 이름에서 `id` 를 만든다(config.md 「설정 화면: 프로필」: 한글 이름이면 겹치지 않는 영문 꼴, 겹치면 뒤에 번호).
///
/// - 한글 음절은 국어의 로마자 표기의 자모 값으로 음절마다 옮긴다. 음절 사이 소리 바뀜(「업무」→ eommu)은 따르지 않는다
///   — 이름이 같으면 늘 같은 `id` 가 되고, 읽는 사람이 음절로 되짚을 수 있다(작성자 판단).
/// - ASCII 글자·숫자는 소문자로 남기고, 띄어쓰기와 구분 기호(`-` `_` `.` `/` `·`)는 `_` 하나로, 그 밖(이모지·낱자모·다른
///   문자)은 뺀다. 남는 것이 없으면 `profile`.
/// - `taken` 이 참이면 `_2`, `_3`… 를 붙인다. 부르는 쪽이 대소문자를 가리지 않고 본다(`made_profile_id`).
pub fn profile_id_from_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in name.chars() {
        let piece = if c.is_ascii_alphanumeric() {
            Some(c.to_ascii_lowercase().to_string())
        } else if let Some(roman) = romanize_syllable(c) {
            Some(roman)
        } else {
            if c.is_whitespace() || matches!(c, '-' | '_' | '.' | '/' | '·') {
                gap = true;
            }
            None
        };
        if let Some(piece) = piece {
            if gap && !out.is_empty() {
                out.push('_');
            }
            gap = false;
            out.push_str(&piece);
        }
    }
    if out.len() > MAX_MADE_ID_LEN {
        out.truncate(MAX_MADE_ID_LEN);
        while out.ends_with('_') {
            out.pop();
        }
    }
    if out.is_empty() {
        out.push_str("profile");
    }
    if !taken(&out) {
        return out;
    }
    (2..)
        .map(|n| format!("{out}_{n}"))
        .find(|id| !taken(id))
        .expect("번호는 끝이 없다")
}

/// 이 설정에서 이름이 만들 `id`([`profile_id_taken`] 이 참인 것을 피한다).
pub fn made_profile_id(loaded: &LoadedSettings, name: &str) -> String {
    profile_id_from_name(name, |id| profile_id_taken(loaded, id))
}

/// 새 프로필이 쓸 수 없는 `id`: 목록의 `id` 와, 목록에 없는 프로필의 이 기기 덮어쓰기(`hotkeys.profiles.<id>`)가 남은
/// `id`(대소문자 무시). 그 `id` 로 만들면 새 프로필이 남은 단축키 덮어쓰기를 모르게 물려받는다. 이름에서 만든 `id` 와
/// 「자세히」에서 고친 `id` 가 같은 판정을 쓴다. 지운 프로필의 기록은 보지 않는다(기록 DB 를 읽지 않는다).
pub fn profile_id_taken(loaded: &LoadedSettings, id: &str) -> bool {
    let overrides = loaded
        .settings
        .config
        .get("hotkeys")
        .and_then(|h| h.get("profiles"))
        .and_then(Value::as_object);
    loaded
        .settings
        .profiles
        .items
        .iter()
        .any(|e| e.key.eq_ignore_ascii_case(id))
        || overrides.is_some_and(|o| o.keys().any(|k| k.eq_ignore_ascii_case(id)))
}

/// 한글 음절 하나(가~힣)의 로마자. 음절이 아니면 `None`.
fn romanize_syllable(c: char) -> Option<String> {
    const INITIAL: [&str; 19] = [
        "g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t",
        "p", "h",
    ];
    const MEDIAL: [&str; 21] = [
        "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo",
        "we", "wi", "yu", "eu", "ui", "i",
    ];
    const FINAL: [&str; 28] = [
        "", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "l", "l", "l", "p", "l", "m", "p",
        "p", "t", "t", "ng", "t", "t", "k", "t", "p", "t",
    ];
    let index = (c as u32).checked_sub(0xAC00).filter(|&i| i < 11172)? as usize;
    Some(format!(
        "{}{}{}",
        INITIAL[index / 588],
        MEDIAL[index % 588 / 28],
        FINAL[index % 28]
    ))
}

fn body<'a>(loaded: &'a LoadedSettings, id: &str) -> Option<&'a Map<String, Value>> {
    loaded
        .settings
        .profiles
        .items
        .iter()
        .find(|e| e.key == id)
        .map(|e| &e.body)
}

/// 설치된 앱 하나(대상 앱 고르기, 7단계의 맞는 앱 이름). 화면에만 보이고 로그에는 남기지 않는다.
#[derive(Clone, PartialEq, Eq, Serialize, Type)]
pub struct InstalledAppView {
    pub name: String,
    pub bundle_id: String,
}

impl fmt::Debug for InstalledAppView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("InstalledAppView { .. }")
    }
}

impl From<talkloft_platform::InstalledApp> for InstalledAppView {
    fn from(app: talkloft_platform::InstalledApp) -> Self {
        Self {
            name: app.name,
            bundle_id: app.bundle_id,
        }
    }
}

// --- 칸 하나 바꾸기 ---------------------------------------------------------------------------

/// 언어 칸(config.md 「설정 화면: 프로필」).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ProfileLanguage {
    /// 키를 지운다(`stt.language` 를 따른다).
    Follow,
    Ko,
    En,
    /// `null`.
    Auto,
}

/// 프로필 화면의 칸 하나에서 바꾼 것. `Debug` 는 칸 이름과 프로필 `id` 만 낸다(지시문·정규식 값은 싣지 않는다).
#[derive(Clone, PartialEq, Eq, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProfileEdit {
    /// 새로 만들기(작은 창의 이름 하나). `id` 가 없으면 이름에서 만든다([`profile_id_from_name`]), 있으면 작은 창의
    /// 「자세히」에서 고친 값이다. `copy_from` 이 있으면 그 프로필을 `id`·`name`·`hotkey` 빼고 복제한다.
    Create {
        name: String,
        id: Option<String>,
        copy_from: Option<String>,
    },
    Delete {
        id: String,
    },
    Move {
        id: String,
        up: bool,
    },
    /// 끌어 놓은 자리(0부터, 끝을 넘으면 끝). 놓을 때 한 번만 쓴다(끄는 중간 자리는 쓰지 않는다).
    MoveTo {
        id: String,
        to: u32,
    },
    /// 비우면 `name` 을 지운다(녹음 알약에 `id` 를 보인다).
    SetName {
        id: String,
        name: String,
    },
    SetEnabled {
        id: String,
        enabled: bool,
    },
    MakeDefault {
        id: String,
    },
    ClearDefault,
    /// 누른 키를 기록한 전용 단축키.
    SetHotkey {
        id: String,
        keys: String,
    },
    SetHotkeyMode {
        id: String,
        mode: String,
    },
    /// 「없음」: `hotkey` 를 지운다.
    NoHotkey {
        id: String,
    },
    /// 「이 기기 덮어쓰기 지우기」: 기기 설정의 `hotkeys.profiles.<id>` 를 지운다.
    ClearHotkeyOverride {
        id: String,
    },
    AddApp {
        id: String,
        bundle_id: String,
    },
    RemoveApp {
        id: String,
        bundle_id: String,
    },
    AddWindowTitle {
        id: String,
        pattern: String,
    },
    /// 같은 정규식을 뺀다(화면이 낡아도 엉뚱한 줄을 지우지 않도록 자리가 아니라 값으로).
    RemoveWindowTitle {
        id: String,
        pattern: String,
    },
    /// 카탈로그 모델 ID. `None` 이면 「기본 모델 따름」(`stt.provider` 를 지운다).
    SetSttModel {
        id: String,
        model: Option<String>,
    },
    SetLanguage {
        id: String,
        language: ProfileLanguage,
    },
    /// STT 방식(D-55). `None` 이면 「기본 방식 따름」(`stt.mode` 를 지운다). 「이 기기만」도 값으로 쓴다 — 기본 방식이
    /// 원격이어도 이 프로필은 이 기기로 받아쓰게 하는 덮어쓰기다.
    SetSttMode {
        id: String,
        mode: Option<SpeechMode>,
    },
    /// 원격 서버(D-73). `None` 이면 「기본 따름」(`stt.remote` 를 지운다). 원격 종류 제공자 ID 만 받는다 — 만들지 않는다.
    SetSttRemote {
        id: String,
        remote: Option<String>,
    },
    SetLlmMethod {
        id: String,
        method: ProfileLlmMethod,
    },
    /// 「처리 방식」(D-74). `None` 이면 「기본 따름」(`pipeline.mode` 를 지운다). 통합 처리는 쓰는 릴레이가 있어야 한다.
    SetPipelineMode {
        id: String,
        mode: Option<crate::relay::PipelineChoice>,
    },
    /// `None` 이면 지운다(`minimal`).
    SetStyle {
        id: String,
        style: Option<String>,
    },
    /// 비우면 키를 지운다.
    SetInstructions {
        id: String,
        text: String,
    },
    /// `None` 이면 지운다(앱 기본값 4).
    SetSkipLlmMaxWords {
        id: String,
        words: Option<u32>,
    },
    /// `auto`·`preview`.
    SetOutputMode {
        id: String,
        value: String,
    },
    SetPressEnter {
        id: String,
        on: bool,
    },
    /// `clipboard`·`paste`.
    SetOnFocusChange {
        id: String,
        value: String,
    },
    /// `None` 이면 「기본(Cmd+V)」: 키를 지운다.
    SetPasteKeys {
        id: String,
        keys: Option<String>,
    },
    /// `receipt`·`fixed_delay`.
    SetRestore {
        id: String,
        value: String,
    },
    /// `None` 이면 지운다.
    SetColor {
        id: String,
        color: Option<String>,
    },
    SetIcon {
        id: String,
        icon: Option<String>,
    },
}

impl ProfileEdit {
    fn label(&self) -> (&'static str, Option<&str>) {
        match self {
            Self::Create { id, .. } => ("create", id.as_deref()),
            Self::Delete { id } => ("delete", Some(id)),
            Self::Move { id, .. } => ("move", Some(id)),
            Self::MoveTo { id, .. } => ("move_to", Some(id)),
            Self::SetName { id, .. } => ("set_name", Some(id)),
            Self::SetEnabled { id, .. } => ("set_enabled", Some(id)),
            Self::MakeDefault { id } => ("make_default", Some(id)),
            Self::ClearDefault => ("clear_default", None),
            Self::SetHotkey { id, .. } => ("set_hotkey", Some(id)),
            Self::SetHotkeyMode { id, .. } => ("set_hotkey_mode", Some(id)),
            Self::NoHotkey { id } => ("no_hotkey", Some(id)),
            Self::ClearHotkeyOverride { id } => ("clear_hotkey_override", Some(id)),
            Self::AddApp { id, .. } => ("add_app", Some(id)),
            Self::RemoveApp { id, .. } => ("remove_app", Some(id)),
            Self::AddWindowTitle { id, .. } => ("add_window_title", Some(id)),
            Self::RemoveWindowTitle { id, .. } => ("remove_window_title", Some(id)),
            Self::SetSttModel { id, .. } => ("set_stt_model", Some(id)),
            Self::SetLanguage { id, .. } => ("set_language", Some(id)),
            Self::SetSttMode { id, .. } => ("set_stt_mode", Some(id)),
            Self::SetPipelineMode { id, .. } => ("set_pipeline_mode", Some(id)),
            Self::SetSttRemote { id, .. } => ("set_stt_remote", Some(id)),
            Self::SetLlmMethod { id, .. } => ("set_llm_method", Some(id)),
            Self::SetStyle { id, .. } => ("set_style", Some(id)),
            Self::SetInstructions { id, .. } => ("set_instructions", Some(id)),
            Self::SetSkipLlmMaxWords { id, .. } => ("set_skip_llm_max_words", Some(id)),
            Self::SetOutputMode { id, .. } => ("set_output_mode", Some(id)),
            Self::SetPressEnter { id, .. } => ("set_press_enter", Some(id)),
            Self::SetOnFocusChange { id, .. } => ("set_on_focus_change", Some(id)),
            Self::SetPasteKeys { id, .. } => ("set_paste_keys", Some(id)),
            Self::SetRestore { id, .. } => ("set_restore", Some(id)),
            Self::SetColor { id, .. } => ("set_color", Some(id)),
            Self::SetIcon { id, .. } => ("set_icon", Some(id)),
        }
    }
}

impl fmt::Debug for ProfileEdit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, id) = self.label();
        f.debug_struct("ProfileEdit")
            .field("kind", &kind)
            .field("id", &id)
            .finish_non_exhaustive()
    }
}

/// 칸에서 바꾼 것을 쓰기 경로의 바꿀 것으로. 화면에서 바로 알 수 있는 오류(빈 `id`·겹치는 `id`, 읽지 못하는 단축키
/// 표기, 그 모델에 없는 양자화, 빈 값)는 여기서 거른다. 겹침·정규식·색 형식 같은 검증은 쓰기 경로가 한다.
pub fn profile_change(
    edit: &ProfileEdit,
    loaded: &LoadedSettings,
    platform: Platform,
) -> Result<Change, Vec<FieldError>> {
    let set_key = |id: &str, dotted: &str, value: Value| Change::SetProfileKey {
        id: id.to_owned(),
        path: KeyPath::parse(dotted),
        value,
    };
    let remove = |id: &str, dotted: &str| Change::RemoveProfileKey {
        id: id.to_owned(),
        path: KeyPath::parse(dotted),
    };
    let refuse = |path: &str, code: FieldErrorCode| Err(vec![FieldError::coded(PART, path, code)]);
    let list = |id: &str, dotted: &str| -> Vec<String> {
        let Some(body) = body(loaded, id) else {
            return Vec::new();
        };
        let mut value = Some(body);
        let mut parts = dotted.split('.').peekable();
        let mut found = None;
        while let Some(part) = parts.next() {
            let next = value.and_then(|map| map.get(part));
            if parts.peek().is_none() {
                found = next;
            } else {
                value = next.and_then(Value::as_object);
            }
        }
        found
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    // 목록은 통째로 쓰지 않고 값 하나를 더하고 뺀다. 쓰기 경로가 잠금 안에서 다시 읽은 목록에 얹으므로 그 사이 CLI 가
    // 바꾼 항목을 덮지 않는다. 비게 된 목록과 `match` 는 빼기가 지운다.
    let add_item = |id: &str, dotted: &str, value: &str| Change::AddProfileListItem {
        id: id.to_owned(),
        path: KeyPath::parse(dotted),
        value: value.to_owned(),
    };
    let remove_item = |id: &str, dotted: &str, value: &str| Change::RemoveProfileListItem {
        id: id.to_owned(),
        path: KeyPath::parse(dotted),
        value: value.to_owned(),
    };

    Ok(match edit {
        ProfileEdit::Create {
            name,
            id,
            copy_from,
        } => {
            let name = name.trim();
            let id = match id.as_deref().map(str::trim) {
                Some(id) => id.to_owned(),
                None if name.is_empty() => return refuse("name", FieldErrorCode::NameEmpty),
                None => made_profile_id(loaded, name),
            };
            if id.is_empty() {
                return refuse("id", FieldErrorCode::IdEmpty);
            }
            if profile_id_taken(loaded, &id) {
                return refuse("id", FieldErrorCode::IdTaken { id });
            }
            let mut body = match copy_from {
                Some(source) => match self::body(loaded, source) {
                    Some(body) => body.clone(),
                    None => return refuse("id", FieldErrorCode::CopySourceMissing),
                },
                None => Map::new(),
            };
            // 복제는 `id`·`name`·`hotkey` 를 빼고 복사한다(단축키는 겹친다, D-49). 이름은 작은 창에서 받은 것이다.
            body.remove("hotkey");
            match name {
                "" => body.remove("name"),
                name => body.insert("name".into(), json!(name)),
            };
            Change::AddProfile(Entry { key: id, body })
        }
        ProfileEdit::Delete { id } => Change::RemoveProfile(id.clone()),
        ProfileEdit::Move { id, up } => Change::MoveProfile {
            id: id.clone(),
            up: *up,
        },
        ProfileEdit::MoveTo { id, to } => {
            let items = &loaded.settings.profiles.items;
            let Some(from) = items.iter().position(|e| e.key == *id) else {
                return refuse("id", FieldErrorCode::ProfileMissing { id: id.clone() });
            };
            let to = (*to as usize).min(items.len().saturating_sub(1));
            // 한 칸씩 옮기는 것을 한 바꿀 것(한 쓰기)에 담는다. 상대 이동이라 화면이 본 뒤 그 사이 목록이 바뀌면 자리가 어긋날
            // 수 있다.
            let up = to < from;
            Change::Batch(
                (0..from.abs_diff(to))
                    .map(|_| Change::MoveProfile { id: id.clone(), up })
                    .collect(),
            )
        }
        ProfileEdit::SetName { id, name } => match name.trim() {
            "" => remove(id, "name"),
            name => set_key(id, "name", json!(name)),
        },
        // 켜기는 키를 지운다(앱 기본값이 켜짐). 앱 기본값과 같은 값을 굳히지 않는다 — 첫 실행 안내 7단계와 같은
        // 바꿀 것이다(onboarding.md 「프로필」).
        ProfileEdit::SetEnabled { id, enabled: true } => remove(id, "enabled"),
        ProfileEdit::SetEnabled { id, enabled: false } => set_key(id, "enabled", json!(false)),
        ProfileEdit::MakeDefault { id } => Change::SetDefaultProfile(Some(id.clone())),
        ProfileEdit::ClearDefault => Change::SetDefaultProfile(None),
        ProfileEdit::SetHotkey { id, keys } => {
            let keys = keys.trim();
            let hotkey = match talkloft_platform::hotkey::parse_keys(keys, platform) {
                Ok(hotkey) => hotkey,
                Err(error) => return refuse("hotkey.keys", FieldErrorCode::of_keys(&error)),
            };
            // 프로필 단축키는 꺼진 프로필의 것도 늘 등록되는 단축키로 본다(D-36). 쓰기 경로도 같은 판정으로 거부한다.
            if let Some(reason) = talkloft_platform::hotkey::record_key_refusal(&hotkey) {
                return Err(vec![super::hotkey_refusal(PART, "hotkey.keys", reason)]);
            }
            let owner =
                super::HotkeyOwner::Global(talkloft_config::HotkeyAction::Profile(id.clone()));
            let taken = super::hotkey_taken(&loaded.set, &owner, |set| {
                if let Some(profile) = set.profiles.profiles.iter_mut().find(|p| p.id == *id) {
                    let mode = Default::default();
                    profile.hotkey = Some(talkloft_config::HotkeyBinding::new(keys, mode));
                }
            });
            if let Some(taken) = taken {
                return refuse("hotkey.keys", taken);
            }
            Change::SetProfileHotkey {
                id: id.clone(),
                keys: Some(json!(keys)),
                mode: None,
            }
        }
        ProfileEdit::SetHotkeyMode { id, mode } => {
            if serde_json::from_value::<talkloft_config::HotkeyMode>(json!(mode)).is_err() {
                return refuse(
                    "hotkey.mode",
                    FieldErrorCode::UnknownHotkeyMode {
                        value: mode.clone(),
                    },
                );
            }
            Change::SetProfileHotkey {
                id: id.clone(),
                keys: None,
                mode: Some(json!(mode)),
            }
        }
        ProfileEdit::NoHotkey { id } => remove(id, "hotkey"),
        ProfileEdit::ClearHotkeyOverride { id } => Change::RemoveKey {
            path: KeyPath::root()
                .key("hotkeys")
                .key("profiles")
                .key(id.as_str()),
        },
        ProfileEdit::AddApp { id, bundle_id } => {
            let bundle_id = bundle_id.trim();
            if bundle_id.is_empty() {
                return refuse("match.macos_bundle", FieldErrorCode::BundleEmpty);
            }
            // 번들 ID 는 대소문자를 가리지 않고 비교한다(config.md 「profiles.yaml」).
            if list(id, "match.macos_bundle")
                .iter()
                .any(|a| a.eq_ignore_ascii_case(bundle_id))
            {
                return refuse("match.macos_bundle", FieldErrorCode::AppExists);
            }
            add_item(id, "match.macos_bundle", bundle_id)
        }
        ProfileEdit::RemoveApp { id, bundle_id } => {
            remove_item(id, "match.macos_bundle", bundle_id)
        }
        ProfileEdit::AddWindowTitle { id, pattern } => {
            if pattern.trim().is_empty() {
                return refuse("match.window_title", FieldErrorCode::TitlePatternEmpty);
            }
            // 정규식은 대소문자가 뜻을 바꾸므로 같은 문자열만 같은 것으로 본다(앱과 달리).
            if list(id, "match.window_title").iter().any(|p| p == pattern) {
                return refuse("match.window_title", FieldErrorCode::TitlePatternExists);
            }
            add_item(id, "match.window_title", pattern)
        }
        ProfileEdit::RemoveWindowTitle { id, pattern } => {
            remove_item(id, "match.window_title", pattern)
        }
        ProfileEdit::SetSttModel { id, model } => match model {
            None => remove(id, "stt.provider"),
            Some(model) => {
                // 검사한 양자화를 바꿀 것에 실어, 쓰기 경로가 만드는 제공자도 같은 양자화를 쓴다.
                let quant = loaded.settings.profile_model_quant();
                match crate::model_setup::catalog_target(Some(model), quant.as_deref()) {
                    Ok((catalog, _)) => Change::SetProfileSttModel {
                        id: id.clone(),
                        model: catalog.id.clone(),
                        quant,
                    },
                    // 양자화는 앱이 바꾸지 않는다(D-49). 바꾸려면 내보내 고친 뒤 가져온다.
                    Err(problem) => {
                        return Err(vec![super::model_refusal(PART, "stt.provider", &problem)]);
                    }
                }
            }
        },
        ProfileEdit::SetSttMode { id, mode } => match mode {
            None => remove(id, "stt.mode"),
            Some(mode)
                if mode.uses_remote()
                    && super::stt::remote_target(&loaded.set).is_none()
                    && loaded
                        .set
                        .profiles
                        .get(id)
                        .is_none_or(|p| p.stt.remote.is_none()) =>
            {
                return refuse("stt.mode", FieldErrorCode::ProfileNoRemoteServer);
            }
            Some(mode) => set_key(
                id,
                "stt.mode",
                json!(talkloft_config::config_file::SttMode::from(*mode).as_str()),
            ),
        },
        ProfileEdit::SetPipelineMode { id, mode } => {
            crate::relay::profile_pipeline_change(id, *mode, &loaded.set)?
        }
        ProfileEdit::SetSttRemote { id, remote } => match remote {
            None => remove(id, "stt.remote"),
            Some(remote)
                if !loaded
                    .set
                    .config
                    .stt
                    .providers
                    .get(remote)
                    .is_some_and(|p| p.kind.is_remote()) =>
            {
                return refuse(
                    "stt.remote",
                    FieldErrorCode::NotRemoteProvider { id: remote.clone() },
                );
            }
            Some(remote) => set_key(id, "stt.remote", json!(remote)),
        },
        ProfileEdit::SetLanguage { id, language } => match language {
            ProfileLanguage::Follow => remove(id, "stt.language"),
            ProfileLanguage::Ko => set_key(id, "stt.language", json!("ko")),
            ProfileLanguage::En => set_key(id, "stt.language", json!("en")),
            ProfileLanguage::Auto => set_key(id, "stt.language", Value::Null),
        },
        ProfileEdit::SetLlmMethod { id, method } => match method {
            ProfileLlmMethod::Off => set_key(id, "llm.enabled", json!(false)),
            ProfileLlmMethod::Follow => {
                Change::Batch(vec![remove(id, "llm.chain"), remove(id, "llm.enabled")])
            }
            other => {
                let chain = other.chain().expect("체인 방식").chain();
                Change::Batch(vec![
                    set_key(id, "llm.chain", json!(chain)),
                    remove(id, "llm.enabled"),
                ])
            }
        },
        ProfileEdit::SetStyle { id, style } => match style {
            None => remove(id, "llm.style"),
            Some(style) => set_key(id, "llm.style", json!(style)),
        },
        ProfileEdit::SetInstructions { id, text } => {
            if text.trim().is_empty() {
                remove(id, "llm.instructions")
            } else {
                set_key(id, "llm.instructions", json!(text))
            }
        }
        ProfileEdit::SetSkipLlmMaxWords { id, words } => match words {
            None => remove(id, "skip_llm_max_words"),
            Some(words) => set_key(id, "skip_llm_max_words", json!(words)),
        },
        ProfileEdit::SetOutputMode { id, value } => {
            if serde_json::from_value::<talkloft_config::profiles::OutputMode>(json!(value))
                .is_err()
            {
                return refuse(
                    "output.mode",
                    FieldErrorCode::UnknownValue {
                        value: value.clone(),
                    },
                );
            }
            set_key(id, "output.mode", json!(value))
        }
        ProfileEdit::SetPressEnter { id, on } => set_key(id, "output.press_enter", json!(on)),
        ProfileEdit::SetOnFocusChange { id, value } => {
            if serde_json::from_value::<talkloft_config::profiles::FocusChange>(json!(value))
                .is_err()
            {
                return refuse(
                    "output.on_focus_change",
                    FieldErrorCode::UnknownValue {
                        value: value.clone(),
                    },
                );
            }
            set_key(id, "output.on_focus_change", json!(value))
        }
        ProfileEdit::SetPasteKeys { id, keys } => match keys.as_deref().map(str::trim) {
            None => remove(id, "output.paste_keys"),
            Some("") => return refuse("output.paste_keys", FieldErrorCode::PasteKeysEmpty),
            Some(keys) => set_key(id, "output.paste_keys", json!(keys)),
        },
        ProfileEdit::SetRestore { id, value } => {
            if serde_json::from_value::<talkloft_config::profiles::Restore>(json!(value)).is_err() {
                return refuse(
                    "output.restore",
                    FieldErrorCode::UnknownValue {
                        value: value.clone(),
                    },
                );
            }
            set_key(id, "output.restore", json!(value))
        }
        ProfileEdit::SetColor { id, color } => match color.as_deref().map(str::trim) {
            None | Some("") => remove(id, "display.color"),
            Some(color) => set_key(id, "display.color", json!(color)),
        },
        ProfileEdit::SetIcon { id, icon } => match icon.as_deref().map(str::trim) {
            None | Some("") => remove(id, "display.icon"),
            Some(icon) => set_key(id, "display.icon", json!(icon)),
        },
    })
}

#[cfg(test)]
mod tests;
