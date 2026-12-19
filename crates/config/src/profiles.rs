//! `profiles.yaml` 타입. 형식은 docs/guides/design/config.md 「profiles.yaml」, 동작은
//! docs/guides/design/hotkeys-profiles.md 「프로필」.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};

use crate::apps::AppSet;
use crate::config_file::SttMode;
use crate::hotkey::HotkeyBinding;
use crate::pipeline::ProfilePipeline;
use crate::redact::{RedactedList, RedactedOption};
use crate::version::CURRENT_VERSION;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct ProfilesFile {
    pub version: u32,
    /// 전용 단축키도 아니고 앱 매칭도 안 될 때 쓰는 프로필 ID.
    pub default: Option<String>,
    /// 앱 매칭은 이 순서로 처음 맞는 것을 쓴다.
    pub profiles: Vec<Profile>,
}

impl Default for ProfilesFile {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            default: None,
            profiles: Vec::new(),
        }
    }
}

impl ProfilesFile {
    pub fn get(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct Profile {
    /// 기록(D-10)과 2단계 동기화의 키. 바꾸면 다른 프로필로 취급한다.
    pub id: String,
    /// 녹음 알약에 보일 이름. 없으면 `id`.
    #[serde(default)]
    pub name: Option<String>,
    /// 끄면 자동 선택과 전용 단축키 모두 비활성.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// 앱과 상관없이 이 프로필로 녹음하는 전용 단축키.
    #[serde(default)]
    pub hotkey: Option<HotkeyBinding>,
    #[serde(default, rename = "match")]
    pub app_match: AppMatch,
    /// 받아쓰기 언어(D-76). 생략한 칸은 사전 몫의 `language` 를 쓴다.
    #[serde(default, skip_serializing_if = "ProfileLanguage::is_empty")]
    pub language: ProfileLanguage,
    #[serde(default)]
    pub stt: ProfileStt,
    #[serde(default)]
    pub llm: ProfileLlm,
    /// 이 단어 수 이하면 LLM을 건너뛴다.
    #[serde(default = "default_skip_llm_max_words")]
    pub skip_llm_max_words: u32,
    #[serde(default)]
    pub display: Display,
    #[serde(default)]
    pub context: ProfileContext,
    #[serde(default)]
    pub output: Output,
    /// 처리 방식(D-74). 생략하면 기기 `pipeline.mode`.
    #[serde(default, skip_serializing_if = "ProfilePipeline::is_empty")]
    pub pipeline: ProfilePipeline,
}

impl Profile {
    pub fn display_name(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.id)
    }
}

/// 선택 텍스트 명령 방식(D-20)의 체인 이름: 프로필 `llm.command_chain`, 없으면 프로필 `llm.chain`, 없으면 `default`
/// (`llm.chain`). 앱·runtime·플레이그라운드 다시 돌리기가 같은 폴백을 쓴다.
pub fn command_chain<'a>(profile: Option<&'a Profile>, default: &'a [String]) -> &'a [String] {
    let llm = profile.map(|p| &p.llm);
    llm.and_then(|l| l.command_chain.as_deref())
        .or_else(|| llm.and_then(|l| l.chain.as_deref()))
        .unwrap_or(default)
}

#[cfg(test)]
mod command_chain_tests {
    use super::*;

    fn profile(chain: Option<&[&str]>, command: Option<&[&str]>) -> Profile {
        let names = |n: &[&str]| n.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let mut p: Profile = serde_json::from_value(serde_json::json!({ "id": "p" })).unwrap();
        p.llm.chain = chain.map(names);
        p.llm.command_chain = command.map(names);
        p
    }

    #[test]
    fn command_chain_falls_back_to_the_chain_then_llm_chain() {
        let default = vec!["global".to_owned()];
        let both = profile(Some(&["clean"]), Some(&["cmd"]));
        assert_eq!(command_chain(Some(&both), &default), ["cmd"]);
        let chain_only = profile(Some(&["clean"]), None);
        assert_eq!(command_chain(Some(&chain_only), &default), ["clean"]);
        let neither = profile(None, None);
        assert_eq!(command_chain(Some(&neither), &default), ["global"]);
        assert_eq!(command_chain(None, &default), ["global"]);
    }
}

fn yes() -> bool {
    true
}

fn default_skip_llm_max_words() -> u32 {
    4
}

/// 자동 선택 조건. 앱 조건 중 하나가 맞고, `window_title`이 있으면 그것도 맞아야 한다.
///
/// `Debug`는 `window_title`을 가린다. 정규식에 창 제목이 들어 있고 창 제목은 어떤 로그에도
/// 남기지 않는다(구현 안내 규칙 3).
#[derive(Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct AppMatch {
    pub macos_bundle: Vec<String>,
    pub windows_exe: Vec<String>,
    /// Android 패키지 이름(`EditorInfo.packageName`, D-75). 대소문자를 가린다. 비면 쓰지 않는다 — 이 키를 모르는
    /// 옛 판이 같은 프로필을 받아도 글자가 바뀌지 않게.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub android_package: Vec<String>,
    /// 창 제목 정규식(Rust `regex` 문법).
    pub window_title: Vec<String>,
}

impl fmt::Debug for AppMatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            macos_bundle,
            windows_exe,
            android_package,
            window_title,
        } = self;
        f.debug_struct("AppMatch")
            .field("macos_bundle", macos_bundle)
            .field("windows_exe", windows_exe)
            .field("android_package", android_package)
            .field("window_title", &RedactedList(window_title))
            .finish()
    }
}

impl AppMatch {
    pub fn is_empty(&self) -> bool {
        self.macos_bundle.is_empty()
            && self.windows_exe.is_empty()
            && self.android_package.is_empty()
            && self.window_title.is_empty()
    }
}

/// 프로필의 `language`. `primary`·`mixed` 만 덮어쓴다 — 팩 사전 끄기(`pack_dictionary`·`hide`)는 사전 몫의 것 하나다
/// (D-76 「설정: 고르기와 켜고 끄기」).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct ProfileLanguage {
    /// 주 언어 팩 `id`. 없으면 사전 몫의 `language.primary`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary: Option<String>,
    /// 혼용 언어. 없으면 사전 몫의 `language.mixed`(그 값도 이 프로필의 주 언어 팩에 맞아야 한다).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mixed: Option<Vec<String>>,
}

impl ProfileLanguage {
    pub fn is_empty(&self) -> bool {
        self.primary.is_none() && self.mixed.is_none()
    }
}

/// 생략한 항목은 config.yaml의 `stt` 값을 쓴다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct ProfileStt {
    /// 이 기기 모델(`transcribe_cpp`) 제공자. 없으면 `stt.default`.
    pub provider: Option<String>,
    /// STT 방식(D-55). 없으면 `stt.mode`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<SttMode>,
    /// 이 프로필의 원격 종류 STT 제공자 ID(D-73). 없으면 `stt.remote`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    /// 생략하면 전역 `stt.language`(그것도 생략이면 주 언어 팩의 `stt.language`, D-76), `null`이면 자동 감지.
    /// (코드에서는 생략이 `None`, `null`이 `Some(None)`이다.)
    /// 생략을 생략으로 써야 다시 읽어도 같다(`null`로 쓰면 자동 감지가 된다).
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub language: Option<Option<String>>,
}

/// 생략한 항목은 config.yaml의 `llm` 값을 쓴다. `Debug`는 `instructions`를 가린다.
#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct ProfileLlm {
    pub enabled: bool,
    /// 없으면 `llm.chain`.
    pub chain: Option<Vec<String>>,
    /// 선택 텍스트 명령 방식 전용 체인(D-20). `null`이면 `chain`.
    pub command_chain: Option<Vec<String>>,
    /// `minimal`·`casual`·`polished` 또는 prompts/styles.yaml에 정의한 스타일.
    pub style: Option<String>,
    /// 프로필 지시문(프롬프트 사용자 층). 내용은 로그에 남기지 않는다.
    pub instructions: Option<String>,
}

impl fmt::Debug for ProfileLlm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            enabled,
            chain,
            command_chain,
            style,
            instructions,
        } = self;
        f.debug_struct("ProfileLlm")
            .field("enabled", enabled)
            .field("chain", chain)
            .field("command_chain", command_chain)
            .field("style", style)
            .field("instructions", &RedactedOption(instructions.as_deref()))
            .finish()
    }
}

impl Default for ProfileLlm {
    fn default() -> Self {
        Self {
            enabled: true,
            chain: None,
            command_chain: None,
            style: None,
            instructions: None,
        }
    }
}

/// 플로팅 UI 표시(D-19).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct Display {
    /// `#rrggbb` 또는 `#rgb`.
    pub color: Option<String>,
    /// 이모지 또는 기호 한 글자.
    pub icon: Option<String>,
}

/// 선택 텍스트 맥락(D-20).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct ProfileContext {
    pub selected_text: bool,
    /// 접근성 API로 못 읽을 때 복사 키로 읽는다.
    pub selection_fallback_copy: bool,
    pub max_chars: u32,
    /// 이 프로필에서 전역 목록에 더해 제외할 앱.
    pub exclude_apps: AppSet,
}

impl Default for ProfileContext {
    fn default() -> Self {
        Self {
            selected_text: true,
            selection_fallback_copy: true,
            max_chars: 4000,
            exclude_apps: AppSet::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OutputMode {
    #[default]
    Auto,
    // 별칭은 지우지 않는다. 옛 판 앱이 이 값을 쓰고 동기화로 보낸다.
    #[serde(alias = "preview_on_change")]
    Preview,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FocusChange {
    #[default]
    Clipboard,
    Paste,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Restore {
    #[default]
    Receipt,
    FixedDelay,
}

/// 입력 방식. 동작은 docs/guides/design/text-insertion.md, floating-ui.md.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct Output {
    pub mode: OutputMode,
    pub press_enter: bool,
    pub on_focus_change: FocusChange,
    /// `null`이면 Cmd+V / Ctrl+V.
    pub paste_keys: Option<String>,
    pub restore: Restore,
}

/// 키가 있으면(값이 `null`이어도) `Some`으로 감싼다. 생략과 `null`을 구분하는 자리에 쓴다.
pub(crate) fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}
