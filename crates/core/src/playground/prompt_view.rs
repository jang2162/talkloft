//! 지금 적용되는 정리 프롬프트와 층별 출처 (`talkloft prompt show`, playground.md 「프롬프트 구조: 사용자별 층」).

use serde_json::{Value, json};
use talkloft_config::packs::{LanguageLayer, merge_dictionary};
use talkloft_config::{ConfigSet, Platform, Profile};
use talkloft_store::PromptVersionSource;

use super::{PlaygroundError, no_profile};
use crate::cleaner::{BASE_PROMPT_VERSION, Cleaner};
use crate::profile::ProfileMatcher;
use crate::sensitive::Sensitive;

/// 어느 프로필의 프롬프트인가.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileSource {
    /// `--profile` 로 골랐다.
    Argument,
    /// `profiles.yaml` 의 `default`. 맞는 앱이 없을 때 앱이 쓰는 프로필이다.
    Default,
    /// 프로필 없음. `default` 가 없거나 꺼진 프로필일 때 앱이 쓰는 기본값이다.
    None,
}

impl ProfileSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Argument => "argument",
            Self::Default => "default",
            Self::None => "none",
        }
    }
}

/// 조립된 system 프롬프트와 층. `Debug` 는 버전·스타일만 보인다(본문은 내용 보호 대상).
pub struct PromptView {
    pub profile_id: Option<String>,
    pub profile_source: ProfileSource,
    pub version_id: String,
    pub style: String,
    pub base_style: String,
    pub system: Sensitive<String>,
    /// 조립 순서대로 층마다 `{layer, origin, …}`. 사용자 층이 그대로 들어 있어 내용 보호 대상이다.
    pub layers: Sensitive<Vec<Value>>,
}

impl std::fmt::Debug for PromptView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PromptView")
            .field("profile_id", &self.profile_id)
            .field("profile_source", &self.profile_source)
            .field("version_id", &self.version_id)
            .field("style", &self.style)
            .field("system", &self.system)
            .field("layers", &self.layers.expose().len())
            .finish()
    }
}

impl PromptView {
    /// `--json` 출력. 사용자가 자기 프롬프트를 보려고 부르는 출력이라 본문을 싣는다(`traces show` 와 같다).
    pub fn to_json(&self, with_layers: bool) -> Value {
        let mut v = json!({
            "profile": { "id": self.profile_id, "source": self.profile_source.as_str() },
            "version_id": self.version_id,
            "base_version": BASE_PROMPT_VERSION,
            "style": { "name": self.style, "base": self.base_style },
            "system": self.system.expose(),
        });
        if with_layers {
            v["layers"] = Value::Array(self.layers.expose().clone());
        }
        v
    }
}

/// 지금 설정으로 조립한 프롬프트. `profile` 이 없으면 앱이 맞는 앱이 없을 때 쓰는 프로필(`default` 가 켜진 프로필을
/// 가리키면 그것, 없거나 꺼졌으면 프로필 없음)이다. 켜지 않은 프로필도 그 프롬프트를 보인다 — 프로필을 켜기 전에 확인하는 데 쓴다.
pub fn prompt_view(
    settings: &ConfigSet,
    profile: Option<&str>,
) -> Result<PromptView, PlaygroundError> {
    prompt_view_with_language(settings, profile, None)
}

/// [`prompt_view`] 와 같되 언어 층을 `language` 로 바꿔 조립한다(`talkloft prompt show --pack`, D-76). 팩 파일을 가져오지
/// 않고 이 조립에만 주 언어 팩으로 쓴다. 사전은 사용자 사전 위에 그 언어 층의 팩 사전을 얹은 것이다.
pub fn prompt_view_with_language(
    settings: &ConfigSet,
    profile: Option<&str>,
    language: Option<&LanguageLayer>,
) -> Result<PromptView, PlaygroundError> {
    let (profile, source): (Profile, ProfileSource) = match profile {
        Some(id) => (
            settings
                .profiles
                .get(id)
                .cloned()
                .ok_or_else(|| PlaygroundError::UnknownProfile(id.to_owned()))?,
            ProfileSource::Argument,
        ),
        // 앱이 녹음을 시작할 때와 같은 판정이다: 전용 단축키도 맞는 앱도 없을 때 `default` 가 켜진 프로필이면 그것,
        // 없거나 꺼졌으면 프로필 없음. 판정을 복제하면 꺼진 기본 프로필처럼 앱이 쓰지 않는 프롬프트를 보이게 된다.
        // 인자가 모두 `None` 이면 앱 조건을 보지 않으므로 플랫폼은 결과를 바꾸지 않는다.
        None => match ProfileMatcher::new(&settings.profiles, Platform::current())
            .choose(None, None, None)
            .and_then(|choice| settings.profiles.profiles.get(choice.index))
        {
            Some(p) => (p.clone(), ProfileSource::Default),
            None => (no_profile(), ProfileSource::None),
        },
    };
    let cleaner = match language {
        None => Cleaner::for_set(&profile, settings, PromptVersionSource::AppUpdate),
        Some(layer) => Cleaner::with_language(
            &profile,
            &settings.prompts,
            &merge_dictionary(&settings.dictionary, layer),
            layer,
            PromptVersionSource::AppUpdate,
        ),
    };
    let prompt = cleaner.prompt();
    let layers: Value = serde_json::from_str(prompt.layers_json().expose()).unwrap_or(Value::Null);
    Ok(PromptView {
        profile_id: (!profile.id.is_empty()).then(|| profile.id.clone()),
        profile_source: source,
        version_id: prompt.version_id().as_str().to_owned(),
        style: prompt.style().name().to_owned(),
        base_style: prompt.style().base().as_str().to_owned(),
        system: prompt.system().clone(),
        layers: Sensitive::new(layer_list(&layers, &profile.id)),
    })
}

/// 조립이 남긴 층 원본(`layers_json`)을 조립 순서의 목록으로. `origin` 은 앱 내장(`builtin`)이거나 설정 DB 의 몫
/// 이름(`settings export --only` 와 같은 이름)이다. 빈 사용자 층도 `null` 로 보인다 — 어디에 쓰면 되는지 알 수 있게.
fn layer_list(layers: &Value, profile_id: &str) -> Vec<Value> {
    let style = &layers["style"];
    let examples = layers["examples"].as_array().cloned().unwrap_or_default();
    let (builtin_examples, user_examples): (Vec<Value>, Vec<Value>) = examples
        .into_iter()
        .partition(|ex| ex["origin"] == "builtin");
    vec![
        json!({ "layer": "base_template", "origin": "builtin", "version": layers["base_version"] }),
        // 언어 층(D-76): 주 언어 팩 + 혼용 칸. 읽기 전용이라 출처는 팩이다(앱 내장·가져온 팩·파일).
        json!({
            "layer": "language", "origin": "language_pack",
            "pack": layers["language"]["pack"],
            "rules": layers["language"]["rules"],
            "style_rules": layers["language"]["style_rules"],
        }),
        json!({
            "layer": "base_style", "origin": "builtin",
            "name": style["base"], "rules": style["builtin_rules"],
        }),
        json!({
            "layer": "user_style", "origin": "prompt_styles",
            "name": style["name"], "rules": style["user_rules"],
        }),
        json!({ "layer": "user_rules", "origin": "prompt_rules", "text": layers["rules"] }),
        json!({ "layer": "vocabulary", "origin": "dictionary", "terms": layers["vocabulary"] }),
        json!({
            "layer": "profile_instructions", "origin": "profiles",
            "profile": (!profile_id.is_empty()).then_some(profile_id),
            "text": layers["profile"]["instructions"],
        }),
        json!({ "layer": "builtin_examples", "origin": "builtin", "examples": builtin_examples }),
        json!({ "layer": "user_examples", "origin": "prompt_examples", "examples": user_examples }),
    ]
}
