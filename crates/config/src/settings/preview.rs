//! 쓰기 전에 보이는 미리보기: 몫별로 더함·바뀜·지움과 그 항목(config.md 「가져오기」 6, 「되돌리기」).

use std::collections::BTreeSet;

use serde_json::Value;

use super::{Document, Entry, Part, Settings};
use crate::diagnostic::KeyPath;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changes<T> {
    pub added: Vec<T>,
    pub changed: Vec<T>,
    pub removed: Vec<T>,
    /// 양쪽에 다 있는 항목의 순서가 바뀌었다(프로필 매칭 순서, 용어 우선순위, 같은 길이 치환의 순서). 본문은 그대로라
    /// 「바뀜」 수에 넣지 않고 따로 표시한다. 문서 몫의 키 경로에서는 늘 `false`다(목록 값은 통째로 「바뀜」이다).
    pub reordered: bool,
}

impl<T> Default for Changes<T> {
    fn default() -> Self {
        Self {
            added: Vec::new(),
            changed: Vec::new(),
            removed: Vec::new(),
            reordered: false,
        }
    }
}

impl<T> Changes<T> {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.changed.is_empty()
            && self.removed.is_empty()
            && !self.reordered
    }
}

/// 몫 하나의 미리보기. 문서 몫(기기 설정, 프롬프트, 프로필의 `default`)은 바뀐 키 경로로, 항목 몫은 자연 키로 보인다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartPreview {
    pub part: Part,
    /// 문서의 키 경로. 프롬프트 공통 지침(`prompts/rules.md`)은 빈 경로 하나다.
    pub keys: Changes<KeyPath>,
    pub profiles: Changes<String>,
    pub vocabulary: Changes<String>,
    pub replacements: Changes<String>,
    /// 가져온 언어 팩의 `id`(D-76). 같은 `id` 의 판이나 본문이 다르면 「바뀜」이다.
    pub language_packs: Changes<String>,
}

impl PartPreview {
    /// (더함, 바뀜, 지움) 수.
    pub fn counts(&self) -> (usize, usize, usize) {
        let lists = [
            (
                self.keys.added.len(),
                self.keys.changed.len(),
                self.keys.removed.len(),
            ),
            count(&self.profiles),
            count(&self.vocabulary),
            count(&self.replacements),
            count(&self.language_packs),
        ];
        lists.iter().fold((0, 0, 0), |(a, c, r), (a2, c2, r2)| {
            (a + a2, c + c2, r + r2)
        })
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
            && self.profiles.is_empty()
            && self.vocabulary.is_empty()
            && self.replacements.is_empty()
            && self.language_packs.is_empty()
    }
}

fn count(changes: &Changes<String>) -> (usize, usize, usize) {
    (
        changes.added.len(),
        changes.changed.len(),
        changes.removed.len(),
    )
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preview {
    /// 고른 몫마다 하나. 바뀐 것이 없어도 넣는다.
    pub parts: Vec<PartPreview>,
}

/// `before`에서 `after`로 바뀐 것. 되돌리기도 이것으로 미리보기를 만든다.
pub fn preview(before: &Settings, after: &Settings, parts: &[Part]) -> Preview {
    let parts = parts
        .iter()
        .map(|&part| {
            let mut preview = PartPreview {
                part,
                keys: Changes::default(),
                profiles: Changes::default(),
                vocabulary: Changes::default(),
                replacements: Changes::default(),
                language_packs: Changes::default(),
            };
            match part {
                Part::Config => diff_documents(
                    &before.config,
                    &after.config,
                    &KeyPath::root(),
                    &mut preview.keys,
                ),
                Part::Profiles => {
                    diff_documents(
                        &before.profiles.document,
                        &after.profiles.document,
                        &KeyPath::root(),
                        &mut preview.keys,
                    );
                    preview.profiles = diff_entries(&before.profiles.items, &after.profiles.items);
                }
                Part::Dictionary => {
                    diff_documents(
                        &before.dictionary.language,
                        &after.dictionary.language,
                        &KeyPath::root().key("language"),
                        &mut preview.keys,
                    );
                    preview.vocabulary =
                        diff_terms(&before.dictionary.vocabulary, &after.dictionary.vocabulary);
                    preview.replacements = diff_entries(
                        &before.dictionary.replacements,
                        &after.dictionary.replacements,
                    );
                }
                Part::PromptRules => {
                    let slot = match (&before.prompt_rules, &after.prompt_rules) {
                        (None, Some(_)) => Some(&mut preview.keys.added),
                        (Some(_), None) => Some(&mut preview.keys.removed),
                        (Some(a), Some(b)) if a != b => Some(&mut preview.keys.changed),
                        _ => None,
                    };
                    if let Some(slot) = slot {
                        slot.push(KeyPath::root());
                    }
                }
                Part::PromptStyles => diff_documents(
                    &before.prompt_styles,
                    &after.prompt_styles,
                    &KeyPath::root(),
                    &mut preview.keys,
                ),
                Part::PromptExamples => diff_documents(
                    &before.prompt_examples,
                    &after.prompt_examples,
                    &KeyPath::root(),
                    &mut preview.keys,
                ),
                Part::LanguagePacks => {
                    let entries = |packs: &[crate::packs::LanguagePack]| -> Vec<Entry> {
                        packs
                            .iter()
                            .map(|p| Entry {
                                key: p.id.clone(),
                                body: match serde_json::to_value(p) {
                                    Ok(Value::Object(map)) => map,
                                    _ => Document::new(),
                                },
                            })
                            .collect()
                    };
                    preview.language_packs = diff_entries(
                        &entries(&before.language_packs),
                        &entries(&after.language_packs),
                    );
                    preview.language_packs.reordered = false;
                }
            }
            preview
        })
        .collect();
    Preview { parts }
}

/// 맵끼리는 키마다 내려가고, 그 밖의 값은 통째로 비교한다. 한쪽에만 있는 키는 그 키 경로 하나로 센다.
fn diff_documents(before: &Document, after: &Document, base: &KeyPath, out: &mut Changes<KeyPath>) {
    let keys: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    for key in keys {
        let path = base.key(key.clone());
        match (before.get(key), after.get(key)) {
            (None, Some(_)) => out.added.push(path),
            (Some(_), None) => out.removed.push(path),
            (Some(Value::Object(a)), Some(Value::Object(b))) => diff_documents(a, b, &path, out),
            (Some(a), Some(b)) if a != b => out.changed.push(path),
            _ => {}
        }
    }
}

/// 항목은 자연 키로 짝짓는다. 순서는 지운 것은 이전 순서, 나머지는 새 순서다.
fn diff_entries(before: &[Entry], after: &[Entry]) -> Changes<String> {
    let mut changes = Changes::default();
    for entry in after {
        match before.iter().find(|b| b.key == entry.key) {
            None => changes.added.push(entry.key.clone()),
            Some(old) if old.body != entry.body => changes.changed.push(entry.key.clone()),
            Some(_) => {}
        }
    }
    for entry in before {
        if !after.iter().any(|a| a.key == entry.key) {
            changes.removed.push(entry.key.clone());
        }
    }
    changes.reordered = reordered(
        &before.iter().map(|e| &e.key).collect::<Vec<_>>(),
        &after.iter().map(|e| &e.key).collect::<Vec<_>>(),
    );
    changes
}

/// 양쪽에 다 있는 키만 남겼을 때 순서가 다른가. 끝에 더하거나 지우기만 하면 `false`다.
fn reordered(before: &[&String], after: &[&String]) -> bool {
    let kept_before = before.iter().filter(|key| after.contains(key));
    let kept_after = after.iter().filter(|key| before.contains(key));
    !kept_before.eq(kept_after)
}

fn diff_terms(before: &[String], after: &[String]) -> Changes<String> {
    Changes {
        reordered: reordered(
            &before.iter().collect::<Vec<_>>(),
            &after.iter().collect::<Vec<_>>(),
        ),
        added: after
            .iter()
            .filter(|t| !before.contains(t))
            .cloned()
            .collect(),
        changed: Vec::new(),
        removed: before
            .iter()
            .filter(|t| !after.contains(t))
            .cloned()
            .collect(),
    }
}
