use super::*;
use crate::records::{NewCorrection, NewUtterance, UtteranceFields};
use crate::settings::SettingsStore;
use crate::types::{CorrectionId, SelectionSource};

fn dev(n: u128) -> DeviceId {
    DeviceId::from_ulid(Ulid::from(n))
}

fn utterance_row(id: UtteranceId, by: DeviceId, at: i64) -> HistoryRow {
    HistoryRow {
        id: id.to_string(),
        device_id: by,
        created_at: UnixMillis(at),
        updated_at: UnixMillis(at),
        deleted_at: None,
        values: HistoryValues::Utterance(SyncedUtterance {
            app_id: Some("com.example.editor".into()),
            profile_id: Some("work".into()),
            raw_text: Some(SensitiveText::new("raw")),
            replaced_text: Some(SensitiveText::new("replaced")),
            final_text: Some(SensitiveText::new("final")),
            status: UtteranceStatus::Inserted,
            mode: Some(UtteranceMode::Dictate),
            output_mode: Some(OutputMode::Auto),
        }),
    }
}

fn device_row(by: DeviceId, at: i64, name: &str) -> HistoryRow {
    HistoryRow {
        id: by.to_string(),
        device_id: by,
        created_at: UnixMillis(at),
        updated_at: UnixMillis(at),
        deleted_at: None,
        values: HistoryValues::Device { name: name.into() },
    }
}

#[test]
fn received_rows_are_written_with_their_own_versions_and_only_synced_columns() {
    let mut store = Store::open_in_memory().unwrap();
    let other = dev(7);
    let utterance = UtteranceId::new();
    let correction = CorrectionId::from_ulid(Ulid::from(424242u128 << 80));
    let rows = [
        device_row(other, 10, "laptop"),
        utterance_row(utterance, other, 20),
        HistoryRow {
            id: correction.to_string(),
            device_id: other,
            created_at: UnixMillis(30),
            updated_at: UnixMillis(31),
            deleted_at: None,
            values: HistoryValues::Correction(SyncedCorrection {
                utterance_id: utterance,
                corrected_text: SensitiveText::new("fixed"),
                source: CorrectionSource::HistoryEdit,
                edit_ops_json: None,
                use_as_example: true,
            }),
        },
    ];
    store
        .write_history(|w| -> Result<()> {
            for row in &rows {
                w.put_received(row)?;
            }
            Ok(())
        })
        .unwrap();
    for row in &rows {
        assert_eq!(
            store.history_row(row.table(), &row.id).unwrap().as_ref(),
            Some(row)
        );
    }
    let got = store.get_utterance(&utterance).unwrap().unwrap();
    assert_eq!(got.device_id, other);
    assert_eq!(got.created_at, UnixMillis(20));
    assert_eq!(got.fields.selected_text, None);
    assert_eq!(got.fields.chunks_json, None);
    assert_eq!(got.fields.prompt_version_id, None);
    let latest = store.latest_correction(&utterance).unwrap().unwrap();
    assert_eq!(latest.id, correction);
    assert!(latest.use_as_example);

    // 다시 받으면 판·동기화 열만 바뀐다.
    let mut newer = utterance_row(utterance, other, 20);
    newer.updated_at = UnixMillis(40);
    newer.deleted_at = Some(UnixMillis(40));
    store.write_history(|w| w.put_received(&newer)).unwrap();
    assert_eq!(
        store
            .history_row(HistoryTable::Utterance, &newer.id)
            .unwrap(),
        Some(newer)
    );
    assert_eq!(
        store.history_stamps(HistoryTable::Utterance).unwrap(),
        vec![(
            utterance.to_string(),
            SyncStamp {
                updated_at: UnixMillis(40),
                updated_by: other,
            }
        )]
    );
}

#[test]
fn a_received_version_of_a_local_row_keeps_the_local_trace_columns() {
    let mut store = Store::open_in_memory().unwrap();
    let me = store.register_device("here").unwrap().id;
    let id = UtteranceId::new();
    let mut fields = UtteranceFields::new(UtteranceStatus::InsertUnconfirmed);
    fields.selected_text = Some(SensitiveText::new("selected"));
    fields.selection_source = Some(SelectionSource::Accessibility);
    fields.chunks_json = Some(SensitiveText::new("[]"));
    store
        .insert_utterance(&NewUtterance {
            id,
            device_id: me,
            fields,
        })
        .unwrap();
    let mut received = store
        .history_row(HistoryTable::Utterance, &id.to_string())
        .unwrap()
        .unwrap();
    received.updated_at = UnixMillis(received.updated_at.0 + 5);
    store.write_history(|w| w.put_received(&received)).unwrap();
    let got = store.get_utterance(&id).unwrap().unwrap();
    assert_eq!(
        got.fields.selected_text,
        Some(SensitiveText::new("selected"))
    );
    assert_eq!(got.fields.chunks_json, Some(SensitiveText::new("[]")));
}

/// 통계(D-82)는 `audio_ms` 가 빈 발화를 「다른 기기에서 받아 재는 값이 없는 발화」로 가른다. 받은 발화는 그 열이 비고, 이
/// 기기가 쓴 발화가 같은 판으로 돌아와도 그 열이 남는다.
#[test]
fn received_utterances_reach_the_stats_rows_without_measurements() {
    let mut store = Store::open_in_memory().unwrap();
    let local = store.register_device("here").unwrap();
    let other = dev(7);
    let theirs = UtteranceId::new();
    store
        .write_history(|w| -> Result<()> {
            w.put_received(&device_row(other, 10, "laptop"))?;
            w.put_received(&utterance_row(theirs, other, 20))
        })
        .unwrap();
    let mine = UtteranceId::new();
    let mut fields = UtteranceFields::new(UtteranceStatus::Inserted);
    fields.audio_ms = Some(1_200);
    store
        .insert_utterance(&NewUtterance {
            id: mine,
            device_id: local.id,
            fields,
        })
        .unwrap();
    let mut back = utterance_row(mine, local.id, 30);
    back.updated_at = UnixMillis(i64::MAX / 2);
    store.write_history(|w| w.put_received(&back)).unwrap();

    let rows = store.stats_rows(&crate::StatsQuery::default()).unwrap();
    let audio: Vec<Option<i64>> = rows.iter().map(|r| r.audio_ms).collect();
    assert_eq!(audio, vec![None, Some(1_200)]);
}

#[test]
fn a_non_canonical_id_and_a_missing_reference_are_refused() {
    let mut store = Store::open_in_memory().unwrap();
    let other = dev(7);
    let lettered = dev(0xABCD_EF01_2345u128 << 70);
    for id in [lettered.to_string().to_lowercase(), "not-a-ulid".to_owned()] {
        let mut bad = device_row(lettered, 1, "x");
        bad.id = id;
        assert!(matches!(
            store.write_history(|w| w.put_received(&bad)),
            Err(Error::InvalidHistoryRow(_))
        ));
    }
    // 기기 행 없이 발화를 얹으면 외래 키에 걸린다(부르는 쪽이 먼저 `exists` 로 본다).
    let orphan = utterance_row(UtteranceId::new(), other, 2);
    assert!(store.write_history(|w| w.put_received(&orphan)).is_err());
    assert!(
        !store
            .write_history(|w| w.exists(HistoryTable::Device, &other.to_string()))
            .unwrap()
    );
}

#[test]
fn local_writes_never_move_a_row_back_in_time() {
    let store = Store::open_in_memory().unwrap();
    let me = store.register_device("here").unwrap().id;
    let id = UtteranceId::new();
    store
        .insert_utterance(&NewUtterance {
            id,
            device_id: me,
            fields: UtteranceFields::new(UtteranceStatus::InsertUnconfirmed),
        })
        .unwrap();
    // 시계가 앞섰던 때 쓴 판(먼 미래)을 흉내 낸다.
    let future = UnixMillis::now().0 + 1_000_000;
    store
        .conn
        .execute(
            "UPDATE utterance SET updated_at = ?1 WHERE id = ?2",
            params![future, id],
        )
        .unwrap();
    assert!(
        store
            .update_utterance_status(
                &id,
                UtteranceStatus::InsertUnconfirmed,
                UtteranceStatus::Inserted
            )
            .unwrap()
    );
    assert_eq!(
        store.get_utterance(&id).unwrap().unwrap().updated_at,
        UnixMillis(future + 1)
    );
    assert!(store.delete_utterance(&id).unwrap());
    let gone = store
        .history_row(HistoryTable::Utterance, &id.to_string())
        .unwrap()
        .unwrap();
    assert_eq!(gone.updated_at, UnixMillis(future + 2));
    assert_eq!(gone.deleted_at, Some(UnixMillis(future + 2)));

    let correction = store
        .add_correction(&NewCorrection {
            utterance_id: id,
            device_id: me,
            corrected_text: SensitiveText::new("x"),
            source: CorrectionSource::FixLast,
            edit_ops_json: None,
            use_as_example: false,
        })
        .unwrap();
    store
        .conn
        .execute(
            "UPDATE correction SET updated_at = ?1 WHERE id = ?2",
            params![future, correction.id],
        )
        .unwrap();
    assert!(store.delete_correction(&correction.id).unwrap());
    let gone = store
        .history_row(HistoryTable::Correction, &correction.id.to_string())
        .unwrap()
        .unwrap();
    assert_eq!(gone.updated_at, UnixMillis(future + 1));
}

/// D-78: 동기화하는 열의 값 목록이 바뀌면 기록 몫 값 판을 올려야 한다. 값을 더했으면 이 목록과
/// [`HISTORY_SYNC_SCHEMA_VERSION`] 을 함께 고친다 — 올리지 않으면 옛 판 기기가 모르는 값을 받아 기록 목록·통계 읽기가
/// 통째로 깨진다.
#[test]
fn history_sync_value_lists_are_pinned_to_the_value_version() {
    let names = |all: &[&str]| all.join(",");
    let status: Vec<&str> = UtteranceStatus::ALL.iter().map(|s| s.as_str()).collect();
    let mode: Vec<&str> = UtteranceMode::ALL.iter().map(|s| s.as_str()).collect();
    let output: Vec<&str> = OutputMode::ALL.iter().map(|s| s.as_str()).collect();
    let source: Vec<&str> = CorrectionSource::ALL.iter().map(|s| s.as_str()).collect();
    let pinned = [
        (
            1,
            "inserted,insert_unconfirmed,insert_failed,clipboard_only,cancelled,failed,empty",
            "dictate,dictate_with_context,command",
            "auto,preview",
            "history_edit,fix_last,preview_edit",
        ),
        // 값 판을 올릴 때 여기에 한 줄을 더한다.
    ];
    let (version, s, m, o, c) = pinned.last().unwrap();
    assert_eq!(HISTORY_SYNC_SCHEMA_VERSION, *version);
    assert_eq!(names(&status), *s);
    assert_eq!(names(&mode), *m);
    assert_eq!(names(&output), *o);
    assert_eq!(names(&source), *c);
}

#[test]
fn history_sync_rows_share_the_settings_sync_row_table_but_not_its_reader() {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = SettingsStore::open(SettingsStore::path_in(dir.path())).unwrap();
    let me = dev(1);
    let stamp = SyncStamp {
        updated_at: UnixMillis(5),
        updated_by: me,
    };
    let history = HistorySyncRow {
        table: HistoryTable::Utterance,
        key: UtteranceId::new().to_string(),
        server_seq: 9,
        synced: stamp,
    };
    settings
        .write_at(me, UnixMillis(5), |w| w.set_history_sync_row(&history))
        .unwrap();
    // 설정 몫의 읽기는 기록 몫의 행을 모르는 컬렉션으로 보지 않는다(오류 없이 건너뛴다).
    assert!(settings.sync_rows().unwrap().is_empty());
    assert_eq!(settings.history_sync_rows().unwrap(), vec![history]);
    settings
        .write_at(me, UnixMillis(6), |w| w.reset_sync_progress(UnixMillis(6)))
        .unwrap();
    assert!(settings.history_sync_rows().unwrap().is_empty());
}

#[test]
fn open_for_sync_does_not_create_or_upgrade() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("talkloft.db");
    assert!(Store::open_for_sync(&path).is_err());
    assert!(!path.exists());
    drop(Store::open(&path).unwrap());
    let store = Store::open_for_sync(&path).unwrap();
    let fk: bool = store
        .conn
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .unwrap();
    assert!(fk);
}
