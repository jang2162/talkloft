//! 설정 DB 행 ↔ talkloft-config 값([`Settings`]). 행의 모양은 storage.md 「설정 DB」 표, 값의 모양은
//! talkloft-config 의 `settings` 모듈이 원본이다. store 는 본문을 JSON 문자열로만 알고 config 는 행을 모르므로, 둘을
//! 아는 runtime 이 잇는다.

use std::path::PathBuf;

use serde_json::Value;
use talkloft_config::settings::{Document, Entry, Part, Settings};
use talkloft_config::{Diagnostic, DiagnosticKind, KeyPath, Severity};
use talkloft_store::{SettingsSnapshot, SettingsWrite, positions_between};

/// 몫의 문서 행 이름(`settings_document.name`). 사전 몫의 문서 행은 받아쓰기 언어 고르기 `language` 다(D-76).
fn document_name(part: Part) -> &'static str {
    match part {
        Part::Dictionary => "language",
        part => part.name(),
    }
}

/// 행을 값으로 읽는다. 읽지 못한 행은 빼고 그 자리를 진단(몫·키 경로, 값은 싣지 않음)으로 돌려준다 — 시작할 때는
/// 하나라도 있으면 「읽지 못함」(내용 오류)이고, `talkloft settings export` 는 나머지를 내보내며 알린다.
pub fn settings_from_rows(rows: &SettingsSnapshot) -> (Settings, Vec<Diagnostic>) {
    let mut settings = Settings::default();
    let mut problems = Vec::new();
    for row in &rows.documents {
        let Some(part) = Part::ALL
            .into_iter()
            .find(|part| document_name(*part) == row.name)
        else {
            problems.push(problem(
                "settings_document",
                KeyPath::root().key(row.name.clone()),
                "이 버전에서 알 수 없는 문서 항목입니다",
            ));
            continue;
        };
        let body = row.body.expose();
        match part {
            Part::PromptRules => match serde_json::from_str::<Value>(body) {
                Ok(Value::String(text)) => settings.prompt_rules = Some(text),
                _ => problems.push(problem(
                    part.name(),
                    KeyPath::root(),
                    "저장된 값이 JSON 문자열이 아닙니다",
                )),
            },
            _ => match document(body) {
                Some(document) => match part {
                    Part::Config => settings.config = document,
                    Part::Profiles => settings.profiles.document = document,
                    Part::PromptStyles => settings.prompt_styles = document,
                    Part::PromptExamples => settings.prompt_examples = document,
                    Part::Dictionary => settings.dictionary.language = document,
                    Part::PromptRules => unreachable!("위에서 갈랐다"),
                    Part::LanguagePacks => unreachable!("Part::ALL 에 없다"),
                },
                None => problems.push(not_a_map(part.name(), KeyPath::root())),
            },
        }
    }
    // 항목 행의 진단은 행 순서의 색인으로 가리킨다(config 검증 진단의 `profiles[2]` 꼴). 프로필 `id`·치환 `match` 는
    // 사용자 값이라 싣지 않는다(config.md 「검증과 오류 위치」).
    for (i, row) in rows.profiles.iter().enumerate() {
        match document(row.body.expose()) {
            Some(body) => settings.profiles.items.push(Entry {
                key: row.id.clone(),
                body,
            }),
            None => problems.push(not_a_map(
                Part::Profiles.name(),
                KeyPath::root().key("profiles").index(i),
            )),
        }
    }
    settings.dictionary.vocabulary = rows
        .vocabulary_terms
        .iter()
        .map(|row| row.term.clone())
        .collect();
    for (i, row) in rows.replacements.iter().enumerate() {
        match document(row.body.expose()) {
            Some(body) => settings.dictionary.replacements.push(Entry {
                key: row.match_text.clone(),
                body,
            }),
            None => problems.push(not_a_map(
                Part::Dictionary.name(),
                KeyPath::root().key("replacements").index(i),
            )),
        }
    }
    // 가져온 언어 팩(D-76 작업 C): 본문을 가져올 때와 같은 로더로 다시 읽는다. 읽지 못하면 그 행 자리(`language_pack/<id>`)의
    // 진단이고 내용은 싣지 않는다 — 팩 로더의 진단은 키 경로와 사유뿐이다.
    for row in &rows.language_packs {
        match talkloft_config::packs::import::parse_stored(&row.id, row.body.expose()) {
            Ok(pack) => settings.language_packs.push(pack),
            Err(diagnostics) => problems.extend(diagnostics.into_iter().filter(|d| d.is_error())),
        }
    }
    (settings, problems)
}

fn document(body: &str) -> Option<Document> {
    match serde_json::from_str::<Value>(body) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

// serde_json 의 오류 문구는 값 조각을 옮길 수 있어 싣지 않는다(config.md 「검증과 오류 위치」 마지막 항목).
fn not_a_map(file: &str, path: KeyPath) -> Diagnostic {
    problem(file, path, "저장된 값이 JSON 맵이 아닙니다")
}

fn problem(file: &str, path: KeyPath, message: &str) -> Diagnostic {
    Diagnostic {
        severity: Severity::Error,
        kind: DiagnosticKind::General,
        file: PathBuf::from(file),
        location: None,
        path,
        message: message.to_owned(),
    }
}

/// `after` 가 되도록 행을 쓴다. `rows` 는 같은 트랜잭션에서 잠금을 잡은 뒤 읽은 지금 행이다.
///
/// 문서 몫은 빈 문서면 행을 지우고(톰스톤, 행이 없으면 빈 문서로 읽는다) 아니면 넣는다. 항목 몫은 `after` 에 없는
/// 항목을 지우고(톰스톤) 나머지를 넣는다. 값이 그대로인 행은 store 가 고치지 않는다.
pub fn write_rows(
    w: &SettingsWrite<'_>,
    rows: &SettingsSnapshot,
    after: &Settings,
) -> talkloft_store::Result<()> {
    let live = |name: &str| rows.documents.iter().any(|row| row.name == name);
    for part in Part::ALL {
        let name = document_name(part);
        let body = match part {
            Part::Config => non_empty(&after.config),
            Part::Profiles => non_empty(&after.profiles.document),
            Part::PromptRules => after
                .prompt_rules
                .as_ref()
                .map(|text| Value::String(text.clone()).to_string()),
            Part::PromptStyles => non_empty(&after.prompt_styles),
            Part::PromptExamples => non_empty(&after.prompt_examples),
            Part::Dictionary => non_empty(&after.dictionary.language),
            Part::LanguagePacks => unreachable!("Part::ALL 에 없다"),
        };
        match body {
            Some(body) => {
                w.put_document(name, &body)?;
            }
            None if live(name) => {
                w.delete_document(name)?;
            }
            None => {}
        }
    }

    let existing: Vec<(&str, &str)> = rows
        .profiles
        .iter()
        .map(|row| (row.id.as_str(), row.position.as_str()))
        .collect();
    let wanted: Vec<&str> = after
        .profiles
        .items
        .iter()
        .map(|e| e.key.as_str())
        .collect();
    for key in removed(&existing, &wanted) {
        w.delete_profile(key)?;
    }
    for (entry, position) in after
        .profiles
        .items
        .iter()
        .zip(positions(&existing, &wanted)?)
    {
        w.put_profile(
            &entry.key,
            &position,
            &Value::Object(entry.body.clone()).to_string(),
        )?;
    }

    let existing: Vec<(&str, &str)> = rows
        .vocabulary_terms
        .iter()
        .map(|row| (row.term.as_str(), row.position.as_str()))
        .collect();
    let wanted: Vec<&str> = after
        .dictionary
        .vocabulary
        .iter()
        .map(String::as_str)
        .collect();
    for key in removed(&existing, &wanted) {
        w.delete_vocabulary_term(key)?;
    }
    for (term, position) in wanted.iter().zip(positions(&existing, &wanted)?) {
        w.put_vocabulary_term(term, &position)?;
    }

    let existing: Vec<(&str, &str)> = rows
        .replacements
        .iter()
        .map(|row| (row.match_text.as_str(), row.position.as_str()))
        .collect();
    let wanted: Vec<&str> = after
        .dictionary
        .replacements
        .iter()
        .map(|e| e.key.as_str())
        .collect();
    for key in removed(&existing, &wanted) {
        w.delete_replacement(key)?;
    }
    for (entry, position) in after
        .dictionary
        .replacements
        .iter()
        .zip(positions(&existing, &wanted)?)
    {
        w.put_replacement(
            &entry.key,
            &position,
            &Value::Object(entry.body.clone()).to_string(),
        )?;
    }

    for row in &rows.language_packs {
        if !after.language_packs.iter().any(|p| p.id == row.id) {
            w.delete_language_pack(&row.id)?;
        }
    }
    for pack in &after.language_packs {
        w.put_language_pack(
            &pack.id,
            pack.revision,
            &talkloft_config::packs::import::stored_body(pack),
        )?;
    }
    Ok(())
}

fn non_empty(document: &Document) -> Option<String> {
    (!document.is_empty()).then(|| Value::Object(document.clone()).to_string())
}

fn removed<'a>(existing: &[(&'a str, &str)], wanted: &[&str]) -> Vec<&'a str> {
    existing
        .iter()
        .map(|(key, _)| *key)
        .filter(|key| !wanted.contains(key))
        .collect()
}

/// `wanted` 순서가 되도록 항목마다 `position` 을 정한다. 지금 순서를 그대로 지키는 가장 긴 항목들(읽는 순서
/// `(position, 키)` 가 오름차순인 가장 긴 부분열)은 값을 그대로 두고, 새 항목과 옮긴 항목만 이웃 사이 값을 새로 만든다
/// — storage.md 「설정 DB」의 「두 항목 사이에 넣을 때 다른 행을 고치지 않는다」. 끝에 더하기만 하면 기존 행은 하나도
/// 바뀌지 않는다.
///
/// 동기화로 두 항목의 `position` 이 같아질 수 있다(D-71 「충돌 규칙」의 `position`). 같은 값이라도 키 순서가 원하는
/// 순서와 맞으면 그대로 둔다 — 앱이 스스로 순서 값을 고쳐 올리지 않는다. 사람이 같은 값의 두 이웃 사이에 넣거나 같은 값
/// 사이의 순서를 바꿀 때만 그 같은 값 구간을 이 쓰기 안에서 새로 매긴다(앞 이웃은 그대로 두고 뒤쪽을 다시 매긴다).
pub(crate) fn positions(
    existing: &[(&str, &str)],
    wanted: &[&str],
) -> talkloft_store::Result<Vec<String>> {
    let current: Vec<Option<(&str, &str)>> = wanted
        .iter()
        .map(|key| {
            existing
                .iter()
                .find(|(k, _)| k == key)
                .map(|(k, position)| (*position, *k))
        })
        .collect();
    let keep = longest_increasing(&current);

    let mut out: Vec<Option<String>> = current
        .iter()
        .enumerate()
        .map(|(i, slot)| {
            keep.contains(&i)
                .then(|| slot.expect("남기는 항목은 지금 자리가 있다").0.to_owned())
        })
        .collect();
    let mut start = 0;
    while start < out.len() {
        if out[start].is_some() {
            start += 1;
            continue;
        }
        let mut end = (start..out.len())
            .find(|&i| out[i].is_some())
            .unwrap_or(out.len());
        let before = start.checked_sub(1).and_then(|i| out[i].clone());
        // 두 이웃의 값이 같으면 그 사이에 넣을 값이 없다. 뒤 이웃부터 같은 값이 이어지는 구간까지 함께 새로 매긴다.
        if let Some(b) = &before {
            while end < out.len() && out[end].as_ref().is_none_or(|p| p == b) {
                end += 1;
            }
        }
        let after = out.get(end).cloned().flatten();
        let fresh = positions_between(before.as_deref(), after.as_deref(), end - start)?;
        for (slot, position) in out[start..end].iter_mut().zip(fresh) {
            *slot = Some(position);
        }
        start = end;
    }
    Ok(out
        .into_iter()
        .map(|p| p.expect("모든 자리를 채웠다"))
        .collect())
}

/// 값이 있는 칸 중 값이 엄격히 오르는 가장 긴 부분열의 색인. 같으면 앞의 것을 고른다. 항목 수가 작아 O(n²)이다.
fn longest_increasing<T: Ord + Copy>(values: &[Option<T>]) -> Vec<usize> {
    let n = values.len();
    let mut length = vec![0usize; n];
    let mut previous = vec![None; n];
    for i in 0..n {
        let Some(value) = values[i] else { continue };
        length[i] = 1;
        for j in 0..i {
            if let Some(earlier) = values[j]
                && earlier < value
                && length[j] + 1 > length[i]
            {
                length[i] = length[j] + 1;
                previous[i] = Some(j);
            }
        }
    }
    let Some(mut at) = (0..n)
        .filter(|&i| length[i] > 0)
        .max_by_key(|&i| (length[i], std::cmp::Reverse(i)))
    else {
        return Vec::new();
    };
    let mut out = vec![at];
    while let Some(p) = previous[at] {
        out.push(p);
        at = p;
    }
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(existing: &[(&str, &str)], wanted: &[&str]) -> Vec<String> {
        positions(existing, wanted).unwrap()
    }

    #[test]
    fn appending_keeps_every_existing_position() {
        // 처음부터 새로 만들 때의 값(`V`, `W`, …)과 다른 자리여야 「그대로 뒀다」와 「다시 만들었다」가 갈린다.
        let existing = [("a", "1"), ("b", "5")];
        let got = keys(&existing, &["a", "b", "c"]);
        assert_eq!(&got[..2], ["1", "5"]);
        assert!(got[2].as_str() > "5");
    }

    #[test]
    fn a_moved_item_alone_gets_a_new_position() {
        let existing = [("a", "V"), ("b", "W"), ("c", "X")];
        let got = keys(&existing, &["c", "a", "b"]);
        assert_eq!(&got[1..], ["V", "W"], "a·b 는 그대로");
        assert!(got[0].as_str() < "V");
    }

    /// 읽는 순서 `(position, 키)` 가 `wanted` 순서와 같은가.
    fn reads_in_order(wanted: &[&str], got: &[String]) -> bool {
        let pairs: Vec<(&str, &str)> = got
            .iter()
            .map(String::as_str)
            .zip(wanted.iter().copied())
            .collect();
        pairs.windows(2).all(|w| w[0] < w[1])
    }

    #[test]
    fn result_reads_in_the_wanted_order_for_any_order() {
        let existing = [("a", "V"), ("b", "V"), ("c", "W"), ("d", "U"), ("x", "W")];
        for wanted in [
            vec!["d", "c", "b", "a"],
            vec!["a", "b", "c", "d", "e"],
            vec!["e", "a", "f", "d"],
            vec!["b", "a"],
            vec!["a", "e", "b"],
            vec!["a", "e", "b", "c", "f", "x"],
            vec!["x", "c"],
            vec![],
        ] {
            let got = keys(&existing, &wanted);
            assert_eq!(got.len(), wanted.len());
            assert!(reads_in_order(&wanted, &got), "{wanted:?} → {got:?}");
        }
    }

    #[test]
    fn same_positions_from_sync_are_kept_until_someone_inserts_between_them() {
        // 동기화로 a·b 가 같은 값이 됐다. 끝에 더하는 쓰기는 둘을 고치지 않는다.
        let existing = [("a", "V"), ("b", "V")];
        let got = keys(&existing, &["a", "b", "c"]);
        assert_eq!(&got[..2], ["V", "V"]);
        assert!(got[2].as_str() > "V");

        // 둘 사이에 넣으면 같은 값 구간을 새로 매긴다: 앞 이웃은 그대로, 넣은 것과 뒤 이웃은 새 값.
        let got = keys(&existing, &["a", "n", "b"]);
        assert_eq!(got[0], "V");
        assert!("V" < got[1].as_str() && got[1] < got[2], "{got:?}");

        // 같은 값끼리 순서를 바꿔도 읽는 순서가 따라간다.
        let got = keys(&existing, &["b", "a"]);
        assert!(reads_in_order(&["b", "a"], &got), "{got:?}");
    }
}
