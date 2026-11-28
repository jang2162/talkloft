//! 언어 팩 판이 바뀐 것을 한 번 알리기(D-76 「팩 갱신 때 사용자가 고친 것 지키기」). 앱을 올려 내장 팩 판이 바뀌거나 가져온
//! 팩을 바꾸면, 그 팩을 쓰는 첫 설정 창 열기에서 「한국어 팩 rev 1 → rev 2」와 그 사이 `changelog` 줄을 보인다.
//!
//! 본 판은 이 기기의 상태라 설정 DB(사용자가 정한 값만, D-27)가 아니라 데이터 폴더의 상태 파일 [`PACK_STATE_FILE`] 에 둔다
//! (첫 실행 안내의 `onboarding.json` 과 같은 자리). 동기화하지 않는다. 파일에는 팩 `id`·판·출처와 팩 항목의 값(용어·치환
//! 규칙)만 있다. 받아쓴 내용은 없지만, 가져온 팩은 사람이 만든 개인 파일일 수 있어 그 용어·치환도 이 파일에 남는다 — 설정 DB 의
//! `language_pack` 행과 같은 내용이고 같은 데이터 폴더에 있다. 로그에는 싣지 않는다.
//!
//! 사용자가 덮어쓴 항목 중 팩 값이 바뀐 것(「팩 값이 바뀜」)도 여기서 정한다: 판이 바뀔 때 팩 항목의 값이 달라진(새로 생기거나
//! 사라진 것 포함) 자연 키를 `changed` 에 모아 두고, 사람이 그 항목을 정리할(「그대로 두기」) 때까지 남긴다.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use talkloft_config::ConfigSet;
use talkloft_config::packs::{self, ChangelogEntry, LanguagePack, PackName, PackSource};
use talkloft_config::settings::PackItemKind;

/// 데이터 폴더 안의 상태 파일 이름.
pub const PACK_STATE_FILE: &str = "language_packs.json";
const FILE_VERSION: u32 = 1;

/// 상태 파일 내용.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackState {
    pub version: u32,
    /// 팩 `id` → 마지막으로 본 판.
    #[serde(default)]
    pub packs: BTreeMap<String, SeenPack>,
}

impl Default for PackState {
    fn default() -> Self {
        Self {
            version: FILE_VERSION,
            packs: BTreeMap::new(),
        }
    }
}

/// 마지막으로 본 팩 하나.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeenPack {
    pub revision: u32,
    pub source: PackSource,
    /// 팩의 모든 칸의 항목: `vocabulary:<용어>` → `true`, `replacements:<match>` → 규칙 값.
    pub entries: BTreeMap<String, Value>,
    /// 판이 바뀔 때 값이 달라진 항목. 사람이 「그대로 두기」로 치울 때까지 남는다.
    #[serde(default)]
    pub changed: BTreeSet<(PackItemKind, String)>,
}

/// 한 번 보일 알림: 그 팩의 판이 바뀌었다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackNotice {
    pub pack_id: String,
    pub name: PackName,
    pub from_revision: u32,
    pub from_source: PackSource,
    pub to_revision: u32,
    pub to_source: PackSource,
    /// `from_revision` 보다 크고 `to_revision` 이하인 판의 줄(오른 판만). 판이 내려가면 비어 있다.
    pub changelog: Vec<ChangelogEntry>,
    /// 값이 달라진 팩 항목 중 사용자가 같은 키로 덮어쓴 것의 수 — 사전 화면이 「팩 값이 바뀜」으로 보이는 항목 수와 같다.
    /// 덮어쓰지 않은 항목은 팩의 새 값을 이미 쓰므로 세지 않는다.
    pub changed: usize,
}

fn entry_key(kind: PackItemKind, key: &str) -> String {
    format!("{}:{key}", kind.key())
}

fn entries(pack: &LanguagePack) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    let dictionaries =
        std::iter::once(&pack.dictionary).chain(pack.mixed.values().map(|m| &m.dictionary));
    for dictionary in dictionaries {
        for term in &dictionary.vocabulary {
            out.insert(entry_key(PackItemKind::Vocabulary, term), Value::Bool(true));
        }
        for rule in &dictionary.replacements {
            out.insert(
                entry_key(PackItemKind::Replacements, &rule.pattern),
                serde_json::to_value(rule).expect("치환 규칙은 JSON 으로 바뀐다"),
            );
        }
    }
    out
}

fn parse_entry_key(key: &str) -> Option<(PackItemKind, String)> {
    let (kind, rest) = key.split_once(':')?;
    let kind = match kind {
        "vocabulary" => PackItemKind::Vocabulary,
        "replacements" => PackItemKind::Replacements,
        _ => return None,
    };
    Some((kind, rest.to_owned()))
}

/// 쓰는 팩(사전 몫과 프로필마다의 주 언어 팩) 중 판이나 출처가 바뀐 것을 알리고 본 판을 지금 것으로 적는다. 처음 보는 팩은
/// 알리지 않고 적기만 한다(새 설치와 이 기능이 생기기 전의 기기). 알릴 것이 없어도 `state` 를 고칠 수 있다.
pub fn observe(state: &mut PackState, set: &ConfigSet) -> Vec<PackNotice> {
    let mut ids: Vec<&str> = std::iter::once(set.dictionary.language.primary.as_str())
        .chain(
            set.profiles
                .profiles
                .iter()
                .filter_map(|p| p.language.primary.as_deref()),
        )
        .collect();
    ids.sort_unstable();
    ids.dedup();

    let mut notices = Vec::new();
    for id in ids {
        let Some((pack, source)) = packs::find(&set.language_packs, id) else {
            continue;
        };
        let now = entries(pack);
        let Some(seen) = state.packs.get_mut(id) else {
            state.packs.insert(
                id.to_owned(),
                SeenPack {
                    revision: pack.revision,
                    source,
                    entries: now,
                    changed: BTreeSet::new(),
                },
            );
            continue;
        };
        if seen.revision == pack.revision && seen.source == source && seen.entries == now {
            continue;
        }
        let keys: BTreeSet<&String> = seen.entries.keys().chain(now.keys()).collect();
        let differs: Vec<(PackItemKind, String)> = keys
            .into_iter()
            .filter(|key| seen.entries.get(*key) != now.get(*key))
            .filter_map(|key| parse_entry_key(key))
            .collect();
        let user = &set.dictionary;
        let changed = differs
            .iter()
            .filter(|(kind, key)| match kind {
                PackItemKind::Vocabulary => user.vocabulary.contains(key),
                PackItemKind::Replacements => user.replacements.iter().any(|r| r.pattern == *key),
            })
            .count();
        seen.changed.extend(differs);
        notices.push(PackNotice {
            pack_id: id.to_owned(),
            name: pack.name.clone(),
            from_revision: seen.revision,
            from_source: seen.source,
            to_revision: pack.revision,
            to_source: source,
            changelog: pack
                .changelog
                .iter()
                .filter(|line| line.revision > seen.revision && line.revision <= pack.revision)
                .cloned()
                .collect(),
            changed,
        });
        seen.revision = pack.revision;
        seen.source = source;
        seen.entries = now;
    }
    notices
}

/// 그 팩에서 값이 달라졌고 아직 치우지 않은 항목.
pub fn changed(state: &PackState, pack_id: &str) -> BTreeSet<(PackItemKind, String)> {
    state
        .packs
        .get(pack_id)
        .map(|p| p.changed.clone())
        .unwrap_or_default()
}

/// 「그대로 두기」: 그 항목의 「팩 값이 바뀜」 표시를 치운다. 있었으면 `true`.
pub fn dismiss(state: &mut PackState, pack_id: &str, kind: PackItemKind, key: &str) -> bool {
    state
        .packs
        .get_mut(pack_id)
        .is_some_and(|p| p.changed.remove(&(kind, key.to_owned())))
}

#[derive(Debug, thiserror::Error)]
#[error("{}: {source}", path.display())]
pub struct PackStateError {
    pub path: PathBuf,
    pub source: io::Error,
}

/// 상태 파일을 읽는다. 없거나 읽을 수 없는 꼴이면 빈 상태다 — 알림 하나를 놓치는 것이 앱을 막는 것보다 낫다. 그 경우 다음
/// [`save`] 가 새로 쓴다.
pub fn load(data_dir: &Path) -> PackState {
    std::fs::read_to_string(data_dir.join(PACK_STATE_FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<PackState>(&text).ok())
        .filter(|state| state.version == FILE_VERSION)
        .unwrap_or_default()
}

/// 상태 파일을 쓴다(임시 파일에 쓰고 옮긴다).
pub fn save(data_dir: &Path, state: &PackState) -> Result<(), PackStateError> {
    let path = data_dir.join(PACK_STATE_FILE);
    let error = |source| PackStateError {
        path: path.clone(),
        source,
    };
    let text = serde_json::to_string_pretty(state).expect("상태는 JSON 으로 바뀐다");
    let temp = data_dir.join(format!("{PACK_STATE_FILE}.tmp"));
    std::fs::write(&temp, text).map_err(error)?;
    std::fs::rename(&temp, &path).map_err(error)
}
