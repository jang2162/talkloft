//! 설정 DB 판 올림 뒤 할 일의 값(store `settings_upgrade`, storage.md 「설정 DB」).

use serde_json::{Value, json};

use super::Document;

/// 1단계(설정 DB 1·2판)의 처음 사전 용어. 그때 만든 DB 에 사용자 행으로 들어간 값이라 고치지 않는다.
pub const PHASE1_VOCABULARY: [&str; 4] = ["React", "useEffect", "Kubernetes", "talkloft"];

/// 1단계의 처음 사전 치환 `match`. [`PHASE1_VOCABULARY`] 와 같이 고치지 않는다.
pub const PHASE1_REPLACEMENTS: [&str; 4] =
    ["리액트", "유즈 이펙트", "쿠버(네티스|네티즈)", "톡 로프트"];

/// 3판으로 올린 DB 의 언어 문서(`language`): 1단계 처음 사전 항목 중 사용자 행의 자연 키(`vocabulary`·`replacements`)에
/// 없는 것을 `hide` 에 적는다. 끌 것이 없으면 `None`(문서 행을 만들지 않는다).
///
/// 1단계에서 지우거나 `match` 를 바꾼 항목은 그때 정리 결과에 없었다. 한국어 팩의 바탕 칸이 같은 항목을 싣기 때문에, 끄지
/// 않으면 팩에서 되살아나 치환·STT 용어가 바뀐다(language-packs.md 「기존 사용자와 새 사용자」).
pub fn phase1_language(vocabulary: &[&str], replacements: &[&str]) -> Option<Document> {
    let missing = |phase1: &[&str], present: &[&str]| -> Vec<Value> {
        phase1
            .iter()
            .filter(|key| !present.contains(key))
            .map(|key| Value::String((*key).to_owned()))
            .collect()
    };
    let terms = missing(&PHASE1_VOCABULARY, vocabulary);
    let rules = missing(&PHASE1_REPLACEMENTS, replacements);
    if terms.is_empty() && rules.is_empty() {
        return None;
    }
    let mut hide = Document::new();
    if !terms.is_empty() {
        hide.insert("vocabulary".into(), Value::Array(terms));
    }
    if !rules.is_empty() {
        hide.insert("replacements".into(), Value::Array(rules));
    }
    let mut language = Document::new();
    language.insert("hide".into(), json!(hide));
    Some(language)
}
