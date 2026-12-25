//! 바꿀 것과 그것을 값에 얹는 함수. 쓰기 경로(config.md 「쓰기 경로」)는 트랜잭션 안에서 지금 값을 다시 읽고
//! 여기의 [`Settings::apply`]로 얹은 뒤 검증한다. 그래서 바꿀 것은 「결과 값」이 아니라 「무엇을 바꾸는가」로 둔다 —
//! 그 사이 다른 프로세스가 쓴 변경을 덮어 잃지 않기 위해서다.

use std::fmt;

use serde_json::{Map, Value};

use super::{DictionaryValue, Document, Entry, PartValue, ProfilesValue, Settings};
use crate::config_file::SttConfig;
use crate::diagnostic::{KeyPath, Segment};
use crate::packs::LanguagePack;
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
    /// `from` 규칙을 그 자리에서 `entry` 로 바꾼다. `match` 가 달라져도 목록 안 자리(순서)는 그대로다 — 쓰기 경로는
    /// 순서를 보고 `position` 을 정하므로 새 `match` 의 행이 이웃 사이 자리를 받는다(사전 화면의 행 안 고치기, D-68).
    /// `from` 이 없으면(다른 곳에서 지웠으면) 다시 더하지 않고 오류다. 다른 규칙이 이미 새 `match` 를 쓰면 둘을 합치지
    /// 않고 오류다.
    EditReplacement {
        from: String,
        entry: Entry,
    },
    RemoveReplacement(String),
    /// 몫들을 통째로 바꾼다(가져오기의 바꾸기, 되돌리기).
    ReplaceParts(Vec<PartValue>),
    /// 자연 키로 합친다(가져오기의 합치기). 같은 키는 그 자리에서 바꾸고, 새 항목은 끝에 더하고, 지우지 않는다.
    /// 프로필 문서의 키(`default`)와 사전의 언어 문서(`language` 의 `primary`·`mixed`·`pack_dictionary`·`hide`)는 여기에
    /// 있는 것만 바꾼다.
    MergeItems {
        profiles: Option<ProfilesValue>,
        dictionary: Option<DictionaryValue>,
    },
    /// 프로필 하나의 본문 안 키를 정한다(`path`는 본문 기준: `llm.style`). 설정 화면 「프로필」(D-49)의 칸 하나다.
    SetProfileKey {
        id: String,
        path: KeyPath,
        value: Value,
    },
    /// 프로필 하나의 본문 안 키를 지운다. 비게 된 부모 맵도 지운다(「기본 따름」, 빈 추가 지시문).
    RemoveProfileKey {
        id: String,
        path: KeyPath,
    },
    /// 프로필 전용 단축키(`hotkey`)의 키·방식 중 준 것만 정한다. 규칙은 [`Change::SetHotkeyBinding`]과 같다.
    SetProfileHotkey {
        id: String,
        keys: Option<Value>,
        mode: Option<Value>,
    },
    /// 새 프로필을 목록 끝에 더한다. 같은 `id`가 있으면 오류다(복제·새로 만들기는 덮어쓰지 않는다).
    AddProfile(Entry),
    /// 프로필을 지운다. `default`가 이 프로필이면 같은 쓰기에서 `default`도 지운다(D-49). 이 기기의 단축키
    /// 덮어쓰기(`hotkeys.profiles.<id>`)는 지우지 않는다.
    RemoveProfile(String),
    /// 프로필을 한 칸 위(`up`)나 아래로 옮긴다. 끝에 있으면 그대로다. 앱 매칭은 목록 위에서부터 처음 맞는 것이다.
    MoveProfile {
        id: String,
        up: bool,
    },
    /// 프로필 몫의 `default`를 정한다. `None`이면 지운다.
    SetDefaultProfile(Option<String>),
    /// 프로필의 STT 모델을 카탈로그 모델로 정한다(D-49). `quant` 로 같은 모델을 쓰는 로컬 제공자(`type:
    /// transcribe_cpp`, `model_path` 없음, 모델 ID·양자화는 대소문자 무시)가 있으면 그 ID를, 없으면 기기 설정에
    /// `local-<모델 ID 소문자>`(겹치면 `-2`…)를 `quant` 와 `stt.default` 제공자의 `device`로 만들어 같은 쓰기에서
    /// 프로필의 `stt.provider`가 가리키게 한다. 쓰지 않게 된 제공자는 지우지 않는다.
    ///
    /// `quant` 는 부르는 쪽이 [`Settings::profile_model_quant`]로 정하고 그 모델에 있는지 카탈로그로 본 값이다.
    /// 검사한 양자화와 쓰는 양자화가 갈리지 않도록 값으로 싣는다(`None` 은 카탈로그 기본 양자화).
    SetProfileSttModel {
        id: String,
        model: String,
        quant: Option<String>,
    },
    /// 프로필 본문의 문자열 목록(`match.macos_bundle`·`match.window_title`)에 값 하나를 끝에 더한다. 같은 값이
    /// 이미 있으면 그대로다(`match.macos_bundle` 은 대소문자를 가리지 않고, 다른 목록은 같은 문자열만). 목록이 없으면
    /// 만든다. 쓰기 경로가 잠금 안에서 다시 읽은 목록에 얹으므로 그 사이 다른
    /// 프로세스가 더한 항목을 덮지 않는다.
    AddProfileListItem {
        id: String,
        path: KeyPath,
        value: String,
    },
    /// 프로필 본문의 문자열 목록에서 같은 값을 뺀다. 없으면 그대로다. 비게 된 목록과 비게 된 부모 맵(`match`)도
    /// 지운다.
    RemoveProfileListItem {
        id: String,
        path: KeyPath,
        value: String,
    },
    /// 사전 몫의 언어 문서(`language`, D-76) 안 키를 정한다(`path` 는 문서 기준: `primary`·`mixed`·`pack_dictionary`).
    /// 설정 화면 「받아쓰기 언어」·「섞어 쓰는 언어」의 칸 하나다. 문서의 다른 키(`hide` 등)는 그대로다.
    SetLanguageKey {
        path: KeyPath,
        value: Value,
    },
    /// 언어 문서 안 키를 지운다(내장 기본값 따름). 비게 된 부모 맵도 지운다.
    RemoveLanguageKey {
        path: KeyPath,
    },
    /// 팩 항목 하나를 끈다: `hide.vocabulary`·`hide.replacements` 에 자연 키를 끝에 더한다. 이미 있으면 그대로다. 사전 화면
    /// 「팩에서」 묶음의 「끄기」(D-76 「팩 항목과 사용자 항목 합치기」). 쓰기 경로가 다시 읽은 목록에 얹으므로 그 사이 다른
    /// 프로세스가 끈 항목을 덮지 않는다.
    HidePackItem {
        kind: PackItemKind,
        key: String,
    },
    /// 끈 팩 항목을 다시 켠다(`hide` 에서 뺀다). 「팩에 없음」 줄 지우기도 이것이다. 비게 된 목록과 `hide` 맵도 지운다.
    UnhidePackItem {
        kind: PackItemKind,
        key: String,
    },
    /// 파일로 가져온 언어 팩을 넣는다(`talkloft packs import`, D-76). 같은 `id` 가 있으면 그 자리에서 바꾸고 없으면 `id`
    /// 순 자리에 넣는다. 검증은 가져오기가 [`crate::packs::parse_pack`] 으로 이미 했다.
    PutLanguagePack(Box<LanguagePack>),
    /// 가져온 언어 팩을 지운다(`talkloft packs remove`, 「가져온 팩 지우기」). 없으면 오류다. 내장 팩은 지울 수 없다 — 같은
    /// `id` 의 내장 팩이 있으면 그 뒤로 그것을 쓴다.
    RemoveLanguagePack(String),
    /// 여럿을 차례로 얹는다. 하나라도 실패하면 값은 그대로다. 한 칸이 키 둘을 함께 바꿀 때 쓴다(프로필 정리 방식의
    /// 「기본 설정 따름」: `llm.chain`을 지우고 `llm.enabled`를 켠다).
    Batch(Vec<Change>),
}

/// 팩 항목의 종류: 용어와 치환 규칙. `hide` 의 두 목록 이름이다.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum PackItemKind {
    Vocabulary,
    Replacements,
}

impl PackItemKind {
    /// `hide` 안의 목록 이름.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Vocabulary => "vocabulary",
            Self::Replacements => "replacements",
        }
    }

    fn hide_path(self) -> KeyPath {
        KeyPath::root().key("hide").key(self.key())
    }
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
            Self::EditReplacement { from, entry } => f
                .debug_struct("EditReplacement")
                .field("from", from)
                .field("entry", entry)
                .finish(),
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
            Self::SetProfileKey { id, path, value } => f
                .debug_struct("SetProfileKey")
                .field("id", id)
                .field("path", path)
                .field("value", &RedactedValue(value))
                .finish(),
            Self::RemoveProfileKey { id, path } => f
                .debug_struct("RemoveProfileKey")
                .field("id", id)
                .field("path", path)
                .finish(),
            Self::SetProfileHotkey { id, keys, mode } => f
                .debug_struct("SetProfileHotkey")
                .field("id", id)
                .field("keys", &keys.as_ref().map(RedactedValue))
                .field("mode", &mode.as_ref().map(RedactedValue))
                .finish(),
            Self::AddProfile(entry) => f.debug_tuple("AddProfile").field(entry).finish(),
            Self::RemoveProfile(id) => f.debug_tuple("RemoveProfile").field(id).finish(),
            Self::MoveProfile { id, up } => f
                .debug_struct("MoveProfile")
                .field("id", id)
                .field("up", up)
                .finish(),
            Self::SetDefaultProfile(id) => f.debug_tuple("SetDefaultProfile").field(id).finish(),
            Self::SetProfileSttModel { id, model, quant } => f
                .debug_struct("SetProfileSttModel")
                .field("id", id)
                .field("model", model)
                .field("quant", quant)
                .finish(),
            Self::AddProfileListItem { id, path, value } => f
                .debug_struct("AddProfileListItem")
                .field("id", id)
                .field("path", path)
                .field("value", &Redacted(value))
                .finish(),
            Self::RemoveProfileListItem { id, path, value } => f
                .debug_struct("RemoveProfileListItem")
                .field("id", id)
                .field("path", path)
                .field("value", &Redacted(value))
                .finish(),
            Self::SetLanguageKey { path, value } => f
                .debug_struct("SetLanguageKey")
                .field("path", path)
                .field("value", &RedactedValue(value))
                .finish(),
            Self::RemoveLanguageKey { path } => f
                .debug_struct("RemoveLanguageKey")
                .field("path", path)
                .finish(),
            // 용어·치환 `match` 는 자연 키라 보인다(`AddTerm`·`RemoveReplacement` 와 같다).
            Self::HidePackItem { kind, key } => f
                .debug_struct("HidePackItem")
                .field("kind", kind)
                .field("key", key)
                .finish(),
            Self::UnhidePackItem { kind, key } => f
                .debug_struct("UnhidePackItem")
                .field("kind", kind)
                .field("key", key)
                .finish(),
            Self::PutLanguagePack(pack) => f
                .debug_struct("PutLanguagePack")
                .field("id", &pack.id)
                .field("revision", &pack.revision)
                .finish_non_exhaustive(),
            Self::RemoveLanguagePack(id) => f.debug_tuple("RemoveLanguagePack").field(id).finish(),
            Self::Batch(changes) => f.debug_tuple("Batch").field(changes).finish(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error("`{path}`: 기기 설정의 키 경로가 아닙니다(맵 키로만 이루어져야 합니다)")]
    NotAKey { path: KeyPath },
    #[error("`{path}`: 맵이 아닌 값 아래에는 키를 둘 수 없습니다")]
    NotAMap { path: KeyPath },
    /// 고치려는 프로필이 없다(다른 곳에서 지웠을 수 있다). 프로필 `id`는 싣지 않는다 — 설정 DB 진단과 같이 자연 키를
    /// 오류 문구에 옮기지 않는다(config.md 「검증과 오류 위치」).
    #[error("수정하려는 프로필이 없습니다(다른 곳에서 삭제했을 수 있습니다)")]
    NoProfile,
    #[error("같은 `id`의 프로필이 이미 있습니다")]
    ProfileExists,
    /// 고치려는 치환 규칙이 없다(다른 곳에서 지웠을 수 있다). `match` 는 싣지 않는다(프로필 `id` 와 같은 까닭).
    #[error("수정하려는 치환 규칙이 없습니다(다른 곳에서 삭제했을 수 있습니다)")]
    NoReplacement,
    #[error("같은 `match`의 치환 규칙이 이미 있습니다")]
    ReplacementExists,
    #[error("`{path}`: 목록이 아닌 값에는 항목을 더하거나 뺄 수 없습니다")]
    NotAList { path: KeyPath },
    /// 지우려는 가져온 언어 팩이 없다(다른 곳에서 지웠거나 내장 팩이다).
    #[error("언어 팩 `{0}`은 가져온 팩이 아닙니다(내장 팩은 삭제할 수 없습니다)")]
    NoLanguagePack(String),
}

impl Change {
    /// 이 바꿀 것이 본문을 저장하는 프로필. 가져오기·되돌리기(`ReplaceParts`·`MergeItems`)는 받은 값을 그대로 두고,
    /// `Batch` 는 안의 하나하나가 따로 답한다.
    fn saved_profile(&self) -> Option<&str> {
        match self {
            Self::SetProfileKey { id, .. }
            | Self::RemoveProfileKey { id, .. }
            | Self::SetProfileHotkey { id, .. }
            | Self::SetProfileSttModel { id, .. }
            | Self::AddProfileListItem { id, .. }
            | Self::RemoveProfileListItem { id, .. } => Some(id),
            Self::AddProfile(entry) => Some(&entry.key),
            _ => None,
        }
    }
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
            Change::EditReplacement { from, entry } => {
                let items = &mut self.dictionary.replacements;
                let index = items
                    .iter()
                    .position(|e| e.key == *from)
                    .ok_or(EditError::NoReplacement)?;
                if entry.key != *from && items.iter().any(|e| e.key == entry.key) {
                    return Err(EditError::ReplacementExists);
                }
                items[index] = entry.clone();
            }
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
                    // 언어 문서(D-76)는 프로필 문서처럼 파일에 있는 키만 바꾼다.
                    for (key, value) in &dictionary.language {
                        self.dictionary.language.insert(key.clone(), value.clone());
                    }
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
            Change::SetProfileKey { id, path, value } => {
                let body = self.profile_body(id)?;
                let mut next = body.clone();
                set_key(&mut next, path, value.clone())?;
                *body = next;
            }
            Change::RemoveProfileKey { id, path } => {
                let body = self.profile_body(id)?;
                remove_key(body, path)?;
            }
            Change::SetProfileHotkey { id, keys, mode } => {
                let body = self.profile_body(id)?;
                let mut next = body.clone();
                set_binding(
                    &mut next,
                    &KeyPath::root().key("hotkey"),
                    keys.as_ref(),
                    mode.as_ref(),
                )?;
                *body = next;
            }
            Change::AddProfile(entry) => {
                if self.profiles.items.iter().any(|e| e.key == entry.key) {
                    return Err(EditError::ProfileExists);
                }
                self.profiles.items.push(entry.clone());
            }
            Change::RemoveProfile(id) => {
                let index = self.profile_index(id)?;
                self.profiles.items.remove(index);
                if self
                    .profiles
                    .document
                    .get("default")
                    .and_then(Value::as_str)
                    == Some(id)
                {
                    self.profiles.document.remove("default");
                }
            }
            Change::MoveProfile { id, up } => {
                let index = self.profile_index(id)?;
                let to = if *up {
                    index.checked_sub(1)
                } else {
                    Some(index + 1).filter(|&to| to < self.profiles.items.len())
                };
                if let Some(to) = to {
                    self.profiles.items.swap(index, to);
                }
            }
            Change::SetDefaultProfile(id) => match id {
                Some(id) => {
                    self.profiles
                        .document
                        .insert("default".into(), Value::String(id.clone()));
                }
                None => {
                    self.profiles.document.remove("default");
                }
            },
            Change::SetProfileSttModel { id, model, quant } => {
                self.set_profile_stt_model(id, model, quant.as_deref())?
            }
            Change::AddProfileListItem { id, path, value } => {
                let body = self.profile_body(id)?;
                let current = list_at(body, path)?;
                // 번들 ID 는 대소문자를 가리지 않는다(config.md 「profiles.yaml」, 설정 화면의 중복 거부와 같다). 창 제목
                // 정규식 등 다른 목록은 대소문자가 뜻을 바꾸므로 같은 문자열만 같은 값이다.
                let ignore_case = *path == KeyPath::parse("match.macos_bundle");
                let same = |item: &Value| {
                    item.as_str().is_some_and(|item| {
                        if ignore_case {
                            item.eq_ignore_ascii_case(value)
                        } else {
                            item == value
                        }
                    })
                };
                if !current.iter().any(same) {
                    let mut items = current.to_vec();
                    items.push(Value::String(value.clone()));
                    let mut next = body.clone();
                    set_key(&mut next, path, Value::Array(items))?;
                    *body = next;
                }
            }
            Change::RemoveProfileListItem { id, path, value } => {
                let body = self.profile_body(id)?;
                let mut items = list_at(body, path)?.to_vec();
                let before = items.len();
                items.retain(|item| item.as_str() != Some(value));
                if items.len() != before {
                    if items.is_empty() {
                        remove_key(body, path)?;
                    } else {
                        set_key(body, path, Value::Array(items))?;
                    }
                }
            }
            Change::SetLanguageKey { path, value } => {
                let mut next = self.dictionary.language.clone();
                set_key(&mut next, path, value.clone())?;
                self.dictionary.language = next;
            }
            Change::RemoveLanguageKey { path } => {
                remove_key(&mut self.dictionary.language, path)?;
            }
            Change::HidePackItem { kind, key } => {
                let path = kind.hide_path();
                let current = list_at(&self.dictionary.language, &path)?;
                if !current.iter().any(|item| item.as_str() == Some(key)) {
                    let mut items = current.to_vec();
                    items.push(Value::String(key.clone()));
                    let mut next = self.dictionary.language.clone();
                    set_key(&mut next, &path, Value::Array(items))?;
                    self.dictionary.language = next;
                }
            }
            Change::UnhidePackItem { kind, key } => {
                let path = kind.hide_path();
                let language = &mut self.dictionary.language;
                let mut items = list_at(language, &path)?.to_vec();
                let before = items.len();
                items.retain(|item| item.as_str() != Some(key));
                if items.len() != before {
                    if items.is_empty() {
                        remove_key(language, &path)?;
                    } else {
                        set_key(language, &path, Value::Array(items))?;
                    }
                }
            }
            Change::PutLanguagePack(pack) => {
                let packs = &mut self.language_packs;
                match packs.iter_mut().find(|p| p.id == pack.id) {
                    Some(slot) => *slot = (**pack).clone(),
                    None => {
                        let at = packs.partition_point(|p| p.id < pack.id);
                        packs.insert(at, (**pack).clone());
                    }
                }
            }
            Change::RemoveLanguagePack(id) => {
                let before = self.language_packs.len();
                self.language_packs.retain(|p| p.id != *id);
                if self.language_packs.len() == before {
                    return Err(EditError::NoLanguagePack(id.clone()));
                }
            }
            Change::Batch(changes) => {
                let mut next = self.clone();
                for change in changes {
                    next.apply(change)?;
                }
                *self = next;
            }
        }
        if let Some(id) = change.saved_profile() {
            normalize_profile(self.profile_body(id)?);
        }
        Ok(())
    }

    fn profile_index(&self, id: &str) -> Result<usize, EditError> {
        self.profiles
            .items
            .iter()
            .position(|e| e.key == id)
            .ok_or(EditError::NoProfile)
    }

    fn profile_body(&mut self, id: &str) -> Result<&mut Document, EditError> {
        let index = self.profile_index(id)?;
        Ok(&mut self.profiles.items[index].body)
    }

    /// 프로필이 새로 고른 카탈로그 모델에 쓸 양자화([`Change::SetProfileSttModel`]). `stt.default` 제공자가 카탈로그
    /// 모델(`model_path` 없음)이고 `quant`를 적었으면 그 값, 아니면 `None`(카탈로그 기본 양자화)이다. 파일로 쓰는
    /// 제공자의 `quant`는 그 파일의 것이라 다른 카탈로그 모델에 옮기지 않는다.
    pub fn profile_model_quant(&self) -> Option<String> {
        let default = self.stt_default();
        let base = self
            .config
            .get("stt")
            .and_then(|stt| stt.get("providers"))
            .and_then(|p| p.get(&default))
            .and_then(Value::as_object)?;
        // `model_path: null` 은 파싱된 설정에서 없음이다(카탈로그 제공자). 값이 있을 때만 파일 제공자로 본다.
        if base.get("model_path").is_some_and(|path| !path.is_null()) {
            return None;
        }
        base.get("quant").and_then(Value::as_str).map(str::to_owned)
    }

    fn set_profile_stt_model(
        &mut self,
        id: &str,
        model: &str,
        quant: Option<&str>,
    ) -> Result<(), EditError> {
        let index = self.profile_index(id)?;
        let default = self.stt_default();
        let providers = self
            .config
            .get("stt")
            .and_then(|stt| stt.get("providers"))
            .and_then(Value::as_object);
        let base = providers
            .and_then(|p| p.get(&default))
            .and_then(Value::as_object);
        let same_quant = |other: Option<&str>| match (quant, other) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            (None, None) => true,
            _ => false,
        };
        let serves = |definition: &Value| {
            let field = |name: &str| definition.get(name).and_then(Value::as_str);
            field("type") == Some("transcribe_cpp")
                // `model_path: null` 은 없음이다(파싱된 설정과 같다, `profile_model_quant`).
                && definition.get("model_path").is_none_or(Value::is_null)
                && field("model").is_some_and(|m| m.eq_ignore_ascii_case(model))
                && same_quant(field("quant"))
        };
        // `stt.default` 제공자가 맞으면 그것을 먼저 쓴다(모델을 바꿔 올리지 않는다). 나머지는 저장 순서다.
        let found = providers.and_then(|p| {
            p.get(&default)
                .filter(|d| serves(d))
                .map(|_| default.clone())
                .or_else(|| {
                    p.iter()
                        .find(|(_, definition)| serves(definition))
                        .map(|(key, _)| key.clone())
                })
        });
        let mut next = self.clone();
        let provider = match found {
            Some(provider) => provider,
            None => {
                let stem = format!("local-{}", model.to_lowercase());
                let taken = |name: &str| providers.is_some_and(|p| p.contains_key(name));
                let provider = std::iter::once(stem.clone())
                    .chain((2..).map(|n| format!("{stem}-{n}")))
                    .find(|name| !taken(name))
                    .expect("끝없는 후보 중 하나는 비어 있다");
                let mut definition = Map::new();
                definition.insert("type".into(), Value::String("transcribe_cpp".into()));
                definition.insert("model".into(), Value::String(model.to_owned()));
                if let Some(quant) = quant {
                    definition.insert("quant".into(), Value::String(quant.to_owned()));
                }
                if let Some(device) = base.and_then(|b| b.get("device")) {
                    definition.insert("device".into(), device.clone());
                }
                let path = KeyPath::root()
                    .key("stt")
                    .key("providers")
                    .key(provider.as_str());
                set_key(&mut next.config, &path, Value::Object(definition))?;
                provider
            }
        };
        set_key(
            &mut next.profiles.items[index].body,
            &KeyPath::root().key("stt").key("provider"),
            Value::String(provider),
        )?;
        *self = next;
        Ok(())
    }

    /// 기본 STT 제공자 ID. 저장된 값이 없으면 앱 기본값(`local`)이다. 읽을 때 채우는 값과 같은 것을 본다.
    fn stt_default(&self) -> String {
        match self.config.get("stt").and_then(|stt| stt.get("default")) {
            Some(Value::String(id)) => id.clone(),
            _ => SttConfig::default().default,
        }
    }

    fn set_hotkey_binding(
        &mut self,
        path: &KeyPath,
        keys: Option<&Value>,
        mode: Option<&Value>,
    ) -> Result<(), EditError> {
        let mut next = self.config.clone();
        set_binding(&mut next, path, keys, mode)?;
        self.config = next;
        Ok(())
    }

    fn set_stt_model(&mut self, model: &SttModel) -> Result<(), EditError> {
        let default = self.stt_default();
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

/// 프로필 본문의 옛 값을 새 값으로 바꾼다: `output.mode` 의 `preview_on_change` → `preview`. 읽을 때는 별칭으로
/// 해석하므로 사용자가 그 프로필을 저장하거나 내보낼 때만 부른다(D-27).
pub(super) fn normalize_profile(body: &mut Document) {
    if let Some(mode) = body.get_mut("output").and_then(|o| o.get_mut("mode"))
        && mode == "preview_on_change"
    {
        *mode = Value::String("preview".into());
    }
}

/// 단축키 바인딩 자리(`path`)의 키·방식 중 준 것만 정한다([`Change::SetHotkeyBinding`]). 실패하면 `document`가
/// 반쯤 바뀌어 있을 수 있으므로 부르는 쪽은 사본에 부른다.
fn set_binding(
    document: &mut Document,
    path: &KeyPath,
    keys: Option<&Value>,
    mode: Option<&Value>,
) -> Result<(), EditError> {
    let names = self::keys(path)?;
    let (last, parents) = names.split_last().expect("빈 경로는 keys 가 거른다");
    // 부모가 하나라도 없거나 맵이 아니면 저장된 바인딩도 없다. 거기서 멈추지 않으면 루트의 같은 이름 키를 읽는다.
    let current = parents
        .iter()
        .try_fold(&*document, |map, key| map.get(*key)?.as_object())
        .and_then(|map| map.get(*last))
        .cloned();
    if let Some(Value::Object(_)) = current {
        if let Some(keys) = keys {
            set_key(document, &path.key("keys"), keys.clone())?;
        }
        if let Some(mode) = mode {
            set_key(document, &path.key("mode"), mode.clone())?;
        }
        return Ok(());
    }
    let mut binding = Map::new();
    match (keys, &current) {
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
    set_key(document, path, Value::Object(binding))
}

/// `path`의 목록. 키가 없거나 `null`이면 빈 목록이고, 목록이 아니면 오류다.
fn list_at<'a>(document: &'a Document, path: &KeyPath) -> Result<&'a [Value], EditError> {
    let names = keys(path)?;
    let (last, parents) = names.split_last().expect("빈 경로는 keys 가 거른다");
    let found = parents
        .iter()
        .try_fold(document, |map, key| map.get(*key)?.as_object())
        .and_then(|map| map.get(*last));
    match found {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(items)) => Ok(items),
        Some(_) => Err(EditError::NotAList { path: path.clone() }),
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
