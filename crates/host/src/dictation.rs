//! 받아쓰기 처리가 호스트마다 같이 쓰는 작은 규칙. 지금은 ffi(`DictationSession`)가 쓴다. 데스크톱 받아쓰기 흐름
//! (`apps/desktop/src-tauri/src/dictation/mod.rs` 의 `profile_defaults`·`prompt_source`)에는 같은 규칙의 사본이 남아 있다 —
//! 그 흐름을 고치는 작업이 이것을 쓰도록 바꾼다(D-72 작업 C 리뷰).

use talkloft_config::{Profile, Prompts};
use talkloft_core::PromptVersionSource;

/// 프로필 없이 받아쓸 때의 정리 설정(모든 칸이 기본값).
pub fn profile_defaults() -> Profile {
    serde_json::from_value(serde_json::json!({ "id": "" }))
        .expect("a profile with only an id has defaults for every other field")
}

/// `prompt_version.source`(이 버전이 처음 생긴 이유). 앱은 프롬프트가 왜 바뀌었는지 모르므로, 사용자 층(공통 지침,
/// 스타일 파일, 예시 파일, 프로필 지시문)이 비어 있으면 앱 내장 층만으로 된 것(`app_update`), 아니면 사용자가 고친 것
/// (`user_edit`)으로 본다.
pub fn prompt_source(profile: &Profile, prompts: &Prompts) -> PromptVersionSource {
    let blank = |text: Option<&str>| text.is_none_or(|t| t.trim().is_empty());
    let user_layer = !blank(prompts.rules.as_deref())
        || !prompts.styles.styles.is_empty()
        || !prompts.examples.examples.is_empty()
        || !blank(profile.llm.instructions.as_deref());
    if user_layer {
        PromptVersionSource::UserEdit
    } else {
        PromptVersionSource::AppUpdate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(instructions: Option<&str>) -> Profile {
        let mut p = profile_defaults();
        p.llm.instructions = instructions.map(str::to_owned);
        p
    }

    #[test]
    fn only_the_built_in_layer_is_an_app_update() {
        let prompts = Prompts::default();
        assert_eq!(
            prompt_source(&profile(None), &prompts),
            PromptVersionSource::AppUpdate
        );
        assert_eq!(
            prompt_source(&profile(Some("  \n")), &prompts),
            PromptVersionSource::AppUpdate
        );
        assert_eq!(
            prompt_source(&profile(Some("요약하지 말 것")), &prompts),
            PromptVersionSource::UserEdit
        );
        let rules = Prompts {
            rules: Some("공통 지침".into()),
            ..Prompts::default()
        };
        assert_eq!(
            prompt_source(&profile(None), &rules),
            PromptVersionSource::UserEdit
        );
    }

    #[test]
    fn the_default_profile_has_every_field_at_its_default() {
        let p = profile_defaults();
        assert_eq!(p.id, "");
        assert!(p.llm.enabled);
        assert!(p.llm.chain.is_none());
    }
}
