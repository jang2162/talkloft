//! 기본 프로필 이름 그대로인가(D-70 「기본 프로필 이름」).
//!
//! 기본 프로필 셋(`ai_coding`·`messenger`·`document`)의 이름은 설정 DB 를 만들 때 기본 YAML 에서 저장된 값이다. 설정 DB 에는
//! 「사용자가 이름을 고쳤는가」를 가리는 열이 없으므로, 저장된 `name` 이 그 `id` 의 기본 YAML `name` 과 글자 그대로 같으면
//! 고치지 않은 이름으로 본다. 설정 창은 그때만 화면 언어의 이름(사전 항목)을 보인다. 저장된 값은 바꾸지 않는다(D-27).

use std::sync::LazyLock;

use talkloft_config::defaults::default_text;
use talkloft_config::{FileKind, Platform, parse_profiles};

/// 기본 YAML 의 `(id, name)`. 프로필 기본 YAML 은 OS 마다 같다.
static DEFAULT_NAMES: LazyLock<Vec<(String, String)>> = LazyLock::new(|| {
    let Some(text) = default_text(FileKind::Profiles, Platform::MacOs) else {
        return Vec::new();
    };
    // 기본 YAML 은 `talkloft-config` 의 시험(`tests/defaults.rs`)이 깨끗이 읽히는지 본다. 읽지 못하면 번역하지 않는다.
    let Ok(loaded) = parse_profiles("profiles.yaml".as_ref(), &text) else {
        return Vec::new();
    };
    loaded
        .value
        .profiles
        .into_iter()
        .filter_map(|p| p.name.map(|name| (p.id, name)))
        .collect()
});

/// 저장된 이름이 그 `id` 의 기본 YAML 이름과 같은가. 이름이 없거나 기본 프로필이 아닌 `id` 면 `false` 다.
pub fn is_default_name(id: &str, name: Option<&str>) -> bool {
    let Some(name) = name else { return false };
    DEFAULT_NAMES
        .iter()
        .any(|(default_id, default_name)| default_id == id && default_name == name)
}

#[cfg(test)]
mod tests {
    use super::is_default_name;

    #[test]
    fn stored_default_names_count_as_unchanged() {
        assert!(is_default_name("ai_coding", Some("AI 코딩 도구")));
        assert!(is_default_name("messenger", Some("메신저")));
        assert!(is_default_name("document", Some("문서")));
    }

    #[test]
    fn edited_names_other_ids_and_missing_names_do_not() {
        assert!(!is_default_name("messenger", Some("Messenger")));
        assert!(!is_default_name("messenger", Some("메신저 ")));
        assert!(!is_default_name("ai_coding", Some("AI 코딩 도구 사본")));
        // 다른 `id` 가 기본 이름을 가져도 그 `id` 의 기본 이름이 아니다.
        assert!(!is_default_name("document", Some("메신저")));
        assert!(!is_default_name("my_docs", Some("문서")));
        assert!(!is_default_name("document", None));
    }
}
