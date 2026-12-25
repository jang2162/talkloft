//! 가져온 언어 팩의 쓰기 경로와 판 알림(D-76 작업 C, docs/guides/design/language-packs.md 「가져온 팩」).

use std::path::{Path, PathBuf};

use serde_json::json;
use talkloft_config::KeyPath;
use talkloft_config::packs::{self, ChangelogEntry, LanguagePack, PackSource};
use talkloft_config::settings::PackItemKind;
use talkloft_store::SettingsStore;

use super::pack_notice::{self, PackState};
use super::*;

const PLATFORM: Platform = Platform::MacOs;

fn device() -> DeviceId {
    "01JAAAAAAAAAAAAAAAAAAAAAAA".parse().unwrap()
}

fn temp() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = SettingsStore::path_in(dir.path());
    (dir, path)
}

fn open(path: &Path) -> Opened {
    SettingsDb::open(path, PLATFORM, device()).unwrap()
}

/// 내장 한국어 팩을 고친 판(같은 `id` 의 가져온 팩). `리액트` 의 `to` 를 바꾸고 `revision` 을 올린다.
fn ko(revision: u32, react: &str) -> LanguagePack {
    let mut pack = packs::bundled_pack("ko").unwrap().clone();
    pack.revision = revision;
    pack.changelog.push(ChangelogEntry {
        revision,
        note: format!("rev {revision}"),
    });
    let rule = pack
        .mixed
        .get_mut("en")
        .unwrap()
        .dictionary
        .replacements
        .iter_mut()
        .find(|r| r.pattern == "리액트")
        .unwrap();
    rule.to = react.to_owned();
    pack
}

fn react_to(loaded: &LoadedSettings) -> String {
    loaded
        .set
        .resolve_language(None)
        .dictionary
        .replacements
        .iter()
        .find(|r| r.pattern == "리액트")
        .unwrap()
        .to
        .clone()
}

#[test]
fn importing_and_removing_a_pack_are_recorded_and_undoable() {
    let (_dir, path) = temp();
    let mut opened = open(&path);
    let db = &mut opened.db;

    let imported = db
        .write(Edit::Import(Change::PutLanguagePack(Box::new(ko(
            2, "React.js",
        )))))
        .unwrap();
    let record = imported.change.unwrap();
    assert_eq!(record.source, SettingsChangeSource::Import);
    assert_eq!(record.kinds, ["language_packs"]);
    assert_eq!(react_to(&imported.loaded), "React.js");
    assert_eq!(
        imported.loaded.set.resolve_language(None).layer.source,
        PackSource::Imported
    );

    // 다시 열어도 같은 본문을 읽는다(설정 DB `language_pack` 행).
    drop(opened);
    let mut opened = open(&path);
    assert_eq!(opened.loaded.settings.language_packs, [ko(2, "React.js")]);
    let db = &mut opened.db;

    let removed = db
        .write(Edit::Import(Change::RemoveLanguagePack("ko".into())))
        .unwrap();
    assert_eq!(react_to(&removed.loaded), "React", "내장 팩으로 돌아갑니다");
    let undone = db.write(Edit::Undo(removed.change.unwrap().id)).unwrap();
    assert_eq!(
        react_to(&undone.loaded),
        "React.js",
        "지운 본문이 되돌아온다"
    );
    let undone = db.write(Edit::Undo(record.id)).unwrap();
    assert!(undone.loaded.settings.language_packs.is_empty());

    let store = SettingsStore::open_read_only(&path).unwrap();
    assert!(store.read_all().unwrap().language_packs.is_empty());
}

#[test]
fn removing_a_pack_that_is_in_use_writes_nothing() {
    let (_dir, path) = temp();
    let mut opened = open(&path);
    let db = &mut opened.db;
    let mut ja = ko(1, "React");
    ja.id = "ja".into();
    db.write(Edit::Import(Change::PutLanguagePack(Box::new(ja))))
        .unwrap();
    db.write(Edit::Screen(Change::SetLanguageKey {
        path: KeyPath::root().key("primary"),
        value: json!("ja"),
    }))
    .unwrap();
    let before = db.store().recent_changes(50).unwrap().len();
    let refused = db.write(Edit::Import(Change::RemoveLanguagePack("ja".into())));
    let Err(WriteError::Invalid(diagnostics)) = refused else {
        panic!("{refused:?}");
    };
    assert!(diagnostics.to_string().contains("language.primary"));
    assert_eq!(db.store().recent_changes(50).unwrap().len(), before);
    assert_eq!(db.store().read_all().unwrap().language_packs.len(), 1);
}

#[test]
fn a_stored_pack_body_that_no_longer_reads_makes_the_db_unreadable_without_its_text() {
    let (_dir, path) = temp();
    drop(open(&path));
    let mut store = SettingsStore::open_existing(&path).unwrap();
    store
        .write(device(), |w| {
            w.put_language_pack(
                "ja",
                1,
                r#"{"format":1,"id":"ja","revision":"CANARY-text","prompt":{"rules":[["CANARY-rule"]]}}"#,
            )
        })
        .unwrap();
    drop(store);
    let error = SettingsDb::open(&path, PLATFORM, device()).unwrap_err();
    assert_eq!(error.kind, UnreadableKind::Invalid);
    let text = error.to_string();
    assert!(text.contains("language_pack/ja"), "{text}");
    assert!(!text.contains("CANARY"), "본문 값을 싣지 않는다: {text}");
}

fn loaded_with(packs: Vec<LanguagePack>) -> ConfigSet {
    let mut settings = initial_settings(PLATFORM);
    settings.language_packs = packs;
    settings.to_config_set(PLATFORM).unwrap().value
}

#[test]
fn a_pack_revision_change_is_noticed_once_with_its_changelog_and_changed_keys() {
    let mut state = PackState::default();
    let bundled = loaded_with(Vec::new());
    assert!(
        pack_notice::observe(&mut state, &bundled).is_empty(),
        "처음 보는 팩은 알리지 않고 적기만 한다"
    );
    assert!(pack_notice::observe(&mut state, &bundled).is_empty());

    let newer = loaded_with(vec![ko(3, "React.js")]);
    let notices = pack_notice::observe(&mut state, &newer);
    assert_eq!(notices.len(), 1);
    let notice = &notices[0];
    assert_eq!(
        (
            notice.from_revision,
            notice.from_source,
            notice.to_revision,
            notice.to_source
        ),
        (1, PackSource::Bundled, 3, PackSource::Imported)
    );
    assert_eq!(
        notice
            .changelog
            .iter()
            .map(|c| c.revision)
            .collect::<Vec<_>>(),
        [3],
        "오른 판의 줄만"
    );
    assert_eq!(
        notice.changed, 0,
        "덮어쓴 항목이 없으면 화면이 보일 것도 없다"
    );
    assert!(
        pack_notice::observe(&mut state, &newer).is_empty(),
        "한 번만"
    );
    let changed = pack_notice::changed(&state, "ko");
    assert!(changed.contains(&(PackItemKind::Replacements, "리액트".to_owned())));

    assert!(pack_notice::dismiss(
        &mut state,
        "ko",
        PackItemKind::Replacements,
        "리액트"
    ));
    assert!(pack_notice::changed(&state, "ko").is_empty());
    assert!(!pack_notice::dismiss(
        &mut state,
        "ko",
        PackItemKind::Replacements,
        "리액트"
    ));

    // 가져온 팩을 지워 내장 팩(rev 1)으로 돌아가면 판이 내려간 알림이다(그 사이 줄은 없다).
    let back = pack_notice::observe(&mut state, &bundled);
    assert_eq!(back.len(), 1);
    assert_eq!((back[0].from_revision, back[0].to_revision), (3, 1));
    assert!(back[0].changelog.is_empty());
}

/// 알림의 수는 사전 화면이 「팩 값이 바뀜」으로 보이는 수(바뀐 항목 중 내 사전이 덮어쓴 것)와 같다.
#[test]
fn the_notice_counts_only_changed_entries_the_user_overrides() {
    let mut settings = initial_settings(PLATFORM);
    settings
        .dictionary
        .replacements
        .push(talkloft_config::settings::Entry {
            key: "리액트".into(),
            body: json!({ "to": "React.js" }).as_object().unwrap().clone(),
        });
    let set = |packs: Vec<LanguagePack>| {
        let mut s = settings.clone();
        s.language_packs = packs;
        s.to_config_set(PLATFORM).unwrap().value
    };
    let mut state = PackState::default();
    pack_notice::observe(&mut state, &set(Vec::new()));
    let mut newer = ko(2, "ReactJS");
    // 덮어쓰지 않은 항목도 하나 바꾼다. 알림의 수에는 들지 않는다.
    newer
        .mixed
        .get_mut("en")
        .unwrap()
        .dictionary
        .vocabulary
        .push("Svelte".into());
    let notices = pack_notice::observe(&mut state, &set(vec![newer]));
    assert_eq!(notices[0].changed, 1);
    assert_eq!(
        pack_notice::changed(&state, "ko").len(),
        2,
        "바뀐 키는 모두 적어 둔다"
    );
}

#[test]
fn the_pack_state_file_round_trips_and_a_broken_one_reads_as_empty() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(pack_notice::load(dir.path()), PackState::default());
    let mut state = PackState::default();
    pack_notice::observe(&mut state, &loaded_with(Vec::new()));
    pack_notice::save(dir.path(), &state).unwrap();
    assert_eq!(pack_notice::load(dir.path()), state);
    std::fs::write(dir.path().join(pack_notice::PACK_STATE_FILE), "{ not json").unwrap();
    assert_eq!(pack_notice::load(dir.path()), PackState::default());
}
