//! 받아쓰기 처리가 호스트마다 같이 쓰는 작은 규칙. 지금은 ffi(`DictationSession`, 띄어쓰기 판정)가 쓴다. 데스크톱 받아쓰기 흐름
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

/// 입력 칸의 커서 앞에 결과를 넣을 때 공백 하나를 앞에 붙일지(D-75 「입력」 띄어쓰기). 커서 앞 글자가 글자·숫자이고
/// 결과가 공백·문장부호로 시작하지 않으면 붙인다. 앞 글자를 읽지 못했거나(`None`, 일부 앱) 비었으면 붙이지 않는다.
/// 플랫폼을 모르는 규칙이라 Android·iOS 셸이 같이 쓴다. 붙인 공백은 입력에만 쓰고 기록의 최종 글에 넣지 않는다.
///
/// 「글자·숫자」는 유니코드 영숫자(한글 포함)다. 「문장부호」는 ASCII 문장부호와 일반 문장부호(U+2000–U+206F)·
/// CJK 기호와 문장부호(U+3000–U+303F)·전각 문장부호다. 그 밖의 기호(이모지 등)로 시작하면 붙인다.
pub fn needs_leading_space(before_cursor: Option<&str>, text: &str) -> bool {
    let before = before_cursor.and_then(|b| b.chars().last());
    let first = text.chars().next();
    match (before, first) {
        (Some(before), Some(first)) => {
            before.is_alphanumeric() && !first.is_whitespace() && !is_punctuation(first)
        }
        _ => false,
    }
}

fn is_punctuation(c: char) -> bool {
    c.is_ascii_punctuation()
        || matches!(c,
            '\u{2000}'..='\u{206F}'
            | '\u{3000}'..='\u{303F}'
            | '\u{FF01}'..='\u{FF0F}'
            | '\u{FF1A}'..='\u{FF20}'
            | '\u{FF3B}'..='\u{FF40}'
            | '\u{FF5B}'..='\u{FF65}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_space_goes_between_a_word_and_a_word() {
        let cases = [
            (Some("hello"), "world", true),
            (Some("안녕"), "하세요", true),
            (Some("v2"), "릴리스", true),
            (Some("끝"), "😀", true),
            // 커서 앞이 공백·문장부호·줄바꿈이면 붙이지 않는다.
            (Some("hello "), "world", false),
            (Some("끝."), "다음", false),
            (Some("줄\n"), "다음", false),
            (Some("("), "x", false),
            // 결과가 공백·문장부호로 시작하면 붙이지 않는다.
            (Some("hello"), " world", false),
            (Some("hello"), ", world", false),
            (Some("안녕"), "。다음", false),
            (Some("안녕"), "「인용」", false),
            (Some("안녕"), "！", false),
            (Some("word"), "—dash", false),
            // 읽지 못했거나 비었으면 붙이지 않는다.
            (None, "world", false),
            (Some(""), "world", false),
            (Some("hello"), "", false),
        ];
        for (before, text, expected) in cases {
            assert_eq!(
                needs_leading_space(before, text),
                expected,
                "{before:?} {text:?}"
            );
        }
    }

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
