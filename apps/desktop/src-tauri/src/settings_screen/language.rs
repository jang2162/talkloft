//! 받아쓰기 언어 팩의 화면 값과 칸(D-76 작업 C): 기본 설정 「입력」의 받아쓰기 언어·섞어 쓰는 언어·언어 자동 감지, 사전
//! 화면의 「팩에서」 묶음(끄기·복사·「덮어씀」·「팩 값이 바뀜」·「팩에 없음」), 첫 열기 알림(`changelog`).
//!
//! 칸은 언어 문서(`language`)의 고친 키만 바꾼다(`Change::SetLanguageKey`·`HidePackItem` …). 쓰기 경로가 잠금 안에서 다시 읽은
//! 문서에 얹으므로 동기화로 받은 `hide` 를 덮지 않는다. 내장 기본값(`ko` + `[en]`)과 같은 값은 키를 지운다 — 사용자가 정한
//! 것만 저장한다(config.md 「기본 설정」).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use specta::Type;
use talkloft_config::packs::view::{self, PackEntry, PackItemState};
use talkloft_config::packs::{self, DEFAULT_MIXED, DEFAULT_PRIMARY, MAX_MIXED, PackSource};
use talkloft_config::settings::{Change, Entry, PackItemKind};
use talkloft_config::{ConfigSet, KeyPath};
use talkloft_runtime::settings::pack_notice::{PackNotice, PackState};
use talkloft_runtime::settings::{Edit, LoadedSettings};

use super::{FieldError, FieldErrorCode, Origin, ReplacementView, origin, stored_at};

/// 팩 표시 이름 셋. 화면 언어로 `ko`·`en` 을 고르고, `native` 는 그 언어의 이름이다(D-76 「언어 팩은 받아쓰기 결과 언어의
/// 것이다」 — 화면 언어가 팩에 닿는 곳은 이것 하나).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PackNameView {
    pub ko: String,
    pub en: String,
    pub native: String,
}

impl From<&packs::PackName> for PackNameView {
    fn from(name: &packs::PackName) -> Self {
        Self {
            ko: name.ko.clone(),
            en: name.en.clone(),
            native: name.native.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PackOrigin {
    /// 앱 내장(저장소 `packs/`).
    Bundled,
    /// 파일로 가져온 팩(`talkloft packs import`). 화면은 「가져온 팩」으로 늘 표시한다(D-76 「안전」).
    Imported,
}

/// 화면에 보일 출처. `PackSource::File`(가져오지 않고 한 실행에만 쓴 팩 파일, `prompt show --pack`·`eval --pack`)은 앱의
/// 설정에서 나오지 않는다 — 화면 값은 `packs::find` 가 고른 팩(내장·가져온)만 싣는다. 그래도 `match` 를 닫아야 해서, 사람이
/// 그 팩을 「가져온 팩」으로 착각해 지우기 단추를 누르지 않게 지우기가 없는 쪽(`Bundled`)에 둔다.
fn pack_origin(source: PackSource) -> PackOrigin {
    match source {
        PackSource::Imported => PackOrigin::Imported,
        PackSource::Bundled => PackOrigin::Bundled,
        PackSource::File => {
            debug_assert!(
                false,
                "a pack file used for one run never reaches the settings screen"
            );
            PackOrigin::Bundled
        }
    }
}

/// 받아쓰기 언어 칸에서 고를 수 있는 팩 하나.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PackChoiceView {
    pub id: String,
    pub revision: u32,
    pub name: PackNameView,
    /// `status: experimental`.
    pub experimental: bool,
    pub origin: PackOrigin,
    /// 섞어 쓸 수 있는 언어(팩의 혼용 칸).
    pub mixed: Vec<String>,
    /// 가져온 팩이 같은 `id` 의 내장 팩을 가리는데 내장 쪽 판이 더 크면 그 판(「앱에 더 새 판(rev N)이 있다」).
    pub newer_bundled: Option<u32>,
    /// 가져온 팩이 같은 `id` 의 내장 팩 대신 쓰인다.
    pub shadows_bundled: bool,
    pub license: String,
}

/// 기본 설정 「입력」 탭의 받아쓰기 언어 묶음.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct DictationLanguageView {
    /// 사전 몫이 고른 주 언어 팩 `id`.
    pub primary: String,
    /// 고른 섞어 쓰는 언어, 고른 순서.
    pub mixed: Vec<String>,
    /// 언어 문서에 `primary`·`mixed` 중 하나라도 저장돼 있다.
    pub origin: Origin,
    /// 이 기기에서 고를 수 있는 팩(`id` 순).
    pub packs: Vec<PackChoiceView>,
    /// `stt.language: null`(STT 자동 감지)로 저장돼 있다.
    pub auto_detect: bool,
    /// `stt.language` 가 코드로 저장돼 있으면 그 코드(팩을 따르지 않고 고정). 가져오기로 넣은 값이다.
    pub stt_fixed: Option<String>,
    /// `stt.language` 가 저장돼 있다(자동 감지든 고정이든).
    pub stt_origin: Origin,
    /// 섞어 쓰는 언어 상한(2).
    pub max_mixed: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PackItemKindView {
    Vocabulary,
    Replacements,
}

impl From<PackItemKind> for PackItemKindView {
    fn from(kind: PackItemKind) -> Self {
        match kind {
            PackItemKind::Vocabulary => Self::Vocabulary,
            PackItemKind::Replacements => Self::Replacements,
        }
    }
}

impl From<PackItemKindView> for PackItemKind {
    fn from(kind: PackItemKindView) -> Self {
        match kind {
            PackItemKindView::Vocabulary => Self::Vocabulary,
            PackItemKindView::Replacements => Self::Replacements,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PackItemStateView {
    Active,
    Hidden,
    Overridden,
    DictionaryOff,
}

/// 「팩에서」 묶음의 항목 하나.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PackItemView {
    pub kind: PackItemKindView,
    pub key: String,
    /// 혼용 칸이면 그 언어 코드.
    pub mixed: Option<String>,
    /// 치환 규칙이면 그 값.
    pub replacement: Option<ReplacementView>,
    pub state: PackItemStateView,
    /// 「내 사전이 덮어씀」 항목의 사용자 값이 팩 값과 다르다.
    pub user_differs: bool,
    /// `hide` 에도 있다.
    pub hidden: bool,
    /// 「팩 값이 바뀜」: 팩 판이 바뀌며 이 항목의 팩 값이 달라졌고 사용자가 같은 키를 덮어쓰고 있다. 사람이 「그대로 두기」나
    /// 「내 항목 지우기」로 치울 때까지 남는다. 화면 값은 상태 파일을 읽지 않아 거짓이고 명령이 [`mark_pack_changed`] 로 채운다.
    pub pack_changed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct MissingHideView {
    pub kind: PackItemKindView,
    pub key: String,
}

/// 사전 화면의 「<팩> 팩에서」 묶음.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PackDictionaryView {
    pub pack_id: String,
    pub revision: u32,
    pub name: PackNameView,
    pub origin: PackOrigin,
    pub experimental: bool,
    pub mixed: Vec<String>,
    /// `pack_dictionary`. 거짓이면 팩의 용어·치환을 하나도 쓰지 않는다.
    pub pack_dictionary: bool,
    pub items: Vec<PackItemView>,
    /// 「팩에 없음」: 끈 키 중 이 기기의 어느 팩에도 없는 것. 사람이 지운다.
    pub missing: Vec<MissingHideView>,
}

fn replacement_view(rule: &talkloft_config::Replacement) -> ReplacementView {
    ReplacementView {
        pattern: rule.pattern.clone(),
        to: rule.to.clone(),
        regex: rule.regex,
        particles: rule.particles,
    }
}

pub fn dictation_view(loaded: &LoadedSettings) -> DictationLanguageView {
    let set = &loaded.set;
    let stored_language = &loaded.settings.dictionary.language;
    let stt = stored_at(&loaded.settings.config, "stt.language");
    let mut packs: Vec<PackChoiceView> = packs::available(&set.language_packs)
        .into_iter()
        .map(|(pack, source)| {
            let bundled = packs::bundled_pack(&pack.id);
            let imported = source == PackSource::Imported;
            PackChoiceView {
                id: pack.id.clone(),
                revision: pack.revision,
                name: (&pack.name).into(),
                experimental: pack.status == packs::PackStatus::Experimental,
                origin: pack_origin(source),
                mixed: pack.mixed.keys().cloned().collect(),
                newer_bundled: bundled
                    .filter(|b| imported && b.revision > pack.revision)
                    .map(|b| b.revision),
                shadows_bundled: imported && bundled.is_some(),
                license: pack.license.clone(),
            }
        })
        .collect();
    // 안정 팩을 먼저 보인다(그 안에서는 `id` 순). `id` 순 그대로면 실험 팩 「영어」가 기본 「한국어」 위에 와 먼저
    // 고르라는 것처럼 보인다. 정렬은 안정 정렬이라 같은 상태끼리는 `available` 의 순서다.
    packs.sort_by_key(|pack| pack.experimental);
    DictationLanguageView {
        primary: set.dictionary.language.primary.clone(),
        mixed: set.dictionary.language.mixed.clone(),
        origin: origin(
            stored_language.contains_key("primary") || stored_language.contains_key("mixed"),
        ),
        packs,
        auto_detect: matches!(stt, Some(Value::Null)),
        stt_fixed: stt.and_then(Value::as_str).map(str::to_owned),
        stt_origin: origin(stt.is_some()),
        max_mixed: MAX_MIXED as u32,
    }
}

pub fn pack_dictionary_view(set: &ConfigSet) -> Option<PackDictionaryView> {
    let group = view::pack_group(set)?;
    Some(PackDictionaryView {
        pack_id: group.pack_id,
        revision: group.revision,
        name: (&group.name).into(),
        origin: pack_origin(group.source),
        experimental: group.status == packs::PackStatus::Experimental,
        mixed: group.mixed,
        pack_dictionary: group.pack_dictionary,
        items: group
            .items
            .into_iter()
            .map(|item| PackItemView {
                kind: item.kind.into(),
                key: item.key,
                mixed: item.mixed,
                replacement: item.replacement.as_ref().map(replacement_view),
                state: match item.state {
                    PackItemState::Active => PackItemStateView::Active,
                    PackItemState::Hidden => PackItemStateView::Hidden,
                    PackItemState::Overridden => PackItemStateView::Overridden,
                    PackItemState::DictionaryOff => PackItemStateView::DictionaryOff,
                },
                user_differs: item.user_differs,
                hidden: item.hidden,
                pack_changed: false,
            })
            .collect(),
        missing: group
            .missing
            .into_iter()
            .map(|m| MissingHideView {
                kind: m.kind.into(),
                key: m.key,
            })
            .collect(),
    })
}

/// 「팩 값이 바뀜」을 상태 파일로 채운다. 덮어쓴 항목만 표시한다 — 덮어쓰지 않은 항목은 팩의 새 값을 그대로 쓰고 있다.
pub fn mark_pack_changed(view: &mut Option<PackDictionaryView>, state: &PackState) {
    let Some(view) = view else { return };
    let changed = talkloft_runtime::settings::pack_notice::changed(state, &view.pack_id);
    for item in &mut view.items {
        item.pack_changed = item.state == PackItemStateView::Overridden
            && changed.contains(&(item.kind.into(), item.key.clone()));
    }
}

/// 첫 열기 알림 한 줄의 판 기록.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ChangelogLine {
    pub revision: u32,
    pub note: String,
}

/// 첫 열기 알림(D-76 「팩 갱신 때 사용자가 고친 것 지키기」): 「한국어 팩 rev 1 → rev 2」와 그 사이 `changelog`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PackNoticeView {
    pub pack_id: String,
    pub name: PackNameView,
    pub from_revision: u32,
    pub from_origin: PackOrigin,
    pub to_revision: u32,
    pub to_origin: PackOrigin,
    pub changelog: Vec<ChangelogLine>,
    /// 값이 달라진 팩 항목 중 내 사전이 덮어쓴 것의 수(사전 화면의 「팩 값이 바뀜」 수와 같다).
    pub changed: u32,
}

impl From<&PackNotice> for PackNoticeView {
    fn from(notice: &PackNotice) -> Self {
        Self {
            pack_id: notice.pack_id.clone(),
            name: (&notice.name).into(),
            from_revision: notice.from_revision,
            from_origin: pack_origin(notice.from_source),
            to_revision: notice.to_revision,
            to_origin: pack_origin(notice.to_source),
            changelog: notice
                .changelog
                .iter()
                .map(|line| ChangelogLine {
                    revision: line.revision,
                    note: line.note.clone(),
                })
                .collect(),
            changed: notice.changed as u32,
        }
    }
}

// --- 칸 ------------------------------------------------------------------------------------

fn language_key(name: &str) -> KeyPath {
    KeyPath::root().key(name)
}

fn refuse(path: &str, code: FieldErrorCode) -> Vec<FieldError> {
    vec![FieldError::coded("dictionary", path, code)]
}

/// 고른 섞어 쓰는 언어를 저장할 바꿀 것. 내장 기본값과 같으면 키를 지운다.
fn mixed_change(mixed: &[String]) -> Change {
    if mixed.iter().map(String::as_str).eq(DEFAULT_MIXED) {
        Change::RemoveLanguageKey {
            path: language_key("mixed"),
        }
    } else {
        Change::SetLanguageKey {
            path: language_key("mixed"),
            value: json!(mixed),
        }
    }
}

/// 「받아쓰기 언어」: 주 언어 팩을 고른다. 지금 섞어 쓰는 언어 중 새 팩에 없는 것은 같은 쓰기에서 뺀다 — 그대로 두면 검증이
/// 거부해 팩을 바꿀 수 없다.
pub fn set_primary(set: &ConfigSet, id: &str) -> Result<Change, Vec<FieldError>> {
    let Some((pack, _)) = packs::find(&set.language_packs, id) else {
        return Err(refuse(
            "language.primary",
            FieldErrorCode::PackNotHere { id: id.to_owned() },
        ));
    };
    let primary = if id == DEFAULT_PRIMARY {
        Change::RemoveLanguageKey {
            path: language_key("primary"),
        }
    } else {
        Change::SetLanguageKey {
            path: language_key("primary"),
            value: json!(id),
        }
    };
    let mixed: Vec<String> = set
        .dictionary
        .language
        .mixed
        .iter()
        .filter(|code| pack.mixed.contains_key(*code))
        .cloned()
        .collect();
    Ok(Change::Batch(vec![primary, mixed_change(&mixed)]))
}

/// 「섞어 쓰는 언어」: 고른 것 전부(고른 순서).
pub fn set_mixed(set: &ConfigSet, codes: &[String]) -> Result<Change, Vec<FieldError>> {
    if codes.len() > MAX_MIXED {
        return Err(refuse("language.mixed", FieldErrorCode::TooManyMixed));
    }
    let primary = &set.dictionary.language.primary;
    let pack = packs::find(&set.language_packs, primary).map(|(p, _)| p);
    let mut chosen: Vec<String> = Vec::new();
    for code in codes {
        if pack.is_some_and(|p| !p.mixed.contains_key(code)) {
            return Err(refuse(
                "language.mixed",
                FieldErrorCode::MixedNotInPack {
                    value: code.clone(),
                },
            ));
        }
        if !chosen.contains(code) {
            chosen.push(code.clone());
        }
    }
    Ok(mixed_change(&chosen))
}

/// 「언어 자동 감지(STT)」: 켜면 `stt.language: null`, 끄면 키를 지워 주 언어 팩을 따른다(D-76 「`stt.language` 와의
/// 관계」).
pub fn set_auto_detect(on: bool) -> Change {
    let path = KeyPath::parse("stt.language");
    if on {
        Change::SetKey {
            path,
            value: Value::Null,
        }
    } else {
        Change::RemoveKey { path }
    }
}

/// 「팩 사전 쓰기」: 끄면 `pack_dictionary: false`, 켜면 키를 지운다(기본값 참).
pub fn set_pack_dictionary(on: bool) -> Change {
    let path = language_key("pack_dictionary");
    if on {
        Change::RemoveLanguageKey { path }
    } else {
        Change::SetLanguageKey {
            path,
            value: Value::Bool(false),
        }
    }
}

/// 「내 사전으로 복사」: 사전 몫이 고른 팩의 그 항목을 같은 키의 사용자 항목으로 더한다. 치환 규칙은 팩 값 그대로 쓰되
/// 기본값(`regex: false`·`particles: true`)은 적지 않는다(설정 화면의 치환 칸과 같다).
pub fn copy_item(
    set: &ConfigSet,
    kind: PackItemKind,
    key: &str,
) -> Result<Change, Vec<FieldError>> {
    let gone = || refuse(kind.key(), FieldErrorCode::PackItemGone);
    let (pack, _) =
        packs::find(&set.language_packs, &set.dictionary.language.primary).ok_or_else(gone)?;
    match view::pack_item(pack, kind, key).ok_or_else(gone)? {
        PackEntry::Term(term) => Ok(Change::AddTerm(term.to_owned())),
        PackEntry::Replacement(rule) => {
            let mut body = Map::new();
            body.insert("to".into(), json!(rule.to));
            if rule.regex {
                body.insert("regex".into(), json!(true));
            }
            if !rule.particles {
                body.insert("particles".into(), json!(false));
            }
            Ok(Change::PutReplacement(Entry {
                key: rule.pattern.clone(),
                body,
            }))
        }
    }
}

/// 바꿀 것을 지날 쓰기 경로. 가져온 팩 지우기는 본문이 사라지므로 변경 기록(출처 `import`)을 남겨 되돌릴 수 있게 한다 — 화면의
/// 다른 칸은 그 자리에서 다시 고칠 수 있어 남기지 않는다(config.md 「쓰기 경로」).
pub fn edit_for(change: Change) -> Edit {
    match change {
        Change::RemoveLanguagePack(_) => Edit::Import(change),
        other => Edit::Screen(other),
    }
}
