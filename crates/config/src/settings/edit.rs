//! 바꿀 것과 그것을 값에 얹는 함수. 쓰기 경로(config.md 「쓰기 경로」)는 트랜잭션 안에서 지금 값을 다시 읽고
//! 여기의 [`Settings::apply`]로 얹은 뒤 검증한다. 그래서 바꿀 것은 「결과 값」이 아니라 「무엇을 바꾸는가」로 둔다 —
//! 그 사이 다른 프로세스가 쓴 변경을 덮어 잃지 않기 위해서다.

use std::fmt;

use serde_json::{Map, Value};

use super::{DictionaryValue, Document, Entry, PartValue, ProfilesValue, Settings};
use crate::config_file::SttConfig;
use crate::diagnostic::{KeyPath, Segment};
use crate::redact::{Redacted, RedactedValue};

/// 설정 화면의 STT 모델 고르기(config.md 「1단계 설정 화면」). `Debug`는 파일 경로를 가린다(redact.rs 머리의 경로 규칙).
#[derive(Clone, PartialEq, Eq)]
pub enum SttModel {
    /// 카탈로그 모델 ID.
    Catalog(String),
    /// 카탈로그 밖 GGUF 파일의 절대 경로.
    File(String),
}

/// 바꿀 것. config.md 「쓰기 경로」의 넷(한 키, 항목 하나, 몫 전체, 자연 키로 합치기)을 값 수준에서 나눈 것이다.
/// `Debug`는 값과 항목 본문의 문자열을 가린다(`settings` 모듈의 `Entry` 설명).
#[derive(Clone, PartialEq)]
pub enum Change {
    /// 기기 설정의 한 키를 정한다. `null`도 사용자 값으로 저장한다(「자동 감지」, 「없음」).
    SetKey {
        path: KeyPath,
        value: Value,
    },
    /// 기기 설정의 한 키를 지운다. 읽을 때 앱 기본값이 채운다(「기본값으로」). 비게 된 부모 맵도 지운다.
    RemoveKey {
        path: KeyPath,
    },
    /// 단축키 바인딩(`hotkeys.record`처럼 `{ keys, mode }` 맵이나 키 표기 문자열 줄임 꼴을 받는 자리)의 키·방식 중
    /// 준 것만 정한다. 저장된 값이 맵이면 그 안의 것만 바꾸고, 줄임 꼴·`null`·없음이면 맵으로 바꿔 쓴다 — 줄임 꼴의
    /// 키와 `null`(「없음」)은 키로 옮긴다. 그래서 키를 바꿔도 방식이, 방식을 바꿔도 키가 기본값으로 돌아가지 않는다.
    /// 첫 실행 안내와 설정 화면이 같은 규칙을 쓰도록 여기 둔다. 쓰기 경로가 잠금 안에서 다시 읽은 값에 얹으므로 그
    /// 사이 다른 프로세스가 꼴을 바꿔도 맞게 쓴다.
    SetHotkeyBinding {
        path: KeyPath,
        keys: Option<Value>,
        mode: Option<Value>,
    },
    /// `stt.providers.<stt.default>`의 `model`·`model_path` 중 하나를 쓰고 다른 하나는 지운다.
    SetSttModel(SttModel),
    /// 용어를 끝에 더한다. 이미 있으면 그대로 둔다.
    AddTerm(String),
    RemoveTerm(String),
    /// 같은 `match`의 치환 규칙이 있으면 그 자리에서 바꾸고, 없으면 끝에 더한다.
    PutReplacement(Entry),
    RemoveReplacement(String),
    /// 몫들을 통째로 바꾼다(가져오기의 바꾸기, 되돌리기).
    ReplaceParts(Vec<PartValue>),
    /// 자연 키로 합친다(가져오기의 합치기). 같은 키는 그 자리에서 바꾸고, 새 항목은 끝에 더하고, 지우지 않는다.
    /// 프로필 문서의 키(`default`)는 여기에 있는 것만 바꾼다.
    MergeItems {
        profiles: Option<ProfilesValue>,
        dictionary: Option<DictionaryValue>,
    },
}

impl fmt::Debug for SttModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Catalog(id) => f.debug_tuple("Catalog").field(id).finish(),
            Self::File(path) => f.debug_tuple("File").field(&Redacted(path)).finish(),
        }
    }
}

impl fmt::Debug for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SetKey { path, value } => f
                .debug_struct("SetKey")
                .field("path", path)
                .field("value", &RedactedValue(value))
                .finish(),
            Self::RemoveKey { path } => f.debug_struct("RemoveKey").field("path", path).finish(),
            Self::SetHotkeyBinding { path, keys, mode } => f
                .debug_struct("SetHotkeyBinding")
                .field("path", path)
                .field("keys", &keys.as_ref().map(RedactedValue))
                .field("mode", &mode.as_ref().map(RedactedValue))
                .finish(),
            Self::SetSttModel(model) => f.debug_tuple("SetSttModel").field(model).finish(),
            Self::AddTerm(term) => f.debug_tuple("AddTerm").field(term).finish(),
            Self::RemoveTerm(term) => f.debug_tuple("RemoveTerm").field(term).finish(),
            Self::PutReplacement(entry) => f.debug_tuple("PutReplacement").field(entry).finish(),
            Self::RemoveReplacement(key) => f.debug_tuple("RemoveReplacement").field(key).finish(),
            Self::ReplaceParts(parts) => f.debug_tuple("ReplaceParts").field(parts).finish(),
            Self::MergeItems {
                profiles,
                dictionary,
            } => f
                .debug_struct("MergeItems")
                .field("profiles", profiles)
                .field("dictionary", dictionary)
                .finish(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error("`{path}`: 기기 설정의 키 경로가 아니다(맵 키로만 이루어져야 한다)")]
    NotAKey { path: KeyPath },
    #[error("`{path}`: 맵이 아닌 값 아래에는 키를 둘 수 없다")]
    NotAMap { path: KeyPath },
}

impl Settings {
    /// 바꿀 것을 얹는다. 실패하면 값은 그대로다. 검증은 하지 않는다 — 얹은 뒤 [`Settings::to_config_set`]으로 한다.
    pub fn apply(&mut self, change: &Change) -> Result<(), EditError> {
        match change {
            Change::SetKey { path, value } => set_key(&mut self.config, path, value.clone())?,
            Change::RemoveKey { path } => remove_key(&mut self.config, path)?,
            Change::SetHotkeyBinding { path, keys, mode } => {
                self.set_hotkey_binding(path, keys.as_ref(), mode.as_ref())?
            }
            Change::SetSttModel(model) => self.set_stt_model(model)?,
            Change::AddTerm(term) => {
                if !self.dictionary.vocabulary.contains(term) {
                    self.dictionary.vocabulary.push(term.clone());
                }
            }
            Change::RemoveTerm(term) => self.dictionary.vocabulary.retain(|t| t != term),
            Change::PutReplacement(entry) => put_entry(&mut self.dictionary.replacements, entry),
            Change::RemoveReplacement(key) => {
                self.dictionary.replacements.retain(|e| e.key != *key)
            }
            Change::ReplaceParts(parts) => {
                for part in parts {
                    self.set_part(part.clone());
                }
            }
            Change::MergeItems {
                profiles,
                dictionary,
            } => {
                if let Some(profiles) = profiles {
                    for (key, value) in &profiles.document {
                        self.profiles.document.insert(key.clone(), value.clone());
                    }
                    for entry in &profiles.items {
                        put_entry(&mut self.profiles.items, entry);
                    }
                }
                if let Some(dictionary) = dictionary {
                    for term in &dictionary.vocabulary {
                        if !self.dictionary.vocabulary.contains(term) {
                            self.dictionary.vocabulary.push(term.clone());
                        }
                    }
                    for entry in &dictionary.replacements {
                        put_entry(&mut self.dictionary.replacements, entry);
                    }
                }
            }
        }
        Ok(())
    }

    fn set_hotkey_binding(
        &mut self,
        path: &KeyPath,
        keys: Option<&Value>,
        mode: Option<&Value>,
    ) -> Result<(), EditError> {
        let names = self::keys(path)?;
        let current = names
            .iter()
            .try_fold(None::<&Value>, |at, key| {
                let map = match at {
                    None => Some(&self.config),
                    Some(Value::Object(map)) => Some(map),
                    Some(_) => None,
                };
                Some(map.and_then(|map| map.get(*key)))
            })
            .flatten();
        let mut next = self.config.clone();
        if let Some(Value::Object(_)) = current {
            if let Some(keys) = keys {
                set_key(&mut next, &path.key("keys"), keys.clone())?;
            }
            if let Some(mode) = mode {
                set_key(&mut next, &path.key("mode"), mode.clone())?;
            }
        } else {
            let mut binding = Map::new();
            match (keys, current) {
                (Some(keys), _) => {
                    binding.insert("keys".into(), keys.clone());
                }
                (None, Some(old @ (Value::String(_) | Value::Null))) => {
                    binding.insert("keys".into(), old.clone());
                }
                (None, _) => {}
            }
            if let Some(mode) = mode {
                binding.insert("mode".into(), mode.clone());
            }
            if binding.is_empty() {
                return Ok(());
            }
            set_key(&mut next, path, Value::Object(binding))?;
        }
        self.config = next;
        Ok(())
    }

    fn set_stt_model(&mut self, model: &SttModel) -> Result<(), EditError> {
        // 기본 제공자는 저장된 값이 없으면 앱 기본값(`local`)이다. 읽을 때 채우는 값과 같은 것을 본다.
        let default = match self.config.get("stt").and_then(|stt| stt.get("default")) {
            Some(Value::String(id)) => id.clone(),
            _ => SttConfig::default().default,
        };
        let provider = KeyPath::root().key("stt").key("providers").key(default);
        let (set, clear, value) = match model {
            SttModel::Catalog(id) => ("model", "model_path", id),
            SttModel::File(path) => ("model_path", "model", path),
        };
        let mut next = self.config.clone();
        set_key(&mut next, &provider.key(set), Value::String(value.clone()))?;
        remove_key(&mut next, &provider.key(clear))?;
        self.config = next;
        Ok(())
    }
}

fn put_entry(items: &mut Vec<Entry>, entry: &Entry) {
    match items.iter_mut().find(|item| item.key == entry.key) {
        Some(item) => item.body = entry.body.clone(),
        None => items.push(entry.clone()),
    }
}

fn keys(path: &KeyPath) -> Result<Vec<&str>, EditError> {
    let keys: Option<Vec<&str>> = path
        .segments()
        .iter()
        .map(|segment| match segment {
            Segment::Key(key) => Some(key.as_str()),
            Segment::Index(_) => None,
        })
        .collect();
    match keys {
        Some(keys) if !keys.is_empty() => Ok(keys),
        _ => Err(EditError::NotAKey { path: path.clone() }),
    }
}

fn set_key(document: &mut Document, path: &KeyPath, value: Value) -> Result<(), EditError> {
    let keys = keys(path)?;
    let (last, parents) = keys.split_last().expect("빈 경로는 keys 가 거른다");
    // 실패하면 값이 그대로여야 하므로, 먼저 끝까지 내려갈 수 있는지 본다.
    let mut probe = Some(&*document);
    for (depth, key) in parents.iter().enumerate() {
        match probe.and_then(|map| map.get(*key)) {
            None | Some(Value::Null) => probe = None,
            Some(Value::Object(child)) => probe = Some(child),
            Some(_) => {
                return Err(EditError::NotAMap {
                    path: prefix(&keys[..=depth]),
                });
            }
        }
    }
    let mut map = document;
    for key in parents {
        let slot = map
            .entry((*key).to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
        if slot.is_null() {
            *slot = Value::Object(Map::new());
        }
        map = slot.as_object_mut().expect("위에서 맵인지 봤다");
    }
    map.insert((*last).to_owned(), value);
    Ok(())
}

fn remove_key(document: &mut Document, path: &KeyPath) -> Result<(), EditError> {
    let keys = keys(path)?;
    remove_in(document, &keys);
    Ok(())
}

/// 키를 지우고, 그 때문에 빈 맵이 된 부모도 지운다. 그 키가 없거나 부모가 맵이 아니면 아무것도 하지 않는다.
/// 지운 것이 있으면 `true`.
fn remove_in(map: &mut Document, keys: &[&str]) -> bool {
    match keys {
        [] => false,
        [last] => map.remove(*last).is_some(),
        [first, rest @ ..] => {
            let Some(Value::Object(child)) = map.get_mut(*first) else {
                return false;
            };
            let removed = remove_in(child, rest);
            if removed && child.is_empty() {
                map.remove(*first);
            }
            removed
        }
    }
}

fn prefix(keys: &[&str]) -> KeyPath {
    keys.iter()
        .fold(KeyPath::root(), |path, key| path.key(*key))
}
