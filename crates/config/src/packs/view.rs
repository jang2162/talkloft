//! 사전 화면 「팩에서」 묶음의 값(D-76 「팩 항목과 사용자 항목 합치기」·「팩 갱신 때 사용자가 고친 것 지키기」). 화면
//! 문구는 데스크톱 UI 가 정하고, 여기는 항목마다의 상태만 정한다.
//!
//! - 묶음은 사전 몫이 고른 주 언어 팩과 혼용 칸이다(프로필이 다른 팩을 골라도 `hide`·`pack_dictionary` 는 사전 몫 하나다).
//! - 항목 순서는 합친 사전과 같다: 용어, 치환 각각 혼용 칸(고른 순서) → 바탕 칸.
//! - 「팩에 없음」은 `hide` 의 키 중 이 기기의 어느 팩(내장·가져온 팩, 모든 칸)에도 없는 것이다.

use std::collections::HashSet;

use serde::Serialize;

use super::{LanguagePack, PackName, PackSource, PackStatus, available, find};
use crate::dictionary::Replacement;
use crate::load::ConfigSet;
use crate::settings::PackItemKind;

/// 팩 항목 하나의 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PackItemState {
    /// 합친 사전에 들어간다.
    Active,
    /// `hide` 에 있어 쓰지 않는다(「끄기」).
    Hidden,
    /// 같은 자연 키의 사용자 항목이 이겨 쓰지 않는다(「내 사전이 덮어씀」, D-76 「대가」).
    Overridden,
    /// `pack_dictionary: false` 라 팩 사전 전체를 쓰지 않는다.
    DictionaryOff,
}

/// 팩 항목 하나.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackItem {
    pub kind: PackItemKind,
    /// 용어 문자열이나 치환 `match`.
    pub key: String,
    /// 혼용 칸이면 그 언어 코드. 바탕 칸은 `None`.
    pub mixed: Option<String>,
    /// 치환 규칙이면 그 값. 용어는 `None`.
    pub replacement: Option<Replacement>,
    pub state: PackItemState,
    /// 덮어쓴 사용자 항목의 값이 팩 값과 다르다(용어는 늘 거짓 — 용어는 키뿐이다).
    pub user_differs: bool,
    /// 끄기도 했다(덮어쓴 항목도 `hide` 에 있을 수 있다).
    pub hidden: bool,
}

/// `hide` 에 있지만 이 기기의 어느 팩에도 없는 키(「팩에 없음」).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MissingHide {
    pub kind: PackItemKind,
    pub key: String,
}

/// 사전 화면의 「<팩> 팩에서」 묶음.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackGroup {
    pub pack_id: String,
    pub revision: u32,
    pub source: PackSource,
    pub status: PackStatus,
    pub name: PackName,
    pub mixed: Vec<String>,
    pub pack_dictionary: bool,
    pub items: Vec<PackItem>,
    pub missing: Vec<MissingHide>,
}

/// 사전 몫이 고른 팩의 묶음. 검증을 지난 설정이면 늘 있다 — 고른 팩이 없으면(손으로 만든 값) `None`.
pub fn pack_group(set: &ConfigSet) -> Option<PackGroup> {
    let language = &set.dictionary.language;
    let (pack, source) = find(&set.language_packs, &language.primary)?;
    let layer = pack.layer(&language.mixed).ok()?;
    let hide = &language.hide;
    let user = &set.dictionary;

    let section_of = |kind: PackItemKind, key: &str| -> Option<String> {
        pack.mixed
            .iter()
            .find(|(_, m)| match kind {
                PackItemKind::Vocabulary => m.dictionary.vocabulary.iter().any(|t| t == key),
                PackItemKind::Replacements => {
                    m.dictionary.replacements.iter().any(|r| r.pattern == key)
                }
            })
            .map(|(code, _)| code.clone())
    };
    let state = |hidden: bool, overridden: bool| {
        if !language.pack_dictionary {
            PackItemState::DictionaryOff
        } else if overridden {
            PackItemState::Overridden
        } else if hidden {
            PackItemState::Hidden
        } else {
            PackItemState::Active
        }
    };

    let mut items = Vec::new();
    for term in &layer.dictionary.vocabulary {
        let hidden = hide.vocabulary.contains(term);
        let overridden = user.vocabulary.contains(term);
        items.push(PackItem {
            kind: PackItemKind::Vocabulary,
            key: term.clone(),
            mixed: section_of(PackItemKind::Vocabulary, term),
            replacement: None,
            state: state(hidden, overridden),
            user_differs: false,
            hidden,
        });
    }
    for rule in &layer.dictionary.replacements {
        let hidden = hide.replacements.contains(&rule.pattern);
        let mine = user.replacements.iter().find(|r| r.pattern == rule.pattern);
        items.push(PackItem {
            kind: PackItemKind::Replacements,
            key: rule.pattern.clone(),
            mixed: section_of(PackItemKind::Replacements, &rule.pattern),
            replacement: Some(rule.clone()),
            state: state(hidden, mine.is_some()),
            user_differs: mine.is_some_and(|m| m != rule),
            hidden,
        });
    }

    Some(PackGroup {
        pack_id: pack.id.clone(),
        revision: pack.revision,
        source,
        status: pack.status,
        name: pack.name.clone(),
        mixed: layer.mixed.clone(),
        pack_dictionary: language.pack_dictionary,
        items,
        missing: missing_hides(set),
    })
}

/// `hide` 의 키 중 이 기기의 어느 팩(모든 칸)에도 없는 것. `hide` 의 순서를 지킨다.
pub fn missing_hides(set: &ConfigSet) -> Vec<MissingHide> {
    let packs: Vec<&LanguagePack> = available(&set.language_packs)
        .into_iter()
        .map(|(p, _)| p)
        .collect();
    let mut terms: HashSet<&str> = HashSet::new();
    let mut matches: HashSet<&str> = HashSet::new();
    for pack in &packs {
        let dictionaries =
            std::iter::once(&pack.dictionary).chain(pack.mixed.values().map(|m| &m.dictionary));
        for dictionary in dictionaries {
            terms.extend(dictionary.vocabulary.iter().map(String::as_str));
            matches.extend(dictionary.replacements.iter().map(|r| r.pattern.as_str()));
        }
    }
    let hide = &set.dictionary.language.hide;
    let vocabulary = hide
        .vocabulary
        .iter()
        .filter(|k| !terms.contains(k.as_str()))
        .map(|k| MissingHide {
            kind: PackItemKind::Vocabulary,
            key: k.clone(),
        });
    let replacements = hide
        .replacements
        .iter()
        .filter(|k| !matches.contains(k.as_str()))
        .map(|k| MissingHide {
            kind: PackItemKind::Replacements,
            key: k.clone(),
        });
    vocabulary.chain(replacements).collect()
}

/// 그 팩의 항목 하나(모든 칸에서 찾는다). 「내 사전으로 복사」가 팩 값을 읽을 때 쓴다.
pub fn pack_item<'a>(
    pack: &'a LanguagePack,
    kind: PackItemKind,
    key: &str,
) -> Option<PackEntry<'a>> {
    let dictionaries =
        std::iter::once(&pack.dictionary).chain(pack.mixed.values().map(|m| &m.dictionary));
    for dictionary in dictionaries {
        match kind {
            PackItemKind::Vocabulary => {
                if let Some(term) = dictionary.vocabulary.iter().find(|t| *t == key) {
                    return Some(PackEntry::Term(term));
                }
            }
            PackItemKind::Replacements => {
                if let Some(rule) = dictionary.replacements.iter().find(|r| r.pattern == key) {
                    return Some(PackEntry::Replacement(rule));
                }
            }
        }
    }
    None
}

/// [`pack_item`] 이 찾은 항목.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackEntry<'a> {
    Term(&'a str),
    Replacement(&'a Replacement),
}
