//! 설정 DB 연결 시험. 문장 원본은 config.md 「불러오기, 검증, 변경 반영」·「YAML 가져오기·내보내기」·「CLI가 설정을
//! 읽는 자리」와 구현 안내 작업 11 완료 조건.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};

use serde_json::json;
use talkloft_config::KeyPath;
use talkloft_config::settings::{ExportOptions, export, read_import_files};
use talkloft_store::{SettingsStore, UnixMillis};

use super::*;
use talkloft_core::test_support::{capture_logs, run_log_child};

const PLATFORM: Platform = Platform::MacOs;

fn device() -> DeviceId {
    // store 의 ULID 생성기를 거치지 않고 고정 값을 쓴다. 기기 ID 는 행의 공통 열일 뿐이다.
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

fn set_key(path: &str, value: Value) -> Change {
    Change::SetKey {
        path: KeyPath::parse(path),
        value,
    }
}

fn stored(path: &Path) -> Settings {
    let store = SettingsStore::open_read_only(path).unwrap();
    let (settings, problems) = read_stored(&store).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    settings
}

/// 문서 몫 행 하나를 store 로 직접 바꾼다(다른 판 실행 파일·손상 흉내).
fn put_raw_document(path: &Path, name: &str, body: &str) {
    let mut store = SettingsStore::open_existing(path).unwrap();
    store
        .write(device(), |w| w.put_document(name, body))
        .unwrap();
}

// --- 시작할 때 -------------------------------------------------------------------------

#[test]
fn a_missing_db_is_created_with_the_initial_values() {
    let (_dir, path) = temp();
    let opened = open(&path);
    assert!(opened.created);
    assert_eq!(opened.loaded.settings, initial_settings(PLATFORM));
    assert_eq!(stored(&path), initial_settings(PLATFORM));
    // 처음 값은 기록에 남지 않는다(사용자가 바꾼 것이 아니다).
    assert!(opened.db.store().recent_changes(10).unwrap().is_empty());
    drop(opened);

    let again = open(&path);
    assert!(
        !again.created,
        "이미 처음 값이 있으면 새로 만든 것이 아니다"
    );
    assert_eq!(again.loaded.settings, initial_settings(PLATFORM));
}

#[test]
fn a_db_left_empty_by_a_crash_after_creation_gets_the_initial_values_next_time() {
    let (_dir, path) = temp();
    // 마이그레이션만 커밋하고 처음 값을 넣기 전에 죽은 상태.
    drop(SettingsStore::open(&path).unwrap());

    let opened = open(&path);
    assert!(
        opened.created,
        "빈 DB는 이번 실행에서 새로 만든 것으로 센다"
    );
    assert_eq!(stored(&path), initial_settings(PLATFORM));
}

#[test]
fn failing_to_insert_the_initial_values_leaves_no_half_filled_db() {
    let (_dir, path) = temp();
    // 처음 값 넣기 도중 실패: 검증을 통과하지 못하는 처음 값으로 흉내 낸다.
    let mut broken = initial_settings(PLATFORM);
    broken
        .profiles
        .document
        .insert("default".into(), json!("nowhere"));
    let error = SettingsDb::open_with(&path, PLATFORM, device(), &broken, None).unwrap_err();
    assert_eq!(error.kind, UnreadableKind::Invalid);
    let store = SettingsStore::open_read_only(&path).unwrap();
    assert!(store.is_empty().unwrap(), "롤백되어 행이 하나도 없다");
    drop(store);

    let opened = open(&path);
    assert!(opened.created);
    assert_eq!(stored(&path), initial_settings(PLATFORM));
}

#[test]
fn every_unreadable_kind_is_reported_and_the_db_is_left_alone() {
    // 깨짐: SQLite DB가 아님.
    let (_dir, path) = temp();
    std::fs::write(&path, b"not a database at all, just bytes").unwrap();
    let error = SettingsDb::open(&path, PLATFORM, device()).unwrap_err();
    assert_eq!(error.kind, UnreadableKind::Corrupt);
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"not a database at all, just bytes"
    );

    // 더 새 판.
    let (_dir, path) = temp();
    drop(open(&path));
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.pragma_update(None, "user_version", 99).unwrap();
    drop(conn);
    let before = std::fs::read(&path).unwrap();
    let error = SettingsDb::open(&path, PLATFORM, device()).unwrap_err();
    assert_eq!(error.kind, UnreadableKind::TooNew);
    assert_eq!(std::fs::read(&path).unwrap(), before);

    // 판 올리기 실패: 판 0 인데 같은 이름의 테이블이 이미 있어 마이그레이션이 실패한다.
    let (_dir, path) = temp();
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch("CREATE TABLE profile (x INTEGER);")
        .unwrap();
    drop(conn);
    let error = SettingsDb::open(&path, PLATFORM, device()).unwrap_err();
    assert_eq!(error.kind, UnreadableKind::UpgradeFailed);

    // 내용 오류: 검증 실패와 JSON 이 아닌 행. 진단은 몫과 키 경로이고 값은 싣지 않는다.
    let (_dir, path) = temp();
    drop(open(&path));
    // 처음 값의 제공자 정의를 지운 config 문서: 제공자 참조가 깨진다. `vad.backend` 의 값은 진단에 옮기지 않는다.
    put_raw_document(&path, "config", r#"{"vad":{"backend":"CANARY-backend"}}"#);
    let error = SettingsDb::open(&path, PLATFORM, device()).unwrap_err();
    assert_eq!(error.kind, UnreadableKind::Invalid);
    assert!(error.diagnostics.has_errors());
    assert!(
        error
            .diagnostics
            .0
            .iter()
            .any(|d| d.file == Path::new("config") && d.path.to_string().starts_with("vad")),
        "{}",
        error.diagnostics
    );
    assert!(!error.to_string().contains("CANARY"), "{error}");

    let (_dir, path) = temp();
    drop(open(&path));
    put_raw_document(&path, "prompt_styles", "[1, 2");
    let error = SettingsDb::open(&path, PLATFORM, device()).unwrap_err();
    assert_eq!(error.kind, UnreadableKind::Invalid);
    assert!(
        error
            .diagnostics
            .0
            .iter()
            .any(|d| d.file == Path::new("prompt_styles"))
    );

    // 이 판이 모르는 문서 몫(더 새 판이 같은 판 번호로 더한 몫 등)도 내용 오류다. 건너뛰면 그 몫을 잃은 채 받아쓴다.
    let (_dir, path) = temp();
    drop(open(&path));
    put_raw_document(&path, "future_part", "{}");
    let error = SettingsDb::open(&path, PLATFORM, device()).unwrap_err();
    assert_eq!(error.kind, UnreadableKind::Invalid);
    assert!(
        error
            .diagnostics
            .0
            .iter()
            .any(|d| d.path.to_string() == "future_part"),
        "{}",
        error.diagnostics
    );
}

#[test]
fn item_row_diagnostics_point_by_index_and_carry_no_user_values() {
    // config 검증 진단과 같은 꼴(`profiles[2]`, `replacements[0]`)이고, 프로필 `id`·치환 `match` 는 싣지 않는다.
    let (_dir, path) = temp();
    drop(open(&path));
    {
        let mut store = SettingsStore::open_existing(&path).unwrap();
        store
            .write(device(), |w| -> talkloft_store::Result<()> {
                w.put_profile("CANARY-profile", "zz", "[1]")?;
                w.put_replacement("CANARY-match", "V", "\"text\"")?;
                Ok(())
            })
            .unwrap();
    }
    let rows = SettingsStore::open_read_only(&path)
        .unwrap()
        .read_all()
        .unwrap();
    let profile = rows
        .profiles
        .iter()
        .position(|r| r.id == "CANARY-profile")
        .unwrap();
    let replacement = rows
        .replacements
        .iter()
        .position(|r| r.match_text == "CANARY-match")
        .unwrap();
    let error = SettingsDb::open(&path, PLATFORM, device()).unwrap_err();
    assert_eq!(error.kind, UnreadableKind::Invalid);
    let paths: Vec<(PathBuf, KeyPath)> = error
        .diagnostics
        .0
        .iter()
        .map(|d| (d.file.clone(), d.path.clone()))
        .collect();
    assert_eq!(
        paths,
        [
            (
                PathBuf::from("profiles"),
                KeyPath::root().key("profiles").index(profile)
            ),
            (
                PathBuf::from("dictionary"),
                KeyPath::root().key("replacements").index(replacement)
            ),
        ]
    );
    assert!(!error.to_string().contains("CANARY"), "{error}");
}

#[test]
fn a_commit_made_while_the_app_opens_is_not_missed() {
    // 앱이 `data_version` 을 재고 행을 읽는 사이에 CLI 가 커밋한다. 읽은 값에 들었든 다음 `poll` 이 읽든, 실행 중
    // 설정에는 반드시 들어야 한다(config.md 「다른 프로세스가 쓴 변경」).
    let (_dir, path) = temp();
    drop(open(&path));
    let cli_path = path.clone();
    BETWEEN_VERSION_AND_READ.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            let mut cli = SettingsStore::open_existing(&cli_path).unwrap();
            write(
                &mut cli,
                device(),
                PLATFORM,
                Edit::Import(set_key("vad.pause_ms", json!(321))),
            )
            .unwrap();
        }));
    });
    let Opened { mut db, loaded, .. } = open(&path);
    assert!(
        BETWEEN_VERSION_AND_READ.with(|hook| hook.borrow().is_none()),
        "시험 전제: 커밋이 열기 도중에 들었다"
    );
    let running = match db.poll() {
        Some(read) => read.unwrap(),
        None => loaded,
    };
    assert_eq!(
        running.set.config.vad.pause_ms, 321,
        "CLI 커밋을 감시가 다시 읽어야 한다"
    );
}

thread_local! {
    static BETWEEN_VERSION_AND_READ: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

/// [`SettingsDb::open_with`] 가 `data_version` 을 잰 뒤, 행을 읽기 전에 부른다. 시험이 그 사이에 다른 연결의 커밋을
/// 끼워 넣는 자리다.
pub(super) fn between_version_and_read() {
    let hook = BETWEEN_VERSION_AND_READ.with(|hook| hook.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

// --- 쓰기 경로 -------------------------------------------------------------------------

#[test]
fn a_failed_validation_changes_nothing() {
    let (_dir, path) = temp();
    let mut opened = open(&path);
    let before = stored(&path);
    let error = opened
        .db
        .write(Edit::Import(set_key("stt.default", json!("nowhere"))))
        .unwrap_err();
    let WriteError::Invalid(diagnostics) = error else {
        panic!("{error:?}");
    };
    assert!(diagnostics.0.iter().any(|d| d.file == Path::new("config")));
    assert_eq!(stored(&path), before);
    assert!(
        opened.db.store().recent_changes(10).unwrap().is_empty(),
        "변경 기록도 남지 않는다"
    );
}

#[test]
fn screen_edits_are_not_recorded_but_imports_agent_applies_and_undos_are() {
    let (_dir, path) = temp();
    let mut opened = open(&path);
    let db = &mut opened.db;

    let written = db
        .write(Edit::Screen(set_key("vad.pause_ms", json!(450))))
        .unwrap();
    assert!(written.change.is_none());
    assert_eq!(written.loaded.set.config.vad.pause_ms, 450);
    db.write(Edit::Onboarding(set_key(
        "audio.input_device",
        json!("USB"),
    )))
    .unwrap();
    db.write(Edit::ContentDebug(set_key(
        "logging.content_debug_until",
        json!("2999-01-01T00:00:00Z"),
    )))
    .unwrap();
    assert!(db.store().recent_changes(10).unwrap().is_empty());

    let imported = db
        .write(Edit::Import(Change::AddTerm("Tauri".into())))
        .unwrap()
        .change
        .expect("가져오기는 기록을 남긴다");
    assert_eq!(imported.source, SettingsChangeSource::Import);
    assert_eq!(imported.kinds, ["dictionary"]);
    let agent = db
        .write(Edit::AgentApply(Change::AddTerm("Vite".into())))
        .unwrap()
        .change
        .unwrap();
    assert_eq!(agent.source, SettingsChangeSource::AgentApply);
    assert_eq!(db.store().recent_changes(10).unwrap().len(), 2);
}

#[test]
fn undo_restores_the_recorded_parts_and_can_itself_be_undone() {
    let (_dir, path) = temp();
    let mut opened = open(&path);
    let db = &mut opened.db;
    // 새 설정 DB 의 사전은 비어 있다(D-76). 되돌리기가 되살릴 용어를 하나 둔다.
    db.write(Edit::Screen(Change::AddTerm("before".into())))
        .unwrap();
    let original = stored(&path);

    let record = db
        .write(Edit::Import(Change::ReplaceParts(vec![
            PartValue::Dictionary(Default::default()),
            PartValue::Config({
                let mut config = original.config.clone();
                config.insert("vad".into(), json!({ "pause_ms": 300 }));
                config
            }),
        ])))
        .unwrap()
        .change
        .unwrap();
    assert_eq!(record.kinds, ["config", "dictionary"]);
    // 기록 뒤에 화면에서 같은 몫을 바꾼 값도 함께 되돌아간다(config.md 「되돌리기」).
    db.write(Edit::Screen(Change::AddTerm("after".into())))
        .unwrap();
    let changed = stored(&path);

    let preview = undo_preview(&changed, record.clone(), PLATFORM).unwrap();
    assert!(preview.check.is_ok());
    let dictionary = preview
        .preview
        .parts
        .iter()
        .find(|p| p.part == Part::Dictionary)
        .unwrap();
    assert!(dictionary.vocabulary.removed.contains(&"after".to_owned()));
    assert!(!dictionary.vocabulary.added.is_empty());

    let undone = db.write(Edit::Undo(record.id)).unwrap();
    let undo_record = undone.change.unwrap();
    assert_eq!(undo_record.source, SettingsChangeSource::Undo);
    assert_eq!(stored(&path), original);

    // 되돌리기도 기록에 남아 다시 되돌릴 수 있다.
    db.write(Edit::Undo(undo_record.id)).unwrap();
    assert_eq!(stored(&path), changed);

    let missing: SettingsChangeId = "01JBBBBBBBBBBBBBBBBBBBBBBB".parse().unwrap();
    assert!(matches!(
        db.write(Edit::Undo(missing)),
        Err(WriteError::UnknownChange(_))
    ));
}

#[test]
fn the_change_record_before_is_a_map_of_part_names_to_values() {
    let (_dir, path) = temp();
    let mut opened = open(&path);
    let before = stored(&path);
    let record = opened
        .db
        .write(Edit::Import(Change::AddTerm("x".into())))
        .unwrap()
        .change
        .unwrap();
    let value: Value = serde_json::from_str(record.before.expose()).unwrap();
    assert_eq!(
        value,
        json!({ "dictionary": serde_json::to_value(&before.dictionary).unwrap() })
    );
}

#[test]
fn a_stale_connection_builds_on_the_rows_it_rereads_under_the_lock() {
    let (_dir, path) = temp();
    let mut a = open(&path).db;
    let mut b = SettingsDb::open(&path, PLATFORM, device()).unwrap().db;
    // a 가 연 뒤 b 가 쓴다. a 가 시작할 때 읽은 값에 얹으면 b 의 용어가 사라진다.
    b.write(Edit::Screen(Change::AddTerm("from-b".into())))
        .unwrap();
    a.write(Edit::Screen(Change::AddTerm("from-a".into())))
        .unwrap();
    let vocabulary = stored(&path).dictionary.vocabulary;
    assert!(vocabulary.contains(&"from-a".to_owned()));
    assert!(vocabulary.contains(&"from-b".to_owned()));
}

#[test]
fn two_connections_writing_at_the_same_time_lose_nothing() {
    let (_dir, path) = temp();
    drop(open(&path));
    let barrier = Arc::new(Barrier::new(2));
    let handles: Vec<_> = ["app", "cli"]
        .into_iter()
        .map(|who| {
            let path = path.clone();
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                let mut db = SettingsDb::open(&path, PLATFORM, device()).unwrap().db;
                barrier.wait();
                for i in 0..15 {
                    db.write(Edit::Screen(Change::AddTerm(format!("{who}-{i}"))))
                        .unwrap();
                }
            })
        })
        .collect();
    for handle in handles {
        handle.join().unwrap();
    }
    let vocabulary = stored(&path).dictionary.vocabulary;
    for who in ["app", "cli"] {
        for i in 0..15 {
            assert!(vocabulary.contains(&format!("{who}-{i}")), "{who}-{i}");
        }
    }
}

#[test]
fn appending_an_item_leaves_the_other_rows_untouched() {
    let (_dir, path) = temp();
    let mut db = open(&path).db;
    // 용어 자리를 처음부터 새로 만들 때의 값(`V`, `W`, …)과 다른 값으로 store 에 직접 둔다. 그래야 덧붙일 때 「그대로
    // 뒀다」와 「다시 만들었다」가 갈린다(쓰기 경로로 만들면 같은 규칙이 앞 쓰기에도 걸려 가리지 못한다).
    let terms = stored(&path).dictionary.vocabulary;
    {
        let mut store = SettingsStore::open_existing(&path).unwrap();
        store
            .write(device(), |w| -> talkloft_store::Result<()> {
                for (i, term) in terms.iter().enumerate() {
                    w.put_vocabulary_term(term, &format!("{}", i + 1))?;
                }
                Ok(())
            })
            .unwrap();
    }
    let before = SettingsStore::open_read_only(&path)
        .unwrap()
        .read_all()
        .unwrap();
    db.write(Edit::Screen(Change::AddTerm("new-term".into())))
        .unwrap();
    let after = SettingsStore::open_read_only(&path)
        .unwrap()
        .read_all()
        .unwrap();
    for row in &before.vocabulary_terms {
        let same = after
            .vocabulary_terms
            .iter()
            .find(|r| r.term == row.term)
            .unwrap();
        assert_eq!(
            (same.position.as_str(), same.updated_at),
            (row.position.as_str(), row.updated_at)
        );
    }
    assert_eq!(after.vocabulary_terms.last().unwrap().term, "new-term");
    assert_eq!(after.documents, before.documents, "다른 몫의 행도 그대로다");
}

/// 사전 화면의 행 안 고치기(D-68 「사전」): 찾을 말을 바꿔도 규칙의 순서가 그대로고 이웃 행은 고치지 않는다. 지우고
/// 다시 더하면 맨 끝으로 간다(D-68 「확인할 것」).
#[test]
fn editing_a_replacement_keeps_its_order_and_readding_one_moves_it_last() {
    let (_dir, path) = temp();
    let mut db = open(&path).db;
    let rule = |key: &str, to: &str| talkloft_config::settings::Entry {
        key: key.into(),
        body: json!({ "to": to }).as_object().unwrap().clone(),
    };
    for (key, to) in [("가", "A"), ("나", "B"), ("다", "C")] {
        db.write(Edit::Screen(Change::PutReplacement(rule(key, to))))
            .unwrap();
    }
    let rows = || {
        let mut rows = SettingsStore::open_read_only(&path)
            .unwrap()
            .read_all()
            .unwrap()
            .replacements;
        rows.sort_by(|a, b| a.position.cmp(&b.position));
        rows
    };
    let order = |rows: &[talkloft_store::SettingsReplacement]| -> Vec<String> {
        rows.iter()
            .map(|r| r.match_text.clone())
            .filter(|m| ["가", "나", "나나", "다"].contains(&m.as_str()))
            .collect()
    };
    let before = rows();

    db.write(Edit::Screen(Change::EditReplacement {
        from: "나".into(),
        entry: rule("나나", "BB"),
    }))
    .unwrap();
    let after = rows();
    assert_eq!(order(&after), ["가", "나나", "다"]);
    for key in ["가", "다"] {
        let find = |rows: &[talkloft_store::SettingsReplacement]| {
            let row = rows.iter().find(|r| r.match_text == key).unwrap();
            (row.position.clone(), row.updated_at)
        };
        assert_eq!(find(&after), find(&before), "{key} 행은 그대로다");
    }
    assert_eq!(
        stored(&path)
            .dictionary
            .replacements
            .iter()
            .filter(|e| e.key == "나")
            .count(),
        0
    );

    db.write(Edit::Screen(Change::RemoveReplacement("가".into())))
        .unwrap();
    db.write(Edit::Screen(Change::PutReplacement(rule("가", "A"))))
        .unwrap();
    assert_eq!(
        order(&rows()),
        ["나나", "다", "가"],
        "다시 더한 규칙은 끝에 붙는다"
    );
}

// --- 다른 프로세스가 쓴 변경 ------------------------------------------------------------

#[test]
fn poll_sees_other_connections_commits_but_not_its_own() {
    let (_dir, path) = temp();
    let mut app = open(&path).db;
    assert!(app.poll().is_none(), "아무도 쓰지 않았다");

    app.write(Edit::Screen(set_key("vad.pause_ms", json!(500))))
        .unwrap();
    assert!(app.poll().is_none(), "자기 커밋으로는 다시 읽지 않는다");

    let mut cli = SettingsStore::open_existing(&path).unwrap();
    write(
        &mut cli,
        device(),
        PLATFORM,
        Edit::Import(set_key("vad.pause_ms", json!(320))),
    )
    .unwrap();
    let reloaded = app.poll().expect("다른 연결의 커밋").unwrap();
    assert_eq!(reloaded.set.config.vad.pause_ms, 320);
    assert!(app.poll().is_none(), "한 번 읽은 변경은 다시 읽지 않는다");

    // 다른 판 실행 파일이 쓴 틀린 값: 진단을 돌려주고 부르는 쪽은 이전 설정을 쓴다.
    drop(cli);
    put_raw_document(&path, "config", r#"{"stt":{"default":"nowhere"}}"#);
    let failed = app.poll().expect("다른 연결의 커밋");
    assert!(failed.unwrap_err().has_errors());
    assert!(
        app.poll().is_none(),
        "틀린 값은 한 번만 알린다(2초마다 다시 알리지 않는다)"
    );
}

#[test]
fn a_transient_read_error_is_retried_on_the_next_poll() {
    let (_dir, path) = temp();
    let mut app = open(&path).db;
    let mut cli = SettingsStore::open_existing(&path).unwrap();
    write(
        &mut cli,
        device(),
        PLATFORM,
        Edit::Import(set_key("vad.pause_ms", json!(321))),
    )
    .unwrap();

    // 잠깐 난 SQLite 오류(I/O, busy): 알리지 않고 이전 설정을 쓰며, 그 커밋을 읽은 것으로 치지 않는다.
    let transient = |_: &SettingsStore, _: Platform| {
        Err(Unreadable::new(UnreadableKind::Corrupt, "disk I/O error"))
    };
    assert!(app.poll_with(transient).is_none());
    let reloaded = app
        .poll()
        .expect("다음 틱에 같은 커밋을 다시 읽는다")
        .unwrap();
    assert_eq!(reloaded.set.config.vad.pause_ms, 321);
    assert!(app.poll().is_none());
}

/// 설정 DB가 깨진 채로 있으면 감시가 2초마다 다시 읽는다. 같은 커밋(`data_version`)의 깨짐은 처음만 `warn`, 그 뒤는
/// `debug` 다(한 시간이면 1800줄). 다시 읽기에 성공한 뒤 다시 깨지면 다시 `warn` 이다.
///
/// 로그는 이 시험 바이너리를 자식 프로세스로 다시 띄워 전역 구독자로 본다(`talkloft_core::test_support`).
/// 범위 구독자(`with_default`)로 보면, 병렬로 도는 다른 시험이 구독자 없이 같은 `warn!` 자리를 먼저 지날 때
/// tracing 이 그 자리를 「받는 구독자 없음」으로 기억해 두어 `warn` 이 가끔 빠진다.
#[test]
fn a_db_that_stays_broken_warns_once_per_commit() {
    run_log_child("settings::tests::a_db_that_stays_broken_warns_once_per_commit_child");
}

#[test]
#[ignore = "자식 프로세스 전용: a_db_that_stays_broken_warns_once_per_commit 이 띄운다"]
fn a_db_that_stays_broken_warns_once_per_commit_child() {
    let Some(captured) = capture_logs() else {
        return;
    };

    let (_dir, path) = temp();
    let mut app = open(&path).db;
    let mut cli = SettingsStore::open_existing(&path).unwrap();
    let mut commit = |pause_ms: u32| {
        write(
            &mut cli,
            device(),
            PLATFORM,
            Edit::Import(set_key("vad.pause_ms", json!(pause_ms))),
        )
        .unwrap();
    };
    let broken = |_: &SettingsStore, _: Platform| {
        Err(Unreadable::new(
            UnreadableKind::Corrupt,
            "database disk image is malformed",
        ))
    };
    commit(301);
    for _ in 0..3 {
        assert!(app.poll_with(broken).is_none());
    }
    assert!(app.poll().expect("고쳐지면 다시 읽는다").is_ok());
    commit(302);
    for _ in 0..2 {
        assert!(app.poll_with(broken).is_none());
    }

    let text = captured.text();
    let levels: Vec<_> = text
        .lines()
        .filter(|line| line.contains("settings not reread"))
        .map(|line| line.split_whitespace().next().unwrap())
        .collect();
    assert_eq!(
        levels,
        ["WARN", "DEBUG", "DEBUG", "WARN", "DEBUG"],
        "{text}"
    );
}

#[test]
fn undoing_the_first_import_of_an_empty_document_part_removes_its_row() {
    // 처음 값에 없는 문서 몫(`prompt_styles`)을 처음 가져온 뒤 되돌리면 행이 사라져야 한다(행이 없으면 빈 문서).
    // 행이 남으면 되돌리기가 아무것도 하지 않은 셈이다.
    let (_dir, path) = temp();
    let mut db = open(&path).db;
    assert!(
        stored(&path).prompt_styles.is_empty(),
        "시험 전제: 처음 값에 스타일이 없다"
    );
    let document_names = || -> Vec<String> {
        SettingsStore::open_read_only(&path)
            .unwrap()
            .read_all()
            .unwrap()
            .documents
            .into_iter()
            .map(|row| row.name)
            .collect()
    };
    assert!(!document_names().contains(&"prompt_styles".to_owned()));

    let mut styles = talkloft_config::settings::Document::new();
    styles.insert("version".into(), json!(1));
    let record = db
        .write(Edit::Import(Change::ReplaceParts(vec![
            PartValue::PromptStyles(styles),
        ])))
        .unwrap()
        .change
        .unwrap();
    assert!(document_names().contains(&"prompt_styles".to_owned()));

    db.write(Edit::Undo(record.id)).unwrap();
    assert!(
        !document_names().contains(&"prompt_styles".to_owned()),
        "빈 문서로 되돌린 몫은 행을 지운다(톰스톤)"
    );
    assert!(stored(&path).prompt_styles.is_empty());
}

// --- 읽지 못함의 선택지 ----------------------------------------------------------------

fn unreadable_db(path: &Path) {
    std::fs::write(path, b"garbage").unwrap();
    std::fs::write(PathBuf::from(format!("{}-wal", path.display())), b"wal").unwrap();
}

fn moved_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".unreadable-"))
        .collect();
    names.sort();
    names
}

#[test]
fn reset_moves_the_unreadable_db_aside_and_starts_from_the_initial_values() {
    let (dir, path) = temp();
    unreadable_db(&path);
    let recovered = reset(&path, PLATFORM, device()).unwrap();
    let moved = recovered.moved_to.clone().unwrap();
    assert_eq!(
        std::fs::read(&moved).unwrap(),
        b"garbage",
        "옮긴 파일은 지우지 않는다"
    );
    assert_eq!(
        moved_files(dir.path()).len(),
        2,
        "-wal 도 같은 이름 뒤에 붙여 옮긴다"
    );
    assert!(recovered.opened.created);
    drop(recovered);
    assert_eq!(stored(&path), initial_settings(PLATFORM));
}

#[test]
fn recovering_with_an_invalid_import_moves_nothing() {
    let (dir, path) = temp();
    unreadable_db(&path);
    let yaml = tempfile::tempdir().unwrap();
    std::fs::write(
        yaml.path().join("profiles.yaml"),
        "version: 1\ndefault: nowhere\nprofiles: []\n",
    )
    .unwrap();
    let files = read_import_files(&[yaml.path().to_path_buf()]).unwrap();
    let error = recover_with_import(&path, PLATFORM, device(), &files).unwrap_err();
    assert!(matches!(error, RecoverError::Import(_)), "{error:?}");
    assert_eq!(std::fs::read(&path).unwrap(), b"garbage");
    assert!(moved_files(dir.path()).is_empty());
}

#[test]
fn recovering_with_a_valid_import_moves_aside_and_stores_the_picked_parts() {
    let (dir, path) = temp();
    unreadable_db(&path);
    let yaml = tempfile::tempdir().unwrap();
    std::fs::write(
        yaml.path().join("dictionary.yaml"),
        "version: 1\nvocabulary: [Tauri]\nreplacements: []\n",
    )
    .unwrap();
    let files = read_import_files(&[yaml.path().join("dictionary.yaml")]).unwrap();
    let (recovered, _) = recover_with_import(&path, PLATFORM, device(), &files).unwrap();
    assert!(recovered.moved_to.is_some());
    assert_eq!(moved_files(dir.path()).len(), 2);
    let changes = recovered.opened.db.store().recent_changes(10).unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].kinds, ["dictionary"]);
    drop(recovered);

    let settings = stored(&path);
    assert_eq!(settings.dictionary.vocabulary, ["Tauri"]);
    // 고르지 않은 몫은 그 OS 처음 값이다.
    assert_eq!(settings.config, initial_settings(PLATFORM).config);
    assert_eq!(settings.profiles, initial_settings(PLATFORM).profiles);
}

// --- CLI 의 읽기 -----------------------------------------------------------------------

#[test]
fn cli_reads_missing_unreadable_and_loaded_dbs_without_creating_or_upgrading() {
    let (_dir, path) = temp();
    assert!(matches!(
        read_for_cli(&path, PLATFORM),
        CliSettings::Missing
    ));
    assert!(!path.exists(), "CLI 는 만들지 않는다");

    // 판 0(앱이 아직 올리지 않음)은 옛 판이고, 올리지 않는다.
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("CREATE TABLE t (x);")
        .unwrap();
    let CliSettings::Unreadable(error) = read_for_cli(&path, PLATFORM) else {
        panic!("이전 버전");
    };
    assert_eq!(error.kind, UnreadableKind::TooOld);
    std::fs::remove_file(&path).unwrap();

    drop(open(&path));
    let CliSettings::Loaded(loaded) = read_for_cli(&path, PLATFORM) else {
        panic!("읽혀야 한다");
    };
    assert_eq!(loaded.settings, initial_settings(PLATFORM));

    put_raw_document(
        &path,
        "config",
        r#"{"logging":{"level":"debug"},"stt":{"default":"x"}}"#,
    );
    let CliSettings::Unreadable(error) = read_for_cli(&path, PLATFORM) else {
        panic!("내용 오류");
    };
    assert_eq!(error.kind, UnreadableKind::Invalid);
    // 로그 설정은 읽지 못하면 기본값이다.
    assert_eq!(
        logging_config(path.parent().unwrap(), PLATFORM),
        LoggingConfig::default()
    );
}

#[test]
fn logging_follows_the_stored_logging_section() {
    let (dir, path) = temp();
    let mut db = open(&path).db;
    db.write(Edit::Screen(set_key("logging.retention_days", json!(3))))
        .unwrap();
    assert_eq!(logging_config(dir.path(), PLATFORM).retention_days, 3);
}

// --- 왕복 ------------------------------------------------------------------------------

/// config.md 의 config.yaml·profiles.yaml·dictionary.yaml 예시(문서의 처음 세 YAML 블록).
fn doc_examples() -> Vec<(Part, String)> {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/guides/design/config.md"),
    )
    .unwrap();
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        match &mut current {
            None if line.trim_start().starts_with("```yaml") => current = Some(String::new()),
            Some(block) if line.trim_start().starts_with("```") => {
                blocks.push(std::mem::take(block));
                current = None;
            }
            Some(block) => {
                block.push_str(line);
                block.push('\n');
            }
            None => {}
        }
    }
    [Part::Config, Part::Profiles, Part::Dictionary]
        .into_iter()
        .zip(blocks)
        .collect()
}

#[test]
fn doc_examples_import_export_and_import_again_give_the_same_settings() {
    let (_dir, path) = temp();
    let mut db = open(&path).db;
    let source = tempfile::tempdir().unwrap();
    for (part, text) in doc_examples() {
        assert!(text.starts_with("version: 1"), "{part:?} 예시 블록");
        std::fs::write(source.path().join(part.file_name()), text).unwrap();
    }
    let options = ImportOptions::new(ImportMode::Replace, PLATFORM);
    let files = read_import_files(&[source.path().to_path_buf()]).unwrap();
    let imported = import(&files, &stored(&path), &options).unwrap();
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    db.write(Edit::Import(imported.change)).unwrap();
    let first = stored(&path);
    assert_eq!(first, imported.settings);

    let exported = export(
        &first,
        &Part::ALL,
        &ExportOptions {
            platform: PLATFORM,
            redact: false,
        },
    );
    let out = tempfile::tempdir().unwrap();
    for file in &exported {
        let target = out.path().join(file.part.file_name());
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, &file.text).unwrap();
    }
    let files = read_import_files(&[out.path().to_path_buf()]).unwrap();
    let again = import(&files, &first, &options).unwrap();
    assert!(
        again.preview.parts.iter().all(|p| p.is_empty()),
        "{:?}",
        again.preview
    );
    let rows_before = SettingsStore::open_read_only(&path)
        .unwrap()
        .read_all()
        .unwrap();
    db.write(Edit::Import(again.change)).unwrap();
    assert_eq!(stored(&path), first);
    let rows_after = SettingsStore::open_read_only(&path)
        .unwrap()
        .read_all()
        .unwrap();
    let stamps = |rows: &talkloft_store::SettingsSnapshot| -> Vec<UnixMillis> {
        rows.documents
            .iter()
            .map(|r| r.updated_at)
            .chain(rows.profiles.iter().map(|r| r.updated_at))
            .chain(rows.replacements.iter().map(|r| r.updated_at))
            .collect()
    };
    assert_eq!(
        stamps(&rows_after),
        stamps(&rows_before),
        "같은 설정이라 행을 고치지 않는다"
    );
}

// --- 프로필 편집 (설정 화면 「프로필」, D-49) ----------------------------------------------

/// 프로필이 고른 모델의 제공자를 기기 설정에 만들고 프로필이 가리키게 하는 것은 한 쓰기다. 두 몫이 함께 커밋되고,
/// 검증에 실패하면 어느 몫도 바뀌지 않는다.
#[test]
fn a_profile_model_pick_writes_both_parts_in_one_transaction() {
    let (_dir, path) = temp();
    let mut db = open(&path).db;
    let written = db
        .write(Edit::Screen(Change::SetProfileSttModel {
            id: "messenger".into(),
            model: "whisper-small".into(),
            quant: Some("q8_0".into()),
        }))
        .unwrap();
    assert!(
        written.change.is_none(),
        "화면 쓰기는 변경 기록을 남기지 않는다"
    );
    let after = stored(&path);
    assert_eq!(
        after.config["stt"]["providers"]["local-whisper-small"]["model"],
        json!("whisper-small")
    );
    let messenger = after
        .profiles
        .items
        .iter()
        .find(|e| e.key == "messenger")
        .unwrap();
    assert_eq!(
        messenger.body["stt"]["provider"],
        json!("local-whisper-small")
    );
    assert_eq!(
        written
            .loaded
            .set
            .profiles
            .get("messenger")
            .unwrap()
            .stt
            .provider
            .as_deref(),
        Some("local-whisper-small")
    );

    // 같은 쓰기에 프로필 몫의 오류가 섞이면 기기 설정에 만든 제공자도 남지 않는다.
    let before = stored(&path);
    let error = db
        .write(Edit::Screen(Change::SetProfileKey {
            id: "document".into(),
            path: KeyPath::parse("llm.style"),
            value: json!("no-such-style"),
        }))
        .unwrap_err();
    assert!(matches!(error, WriteError::Invalid(_)), "{error:?}");
    assert_eq!(stored(&path), before);
}

/// 프로필 모델 고르기는 두 몫을 바꾸므로 기록하는 쓰기의 이전 값도 두 몫이고, 되돌리면 만든 제공자도 사라진다.
#[test]
fn undoing_a_recorded_profile_model_pick_restores_both_parts() {
    let (_dir, path) = temp();
    let mut db = open(&path).db;
    let original = stored(&path);
    let record = db
        .write(Edit::AgentApply(Change::SetProfileSttModel {
            id: "messenger".into(),
            model: "whisper-small".into(),
            quant: Some("q8_0".into()),
        }))
        .unwrap()
        .change
        .unwrap();
    assert_eq!(record.kinds, ["config", "profiles"]);
    db.write(Edit::Undo(record.id)).unwrap();
    assert_eq!(stored(&path), original);
}

/// 지운 프로필(톰스톤)과 같은 `id` 로 다시 만들 수 있고, 옮긴 순서가 그대로 다시 읽힌다.
#[test]
fn profiles_can_be_removed_recreated_and_reordered() {
    let (_dir, path) = temp();
    let mut db = open(&path).db;
    db.write(Edit::Screen(Change::RemoveProfile("document".into())))
        .unwrap();
    let ids =
        |s: &Settings| -> Vec<String> { s.profiles.items.iter().map(|e| e.key.clone()).collect() };
    assert_eq!(ids(&stored(&path)), ["ai_coding", "messenger"]);
    db.write(Edit::Screen(Change::AddProfile(
        talkloft_config::settings::Entry {
            key: "document".into(),
            body: json!({ "name": "다시" }).as_object().unwrap().clone(),
        },
    )))
    .unwrap();
    db.write(Edit::Screen(Change::MoveProfile {
        id: "document".into(),
        up: true,
    }))
    .unwrap();
    let after = stored(&path);
    assert_eq!(ids(&after), ["ai_coding", "document", "messenger"]);
    assert_eq!(after.profiles.items[1].body["name"], json!("다시"));
    // 기본 프로필을 지우면 같은 쓰기에서 `default` 도 지운다.
    db.write(Edit::Screen(Change::RemoveProfile("messenger".into())))
        .unwrap();
    assert!(!stored(&path).profiles.document.contains_key("default"));
}

// --- 플레이그라운드 「프로필로 저장」 (D-69) ----------------------------------------------------------

fn new_profile(id: &str) -> Change {
    let mut body = Map::new();
    body.insert("name".into(), json!("메신저 대화체"));
    Change::AddProfile(talkloft_config::settings::Entry {
        key: id.to_owned(),
        body,
    })
}

/// 저장 단추 한 번이 변경 기록 한 줄이다(출처 `playground`). 공통 지침을 함께 쓰면 두 몫이 한 기록에 들고, 되돌리기
/// 한 번이 둘을 함께 되돌린다.
#[test]
fn a_playground_save_is_one_playground_record_that_undoes_at_once() {
    let (_dir, path) = temp();
    let mut opened = open(&path);
    let db = &mut opened.db;
    let original = stored(&path);
    let written = db
        .write_playground(|before| {
            let mut rules = before.clone();
            rules.prompt_rules = Some("- 군소리는 지운다.".to_owned());
            Ok(Change::Batch(vec![
                new_profile("messenger_casual"),
                Change::ReplaceParts(vec![rules.part(Part::PromptRules)]),
            ]))
        })
        .unwrap();
    let record = written.change.expect("플레이그라운드 저장은 기록을 남긴다");
    assert_eq!(record.source, SettingsChangeSource::Playground);
    assert_eq!(record.kinds, ["profiles", "prompt_rules"]);
    assert_eq!(db.store().recent_changes(10).unwrap().len(), 1);
    let saved = stored(&path);
    assert!(
        saved
            .profiles
            .items
            .iter()
            .any(|e| e.key == "messenger_casual")
    );
    assert_eq!(saved.prompt_rules.as_deref(), Some("- 군소리는 지운다."));

    db.write(Edit::Undo(record.id)).unwrap();
    assert!(
        stored(&path) == original,
        "프로필과 공통 지침이 함께 돌아간다"
    );
}

/// 플레이그라운드 저장이 쓰는 몫은 프로필·공통 지침·사전뿐이다. 기기 설정(약한 조각 문턱 같은 기기 칸이 갈 자리)을
/// 건드리는 바꿀 것과, `make` 가 거부한 것은 아무것도 쓰지 않는다.
#[test]
fn a_playground_save_writes_only_profiles_rules_and_the_dictionary() {
    let (_dir, path) = temp();
    let mut opened = open(&path);
    let db = &mut opened.db;
    let original = stored(&path);
    match db.write_playground(|_| {
        Ok(Change::Batch(vec![
            new_profile("p"),
            set_key("vad.pause_ms", json!(320)),
        ]))
    }) {
        Err(WriteError::Rejected(message)) => assert!(message.contains("config"), "{message}"),
        other => panic!("{other:?}"),
    }
    match db.write_playground(|_| Err("프로필이 그사이 바뀌었다".to_owned())) {
        Err(WriteError::Rejected(message)) => assert!(message.contains("바뀌었다")),
        other => panic!("{other:?}"),
    }
    assert!(stored(&path) == original);
    assert!(db.store().recent_changes(10).unwrap().is_empty());
    let written = db
        .write_playground(|_| Ok(Change::AddTerm("Tauri".into())))
        .unwrap();
    assert_eq!(written.change.unwrap().kinds, ["dictionary"]);
}

/// `make` 는 쓰기 잠금 안에서 다시 읽은 저장된 값을 받는다(덮어쓰기의 해시를 그 자리에서 본다).
#[test]
fn a_playground_save_sees_the_values_read_under_the_lock() {
    let (_dir, path) = temp();
    let mut opened = open(&path);
    // 다른 연결(CLI 흉내)이 사이에 쓴 값.
    let mut other = SettingsDb::open(&path, PLATFORM, device()).unwrap().db;
    other.write(Edit::Screen(new_profile("late"))).unwrap();
    let mut seen = false;
    opened
        .db
        .write_playground(|before| {
            seen = before.profiles.items.iter().any(|e| e.key == "late");
            Ok(Change::AddTerm("Tauri".into()))
        })
        .unwrap();
    assert!(seen);
}

/// D-70 「화면 언어와 받아쓰기 결과 언어를 가른다」: `ui.language` 를 바꿔도 받아쓰기 흐름에 넘기는 설정 구조체
/// (`LoadedSettings::set`, `Assembly` 가 받는다)는 같고, 화면 언어는 `ui` 로만 나온다.
#[test]
fn ui_language_does_not_reach_the_dictation_settings() {
    use talkloft_config::config_file::UiLanguage;
    let base = talkloft_config::settings::initial_settings(PLATFORM);
    let with = |language: &str| {
        let mut settings = base.clone();
        settings
            .config
            .insert("ui".into(), json!({ "language": language }));
        LoadedSettings::check(settings, PLATFORM).unwrap()
    };
    let plain = LoadedSettings::check(base.clone(), PLATFORM).unwrap();
    let ko = with("ko");
    let en = with("en");
    assert_eq!(plain.ui.language, UiLanguage::System);
    assert_eq!(ko.ui.language, UiLanguage::Ko);
    assert_eq!(en.ui.language, UiLanguage::En);
    assert_eq!(*ko.set, *en.set);
    assert_eq!(*ko.set, *plain.set);
    assert_eq!(
        ko.set.config.ui,
        talkloft_config::config_file::UiConfig::default()
    );
}

/// 꼴 밖 릴레이 ID 는 **새로** 들어올 때만 거절한다(2026-12-03 이월 정리, `new_relay_id_problems`). 이 규칙 전에 들어온
/// ID 는 그대로 읽고(앱 시작), 다른 칸을 바꾸는 쓰기도 막지 않는다. 되돌리기는 전에 있던 ID 를 되살릴 수 있다.
#[test]
fn only_a_new_relay_id_outside_the_shape_is_refused() {
    let relay = |id: &str| json!({ "base_url": "https://relay.example.ts.net", "token": format!("keychain:relay-{id}") });
    let relay_ids = |path: &Path| -> Vec<String> {
        stored(path)
            .config
            .get("pipeline")
            .and_then(|p| p.get("relays"))
            .and_then(Value::as_object)
            .map(|r| r.keys().cloned().collect())
            .unwrap_or_default()
    };
    let (_dir, path) = temp();
    let mut db = open(&path).db;

    // 가져오기로 새로 들어오는 꼴 밖 ID: 아무것도 쓰지 않고 그 키에 오류.
    let error = db
        .write(Edit::Import(set_key("pipeline.relays.Home", relay("Home"))))
        .unwrap_err();
    let WriteError::Invalid(diagnostics) = error else {
        panic!("{error:?}");
    };
    assert_eq!(diagnostics.0.len(), 1, "{diagnostics}");
    assert_eq!(diagnostics.0[0].path.to_string(), "pipeline.relays.Home");
    assert!(diagnostics.0[0].is_error());
    assert!(relay_ids(&path).is_empty());
    // 꼴 안의 새 ID 는 받는다.
    db.write(Edit::Import(set_key("pipeline.relays.home", relay("home"))))
        .unwrap();
    assert_eq!(relay_ids(&path), ["home"]);

    // 규칙 전에 들어온 ID 흉내: 검사 없이 쓴다.
    let mut store = SettingsStore::open_existing(&path).unwrap();
    let legacy = write_inner(
        &mut store,
        device(),
        PLATFORM,
        Some(SettingsChangeSource::Import),
        false,
        |_, _| {
            let change = set_key("pipeline.relays.Old", relay("Old"));
            let parts = parts_of(&change);
            Ok((change, parts))
        },
    )
    .unwrap();
    drop(store);
    // 앱 시작은 막지 않는다(경고만).
    let reopened = open(&path);
    assert!(
        reopened
            .loaded
            .warnings
            .iter()
            .any(|w| w.path.to_string() == "pipeline.relays.Old"),
        "{:?}",
        reopened.loaded.warnings
    );
    let mut db = reopened.db;
    // 이미 있는 꼴 밖 ID 가 있어도 다른 칸·같은 릴레이의 다른 칸을 바꾸는 쓰기는 지난다.
    db.write(Edit::Import(set_key("vad.pause_ms", json!(450))))
        .unwrap();
    db.write(Edit::Screen(set_key(
        "pipeline.relays.Old.timeout_ms",
        json!(9000),
    )))
    .unwrap();
    // 지운 뒤 되돌리면 전에 있던 ID 가 돌아온다.
    let removed = db
        .write(Edit::Import(Change::RemoveKey {
            path: KeyPath::parse("pipeline.relays.Old"),
        }))
        .unwrap()
        .change
        .unwrap();
    assert_eq!(relay_ids(&path), ["home"]);
    db.write(Edit::Undo(removed.id)).unwrap();
    assert_eq!(relay_ids(&path), ["Old", "home"]);
    // 같은 ID 라도 한 번 지운 뒤 가져오기로 다시 들이면 새 ID 다.
    assert!(legacy.change.is_some());
    db.write(Edit::Import(Change::RemoveKey {
        path: KeyPath::parse("pipeline.relays.Old"),
    }))
    .unwrap();
    assert!(matches!(
        db.write(Edit::Import(set_key("pipeline.relays.Old", relay("Old")))),
        Err(WriteError::Invalid(_))
    ));
}
