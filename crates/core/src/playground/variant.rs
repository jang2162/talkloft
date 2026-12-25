//! 실험 변형: 지금 설정에 얹어 다시 돌릴 바꿈 (playground.md 「CLI」 `replay`·`compare`).
//!
//! 변형은 사용자 층(공통 지침·프로필 지시문·스타일 선택)과 체인·모델만 바꾼다. 조립은 앱과 같은 [`Cleaner`]
//! 가 하므로 사용자 층은 기본 규칙 뒤에만 붙는다(규칙 9) — 변형에는 기본 템플릿을 바꿀 자리가 없다.
//!
//! [`Cleaner`]: crate::Cleaner

use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize};
use talkloft_config::{ConfigSet, Profile};

/// 변형 하나. `compare --variant <파일>` 의 YAML 모양이고, `replay` 의 플래그도 이것 하나로 모인다.
/// 빈 변형은 지금 설정 그대로다.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    /// 결과에 보일 이름. 없으면 부르는 쪽이 정한다(`compare` 는 파일 이름).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// 정리 체인(`llm.providers` 의 ID 순서). 문자열 하나도 받는다.
    #[serde(
        default,
        deserialize_with = "one_or_many",
        skip_serializing_if = "Option::is_none"
    )]
    pub llm: Option<Vec<String>>,
    /// 모델 이름. `llm` 이 한 칸일 때만 — 그 제공자의 `model` 을 바꾼다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// 프로필의 스타일(내장 스타일이나 `prompts/styles.yaml` 의 이름).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// 사용자 공통 지침(`prompts/rules.md` 몫) 전체를 이것으로 바꾼다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<String>,
    /// 사용자 공통 지침 끝에 줄(`- …`)을 더한다. `rules` 와 같이 주면 바꾼 뒤에 더한다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules_add: Vec<String>,
    /// 프로필 지시문(`llm.instructions`)을 이것으로 바꾼다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
}

fn one_or_many<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<String>>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    Ok(Option::<OneOrMany>::deserialize(d)?.map(|v| match v {
        OneOrMany::One(s) => vec![s],
        OneOrMany::Many(v) => v,
    }))
}

impl Variant {
    /// YAML 을 읽은 값 트리에서. 빈 파일(`null`)은 빈 변형이다. 모르는 키는 오류다 — 오타가 조용히 「지금
    /// 설정」으로 돌면 실험이 비교하지 않은 것을 비교한 것처럼 보인다.
    pub fn from_value(value: serde_json::Value) -> Result<Self, String> {
        if value.is_null() {
            return Ok(Self::default());
        }
        serde_json::from_value(value).map_err(|e| e.to_string())
    }

    /// 지금 설정에 이 변형을 얹은 설정. 프로필 몫(스타일·지시문·체인)은 [`Variant::profile`] 이 트레이스마다 얹는다.
    /// 이름·스타일·모델 조건이 맞지 않으면 그 사유.
    pub(crate) fn apply(&self, base: &ConfigSet) -> Result<Arc<ConfigSet>, String> {
        let mut set = base.clone();
        if let Some(chain) = &self.llm {
            if chain.is_empty() {
                return Err("`llm`이 비었습니다".to_owned());
            }
            for name in chain {
                if !set.config.llm.providers.contains_key(name) {
                    return Err(format!("`llm`의 `{name}`이 `llm.providers`에 없습니다"));
                }
            }
        }
        if let Some(model) = &self.model {
            let provider = match self.llm.as_deref() {
                Some([one]) => one,
                _ => {
                    return Err(
                        "`model`은 `llm`을 한 칸으로 줄 때만 사용합니다(어느 제공자의 모델인지 정해야 합니다)"
                            .to_owned(),
                    );
                }
            };
            if model.trim().is_empty() {
                return Err("`model`이 비었습니다".to_owned());
            }
            if let Some(config) = set.config.llm.providers.get_mut(provider) {
                config.model = model.clone();
            }
        }
        if let Some(style) = &self.style
            && !set.prompts.has_style(style)
        {
            return Err(format!(
                "스타일 `{style}`이 없습니다(내장 minimal·casual·polished 또는 prompts/styles.yaml의 이름)"
            ));
        }
        if let Some(rules) = &self.rules {
            set.prompts.rules = Some(rules.clone());
        }
        if !self.rules_add.is_empty() {
            let mut rules = set
                .prompts
                .rules
                .as_deref()
                .map(str::trim_end)
                .unwrap_or_default()
                .to_owned();
            for line in self
                .rules_add
                .iter()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
            {
                if !rules.is_empty() {
                    rules.push('\n');
                }
                rules.push_str("- ");
                rules.push_str(line);
            }
            set.prompts.rules = Some(rules);
        }
        Ok(Arc::new(set))
    }

    /// 프로필에 이 변형의 프로필 몫(스타일·지시문·체인)을 얹는다. 체인은 정리 체인과 명령 체인 둘 다다.
    pub(crate) fn profile(&self, mut profile: Profile) -> Profile {
        if let Some(style) = &self.style {
            profile.llm.style = Some(style.clone());
        }
        if let Some(instructions) = &self.instructions {
            profile.llm.instructions = Some(instructions.clone());
        }
        // 체인 변형은 명령 방식 트레이스(D-20)의 체인도 바꾼다 — 「이 체인으로 돌려 보기」다.
        if let Some(chain) = &self.llm {
            profile.llm.chain = Some(chain.clone());
            profile.llm.command_chain = Some(chain.clone());
        }
        profile
    }
}
